// SPDX-License-Identifier: MPL-2.0
//! OT-101: a mutex whose waiters park instead of spinning.
//!
//! `SwitchMutex` spins: a holder that waits on a device (a block read, a
//! drain) keeps every other acquirer spinning for the whole wait, and a
//! preempted holder strands them (CP-63). A `ParkMutex` acquirer that finds
//! the lock taken parks in the scheduler's token table and is woken by the
//! unlock, so the CPU runs something else meanwhile.
//!
//! Only thread context may acquire one: the slow path parks. The holder may
//! park too (a device wait under the lock is the point). Never acquire one in
//! an interrupt handler, or while holding a spinning lock, an `IrqSafeMutex`
//! guard, or anything a parked holder would need back.
//!
//! **Lost wakeup (CP-14).** The waiter re-checks the lock under the waiter
//! queue's guard and parks through `try_block_current_with_token_and_guard`,
//! which installs its token and releases that guard atomically with the
//! context switch. The unlock clears the lock and pops a token under the
//! same guard. So an unlock either runs before the waiter's re-check (which
//! then takes the lock) or finds the waiter's token (and wakes it). There is
//! no instant where a waiter has committed to sleep, holds no guard and is
//! still on the CPU (the futex's discipline, `sched/futex.rs`).
//!
//! **Lock order (CP-1, CP-16).** Waiter queue guard → scheduler lock, on the
//! park. The unlock pops under the queue guard and wakes after dropping it.
//!
//! **Fairness.** A woken waiter competes with new acquirers (it can lose to a
//! fast-path acquire); one that loses parks again at the front of the queue,
//! so the oldest waiter is the next one woken.
//!
//! **Kill (CP-30, CP-114).** A force-kill reaps a parked thread raw: its
//! stack is discarded and no guard on it drops. So neither a waiter nor a
//! holder may be reaped while parked:
//!
//! - A waiter's frames own kernel state (whatever its caller holds), so it is
//!   marked `park_owns_state` while it waits.
//! - A holder parks too (for the device, or for another parking lock). Every
//!   guard carries a `sched::ParkHold`, opened before the acquire and closed
//!   after the unlock, which counts in `Thread::park_holds`.
//!
//! The kill scans leave a thread with either mark where it is. It finishes
//! what it holds the lock for, releases, and exits at its syscall boundary,
//! which reads the kill. So a holder finishes unless the thing it waits for
//! never arrives: a device that never completes a request keeps the holder,
//! the lock and the killed process (virtio-blk's completion wait has no
//! timeout, and the block interface has no cancellation). A park that
//! outlasts `sched::STALLED_KILL_TICKS` without the thread being woken is
//! reported, naming the thread and its last hold, at most four reports per
//! bound with the rest counted (`sched::check_stalled_kills`); the thread
//! is still not reaped, because that would strand the lock for good. A thread
//! that must not park (OT-93: its process is being killed) does not park for
//! the lock; it yields and retries.
//!
//! **Context check.** The slow path asserts (debug and test builds) that
//! interrupts are on and the thread holds no ordered spinning lock, so a new
//! caller that breaks the rule above fails at its first contended acquire.
//! Unordered spinning locks are not tracked, so that half is partial.
//!
//! **Token slots.** A full per-CPU token table (16 slots) makes the park
//! fail; the waiter yields and retries, which still lets the holder run.

use alloc::collections::VecDeque;
use core::cell::UnsafeCell;
use core::marker::PhantomData;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, Ordering};

use super::IrqSafeMutex;
use crate::arch::x86_64::without_interrupts;
use crate::sched::{self, ParkHold, ThreadWakeToken, WakeTokenResult};

pub struct ParkMutex<T> {
    locked: AtomicBool,
    waiters: IrqSafeMutex<VecDeque<ThreadWakeToken>>,
    /// What the lock is, for the stalled-kill report.
    name: &'static str,
    /// The scenario's counters and its runtime revert (`ParkProbe`).
    #[cfg(feature = "neo-test")]
    probe: Option<&'static ParkProbe>,
    inner: UnsafeCell<T>,
}

pub struct ParkMutexGuard<'a, T> {
    mutex: &'a ParkMutex<T>,
    /// Closed after `Drop::drop` has unlocked (fields drop afterwards), so
    /// the thread is kill-deferred for as long as it holds the lock.
    _hold: ParkHold,
    _not_send: PhantomData<*const ()>,
}

// SAFETY: moving the mutex moves the protected value; access to `inner`
// still needs the lock.
unsafe impl<T: Send> Send for ParkMutex<T> {}

// SAFETY: `locked` serializes access to `inner`; `T: Send` because the value
// is reached from different CPUs over the mutex's lifetime.
unsafe impl<T: Send> Sync for ParkMutex<T> {}

/// OT-101's scenario: what one mutex's acquirers did, and a runtime switch
/// back to spinning (the fix reverted) for the control leg.
#[cfg(feature = "neo-test")]
pub struct ParkProbe {
    /// Set while the mutex is held.
    pub held: AtomicBool,
    /// Waits that parked (each counts once per park).
    pub parks: core::sync::atomic::AtomicU64,
    /// Rounds an acquirer spun on a held lock (only in the reverted mode).
    pub spin_rounds: core::sync::atomic::AtomicU64,
    /// The reverted mode: acquire by spinning, as `SwitchMutex` does.
    pub spin_instead: AtomicBool,
}

#[cfg(feature = "neo-test")]
impl ParkProbe {
    pub const fn new() -> Self {
        Self {
            held: AtomicBool::new(false),
            parks: core::sync::atomic::AtomicU64::new(0),
            spin_rounds: core::sync::atomic::AtomicU64::new(0),
            spin_instead: AtomicBool::new(false),
        }
    }
}

