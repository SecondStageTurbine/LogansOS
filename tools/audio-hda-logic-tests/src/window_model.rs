// SPDX-License-Identifier: MPL-2.0
//! A model of the test kernel's INTCTL read-back and its window protocol
//! (`kernel/src/drivers/audio/hda.rs`: `intctl_enable!`, `isr_window_open`,
//! `isr_window_close`; CP-124). The steps are written out here from the
//! driver's code; this is a model, not the driver's code compiled for the
//! host. SeqCst atomics and the uncached register are one shared,
//! sequentially consistent memory, which is what the driver relies on.
//!
//! It walks every interleaving of one interrupt handler and a run of
//! enabling writes (the service's re-arms, a stream start) on another CPU,
//! one after another as the driver lock orders them. Every wait is bounded
//! as in the driver: at any step of a wait the model may take the bound's
//! escape (count a timeout and go on), so every schedule the bounded code
//! can take is in the walk (Atlas, relay 920 item 3). The handler's retries
//! share one budget (item 2).
//!
//! The verdict is the check's: it reads the counts after everything has
//! stopped (the driver's check re-reads them after `hda::stop`), and passes
//! only with no timeout and the read-back the handler's kind must give
//! (0 for a handler that masks, nonzero for one that doesn't).
//!
//! What it shows:
//! - the old classification excuses a handler that never masked;
//! - with the window, **every** compromised read-back (a masking handler
//!   reading nonzero, or the reverse) comes with a timeout, so the verdict
//!   fails; and with no timeout the read-back is exactly what the handler
//!   did;
//! - the handler's total budget bounds its retries however many writes come;
//!   without it the retries grow with the writes, all with no timeout;
//! - removing either half of the protocol lets a compromised read pass.

use std::collections::HashSet;

const ENABLED: u32 = 0xc000_0000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
struct State {
    reg: u32,
    enables: u32,
    window: bool,
    /// Handler step, retries taken, budget used.
    h: u8,
    retries: u8,
    spent: u8,
    /// Writer step and the writes done so far.
    w: u8,
    writes: u8,
    timeouts: u8,
    read: Option<u32>,
    // The old scheme's samples.
    e0: u32,
    e1: u32,
}

#[derive(Clone, Copy)]
struct Variant {
    masks: bool,
    protocol: bool,
    writer_waits: bool,
    handler_checks: bool,
    /// The handler's total budget across retries (`None`: per-wait only,
    /// the shape relay 920 found unbounded).
    budget: Option<u8>,
    /// Enabling writes in the run.
    writes: u8,
}

const fn variant(masks: bool, protocol: bool) -> Variant {
    Variant {
        masks,
        protocol,
        writer_waits: true,
        handler_checks: true,
        budget: Some(3),
        writes: 1,
    }
}

const H_DONE: u8 = 99;
const W_DONE: u8 = 99;

fn handler_steps(v: Variant, s: State) -> Vec<State> {
    let mut out = Vec::new();
    let mut n = s;
    if !v.protocol {
        // The old scheme: sample, mask, read, sample.
        match s.h {
            0 => n.e0 = s.enables,
            1 => {
                if v.masks {
                    n.reg = 0;
                }
            }
            2 => n.read = Some(s.reg),
            3 => {
                n.e1 = s.enables;
                n.h = H_DONE;
                return vec![n];
            }
            _ => return out,
        }
        n.h = s.h + 1;
        return vec![n];
    }
    match s.h {
        // isr_window_open: window = true.
        0 => {
            n.window = true;
            n.h = 1;
            out.push(n);
        }
        // Load the counter: even (or the half removed) -> mask.
        1 => {
            if !v.handler_checks || s.enables.is_multiple_of(2) {
                n.h = 3;
            } else {
                n.window = false;
                n.retries += 1;
                n.h = 2;
            }
            out.push(n);
        }
        // Wait for the write to land, on the shared budget.
        2 => {
            let exhausted = v.budget.is_some_and(|b| s.spent + 1 >= b);
            if s.enables.is_multiple_of(2) && !exhausted {
                // It landed: one unit spent, start again.
                n.spent += 1;
                n.h = 0;
                out.push(n);
            }
            // The bound's escape, at any step of the wait.
            if v.budget.is_some() {
                let mut t = s;
                t.timeouts += 1;
                t.window = true;
                t.h = 3;
                out.push(t);
            }
        }
        3 => {
            if v.masks {
                n.reg = 0;
            }
            n.h = 4;
            out.push(n);
        }
        4 => {
            n.read = Some(s.reg);
            n.h = 5;
            out.push(n);
        }
        5 => {
            n.window = false;
            n.h = H_DONE;
            out.push(n);
        }
        _ => {}
    }
    out
}

fn writer_steps(v: Variant, s: State) -> Vec<State> {
    let mut out = Vec::new();
    if s.writes >= v.writes {
        return out;
    }
    let mut n = s;
    match s.w {
        0 => {
            n.enables += 1;
            n.w = 1;
            out.push(n);
        }
        // Wait while the window is open; at any step, the bound's escape.
        1 => {
            let waits = v.protocol && v.writer_waits && s.window;
            if !waits {
                n.w = 2;
                out.push(n);
            } else {
                let mut t = s;
                t.timeouts += 1;
                t.w = 2;
                out.push(t);
            }
        }
        2 => {
            n.reg = ENABLED;
            n.w = 3;
            out.push(n);
        }
        3 => {
            n.enables += 1;
            n.writes += 1;
            n.w = if n.writes >= v.writes { W_DONE } else { 0 };
            out.push(n);
        }
        _ => {}
    }
    out
}

