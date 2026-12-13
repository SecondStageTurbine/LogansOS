// SPDX-License-Identifier: MPL-2.0
//! Kernel-thread timed sleep without `wait-multiplex` (`tick-sleep`, CP-81).
//!
//! `wait_any::sleep_ticks` is the only timed park, and it is compiled only with
//! `wait-multiplex`, which the product image does not build. Without it every
//! kernel-side "nap" (`usb::nap_ticks`, the touchpad's polled fallbacks, the
//! boot input check) was `yield_now` + spin until the deadline tick: a thread
//! that is runnable on every tick for as long as it waits.
//!
//! This is the smallest timed wake: [`SLOTS`] sleepers in one table, each a
//! deadline tick and a wake token. The timer tick ([`on_tick_expire`]) takes
//! every due token and wakes its thread after dropping the table lock.
//!
//! - **No lost wake (CP-8/CP-14).** The sleeper checks its deadline and takes a
//!   slot under `TABLE`, with IF off, and the guard is released only by the
//!   context switch that parks it. A tick on another CPU needs `TABLE` to see
//!   the slot, so it finds the token installed; a tick on this CPU cannot run
//!   in between (IF off).
//! - **Lock order.** `TABLE` → scheduler, in both the sleeper (its park) and
//!   the tick (`wake_thread_token` after `TABLE` is dropped). No governance
//!   lock (I-14(a)).
//! - **Table full.** The sleeper falls back to the old yield loop and counts
//!   it (`full`, `spins`), so a full table is slower, never wrong.
//! - **Scheduler tokens full (B-17, relay 1014 F1).** A park also needs one of
//!   its CPU's 16 scheduler token slots, a separate capacity from this table:
//!   threads parked by the futex, a join or storage I/O can hold all 16 while
//!   this table has room. The park is the fallible one, so that case also falls
//!   back to the yield loop and is counted (`tokens_full`); it never panics.
//! - **Stop.** A kthread stop request does not end a sleep early; the sleep
//!   still ends at its deadline.
//!
//! Feature off: not compiled, and every caller keeps its yield loop.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crate::arch::x86_64::timer::TICKS;
use crate::sched::scheduler::{self, ThreadWakeToken};
use crate::sync::IrqSafeMutex;

/// Sleepers at once. Today's users: the USB port service, the touchpad's
/// polled fallback and the boot input check, at most one each.
pub const SLOTS: usize = 8;

#[derive(Clone, Copy)]
struct Sleeper {
    deadline: u64,
    token: ThreadWakeToken,
}

static TABLE: IrqSafeMutex<[Option<Sleeper>; SLOTS]> = IrqSafeMutex::new([None; SLOTS]);
/// Installed sleepers: the tick's fast path is one relaxed load of this.
static SLEEPING: AtomicUsize = AtomicUsize::new(0);
/// The earliest installed deadline (`u64::MAX` with none).
static EARLIEST: AtomicU64 = AtomicU64::new(u64::MAX);

/// Sleeps that parked, sleeps that found the table full, and yield passes
/// made by those (the overlay's `sleep` field).
static PARKED: AtomicU64 = AtomicU64::new(0);
static FULL: AtomicU64 = AtomicU64::new(0);
static SPINS: AtomicU64 = AtomicU64::new(0);
/// Sleeps that found every scheduler token slot on their CPU taken (they
/// yield-spun too, counted in `SPINS`).
static TOKENS_FULL: AtomicU64 = AtomicU64::new(0);

/// Sleep at least `ticks` timer ticks (at least one).
pub fn sleep_ticks(ticks: u64) {
    sleep_until(TICKS.load(Ordering::Relaxed).saturating_add(ticks.max(1)));
}