impl<T> ParkMutex<T> {
    /// `name` says what the lock is, for the stalled-kill report.
    pub const fn new_named(value: T, name: &'static str) -> Self {
        Self {
            locked: AtomicBool::new(false),
            waiters: IrqSafeMutex::new(VecDeque::new()),
            name,
            #[cfg(feature = "neo-test")]
            probe: None,
            inner: UnsafeCell::new(value),
        }
    }

    /// As `new`, reporting to `probe` (test builds).
    #[cfg(feature = "neo-test")]
    pub const fn new_probed(value: T, name: &'static str, probe: &'static ParkProbe) -> Self {
        Self {
            locked: AtomicBool::new(false),
            waiters: IrqSafeMutex::new(VecDeque::new()),
            name,
            probe: Some(probe),
            inner: UnsafeCell::new(value),
        }
    }

    pub fn lock(&self) -> ParkMutexGuard<'_, T> {
        // Opened before the acquire: there is no instant where the thread
        // holds the lock and a kill scan may still reap it.
        let hold = ParkHold::enter(self.name);
        #[cfg(feature = "neo-test")]
        if let Some(probe) = self.probe
            && probe.spin_instead.load(Ordering::SeqCst)
        {
            while !self.try_acquire() {
                probe.spin_rounds.fetch_add(1, Ordering::Relaxed);
                core::hint::spin_loop();
            }
            return self.acquired(hold);
        }
        if !self.try_acquire() {
            self.lock_slow();
        }
        self.acquired(hold)
    }

    pub fn try_lock(&self) -> Option<ParkMutexGuard<'_, T>> {
        let hold = ParkHold::enter(self.name);
        self.try_acquire().then(|| self.acquired(hold))
    }

    fn try_acquire(&self) -> bool {
        self.locked
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
    }

    fn acquired(&self, hold: ParkHold) -> ParkMutexGuard<'_, T> {
        #[cfg(feature = "neo-test")]
        if let Some(probe) = self.probe {
            probe.held.store(true, Ordering::SeqCst);
        }
        ParkMutexGuard {
            mutex: self,
            _hold: hold,
            _not_send: PhantomData,
        }
    }

    #[cold]
    fn lock_slow(&self) {
        enum Step {
            Acquired,
            Woken,
            Retry,
        }
        Self::assert_may_park();
        sched::set_current_park_owns_state(true);
        let mut woken_before = false;
        loop {
            let step = without_interrupts(|| {
                let waiters = self.waiters.lock();
                if self.try_acquire() {
                    return Step::Acquired;
                }
                let front = woken_before;
                match sched::try_block_current_with_token_and_guard(waiters, |w, token| {
                    if front {
                        w.push_front(token);
                    } else {
                        w.push_back(token);
                    }
                }) {
                    // Woken by an unlock (it passes 0).
                    Ok(ret) if ret >= 0 => Step::Woken,
                    // OT-93: this thread must not park (its process is being
                    // killed); nothing was installed.
                    Ok(_) => Step::Retry,
                    // The token table is full; nothing was installed.
                    Err(waiters) => {
                        drop(waiters);
                        Step::Retry
                    }
                }
            });
            match step {
                Step::Acquired => break,
                Step::Woken => {
                    woken_before = true;
                    #[cfg(feature = "neo-test")]
                    if let Some(probe) = self.probe {
                        probe.parks.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Step::Retry => sched::yield_now(),
            }
        }
        sched::set_current_park_owns_state(false);
    }

    /// The acquirer is about to wait, possibly for a whole device request:
    /// it must be a thread with interrupts on (F2) that holds no spinning
    /// lock (F1). `neo-test-vfs-syscall-if-off-control` is the deliberate
    /// interrupts-off control.
    #[inline]
    fn assert_may_park() {
        #[cfg(all(
            any(debug_assertions, feature = "neo-test"),
            not(feature = "neo-test-vfs-syscall-if-off-control")
        ))]
        assert!(
            crate::arch::x86_64::interrupts_enabled(),
            "ParkMutex: contended acquire with interrupts off"
        );
        #[cfg(debug_assertions)]
        assert!(
            super::switch_mutex::ordered_levels_held() == 0,
            "ParkMutex: contended acquire while holding an ordered spinning lock"
        );
    }

    fn unlock(&self) {
        #[cfg(feature = "neo-test")]
        if let Some(probe) = self.probe {
            probe.held.store(false, Ordering::SeqCst);
        }
        let mut next = without_interrupts(|| {
            let mut waiters = self.waiters.lock();
            self.locked.store(false, Ordering::Release);
            waiters.pop_front()
        });
        // Wake one waiter, after the queue guard is dropped (CP-16). A token
        // whose thread is no longer parked (stale or gone) wakes nobody, so
        // the next one is woken instead: a free lock never leaves a waiter
        // parked.
        while let Some(token) = next {
            if sched::wake_thread_token(token, 0) == WakeTokenResult::Woken {
                return;
            }
            next = without_interrupts(|| self.waiters.lock().pop_front());
        }
    }
}

impl<T> Deref for ParkMutexGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: the guard proves the lock is held.
        unsafe { &*self.mutex.inner.get() }
    }
}

impl<T> DerefMut for ParkMutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: the guard proves the lock is held, and `&mut self` makes
        // this the only reference through it.
        unsafe { &mut *self.mutex.inner.get() }
    }
}

impl<T> Drop for ParkMutexGuard<'_, T> {
    fn drop(&mut self) {
        self.mutex.unlock();
    }
}
