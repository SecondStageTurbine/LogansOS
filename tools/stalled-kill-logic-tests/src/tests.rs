// SPDX-License-Identifier: MPL-2.0
use std::cell::Cell;

use crate::stalled_kill_logic::{
    Limiter, ParkClock, REPORTS_PER_BOUND, Seen, mark, observe, segment, woken,
};

const BOUND: u64 = 1000;
const GAP: u64 = BOUND / REPORTS_PER_BOUND;

/// A model: `positions` token slots, each empty or holding a parked,
/// kill-deferred thread's clock; the checker's limiter; a clock the test
/// moves; what the checker has printed.
struct Model {
    now: Cell<u64>,
    slots: Vec<Option<ParkClock>>,
    limiter: Limiter,
    suppressed: u64,
    /// (position, ticks, suppressed count printed with it)
    reports: Vec<(usize, u64, u64)>,
}

impl Model {
    fn new(positions: usize) -> Self {
        Self {
            now: Cell::new(1),
            slots: vec![None; positions],
            limiter: Limiter::default(),
            suppressed: 0,
            reports: Vec::new(),
        }
    }
    fn at(&self, tick: u64) {
        assert!(tick >= self.now.get(), "time goes forward");
        self.now.set(tick);
    }
    /// A thread parks in `position` (a fresh park: no clock yet).
    fn park(&mut self, position: usize) {
        self.slots[position] = Some(ParkClock::default());
    }
    /// The thread in `position` is woken and leaves the slot.
    fn wake(&mut self, position: usize) {
        let mut park = self.slots[position].take().expect("a parked thread");
        let now = &self.now;
        if woken(&mut park, BOUND, &|| now.get()) {
            self.suppressed += 1;
        }
        assert_eq!(park, ParkClock::default(), "a woken thread has no clock");
    }
    /// One pass of the checker, as the scheduler does it: from the cursor,
    /// wrapping, reading the time inside `observe`, one report at most.
    fn pass(&mut self) {
        let positions = self.slots.len();
        let start = self.limiter.cursor;
        for offset in 0..positions {
            let position = (start + offset) % positions;
            let Some(park) = self.slots[position].as_mut() else {
                continue;
            };
            let now = &self.now;
            let seen = observe(park, &mut self.limiter, position, positions, BOUND, &|| {
                now.get()
            });
            if let Seen::Report { ticks } = seen {
                self.reports
                    .push((position, ticks, std::mem::take(&mut self.suppressed)));
                break;
            }
        }
    }
    /// Run the checker once per tick up to `tick`.
    fn run_to(&mut self, tick: u64) {
        while self.now.get() < tick {
            self.now.set(self.now.get() + 1);
            self.pass();
        }
    }
}

// ---- what is timed ----

#[test]
fn a_park_is_reported_once_when_it_outlasts_the_bound() {
    let mut m = Model::new(4);
    m.park(2);
    m.run_to(BOUND); // first seen at tick 2: not yet a bound old
    assert!(m.reports.is_empty());
    m.run_to(5 * BOUND);
    assert_eq!(m.reports, [(2, BOUND, 0)], "once, however long it stays");
}

#[test]
fn a_holder_that_keeps_being_woken_is_never_reported() {
    let mut m = Model::new(4);
    // Forty parks of 100 ticks each: four bounds in all.
    for round in 0..40u64 {
        m.park(1);
        m.run_to(1 + (round + 1) * 100);
        m.wake(1);
    }
    assert!(m.reports.is_empty());
    assert_eq!(m.suppressed, 0, "nothing was owed either");
}

#[test]
fn a_second_stall_of_the_same_thread_is_a_second_report() {
    let mut m = Model::new(4);
    m.park(0);
    m.run_to(2 * BOUND);
    m.wake(0);
    m.park(0);
    m.run_to(5 * BOUND);
    assert_eq!(m.reports.len(), 2);
}

// ---- A: the time is read under the lock, not before it ----

