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

use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};

/// A count beyond this is a leak, never a real nesting depth.
pub const LIMIT: u32 = 1 << 16;

/// Set, for good, on a counter that overflowed or underflowed (relay 973
/// F1). A poisoned counter is never zero again and never changes again, so
/// it refuses every window for its thread: the count fails closed.
pub const POISON: u32 = 1 << 31;

/// The counting rule for one acquisition: add one to `counter`. `false` if
/// the counter was poisoned, or was at [`LIMIT`] and is now poisoned (a
/// leak). A charge that fails still leaves the counter nonzero for good.
#[inline(always)]
pub fn charge_to(counter: &AtomicU32) -> bool {
    let mut v = counter.load(Ordering::Relaxed);
    loop {
        if v & POISON != 0 {
            return false;
        }
        let (new, ok) = if v >= LIMIT {
            (v | POISON, false)
        } else {
            (v + 1, true)
        };
        match counter.compare_exchange_weak(v, new, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return ok,
            Err(seen) => v = seen,
        }
    }
}

/// The counting rule for one release: subtract one from `counter`. `false`
/// on an underflow (a release with nothing charged), which poisons the
/// counter instead of wrapping or repairing it to zero. A poisoned counter
/// is left as it is.
#[inline(always)]
pub fn discharge_from(counter: &AtomicU32) -> bool {
    let mut v = counter.load(Ordering::Relaxed);
    loop {
        if v & POISON != 0 {
            return true;
        }
        let (new, ok) = if v == 0 {
            (POISON, false)
        } else {
            (v - 1, true)
        };
        match counter.compare_exchange_weak(v, new, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return ok,
            Err(seen) => v = seen,
        }
    }
}

/// Whether a counter is poisoned.
#[inline(always)]
pub fn is_poisoned(value: u32) -> bool {
    value & POISON != 0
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

    /// Charge `counter` for this acquisition and remember it, even when the
    /// charge fails (the counter is then poisoned, and the release leaves it
    /// so). `false` if the counter was or became poisoned.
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
        // lock charged to it: a thread's counter lives in its `Thread`, whose
        // storage `Thread::free` never returns to the slab while the counter
        // is nonzero (a thread that exits holding a lock is quarantined:
        // relay 973 F2); the boot counter is static.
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
