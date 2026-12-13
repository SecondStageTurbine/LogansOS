// SPDX-License-Identifier: MPL-2.0
//! The held-spin-lock count (THINK-2026-12-13-long-if0-syscalls §5).
//!
//! Every spin primitive in the kernel charges one count when it is acquired
//! and discharges it when it is released: `SwitchMutex` (and so
//! `IrqSafeMutex`, through its inner `SwitchMutex`, counted once),
//! `TicketMutex`, and the counted `Once`/`Lazy` while an initializer runs.
//! An interrupt window (`arch::x86_64::irq_window`) is legal only when the
//! current thread's count is zero: a thread preempted while holding a spin
//! lock, and another thread spinning for it at `IF=0` on the same CPU, is
//! the deadlock the count exists to rule out (CP-2, CP-37, CP-56).
//!
//! **Owner.** The count is per thread. Each CPU publishes a pointer to its
//! current thread's counter (`PerCpu::held_spin`), switched with the thread
//! identity. A lock **stores the counter it charged** at acquire and
//! discharges that same counter at release, never "the current thread's":
//! the scheduler advances the current identity before the switch token
//! releases the previous thread's locks (scheduler.rs, the switch paths), so
//! a release must not look the owner up again.
//!
//! **Exactly once.** A guard's drop discharges once. The switch token
//! (`release_token_for_context_switch`) discharges once and the guard is then
//! forgotten, so its drop never runs. A guard forgotten any other way is
//! either a test that never returns or the panic path (OT-90's
//! `force_unlock`), where the count no longer matters.
//!
//! **Interrupts.** A handler that takes a lock charges the interrupted
//! thread's counter and releases it before it returns, so the count is
//! balanced across any handler (the timer asserts it before it may switch).
//!
//! **Before the per-CPU area exists** (the first boot steps), locks charge a
//! static boot counter; [`publish`] switches a CPU onto its slot.
//!
//! The pure counting rules are in [`charge_to`] and [`discharge_from`], which
//! the host KAT (`tools/irq-window-logic-tests`) runs unchanged.

#[cfg(target_os = "none")]
use core::sync::atomic::AtomicBool;
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};

/// Charged before any CPU has published its slot (early boot, one CPU).
#[cfg(target_os = "none")]
static BOOT: AtomicU32 = AtomicU32::new(0);

/// Set once the BSP's per-CPU area is wired (GS base and `PerCpu`).
#[cfg(target_os = "none")]
static PER_CPU_READY: AtomicBool = AtomicBool::new(false);

/// A count beyond this is a leak, never a real nesting depth.
pub const LIMIT: u32 = 1 << 16;

/// The counting rule for one acquisition: add one to `counter`. `false` if it
/// was already at [`LIMIT`] (a leak), in which case it is left there.
#[inline(always)]
pub fn charge_to(counter: &AtomicU32) -> bool {
    let before = counter.fetch_add(1, Ordering::Relaxed);
    if before >= LIMIT {
        counter.fetch_sub(1, Ordering::Relaxed);
        return false;
    }
    true
}

/// The counting rule for one release: subtract one from `counter`. `false`
/// on an underflow (a release with nothing charged), in which case it is
/// left at zero.
#[inline(always)]
pub fn discharge_from(counter: &AtomicU32) -> bool {
    let before = counter.fetch_sub(1, Ordering::Relaxed);
    if before == 0 {
        counter.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    true
}

/// One lock's charge: the counter its live holder charged, kept for the
/// release. Every counted lock holds one. The release swaps it out, so a
/// lock is discharged at most once whatever path releases it (a guard's drop,
/// the switch token, `force_unlock`), and always from the counter that was
/// charged, never from "the current thread's".
pub struct Charge(AtomicPtr<AtomicU32>);

impl Charge {
    pub const fn new() -> Self {
        Self(AtomicPtr::new(core::ptr::null_mut()))
    }

    /// Charge `counter` for this acquisition and remember it. `false` if the
    /// counter was at [`LIMIT`].
    #[inline(always)]
    pub fn take(&self, counter: &AtomicU32) -> bool {
        let ok = charge_to(counter);
        self.0.store(
            counter as *const AtomicU32 as *mut AtomicU32,
            Ordering::Relaxed,
        );
        ok
    }

    /// Discharge the remembered counter, once. `true` if there was nothing
    /// to discharge (already released) or the discharge balanced; `false` on
    /// an underflow.
    #[inline(always)]
    pub fn release(&self) -> bool {
        let p = self.0.swap(core::ptr::null_mut(), Ordering::Relaxed);
        if p.is_null() {
            return true;
        }
        // SAFETY: `p` was stored by `take` from a counter that outlives every
        // lock charged to it: a thread's counter lives in its `Thread`, freed
        // only after the thread holds nothing; the boot counter is static.
        discharge_from(unsafe { &*p })
    }

    /// Whether a holder's charge is remembered (a held lock).
    #[inline(always)]
    #[allow(dead_code)]
    pub fn is_charged(&self) -> bool {
        !self.0.load(Ordering::Relaxed).is_null()
    }
}

impl Default for Charge {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_os = "none")]
mod kernel_side {
    use super::*;
    use crate::arch::x86_64::per_cpu;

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
}

#[cfg(target_os = "none")]
pub use kernel_side::*;
