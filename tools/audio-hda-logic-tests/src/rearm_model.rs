// SPDX-License-Identifier: MPL-2.0
//! The HD Audio re-arm race (OT-126), modelled: the fix of
//! `Plans/PLAN-2026-12-25-ot126-hda-rearm-single-gate.md`, one gate fed the
//! base's inputs with only the INTCTL enable deferred.
//!
//! **Two models, two jobs.**
//! - The *mask model* checks liveness: every interleaving of up to three
//!   handler entries (concurrent), one stray entry that returns without a
//!   controller (`MMIO == 0`), and four service passes, with each producer's
//!   INTCTL writes posted. A running controller is never left masked for
//!   good. The status tail is left out here; that is the matched model's job.
//! - The *matched model* checks that the fix decides what the base decides:
//!   the same supplied handler and service steps drive the base and a fix
//!   side by side, with the status tail (summary, leaf, W1C, shadow), a BCIS
//!   summary cause and one FIFO error at any point or none. Gate verdicts,
//!   quarantine, delivered overruns and enable counts are compared on every
//!   terminal path.
//!
//! In both, a FIFO error is not progress (no playback, drain or answer is
//! modelled), the gate is the real `StormGate`, and W1C lands at once.

use std::collections::HashMap;

use crate::hda_logic::{ServiceVerdict, StormGate, rearm_enable_due};

const ENABLED: u8 = 1;

/// The gate the service asks. `Broken` re-arms on every delta, to show the
/// gate property can fail.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum GateKind {
    Real,
    Broken,
}

/// The real gate's verdict, run on a gate rebuilt to the recorded state.
fn gate_observe(
    kind: GateKind,
    gate: (u8, bool),
    delta: u8,
    progress: bool,
) -> ((u8, bool), ServiceVerdict) {
    match kind {
        GateKind::Real => {
            let mut g = StormGate::new();
            for _ in 0..gate.0 {
                let _ = g.observe(1, false);
            }
            if gate.1 {
                while g.observe(1, false) != ServiceVerdict::Quarantine {}
            }
            let verdict = g.observe(delta as u64, progress);
            let fruitless = match verdict {
                ServiceVerdict::Rearm if !progress => gate.0 + 1,
                ServiceVerdict::Quarantine => gate.0,
                _ => 0,
            };
            ((fruitless, verdict == ServiceVerdict::Quarantine), verdict)
        }
        GateKind::Broken => {
            let fruitless = if delta > 0 && !progress {
                gate.0 + 1
            } else {
                0
            };
            let v = if delta == 0 {
                ServiceVerdict::Idle
            } else {
                ServiceVerdict::Rearm
            };
            ((fruitless, false), v)
        }
    }
}

// ── The mask model ───────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Fix {
    /// Today's code (`audio-hda-rearm-on-entry`): enable at the decision.
    Off,
    /// The fix.
    Deferred,
    /// The fix without the handler's read-back.
    DeferredNoReadBack,
    /// The fix without counting entries that return early (`UNMASKED`).
    DeferredNoUnmasked,
}

const ENTRIES: usize = 3;
const PASSES: u8 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum HStep {
    Entry,
    PostMask,
    ReadBack,
    CountMask,
    Done,
}

