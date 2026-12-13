// SPDX-License-Identifier: MPL-2.0
//! Interrupt windows inside syscall bodies (THINK-2026-12-13-long-if0-syscalls
//! §5): the primitive only. No syscall uses it yet; each one that does needs
//! its own design read (§6).
//!
//! A syscall enters at `IF=0` (SFMASK). A body that runs long at `IF=0` can
//! panic the kernel through a TLB-shootdown timeout (CP-64) and, on the BSP,
//! stops the scheduler tick. A window lets pending interrupts in, at a point
//! where the body holds no spin lock and satisfies the rest of the resumable-
//! boundary rules (B2–B6, stated at each call site).
//!
//! - [`irq_window`]: a brief window, `sti; nop; cli`. The `nop` is the one
//!   instruction past STI's interrupt shadow, where a pending interrupt is
//!   taken; a bare `sti; cli` would take nothing.
//! - [`with_irqs_on`]: a new IF-on stretch. The existing
//!   [`super::with_interrupts_enabled`] is unchanged and unchecked; its
//!   callers keep today's behaviour.
//!
//! **The check (B1).** A window opens only when the current thread holds no
//! spin lock (`sync::held`). Otherwise it is **skipped**: nothing opens,
//! `with_irqs_on` still runs its closure once at the caller's IF, and the skip
//! is counted. A skip is containment, not success: that call keeps today's
//! unbounded `IF=0`. Debug builds also assert, unless a test has declared the
//! skip it is forcing (the negative control). The skip path takes no lock and
//! prints nothing: the lock that caused the skip may be the serial lock
//! (relay 973 F4). The totals are printed later, at syscall return
//! (`sync::held::report_if_due`).
//!
//! **IF after `with_irqs_on`** (feature on): the caller's IF is restored on
//! every path, whatever `f` does to it (relay 973 F5).
//!
//! **Off** (`syscall-irq-windows` not set): `irq_window` does nothing and
//! `with_irqs_on(f)` is `f()`; a body that uses them runs as it did before,
//! and IF is whatever `f` leaves.

use core::sync::atomic::{AtomicU64, Ordering};

/// Windows opened (on builds only).
static TAKEN: AtomicU64 = AtomicU64::new(0);
/// Windows skipped because a spin lock was held, or the per-CPU count isn't
/// live yet (a degraded SMP bringup).
static SKIPPED: AtomicU64 = AtomicU64::new(0);

/// Test hook: the number of skips a test is about to force on purpose, so the
/// debug assertion lets them through (the forced-skip negative control).
#[cfg(feature = "neo-test")]
static EXPECTED_SKIPS: AtomicU64 = AtomicU64::new(0);

/// Windows opened so far.
#[allow(dead_code)]
pub fn taken() -> u64 {
    TAKEN.load(Ordering::Relaxed)
}

/// Windows skipped so far. Every gate leg requires zero.
#[allow(dead_code)]
pub fn skipped() -> u64 {
    SKIPPED.load(Ordering::Relaxed)
}

/// Test hook: allow `n` skips without the debug assertion.
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn expect_skips_for_test(n: u64) {
    EXPECTED_SKIPS.store(n, Ordering::Relaxed);
}

/// Whether a window may open now: the thread holds no spin lock, and the
/// count is per thread (not the shared boot counter).
#[cfg(feature = "syscall-irq-windows")]
#[inline(always)]
fn allowed() -> bool {
    matches!(crate::sync::held::thread_count(), Some(0))
}

#[cfg(feature = "syscall-irq-windows")]
#[cold]
fn note_skip() {
    // Count only: no lock, no print (relay 973 F4).
    crate::sync::held::note_total(SKIPPED.fetch_add(1, Ordering::Relaxed) + 1);
    #[cfg(feature = "neo-test")]
    let expected = EXPECTED_SKIPS
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |e| e.checked_sub(1))
        .is_ok();
    #[cfg(not(feature = "neo-test"))]
    let expected = false;
    debug_assert!(
        expected,
        "irq_window: a window under a spin lock (held={:?})",
        crate::sync::held::thread_count()
    );
}

/// A brief interrupt window at a resumable boundary (§3). Returns whether it
/// opened. With interrupts already on, or the feature off, it does nothing.
#[inline]
#[allow(dead_code)]
pub fn irq_window() -> bool {
    #[cfg(not(feature = "syscall-irq-windows"))]
    {
        false
    }
    #[cfg(feature = "syscall-irq-windows")]
    {
        if super::interrupts_enabled() {
            return false;
        }
        if !allowed() {
            note_skip();
            return false;
        }
        // SAFETY: interrupts were off and are off again after; the `nop` is
        // the instruction past STI's shadow where a pending interrupt lands.
        // No `nomem`: the window is a compiler barrier, since a handler can
        // run here and change what memory holds.
        unsafe { core::arch::asm!("sti", "nop", "cli", options(nostack)) };
        TAKEN.fetch_add(1, Ordering::Relaxed);
        true
    }
}

/// Run `f` as a new IF-on stretch (§5): interrupts on for its length, the
/// caller's IF restored after, on every path. Skipped (counted) under a spin
/// lock: `f` then runs once at the caller's IF, which is restored after. Off,
/// it is `f()`.
#[inline]
#[allow(dead_code)]
pub fn with_irqs_on<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(not(feature = "syscall-irq-windows"))]
    {
        f()
    }
    #[cfg(feature = "syscall-irq-windows")]
    {
        // Relay 973 F5: IF already on, so it is restored to on.
        if super::interrupts_enabled() {
            return super::with_interrupts_enabled(f);
        }
        if !allowed() {
            note_skip();
            // Run at IF=0, restored to off whatever `f` does (a guard, so an
            // unwinding exit restores it too).
            struct RestoreOff;
            impl Drop for RestoreOff {
                #[inline(always)]
                fn drop(&mut self) {
                    super::disable_interrupts();
                }
            }
            let _restore = RestoreOff;
            return f();
        }
        TAKEN.fetch_add(1, Ordering::Relaxed);
        super::with_interrupts_enabled(f)
    }
}
