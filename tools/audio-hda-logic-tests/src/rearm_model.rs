// SPDX-License-Identifier: MPL-2.0
//! The HD Audio re-arm race (OT-126), modelled after relay 1024: every
//! interleaving of two interrupt-handler entries with the service thread's
//! passes, with posted MMIO writes, the handler's whole tail, the stream
//! status handoff and the real storm gate.
//!
//! **The handler**, one step per operation in `hda::handle_interrupt`:
//! - count the entry (`IRQS`);
//! - read the summary (INTSTS: whether the stream's status bit is set);
//! - post the INTCTL mask;
//! - read INTCTL back (the fix only): it can't complete until this CPU's
//!   earlier writes have landed;
//! - publish the mask count (`MASKS`);
//! - if the summary showed the stream: read its status leaf, W1C-clear what it
//!   read, OR that into the shadow `IRQ_SDSTS`;
//! - `PENDING` (no effect on these properties).
//!
//! The W1C is modelled as landing at once; INTCTL writes are posted.
//!
//! **The service**, one step per part of `service_pass`:
//! - load the count it re-arms on (`MASKS` with the fix, `IRQS` in the off
//!   mode), taking the delta;
//! - consume status the way `playback_pass` does: swap the shadow to 0, OR in
//!   the hardware leaf (read, not cleared), and note an overrun if FIFOE is set;
//! - ask the real `StormGate` (`hda_logic.rs`) with that delta and whether the
//!   pass made progress; on `Rearm`, store 0 into the shadow and post the
//!   enable; on `Quarantine`, stop.
//!
//! **Interrupts.** The first handler enters with INTCTL enabled. The second
//! enters only while INTCTL (as landed) is enabled: an interrupt the
//! controller can raise. *Serialized* runs it after the first has finished,
//! as on one CPU; *concurrent* lets the two overlap, as on two.
//!
//! **One FIFO error** is raised at any point, or not at all.
//!
//! **Properties.**
//! - *Mask liveness* (what this change claims): no run ends with the
//!   controller running and masked once the passes that always come later
//!   have run. The fix has no such run; the off mode and a mask count published
//!   without the read-back each have some.
//! - *Exactly-once status delivery* (backlog B-28, not this change): a FIFO
//!   error gives exactly one overrun. Lost and duplicate runs are reachable on
//!   the base and with the fix alike; that is what B-28 fixes.

use std::collections::HashMap;

use crate::hda_logic::{ServiceVerdict, StormGate};

const ENABLED: u8 = 1;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Handler {
    /// Today's code (`audio-hda-rearm-on-entry`): re-arm on the entry count.
    OnEntry,
    /// The mask count published without the read-back.
    MaskNoReadBack,
    /// The fix.
    Fixed,
}

/// The gate the service asks. `Broken` re-arms on every delta, to show the
/// gate property can fail.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum GateKind {
    Real,
    Broken,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum HStep {
    Entry,
    Summary,
    PostMask,
    ReadBack,
    CountMask,
    Leaf,
    W1c,
    OrShadow,
    Done,
}

