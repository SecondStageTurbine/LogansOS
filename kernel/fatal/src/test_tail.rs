// SPDX-License-Identifier: MPL-2.0
//! Test kernels only (the `test-tail` feature; OT-134 note 22.4): what a
//! scenario expects of a fatal entry, the observations made **after** the
//! report, the verdict line, and who may end the run.
//!
//! - A scenario arms an expectation before it provokes the fault: the kind
//!   and vector it expects, and which observers run after the report.
//! - Unarmed, or a different kind or vector: FAIL (`unexpected_trap`).
//! - Only the output's owner writes the exit port for a verdict, after its
//!   walks. A loser publishes and halts. A fault in the reporter itself, on
//!   the owner's CPU, writes a third exit code that carries the slot's
//!   state, never the success code.
//!
//! Without the feature every function here is empty.

#[cfg(not(feature = "test-tail"))]
mod imp {
    use core::sync::atomic::AtomicU32;

    use crate::record::Record;
    use crate::report::{Env, Out};
    use crate::slots::Stage;

    #[inline(always)]
    pub(crate) fn at_stage(_stage: Stage) {}
    #[inline(always)]
    pub(crate) fn after_first_line() {}
    #[inline(always)]
    pub(crate) fn reporter_fault(_env: &Env<'_>, _id: u32, _slot: usize) {}
    #[inline(always)]
    pub(crate) fn loser_published() {}
    #[inline(always)]
    pub(crate) fn verdict(_out: &mut Out, _record: &Record, _slot: usize) {}
    #[inline(always)]
    pub(crate) fn local_verdict(_out: &mut Out, _record: &Record, _slot: usize, _env: &Env<'_>) {}
    #[allow(dead_code)]
    fn _unused(_: &AtomicU32) {}
}

#[cfg(feature = "test-tail")]
mod imp {
    use core::sync::atomic::{
        AtomicBool, AtomicPtr, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering,
    };

    use crate::record::{self, Record};
    use crate::report::{Env, Out};
    use crate::slots::{self, Stage};
    use crate::{screen, uart};

    const EXIT_PORT: u16 = 0xf4;
    /// The harness's exit codes (`test_harness.rs`, xtask).
    pub const EXIT_SUCCESS: u32 = 0x10;
    pub const EXIT_FAILURE: u32 = 0x11;
    /// A fault in the reporter itself on the owner's CPU. Bits 0 and 1: the
    /// slot's final state. Bit 2: the nested word was written.
    pub const EXIT_REPORTER_FAULT: u32 = 0x20;

    /// Observers, as bits (22.4's table).
    pub const OBSERVE_DEVICE_FLUSHES_UNCHANGED: u32 = 1 << 0;
    pub const OBSERVE_STACK_WRITTEN: u32 = 1 << 1;
    pub const OBSERVE_OWNER_ROUTE: u32 = 1 << 2;
    pub const OBSERVE_INFERENCE_GUARD: u32 = 1 << 3;
    pub const OBSERVE_BAND_PIXELS: u32 = 1 << 4;
    pub const OBSERVE_SCREEN_ABSENT: u32 = 1 << 5;
    pub const OBSERVE_UART_DROPPED: u32 = 1 << 6;
    pub const OBSERVE_CANARY: u32 = 1 << 7;
    pub const OBSERVE_ON_STACK: u32 = 1 << 8;
    pub const OBSERVE_EARLY_SET: u32 = 1 << 9;
    /// The entry reported without claiming: after its report the claim
    /// word is still free and its own slot is `READY`.
    pub const OBSERVE_UNCLAIMED: u32 = 1 << 10;

    /// "Any vector" for an expectation.
    pub const ANY_VECTOR: u32 = 0x100;

    static ARMED: AtomicBool = AtomicBool::new(false);
    /// Set only by a non-claiming entry's verdict (`local_verdict`).
    static UNCLAIMED: AtomicBool = AtomicBool::new(false);
    static KIND: AtomicU8 = AtomicU8::new(0);
    static VECTOR: AtomicU32 = AtomicU32::new(ANY_VECTOR);
    static OBSERVERS: AtomicU32 = AtomicU32::new(0);
    static SCENARIO_PTR: AtomicUsize = AtomicUsize::new(0);
    static SCENARIO_LEN: AtomicUsize = AtomicUsize::new(0);

    /// `DeviceFlushesUnchanged`: the kernel's counter and its value at
    /// arming.
    static FLUSH_COUNTER: AtomicPtr<AtomicU64> = AtomicPtr::new(core::ptr::null_mut());
    static FLUSHES_BEFORE: AtomicU64 = AtomicU64::new(0);
    /// `OwnerRoute`: the kernel's "the write was forced" word.
    static FORCED_WORD: AtomicPtr<AtomicBool> = AtomicPtr::new(core::ptr::null_mut());
    /// `StackWritten`: the filled range `[low, top)` of the stack the
    /// report runs on, its fill byte, and the bound the measurement is held
    /// to.
    static FILL_LOW: AtomicU64 = AtomicU64::new(0);
    static FILL_TOP: AtomicU64 = AtomicU64::new(0);
    static FILL_BYTE: AtomicU8 = AtomicU8::new(0);
    static STACK_BOUND: AtomicU64 = AtomicU64::new(0);
    /// `InferenceGuard`: the guard expected in `extra[0]`.
    static GUARD: AtomicU64 = AtomicU64::new(0);
    /// `Canary`: the thread name, the site and the damaged word's index
    /// the record must carry.
    static CANARY_NAME_PTR: AtomicUsize = AtomicUsize::new(0);
    static CANARY_NAME_LEN: AtomicUsize = AtomicUsize::new(0);
    static CANARY_SITE_WORD: AtomicU64 = AtomicU64::new(0);
    /// `OnStack`: the range `[low, top)` the reporter must be running in.
    static ON_STACK_LOW: AtomicU64 = AtomicU64::new(0);
    static ON_STACK_TOP: AtomicU64 = AtomicU64::new(0);

    /// The stage at which the next publication raises `#UD` (0: none), and
    /// the same for the owner's first line.
    static FAULT_AT_STAGE: AtomicU8 = AtomicU8::new(0);
    static FAULT_AFTER_FIRST_LINE: AtomicBool = AtomicBool::new(false);
    /// Losers that published (the owner's scenario can wait for one).
    static LOSERS: AtomicU32 = AtomicU32::new(0);

    /// The scenario's name, for the verdict line.
    pub fn set_scenario(name: &'static str) {
        SCENARIO_PTR.store(name.as_ptr() as usize, Ordering::Relaxed);
        SCENARIO_LEN.store(name.len(), Ordering::Release);
    }

    /// Arm an expectation: the next fatal entry that owns the output must be
    /// of `kind` and `vector` ([`ANY_VECTOR`]: not compared), and the
    /// observers in `observers` run after its report.
    pub fn arm(kind: record::Kind, vector: u32, observers: u32) {
        KIND.store(kind as u8, Ordering::Relaxed);
        VECTOR.store(vector, Ordering::Relaxed);
        OBSERVERS.store(observers, Ordering::Relaxed);
        ARMED.store(true, Ordering::Release);
    }

    /// `DeviceFlushesUnchanged`: `counter` must still read what it reads
    /// now.
    pub fn observe_flushes(counter: &'static AtomicU64) {
        FLUSHES_BEFORE.store(counter.load(Ordering::Acquire), Ordering::Relaxed);
        FLUSH_COUNTER.store(
            counter as *const AtomicU64 as *mut AtomicU64,
            Ordering::Release,
        );
    }

    /// `OwnerRoute`: `forced` must read true after the report.
    pub fn observe_forced(forced: &'static AtomicBool) {
        FORCED_WORD.store(
            forced as *const AtomicBool as *mut AtomicBool,
            Ordering::Release,
        );
    }

    /// `StackWritten`: `[low, top)` was filled with `fill`; the report runs
    /// from `top` down and must write more than nothing and at most `bound`
    /// bytes of it.
    pub fn observe_stack(low: u64, top: u64, fill: u8, bound: u64) {
        FILL_LOW.store(low, Ordering::Relaxed);
        FILL_TOP.store(top, Ordering::Relaxed);
        FILL_BYTE.store(fill, Ordering::Relaxed);
        STACK_BOUND.store(bound, Ordering::Release);
    }

    /// `InferenceGuard`: the guard the record must name.
    pub fn observe_guard(guard: u64) {
        GUARD.store(guard, Ordering::Release);
    }

    /// `Canary`: the record must name thread `name`, detection site `site`
    /// (0: at a context switch, 1: in the timer interrupt) and canary word
    /// `word`.
    pub fn observe_canary(name: &'static str, site: u8, word: u8) {
        CANARY_NAME_PTR.store(name.as_ptr() as usize, Ordering::Relaxed);
        CANARY_NAME_LEN.store(name.len(), Ordering::Relaxed);
        CANARY_SITE_WORD.store(site as u64 | (word as u64) << 8, Ordering::Release);
    }

    /// `OnStack`: the report must run on the stack `[low, top)` (the
    /// canary's stop reports from the timer stack, not from the stack that
    /// overflowed).
    pub fn observe_on_stack(low: u64, top: u64) {
        ON_STACK_LOW.store(low, Ordering::Relaxed);
        ON_STACK_TOP.store(top, Ordering::Release);
    }

    /// Whether the record's name is the expected one.
    #[inline(never)]
    fn name_matches(record: &Record) -> bool {
        let len = CANARY_NAME_LEN.load(Ordering::Relaxed);
        let want = CANARY_NAME_PTR.load(Ordering::Relaxed) as *const u8;
        if record.words[record::W_NAME_LEN] != len as u64 || len > record::MAX_STRING {
            return false;
        }
        let got = record.words[record::W_NAME_PTR] as *const u8;
        let mut i = 0;
        while i < len {
            // SAFETY: both are `&'static str`s of length `len`.
            if unsafe { *got.add(i) != *want.add(i) } {
                return false;
            }
            i += 1;
        }
        true
    }

    /// The next slot publication raises `#UD` at `stage`.
    pub fn fault_at_stage(stage: Stage) {
        FAULT_AT_STAGE.store(stage as u8, Ordering::Release);
    }

    /// The owner raises `#UD` after its report's first line.
    pub fn fault_after_first_line() {
        FAULT_AFTER_FIRST_LINE.store(true, Ordering::Release);
    }

    /// Losers that have published.
    pub fn losers() -> u32 {
        LOSERS.load(Ordering::Acquire)
    }

    #[inline(always)]
    fn raise_ud() {
        // SAFETY: the fault is the test.
        unsafe { core::arch::asm!("ud2", options(nomem, nostack)) };
    }

    #[inline(always)]
    fn exit(code: u32) {
        // SAFETY: the test machine's exit port.
        unsafe {
            core::arch::asm!("out dx, eax", in("dx") EXIT_PORT, in("eax") code, options(nomem, nostack, preserves_flags))
        };
    }

    pub(crate) fn at_stage(stage: Stage) {
        if FAULT_AT_STAGE
            .compare_exchange(stage as u8, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            raise_ud();
        }
    }

    pub(crate) fn after_first_line() {
        if FAULT_AFTER_FIRST_LINE.swap(false, Ordering::AcqRel) {
            raise_ud();
        }
    }

    /// The nested path's last step. On the owner's CPU the run ends here
    /// with the reporter-fault code and the slot's state; anywhere else
    /// nothing is written (the owner ends the run).
    pub(crate) fn reporter_fault(env: &Env<'_>, id: u32, slot: usize) {
        if env.claim.load(Ordering::Acquire) != id {
            return;
        }
        let nested = (slots::nested(slot) != 0) as u32;
        exit(EXIT_REPORTER_FAULT | (slots::state(slot) as u32 & 3) | nested << 2);
    }

    /// A loser has published. It writes nothing: only the owner may end the
    /// run. (`loser-exits` is 22.7 group 4e's control.)
    pub(crate) fn loser_published() {
        LOSERS.fetch_add(1, Ordering::AcqRel);
        #[cfg(feature = "loser-exits")]
        exit(EXIT_SUCCESS);
    }

    /// Bytes of the filled stack the report has written, from the top down
    /// (0: nothing was filled). A measurement of one run, not a bound.
    #[inline(never)]
    fn stack_written() -> u64 {
        let low = FILL_LOW.load(Ordering::Relaxed);
        let top = FILL_TOP.load(Ordering::Relaxed);
        let fill = FILL_BYTE.load(Ordering::Relaxed);
        if low == 0 || top <= low {
            return 0;
        }
        let mut at = low;
        // SAFETY: the range the scenario filled, on a stack that stays
        // mapped; a bounded scan.
        while at < top && unsafe { (at as *const u8).read_volatile() } == fill {
            at += 1;
        }
        // 22.7 group 8's control: an injected measurement excess.
        if cfg!(feature = "measure-excess") {
            return top - at + 0x1_0000;
        }
        top - at
    }

    fn fail(out: &mut Out, reason: &[u8]) {
        out.put_str(b"NEO_TEST/1 event=FAIL name=");
        put_scenario(out);
        out.put_str(b" reason=");
        out.put_str(reason);
        out.put_str(b"\n");
        exit(EXIT_FAILURE);
    }

    fn put_scenario(out: &mut Out) {
        let len = SCENARIO_LEN.load(Ordering::Acquire);
        let ptr = SCENARIO_PTR.load(Ordering::Relaxed) as *const u8;
        let len = if len > 64 { 64 } else { len };
        let mut i = 0;
        while i < len {
            // SAFETY: one `&'static str` (`set_scenario`); `i < len`.
            out.put_byte(unsafe { *ptr.add(i) });
            i += 1;
        }
    }

    /// A non-claiming entry (the terminal NMI) that printed with nobody
    /// owning the output. It gives the verdict only when the scenario armed
    /// an expectation for exactly this kind; otherwise the CPU halts and the
    /// machine, and the scenario, go on.
    pub(crate) fn local_verdict(out: &mut Out, record: &Record, slot: usize, env: &Env<'_>) {
        if ARMED.load(Ordering::Acquire) && KIND.load(Ordering::Relaxed) == record.kind() {
            UNCLAIMED.store(
                env.claim.load(Ordering::Acquire) == crate::NO_OWNER
                    && slots::state(slot) == slots::READY,
                Ordering::Release,
            );
            verdict(out, record, slot);
        }
    }

    /// The owner's last step: compare the record with the expectation, run
    /// the armed observers (fixed, direct, bounded reads made after the
    /// report), print the verdict and end the run.
    #[inline(never)]
    pub(crate) fn verdict(out: &mut Out, record: &Record, slot: usize) {
        // 22.7 group 5: the report above ran with a transmitter that never
        // read as ready; the verdict below must reach the runner.
        let dropped = uart::dropped();
        uart::set_never_ready_for_test(false);
        if !ARMED.load(Ordering::Acquire) {
            return fail(out, b"unexpected_trap");
        }
        let vector = VECTOR.load(Ordering::Relaxed);
        let got = match record.vector() {
            Some(v) => v as u32,
            None => ANY_VECTOR,
        };
        if record.kind() != KIND.load(Ordering::Relaxed) || (vector != ANY_VECTOR && vector != got)
        {
            return fail(out, b"unexpected_trap");
        }
        let observers = OBSERVERS.load(Ordering::Relaxed);
        let mut written = 0;
        if observers & OBSERVE_DEVICE_FLUSHES_UNCHANGED != 0 {
            let counter = FLUSH_COUNTER.load(Ordering::Acquire);
            // SAFETY: a `&'static AtomicU64` (`observe_flushes`), or null.
            let now = if counter.is_null() {
                u64::MAX
            } else {
                unsafe { (*counter).load(Ordering::Acquire) }
            };
            if now != FLUSHES_BEFORE.load(Ordering::Relaxed) {
                return fail(out, b"device_flush_during_report");
            }
        }
        if observers & OBSERVE_STACK_WRITTEN != 0 {
            written = stack_written();
            let bound = STACK_BOUND.load(Ordering::Acquire);
            if written == 0 {
                return fail(out, b"stack_not_measured");
            }
            if written > bound {
                out.put_str(b"[ fatal ] measured=");
                out.put_hex(written);
                out.put_str(b" bound=");
                out.put_hex(bound);
                out.put_str(b"\n");
                return fail(out, b"measured_above_bound");
            }
        }
        if observers & OBSERVE_OWNER_ROUTE != 0 {
            let forced = FORCED_WORD.load(Ordering::Acquire);
            // SAFETY: a `&'static AtomicBool` (`observe_forced`), or null.
            if forced.is_null() || !unsafe { (*forced).load(Ordering::Acquire) } {
                return fail(out, b"owner_route_not_forced");
            }
        }
        if observers & OBSERVE_INFERENCE_GUARD != 0
            && record.words[record::W_EXTRA] != GUARD.load(Ordering::Acquire)
        {
            return fail(out, b"guard_mismatch");
        }
        if observers & OBSERVE_CANARY != 0
            && (record.words[record::W_DETAIL] & 0xffff != CANARY_SITE_WORD.load(Ordering::Acquire)
                || !name_matches(record))
        {
            return fail(out, b"canary_record_mismatch");
        }
        if observers & OBSERVE_ON_STACK != 0 {
            let rsp: u64;
            // SAFETY: reads the stack pointer.
            unsafe { core::arch::asm!("mov {}, rsp", out(reg) rsp, options(nomem, nostack)) };
            if rsp < ON_STACK_LOW.load(Ordering::Relaxed)
                || rsp >= ON_STACK_TOP.load(Ordering::Acquire)
            {
                return fail(out, b"not_on_the_expected_stack");
            }
        }
        let (stores, skips, early_read) = screen::witness();
        if observers & OBSERVE_BAND_PIXELS != 0 && stores == 0 {
            return fail(out, b"band_not_drawn");
        }
        if observers & OBSERVE_SCREEN_ABSENT != 0 {
            if early_read {
                return fail(out, b"geometry_read_before_ready");
            }
            if stores != 0 || skips != 1 {
                return fail(out, b"screen_not_absent");
            }
        }
        if observers & OBSERVE_UART_DROPPED != 0 && dropped == 0 {
            return fail(out, b"uart_never_dropped");
        }
        if observers & OBSERVE_EARLY_SET != 0 && slot != slots::EARLY {
            return fail(out, b"not_the_early_set");
        }
        if observers & OBSERVE_UNCLAIMED != 0 && !UNCLAIMED.load(Ordering::Acquire) {
            return fail(out, b"claimed_the_output");
        }
        out.put_str(b"NEO_TEST/1 event=PASS name=");
        put_scenario(out);
        out.put_str(b" fatal=reported observers=");
        out.put_hex(observers as u64);
        out.put_str(b" stack_written=");
        out.put_hex(written);
        out.put_str(b" glyph_stores=");
        out.put_hex(stores as u64);
        out.put_str(b" uart_dropped=");
        out.put_hex(dropped as u64);
        out.put_str(b" slot=");
        out.put_hex(slot as u64);
        out.put_str(b"\n");
        exit(EXIT_SUCCESS);
    }
}

#[cfg(feature = "test-tail")]
pub use imp::{
    ANY_VECTOR, EXIT_FAILURE, EXIT_REPORTER_FAULT, EXIT_SUCCESS, OBSERVE_BAND_PIXELS,
    OBSERVE_CANARY, OBSERVE_DEVICE_FLUSHES_UNCHANGED, OBSERVE_EARLY_SET, OBSERVE_INFERENCE_GUARD,
    OBSERVE_ON_STACK, OBSERVE_OWNER_ROUTE, OBSERVE_SCREEN_ABSENT, OBSERVE_STACK_WRITTEN,
    OBSERVE_UART_DROPPED, OBSERVE_UNCLAIMED, arm, fault_after_first_line, fault_at_stage, losers,
    observe_canary, observe_flushes, observe_forced, observe_guard, observe_on_stack,
    observe_stack, set_scenario,
};
pub(crate) use imp::{
    after_first_line, at_stage, local_verdict, loser_published, reporter_fault, verdict,
};
