// SPDX-License-Identifier: MPL-2.0
//! Host tests for `kernel/src/drivers/usb/halt_logic.rs` (B-23), the pure
//! decisions of halted-endpoint recovery
//! (`docs/THINK-2026-12-13-usb-halt-recovery.md` §4 "Host tests").
//!
//! The fake controllers below script each command's answer, so the races the
//! trap bank names (H3, H4, H10, H14) run against the real sequence code.

use super::halt_logic::*;

// --- §3.1 classification ----------------------------------------------------

#[test]
fn classification_table() {
    use Class::*;
    use Host::*;
    for host in [Xhci, Ehci] {
        assert_eq!(classify(host, 1), Normal);
        assert_eq!(classify(host, 13), Normal);
        assert_eq!(classify(host, 6), Halting, "stall");
        assert_eq!(classify(host, 3), Halting, "babble");
        assert_eq!(classify(host, 4), Halting, "transaction error");
        assert_eq!(classify(host, 0), Unclassified);
        assert_eq!(classify(host, 5), Unclassified);
        assert_eq!(classify(host, 21), Unclassified);
        assert_eq!(classify(host, 255), Unclassified);
    }
    // H11: split transaction error halts on xHCI; EHCI has no such code.
    assert_eq!(classify(Xhci, 36), Halting);
    assert_eq!(classify(Ehci, 36), Unclassified);
    // Data buffer error: a halted qTD on EHCI, not a halting code on xHCI.
    assert_eq!(classify(Ehci, 2), Halting);
    assert_eq!(classify(Xhci, 2), Unclassified);
}

// --- §3.3 step 6, H8: the TT rule -------------------------------------------

#[test]
fn tt_rule_per_controller_kind_and_code() {
    use Host::*;
    use PipeKind::*;
    // Not split: never.
    for host in [Xhci, Ehci] {
        for kind in [Bulk, Interrupt] {
            for code in [2, 3, 4, 6, 36] {
                assert!(!tt_clear(host, kind, false, code));
            }
        }
    }
    // Interrupt pipes: never, on either controller.
    for code in [2, 3, 4, 6, 36] {
        assert!(!tt_clear(Xhci, Interrupt, true, code));
        assert!(!tt_clear(Ehci, Interrupt, true, code));
    }
    // xHCI bulk split: every halting code, functional STALL included.
    for code in [3, 4, 6, 36] {
        assert!(tt_clear(Xhci, Bulk, true, code), "xhci code {code}");
    }
    assert!(!tt_clear(Xhci, Bulk, true, 2), "not a halting code on xHCI");
    // EHCI bulk split: every halting code except STALL.
    for code in [2, 3, 4] {
        assert!(tt_clear(Ehci, Bulk, true, code), "ehci code {code}");
    }
    assert!(
        !tt_clear(Ehci, Bulk, true, 6),
        "EHCI: no TT clear after a STALL"
    );
    // Non-halting codes never.
    for host in [Xhci, Ehci] {
        assert!(!tt_clear(host, Bulk, true, 1));
        assert!(!tt_clear(host, Bulk, true, 13));
        assert!(!tt_clear(host, Bulk, true, 99));
    }
}

// --- §3.4: budgets, window, backoff -----------------------------------------

#[test]
fn backoff_schedule() {
    assert_eq!(
        [
            backoff_ticks(0),
            backoff_ticks(1),
            backoff_ticks(2),
            backoff_ticks(5)
        ],
        [2, 4, 8, 8]
    );
}

#[test]
fn window_slides() {
    let mut w: Window<3> = Window::new();
    assert!(w.charge(0));
    assert!(w.charge(100));
    assert!(w.charge(200));
    assert!(!w.charge(300), "three in 10 s");
    assert_eq!(w.used(999), 3);
    // At 1000 the first start (tick 0) leaves the window.
    assert_eq!(w.used(1000), 2);
    assert!(w.charge(1000));
    assert!(!w.charge(1050));
    assert_eq!(w.used(1100), 2, "tick 100 left at 1100");
}

/// Drive one pipe through record → admit → finish.
fn attempt(
    p: &mut PipeRecovery,
    dev: &mut Window<DEVICE_ATTEMPTS>,
    now: u64,
    out: Outcome,
) -> Admit {
    let a = p.admit(dev, now);
    if let Admit::Go { .. } = a {
        p.finish(out, now + 1);
    }
    a
}