fn hsteps(f: Fix) -> &'static [HStep] {
    use HStep::*;
    match f {
        Fix::Deferred | Fix::DeferredNoUnmasked => &[Entry, PostMask, ReadBack, CountMask, Done],
        _ => &[Entry, PostMask, CountMask, Done],
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct M {
    intctl: u8,
    /// Posted INTCTL writes: one queue per handler entry, then the service's.
    queue: [Vec<u8>; ENTRIES + 1],
    irqs: u8,
    masks: u8,
    unmasked: u8,
    pcs: [u8; ENTRIES],
    stray: bool,
    seen: u8,
    sstep: u8,
    delta: u8,
    passes_left: u8,
    gate: (u8, bool),
    quarantined: bool,
    want: Option<u8>,
    enabled_after_quarantine: bool,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct MTally {
    paths: u64,
    stuck: u64,
    quarantined: u64,
    stray: u64,
    enabled_after_quarantine: u64,
}

impl std::ops::AddAssign for MTally {
    fn add_assign(&mut self, o: MTally) {
        self.paths += o.paths;
        self.stuck += o.stuck;
        self.quarantined += o.quarantined;
        self.stray += o.stray;
        self.enabled_after_quarantine += o.enabled_after_quarantine;
    }
}

struct MaskModel {
    fix: Fix,
    memo: HashMap<M, MTally>,
}

impl MaskModel {
    fn post_enable(&self, s: &mut M) {
        if s.quarantined {
            s.enabled_after_quarantine = true;
        }
        s.queue[ENTRIES].push(ENABLED);
    }

    fn service(&self, s: &mut M) {
        match s.sstep {
            0 => {
                s.delta = s.irqs - s.seen;
                s.seen = s.irqs;
                s.sstep = 1;
            }
            1 => {
                let (gate, verdict) = gate_observe(GateKind::Real, s.gate, s.delta, false);
                s.gate = gate;
                match verdict {
                    ServiceVerdict::Idle => {}
                    ServiceVerdict::Rearm => match self.fix {
                        Fix::Off => self.post_enable(s),
                        _ => s.want = Some(s.seen),
                    },
                    ServiceVerdict::Quarantine => {
                        // Quarantine masks the controller and stops the
                        // service (the state is no longer Running).
                        s.quarantined = true;
                        s.queue[ENTRIES].push(0);
                    }
                }
                s.sstep = 2;
            }
            _ => {
                // The deferred enable, only while Running.
                if self.fix != Fix::Off
                    && !s.quarantined
                    && let Some(want) = s.want
                {
                    let unmasked = if self.fix == Fix::DeferredNoUnmasked {
                        0
                    } else {
                        s.unmasked
                    };
                    if rearm_enable_due(want as u64, (s.masks + unmasked) as u64) {
                        s.want = None;
                        self.post_enable(s);
                    }
                }
                s.passes_left -= 1;
                s.sstep = 0;
            }
        }
    }

    fn handler(&self, s: &mut M, i: usize) -> bool {
        let list = hsteps(self.fix);
        match list[s.pcs[i] as usize] {
            HStep::Entry => s.irqs += 1,
            HStep::PostMask => s.queue[i].push(0),
            HStep::ReadBack => {
                if !s.queue[i].is_empty() {
                    return false;
                }
            }
            HStep::CountMask => s.masks += 1,
            HStep::Done => return false,
        }
        s.pcs[i] += 1;
        true
    }

    fn explore(&mut self, s: M) -> MTally {
        if let Some(t) = self.memo.get(&s) {
            return *t;
        }
        let list = hsteps(self.fix);
        let mut next = Vec::new();
        for i in 0..ENTRIES {
            let pc = s.pcs[i] as usize;
            if list[pc] == HStep::Done {
                continue;
            }
            // An entry starts when the controller can interrupt: enabled as
            // landed, and after the entry before it has started.
            if pc == 0 && (s.intctl != ENABLED || (i > 0 && s.pcs[i - 1] == 0)) {
                continue;
            }
            let mut n = s.clone();
            if self.handler(&mut n, i) {
                next.push(n);
            }
        }
        if !s.stray {
            let mut n = s.clone();
            n.stray = true;
            n.irqs += 1;
            n.unmasked += 1;
            next.push(n);
        }
        for q in 0..=ENTRIES {
            if !s.queue[q].is_empty() {
                let mut n = s.clone();
                n.intctl = n.queue[q].remove(0);
                next.push(n);
            }
        }
        if s.passes_left > 0 && !s.quarantined {
            let mut n = s.clone();
            self.service(&mut n);
            next.push(n);
        }
        let mut t = MTally::default();
        if next.is_empty() {
            t = self.judge(s.clone());
        } else {
            for n in next {
                t += self.explore(n);
            }
        }
        self.memo.insert(s, t);
        t
    }

    /// A finished run: the passes that always come later run until quiet.
    fn judge(&self, mut s: M) -> MTally {
        let land = |s: &mut M| {
            for q in 0..=ENTRIES {
                while !s.queue[q].is_empty() {
                    s.intctl = s.queue[q].remove(0);
                }
            }
        };
        for _ in 0..6 {
            land(&mut s);
            if s.quarantined {
                break;
            }
            s.passes_left = 1;
            s.sstep = 0;
            for _ in 0..3 {
                self.service(&mut s);
            }
        }
        land(&mut s);
        MTally {
            paths: 1,
            stuck: (!s.quarantined && s.intctl == 0) as u64,
            quarantined: s.quarantined as u64,
            stray: s.stray as u64,
            enabled_after_quarantine: s.enabled_after_quarantine as u64,
        }
    }
}

fn mask_run(fix: Fix) -> MTally {
    let mut m = MaskModel {
        fix,
        memo: HashMap::new(),
    };
    m.explore(M {
        intctl: ENABLED,
        queue: Default::default(),
        irqs: 0,
        masks: 0,
        unmasked: 0,
        pcs: [0; ENTRIES],
        stray: false,
        seen: 0,
        sstep: 0,
        delta: 0,
        passes_left: PASSES,
        gate: (0, false),
        quarantined: false,
        want: None,
        enabled_after_quarantine: false,
    })
}

#[test]
fn the_fix_never_leaves_a_running_controller_masked() {
    let t = mask_run(Fix::Deferred);
    assert!(t.paths > 1000 && t.quarantined > 0 && t.stray > 0, "{t:?}");
    assert_eq!(t.stuck, 0, "{t:?}");
    assert_eq!(t.enabled_after_quarantine, 0, "{t:?}");
}

/// Falsification: today's code (enable at the decision) ends masked.
#[test]
fn todays_code_can_leave_the_controller_masked() {
    assert!(mask_run(Fix::Off).stuck > 0);
}

/// Falsification: without the handler's read-back, a posted mask lands
/// after the deferred enable.
#[test]
fn without_the_read_back_the_mask_can_land_after_the_enable() {
    assert!(mask_run(Fix::DeferredNoReadBack).stuck > 0);
}

/// Falsification (PM condition 1): an entry that returns without a
/// controller never counts a mask; if it isn't counted (`UNMASKED`), the
/// deferral it was counted into never completes.
#[test]
fn without_counting_early_returns_the_deferral_can_hang() {
    assert!(mask_run(Fix::DeferredNoUnmasked).stuck > 0);
}

// ── The gate ─────────────────────────────────────────────────────────────────

// --- relay 1041 item 1: the counter boundaries -------------------------------------------

/// The deferred enable's test, as the product makes it: armed (a flag, not
/// a reserved count) and due by wrapping distance.
fn product_due(armed: bool, want: u64, done: u64) -> bool {
    armed && rearm_enable_due(want, done)
}

/// The form reviewed in relay 1041: `u64::MAX` reserved for "none", and a
/// plain comparison.
fn reviewed_due(want: u64, done: u64) -> bool {
    want != u64::MAX && done >= want
}

#[test]
fn a_want_of_u64_max_is_an_ordinary_count() {
    // Reviewer's boundary A: IRQS, MASKS and seen_irqs at M-1; one entry
    // takes all three to M and the service decides Rearm with want = M.
    let m = u64::MAX;
    assert!(!product_due(true, m, m - 1), "not yet masked");
    assert!(product_due(true, m, m), "masked: the enable is due");
    assert!(!product_due(false, m, m), "nothing armed");
    // The reviewed form never wrote it: M was its "none".
    assert!(!reviewed_due(m, m));
}

#[test]
fn a_want_past_the_wrap_waits_for_the_wrapped_count() {
    // Reviewer's boundary B: both totals at M-1; two entries wrap IRQS to
    // 0 (want = 0); only one has masked, so done = M.
    let m = u64::MAX;
    assert!(!product_due(true, 0, m), "one entry still unmasked");
    assert!(product_due(true, 0, 0), "both masked: done wrapped to 0");
    assert!(product_due(true, 0, 1), "a later entry's completion too");
    // The reviewed form accepted M >= 0 and enabled one entry early.
    assert!(reviewed_due(0, m));
}

#[test]
fn the_due_test_holds_across_the_whole_ring() {
    // Wherever the counters are, `done` behind `want` by up to 2^63 - 1 is
    // not due, and at or ahead of it by up to 2^63 - 1 is.
    for want in [
        0,
        1,
        7,
        u64::MAX / 2,
        u64::MAX / 2 + 1,
        u64::MAX - 1,
        u64::MAX,
    ] {
        for lag in [1u64, 2, 4, 1 << 20, (1 << 63) - 1] {
            assert!(
                !rearm_enable_due(want, want.wrapping_sub(lag)),
                "{want} {lag}"
            );
        }
        for lead in [0u64, 1, 4, 1 << 20, (1 << 63) - 1] {
            assert!(
                rearm_enable_due(want, want.wrapping_add(lead)),
                "{want} {lead}"
            );
        }
    }
}

// --- relay 1041 item 2: a later entry's mask stands in for an earlier one -------------------

/// The reviewer's witness, replayed through the mask model's own steps:
/// H1 counts itself and pauses before masking; the service snapshots 1; H2
/// enters, masks, reads back and publishes MASKS = 1; the service decides
/// Rearm (want = 1), finds 1 done and enables while H1 has not masked. H1's
/// mask then lands after that enable. The next pass sees H2's entry, so it
/// decides Rearm again and waits for both; once H1's count is published the
/// controller is re-armed. The ordering claim is the eventual one.
#[test]
fn a_later_mask_can_stand_in_for_an_earlier_one_and_the_next_pass_re_arms() {
    let model = MaskModel {
        fix: Fix::Deferred,
        memo: HashMap::new(),
    };
    let mut s = M {
        intctl: ENABLED,
        queue: Default::default(),
        irqs: 0,
        masks: 0,
        unmasked: 0,
        pcs: [0; ENTRIES],
        stray: true,
        seen: 0,
        sstep: 0,
        delta: 0,
        passes_left: PASSES,
        gate: (0, false),
        quarantined: false,
        want: None,
        enabled_after_quarantine: false,
    };
    let land = |s: &mut M, q: usize| {
        while !s.queue[q].is_empty() {
            s.intctl = s.queue[q].remove(0);
        }
    };
    let service = |s: &mut M| model.service(s);
    let step = |s: &mut M, i: usize| assert!(model.handler(s, i), "handler {i} blocked");
    // H1 enters and pauses before its mask.
    step(&mut s, 0);
    // The service snapshots IRQS = 1.
    service(&mut s);
    assert_eq!((s.seen, s.delta), (1, 1));
    // H2 enters, masks (landed), reads back and publishes MASKS = 1.
    step(&mut s, 1);
    step(&mut s, 1);
    land(&mut s, 1);
    step(&mut s, 1);
    step(&mut s, 1);
    assert_eq!((s.irqs, s.masks, s.intctl), (2, 1, 0));
    // The decision (Rearm, want = 1) and the deferred check: 1 done, so the
    // enable is written while H1, the entry the decision counted, has not
    // masked. This is the reviewer's state.
    service(&mut s);
    assert_eq!(s.want, Some(1));
    service(&mut s);
    assert_eq!(s.want, None, "enabled on the count of H2's mask");
    land(&mut s, ENTRIES);
    assert_eq!(s.intctl, ENABLED);
    assert_eq!(s.pcs[0], 1, "H1 has not masked");
    // H1's mask lands after that enable: masked, Running.
    step(&mut s, 0);
    land(&mut s, 0);
    assert_eq!(s.intctl, 0);
    // Next pass: H2's entry is a new delta, so Rearm again, waiting for 2.
    for _ in 0..3 {
        service(&mut s);
    }
    assert_eq!(s.want, Some(2));
    assert_eq!(s.intctl, 0);
    assert!(!s.quarantined);
    // H1 reads back and publishes; the pass after re-arms the controller.
    step(&mut s, 0);
    step(&mut s, 0);
    assert_eq!(s.masks, 2);
    for _ in 0..3 {
        service(&mut s);
    }
    land(&mut s, ENTRIES);
    assert_eq!(s.want, None);
    assert_eq!(
        s.intctl, ENABLED,
        "re-armed after the last outstanding mask"
    );
    assert!(!s.quarantined);
}

#[test]
fn the_real_gate_gives_rearm_rearm_quarantine_on_fruitless_passes() {
    let mut g = StormGate::new();
    assert_eq!(g.observe(1, false), ServiceVerdict::Rearm);
    assert_eq!(g.observe(1, false), ServiceVerdict::Rearm);
    assert_eq!(g.observe(1, false), ServiceVerdict::Quarantine);
    assert_eq!(g.observe(0, true), ServiceVerdict::Quarantine);
}

fn rearms_after_three_fruitless(kind: GateKind) -> bool {
    let mut gate = (0, false);
    let mut late = false;
    for pass in 0..5 {
        let (g, verdict) = gate_observe(kind, gate, 1, false);
        gate = g;
        late |= pass >= 2 && verdict == ServiceVerdict::Rearm;
    }
    late
}

#[test]
fn with_the_real_gate_nothing_re_arms_after_three_fruitless_passes() {
    assert!(!rearms_after_three_fruitless(GateKind::Real));
}

#[test]
fn a_gate_that_always_re_arms_fails_the_gate_property() {
    assert!(rearms_after_three_fruitless(GateKind::Broken));
}

// ── The matched model ────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Policy {
    /// Today's code: one gate on entry deltas; the shadow cleared and the
    /// enable written at its Rearm.
    Base,
    /// The built two-gate fix of `2c24f3185`: a gate on mask deltas decides
    /// the enable, a second on entry deltas the shadow clear (relay 1036).
    TwoGate,
    /// The fix: the base's gate and clear; only the enable deferred.
    Deferred,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
struct Side {
    shadow: bool,
    overruns: u8,
    seen: u8,
    seen_masks: u8,
    delta: u8,
    mask_delta: u8,
    gate: (u8, bool),
    entry_gate: (u8, bool),
    quarantined: bool,
    /// The pass on which this side first quarantined.
    quarantined_at: Option<u8>,
    want: Option<u8>,
}

const MH: usize = 3; // handler entries in the matched model
const MH_STEPS: u8 = 7; // entry, summary, mask, count, leaf, w1c, or

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Joint {
    pcs: [u8; MH],
    saw: [bool; MH],
    seen_bit: [bool; MH],
    irqs: u8,
    masks: u8,
    leaf: bool,
    bcis: bool,
    event: bool,
    sstep: u8,
    passes_left: u8,
    /// Passes completed so far, cleanup passes included.
    pass: u8,
    sides: [Side; 2],
    /// The two sides' gate verdicts differed on some pass.
    verdicts_diverged: bool,
    /// The base enabled after the fix's last enable (the fix owes one).
    base_since_fix: bool,
    /// The fix enabled with no base enable since its previous one.
    unjustified: bool,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Cmp {
    paths: u64,
    with_event: u64,
    quarantined: u64,
    unequal_overruns: u64,
    unequal_verdicts: u64,
    /// The two sides first quarantined on different passes (or one never).
    unequal_quarantine_pass: u64,
    /// A fix enable that no base enable at or before it justifies.
    unjustified_enable: u64,
    /// A base enable never followed by a fix enable, the controller still
    /// running.
    uncovered_enable: u64,
    base_lost: u64,
    base_duplicated: u64,
}

impl std::ops::AddAssign for Cmp {
    fn add_assign(&mut self, o: Cmp) {
        self.paths += o.paths;
        self.with_event += o.with_event;
        self.quarantined += o.quarantined;
        self.unequal_overruns += o.unequal_overruns;
        self.unequal_verdicts += o.unequal_verdicts;
        self.unequal_quarantine_pass += o.unequal_quarantine_pass;
        self.unjustified_enable += o.unjustified_enable;
        self.uncovered_enable += o.uncovered_enable;
        self.base_lost += o.base_lost;
        self.base_duplicated += o.base_duplicated;
    }
}

struct Matched {
    policies: [Policy; 2],
    handlers: usize,
    memo: HashMap<Joint, Cmp>,
}

impl Matched {
    fn service(&self, j: &mut Joint) {
        let mut verdicts = [None, None];
        let mut enabled = [false, false];
        let pass = j.pass;
        for k in 0..2 {
            let p = self.policies[k];
            let (irqs, masks, leaf) = (j.irqs, j.masks, j.leaf);
            let s = &mut j.sides[k];
            if s.quarantined {
                continue;
            }
            match j.sstep {
                0 => {
                    s.delta = irqs - s.seen;
                    s.seen = irqs;
                    s.mask_delta = masks - s.seen_masks;
                    s.seen_masks = masks;
                }
                1 => {
                    if std::mem::replace(&mut s.shadow, false) | leaf {
                        s.overruns += 1;
                    }
                }
                _ => {
                    let gate_delta = if p == Policy::TwoGate {
                        s.mask_delta
                    } else {
                        s.delta
                    };
                    let (gate, verdict) = gate_observe(GateKind::Real, s.gate, gate_delta, false);
                    s.gate = gate;
                    verdicts[k] = Some(verdict);
                    if p == Policy::TwoGate && verdict != ServiceVerdict::Quarantine {
                        let (eg, ev) = gate_observe(GateKind::Real, s.entry_gate, s.delta, false);
                        s.entry_gate = eg;
                        if ev == ServiceVerdict::Rearm {
                            s.shadow = false;
                        }
                    }
                    match verdict {
                        ServiceVerdict::Idle => {}
                        ServiceVerdict::Rearm => match p {
                            Policy::Base => {
                                s.shadow = false;
                                enabled[k] = true;
                            }
                            Policy::TwoGate => enabled[k] = true,
                            Policy::Deferred => {
                                s.shadow = false;
                                s.want = Some(s.seen);
                            }
                        },
                        ServiceVerdict::Quarantine => {
                            s.quarantined = true;
                            s.quarantined_at.get_or_insert(pass);
                        }
                    }
                    if p == Policy::Deferred
                        && !s.quarantined
                        && let Some(want) = s.want
                        && rearm_enable_due(want as u64, masks as u64)
                    {
                        s.want = None;
                        enabled[k] = true;
                    }
                }
            }
        }
        if verdicts[0] != verdicts[1] {
            j.verdicts_diverged = true;
        }
        // The base's enable comes first within a pass: a fix enable on the
        // same pass answers it.
        if enabled[0] {
            j.base_since_fix = true;
        }
        if enabled[1] {
            if !j.base_since_fix {
                j.unjustified = true;
            }
            j.base_since_fix = false;
        }
        if j.sstep == 2 {
            j.passes_left -= 1;
            j.pass += 1;
            j.sstep = 0;
        } else {
            j.sstep += 1;
        }
    }

    fn handler(&self, j: &mut Joint, i: usize) {
        match j.pcs[i] {
            0 => j.irqs += 1,
            1 => j.saw[i] = j.leaf || j.bcis,
            2 => {}
            3 => j.masks += 1,
            4 => j.seen_bit[i] = j.saw[i] && j.leaf,
            5 => {
                if j.seen_bit[i] {
                    j.leaf = false;
                }
            }
            _ => {
                if j.seen_bit[i] {
                    for s in &mut j.sides {
                        s.shadow = true;
                    }
                }
            }
        }
        j.pcs[i] += 1;
    }

    fn explore(&mut self, j: Joint) -> Cmp {
        if let Some(c) = self.memo.get(&j) {
            return *c;
        }
        let mut c = Cmp::default();
        let mut moved = false;
        for i in 0..self.handlers {
            if j.pcs[i] < MH_STEPS && (i == 0 || j.pcs[i - 1] > 0) {
                let mut n = j;
                self.handler(&mut n, i);
                c += self.explore(n);
                moved = true;
            }
        }
        if j.passes_left > 0 {
            let mut n = j;
            self.service(&mut n);
            c += self.explore(n);
            moved = true;
        }
        if !j.event {
            let mut n = j;
            n.event = true;
            n.leaf = true;
            c += self.explore(n);
        }
        if !moved {
            let mut n = j;
            for _ in 0..4 {
                n.passes_left = 1;
                n.sstep = 0;
                for _ in 0..3 {
                    self.service(&mut n);
                }
            }
            let (b, f) = (n.sides[0], n.sides[1]);
            c += Cmp {
                paths: 1,
                with_event: n.event as u64,
                quarantined: b.quarantined as u64,
                unequal_overruns: (b.overruns != f.overruns) as u64,
                unequal_verdicts: n.verdicts_diverged as u64,
                unequal_quarantine_pass: (b.quarantined_at != f.quarantined_at) as u64,
                unjustified_enable: n.unjustified as u64,
                uncovered_enable: (!b.quarantined && n.base_since_fix) as u64,
                base_lost: (n.event && b.overruns == 0) as u64,
                base_duplicated: (b.overruns >= 2) as u64,
            };
        }
        self.memo.insert(j, c);
        c
    }
}

/// The three-interrupt runs are large (minutes, several GiB), so each is
/// computed once and one at a time.
fn matched(fix: Policy) -> Cmp {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<Policy, Cmp>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = guard.get(&fix) {
        return *c;
    }
    let c = matched_with(fix, MH);
    guard.insert(fix, c);
    c
}

fn matched_with(fix: Policy, handlers: usize) -> Cmp {
    let mut total = Cmp::default();
    for bcis in [false, true] {
        let mut m = Matched {
            policies: [Policy::Base, fix],
            handlers,
            memo: HashMap::new(),
        };
        total += m.explore(Joint {
            pcs: [0; MH],
            saw: [false; MH],
            seen_bit: [false; MH],
            irqs: 0,
            masks: 0,
            leaf: false,
            bcis,
            event: false,
            sstep: 0,
            passes_left: PASSES,
            pass: 0,
            sides: [Side::default(); 2],
            verdicts_diverged: false,
            base_since_fix: false,
            unjustified: false,
        });
    }
    total
}

/// The fix decides what the base decides, on every matched path with three
/// interrupts and four passes: the same gate verdicts, quarantine on the
/// same pass, the same delivered overruns; every fix enable answers a base
/// enable at or before it, and every base enable is followed by a fix
/// enable unless the controller quarantined (two decisions while one is
/// deferred share one later enable, which covers both).
#[test]
fn the_fix_decides_what_the_base_decides() {
    let c = matched(Policy::Deferred);
    assert!(
        c.paths > 1000 && c.quarantined > 0 && c.with_event > 0,
        "{c:?}"
    );
    assert_eq!(c.unequal_overruns, 0, "{c:?}");
    assert_eq!(c.unequal_verdicts, 0, "{c:?}");
    assert_eq!(c.unequal_quarantine_pass, 0, "{c:?}");
    assert_eq!(c.unjustified_enable, 0, "{c:?}");
    assert_eq!(c.uncovered_enable, 0, "{c:?}");
}

/// Falsification (relay 1036): the built two-gate fix differs from the base
/// in its verdicts, its quarantine and its delivered overruns.
#[test]
fn the_two_gate_fix_differs_from_the_base() {
    let c = matched(Policy::TwoGate);
    assert!(c.unequal_verdicts > 0, "{c:?}");
    assert!(c.unequal_quarantine_pass > 0, "{c:?}");
    assert!(c.unequal_overruns > 0, "{c:?}");
}

// ── Exactly-once status delivery: backlog B-28, not this change ──────────────

/// B-28: on the base (and so on the fix, which delivers what the base does),
/// a FIFO error can be lost or counted twice when handler and service
/// overlap. This records that the violations are reachable; it flips when
/// B-28 lands.
#[test]
fn b28_lost_and_duplicate_status_are_reachable() {
    let c = matched(Policy::Deferred);
    assert!(c.base_lost > 0 && c.base_duplicated > 0, "{c:?}");
}

#[test]
#[ignore = "known failing: backlog B-28 (exactly-once HDA status across CPUs)"]
fn b28_known_failing_one_fifo_error_gives_exactly_one_overrun() {
    let c = matched(Policy::Deferred);
    assert_eq!((c.base_lost, c.base_duplicated), (0, 0), "{c:?}");
}

// ── Relay 1036's witnesses, as permanent tests ───────────────────────────────

/// Gate verdicts for (entry_delta, mask_delta) pass sequences: the base and
/// the fix feed one gate entry deltas; the two-gate fix fed its enable gate
/// mask deltas.
fn verdicts(deltas: &[(u64, u64)], two_gate: bool) -> Vec<ServiceVerdict> {
    let mut g = StormGate::new();
    deltas
        .iter()
        .map(|&(e, m)| g.observe(if two_gate { m } else { e }, false))
        .collect()
}

const WITNESS_A: &[(u64, u64)] = &[(1, 0), (1, 1), (1, 1), (0, 1)];
const WITNESS_B: &[(u64, u64)] = &[(2, 1), (1, 1), (0, 1)];

#[test]
fn witness_a_base_quarantines_where_the_two_gate_fix_re_enables() {
    let base = verdicts(WITNESS_A, false);
    assert_eq!(base[2], ServiceVerdict::Quarantine);
    assert_eq!(verdicts(WITNESS_A, true)[2], ServiceVerdict::Rearm);
}

#[test]
fn witness_b_base_stays_running_where_the_two_gate_fix_quarantines() {
    assert_eq!(verdicts(WITNESS_B, false)[2], ServiceVerdict::Idle);
    assert_eq!(verdicts(WITNESS_B, true)[2], ServiceVerdict::Quarantine);
}

/// Witness A's delivery (relay 1036): one FIFO error; the base counts 1 and
/// quarantines; the two-gate fix re-enables and counts it again (2); the fix
/// decides as the base does (1). Replayed on the real atomics, `StormGate`
/// and `abi_logic::Queue`.
mod witness_a_delivery {
    use core::sync::atomic::{AtomicU8, Ordering};

    use super::super::abi_logic::{Config, QUERY_OVERRUNS, Queue};
    use super::super::hda_logic::{ServiceVerdict, StormGate, bit};
    use super::Policy;

    struct Svc {
        policy: Policy,
        gate: StormGate,
        entry_gate: StormGate,
        shadow: AtomicU8,
        q: Queue,
        stopped: bool,
    }

    impl Svc {
        fn new(policy: Policy) -> Self {
            Svc {
                policy,
                gate: StormGate::new(),
                entry_gate: StormGate::new(),
                shadow: AtomicU8::new(0),
                q: Queue::new(Config {
                    rate_hz: 48_000,
                    channels: 2,
                    period_frames: 480,
                    period_count: 4,
                }),
                stopped: false,
            }
        }

        /// One pass: consume (shadow and leaf), `between`, then decide.
        fn pass(
            &mut self,
            entry_delta: u64,
            mask_delta: u64,
            leaf: u8,
            between: &mut dyn FnMut(&AtomicU8),
        ) {
            if self.stopped {
                between(&self.shadow);
                return;
            }
            if (self.shadow.swap(0, Ordering::AcqRel) | leaf) & bit::SD_STS_FIFOE != 0 {
                self.q.note_overrun();
            }
            between(&self.shadow);
            let d = if self.policy == Policy::TwoGate {
                mask_delta
            } else {
                entry_delta
            };
            let v = self.gate.observe(d, false);
            if self.policy == Policy::TwoGate
                && v != ServiceVerdict::Quarantine
                && self.entry_gate.observe(entry_delta, false) == ServiceVerdict::Rearm
            {
                self.shadow.store(0, Ordering::Release);
            }
            match v {
                ServiceVerdict::Rearm if self.policy != Policy::TwoGate => {
                    self.shadow.store(0, Ordering::Release)
                }
                ServiceVerdict::Quarantine => {
                    self.q.fail();
                    self.stopped = true;
                }
                _ => {}
            }
        }
    }

    fn run(policy: Policy) -> u64 {
        let mut s = Svc::new(policy);
        let fifoe = bit::SD_STS_FIFOE;
        s.pass(1, 0, 0, &mut |_| {}); // S1: H1 has counted its entry
        s.pass(1, 1, 0, &mut |_| {}); // S2: H2 entered, H1 masked
        // S3: reads FIFOE from the leaf; before it decides, H3 masks, reads
        // FIFOE, W1C-clears it and ORs it into the shadow.
        s.pass(1, 1, fifoe, &mut |sh| {
            sh.fetch_or(fifoe, Ordering::AcqRel);
        });
        s.pass(0, 1, 0, &mut |_| {}); // S4
        s.q.query(QUERY_OVERRUNS).unwrap()
    }

    #[test]
    fn base_one_two_gate_two_fix_one() {
        assert_eq!(run(Policy::Base), 1);
        assert_eq!(run(Policy::TwoGate), 2);
        assert_eq!(run(Policy::Deferred), 1);
    }
}

/// The reviewer's earlier schedule (relay 1031 (d)) on the same replay: the
/// fix delivers what the base delivers.
#[test]
fn relay_1031_schedule_is_delivered_by_the_fix() {
    // Covered by the matched model above (one FIFO error after a handler's
    // late OR, three passes): the fix's delivered overruns equal the base's
    // on every path, so on this one too.
    assert_eq!(matched(Policy::Deferred).unequal_overruns, 0);
}

/// The reviewer's two operation replays (relay 1024 item 2), on the real
/// atomic operations, bit constants and `abi_logic::Queue`. Each must give
/// exactly one overrun; today one gives 0 and the other 2. Known failing.
mod b28_replays {
    use core::sync::atomic::{AtomicU8, Ordering};

    use crate::abi_logic::{Config, QUERY_OVERRUNS, Queue};
    use crate::hda_logic::bit;

    fn queue() -> Queue {
        Queue::new(Config {
            rate_hz: 48_000,
            channels: 2,
            period_frames: 480,
            period_count: 4,
        })
    }

    /// The consumer's step (`playback_pass`): swap the shadow, OR in the leaf.
    fn consume(shadow: &AtomicU8, leaf: u8, q: &mut Queue) {
        if (shadow.swap(0, Ordering::AcqRel) | leaf) & bit::SD_STS_FIFOE != 0 {
            q.note_overrun();
        }
    }

    /// Lost: the handler has published its credit; the service consumes (sees
    /// nothing); the FIFO error arrives; the handler reads, clears and ORs it
    /// into the shadow; the service's re-arm stores 0 over it.
    fn lost_trace() -> u64 {
        let shadow = AtomicU8::new(0);
        let mut leaf = 0u8;
        let mut q = queue();
        consume(&shadow, leaf, &mut q);
        leaf |= bit::SD_STS_FIFOE;
        let seen = leaf & bit::SD_STS_RW1C;
        leaf &= !seen;
        shadow.fetch_or(seen, Ordering::AcqRel);
        shadow.store(0, Ordering::Release); // the re-arm
        consume(&shadow, leaf, &mut q);
        q.query(QUERY_OVERRUNS).unwrap()
    }

    /// Duplicate: the handler reads FIFOE and pauses before W1C; the service
    /// consumes the still-set leaf; the handler clears it and ORs it into the
    /// shadow; the next pass consumes it again.
    fn duplicate_trace() -> u64 {
        let shadow = AtomicU8::new(0);
        let mut leaf = bit::SD_STS_FIFOE;
        let mut q = queue();
        let seen = leaf & bit::SD_STS_RW1C;
        consume(&shadow, leaf, &mut q);
        shadow.store(0, Ordering::Release); // the re-arm
        leaf &= !seen;
        shadow.fetch_or(seen, Ordering::AcqRel);
        consume(&shadow, leaf, &mut q);
        q.query(QUERY_OVERRUNS).unwrap()
    }

    #[test]
    fn b28_replays_show_today_s_counts() {
        assert_eq!(lost_trace(), 0);
        assert_eq!(duplicate_trace(), 2);
    }

    #[test]
    #[ignore = "known failing: backlog B-28 (exactly-once HDA status across CPUs)"]
    fn b28_known_failing_each_replay_gives_exactly_one_overrun() {
        assert_eq!(lost_trace(), 1);
        assert_eq!(duplicate_trace(), 1);
    }
}

/// Path counts for the note, printed with `--nocapture`.
#[test]
fn path_counts() {
    for f in [
        Fix::Deferred,
        Fix::Off,
        Fix::DeferredNoReadBack,
        Fix::DeferredNoUnmasked,
    ] {
        println!("mask {f:?}: {:?}", mask_run(f));
    }
    for p in [Policy::Deferred, Policy::TwoGate] {
        println!("matched {p:?}: {:?}", matched(p));
    }
}
