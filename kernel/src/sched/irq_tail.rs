// SPDX-License-Identifier: MPL-2.0
//! OT-134 P0b (note 17.1, 18.1, 19.1, 21): a handler body returns a
//! **request**; the outermost entry's tail makes the one decision, lowers
//! `irq_depth` to 0, and only then switches or exits.
//!
//! The timer and the reschedule IPI are the converted entries. Their stubs
//! (`arch/x86_64/timer.rs`, the `swapgs_irq_entry` macro with `tail=1` in
//! `arch/x86_64/idt.rs`) do, with no hop (there is no interrupt stack yet):
//!
//! 1. reserve a [`TailSlot`] (64 bytes) on the stack they run on, `action =
//!    0`, raise the count, call the body; the body returns a request;
//! 2. `cli`. If the count is above 1 the entry is **nested**: its request is
//!    OR-ed into this CPU's pending word ([`irq_tail_defer`]), the count is
//!    lowered and the stub returns to the body it interrupted. A nested
//!    entry decides nothing;
//! 3. the **outermost** entry folds its request with the pending word and
//!    calls [`irq_tail_decide`] once, interrupts off. An exit is chosen
//!    before any rotation (only when ring 3 was interrupted); otherwise a
//!    tick runs `on_tick`'s gates and `rotate`. The result goes into the
//!    slot;
//! 4. the count is lowered to 0, then [`irq_tail_act`] reads the action:
//!    none, a switch (through a wrapper, whose assertion now holds), or the
//!    exit. A tag outside 0 to 4 halts by name.
//!
//! Every switch wrapper asserts `irq_depth == 0` ([`switch_at_depth`]), and
//! the return-address refusal of a ring-3 return runs after the count is
//! lowered, so a kill from it is an exit at depth 0 (note 21).
//!
//! Kill-switch: `irq-tail-off` (implied by `irq-depth-off`) compiles none of
//! this, and the stubs, bodies and wrappers are main's (P0a's).

use core::sync::atomic::{AtomicU64, Ordering};

use crate::arch::x86_64::per_cpu;

use super::irq_tail_logic::choose;
pub use super::irq_tail_logic::{
    ACTION_EXIT, ACTION_NONE, ACTION_SWITCH, ACTION_SWITCH_RELEASE1, ACTION_SWITCH_RELEASE2,
    Choice, REQ_EXIT_CHECK, REQ_TICK, TailSlot,
};

/// Requests deferred by nested arrivals, per CPU. Read and cleared only by
/// the outermost tail, with interrupts off; written only by this CPU.
static RESCHED_PENDING: [AtomicU64; per_cpu::MAX_CPUS] =
    [const { AtomicU64::new(0) }; per_cpu::MAX_CPUS];

#[cfg(feature = "neo-test")]
pub mod test_counts {
    //! What the scenarios read (17.9 items 1, 2, 9).
    use core::sync::atomic::AtomicU64;
    /// Nested entries that deferred a request.
    pub static DEFERRED: AtomicU64 = AtomicU64::new(0);
    /// Outermost decisions that folded a non-zero pending word.
    pub static FOLDED: AtomicU64 = AtomicU64::new(0);
    /// Of those, the ones that switched.
    pub static FOLDED_SWITCHES: AtomicU64 = AtomicU64::new(0);
    /// Outermost decisions, by result.
    pub static SWITCHES: AtomicU64 = AtomicU64::new(0);
    pub static EXITS: AtomicU64 = AtomicU64::new(0);
    /// `irq_depth` read by the exit action just before it exits (must be 0).
    pub static EXIT_DEPTH_MAX: AtomicU64 = AtomicU64::new(0);
}

/// This CPU's pending word, for a scenario (17.9 item 1).
#[cfg(feature = "neo-test")]
pub fn pending_for_test() -> u64 {
    RESCHED_PENDING[per_cpu::current_cpu_id() as usize].load(Ordering::Relaxed)
}

/// A nested arrival: its request waits for the outermost tail.
#[unsafe(no_mangle)]
extern "C" fn irq_tail_defer(request: u64) {
    if request != 0 {
        RESCHED_PENDING[per_cpu::current_cpu_id() as usize].fetch_or(request, Ordering::Relaxed);
        #[cfg(feature = "neo-test")]
        test_counts::DEFERRED.fetch_add(1, Ordering::Relaxed);
    }
}