#[test]
fn record_sets_halted_with_backoff_and_holds_the_pipe() {
    let mut p = PipeRecovery::new();
    assert!(!p.held());
    assert!(p.record(6, 100));
    assert!(p.held());
    assert_eq!(
        p.state,
        State::Halted {
            code: 6,
            at: 100,
            eligible: 102
        }
    );
    // A second halting completion from the same ring is already covered.
    assert!(!p.record(4, 101));
    let mut dev = Window::new();
    assert_eq!(p.admit(&mut dev, 101), Admit::Wait, "still backing off");
    assert_eq!(p.admit(&mut dev, 102), Admit::Go { k: 1 });
    assert_eq!(p.state, State::Recovering { code: 6 });
    // H7: only one recovery at a time — a Recovering pipe is not admitted again.
    assert_eq!(p.admit(&mut dev, 103), Admit::Wait);
    assert!(!p.record(6, 103), "no record while recovering");
}

#[test]
fn failed_attempt_returns_to_halted_and_keeps_counting() {
    let mut p = PipeRecovery::new();
    let mut dev = Window::new();
    p.record(6, 0);
    assert_eq!(
        attempt(&mut p, &mut dev, 2, Outcome::Failed(Stage::DeviceClear)),
        Admit::Go { k: 1 }
    );
    // Back to Halted with the second backoff (40 ms) from the finish time.
    assert_eq!(
        p.state,
        State::Halted {
            code: 6,
            at: 3,
            eligible: 7
        }
    );
    assert_eq!(
        attempt(&mut p, &mut dev, 7, Outcome::Failed(Stage::Quiesce)),
        Admit::Go { k: 2 }
    );
    assert_eq!(
        p.state,
        State::Halted {
            code: 6,
            at: 8,
            eligible: 16
        }
    );
    assert_eq!(
        attempt(&mut p, &mut dev, 16, Outcome::Failed(Stage::Quiesce)),
        Admit::Go { k: 3 }
    );
    // H6: the budget is spent: the next admission gives up.
    assert_eq!(p.admit(&mut dev, 100), Admit::GiveUp { tries: 3 });
    assert_eq!(p.state, State::Dead { code: 6 });
    // Dead is terminal: no record, no admission.
    assert!(!p.record(6, 2000));
    assert_eq!(p.admit(&mut dev, 5000), Admit::Wait);
}

#[test]
fn success_does_not_reset_the_window() {
    let mut p = PipeRecovery::new();
    let mut dev = Window::new();
    for round in 0..3u64 {
        let t = round * 100;
        assert!(p.record(6, t));
        assert_eq!(
            attempt(&mut p, &mut dev, t + 50, Outcome::Recovered),
            Admit::Go {
                k: round as usize + 1
            }
        );
        assert_eq!(p.state, State::Running);
    }
    // A fourth halt inside the same 10 s: the pipe's budget is spent.
    assert!(p.record(6, 400));
    assert_eq!(p.admit(&mut dev, 450), Admit::GiveUp { tries: 3 });
    // But a pipe that halts again after the window slid recovers.
    let mut q = PipeRecovery::new();
    let mut dev2 = Window::new();
    for t in [0u64, 100, 200] {
        q.record(6, t);
        attempt(&mut q, &mut dev2, t + 10, Outcome::Recovered);
    }
    q.record(6, 1500);
    assert!(matches!(q.admit(&mut dev2, 1510), Admit::Go { .. }));
}

#[test]
fn device_budget_spans_pipes() {
    let mut dev = Window::new();
    let mut pipes = [PipeRecovery::new(); 4];
    let mut go = 0;
    for (i, p) in pipes.iter_mut().enumerate() {
        for round in 0..3u64 {
            let t = (i as u64) * 10 + round * 200;
            p.record(4, t);
            if let Admit::Go { .. } = attempt(p, &mut dev, t + 9, Outcome::Recovered) {
                go += 1;
            }
        }
    }
    assert_eq!(go, DEVICE_ATTEMPTS, "four pipes share one budget of six");
    assert!(pipes.iter().any(|p| matches!(p.state, State::Dead { .. })));
}

