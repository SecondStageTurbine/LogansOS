// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `userland/neo-crt/src/seqcond.rs`, the sequence condvar
//! behind neo-crt's `pthread_cond_t`. The real module is mounted through
//! `#[path]`, so these tests exercise the exact code the target runs.
//!
//! The discriminator (#67 review, Chad, item 2) needs a wake order std's
//! condvar on Linux won't give: our kernel puts a futex waiter in the first
//! free queue slot (`kernel/src/sched/futex.rs`) and wakes the lowest slot
//! first, so a thread that starts waiting late can be woken before one that
//! has waited longer. `SlotCv` models that worst case: `notify_one` wakes the
//! most recently registered waiter. It also gives a late waiter every chance
//! to arrive: `notify_one` first waits (up to `LATE_WAITER`) for one more
//! waiter to register. A `SeqCond` that lets a thread start waiting between
//! bumping the sequence and waking then loses the signal every time; one that
//! wakes under the sequence lock never does.

#![allow(dead_code)]

#[path = "../../../userland/neo-crt/src/seqcond.rs"]
mod seqcond;

#[path = "../../../userland/neo-crt/src/thread_record.rs"]
mod thread_record;

#[cfg(test)]
mod tests {
    use super::seqcond::{Cv, SeqCond};
    use super::thread_record::{CondReturn, ThreadRecord};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Condvar, Mutex, MutexGuard};
    use std::thread;
    use std::time::{Duration, Instant};

    /// How long `SlotCv::notify_one` waits for a late waiter to register.
    const LATE_WAITER: Duration = Duration::from_secs(2);

    #[derive(Default)]
    struct Flag {
        woken: Mutex<bool>,
        cv: Condvar,
    }

    /// A condvar that wakes the newest waiter first (see the module doc).
    #[derive(Default)]
    struct SlotCv {
        queue: Mutex<Vec<Arc<Flag>>>,
        changed: Condvar,
        /// Set when a `notify_one` has started (the sequence is bumped).
        notifying: AtomicBool,
    }

    impl SlotCv {
        fn register(&self) -> Arc<Flag> {
            let f = Arc::new(Flag::default());
            self.queue.lock().unwrap().push(f.clone());
            self.changed.notify_all();
            f
        }

        fn waiting(&self) -> usize {
            self.queue.lock().unwrap().len()
        }

        fn wait_until(&self, what: impl Fn(&Self) -> bool) {
            let end = Instant::now() + Duration::from_secs(10);
            while !what(self) {
                assert!(
                    Instant::now() < end,
                    "model never reached the expected state"
                );
                thread::sleep(Duration::from_millis(1));
            }
        }

        fn wake(f: &Flag) {
            *f.woken.lock().unwrap() = true;
            f.cv.notify_one();
        }
    }

    impl Cv for SlotCv {
        fn wait<'a>(&self, m: &'a Mutex<u64>, g: MutexGuard<'a, u64>) -> MutexGuard<'a, u64> {
            // Registered before the sequence lock is released, as std's
            // condvar reads its futex word before unlocking.
            let f = self.register();
            drop(g);
            let mut w = f.woken.lock().unwrap();
            while !*w {
                w = f.cv.wait(w).unwrap();
            }
            drop(w);
            m.lock().unwrap()
        }

        fn wait_timeout<'a>(
            &self,
            m: &'a Mutex<u64>,
            g: MutexGuard<'a, u64>,
            d: Duration,
        ) -> (MutexGuard<'a, u64>, bool) {
            let f = self.register();
            drop(g);
            let w = f.woken.lock().unwrap();
            let (w, _) = f.cv.wait_timeout_while(w, d, |w| !*w).unwrap();
            let timed_out = !*w;
            drop(w);
            self.queue.lock().unwrap().retain(|q| !Arc::ptr_eq(q, &f));
            (m.lock().unwrap(), timed_out)
        }

        fn notify_one(&self) {
            self.notifying.store(true, Ordering::SeqCst);
            let q = self.queue.lock().unwrap();
            let before = q.len();
            let (mut q, _) = self
                .changed
                .wait_timeout_while(q, LATE_WAITER, |q| q.len() <= before)
                .unwrap();
            if let Some(f) = q.pop() {
                SlotCv::wake(&f);
            }
        }

        fn notify_all(&self) {
            for f in self.queue.lock().unwrap().drain(..) {
                SlotCv::wake(&f);
            }
        }
    }

    /// The order the first version of `pthread_cond_signal` used: bump the
    /// sequence, release the lock, then wake. Kept here only as the
    /// discriminator's control.
    fn signal_after_unlock(sc: &SeqCond<SlotCv>) {
        {
            let mut g = sc.seq.lock().unwrap();
            *g += 1;
        }
        sc.cv.notify_one();
    }

    /// Waiter A waits for `ready.0`; a producer sets it and signals; while the
    /// producer is in `notify_one`, waiter B starts waiting for `ready.1`
    /// (never set until cleanup). Returns whether A got the signal.
    fn a_gets_the_signal(signal: fn(&SeqCond<SlotCv>)) -> bool {
        let sc = Arc::new(SeqCond::new(SlotCv::default()));
        let user = Arc::new(Mutex::new((false, false)));
        let a_done = Arc::new(AtomicBool::new(false));

        let waiter = |idx: usize, done: Option<Arc<AtomicBool>>| {
            let (sc, user) = (sc.clone(), user.clone());
            thread::spawn(move || {
                let mut st = user.lock().unwrap();
                while !(if idx == 0 { st.0 } else { st.1 }) {
                    let held = st;
                    sc.wait(
                        move || {
                            drop(held);
                            Ok::<(), ()>(())
                        },
                        None,
                    )
                    .unwrap();
                    st = user.lock().unwrap();
                }
                if let Some(d) = done {
                    d.store(true, Ordering::SeqCst);
                }
            })
        };

        let a = waiter(0, Some(a_done.clone()));
        sc.cv.wait_until(|cv| cv.waiting() == 1);

        let producer = {
            let (sc, user) = (sc.clone(), user.clone());
            thread::spawn(move || {
                user.lock().unwrap().0 = true;
                signal(&sc);
            })
        };
        sc.cv.wait_until(|cv| cv.notifying.load(Ordering::SeqCst));
        let b = waiter(1, None);

        producer.join().unwrap();
        let end = Instant::now() + Duration::from_secs(1);
        while !a_done.load(Ordering::SeqCst) && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
        let got = a_done.load(Ordering::SeqCst);

        // Release everyone (A too, if its signal was lost).
        user.lock().unwrap().1 = true;
        while !a.is_finished() || !b.is_finished() {
            sc.broadcast();
            thread::sleep(Duration::from_millis(5));
        }
        a.join().unwrap();
        b.join().unwrap();
        got
    }

    #[test]
    fn signal_reaches_the_waiter_it_was_for() {
        assert!(a_gets_the_signal(SeqCond::signal));
    }

    /// Control: with the wake after the unlock, the late waiter takes the
    /// signal and A sleeps on. If this ever passes, the model no longer
    /// reproduces the race and `signal_reaches_the_waiter_it_was_for` proves
    /// nothing.
    #[test]
    fn control_waking_after_unlock_loses_the_signal() {
        assert!(!a_gets_the_signal(signal_after_unlock));
    }

    #[test]
    fn broadcast_wakes_every_waiter() {
        let sc = Arc::new(SeqCond::new(SlotCv::default()));
        let woke: Vec<_> = (0..3)
            .map(|_| {
                let sc = sc.clone();
                thread::spawn(move || sc.wait(|| Ok::<(), ()>(()), None).unwrap())
            })
            .collect();
        sc.cv.wait_until(|cv| cv.waiting() == 3);
        sc.broadcast();
        for w in woke {
            assert_eq!(
                w.join().unwrap(),
                CondReturn::Woken,
                "every waiter is woken"
            );
        }
    }

    #[test]
    fn a_passed_deadline_times_out_after_releasing() {
        let sc = SeqCond::new(Condvar::new());
        let mut released = false;
        let r = sc.wait(
            || {
                released = true;
                Ok::<(), ()>(())
            },
            Some(Instant::now()),
        );
        assert_eq!(r, Ok(CondReturn::TimedOut));
        assert!(released);
    }

    // ── The condvar-to-record seam (#113's cross-family review, item 2) ──
    //
    // These run the real `SeqCond<std Condvar>` and feed its result to the
    // real `ThreadRecord`, as `pthread.rs`'s `cond_wait` does. The signaller
    // copies `SeqCond::signal`'s critical section (bump and notify under the
    // sequence lock), but holds the lock across a chosen moment.

    const DEADLINE: Duration = Duration::from_millis(200);

    /// Wait on `sc` with `DEADLINE` from a second thread, and return how the
    /// wait returned. `signaller` runs on this thread once the waiter is
    /// parked (it can only lock the sequence after the waiter released it
    /// inside the underlying wait).
    fn race(signaller: impl FnOnce(&SeqCond<Condvar>)) -> CondReturn {
        let sc = Arc::new(SeqCond::new(Condvar::new()));
        let waiter = {
            let sc = sc.clone();
            thread::spawn(move || {
                sc.wait(|| Ok::<(), ()>(()), Some(Instant::now() + DEADLINE))
                    .unwrap()
            })
        };
        // The waiter records the sequence and parks almost at once.
        thread::sleep(Duration::from_millis(20));
        signaller(&sc);
        waiter.join().unwrap()
    }

    /// The review's interleaving: the waiter's timed wait expires while the
    /// signaller holds the sequence lock, then the signal lands before the
    /// waiter gets the lock back. Before the fix this returned "not timed
    /// out" and the record counted a wake (`native timed_out=true, SeqCond
    /// timed_out=false, wakes=1, timeouts=0`). Now: success for the caller,
    /// counted as late, not a wake.
    #[test]
    fn a_signal_after_the_timeout_is_late_not_a_wake() {
        let how = race(|sc| {
            let mut g = sc.seq.lock().unwrap();
            thread::sleep(DEADLINE * 2); // past the waiter's deadline
            *g = g.wrapping_add(1);
            sc.cv.notify_one();
            drop(g);
        });
        assert_eq!(how, CondReturn::SignalledAfterTimeout);
        assert!(
            !how.timed_out(),
            "the caller sees success: the signal isn't lost"
        );
        let r = ThreadRecord::new();
        r.cond_returned(true, how);
        let c = r.counts();
        assert_eq!((c.wakes, c.timeouts, c.late), (0, 0, 1));
    }

    /// The case a clock check alone would get wrong: the signal arrives in
    /// time, but the waiter can't take the lock back until after its
    /// deadline. It was woken, so it is a wake.
    #[test]
    fn a_timely_signal_to_a_late_waiter_is_a_wake() {
        let how = race(|sc| {
            let mut g = sc.seq.lock().unwrap();
            *g = g.wrapping_add(1);
            sc.cv.notify_one();
            thread::sleep(DEADLINE * 2); // the waiter runs late
            drop(g);
        });
        assert_eq!(how, CondReturn::Woken);
        let r = ThreadRecord::new();
        r.cond_returned(true, how);
        let c = r.counts();
        assert_eq!((c.wakes, c.timeouts, c.late), (1, 0, 0));
    }

    /// No signal at all: a timeout, counted as one.
    #[test]
    fn no_signal_is_a_timeout() {
        let how = race(|_| {});
        assert_eq!(how, CondReturn::TimedOut);
        let r = ThreadRecord::new();
        r.cond_returned(true, how);
        let c = r.counts();
        assert_eq!((c.wakes, c.timeouts, c.late), (0, 1, 0));
    }

    #[test]
    fn a_failed_release_is_returned_and_nothing_waits() {
        let sc = SeqCond::new(Condvar::new());
        assert_eq!(sc.wait(|| Err::<(), i32>(1), None), Err(1));
        assert_eq!(*sc.seq.lock().unwrap(), 0);
    }
}

