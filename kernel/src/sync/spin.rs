// SPDX-License-Identifier: MPL-2.0
//! The kernel's spin primitives, every one counted (THINK-2026-12-13-long-if0-
//! syscalls §5.1). Kernel code uses these, never the `spin` crate's types
//! directly: an interrupt window must be able to see every spin lock a thread
//! holds, and a lock the held-spin count (`sync::held`) can't see could be
//! held at a window. `xtask`'s `kernel_uses_only_counted_spin_primitives` test
//! enforces it; the one exception is the heap's lock (`mm/heap.rs`), taken
//! only inside `without_interrupts` and never across a call out of the
//! allocator, so no window can run under it.
//!
//! - [`Mutex`] is [`SwitchMutex`]: the same test-and-set spin lock as
//!   `spin::Mutex`, counted, with the subset of its API the kernel uses
//!   (`lock`, `try_lock`, `is_locked`, `force_unlock`, `get_mut`).
//! - [`Once`] wraps `spin::Once` and counts its initializer as a held lock
//!   while it runs: a thread waiting on a `Once` another thread is
//!   initializing spins like a lock waiter (CP-82), so the initializer must
//!   not open a window either.
//! - [`Lazy`] is a [`Once`] with its initializer function.

#[allow(unused_imports)]
pub use super::switch_mutex::{SwitchMutex as Mutex, SwitchMutexGuard as MutexGuard};

/// A one-time initialized value; its initializer counts as a held spin lock.
pub struct Once<T> {
    inner: ::spin::Once<T>,
}

impl<T> Once<T> {
    pub const fn new() -> Self {
        Self {
            inner: ::spin::Once::new(),
        }
    }

    /// Run `f` once, as `spin::Once::call_once`, counted while it runs. A
    /// caller that finds another thread initializing spins until it is done.
    #[inline]
    pub fn call_once<F: FnOnce() -> T>(&self, f: F) -> &T {
        self.inner.call_once(|| {
            let charge = super::held::Charge::new();
            super::held::acquire(&charge);
            let value = f();
            super::held::release(&charge);
            value
        })
    }

    #[inline]
    pub fn get(&self) -> Option<&T> {
        self.inner.get()
    }

    #[inline]
    #[allow(dead_code)]
    pub fn is_completed(&self) -> bool {
        self.inner.is_completed()
    }

    /// Spin until initialized (as `spin::Once::wait`).
    #[inline]
    #[allow(dead_code)]
    pub fn wait(&self) -> &T {
        self.inner.wait()
    }

    /// `Some` once initialized, without waiting (as `spin::Once::poll`).
    #[inline]
    #[allow(dead_code)]
    pub fn poll(&self) -> Option<&T> {
        self.inner.poll()
    }
}

impl<T> Default for Once<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// A value computed on first use by `F`, through a counted [`Once`].
pub struct Lazy<T, F = fn() -> T> {
    once: Once<T>,
    init: F,
}

impl<T, F: Fn() -> T> Lazy<T, F> {
    pub const fn new(init: F) -> Self {
        Self {
            once: Once::new(),
            init,
        }
    }

    /// Force the value (as `spin::Lazy::force`).
    #[inline]
    #[allow(dead_code)]
    pub fn force(this: &Self) -> &T {
        this.once.call_once(|| (this.init)())
    }
}

impl<T, F: Fn() -> T> core::ops::Deref for Lazy<T, F> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        Self::force(self)
    }
}