#[test]
fn gone_and_dead_are_terminal() {
    let mut dev = Window::new();
    let mut p = PipeRecovery::new();
    p.record(6, 0);
    attempt(&mut p, &mut dev, 2, Outcome::Gone);
    assert_eq!(p.state, State::Gone);
    assert!(!p.record(6, 10));
    assert_eq!(p.admit(&mut dev, 2000), Admit::Wait);
    let mut q = PipeRecovery::new();
    q.record(6, 0);
    attempt(&mut q, &mut dev, 2, Outcome::Dead(Stage::Ep0Repair));
    assert_eq!(q.state, State::Dead { code: 6 });
    assert!(q.held());
    assert_eq!(q.admit(&mut dev, 2000), Admit::Wait);
}

#[test]
fn h9_no_attempt_without_a_record() {
    let mut p = PipeRecovery::new();
    let mut dev = Window::new();
    for t in 0..2000 {
        assert_eq!(p.admit(&mut dev, t), Admit::Wait);
    }
    assert_eq!(dev.used(1999), 0);
}

// --- H12: the epoch ---------------------------------------------------------

#[test]
fn epoch_rule() {
    let e = Epoch(7);
    assert!(e.accepts(Epoch(7)));
    let n = e.next();
    assert!(
        !n.accepts(Epoch(7)),
        "an old-epoch event is dropped after the bump"
    );
    assert!(n.accepts(Epoch(8)));
    assert_eq!(Epoch(u32::MAX).next(), Epoch(0));
}

// --- §3.6, H14, H16: the deadline and the wait ------------------------------

#[test]
fn deadline_in_both_clocks() {
    // 1 GHz TSC: 10 ms = 10_000_000 cycles; 50 ticks = 500_000_000.
    let d = Deadline::attempt(1000, 5_000, 1_000_000_000);
    assert_eq!(d.end_tick, 1050);
    assert_eq!(d.tsc_limit, Some(500_000_000));
    assert!(!d.passed(1049, 5_000 + 499_999_999));
    assert!(d.passed(1050, 5_000), "tick");
    assert!(
        d.passed(1000, 5_000 + 500_000_000),
        "TSC alone, the tick frozen"
    );
    // Uncalibrated TSC: only the tick.
    let u = Deadline::attempt(1000, 5_000, 0);
    assert_eq!(u.tsc_limit, None);
    assert!(!u.passed(1000, u64::MAX));
}

struct Frozen {
    tick: u64,
    tsc: u64,
    yields: u64,
}

impl Clocks for Frozen {
    fn ticks(&mut self) -> u64 {
        self.tick
    }
    fn tsc(&mut self) -> u64 {
        self.tsc
    }
    fn yield_now(&mut self) {
        self.yields += 1;
    }
}

#[test]
fn h16_frozen_clocks_end_at_the_cap() {
    // Both clocks stopped (the TSC calibrated but not advancing, and the
    // uncalibrated case): the cap alone ends the wait.
    for hz in [0u64, 2_000_000_000] {
        let mut c = Frozen {
            tick: 77,
            tsc: 123,
            yields: 0,
        };
        let d = Deadline::attempt(77, 123, hz);
        let mut polls = 0u64;
        let end = recovery_wait(&mut c, &d, 5000, || {
            polls += 1;
            false
        });
        assert_eq!(end, WaitEnd::Cap);
        assert_eq!(polls, 5000);
        assert_eq!(c.yields, 4999, "one yield between polls, none parked");
    }
}

/// A clock whose tick stops but whose TSC keeps running.
struct TscOnly {
    tsc: u64,
}

impl Clocks for TscOnly {
    fn ticks(&mut self) -> u64 {
        0
    }
    fn tsc(&mut self) -> u64 {
        self.tsc
    }
    fn yield_now(&mut self) {
        self.tsc += 1_000_000; // 1 ms at 1 GHz per iteration
    }
}

