// SPDX-License-Identifier: MPL-2.0
//! The sequence condvar behind `pthread_cond_t` (`pthread.rs`), std only, so
//! the host KATs in `tools/neo-crt-logic-tests` mount this exact file.
//!
//! A waiter records the sequence number, releases the caller's mutex, and
//! sleeps until the number changes. `signal` and `broadcast` bump the number
//! and wake **while still holding the sequence lock** (CP-106's neighbour in
//! the C3b table; Chad's review of #67, item 2). That ordering is the whole
//! correctness argument: a waiter can only record a sequence number, and so
//! only start waiting, while it holds the lock. So when `notify_one` runs,
//! every thread the underlying condvar can wake recorded the old number and
//! returns to its caller. If the lock were dropped before the wake (the
//! first version did that), a thread arriving in the gap could record the
//! new number, park, and be the one woken: it sees no change and sleeps
//! again, and the waiter the signal was for sleeps on (our kernel's futex
//! wakes in queue-slot order, `kernel/src/sched/futex.rs`, so the late
//! waiter can be first in line).

use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::thread_record::CondReturn;

/// What `SeqCond` needs from a condvar: std's in production, a model in the
/// host KATs (one that wakes in a chosen order).
pub trait Cv {
    fn wait<'a>(&self, m: &'a Mutex<u64>, g: MutexGuard<'a, u64>) -> MutexGuard<'a, u64>;
    /// Also returns whether the wait itself timed out (as opposed to being
    /// woken): the race policy needs it (`thread_record.rs`, `CondReturn`).
    fn wait_timeout<'a>(
        &self,
        m: &'a Mutex<u64>,
        g: MutexGuard<'a, u64>,
        d: Duration,
    ) -> (MutexGuard<'a, u64>, bool);
    fn notify_one(&self);
    fn notify_all(&self);
}

impl Cv for Condvar {
    fn wait<'a>(&self, _m: &'a Mutex<u64>, g: MutexGuard<'a, u64>) -> MutexGuard<'a, u64> {
        Condvar::wait(self, g).unwrap_or_else(|e| e.into_inner())
    }

    fn wait_timeout<'a>(
        &self,
        _m: &'a Mutex<u64>,
        g: MutexGuard<'a, u64>,
        d: Duration,
    ) -> (MutexGuard<'a, u64>, bool) {
        let (g, r) = Condvar::wait_timeout(self, g, d).unwrap_or_else(|e| e.into_inner());
        (g, r.timed_out())
    }

    fn notify_one(&self) {
        Condvar::notify_one(self)
    }

    fn notify_all(&self) {
        Condvar::notify_all(self)
    }
}

pub struct SeqCond<C> {
    pub seq: Mutex<u64>,
    pub cv: C,
}

fn lock(m: &Mutex<u64>) -> MutexGuard<'_, u64> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl<C: Cv> SeqCond<C> {
    pub const fn new(cv: C) -> Self {
        SeqCond {
            seq: Mutex::new(0),
            cv,
        }
    }

    /// Record the sequence number, then call `release` (it unlocks the
    /// caller's mutex) with the sequence lock still held, then sleep until
    /// the number changes or `until` passes. Returns how it returned
    /// ([`CondReturn`]); only `TimedOut` means the caller sees `ETIMEDOUT`.
    /// The caller re-locks its own mutex afterwards.
    ///
    /// The race policy (#113's review, item 2): if the last underlying wait
    /// timed out but the sequence moved before this thread got the sequence
    /// lock back, a signal arrived after the timeout. It returns success, so
    /// a `notify_one` meant for this waiter isn't lost, but as
    /// `SignalledAfterTimeout`, so it is never counted as a wake. The cause is
    /// the underlying wait's own result, never a clock read here: a signal
    /// that arrived in time to a waiter scheduled late stays `Woken`.
    pub fn wait<E>(
        &self,
        release: impl FnOnce() -> Result<(), E>,
        until: Option<Instant>,
    ) -> Result<CondReturn, E> {
        let mut g = lock(&self.seq);
        let seen = *g;
        release()?;
        // Whether the last underlying wait timed out.
        let mut wait_timed_out = false;
        while *g == seen {
            g = match until {
                None => {
                    wait_timed_out = false;
                    self.cv.wait(&self.seq, g)
                }
                Some(t) => {
                    let now = Instant::now();
                    if now >= t {
                        return Ok(CondReturn::TimedOut);
                    }
                    let (g, timed_out) = self.cv.wait_timeout(&self.seq, g, t - now);
                    wait_timed_out = timed_out;
                    g
                }
            };
        }
        Ok(if wait_timed_out {
            CondReturn::SignalledAfterTimeout
        } else {
            CondReturn::Woken
        })
    }

    /// Wake at least one thread waiting at the time of the call.
    pub fn signal(&self) {
        let mut g = lock(&self.seq);
        *g = g.wrapping_add(1);
        self.cv.notify_one();
        drop(g);
    }

    /// Wake every thread waiting at the time of the call.
    pub fn broadcast(&self) {
        let mut g = lock(&self.seq);
        *g = g.wrapping_add(1);
        self.cv.notify_all();
        drop(g);
    }
}
