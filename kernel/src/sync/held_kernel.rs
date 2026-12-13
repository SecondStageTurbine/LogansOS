// SPDX-License-Identifier: MPL-2.0
//! The kernel side of the held-spin count: which counter a lock charges now
//! (the current thread's, or the boot counter before every CPU has its
//! per-CPU area), and the per-CPU publication. The pure counting rules are in
//! `held.rs`, which the host KAT mounts; `sync::held` re-exports both.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::held_core::Charge;
use crate::arch::x86_64::per_cpu;

/// Charged before any CPU has published its slot (early boot, one CPU).
static BOOT: AtomicU32 = AtomicU32::new(0);

/// Set once every CPU's per-CPU area is wired (GS base and `PerCpu`).
static PER_CPU_READY: AtomicBool = AtomicBool::new(false);

/// The counter locks taken now are charged to: the current thread's, or
/// the boot counter before the per-CPU area exists.
#[inline(always)]
pub fn current_counter() -> &'static AtomicU32 {
    if !PER_CPU_READY.load(Ordering::Acquire) {
        return &BOOT;
    }
    let p = per_cpu::current_per_cpu().held_spin.load(Ordering::Relaxed);
    if p.is_null() {
        &BOOT
    } else {
        // SAFETY: a published pointer is a thread's counter (a `Box`
        // owned by its `Thread`, freed only after the thread has run for
        // the last time) or a CPU's boot slot (static). The scheduler
        // republishes it, under its lock with interrupts off, whenever
        // the CPU's current thread changes.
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
    let ok = charge.take(current_counter());
    debug_assert!(ok, "held-spin count over its limit: a lock leak");
}

/// Discharge `charge`'s acquisition, from the counter it charged.
#[inline(always)]
pub fn release(charge: &Charge) {
    let ok = charge.release();
    debug_assert!(
        ok,
        "held-spin count underflow: a release with nothing charged"
    );
}

/// The current thread's count.
#[inline(always)]
#[allow(dead_code)]
pub fn current() -> u32 {
    current_counter().load(Ordering::Relaxed)
}

/// The current thread's own count, or `None` while locks still charge
/// the shared boot counter (before SMP bringup finished, or after a
/// degraded one), when no per-thread answer exists.
#[inline(always)]
pub fn thread_count() -> Option<u32> {
    if !PER_CPU_READY.load(Ordering::Acquire) {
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

/// Whether every CPU's per-CPU area is wired, so a GS-relative read is
/// safe from any CPU (also gates `SwitchMutex`'s diagnostic owner record,
/// which reads the CPU id, now that boot-time locks are `SwitchMutex`es).
#[inline(always)]
pub fn per_cpu_is_ready() -> bool {
    PER_CPU_READY.load(Ordering::Acquire)
}

/// The BSP's per-CPU area is wired: charges may now follow `held_spin`.
pub fn per_cpu_ready() {
    PER_CPU_READY.store(true, Ordering::Release);
}

/// The boot counter's value (the KAT-style self-check at boot).
#[allow(dead_code)]
pub fn boot_count() -> u32 {
    BOOT.load(Ordering::Relaxed)
}