/// Sleep until the tick count reaches `deadline`. Returns at once if it
/// already has.
pub fn sleep_until(deadline: u64) {
    let park = park_until(deadline);
    match park {
        Park::Full => {
            FULL.fetch_add(1, Ordering::Relaxed);
        }
        Park::NoToken => {
            TOKENS_FULL.fetch_add(1, Ordering::Relaxed);
        }
        Park::Slept | Park::Due | Park::Refused => {}
    }
    if matches!(park, Park::Full | Park::NoToken) {
        while TICKS.load(Ordering::Relaxed) < deadline {
            SPINS.fetch_add(1, Ordering::Relaxed);
            super::yield_now();
            core::hint::spin_loop();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Park {
    /// Parked, and woken by the tick at or after the deadline.
    Slept,
    /// The deadline had already passed: not parked.
    Due,
    /// No free slot: not parked.
    Full,
    /// No free scheduler token slot on this CPU: not parked.
    NoToken,
    /// The scheduler refused the park: the caller's process is being killed
    /// (`current_must_not_park`). Not parked; the sleep returns at once, as a
    /// thread leaving its process must not wait.
    Refused,
}

/// Park until `deadline`.
#[cfg(not(feature = "neo-test-tick-sleep-control"))]
fn park_until(deadline: u64) -> Park {
    // IF off for the whole check-and-park: the context switch that releases
    // the guard requires an IF-off caller, and this CPU's tick cannot run
    // between the check and the install.
    crate::arch::x86_64::without_interrupts(|| {
        let table = TABLE.lock();
        if TICKS.load(Ordering::Relaxed) >= deadline {
            return Park::Due;
        }
        let Some(free) = table.iter().position(Option::is_none) else {
            return Park::Full;
        };
        // B-17 (relay 1014 F1): the fallible park. With every scheduler token
        // slot on this CPU taken it hands the guard back untouched (nothing
        // installed, nothing switched) and the caller yield-spins instead.
        #[cfg(not(feature = "neo-test-boot-wait-tokens-full-control"))]
        {
            let mut parked = false;
            let ret = scheduler::try_block_current_with_token_and_guard(table, |slots, token| {
                slots[free] = Some(Sleeper { deadline, token });
                SLEEPING.fetch_add(1, Ordering::Relaxed);
                EARLIEST.fetch_min(deadline, Ordering::Relaxed);
                PARKED.fetch_add(1, Ordering::Relaxed);
                parked = true;
            });
            match ret {
                Ok(_) if parked => Park::Slept,
                Ok(_) => Park::Refused,
                Err(_table) => Park::NoToken,
            }
        }
        // Control (`neo-test-boot-wait-tokens-full-control`): the old
        // infallible park, which panics when the token slots are all taken.
        // `boot_wait_tokens_full` must FAIL with it.
        #[cfg(feature = "neo-test-boot-wait-tokens-full-control")]
        {
            PARKED.fetch_add(1, Ordering::Relaxed);
            let _ = scheduler::block_current_with_token_and_guard(table, |slots, token| {
                slots[free] = Some(Sleeper { deadline, token });
                SLEEPING.fetch_add(1, Ordering::Relaxed);
                EARLIEST.fetch_min(deadline, Ordering::Relaxed);
            });
            Park::Slept
        }
    })
}

/// Control (`neo-test-tick-sleep-control`): never parks, so every sleep is
/// the old yield loop. `tick_sleep_selftest` must FAIL `tick_sleep_not_parked`.
#[cfg(feature = "neo-test-tick-sleep-control")]
fn park_until(_deadline: u64) -> Park {
    Park::Full
}

/// Timer tick: wake every sleeper whose deadline has passed.
pub fn on_tick_expire() {
    if SLEEPING.load(Ordering::Relaxed) == 0 {
        return;
    }
    #[cfg(not(any(
        feature = "neo-test-tick-sleep-early-control",
        feature = "neo-test-tick-sleep-no-wake-control"
    )))]
    let now = TICKS.load(Ordering::Relaxed);
    // Control (`neo-test-tick-sleep-early-control`): every sleeper is woken
    // one tick before its deadline. The selftest must FAIL (`woken_early`).
    #[cfg(feature = "neo-test-tick-sleep-early-control")]
    let now = TICKS.load(Ordering::Relaxed) + 1;
    // Control (`neo-test-tick-sleep-no-wake-control`): nothing is ever due,
    // so no sleeper is woken. The selftest must FAIL `tick_sleep_not_parked`
    // within its own wait, not hang to the scenario's timeout.
    #[cfg(feature = "neo-test-tick-sleep-no-wake-control")]
    let now = 0;
    if now < EARLIEST.load(Ordering::Relaxed) {
        return;
    }
    let mut due: [Option<ThreadWakeToken>; SLOTS] = [None; SLOTS];
    {
        let mut table = TABLE.lock();
        let mut earliest = u64::MAX;
        for (slot, out) in table.iter_mut().zip(due.iter_mut()) {
            match *slot {
                Some(s) if s.deadline <= now => {
                    // The selftest's own sleeper (its token names the worker
                    // thread): the real tick of its FIRST expiry. Another
                    // sleeper with the same deadline cannot overwrite it.
                    #[cfg(feature = "neo-test-usb-hotplug")]
                    if s.token.tid == SELFTEST_TID.load(Ordering::Acquire) {
                        let _ = SELFTEST_EXPIRED_AT.compare_exchange(
                            0,
                            TICKS.load(Ordering::Relaxed).max(1),
                            Ordering::AcqRel,
                            Ordering::Acquire,
                        );
                    }
                    *out = Some(s.token);
                    *slot = None;
                    SLEEPING.fetch_sub(1, Ordering::Relaxed);
                }
                Some(s) => earliest = earliest.min(s.deadline),
                None => {}
            }
        }
        EARLIEST.store(earliest, Ordering::Relaxed);
    }
    for token in due.iter().flatten() {
        let _ = scheduler::wake_thread_token(*token, 0);
    }
}

