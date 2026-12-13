// SPDX-License-Identifier: MPL-2.0
//! The HD Audio re-arm race (OT-126), modelled: every interleaving of one
//! interrupt handler (CPU A) with the service thread's passes (CPU B), with
//! posted MMIO writes.
//!
//! Each CPU's writes to INTCTL are posted: they enter that CPU's queue in
//! program order and land on the controller later, in order per CPU, in any
//! order between the CPUs. A read of INTCTL is non-posted: it completes only
//! after the same CPU's earlier writes have landed. A counter store becomes
//! visible to the service at its own step (the Release in the fix orders it
//! after the read-back; the model gives every store that ordering, which
//! only helps the off mode).
//!
//! A run is bad when it ends quiet with the controller masked: the handler
//! has finished, every write has landed, the service's last pass saw the
//! count it re-arms on (so no later pass re-arms), and INTCTL reads 0. Then
//! the controller interrupts no more and nothing re-enables it.
//!
//! Three handlers are checked:
//! - `OnEntry`: today's code (`audio-hda-rearm-on-entry`): the service
//!   re-arms on the entry count. Must have a bad run.
//! - `MaskNoReadBack`: the service re-arms on the mask count, but the
//!   handler publishes it right after posting the mask. Must have a bad run
//!   (the posted mask can land after the service's enable): the read-back is
//!   needed.
//! - `Fixed`: the mask count is published after the read-back. Must have no
//!   bad run.

const ENABLED: u32 = 0xc000_0000;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Handler {
    OnEntry,
    MaskNoReadBack,
    Fixed,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum HStep {
    CountEntry,
    PostMask,
    ReadBack,
    CountMask,
}

fn handler_steps(h: Handler) -> &'static [HStep] {
    match h {
        Handler::OnEntry | Handler::MaskNoReadBack => {
            &[HStep::CountEntry, HStep::PostMask, HStep::CountMask]
        }
        Handler::Fixed => &[
            HStep::CountEntry,
            HStep::PostMask,
            HStep::ReadBack,
            HStep::CountMask,
        ],
    }
}

#[derive(Clone, Debug)]
struct State {
    intctl: u32,
    irqs: u64,
    masks: u64,
    queue_a: Vec<u32>,
    queue_b: Vec<u32>,
    h_pc: usize,
    /// The service: `seen` is the count of the last pass; a pass is a load
    /// step and, when the count moved, a posted enable.
    seen: u64,
    pending_enable: bool,
    passes_left: u32,
    /// A pass loaded the count after the entry count and before the mask
    /// count (the interleaving the QEMU cell's seam forces).
    pass_in_window: bool,
}

impl State {
    fn count(&self, h: Handler) -> u64 {
        match h {
            Handler::OnEntry => self.irqs,
            _ => self.masks,
        }
    }
}

/// Every reachable end state, searched depth-first.
fn explore(h: Handler, s: State, ends: &mut Vec<State>) {
    let steps = handler_steps(h);
    let mut moved = false;
    // The handler's next step.
    if s.h_pc < steps.len() {
        let mut n = s.clone();
        let ok = match steps[s.h_pc] {
            HStep::CountEntry => {
                n.irqs += 1;
                true
            }
            HStep::PostMask => {
                n.queue_a.push(0);
                true
            }
            HStep::ReadBack => s.queue_a.is_empty(),
            HStep::CountMask => {
                n.masks += 1;
                true
            }
        };
        if ok {
            n.h_pc += 1;
            moved = true;
            explore(h, n, ends);
        }
    }
    // A posted write lands.
    if !s.queue_a.is_empty() {
        let mut n = s.clone();
        n.intctl = n.queue_a.remove(0);
        moved = true;
        explore(h, n, ends);
    }
    if !s.queue_b.is_empty() {
        let mut n = s.clone();
        n.intctl = n.queue_b.remove(0);
        moved = true;
        explore(h, n, ends);
    }
    // The service: post the enable its pass decided on, or start a pass.
    if s.pending_enable {
        let mut n = s.clone();
        n.queue_b.push(ENABLED);
        n.pending_enable = false;
        moved = true;
        explore(h, n, ends);
    } else if s.passes_left > 0 {
        let mut n = s.clone();
        n.passes_left -= 1;
        if n.irqs == 1 && n.masks == 0 {
            n.pass_in_window = true;
        }
        let c = n.count(h);
        if c != n.seen {
            n.seen = c;
            n.pending_enable = true;
        }
        moved = true;
        explore(h, n, ends);
    }
    if !moved {
        ends.push(s);
    }
}

fn start() -> State {
    State {
        intctl: ENABLED,
        irqs: 0,
        masks: 0,
        queue_a: Vec::new(),
        queue_b: Vec::new(),
        h_pc: 0,
        seen: 0,
        pending_enable: false,
        pass_in_window: false,
        // Enough passes to cover one before, during and after the handler;
        // the end check below adds the passes that always come later.
        passes_left: 3,
    }
}

/// Whether an end state stays masked for good: run the passes that always
/// come later (the service never stops while running) until quiet.
fn stuck(h: Handler, mut s: State) -> bool {
    for _ in 0..4 {
        let c = s.count(h);
        if c != s.seen {
            s.seen = c;
            s.intctl = ENABLED;
        }
    }
    s.intctl == 0
}

/// (runs, runs ending masked, runs with a pass inside the handler's window)
fn bad_runs(h: Handler) -> (usize, usize, usize) {
    let mut ends = Vec::new();
    explore(h, start(), &mut ends);
    let bad = ends.iter().filter(|e| stuck(h, (*e).clone())).count();
    let window = ends.iter().filter(|e| e.pass_in_window).count();
    (ends.len(), bad, window)
}

#[test]
fn rearm_on_entry_count_can_leave_the_controller_masked() {
    let (runs, bad, _) = bad_runs(Handler::OnEntry);
    assert!(runs > 0);
    assert!(bad > 0, "today's code must have a run that ends masked");
}

#[test]
fn rearm_on_mask_count_without_read_back_can_leave_it_masked() {
    let (runs, bad, _) = bad_runs(Handler::MaskNoReadBack);
    assert!(runs > 0);
    assert!(bad > 0, "without the read-back a posted mask can land last");
}

#[test]
fn rearm_on_mask_count_after_read_back_never_leaves_it_masked() {
    let (runs, bad, window) = bad_runs(Handler::Fixed);
    // Every interleaving of 4 handler steps, 2 landings and 3 passes; the
    // held one among them.
    assert_eq!(runs, 63);
    assert!(
        window > 0,
        "the search must include a pass inside the window"
    );
    assert_eq!(bad, 0);
}

/// The end check itself: a controller left masked with the count moved is
/// re-armed by the next pass, so it is not stuck.
#[test]
fn a_moved_count_is_rearmed_by_a_later_pass() {
    let mut s = start();
    s.intctl = 0;
    s.masks = 1;
    s.h_pc = 4;
    assert!(!stuck(Handler::Fixed, s.clone()));
    s.seen = 1;
    assert!(stuck(Handler::Fixed, s));
}