/// Every final state, over every interleaving. A run that can't end (a
/// deadlock, or more steps than any bounded run takes) fails the walk.
fn finals(v: Variant) -> Vec<State> {
    let start = State {
        reg: ENABLED,
        enables: 0,
        window: false,
        h: 0,
        retries: 0,
        spent: 0,
        w: 0,
        writes: 0,
        timeouts: 0,
        read: None,
        e0: 0,
        e1: 0,
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut stack = vec![(start, 0u32)];
    while let Some((s, depth)) = stack.pop() {
        assert!(depth < 400, "a run that never ends: {s:?}");
        if !seen.insert(s) {
            continue;
        }
        let writer_done = s.writes >= v.writes;
        if s.h == H_DONE && writer_done {
            out.push(s);
            continue;
        }
        let next: Vec<State> = handler_steps(v, s)
            .into_iter()
            .chain(writer_steps(v, s))
            .collect();
        assert!(!next.is_empty(), "deadlock: {s:?}");
        for n in next {
            stack.push((n, depth + 1));
        }
    }
    out
}

/// The check's verdict on a final state.
fn passes(masks: bool, s: &State) -> bool {
    let read_ok = if masks {
        s.read == Some(0)
    } else {
        s.read.is_some_and(|r| r != 0)
    };
    s.timeouts == 0 && read_ok
}

/// The read-back is wrong for the handler's kind.
fn compromised(masks: bool, s: &State) -> bool {
    if masks {
        s.read != Some(0)
    } else {
        s.read == Some(0)
    }
}

/// The old classification: masked, raced (excused) or unmasked.
fn old_class(s: &State) -> &'static str {
    match s.read {
        Some(0) => "masked",
        Some(_) if !s.e0.is_multiple_of(2) || s.e1 != s.e0 => "raced",
        Some(_) => "unmasked",
        None => unreachable!(),
    }
}

#[test]
fn the_old_classification_excuses_a_handler_that_never_masked() {
    let runs = finals(variant(false, false));
    // Atlas's relay-903 interleaving: the re-arm overlaps the read of a
    // handler that skipped its mask, and the read is filed as raced.
    assert!(runs.iter().any(|s| old_class(s) == "raced"));
    // And a handler that masks can read nonzero (why the class existed).
    let runs = finals(variant(true, false));
    assert!(runs.iter().any(|s| s.read != Some(0)));
}

#[test]
fn every_compromised_read_back_fails_the_verdict() {
    for masks in [true, false] {
        for writes in 1..=4 {
            let v = Variant {
                writes,
                ..variant(masks, true)
            };
            let runs = finals(v);
            assert!(!runs.is_empty());
            for s in &runs {
                // The universal claim, now over the bounded protocol: a
                // wrong read-back always comes with a timeout, so it fails.
                if compromised(masks, s) {
                    assert!(s.timeouts > 0, "a compromised read with no timeout: {s:?}");
                    assert!(!passes(masks, s));
                }
                // With no timeout, the read-back is what the handler did.
                if s.timeouts == 0 {
                    assert!(passes(masks, s), "{s:?}");
                }
                // Every write completes: the re-arm is never lost, only
                // ordered after the read-back or before the mask.
                assert_eq!(s.enables, u32::from(writes) * 2);
            }
            // Passing runs exist (the protocol can succeed).
            assert!(runs.iter().any(|s| passes(masks, s)));
        }
    }
}

#[test]
fn a_writer_timeout_with_the_window_open_is_caught() {
    // Atlas's relay-920 item 1 schedule: H opens, sees even, masks; W
    // publishes odd, runs out its wait and writes; H reads nonzero. It is
    // in the walk, and its verdict fails on the timeout.
    let runs = finals(variant(true, true));
    let caught = runs
        .iter()
        .any(|s| s.read == Some(ENABLED) && s.timeouts > 0 && !passes(true, s));
    assert!(caught);
}

#[test]
fn the_handler_budget_bounds_its_retries_however_many_writes_come() {
    // Atlas's relay-920 item 2 schedule: each write lands just as the
    // handler re-checks, and the next one starts before its next load.
    // Without a total budget the retries grow with the writes, all with no
    // timeout (the shape the driver had).
    for writes in 1..=5u8 {
        let unbounded = finals(Variant {
            budget: None,
            writes,
            ..variant(true, true)
        });
        let most = unbounded
            .iter()
            .filter(|s| s.timeouts == 0)
            .map(|s| s.retries)
            .max()
            .unwrap();
        assert_eq!(most, writes, "unbounded: retries track the writes");
    }
    // With the budget, retries stay under it whatever the writes, and a run
    // that hits it has a timeout (so it fails).
    let budget = 3;
    for writes in 1..=6u8 {
        let runs = finals(Variant {
            budget: Some(budget),
            writes,
            ..variant(true, true)
        });
        for s in &runs {
            assert!(s.retries <= budget, "{s:?}");
            if s.retries == budget {
                assert!(s.timeouts > 0 && !passes(true, s), "{s:?}");
            }
        }
    }
}

#[test]
fn both_halves_of_the_window_are_needed() {
    // Without either half, a masking handler can read nonzero with no
    // timeout: a compromised read that passes the timeout check.
    for (writer_waits, handler_checks) in [(false, true), (true, false)] {
        let runs = finals(Variant {
            writer_waits,
            handler_checks,
            ..variant(true, true)
        });
        assert!(
            runs.iter().any(|s| s.read != Some(0) && s.timeouts == 0),
            "writer_waits={writer_waits} handler_checks={handler_checks}"
        );
    }
}
