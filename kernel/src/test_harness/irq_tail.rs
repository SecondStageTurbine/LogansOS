// SPDX-License-Identifier: MPL-2.0
//! OT-134 P0b's scenarios (note 17.9 items 1, 3, 9; 19.3 items 5, 6; 21; the
//! PM's ruling on a panic inside a handler body). Each is one feature:
//!
//! - `irq_tail_nested`: a timer arrival nested in the reschedule IPI's body
//!   decides nothing; the outer tail acts on its request once. Control
//!   `irq-tail-off`: the nested timer switches inside the body.
//! - `irq_tail_switch_yield`, `_exit`, `_park`: a handler body that yields,
//!   exits or parks stops at the switch wrapper's assertion, by name. Control
//!   `irq-tail-off`: no assertion; the body's switch goes through.
//! - `irq_tail_if`: a guard whose saved flag is forced to 1, dropped inside a
//!   handler body, executes an enable; the stub's check on the body's return
//!   stops the run, naming `enable_interrupts`'s record of it ("interrupts
//!   enabled inside a handler body"); with that record off
//!   (`irq-tail-enable-unchecked`) the same check stops it unnamed ("a
//!   handler body returned with interrupts enabled").
//!   Control `irq-tail-off`: neither check exists; the enable goes through.
//! - `irq_tail_panic`: a panic inside a handler body with a block log sink
//!   holding staged lines does not drain it. Control
//!   `panic-flush-in-interrupt`: the drain runs inside the interrupt.
//! - `irq_tail_refuse`: a ring-3 interrupt's saved return address made
//!   non-canonical; the refusal kills the process at `irq_depth` 0 and a
//!   second process runs. Control `neo-test-irq-tail-lower-late`: the count
//!   is lowered after the return check and the kill stops at the exit's
//!   wrapper assertion.
//! - `irq_tail_exits`: each of timer and reschedule IPI, times a dying
//!   process and a force-killed one, ends a ring-3 thread from the tail, at
//!   `irq_depth` 0 and on the thread's own stack. Control `irq-tail-off`: the
//!   exits are taken inside the bodies, at depth 1.

#![allow(dead_code)] // each scenario uses its own part

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use super::{SCENARIO, fail, pass};
use crate::serial_println;

/// What the reschedule IPI's body does when a test thread raises the vector
/// with `int` (it then interrupted ring 0). One shot.
pub const MODE_NONE: u32 = 0;
pub const MODE_NESTED: u32 = 1;
pub const MODE_YIELD: u32 = 2;
pub const MODE_EXIT: u32 = 3;
pub const MODE_PARK: u32 = 4;
pub const MODE_IF_ENABLE: u32 = 5;
pub const MODE_PANIC: u32 = 6;

static MODE: AtomicU32 = AtomicU32::new(MODE_NONE);

const TIMER_VECTOR: u8 = crate::arch::x86_64::pic::PIC_VECTOR_BASE;

/// Raise the reschedule IPI's vector on this CPU, with `mode` armed.
fn raise(mode: u32) {
    MODE.store(mode, Ordering::Release);
    // SAFETY: a software interrupt through the installed gate; the body
    // runs with IF=0 and returns here (unless the mode stops the machine).
    unsafe { core::arch::asm!("int 0xfd") };
}

/// Called by both converted bodies (and by main's bodies with
/// `irq-tail-off`). `entry`: 0 the timer, 1 the reschedule IPI.
pub fn in_body(entry: u8, interrupted: u64) {
    if interrupted & 3 != 0 {
        ring3(entry);
        return;
    }
    if entry != 1 {
        return;
    }
    match MODE.swap(MODE_NONE, Ordering::AcqRel) {
        MODE_NESTED => nested(),
        MODE_YIELD => crate::sched::yield_now(),
        MODE_EXIT => crate::sched::exit(),
        MODE_PARK => park(),
        #[cfg(feature = "neo-test-irq-tail-if")]
        MODE_IF_ENABLE => if_enable(),
        MODE_PANIC => panic!("irq_tail_panic: a panic inside a handler body"),
        _ => {}
    }
}