#[test]
fn h16_stopped_tick_ends_on_the_tsc() {
    let mut c = TscOnly { tsc: 0 };
    let d = Deadline::attempt(0, 0, 1_000_000_000);
    let mut polls = 0u64;
    let end = recovery_wait(&mut c, &d, WAIT_ITERATION_CAP, || {
        polls += 1;
        false
    });
    assert_eq!(end, WaitEnd::Deadline);
    assert_eq!(polls, 500, "500 ms at 1 ms per iteration");
}

#[test]
fn wait_done_and_expired_deadline_beats_completion() {
    let mut c = Frozen {
        tick: 0,
        tsc: 0,
        yields: 0,
    };
    let d = Deadline::attempt(0, 0, 0);
    let mut n = 0;
    assert_eq!(
        recovery_wait(&mut c, &d, 100, || {
            n += 1;
            n == 3
        }),
        WaitEnd::Done
    );
    c.tick = d.end_tick;
    assert_eq!(recovery_wait(&mut c, &d, 100, || true), WaitEnd::Deadline);
}

// --- §3.3: the xHCI sequence against a fake controller ----------------------

#[derive(Default)]
struct FakeXhci {
    log: Vec<&'static str>,
    tick: u64,
    /// Ticks each command takes.
    cost: u64,
    states: Vec<EpState>,
    reset: Option<u32>,
    stop: Option<u32>,
    empty: Option<u32>,
    clear: Option<ClearResult>,
    repair: bool,
    tt: bool,
    /// Admission fails from this call on (counted from 1).
    gone_at: Option<usize>,
    /// Admission can't read the route at this call.
    unknown_at: Option<usize>,
    admissions: usize,
}

impl FakeXhci {
    fn healthy(states: &[EpState]) -> Self {
        FakeXhci {
            states: states.to_vec(),
            reset: Some(1),
            stop: Some(1),
            empty: Some(1),
            clear: Some(ClearResult::Ok),
            repair: true,
            tt: true,
            ..Default::default()
        }
    }
}

impl XhciSteps for FakeXhci {
    fn now(&mut self) -> (u64, u64) {
        (self.tick, 0)
    }
    fn admitted(&mut self) -> Admission {
        self.admissions += 1;
        if self.unknown_at == Some(self.admissions) {
            return Admission::Unknown;
        }
        if self.gone_at.is_none_or(|n| self.admissions < n) {
            Admission::Yes
        } else {
            Admission::Gone
        }
    }
    fn ep_state(&mut self) -> EpState {
        self.log.push("state");
        if self.states.len() > 1 {
            self.states.remove(0)
        } else {
            self.states[0]
        }
    }
    fn reset_endpoint(&mut self, _: &Deadline) -> Option<u32> {
        self.log.push("reset");
        self.tick += self.cost;
        self.reset
    }
    fn stop_endpoint(&mut self, _: &Deadline) -> Option<u32> {
        self.log.push("stop");
        self.tick += self.cost;
        self.stop
    }
    fn drain_stale(&mut self) {
        self.log.push("drain");
    }
    fn empty_ring(&mut self, _: &Deadline) -> Option<u32> {
        self.log.push("empty");
        self.tick += self.cost;
        self.empty
    }
    fn clear_halt(&mut self, _: &Deadline) -> ClearResult {
        self.log.push("clear");
        self.tick += self.cost;
        self.clear.unwrap()
    }
    fn repair_ep0(&mut self, _: &Deadline) -> bool {
        self.log.push("repair");
        self.repair
    }
    fn clear_tt(&mut self, _: &Deadline) -> bool {
        self.log.push("tt");
        self.tt
    }
}

fn d0() -> Deadline {
    Deadline::attempt(0, 0, 0)
}

#[test]
fn xhci_halted_origin_full_sequence() {
    use EpState::*;
    let mut f = FakeXhci::healthy(&[Halted, Stopped]);
    let mut series = false;
    assert_eq!(
        run_xhci(&mut f, &d0(), &mut series, false),
        Outcome::Recovered
    );
    assert!(series);
    // H2: the hard Reset always precedes the device clear; drain before the
    // ring is reused (H12).
    assert_eq!(
        f.log,
        ["state", "reset", "state", "drain", "empty", "clear"]
    );
    let mut t = FakeXhci::healthy(&[Halted, Stopped]);
    let mut series = false;
    assert_eq!(
        run_xhci(&mut t, &d0(), &mut series, true),
        Outcome::Recovered
    );
    assert_eq!(t.log.last(), Some(&"tt"));
}

