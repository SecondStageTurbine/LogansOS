// SPDX-License-Identifier: MPL-2.0
//! The kernel side of the held-spin count: which counter a lock charges now
//! (the current thread's, or the boot counter before every CPU has its
//! per-CPU area), and the per-CPU publication. The pure counting rules are in
//! `held.rs`, which the host KAT mounts; `sync::held` re-exports both.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use super::held_core::{Charge, is_poisoned};
use crate::arch::x86_64::per_cpu;

/// Charged while no per-thread answer exists: before every CPU has its
/// per-CPU area, while any CPU runs with an unknown GS (below), or on a CPU
/// with no published thread. Windows refuse while it is nonzero.
static BOOT: AtomicU32 = AtomicU32::new(0);

/// Bit 0: every CPU's per-CPU area is wired. Above it, in steps of 2: the
/// number of CPUs in a handler that may have been entered with the user's GS
/// base live (NMI, #MC, #DF, a fatal trap; relay 973 F6). Per-CPU state is
/// read through GS only while this is exactly [`READY`]. A CPU in such a
/// handler bumps it first thing, so from then on every CPU charges the boot
/// counter and records no lock owner, and every window refuses. Those
/// handlers end in a halt, so the bump is never undone: fail closed.
///
/// OT-134 F0b: the word itself lives in `neo_fatal::marks`, with the bump
/// ([`enter_unknown_gs`]), so that a fatal entry's path holds no panic edge
/// in any code generation. Every other access is here, as before. With the
/// kill-switch `fatal-report-via-panic` the word and the bump are here, as
/// they were.
#[cfg(not(feature = "fatal-report-via-panic"))]
use neo_fatal::marks::HELD_STATE as STATE;
#[cfg(feature = "fatal-report-via-panic")]
static STATE: AtomicU32 = AtomicU32::new(0);
const READY: u32 = 1;
const UNKNOWN_GS: u32 = 2;
#[cfg(not(feature = "fatal-report-via-panic"))]
const _: () = assert!(UNKNOWN_GS == neo_fatal::marks::UNKNOWN_GS);

/// Counters poisoned (an overflow or underflow). Counted, never printed on
/// the path that found it (it may hold the serial lock); `report` prints.
static POISONED: AtomicU64 = AtomicU64::new(0);

/// Threads whose storage was quarantined at reap: they exited still charged
/// (a forgotten guard), so a lock may still point at their counter.
static QUARANTINED: AtomicU64 = AtomicU64::new(0);

/// Set when a poisoning, a quarantine or a skipped window reaches a new
/// power-of-two total, so [`report_if_due`] prints the totals from a point
/// that holds no lock (relay 973 F4: the path that finds one may hold the
/// serial lock).
static REPORT_DUE: AtomicBool = AtomicBool::new(false);

/// Note a new total for one of the reported counters: a report is due when it
/// is a power of two. Lock-free.
#[inline(always)]
pub fn note_total(total: u64) {
    if total.is_power_of_two() {
        REPORT_DUE.store(true, Ordering::Relaxed);
    }
}

/// Print the totals if a report is due. Called at syscall return, where the
/// thread holds no spin lock; does nothing anywhere a lock is held.
pub fn report_if_due() {
    if !REPORT_DUE.load(Ordering::Relaxed) || thread_count() != Some(0) {
        return;
    }
    if REPORT_DUE.swap(false, Ordering::Relaxed) {
        crate::serial_println!(
            "[ kernel ] held-spin: poisoned={} quarantined={} windows_skipped={}",
            POISONED.load(Ordering::Relaxed),
            QUARANTINED.load(Ordering::Relaxed),
            crate::arch::x86_64::irq_window::skipped(),
        );
    }
}

/// Whether GS-relative per-CPU state may be read now.
#[inline(always)]
fn gs_usable() -> bool {
    STATE.load(Ordering::Acquire) == READY
}

/// The counter locks taken now are charged to: the current thread's, or
/// the boot counter when GS-relative state can't be trusted.
#[inline(always)]
pub fn current_counter() -> &'static AtomicU32 {
    if !gs_usable() {
        return &BOOT;
    }
    let p = per_cpu::current_per_cpu().held_spin.load(Ordering::Relaxed);
    if p.is_null() {
        &BOOT
    } else {
        // SAFETY: a published pointer is a thread's counter, in its
        // `Thread`, whose storage is never reused while the counter is
        // nonzero (`Thread::free` quarantines it) and outlives its time as
        // the CPU's current thread. The scheduler republishes it, under its
        // lock with interrupts off, whenever the current thread changes.
        unsafe { &*p }
    }
}

/// Charge the current thread for `charge`'s acquisition.
#[inline(always)]
pub fn acquire(charge: &Charge) {
    // The negative control (`irq_window_count_off_control`): nothing is
    // counted, so a window under a lock is not seen and opens.
    if cfg!(feature = "neo-test-irq-window-count-off-control") {
        return;
    }
    let counter = current_counter();
    // Only the charge that poisons the counter is a new leak; a thread
    // already poisoned keeps taking locks (it never gets a window again).
    let was_poisoned = is_poisoned(counter.load(Ordering::Relaxed));
    if !charge.take(counter) && !was_poisoned {
        newly_poisoned_by_charge();
    }
}

/// Discharge `charge`'s acquisition, from the counter it charged.
#[inline(always)]
pub fn release(charge: &Charge) {
    if !charge.release() {
        poisoned_by_release();
    }
}