// ---------------------------------------------------------------- nested

/// The other thread on this CPU, which the outer tail switches to.
static B_ARMED: AtomicBool = AtomicBool::new(false);
static B_RAN: AtomicU64 = AtomicU64::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
/// What the nested check found, as a reason (0: fine).
static NESTED_FAULT: AtomicU32 = AtomicU32::new(0);
static NESTED_DONE: AtomicBool = AtomicBool::new(false);

fn identity() -> (u64, u64, u64) {
    let tid = crate::arch::x86_64::per_cpu::current_thread_id();
    let (frame, flags) = x86_64::registers::control::Cr3::read();
    let cr3 = frame.start_address().as_u64() | flags.bits();
    // SAFETY: this CPU's own word; interrupts are off.
    let rsp0 = unsafe {
        *crate::arch::x86_64::per_cpu::current_per_cpu()
            .kernel_rsp
            .get()
    };
    (tid, cr3, rsp0)
}

fn req_tick() -> u64 {
    #[cfg(not(feature = "irq-tail-off"))]
    {
        crate::sched::irq_tail::REQ_TICK
    }
    #[cfg(feature = "irq-tail-off")]
    {
        0
    }
}

fn pending() -> u64 {
    #[cfg(not(feature = "irq-tail-off"))]
    {
        crate::sched::irq_tail::pending_for_test()
    }
    #[cfg(feature = "irq-tail-off")]
    {
        0
    }
}

/// Inside the reschedule IPI's body: a timer arrival nested in it.
fn nested() {
    let before = identity();
    let ran = B_RAN.load(Ordering::Acquire);
    // SAFETY: the timer's gate; its body nests below this one.
    unsafe { core::arch::asm!("int {v}", v = const TIMER_VECTOR) };
    let after = identity();
    let fault = if B_RAN.load(Ordering::Acquire) != ran {
        1 // the other thread ran inside the nested arrival: it switched
    } else if before != after {
        2 // current thread, CR3 or the ring-0 stack changed
    } else if x86_64::instructions::interrupts::are_enabled() {
        3
    } else if cfg!(not(feature = "irq-tail-off")) && pending() != req_tick() {
        4 // the request was not deferred
    } else {
        0
    };
    NESTED_FAULT.store(fault, Ordering::Release);
}

extern "C" fn nested_other() -> ! {
    while !STOP.load(Ordering::Acquire) {
        if B_ARMED.load(Ordering::Acquire) {
            B_RAN.fetch_add(1, Ordering::AcqRel);
        }
        crate::sched::yield_now();
    }
    crate::sched::exit();
}

extern "C" fn nested_thread() -> ! {
    #[cfg(not(feature = "irq-tail-off"))]
    let (deferred, folded, switched) = counts();
    crate::arch::x86_64::disable_interrupts();
    B_ARMED.store(true, Ordering::Release);
    raise(MODE_NESTED);
    // Back from the outer tail, which switched away and back.
    let ran_after = B_RAN.load(Ordering::Acquire);
    crate::arch::x86_64::enable_interrupts();
    let fault = NESTED_FAULT.load(Ordering::Acquire);
    if fault != 0 {
        fail_reason("nested_fault", u64::from(fault));
    }
    #[cfg(not(feature = "irq-tail-off"))]
    {
        let (d, f, s) = counts();
        if d - deferred != 1 || f - folded != 1 || s - switched != 1 {
            serial_println!(
                "NEO_TEST/1 event=FAIL name={} reason=nested_counts deferred={} folded={} folded_switches={}",
                SCENARIO,
                d - deferred,
                f - folded,
                s - switched
            );
            super::debug_exit(super::EXIT_FAILURE);
        }
        if pending() != 0 {
            fail("reason=pending_left_set");
        }
    }
    if ran_after == 0 {
        fail("reason=outer_tail_did_not_switch");
    }
    NESTED_DONE.store(true, Ordering::Release);
    crate::sched::exit();
}