#[test]
fn h3_running_then_halted_takes_the_reset() {
    use EpState::*;
    // The Stop succeeded but a stall raced it: readback Halted → Reset.
    let mut f = FakeXhci::healthy(&[Running, Halted, Stopped]);
    let mut s = false;
    assert_eq!(run_xhci(&mut f, &d0(), &mut s, false), Outcome::Recovered);
    assert_eq!(f.log[..5], ["state", "stop", "state", "reset", "state"]);
    // The Stop failed with a context-state error because the stall won.
    let mut g = FakeXhci::healthy(&[Running, Halted, Stopped]);
    g.stop = Some(19);
    let mut s = false;
    assert_eq!(run_xhci(&mut g, &d0(), &mut s, false), Outcome::Recovered);
    assert_eq!(g.log[..5], ["state", "stop", "state", "reset", "state"]);
}

#[test]
fn h3_unconfirmed_stop_is_a_failed_stage() {
    use EpState::*;
    // Reset "succeeded" but the readback isn't Stopped.
    let mut f = FakeXhci::healthy(&[Halted, Running]);
    let mut s = false;
    assert_eq!(
        run_xhci(&mut f, &d0(), &mut s, false),
        Outcome::Failed(Stage::Quiesce)
    );
    assert!(!f.log.contains(&"clear"));
    // A Reset completion that isn't success.
    let mut g = FakeXhci::healthy(&[Halted]);
    g.reset = Some(19);
    let mut s = false;
    assert_eq!(
        run_xhci(&mut g, &d0(), &mut s, false),
        Outcome::Failed(Stage::Quiesce)
    );
    assert!(!s);
    // No completion at all.
    let mut h = FakeXhci::healthy(&[Halted]);
    h.reset = None;
    let mut s = false;
    assert_eq!(
        run_xhci(&mut h, &d0(), &mut s, false),
        Outcome::Failed(Stage::Quiesce)
    );
    // Disabled or Error: a failed stage, no command.
    for st in [Disabled, Error] {
        let mut e = FakeXhci::healthy(&[st]);
        let mut s = false;
        assert_eq!(
            run_xhci(&mut e, &d0(), &mut s, false),
            Outcome::Failed(Stage::Quiesce)
        );
        assert_eq!(e.log, ["state"]);
    }
}

#[test]
fn origin_without_a_hard_reset_is_refused() {
    use EpState::*;
    // Running → Stop → Stopped, no Reset in this series: refused before the clear.
    let mut f = FakeXhci::healthy(&[Running, Stopped]);
    let mut s = false;
    assert_eq!(
        run_xhci(&mut f, &d0(), &mut s, false),
        Outcome::Failed(Stage::Origin)
    );
    assert!(!f.log.contains(&"clear") && !f.log.contains(&"empty"));
    // Stopped with no Reset in the series: refused.
    let mut g = FakeXhci::healthy(&[Stopped]);
    let mut s = false;
    assert_eq!(
        run_xhci(&mut g, &d0(), &mut s, false),
        Outcome::Failed(Stage::Origin)
    );
    // Stopped after a Reset earlier in the same series: continues.
    let mut h = FakeXhci::healthy(&[Stopped]);
    let mut s = true;
    assert_eq!(run_xhci(&mut h, &d0(), &mut s, false), Outcome::Recovered);
    assert_eq!(h.log, ["state", "state", "drain", "empty", "clear"]);
}

#[test]
fn series_reset_carries_into_the_next_attempt() {
    use EpState::*;
    let mut p = PipeRecovery::new();
    let mut dev = Window::new();
    p.record(6, 0);
    assert!(matches!(p.admit(&mut dev, 2), Admit::Go { .. }));
    // Attempt 1: the Reset lands, the device clear fails.
    let mut f = FakeXhci::healthy(&[Halted, Stopped]);
    f.clear = Some(ClearResult::Failed);
    let out = run_xhci(&mut f, &d0(), &mut p.series_reset, false);
    assert_eq!(out, Outcome::Failed(Stage::DeviceClear));
    p.finish(out, 3);
    assert!(p.series_reset);
    // Attempt 2 finds it Stopped and continues from that Reset.
    assert!(matches!(p.admit(&mut dev, 10), Admit::Go { .. }));
    let mut g = FakeXhci::healthy(&[Stopped]);
    let out = run_xhci(&mut g, &d0(), &mut p.series_reset, false);
    assert_eq!(out, Outcome::Recovered);
    p.finish(out, 11);
    assert_eq!(p.state, State::Running);
    assert!(!p.series_reset, "a new halt starts a new series");
}