/// OT-61 C3c-2: `thread_record.rs`, the counts the SpiderMonkey smoke's
/// helper-thread checks read (THINK C3c-2 §4.1).
#[cfg(test)]
mod thread_record_tests {
    use super::thread_record::{CondReturn, ThreadCounts, ThreadRecord};
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn starts_at_zero() {
        assert_eq!(ThreadRecord::new().counts(), ThreadCounts::default());
    }

    #[test]
    fn each_event_moves_its_own_count() {
        let r = ThreadRecord::new();
        r.created();
        r.created();
        r.exited();
        r.joined();
        let c = r.counts();
        assert_eq!((c.created, c.exited, c.joined), (2, 1, 1));
        assert_eq!((c.wakes, c.timeouts, c.late), (0, 0, 0));
    }

    /// The discriminator's split: a signalled return is a wake, a deadline
    /// is a timeout, a signal after the timeout is late (never a wake:
    /// CP-58), and a thread pthread_create didn't make isn't counted at all.
    #[test]
    fn condvar_returns_split_by_cause_and_owner() {
        let r = ThreadRecord::new();
        r.cond_returned(true, CondReturn::Woken);
        r.cond_returned(true, CondReturn::TimedOut);
        r.cond_returned(true, CondReturn::TimedOut);
        r.cond_returned(true, CondReturn::SignalledAfterTimeout);
        r.cond_returned(false, CondReturn::Woken);
        r.cond_returned(false, CondReturn::TimedOut);
        r.cond_returned(false, CondReturn::SignalledAfterTimeout);
        let c = r.counts();
        assert_eq!((c.wakes, c.timeouts, c.late), (1, 2, 1));
        assert_eq!((c.created, c.exited, c.joined), (0, 0, 0));
    }

    /// Counts from several threads at once add up exactly.
    #[test]
    fn concurrent_updates_are_exact() {
        const THREADS: u64 = 8;
        const EACH: u64 = 10_000;
        let r = Arc::new(ThreadRecord::new());
        let hs: Vec<_> = (0..THREADS)
            .map(|_| {
                let r = r.clone();
                thread::spawn(move || {
                    for i in 0..EACH {
                        r.created();
                        let how = match i % 4 {
                            0 => CondReturn::TimedOut,
                            1 => CondReturn::SignalledAfterTimeout,
                            _ => CondReturn::Woken,
                        };
                        r.cond_returned(true, how);
                        r.exited();
                    }
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        let c = r.counts();
        assert_eq!(c.created, THREADS * EACH);
        assert_eq!(c.exited, THREADS * EACH);
        assert_eq!(c.timeouts, THREADS * EACH / 4);
        assert_eq!(c.late, THREADS * EACH / 4);
        assert_eq!(c.wakes, THREADS * EACH / 2);
    }
}