#[cfg(not(feature = "irq-tail-off"))]
fn counts() -> (u64, u64, u64) {
    use crate::sched::irq_tail::test_counts as c;
    (
        c::DEFERRED.load(Ordering::Acquire),
        c::FOLDED.load(Ordering::Acquire),
        c::FOLDED_SWITCHES.load(Ordering::Acquire),
    )
}

fn fail_reason(reason: &str, value: u64) -> ! {
    serial_println!(
        "NEO_TEST/1 event=FAIL name={} reason={} value={}",
        SCENARIO,
        reason,
        value
    );
    super::debug_exit(super::EXIT_FAILURE)
}

fn place(name: &'static str, entry: extern "C" fn() -> !, cpu: u32) {
    let thread = crate::sched::thread::Thread::new(name, entry);
    if crate::sched::scheduler::place_thread_on_cpu(thread, cpu).is_err() {
        fail("reason=thread_not_placed");
    }
}

fn wait_ticks(ticks: u64, done: impl Fn() -> bool) -> bool {
    let start = crate::arch::x86_64::timer::TICKS.load(Ordering::Acquire);
    while !done() {
        if crate::arch::x86_64::timer::TICKS
            .load(Ordering::Acquire)
            .wrapping_sub(start)
            > ticks
        {
            return false;
        }
        crate::sched::yield_now();
    }
    true
}

pub fn run_nested() -> ! {
    place("irq-tail-other", nested_other, 0);
    place("irq-tail-nested", nested_thread, 0);
    let done = wait_ticks(1000, || NESTED_DONE.load(Ordering::Acquire));
    STOP.store(true, Ordering::Release);
    if !done {
        fail("reason=nested_thread_never_finished");
    }
    pass("nested_arrival=deferred outer_tail=folded_once identity=unchanged if=off")
}

// ------------------------------------------------- the three wrappers

static PARK_TOKEN: crate::sync::SwitchMutex<Option<crate::sched::ThreadWakeToken>> =
    crate::sync::SwitchMutex::new(None);

fn park() {
    let _ = crate::sched::block_current_with_token_and_guard(PARK_TOKEN.lock(), |slot, token| {
        *slot = Some(token);
    });
}

static SWITCHER_SURVIVED: AtomicBool = AtomicBool::new(false);

fn switch_mode() -> u32 {
    if cfg!(feature = "neo-test-irq-tail-switch-yield") {
        MODE_YIELD
    } else if cfg!(feature = "neo-test-irq-tail-switch-exit") {
        MODE_EXIT
    } else {
        MODE_PARK
    }
}

extern "C" fn switcher() -> ! {
    #[cfg(not(feature = "irq-tail-off"))]
    neo_fatal::test_tail::arm(
        crate::fatal::Kind::SwitchAtDepth,
        neo_fatal::test_tail::ANY_VECTOR,
        0,
    );
    raise(switch_mode());
    SWITCHER_SURVIVED.store(true, Ordering::Release);
    crate::sched::exit();
}

/// Each control reaches a real switch: a ready thread for the yield, the
/// exit's own (the idle thread at worst), a park.
pub fn run_switch() -> ! {
    place("irq-tail-other", nested_other, 0);
    place("irq-tail-switcher", switcher, 0);
    let _ = wait_ticks(500, || SWITCHER_SURVIVED.load(Ordering::Acquire));
    STOP.store(true, Ordering::Release);
    fail("reason=switch_in_a_handler_body_was_not_stopped")
}

// ---------------------------------------------------- interrupt flag

#[cfg(feature = "neo-test-irq-tail-if")]
static IF_LOCK: crate::sync::IrqSafeMutex<u32> = crate::sync::IrqSafeMutex::new(0);
static IF_SURVIVED: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "neo-test-irq-tail-if")]
fn if_enable() {
    // A guard whose saved flag says 1, made and dropped inside the window:
    // its drop executes an actual enable.
    let guard = IF_LOCK.lock_with_saved_if_for_test();
    drop(guard);
}

extern "C" fn if_thread() -> ! {
    #[cfg(not(feature = "irq-tail-off"))]
    neo_fatal::test_tail::arm(
        crate::fatal::Kind::InterruptFlagInBody,
        neo_fatal::test_tail::ANY_VECTOR,
        0,
    );
    raise(MODE_IF_ENABLE);
    IF_SURVIVED.store(true, Ordering::Release);
    crate::sched::exit();
}