/// The outermost entry's one decision, interrupts off, at `irq_depth` 1.
/// `interrupted` is non-zero in its low two bits when ring 3 was interrupted
/// (the timer passes the saved CS, the macro its from-ring-3 flag).
///
/// # Safety
/// `slot` is this entry's own slot, in its frame.
#[unsafe(no_mangle)]
unsafe extern "C" fn irq_tail_decide(request: u64, interrupted: u64, slot: *mut TailSlot) {
    let pending = RESCHED_PENDING[per_cpu::current_cpu_id() as usize].swap(0, Ordering::Relaxed);
    #[cfg(feature = "neo-test")]
    if pending != 0 {
        test_counts::FOLDED.fetch_add(1, Ordering::Relaxed);
    }
    // SAFETY: the caller's.
    let slot = unsafe { &mut *slot };
    // An exit first, and only for the interrupted thread (note 18.1): after
    // `rotate` it would act on the thread just made current.
    // `irq_tail_exits` takes each leg by the entry it names.
    #[cfg(feature = "neo-test-irq-tail-exits")]
    let exit_wanted = || {
        crate::test_harness::irq_tail::exit_allowed(interrupted)
            && super::scheduler::tail_exit_wanted()
    };
    #[cfg(not(feature = "neo-test-irq-tail-exits"))]
    let exit_wanted = super::scheduler::tail_exit_wanted;
    match choose(request, pending, interrupted, exit_wanted) {
        Choice::Exit => {
            #[cfg(feature = "neo-test-irq-tail-exits")]
            crate::test_harness::irq_tail::note_tail_exit(interrupted);
            slot.action = ACTION_EXIT;
        }
        Choice::Tick => super::scheduler::tail_tick(slot),
        Choice::Nothing => {}
    }
    #[cfg(feature = "neo-test")]
    if pending != 0 && slot.action == ACTION_SWITCH {
        test_counts::FOLDED_SWITCHES.fetch_add(1, Ordering::Relaxed);
    }
}

/// After the count is lowered: act on the decision.
///
/// # Safety
/// `slot` is this entry's own slot, written by [`irq_tail_decide`] or left
/// at [`TailSlot::EMPTY`].
#[unsafe(no_mangle)]
unsafe extern "C" fn irq_tail_act(slot: *const TailSlot) {
    // SAFETY: the caller's.
    let slot = unsafe { &*slot };
    match slot.action {
        ACTION_NONE => {}
        ACTION_SWITCH | ACTION_SWITCH_RELEASE1 | ACTION_SWITCH_RELEASE2 => {
            #[cfg(feature = "neo-test")]
            test_counts::SWITCHES.fetch_add(1, Ordering::Relaxed);
            // SAFETY: the decision wrote the slot from `rotate`'s result,
            // with interrupts off since; nothing has run in between.
            unsafe { super::scheduler::tail_switch(slot) }
        }
        ACTION_EXIT => {
            #[cfg(feature = "neo-test")]
            {
                test_counts::EXITS.fetch_add(1, Ordering::Relaxed);
                test_counts::EXIT_DEPTH_MAX
                    .fetch_max(u64::from(per_cpu::irq_depth()), Ordering::Relaxed);
            }
            super::scheduler::exit()
        }
        other => bad_action(other),
    }
}

/// The halts of this rung, through the closed reporter (F0b), each by name.
/// With F0b's kill switch (`fatal-report-via-panic`), F0a's panic.
macro_rules! halt {
    ($kind:ident, $what:expr, $extra:expr) => {{
        #[cfg(not(feature = "fatal-report-via-panic"))]
        {
            let record = crate::fatal::Record::new(crate::fatal::Kind::$kind)
                .with_what($what)
                .with_extra([$extra, 0, 0, 0]);
            crate::fatal::stop(crate::fatal::MARK_MACHINE_FATAL, &record)
        }
        #[cfg(feature = "fatal-report-via-panic")]
        {
            #[cfg(not(feature = "fatal-report-flushes"))]
            crate::log::fatal_report_begins();
            panic!("{}: {}", $what, $extra)
        }
    }};
}

/// A switch wrapper found `irq_depth` non-zero (note 17.3).
#[inline(never)]
#[cold]
pub fn switch_at_depth(depth: u32, wrapper: &'static str) -> ! {
    halt!(SwitchAtDepth, wrapper, u64::from(depth))
}

/// The tail read an action outside 0 to 4 (note 19.1).
#[inline(never)]
#[cold]
fn bad_action(action: u64) -> ! {
    halt!(BadTailAction, "bad interrupt tail action", action)
}

/// Test kernels (note 19.3 item 5): `enable_interrupts` ran inside a
/// handler body. Recorded, not stopped there: a stop from every enable site
/// would put each of their callers on the fatal path. The stub's check on
/// the body's return stops the run and names it.
#[cfg(feature = "neo-test-irq-tail")]
static ENABLED_IN_BODY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// `enable_interrupts` found `irq_depth` non-zero (the `irq_tail`
/// scenarios' kernels).
#[cfg(feature = "neo-test-irq-tail")]
pub fn note_enable_in_body() {
    ENABLED_IN_BODY.store(true, Ordering::Release);
}

/// Test kernels (note 19.3 item 5): a body returned with IF set. Called by
/// the stubs.
#[cfg(feature = "neo-test")]
#[unsafe(no_mangle)]
extern "C" fn irq_body_returned_with_if() -> ! {
    #[cfg(feature = "neo-test-irq-tail")]
    let named = ENABLED_IN_BODY.swap(false, Ordering::AcqRel);
    #[cfg(not(feature = "neo-test-irq-tail"))]
    let named = false;
    let what = if named {
        "interrupts enabled inside a handler body"
    } else {
        "a handler body returned with interrupts enabled"
    };
    halt!(InterruptFlagInBody, what, u64::from(per_cpu::irq_depth()))
}