/// Sleeps that found every scheduler token slot on their CPU taken.
#[cfg(feature = "neo-test")]
pub fn tokens_full() -> u64 {
    TOKENS_FULL.load(Ordering::Relaxed)
}

/// `(parked, full, spins)` for the overlay.
pub fn counters() -> (u64, u64, u64) {
    (
        PARKED.load(Ordering::Relaxed),
        FULL.load(Ordering::Relaxed),
        SPINS.load(Ordering::Relaxed),
    )
}

/// The selftest worker's thread id (`u64::MAX`: none) and the real tick at
/// which the tick first expired that thread's token (0: not yet). "Early" is
/// judged at expiry, not only at resume: a thread woken a tick early can
/// still run a tick late (Chad, relay #61). The witness is keyed to the
/// worker's own token, not its deadline: the USB port service can install a
/// different token with the same deadline after the worker's expiry, and a
/// deadline match would let that later expiry overwrite the early one
/// (Chad, relay #70).
#[cfg(feature = "neo-test-usb-hotplug")]
static SELFTEST_TID: AtomicU64 = AtomicU64::new(u64::MAX);
#[cfg(feature = "neo-test-usb-hotplug")]
static SELFTEST_EXPIRED_AT: AtomicU64 = AtomicU64::new(0);

/// The discriminator (`usb_hotplug`): a test thread sleeps 20 ticks. It must
/// park (its token appears in the table), run again no earlier than its
/// deadline, and run again at all, woken by the tick. A deadline already
/// passed returns without parking. Returns `(parked, woken_early, woken,
/// past_skips, slept_ticks)`.
///
/// "Early" is judged twice against the thread's own deadline, never by a
/// possibly slow observer (Chad, relay #56): the real tick at which the tick
/// expired its token (relay #61: a token expired a tick early can still
/// resume a tick late), and the tick it recorded on resuming.
/// A thread never woken is detached, not joined, so the caller fails at once
/// with its own reason instead of hanging to the scenario's timeout.
#[cfg(feature = "neo-test-usb-hotplug")]
pub fn selftest() -> (bool, bool, bool, bool, u64) {
    use crate::sched::kthread::{self, KthreadExitState};
    static WOKE_AT: AtomicU64 = AtomicU64::new(0);
    static START: AtomicU64 = AtomicU64::new(0);
    static DEADLINE: AtomicU64 = AtomicU64::new(0);
    const SLEEP: u64 = 20;
    let ticks_now = || TICKS.load(Ordering::Relaxed);
    // SAFETY: RDTSC has no side effect.
    let tsc = || unsafe { core::arch::x86_64::_rdtsc() };
    // Each pass leaves interrupts on for a real window (CP-73), and the TSC
    // bound ends the wait even if the tick stops.
    let wait_until = |ticks: u64, done: &dyn Fn() -> bool| {
        let deadline = ticks_now().saturating_add(ticks);
        let tsc_deadline = tsc().saturating_add(ticks.saturating_mul(20_000_000));
        while !done() && ticks_now() < deadline && tsc() < tsc_deadline {
            for _ in 0..2_000 {
                core::hint::spin_loop();
            }
            super::yield_now();
        }
        done()
    };
    // The worker's own slot (the port service sleeps in the same table, and
    // can have the same deadline): its token names the worker thread.
    let installed = || {
        let tid = SELFTEST_TID.load(Ordering::Acquire);
        let deadline = DEADLINE.load(Ordering::Acquire);
        deadline != u64::MAX
            && crate::arch::x86_64::without_interrupts(|| {
                TABLE
                    .lock()
                    .iter()
                    .flatten()
                    .any(|s| s.token.tid == tid && s.deadline == deadline)
            })
    };
    WOKE_AT.store(0, Ordering::Release);
    DEADLINE.store(u64::MAX, Ordering::Release);
    SELFTEST_EXPIRED_AT.store(0, Ordering::Release);
    let job = |_stop| {
        SELFTEST_TID.store(
            crate::arch::x86_64::per_cpu::current_thread_id(),
            Ordering::Release,
        );
        let start = TICKS.load(Ordering::Relaxed);
        START.store(start, Ordering::Release);
        DEADLINE.store(start + SLEEP, Ordering::Release);
        sleep_until(start + SLEEP);
        WOKE_AT.store(TICKS.load(Ordering::Relaxed).max(1), Ordering::Release);
        KthreadExitState::Success
    };
    let handle = kthread::spawn_owned("tick-sleep-test", job);
    let parked = wait_until(SLEEP / 2, &installed);
    let woken = wait_until(200, &|| WOKE_AT.load(Ordering::Acquire) != 0);
    if !woken {
        // Still parked (or never ran): do not wait for it.
        let _ = kthread::detach(handle);
        return (parked, false, false, false, 0);
    }
    let _ = kthread::join(&handle);
    let woke_at = WOKE_AT.load(Ordering::Acquire);
    let deadline = DEADLINE.load(Ordering::Acquire);
    let expired_at = SELFTEST_EXPIRED_AT.load(Ordering::Acquire);
    SELFTEST_TID.store(u64::MAX, Ordering::Release);
    // Early if the tick expired its token before the deadline (0: no expiry
    // seen, so not woken by the tick) or it resumed before the deadline.
    let woken_early = expired_at < deadline || woke_at < deadline;
    let slept = woke_at.saturating_sub(START.load(Ordering::Acquire));
    // A deadline already passed: returns on this thread without parking.
    let past_skips = park_until(ticks_now()) == Park::Due;
    (parked, woken_early, woken, past_skips, slept)
}