#[test]
fn h4_gone_at_admission_or_mid_sequence() {
    use EpState::*;
    let mut f = FakeXhci::healthy(&[Halted, Stopped]);
    f.gone_at = Some(1);
    let mut s = false;
    assert_eq!(run_xhci(&mut f, &d0(), &mut s, false), Outcome::Gone);
    assert!(f.log.is_empty(), "no reset of a gone device");
    // Gone between the Reset and the ring: no further command.
    let mut g = FakeXhci::healthy(&[Halted, Stopped]);
    g.gone_at = Some(2);
    let mut s = false;
    assert_eq!(run_xhci(&mut g, &d0(), &mut s, false), Outcome::Gone);
    assert_eq!(g.log, ["state", "reset", "state"]);
}

#[test]
fn unreadable_route_is_a_failed_stage_not_gone() {
    use EpState::*;
    let mut f = FakeXhci::healthy(&[Halted, Stopped]);
    f.unknown_at = Some(3);
    let mut s = false;
    assert_eq!(
        run_xhci(&mut f, &d0(), &mut s, false),
        Outcome::Failed(Stage::Admission)
    );
    let mut p = PipeRecovery::new();
    let mut dev = Window::new();
    p.record(6, 0);
    p.admit(&mut dev, 2);
    p.finish(Outcome::Failed(Stage::Admission), 3);
    assert!(
        matches!(p.state, State::Halted { .. }),
        "retried, not terminal"
    );
}

#[test]
fn h10_ep0_stall_repairs_then_continues_or_dies() {
    use EpState::*;
    // The device STALLs the clear: EP0 is repaired, and the clear counts as
    // done (Linux usbnet's -EPIPE rule), so the attempt goes on to the TT.
    let mut f = FakeXhci::healthy(&[Halted, Stopped]);
    f.clear = Some(ClearResult::Ep0Stalled);
    let mut s = false;
    assert_eq!(run_xhci(&mut f, &d0(), &mut s, true), Outcome::Recovered);
    assert_eq!(f.log[f.log.len() - 2..], ["repair", "tt"]);
    // The repair fails: Dead at once, nothing more through a halted EP0.
    let mut g = FakeXhci::healthy(&[Halted, Stopped]);
    g.clear = Some(ClearResult::Ep0Stalled);
    g.repair = false;
    let mut s = false;
    assert_eq!(
        run_xhci(&mut g, &d0(), &mut s, true),
        Outcome::Dead(Stage::Ep0Repair)
    );
    assert!(!g.log.contains(&"tt"));
    // Any other clear failure: a failed stage, no repair.
    let mut h = FakeXhci::healthy(&[Halted, Stopped]);
    h.clear = Some(ClearResult::Failed);
    let mut s = false;
    assert_eq!(
        run_xhci(&mut h, &d0(), &mut s, false),
        Outcome::Failed(Stage::DeviceClear)
    );
    assert!(!h.log.contains(&"repair"));
}

#[test]
fn failed_tt_or_ring_is_a_failed_stage() {
    use EpState::*;
    let mut f = FakeXhci::healthy(&[Halted, Stopped]);
    f.tt = false;
    let mut s = false;
    assert_eq!(
        run_xhci(&mut f, &d0(), &mut s, true),
        Outcome::Failed(Stage::Tt)
    );
    let mut g = FakeXhci::healthy(&[Halted, Stopped]);
    g.empty = Some(5);
    let mut s = false;
    assert_eq!(
        run_xhci(&mut g, &d0(), &mut s, false),
        Outcome::Failed(Stage::EmptyRing)
    );
    assert!(!g.log.contains(&"clear"));
}