/// Relay 740's interleaving. The checker starts a pass at tick 100. Before
/// it reaches the thread's CPU, the thread is woken and parks again, at tick
/// 150. The checker then takes that CPU's lock and sees the new park.
///
/// If the pass had sampled the time at its start and stamped the park with
/// that sample, the park would carry tick 100, from before it began, and at
/// tick 1100 it would be reported as a bound old although it began at 150.
/// `observe` reads the clock itself, when it is called (under the lock), so
/// the stamp is 150.
#[test]
fn a_new_park_is_never_stamped_with_a_time_from_before_it_began() {
    let now = Cell::new(100u64);
    let clock = || now.get();
    let mut limiter = Limiter::default();

    // The pass begins at 100. (Its own throttle reads the time here; that
    // reading is not passed to `observe`, which takes no time argument.)
    let pass_began = clock();

    // Meanwhile: wake at 120, park again at 150.
    let mut park = ParkClock {
        since: 5,
        reported: false,
    };
    now.set(120);
    assert!(!woken(&mut park, BOUND, &clock));
    now.set(150);
    // The checker reaches the thread now, under its lock.
    assert_eq!(
        observe(&mut park, &mut limiter, 0, 4, BOUND, &clock),
        Seen::Started
    );
    assert_eq!(
        park.since, 150,
        "stamped when seen, not when the pass began"
    );
    assert_ne!(park.since, pass_began);

    // At 1100 the stale stamp would make it exactly a bound old.
    now.set(pass_began + BOUND);
    assert_eq!(
        observe(&mut park, &mut limiter, 0, 4, BOUND, &clock),
        Seen::Nothing
    );
    // It is reported only when this park is really a bound old.
    now.set(150 + BOUND);
    assert_eq!(
        observe(&mut park, &mut limiter, 0, 4, BOUND, &clock),
        Seen::Report { ticks: BOUND }
    );
}

/// The same for `terminate`'s marking: it reads the clock when called.
#[test]
fn the_mark_reads_the_clock_when_it_is_called() {
    let now = Cell::new(100u64);
    let clock = || now.get();
    let mut park = ParkClock::default();
    now.set(150);
    mark(&mut park, &clock);
    assert_eq!(park.since, 150);
    // A running clock is not restarted by a second kill of the same thread.
    now.set(900);
    mark(&mut park, &clock);
    assert_eq!(park.since, 150);
    // At tick 0 the stamp is 1, so 0 still means "no clock".
    let mut early = ParkClock::default();
    now.set(0);
    mark(&mut early, &clock);
    assert_eq!(early.since, 1);
}

// ---- B and C: the limit, the cursor and the suppressed count ----

#[test]
fn reports_are_at_most_four_per_bound() {
    let mut m = Model::new(16);
    for position in 0..16 {
        m.park(position);
    }
    m.run_to(BOUND + 2);
    assert_eq!(m.reports.len(), 1, "all sixteen are owed; one is made");
    m.run_to(2 * BOUND + 2);
    assert_eq!(m.reports.len(), 1 + REPORTS_PER_BOUND as usize);
    for pair in m.reports.windows(2) {
        // Each report's ticks are measured from the same start (tick 2).
        assert!(pair[1].1 - pair[0].1 >= GAP, "{pair:?}");
    }
}

/// Six threads in slots 0 to 5 that stall, are reported, are woken and stall
/// again, for ever; and one in slot 7 that stalls once and never wakes.
/// There is always an earlier slot owed a report when the limit allows one.
/// Runs for twenty bounds; `pin_cursor` forces every scan to start at slot 0.
fn recurring_holders_ahead_of_a_stalled_one(pin_cursor: bool) -> Model {
    let mut m = Model::new(8);
    for position in [0, 1, 2, 3, 4, 5, 7] {
        m.park(position);
    }
    while m.now.get() < 20 * BOUND {
        m.now.set(m.now.get() + 1);
        if pin_cursor {
            m.limiter.cursor = 0;
        }
        let before = m.reports.len();
        m.pass();
        if m.reports.len() > before {
            let position = m.reports[before].0;
            if position != 7 {
                // Its device answers at last; it waits again at once.
                m.wake(position);
                m.park(position);
            }
        }
    }
    m
}