/// What [`tokens_full_selftest`] saw.
#[cfg(feature = "neo-test-boot-wait-tokens-full")]
pub struct TokensFullReport {
    /// Holder threads parked on the caller's CPU.
    pub holders: usize,
    /// Holders whose park found the token slots full (the fill is complete
    /// when one is refused).
    pub refused: usize,
    /// Holders that ran on another CPU than the caller's.
    pub wrong_cpu: usize,
    /// This table still had a free slot while the token slots were full.
    pub sleep_free: bool,
    /// `tokens_full` and `spins` counted across the waits.
    pub tokens_full: u64,
    pub spins: u64,
    /// Holders woken and joined at the end.
    pub woken: usize,
    pub joined: usize,
}

/// B-17 discriminator (`boot_wait_tokens_full`, relay 1014 F1): fill this
/// CPU's scheduler token slots with parked kernel threads while this table
/// stays free, then run `wait` (the boot thread's wait pass) `waits` times.
/// Each wait must fall back to the yield loop and count `tokens_full`; the old
/// infallible park (`neo-test-boot-wait-tokens-full-control`) panics in the
/// first one. Then every holder is woken and joined.
#[cfg(feature = "neo-test-boot-wait-tokens-full")]
pub fn tokens_full_selftest(waits: u32, wait: impl Fn()) -> TokensFullReport {
    use crate::arch::x86_64::per_cpu;
    use crate::sched::kthread::{self, KthreadExitState, KthreadJoinResult};
    use alloc::vec::Vec;

    /// More than the 16 token slots per CPU, so the fill always ends refused.
    const MAX_HOLDERS: usize = 24;
    static HOLD: IrqSafeMutex<[Option<ThreadWakeToken>; MAX_HOLDERS]> =
        IrqSafeMutex::new([None; MAX_HOLDERS]);
    static HELD: AtomicUsize = AtomicUsize::new(0);
    static REFUSED: AtomicUsize = AtomicUsize::new(0);
    static WRONG_CPU: AtomicUsize = AtomicUsize::new(0);

    let cpu = per_cpu::current_cpu_id();
    let mut handles = Vec::new();
    // Spawn one holder at a time and let it park (or be refused) before the
    // next: the fill ends exactly when this CPU has no free token slot,
    // whatever else already held one.
    for i in 0..MAX_HOLDERS {
        let job = move |_stop| {
            if per_cpu::current_cpu_id() != cpu {
                WRONG_CPU.fetch_add(1, Ordering::AcqRel);
            }
            let ret = crate::arch::x86_64::without_interrupts(|| {
                scheduler::try_block_current_with_token_and_guard(HOLD.lock(), |hold, token| {
                    hold[i] = Some(token);
                    HELD.fetch_add(1, Ordering::AcqRel);
                })
            });
            if ret.is_err() {
                REFUSED.fetch_add(1, Ordering::AcqRel);
            }
            KthreadExitState::Success
        };
        handles.push(kthread::spawn_owned("tokens-full-holder", job));
        let start = TICKS.load(Ordering::Relaxed);
        while HELD.load(Ordering::Acquire) + REFUSED.load(Ordering::Acquire) <= i
            && TICKS.load(Ordering::Relaxed) < start + 500
        {
            super::yield_now();
        }
        if REFUSED.load(Ordering::Acquire) != 0 {
            break;
        }
    }

    let sleep_free =
        crate::arch::x86_64::without_interrupts(|| TABLE.lock().iter().any(Option::is_none));
    let (tokens_before, spins_before) = (
        TOKENS_FULL.load(Ordering::Relaxed),
        SPINS.load(Ordering::Relaxed),
    );
    for _ in 0..waits {
        wait();
    }
    let tokens_full = TOKENS_FULL.load(Ordering::Relaxed) - tokens_before;
    let spins = SPINS.load(Ordering::Relaxed) - spins_before;

    let tokens: [Option<ThreadWakeToken>; MAX_HOLDERS] =
        crate::arch::x86_64::without_interrupts(|| {
            core::mem::replace(&mut *HOLD.lock(), [None; MAX_HOLDERS])
        });
    let woken = tokens
        .iter()
        .flatten()
        .filter(|t| {
            matches!(
                scheduler::wake_thread_token(**t, 0),
                scheduler::WakeTokenResult::Woken
            )
        })
        .count();
    let joined = handles
        .iter()
        .filter(|h| {
            matches!(
                h.join(),
                KthreadJoinResult::Exited(KthreadExitState::Success)
            )
        })
        .count();
    TokensFullReport {
        holders: HELD.load(Ordering::Acquire),
        refused: REFUSED.load(Ordering::Acquire),
        wrong_cpu: WRONG_CPU.load(Ordering::Acquire),
        sleep_free,
        tokens_full,
        spins,
        woken,
        joined,
    }
}