pub fn run_if() -> ! {
    place("irq-tail-if", if_thread, 0);
    let _ = wait_ticks(500, || IF_SURVIVED.load(Ordering::Acquire));
    fail("reason=enable_in_a_handler_body_was_not_stopped")
}

// ------------------------------------------------------- panic in a body

#[cfg(feature = "neo-test-irq-tail-panic")]
static FLUSHES_BEFORE: AtomicU64 = AtomicU64::new(u64::MAX);
#[cfg(feature = "neo-test-irq-tail-panic")]
static STAGED_BEFORE: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "neo-test-irq-tail-panic")]
extern "C" fn panicker() -> ! {
    raise(MODE_PANIC);
    fail("reason=panic_returned");
}

/// A virtio-blk sink on disk 0 with lines staged, then a panic inside the
/// reschedule IPI's body (verdict in the panic path).
#[cfg(feature = "neo-test-irq-tail-panic")]
pub fn run_panic() -> ! {
    use crate::log::block_sink::{BlockDeviceLogSink, DEFAULT_REGION_OFFSET, DEFAULT_REGION_SIZE};
    let Some(device) = crate::drivers::block::get_device(0) else {
        fail("reason=no_sink_disk");
    };
    let sink = BlockDeviceLogSink::new(device, DEFAULT_REGION_OFFSET, DEFAULT_REGION_SIZE)
        .unwrap_or_else(|_| fail("reason=sink_geometry"));
    if sink.install().is_err() {
        fail("reason=sink_install");
    }
    let empty = crate::log::block_sink::debug_staging_free().unwrap_or(0);
    // Lines staged and not yet written: from a stage-only section.
    let stage_only = crate::log::enter_stage_only();
    serial_println!("irq_tail_panic: a line staged before the panic");
    crate::log::leave_stage_only(stage_only);
    let free = crate::log::block_sink::debug_staging_free().unwrap_or(0);
    STAGED_BEFORE.store(empty.saturating_sub(free) as u64, Ordering::Release);
    FLUSHES_BEFORE.store(
        crate::log::block_sink::device_flushes_for_test().load(Ordering::Acquire),
        Ordering::Release,
    );
    place("irq-tail-panicker", panicker, 0);
    let _ = wait_ticks(500, || false);
    fail("reason=panicker_never_panicked")
}

/// The panic path, after its drain.
#[cfg(feature = "neo-test-irq-tail-panic")]
pub fn panic_verdict(info: &core::panic::PanicInfo) {
    let mut message = alloc::string::String::new();
    let _ = core::fmt::Write::write_fmt(&mut message, format_args!("{}", info.message()));
    let refused = crate::log::block_sink::PANIC_DRAINS_REFUSED_IN_IRQ.load(Ordering::Acquire);
    let flushes = crate::log::block_sink::device_flushes_for_test().load(Ordering::Acquire);
    let before = FLUSHES_BEFORE.load(Ordering::Acquire);
    let staged = STAGED_BEFORE.load(Ordering::Acquire);
    serial_println!(
        "irq_tail_panic: named={} refused={} flushes_before={} flushes_after={} staged_before={}",
        message.starts_with("irq_tail_panic:"),
        refused,
        before,
        flushes,
        staged
    );
    if message.starts_with("irq_tail_panic:") && refused == 1 && flushes == before && staged > 0 {
        serial_println!(
            "NEO_TEST/1 event=PASS name={} expected_panic=in_handler_body drain_refused=1 device_flushes_unchanged=1",
            SCENARIO
        );
        // Not `debug_exit`: its `log::flush` would drain from here.
        super::write_debug_exit_port(super::EXIT_SUCCESS);
        crate::arch::halt_forever();
    }
}

// ------------------------------------------------------ ring 3: refusal