/// C: threads in earlier slots that stall again and again cannot keep a
/// permanently stalled thread in a later slot from ever being reported.
#[test]
fn a_stalled_thread_in_a_later_slot_is_reached_past_recurring_ones() {
    let m = recurring_holders_ahead_of_a_stalled_one(false);
    assert_eq!(
        m.reports.iter().filter(|r| r.0 == 7).count(),
        1,
        "slot 7 is reported, and once: it never woke. {:?}",
        m.reports
    );
    assert!(m.reports.len() > 40, "the others kept being reported too");
}

/// The control: the same run with every scan starting at slot 0 never
/// reaches slot 7. This is what the cursor is for.
#[test]
fn without_the_cursor_the_later_slot_starves() {
    let m = recurring_holders_ahead_of_a_stalled_one(true);
    assert!(m.reports.len() > 40);
    assert!(
        m.reports.iter().all(|(position, _, _)| *position != 7),
        "{:?}",
        m.reports
    );
}

/// B: a stalled park that ends while the limit holds its report back is not
/// reported. It is counted, and the count is printed with the next report.
#[test]
fn a_stalled_park_that_ends_unreported_is_counted_and_the_count_is_printed() {
    let mut m = Model::new(8);
    for position in 0..6 {
        m.park(position);
    }
    // All six are a bound old at tick BOUND + 2; one report is made.
    m.run_to(BOUND + 2);
    assert_eq!(m.reports.len(), 1);
    let reported = m.reports[0].0;
    // Before the limit allows a second, three of the other five are woken.
    let others: Vec<usize> = (0..6).filter(|p| *p != reported).collect();
    for position in &others[..3] {
        m.wake(*position);
    }
    assert_eq!(
        m.suppressed, 3,
        "each was owed a report and did not get one"
    );
    // The next report carries the count, and clears it.
    m.run_to(BOUND + 2 + GAP);
    assert_eq!(m.reports.len(), 2);
    assert_eq!(m.reports[1].2, 3, "printed with the next report");
    assert_eq!(m.suppressed, 0);
    // A woken thread whose park was reported, or was short, is not counted.
    m.wake(reported);
    m.park(0);
    m.at(m.now.get() + 10);
    m.wake(0);
    assert_eq!(m.suppressed, 0);
}

#[test]
fn held_back_is_not_marked_so_a_later_pass_reports_it() {
    let now = Cell::new(1u64);
    let clock = || now.get();
    let mut limiter = Limiter::default();
    let (mut a, mut b) = (ParkClock::default(), ParkClock::default());
    observe(&mut a, &mut limiter, 0, 2, BOUND, &clock);
    observe(&mut b, &mut limiter, 1, 2, BOUND, &clock);
    now.set(1 + BOUND);
    assert!(matches!(
        observe(&mut a, &mut limiter, 0, 2, BOUND, &clock),
        Seen::Report { .. }
    ));
    assert_eq!(
        limiter.cursor, 1,
        "the scan next starts after the one reported"
    );
    assert_eq!(
        observe(&mut b, &mut limiter, 1, 2, BOUND, &clock),
        Seen::HeldBack
    );
    assert!(!b.reported);
    now.set(1 + BOUND + GAP);
    assert!(matches!(
        observe(&mut b, &mut limiter, 1, 2, BOUND, &clock),
        Seen::Report { .. }
    ));
    assert_eq!(limiter.cursor, 0, "and wraps");
}

// ---- the scan's segments ----

#[test]
fn the_segments_visit_every_position_once_from_the_cursor() {
    let (cpus, slots) = (4usize, 16usize);
    for cursor in 0..cpus * slots + 3 {
        let mut order = Vec::new();
        for k in 0..=cpus {
            let (cpu, range) = segment(cursor, k, cpus, slots);
            assert!(cpu < cpus);
            order.extend(range.map(|slot| cpu * slots + slot));
        }
        let expected: Vec<usize> = (0..cpus * slots)
            .map(|offset| (cursor + offset) % (cpus * slots))
            .collect();
        assert_eq!(order, expected, "cursor {cursor}");
    }
    // One CPU: the two segments are the same CPU, split at the cursor.
    assert_eq!(segment(5, 0, 1, 16), (0, 5..16));
    assert_eq!(segment(5, 1, 1, 16), (0, 0..5));
}