// The leak paths, out of line: every lock site inlines `acquire` and
// `release`, and these run only on a defect (PR #265's size budget: inlined
// at every site, the debug assertion's panic path was most of the count's
// code).
#[cold]
#[inline(never)]
fn newly_poisoned_by_charge() {
    note_total(POISONED.fetch_add(1, Ordering::Relaxed) + 1);
    debug_assert!(false, "held-spin count over its limit: a lock leak");
}

#[cold]
#[inline(never)]
fn poisoned_by_release() {
    note_total(POISONED.fetch_add(1, Ordering::Relaxed) + 1);
    debug_assert!(
        false,
        "held-spin count underflow: a release with nothing charged"
    );
}

/// The current thread's count.
#[inline(always)]
#[allow(dead_code)]
pub fn current() -> u32 {
    current_counter().load(Ordering::Relaxed)
}

/// The current thread's own count, or `None` when no per-thread answer
/// exists: GS-relative state can't be trusted (before SMP bringup finished,
/// after a degraded one, or while a CPU is in an unknown-GS handler), no
/// thread is published, or some lock is charged to the boot counter. A
/// poisoned counter answers a nonzero value. Every one of these refuses a
/// window.
#[inline(always)]
pub fn thread_count() -> Option<u32> {
    if !gs_usable() || BOOT.load(Ordering::Acquire) != 0 {
        return None;
    }
    let p = per_cpu::current_per_cpu().held_spin.load(Ordering::Relaxed);
    if p.is_null() {
        return None;
    }
    // SAFETY: as in `current_counter`.
    Some(unsafe { &*p }.load(Ordering::Relaxed))
}

/// The interrupted thread's own counter, read through this CPU's published
/// pointer, for a handler entered on the kernel GS (the timer). Unlike
/// [`current`], it never falls back to the shared boot counter, so a balance
/// check across the handler compares this thread's count with itself even if
/// another CPU marks GS unknown meanwhile. `None` before readiness or with no
/// thread published.
#[allow(dead_code)]
pub fn interrupted_thread_count() -> Option<u32> {
    if STATE.load(Ordering::Acquire) & READY == 0 {
        return None;
    }
    let p = per_cpu::current_per_cpu().held_spin.load(Ordering::Relaxed);
    if p.is_null() {
        return None;
    }
    // SAFETY: as in `current_counter`.
    Some(unsafe { &*p }.load(Ordering::Relaxed))
}

/// Switch this CPU's charges onto `counter` (the thread it now runs).
/// Called with the CPU's scheduler lock held and interrupts off, next to
/// `per_cpu::set_current_thread_id`.
#[inline(always)]
pub fn publish(counter: &AtomicU32) {
    per_cpu::current_per_cpu().held_spin.store(
        counter as *const AtomicU32 as *mut AtomicU32,
        Ordering::Relaxed,
    );
}

/// Whether GS-relative per-CPU state may be read now (also gates
/// `SwitchMutex`'s diagnostic owner record, which reads the CPU id).
#[inline(always)]
pub fn per_cpu_is_ready() -> bool {
    gs_usable()
}

/// Every CPU's per-CPU area is wired: charges may now follow `held_spin`.
pub fn per_cpu_ready() {
    STATE.fetch_or(READY, Ordering::Release);
}

/// Called first thing in a handler that may run with the user's GS base
/// live (NMI, #MC, #DF, a fatal trap), before any lock: from then on no lock
/// reads GS (relay 973 F6). The handlers that call it halt, so it is never
/// undone.
#[inline(always)]
pub fn enter_unknown_gs() {
    #[cfg(not(feature = "fatal-report-via-panic"))]
    neo_fatal::marks::enter_unknown_gs();
    #[cfg(feature = "fatal-report-via-panic")]
    STATE.fetch_add(UNKNOWN_GS, Ordering::AcqRel);
}

/// B-38 test legs (`sink_gate_gs_unknown`, `sink_gate_gs_mask`): undo one
/// [`enter_unknown_gs`] after a simulated user-GS window, so the scenario can
/// finish on normal locks.
#[cfg(feature = "neo-test-sink-gate-gs")]
pub fn debug_leave_unknown_gs() {
    STATE.fetch_sub(UNKNOWN_GS, Ordering::AcqRel);
}

/// A thread is being reaped: whether its storage may be reused, which it
/// may only if its counter is zero. A nonzero (or poisoned) counter means a
/// lock may still point at it (a forgotten guard), so the caller keeps the
/// storage for good, and this counts it.
pub fn reap_may_free(counter: &AtomicU32) -> bool {
    if counter.load(Ordering::Acquire) == 0 {
        return true;
    }
    note_total(QUARANTINED.fetch_add(1, Ordering::Relaxed) + 1);
    false
}

/// Counters poisoned so far.
#[allow(dead_code)]
pub fn poisoned() -> u64 {
    POISONED.load(Ordering::Relaxed)
}

/// Threads quarantined so far.
#[allow(dead_code)]
pub fn quarantined() -> u64 {
    QUARANTINED.load(Ordering::Relaxed)
}

/// Whether a value read from a counter is poisoned.
#[allow(dead_code)]
pub fn value_is_poisoned(v: u32) -> bool {
    is_poisoned(v)
}

/// The boot counter's value.
#[allow(dead_code)]
pub fn boot_count() -> u32 {
    BOOT.load(Ordering::Relaxed)
}