/// The pid whose next ring-3 interrupt gets the non-canonical return
/// address (0: none).
static REFUSE_PID: AtomicU64 = AtomicU64::new(0);
/// `irq_depth` read by the refusal's kill, plus one (0: not reached).
static REFUSED_DEPTH: AtomicU64 = AtomicU64::new(0);
/// A non-canonical user address: bit 47 set, 63..48 clear.
const NON_CANONICAL: u64 = 0x0000_8000_dead_0000;

fn ring3(_entry: u8) {
    #[cfg(feature = "neo-test-irq-tail-exits")]
    exits_ring3(_entry);
    let target = REFUSE_PID.load(Ordering::Acquire);
    if target == 0 || current_pid() != target {
        return;
    }
    if REFUSE_PID
        .compare_exchange(target, 0, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    // The frame of an entry from ring 3 sits at the top of the thread's
    // kernel stack (the CPU pushes it there for the macro's entries; the
    // timer's stub copies it there): RIP is its lowest word.
    // SAFETY: this CPU's own word; the frame is this thread's.
    unsafe {
        let top = *crate::arch::x86_64::per_cpu::current_per_cpu()
            .kernel_rsp
            .get();
        core::ptr::write_volatile((top - 40) as *mut u64, NON_CANONICAL);
    }
}

fn current_pid() -> u64 {
    u64::from(crate::sched::current_pid().0)
}

/// From `user_return_rip_refused_rust`, before the kill.
pub fn note_refused() {
    let depth = crate::arch::x86_64::per_cpu::irq_depth();
    REFUSED_DEPTH.store(u64::from(depth) + 1, Ordering::Release);
}

fn run_probe(suffix: &str, name: &'static str, arm: impl FnOnce(u64)) -> i32 {
    use crate::sched::{self, process};
    let bytes = crate::find_module_by_path_suffix(suffix)
        .unwrap_or_else(|| fail("reason=probe_module_missing"));
    let pid = process::spawn_user(name, bytes, &[]).unwrap_or_else(|_| fail("reason=spawn"));
    arm(u64::from(pid.0));
    let start = crate::arch::x86_64::timer::TICKS.load(Ordering::Acquire);
    while process::any_user_process() {
        if crate::arch::x86_64::timer::TICKS
            .load(Ordering::Acquire)
            .wrapping_sub(start)
            > 3000
        {
            #[cfg(feature = "neo-test-irq-tail-exits")]
            serial_println!(
                "irq_tail: never exited: seen={} by={:?} forced={} cpu0pid={} ring3_ticks={}",
                EXIT_SEEN.load(Ordering::Acquire),
                [
                    EXIT_BY[0][0].load(Ordering::Acquire),
                    EXIT_BY[0][1].load(Ordering::Acquire),
                    EXIT_BY[1][0].load(Ordering::Acquire),
                    EXIT_BY[1][1].load(Ordering::Acquire)
                ],
                crate::sched::process::forced_kill_in_flight(),
                crate::arch::x86_64::per_cpu::PER_CPU[0]
                    .current_pid
                    .load(Ordering::Acquire),
                RING3_TICKS.load(Ordering::Acquire)
            );
            fail("reason=probe_never_exited");
        }
        sched::yield_now();
        sched::reap();
    }
    process::take_spawned_exit_code(pid).unwrap_or(255)
}

pub fn run_refuse() -> ! {
    let code = run_probe("/neo-fault-probe", "fault-probe-spin", |pid| {
        REFUSE_PID.store(pid, Ordering::Release);
    });
    let depth = REFUSED_DEPTH.load(Ordering::Acquire);
    serial_println!(
        "irq_tail_refuse: exit code {} depth at the kill {}",
        code,
        depth.wrapping_sub(1)
    );
    if depth == 0 {
        fail("reason=refusal_not_reached");
    }
    if depth != 1 {
        fail_reason("refused_at_depth", depth - 1);
    }
    // 128 + SIGSEGV: the refusal kills as a #GP.
    if code != 139 {
        fail_reason("wrong_exit_code", code as u64);
    }
    let ok = run_probe("/neo-fault-probe-ok", "fault-probe-ok", |_| {});
    if ok != 0 {
        fail_reason("second_process", ok as u64);
    }
    pass("refused_return=killed irq_depth_at_kill=0 second_process_exit=0")
}

// ------------------------------------------------------ ring 3: exits

/// Which entry may take an exit (the other's exit check is ignored), so
/// each leg is taken by the entry it names: 1 the timer, 2 the IPI.
#[cfg(feature = "neo-test-irq-tail-exits")]
static EXIT_VIA: AtomicU32 = AtomicU32::new(0);
#[cfg(feature = "neo-test-irq-tail-exits")]
static EXIT_PID: AtomicU64 = AtomicU64::new(0);
/// Exits of the target taken by `sched::exit`, and the largest
/// `irq_depth` (plus one) and the off-stack count seen there.
#[cfg(feature = "neo-test-irq-tail-exits")]
static EXIT_SEEN: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "neo-test-irq-tail-exits")]
static EXIT_DEPTH: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "neo-test-irq-tail-exits")]
static EXIT_OFF_STACK: AtomicU64 = AtomicU64::new(0);
/// By [entry][reason]: entry 0 timer, 1 IPI; reason 0 dying, 1 killed.
#[cfg(feature = "neo-test-irq-tail-exits")]
pub static EXIT_BY: [[AtomicU64; 2]; 2] = [const { [const { AtomicU64::new(0) }; 2] }; 2];