fn steps(h: Handler) -> &'static [HStep] {
    use HStep::*;
    match h {
        Handler::Fixed => &[
            Entry, Summary, PostMask, ReadBack, CountMask, Leaf, W1c, OrShadow, Done,
        ],
        _ => &[
            Entry, Summary, PostMask, CountMask, Leaf, W1c, OrShadow, Done,
        ],
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
struct Entry {
    pc: u8,
    started: bool,
    saw_stream: bool,
    seen: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum SStep {
    Load,
    Consume,
    Decide,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct State {
    intctl: u8,
    /// Posted INTCTL writes per producer: the two handlers and the service.
    queue: [Vec<u8>; 3],
    irqs: u8,
    masks: u8,
    entries: [Entry; 2],
    /// The stream's hardware status leaf (FIFOE) and the ISR's shadow.
    leaf: bool,
    shadow: bool,
    event_raised: bool,
    overruns: u8,
    /// The service: count seen, the step it is on, this pass's delta and
    /// progress, passes left, and the gate as its observable state.
    seen: u8,
    sstep: SStep,
    delta: u8,
    progress: bool,
    passes_left: u8,
    gate: (u8, bool),
    quarantined: bool,
    /// Set if the gate let a re-arm through after three fruitless passes.
    gate_violated: bool,
    /// The stream's BCIS was already set at the start, so the summary
    /// selects the stream before any FIFO error (relay 1031 item 4).
    bcis: bool,
    /// The base's clearing point: the entry count's delta and a gate fed it.
    entry_seen: u8,
    entry_delta: u8,
    entry_gate: (u8, bool),
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Tally {
    paths: u64,
    /// Runs with no FIFO error.
    quiet: u64,
    stuck: u64,
    lost: u64,
    duplicated: u64,
    gate_violations: u64,
}

impl std::ops::AddAssign for Tally {
    fn add_assign(&mut self, o: Tally) {
        self.paths += o.paths;
        self.quiet += o.quiet;
        self.stuck += o.stuck;
        self.lost += o.lost;
        self.duplicated += o.duplicated;
        self.gate_violations += o.gate_violations;
    }
}

struct Model {
    handler: Handler,
    gate: GateKind,
    concurrent: bool,
    memo: HashMap<State, Tally>,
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
            // Replay the recorded state through the real gate: `fruitless`
            // fruitless passes, then quarantine if recorded.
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

impl Model {
    fn count(&self, s: &State) -> u8 {
        match self.handler {
            Handler::OnEntry => s.irqs,
            _ => s.masks,
        }
    }

    /// One service step, or `None` when the service has no passes left.
    fn service_step(&self, s: &State) -> Option<State> {
        if s.quarantined || s.passes_left == 0 {
            return None;
        }
        let mut n = s.clone();
        match s.sstep {
            SStep::Load => {
                let c = self.count(&n);
                n.delta = c - n.seen;
                n.seen = c;
                n.entry_delta = n.irqs - n.entry_seen;
                n.entry_seen = n.irqs;
                n.sstep = SStep::Consume;
            }
            SStep::Consume => {
                let bits = std::mem::replace(&mut n.shadow, false) | n.leaf;
                // A FIFO error is counted, but it is not progress: progress
                // is playback, drain or answer work (relay 1031 item 4), and
                // none is modelled here.
                n.progress = false;
                if bits {
                    n.overruns += 1;
                }
                n.sstep = SStep::Decide;
            }
            SStep::Decide => {
                let fruitless_before = n.gate.0;
                let (gate, verdict) = gate_observe(self.gate, n.gate, n.delta, n.progress);
                n.gate = gate;
                // The shadow is cleared at the base's point (as the product
                // does since relay 1031): a pass the entry-count gate would
                // re-arm on. For the off mode that is its own re-arm.
                if verdict != ServiceVerdict::Quarantine {
                    let (eg, ev) =
                        gate_observe(GateKind::Real, n.entry_gate, n.entry_delta, n.progress);
                    n.entry_gate = eg;
                    if ev == ServiceVerdict::Rearm {
                        n.shadow = false;
                    }
                }
                match verdict {
                    ServiceVerdict::Idle => {}
                    ServiceVerdict::Rearm => {
                        if fruitless_before >= 2 && !n.progress && n.delta > 0 {
                            n.gate_violated = true;
                        }
                        n.queue[2].push(ENABLED);
                    }
                    ServiceVerdict::Quarantine => n.quarantined = true,
                }
                n.passes_left -= 1;
                n.sstep = SStep::Load;
            }
        }
        Some(n)
    }

    fn handler_step(&self, s: &State, i: usize) -> Option<State> {
        let e = s.entries[i];
        let list = steps(self.handler);
        if list[e.pc as usize] == HStep::Done {
            return None;
        }
        if !e.started {
            // Entry 0 is the interrupt that starts the run; entry 1 needs the
            // controller enabled, and in the serialized form entry 0 finished.
            if i == 1 {
                let first_done = list[s.entries[0].pc as usize] == HStep::Done;
                if s.intctl != ENABLED || (!self.concurrent && !first_done) || !s.entries[0].started
                {
                    return None;
                }
            }
        }
        let mut n = s.clone();
        let en = &mut n.entries[i];
        en.started = true;
        match list[e.pc as usize] {
            HStep::Entry => n.irqs += 1,
            HStep::Summary => n.entries[i].saw_stream = n.leaf || n.bcis,
            HStep::PostMask => n.queue[i].push(0),
            HStep::ReadBack => {
                if !n.queue[i].is_empty() {
                    return None;
                }
            }
            HStep::CountMask => n.masks += 1,
            HStep::Leaf => {
                if n.entries[i].saw_stream {
                    n.entries[i].seen = n.leaf as u8;
                }
            }
            HStep::W1c => {
                if n.entries[i].seen != 0 {
                    n.leaf = false;
                }
            }
            HStep::OrShadow => {
                if n.entries[i].seen != 0 {
                    n.shadow = true;
                }
            }
            HStep::Done => unreachable!(),
        }
        n.entries[i].pc += 1;
        Some(n)
    }

    fn explore(&mut self, s: State) -> Tally {
        if let Some(t) = self.memo.get(&s) {
            return *t;
        }
        let mut next = Vec::new();
        for i in 0..2 {
            if let Some(n) = self.handler_step(&s, i) {
                next.push(n);
            }
        }
        for q in 0..3 {
            if !s.queue[q].is_empty() {
                let mut n = s.clone();
                n.intctl = n.queue[q].remove(0);
                next.push(n);
            }
        }
        if let Some(n) = self.service_step(&s) {
            next.push(n);
        }
        let mut t = Tally::default();
        // With nothing else left to run the state is terminal: judged as a
        // run with no FIFO error (relay 1031 item 4), and the error may still
        // be raised as one more branch.
        if next.is_empty() {
            t += self.judge(s.clone());
        }
        if !s.event_raised {
            let mut n = s.clone();
            n.event_raised = true;
            n.leaf = true;
            next.push(n);
        }
        for n in next {
            t += self.explore(n);
        }
        self.memo.insert(s, t);
        t
    }

    /// A finished run: run the passes that always come later (writes land
    /// first; each pass loads, consumes, asks the gate), then judge it.
    fn judge(&self, mut s: State) -> Tally {
        for _ in 0..4 {
            for q in 0..3 {
                while !s.queue[q].is_empty() {
                    s.intctl = s.queue[q].remove(0);
                }
            }
            if s.quarantined {
                break;
            }
            s.passes_left = 1;
            s.sstep = SStep::Load;
            for _ in 0..3 {
                s = self.service_step(&s).expect("a pass is left");
            }
        }
        for q in 0..3 {
            while !s.queue[q].is_empty() {
                s.intctl = s.queue[q].remove(0);
            }
        }
        Tally {
            paths: 1,
            quiet: (!s.event_raised) as u64,
            stuck: (!s.quarantined && s.intctl == 0) as u64,
            lost: (s.event_raised && s.overruns == 0) as u64,
            duplicated: (s.overruns >= 2) as u64,
            gate_violations: s.gate_violated as u64,
        }
    }
}

fn run(handler: Handler, gate: GateKind, concurrent: bool) -> Tally {
    let mut total = Tally::default();
    for bcis in [false, true] {
        total += run_one(handler, gate, concurrent, bcis);
    }
    total
}

fn run_one(handler: Handler, gate: GateKind, concurrent: bool, bcis: bool) -> Tally {
    let start = State {
        intctl: ENABLED,
        queue: [Vec::new(), Vec::new(), Vec::new()],
        irqs: 0,
        masks: 0,
        entries: [Entry::default(); 2],
        leaf: false,
        shadow: false,
        event_raised: false,
        overruns: 0,
        seen: 0,
        sstep: SStep::Load,
        delta: 0,
        progress: false,
        passes_left: 3,
        gate: (0, false),
        quarantined: false,
        gate_violated: false,
        bcis,
        entry_seen: 0,
        entry_delta: 0,
        entry_gate: (0, false),
    };
    let mut m = Model {
        handler,
        gate,
        concurrent,
        memo: HashMap::new(),
    };
    m.explore(start)
}

// ── Mask liveness (this change) ───────────────────────────────────────────────

#[test]
fn the_fix_never_leaves_a_running_controller_masked() {
    for concurrent in [false, true] {
        let t = run(Handler::Fixed, GateKind::Real, concurrent);
        assert!(
            t.paths > 1000 && t.quiet > 0,
            "concurrent={concurrent}: {t:?}"
        );
        assert_eq!(t.stuck, 0, "concurrent={concurrent}: {t:?}");
    }
}

#[test]
fn rearm_on_entry_count_can_leave_the_controller_masked() {
    // Concurrent only: with one CPU the entry count can't run ahead of the mask.
    let t = run(Handler::OnEntry, GateKind::Real, true);
    assert!(t.stuck > 0, "{t:?}");
}

/// Falsification of the read-back: take it out of the fixed handler, and runs
/// that end masked appear.
#[test]
fn without_the_read_back_the_mask_can_land_after_the_enable() {
    let t = run(Handler::MaskNoReadBack, GateKind::Real, true);
    assert!(t.stuck > 0, "{t:?}");
}

// ── The gate ─────────────────────────────────────────────────────────────────

#[test]
fn the_real_gate_gives_rearm_rearm_quarantine_on_fruitless_passes() {
    let mut g = StormGate::new();
    assert_eq!(g.observe(1, false), ServiceVerdict::Rearm);
    assert_eq!(g.observe(1, false), ServiceVerdict::Rearm);
    assert_eq!(g.observe(1, false), ServiceVerdict::Quarantine);
    assert_eq!(g.observe(0, true), ServiceVerdict::Quarantine);
}

/// The model's gate wrapper over three fruitless passes with a delta: the
/// real gate quarantines on the third and never re-arms after it.
fn rearms_after_three_fruitless(kind: GateKind) -> bool {
    let mut gate = (0, false);
    let mut rearmed_late = false;
    for pass in 0..5 {
        let (g, verdict) = gate_observe(kind, gate, 1, false);
        gate = g;
        if pass >= 2 && verdict == ServiceVerdict::Rearm {
            rearmed_late = true;
        }
    }
    rearmed_late
}

#[test]
fn with_the_real_gate_nothing_re_arms_after_three_fruitless_passes() {
    assert!(!rearms_after_three_fruitless(GateKind::Real));
    // And in the model's runs (two interrupts, so at most two fruitless
    // deltas: the limit is never reached there, which is why the property is
    // checked on the sequence above).
    for concurrent in [false, true] {
        assert_eq!(
            run(Handler::Fixed, GateKind::Real, concurrent).gate_violations,
            0
        );
    }
}

/// Falsification of the gate property: a gate that re-arms on every delta
/// re-arms after three fruitless passes.
#[test]
fn a_gate_that_always_re_arms_fails_the_gate_property() {
    assert!(rearms_after_three_fruitless(GateKind::Broken));
}

// ── Exactly-once status delivery: backlog B-28, not this change ──────────────

/// B-28: on the base and with the fix alike, a FIFO error can be lost or
/// counted twice when handler and service overlap. This records that the
/// violations are reachable; it flips when B-28 lands.
#[test]
fn b28_lost_and_duplicate_status_are_reachable() {
    for h in [Handler::OnEntry, Handler::Fixed] {
        let t = run(h, GateKind::Real, true);
        assert!(t.lost > 0, "{h:?}: {t:?}");
        assert!(t.duplicated > 0, "{h:?}: {t:?}");
    }
}

/// The property B-28 must establish. Known failing until then.
#[test]
#[ignore = "known failing: backlog B-28 (exactly-once HDA status across CPUs)"]
fn b28_known_failing_one_fifo_error_gives_exactly_one_overrun() {
    for concurrent in [false, true] {
        let t = run(Handler::Fixed, GateKind::Real, concurrent);
        assert_eq!(
            (t.lost, t.duplicated),
            (0, 0),
            "concurrent={concurrent}: {t:?}"
        );
    }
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
    for (h, c) in [
        (Handler::Fixed, false),
        (Handler::Fixed, true),
        (Handler::OnEntry, true),
        (Handler::MaskNoReadBack, true),
    ] {
        let t = run(h, GateKind::Real, c);
        println!("{h:?} concurrent={c}: {t:?}");
    }
}

// ── Matched schedules: can the fix deliver less than the base? (relay 1031 (d)) ──
//
// The same schedule of abstract steps drives two variants side by side, and
// the delivered overrun counts are compared run by run. INTCTL writes land at
// once here (posted-write ordering is the mask model's business above), so
// the fix's read-back is a no-op and every step exists in both variants.
//
// - **Handlers:** one or two, each: entry, summary, mask, mask count, leaf
//   read, W1C, shadow OR. The summary selects the stream if FIFOE is set or
//   if the stream's BCIS was already set (chosen at the start), so a FIFO
//   error can arrive after the summary already selected the stream.
// - **Service:** three passes of load, consume (swap the shadow, OR in the
//   leaf, count an overrun on FIFOE), decide. FIFOE is not progress (a stable
//   playback position, no drain or answer), as in `service_pass`.
// - **The re-arm's shadow policy:** the base and the reviewed fix store 0;
//   the corrected fix clears only the bits its pass consumed.
// - **One FIFO error at any point, or none** (both are terminal).

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Clear {
    StoreZero,
    ConsumedOnly,
    /// Clear the shadow at the base's re-arm point: a pass whose entry count
    /// moved and that a gate fed entry deltas would re-arm on.
    BaseTiming,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Variant {
    on_entry: bool,
    clear: Clear,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
struct Side {
    shadow: bool,
    overruns: u8,
    seen: u8,
    delta: u8,
    consumed: bool,
    gate: (u8, bool),
    quarantined: bool,
    entry_seen: u8,
    entry_delta: u8,
    entry_gate: (u8, bool),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Joint {
    pcs: [u8; 2],
    saw: [bool; 2],
    seen_bit: [bool; 2],
    irqs: u8,
    masks: u8,
    leaf: bool,
    bcis: bool,
    event: bool,
    sstep: u8,
    passes_left: u8,
    sides: [Side; 2],
}

const H_STEPS: u8 = 7; // entry, summary, mask, count, leaf, w1c, or

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Cmp {
    paths: u64,
    with_event: u64,
    base_once: u64,
    worse: u64,
    better: u64,
}

impl std::ops::AddAssign for Cmp {
    fn add_assign(&mut self, o: Cmp) {
        self.paths += o.paths;
        self.with_event += o.with_event;
        self.base_once += o.base_once;
        self.worse += o.worse;
        self.better += o.better;
    }
}

struct Matched {
    variants: [Variant; 2],
    handlers: usize,
    memo: HashMap<Joint, Cmp>,
}

impl Matched {
    fn service(&self, j: &mut Joint) {
        for k in 0..2 {
            let v = self.variants[k];
            let count = if v.on_entry { j.irqs } else { j.masks };
            let s = &mut j.sides[k];
            if s.quarantined {
                continue;
            }
            match j.sstep {
                0 => {
                    s.delta = count - s.seen;
                    s.seen = count;
                    s.entry_delta = j.irqs - s.entry_seen;
                    s.entry_seen = j.irqs;
                }
                1 => {
                    let bits = std::mem::replace(&mut s.shadow, false) | j.leaf;
                    s.consumed = bits;
                    if bits {
                        s.overruns += 1;
                    }
                }
                _ => {
                    let (gate, verdict) = gate_observe(GateKind::Real, s.gate, s.delta, false);
                    s.gate = gate;
                    if v.clear == Clear::BaseTiming && verdict != ServiceVerdict::Quarantine {
                        let (eg, ev) =
                            gate_observe(GateKind::Real, s.entry_gate, s.entry_delta, false);
                        s.entry_gate = eg;
                        if ev == ServiceVerdict::Rearm {
                            s.shadow = false;
                        }
                    }
                    match verdict {
                        ServiceVerdict::Idle => {}
                        ServiceVerdict::Rearm => match v.clear {
                            Clear::StoreZero => s.shadow = false,
                            Clear::ConsumedOnly => {
                                if s.consumed {
                                    s.shadow = false;
                                }
                            }
                            Clear::BaseTiming => {}
                        },
                        ServiceVerdict::Quarantine => s.quarantined = true,
                    }
                }
            }
        }
        if j.sstep == 2 {
            j.passes_left -= 1;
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
            // Entry 1 starts only after entry 0 has.
            if j.pcs[i] < H_STEPS && (i == 0 || j.pcs[0] > 0) {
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
            // Terminal (with or without the error): the later passes run.
            let mut n = j;
            for _ in 0..4 {
                n.passes_left = 1;
                n.sstep = 0;
                for _ in 0..3 {
                    self.service(&mut n);
                }
            }
            let (b, f) = (n.sides[0].overruns, n.sides[1].overruns);
            c += Cmp {
                paths: 1,
                with_event: n.event as u64,
                base_once: (n.event && b == 1) as u64,
                worse: (n.event && b == 1 && f != 1) as u64,
                better: (n.event && b != 1 && f == 1) as u64,
            };
        }
        self.memo.insert(j, c);
        c
    }
}

fn matched(fix: Variant, handlers: usize) -> Cmp {
    let base = Variant {
        on_entry: true,
        clear: Clear::StoreZero,
    };
    let mut total = Cmp::default();
    for bcis in [false, true] {
        let mut m = Matched {
            variants: [base, fix],
            handlers,
            memo: HashMap::new(),
        };
        total += m.explore(Joint {
            pcs: [0, if handlers == 1 { H_STEPS } else { 0 }],
            saw: [false; 2],
            seen_bit: [false; 2],
            irqs: 0,
            masks: 0,
            leaf: false,
            bcis,
            event: false,
            sstep: 0,
            passes_left: 3,
            sides: [Side::default(); 2],
        });
    }
    total
}

const REVIEWED_FIX: Variant = Variant {
    on_entry: false,
    clear: Clear::StoreZero,
};
const CONSUMED_ONLY_FIX: Variant = Variant {
    on_entry: false,
    clear: Clear::ConsumedOnly,
};
const CORRECTED_FIX: Variant = Variant {
    on_entry: false,
    clear: Clear::BaseTiming,
};

/// Falsification (the reviewer's relay 1031 (d) schedule): with the re-arm
/// storing 0, the fix delivers nothing in some schedule where the base
/// delivers the FIFO error once.
#[test]
fn the_reviewed_fix_loses_a_status_the_base_delivered() {
    let c = matched(REVIEWED_FIX, 1);
    assert!(c.worse > 0, "{c:?}");
}

/// A first correction that does not hold: clearing only the bits the pass
/// consumed is still worse in some schedules (the fix's later pass also
/// misses the base's de-duplication of a late OR of a bit already counted).
#[test]
fn clearing_only_consumed_bits_is_still_worse_somewhere() {
    let c = matched(CONSUMED_ONLY_FIX, 1);
    assert!(c.worse > 0, "{c:?}");
}

/// The correction: the shadow is cleared exactly where the base clears it,
/// and only the INTCTL enable moves. Schedule for schedule, the fix delivers
/// what the base delivers, with one handler or two.
#[test]
fn clearing_at_the_base_s_point_delivers_what_the_base_delivers() {
    for handlers in [1, 2] {
        let c = matched(CORRECTED_FIX, handlers);
        assert!(c.base_once > 0 && c.paths > c.with_event, "{c:?}");
        assert_eq!((c.worse, c.better), (0, 0), "handlers={handlers}: {c:?}");
    }
}

/// The reviewer's schedule, step by step, on the real atomics and
/// `abi_logic::Queue`: base 1, reviewed fix 0, corrected fix 1.
mod matched_replay {
    use core::sync::atomic::{AtomicU8, Ordering};

    use super::super::abi_logic::{Config, QUERY_OVERRUNS, Queue};
    use super::super::hda_logic::{ServiceVerdict, StormGate, bit};
    use super::Clear;

    struct Service {
        on_entry: bool,
        clear: Clear,
        gate: StormGate,
        entry_gate: StormGate,
        seen: u64,
        entry_seen: u64,
    }

    impl Service {
        /// One pass: load, consume (with `between` run after the consume,
        /// before the decision), decide.
        fn pass(
            &mut self,
            irqs: u64,
            masks: u64,
            shadow: &AtomicU8,
            leaf: u8,
            q: &mut Queue,
            between: &mut dyn FnMut(),
        ) {
            let count = if self.on_entry { irqs } else { masks };
            let delta = count - self.seen;
            self.seen = count;
            let entry_delta = irqs - self.entry_seen;
            self.entry_seen = irqs;
            let consumed = shadow.swap(0, Ordering::AcqRel) | leaf;
            if consumed & bit::SD_STS_FIFOE != 0 {
                q.note_overrun();
            }
            between();
            let verdict = self.gate.observe(delta, false);
            if self.clear == Clear::BaseTiming
                && verdict != ServiceVerdict::Quarantine
                && self.entry_gate.observe(entry_delta, false) == ServiceVerdict::Rearm
            {
                shadow.store(0, Ordering::Release);
            }
            if verdict == ServiceVerdict::Rearm {
                match self.clear {
                    Clear::StoreZero => shadow.store(0, Ordering::Release),
                    Clear::ConsumedOnly => {
                        shadow.fetch_and(!consumed, Ordering::AcqRel);
                    }
                    Clear::BaseTiming => {}
                }
            }
        }
    }

    /// The reviewer's schedule (relay 1031 (d)).
    fn run(on_entry: bool, clear: Clear) -> u64 {
        let shadow = AtomicU8::new(0);
        let mut q = Queue::new(Config {
            rate_hz: 48_000,
            channels: 2,
            period_frames: 480,
            period_count: 4,
        });
        let mut s = Service {
            on_entry,
            clear,
            gate: StormGate::new(),
            entry_gate: StormGate::new(),
            seen: 0,
            entry_seen: 0,
        };
        // 1. H counts its entry; the summary already selects the stream (BCIS).
        let (irqs, mut masks) = (1u64, 0u64);
        // 2. S1, no FIFOE yet.
        s.pass(irqs, masks, &shadow, 0, &mut q, &mut || {});
        // 3. H masks and publishes its mask count.
        masks += 1;
        // 4-6. S2 consumes (nothing yet); the FIFO error arrives; H reads it,
        // W1C-clears the leaf and ORs it into the shadow; then S2 decides.
        let mut handler_tail = || {
            let seen_bits = bit::SD_STS_FIFOE & bit::SD_STS_RW1C;
            shadow.fetch_or(seen_bits, Ordering::AcqRel);
        };
        s.pass(irqs, masks, &shadow, 0, &mut q, &mut handler_tail);
        // 7. S3 (the leaf was cleared by the handler).
        s.pass(irqs, masks, &shadow, 0, &mut q, &mut || {});
        q.query(QUERY_OVERRUNS).unwrap()
    }

    #[test]
    fn reviewer_schedule_base_one_reviewed_fix_zero_corrected_fix_one() {
        assert_eq!(run(true, Clear::StoreZero), 1, "base");
        assert_eq!(run(false, Clear::StoreZero), 0, "reviewed fix");
        assert_eq!(run(false, Clear::BaseTiming), 1, "corrected fix");
    }
}

#[test]
fn matched_counts() {
    for (name, v, h) in [
        ("reviewed fix, 1 handler", REVIEWED_FIX, 1),
        ("reviewed fix, 2 handlers", REVIEWED_FIX, 2),
        ("consumed-only fix, 1 handler", CONSUMED_ONLY_FIX, 1),
        ("consumed-only fix, 2 handlers", CONSUMED_ONLY_FIX, 2),
        ("corrected fix, 1 handler", CORRECTED_FIX, 1),
        ("corrected fix, 2 handlers", CORRECTED_FIX, 2),
    ] {
        println!("{name}: {:?}", matched(v, h));
    }
}