#[test]
fn h14_a_deadline_that_passes_mid_stage() {
    use EpState::*;
    // Each command takes 20 ticks; the attempt has 50. Reset (20) → state →
    // drain → empty (40) → clear (60): the check after the clear sees 60 ≥ 50
    // and the attempt fails before publishing.
    let mut f = FakeXhci::healthy(&[Halted, Stopped]);
    f.cost = 20;
    let mut s = false;
    let d = d0();
    assert_eq!(
        run_xhci(&mut f, &d, &mut s, false),
        Outcome::Failed(Stage::Deadline)
    );
    assert!(
        f.tick < d.end_tick + 20,
        "ends within one command of the deadline"
    );
    // With 26 ticks per command the deadline passes after the ring step and no
    // device clear starts.
    let mut g = FakeXhci::healthy(&[Halted, Stopped]);
    g.cost = 26;
    let mut s = false;
    assert_eq!(
        run_xhci(&mut g, &d, &mut s, false),
        Outcome::Failed(Stage::Deadline)
    );
    assert!(!g.log.contains(&"clear"));
}

// --- §3.3: the EHCI sequence ------------------------------------------------

#[derive(Default)]
struct FakeEhci {
    log: Vec<&'static str>,
    tick: u64,
    pause: Option<PauseResult>,
    clear: Option<ClearResult>,
    tt: bool,
    gone: bool,
}

impl EhciSteps for FakeEhci {
    fn now(&mut self) -> (u64, u64) {
        (self.tick, 0)
    }
    fn admitted(&mut self) -> Admission {
        if self.gone {
            Admission::Gone
        } else {
            Admission::Yes
        }
    }
    fn requeue_empty(&mut self, _: &Deadline) -> PauseResult {
        self.log.push("requeue");
        self.pause.unwrap()
    }
    fn drain_stale(&mut self) {
        self.log.push("drain");
    }
    fn clear_halt(&mut self, _: &Deadline) -> ClearResult {
        self.log.push("clear");
        self.clear.unwrap()
    }
    fn clear_tt(&mut self, _: &Deadline) -> bool {
        self.log.push("tt");
        self.tt
    }
}

fn ehci_ok() -> FakeEhci {
    FakeEhci {
        pause: Some(PauseResult::Paused),
        clear: Some(ClearResult::Ok),
        tt: true,
        ..Default::default()
    }
}

#[test]
fn ehci_sequence() {
    let mut f = ehci_ok();
    assert_eq!(run_ehci(&mut f, &d0(), false), Outcome::Recovered);
    assert_eq!(f.log, ["requeue", "drain", "clear"]);
    let mut g = ehci_ok();
    assert_eq!(run_ehci(&mut g, &d0(), true), Outcome::Recovered);
    assert_eq!(g.log.last(), Some(&"tt"));
    let mut k = ehci_ok();
    k.pause = Some(PauseResult::ControllerKilled);
    assert_eq!(
        run_ehci(&mut k, &d0(), false),
        Outcome::Dead(Stage::Quiesce)
    );
    let mut l = ehci_ok();
    l.pause = Some(PauseResult::NotAdmitted);
    assert_eq!(
        run_ehci(&mut l, &d0(), false),
        Outcome::Failed(Stage::LockAdmission)
    );
    assert!(
        !k.log.contains(&"clear"),
        "nothing after a killed controller"
    );
    let mut c = ehci_ok();
    c.clear = Some(ClearResult::Ep0Stalled);
    assert_eq!(run_ehci(&mut c, &d0(), false), Outcome::Recovered);
    let mut cf = ehci_ok();
    cf.clear = Some(ClearResult::Failed);
    assert_eq!(
        run_ehci(&mut cf, &d0(), false),
        Outcome::Failed(Stage::DeviceClear)
    );
    let mut t = ehci_ok();
    t.tt = false;
    assert_eq!(run_ehci(&mut t, &d0(), true), Outcome::Failed(Stage::Tt));
    let mut gone = ehci_ok();
    gone.gone = true;
    assert_eq!(run_ehci(&mut gone, &d0(), false), Outcome::Gone);
    assert!(gone.log.is_empty());
    let mut late = ehci_ok();
    late.tick = 50;
    assert_eq!(
        run_ehci(&mut late, &d0(), false),
        Outcome::Failed(Stage::Deadline)
    );
}