/// The tail's exit query, filtered by the leg's entry (`irq_tail_decide`).
#[cfg(all(feature = "neo-test-irq-tail-exits", not(feature = "irq-tail-off")))]
pub fn exit_allowed(interrupted: u64) -> bool {
    let timer = interrupted & 3 == 3;
    match EXIT_VIA.load(Ordering::Acquire) {
        1 => timer,
        2 => !timer,
        _ => true,
    }
}

/// The tail chose an exit (`irq_tail_decide`).
#[cfg(all(feature = "neo-test-irq-tail-exits", not(feature = "irq-tail-off")))]
pub fn note_tail_exit(interrupted: u64) {
    let entry = usize::from(interrupted & 3 != 3);
    let reason = usize::from(!crate::sched::process::current_is_dying());
    EXIT_BY[entry][reason].fetch_add(1, Ordering::AcqRel);
}

#[cfg(feature = "neo-test-irq-tail-exits")]
static RING3_TICKS: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "neo-test-irq-tail-exits")]
fn exits_ring3(entry: u8) {
    if entry == 0 && current_pid() == EXIT_PID.load(Ordering::Acquire) {
        RING3_TICKS.fetch_add(1, Ordering::AcqRel);
    }
}

/// At the top of `sched::exit`, for the target's thread.
#[cfg(feature = "neo-test-irq-tail-exits")]
pub fn at_exit() {
    let target = EXIT_PID.load(Ordering::Acquire);
    if target == 0 || current_pid() != target {
        return;
    }
    EXIT_SEEN.fetch_add(1, Ordering::AcqRel);
    let depth = crate::arch::x86_64::per_cpu::irq_depth();
    EXIT_DEPTH.fetch_max(u64::from(depth) + 1, Ordering::AcqRel);
    let rsp: u64;
    // SAFETY: reads the stack pointer.
    unsafe { core::arch::asm!("mov {}, rsp", out(reg) rsp, options(nomem, nostack)) };
    let floor = crate::sched::current_stack_floor_for_test();
    let top = floor + crate::sched::thread::STACK_SIZE as u64;
    if floor == 0 || rsp <= floor || rsp >= top {
        EXIT_OFF_STACK.fetch_add(1, Ordering::AcqRel);
    }
}

