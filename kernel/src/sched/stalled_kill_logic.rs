// SPDX-License-Identifier: MPL-2.0
//! OT-101 F3: the decisions of the stalled-kill report, as pure functions,
//! so the host can test them (`tools/stalled-kill-logic-tests`). The
//! scheduler holds the state and the locks and calls these; nothing here
//! prints, locks or reads a global.
//!
//! **What is timed** is one park of a thread whose kill is deferred by its
//! holds. The clock starts at the first observation of that park and ends
//! when the thread is woken.
//!
//! **The time is read by these functions, not handed to them.** Each takes a
//! `clock` and calls it. The scheduler calls them with the scheduler lock of
//! the queue that holds the thread already taken, so the time read is one at
//! which the thread is known to be in this park. A caller that sampled the
//! time first and took the lock afterwards could stamp a new park with a
//! time from before it began (relay 740, item A); with this shape there is
//! no earlier sample to pass.
//!
//! **The limit, and exactly what it promises.** At most one report per
//! `bound / REPORTS_PER_BOUND` ticks, over all threads. So:
//! - a thread that stays stalled is reported: the scan starts just after the
//!   last thread reported ([`Limiter::cursor`]), so no thread can be passed
//!   over for ever by others ahead of it in the tables;
//! - a stalled park that **ends** while the limit was holding its report
//!   back is not reported. It is counted ([`woken`] says so), and the next
//!   report that is made carries the count. Not every stalled park gets a
//!   line; every one that did not is in a printed number.

/// Reports allowed per bound, over all threads.
pub const REPORTS_PER_BOUND: u64 = 4;

/// One thread's clock for its current park.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ParkClock {
    /// The tick the park was first observed at (0: not observed yet).
    pub since: u64,
    /// This park's report was made.
    pub reported: bool,
}

/// The checker's own state. Only the checker changes it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Limiter {
    /// No report before this tick.
    pub next_report: u64,
    /// The scan position to start from: one past the last thread reported.
    pub cursor: usize,
}

/// What the checker does with one parked, kill-deferred thread.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Seen {
    /// First seen in this park: its clock was started.
    Started,
    /// The park has not outlasted the bound, or was reported already.
    Nothing,
    /// The park has outlasted the bound, but the limit holds its report
    /// back. It stays owed: a later pass reports it if it is still parked.
    HeldBack,
    /// Report it: it has not been woken for this many ticks.
    Report { ticks: u64 },
}

/// The checker sees a parked thread whose kill is deferred, at scan position
/// `position` of `positions`. `clock` is read here (see the module note).
pub fn observe(
    park: &mut ParkClock,
    limiter: &mut Limiter,
    position: usize,
    positions: usize,
    bound: u64,
    clock: &dyn Fn() -> u64,
) -> Seen {
    let now = clock();
    if park.since == 0 {
        // `max(1)` keeps 0 as "not observed".
        park.since = now.max(1);
        park.reported = false;
        return Seen::Started;
    }
    let ticks = now.saturating_sub(park.since);
    if ticks < bound || park.reported {
        return Seen::Nothing;
    }
    if now < limiter.next_report {
        return Seen::HeldBack;
    }
    park.reported = true;
    limiter.next_report = now + (bound / REPORTS_PER_BOUND).max(1);
    limiter.cursor = (position + 1) % positions.max(1);
    Seen::Report { ticks }
}

/// `terminate` leaves a parked thread because of its holds: start its clock
/// if it is not running. `clock` is read here, under the same lock.
pub fn mark(park: &mut ParkClock, clock: &dyn Fn() -> u64) {
    if park.since == 0 {
        park.since = clock().max(1);
        park.reported = false;
    }
}

/// The thread is woken: its park is over and its clock is cleared. Returns
/// whether the park had outlasted the bound without its report being made,
/// which the caller counts as suppressed.
pub fn woken(park: &mut ParkClock, bound: u64, clock: &dyn Fn() -> u64) -> bool {
    let owed = park.since != 0 && !park.reported && clock().saturating_sub(park.since) >= bound;
    *park = ParkClock::default();
    owed
}

/// The scan visits `cpus * slots` positions, position `cpu * slots + slot`,
/// starting at `cursor` and wrapping. It takes one scheduler lock at a time,
/// so it goes in `cpus + 1` segments: segment `k` is a CPU and a range of
/// its slots. The first CPU is visited twice, its slots from the cursor on
/// first and the ones before it last.
pub fn segment(
    cursor: usize,
    k: usize,
    cpus: usize,
    slots: usize,
) -> (usize, core::ops::Range<usize>) {
    let cursor = cursor % (cpus * slots).max(1);
    let (first_cpu, first_slot) = (cursor / slots, cursor % slots);
    let cpu = (first_cpu + k) % cpus;
    let range = if k == 0 {
        first_slot..slots
    } else if k == cpus {
        0..first_slot
    } else {
        0..slots
    };
    (cpu, range)
}