/// The other CPU's part of a leg: once the target runs on CPU 0, kill it
/// (or begin its retire), then keep interrupting CPU 0 until it is gone.
#[cfg(feature = "neo-test-irq-tail-exits")]
static LEG_DYING: AtomicBool = AtomicBool::new(false);
/// The leg the killer is asked to run, and the last one finished.
#[cfg(feature = "neo-test-irq-tail-exits")]
static LEG_GO: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "neo-test-irq-tail-exits")]
static LEG_DONE: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "neo-test-irq-tail-exits")]
static KILLER_STOP: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "neo-test-irq-tail-exits")]
extern "C" fn killer() -> ! {
    use crate::arch::x86_64::per_cpu::PER_CPU;
    let mut ran = 0;
    while !KILLER_STOP.load(Ordering::Acquire) {
        let go = LEG_GO.load(Ordering::Acquire);
        if go == ran {
            crate::sched::yield_now();
            continue;
        }
        ran = go;
        let target = EXIT_PID.load(Ordering::Acquire);
        // Wait until the target is what CPU 0 runs.
        while PER_CPU[0].current_pid.load(Ordering::Acquire) != target {
            core::hint::spin_loop();
        }
        let pid = crate::sched::process::ProcessId(target as u32);
        if LEG_DYING.load(Ordering::Acquire) {
            crate::sched::process::begin_retire_for_test(pid, 77);
        } else {
            let _ = crate::sched::process::terminate(pid);
        }
        while LEG_DONE.load(Ordering::Acquire) < go {
            crate::arch::x86_64::apic::send_reschedule_ipi(0);
            for _ in 0..200_000 {
                core::hint::spin_loop();
            }
        }
    }
    crate::sched::exit();
}

/// One leg: returns whether the tail took the target's exit by `via` for
/// `dying`, and fails on any exit at non-zero depth or off its stack.
#[cfg(feature = "neo-test-irq-tail-exits")]
fn leg(via: u32, dying: bool) -> bool {
    let entry = usize::from(via == 2);
    let reason = usize::from(!dying);
    #[cfg(not(feature = "irq-tail-off"))]
    let before = EXIT_BY[entry][reason].load(Ordering::Acquire);
    #[cfg(feature = "irq-tail-off")]
    let before = 0;
    let seen = EXIT_SEEN.load(Ordering::Acquire);
    EXIT_VIA.store(via, Ordering::Release);
    LEG_DYING.store(dying, Ordering::Release);
    let generation = LEG_GO.load(Ordering::Acquire) + 1;
    let _ = run_probe("/neo-fault-probe", "fault-probe-spin", |pid| {
        EXIT_PID.store(pid, Ordering::Release);
        LEG_GO.store(generation, Ordering::Release);
    });
    LEG_DONE.store(generation, Ordering::Release);
    let depth = EXIT_DEPTH.load(Ordering::Acquire);
    if depth > 1 {
        fail_reason("exit_at_depth", depth - 1);
    }
    if EXIT_OFF_STACK.load(Ordering::Acquire) != 0 {
        fail("reason=exit_off_the_thread_stack");
    }
    let _ = (entry, reason);
    #[cfg(not(feature = "irq-tail-off"))]
    let after = EXIT_BY[entry][reason].load(Ordering::Acquire);
    #[cfg(feature = "irq-tail-off")]
    let after = EXIT_SEEN.load(Ordering::Acquire) - seen;
    after > before && EXIT_SEEN.load(Ordering::Acquire) > seen
}

#[cfg(feature = "neo-test-irq-tail-exits")]
pub fn run_exits() -> ! {
    place("irq-tail-killer", killer, 1);
    let mut taken = [[0u32; 2]; 2];
    for (via, name) in [(1u32, "timer"), (2, "ipi")] {
        for dying in [true, false] {
            // A force-kill finds the target Ready at times and frees it
            // itself; those attempts are not this leg's and are retried.
            let mut ok = false;
            for _ in 0..20 {
                if leg(via, dying) {
                    ok = true;
                    break;
                }
            }
            serial_println!(
                "irq_tail_exits: {} x {} taken={}",
                name,
                if dying { "dying" } else { "force-kill" },
                ok
            );
            if !ok {
                KILLER_STOP.store(true, Ordering::Release);
                fail("reason=leg_not_taken_by_its_entry");
            }
            taken[usize::from(via == 2)][usize::from(!dying)] = 1;
        }
    }
    KILLER_STOP.store(true, Ordering::Release);
    let _ = taken;
    pass("timer_dying=1 timer_kill=1 ipi_dying=1 ipi_kill=1 irq_depth_at_exit=0 on_thread_stack=1")
}
