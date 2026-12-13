// SPDX-License-Identifier: MPL-2.0
//! A model of the test kernel's INTCTL read-back and its window protocol
//! (`kernel/src/drivers/audio/hda.rs`, `intctl_enable!` and
//! `handle_interrupt`; CP-124), checked over every interleaving of one
//! interrupt handler and one enabling write (the service's re-arm) on
//! another CPU. The steps are written out here from the driver's code; this
//! is a model, not the driver's code compiled for the host. SeqCst atomics
//! and the uncached register are modelled as one shared, sequentially
//! consistent memory, which is what the driver relies on (x86: locked
//! read-modify-writes and SeqCst stores order uncached accesses).
//!
//! It shows two things (Atlas, relay 903 item 1):
//! - the old classification (a nonzero read that overlapped an enabling
//!   write was "raced" and excused) lets a handler that never masked pass;
//! - with the window protocol, a handler that masks always reads 0, and a
//!   handler that doesn't always reads nonzero, whatever the interleaving.

const ENABLED: u32 = 0xc000_0000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
struct State {
    reg: u32,
    enables: u32,
    window: bool,
    h: u8,
    w: u8,
    // What the handler read back, and its classification inputs (old scheme).
    read: Option<u32>,
    e0: u32,
    e1: u32,
}

#[derive(Clone, Copy)]
struct Variant {
    masks: bool,
    protocol: bool,
    /// The writer waits for the window (the protocol's first half).
    writer_waits: bool,
    /// The handler lets an in-flight write land first (the second half).
    handler_checks: bool,
}

const fn variant(masks: bool, protocol: bool) -> Variant {
    Variant {
        masks,
        protocol,
        writer_waits: true,
        handler_checks: true,
    }
}

const H_DONE: u8 = 99;
const W_DONE: u8 = 99;

/// The handler's next step, if it can take one now.
fn handler_step(v: Variant, s: State) -> Option<State> {
    let mut n = s;
    if v.protocol {
        match s.h {
            // window = true
            0 => n.window = true,
            // load enables: even -> mask; odd -> close the window, wait
            1 => {
                if !v.handler_checks || s.enables.is_multiple_of(2) {
                    n.h = 3;
                    return Some(n);
                }
                n.window = false;
            }
            // wait for the enabling write to land (blocked while odd), then
            // start again
            2 => {
                if !s.enables.is_multiple_of(2) {
                    return None;
                }
                n.h = 0;
                return Some(n);
            }
            3 => {
                if v.masks {
                    n.reg = 0;
                }
            }
            4 => n.read = Some(s.reg),
            5 => {
                n.window = false;
                n.h = H_DONE;
                return Some(n);
            }
            _ => return None,
        }
        n.h = s.h + 1;
        Some(n)
    } else {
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
                return Some(n);
            }
            _ => return None,
        }
        n.h = s.h + 1;
        Some(n)
    }
}

/// The enabling writer's next step, if it can take one now.
fn writer_step(v: Variant, s: State) -> Option<State> {
    let mut n = s;
    match s.w {
        0 => n.enables += 1,
        1 => {
            // wait for the handler's window to close (protocol only)
            if v.protocol && v.writer_waits && s.window {
                return None;
            }
        }
        2 => n.reg = ENABLED,
        3 => {
            n.enables += 1;
            n.w = W_DONE;
            return Some(n);
        }
        _ => return None,
    }
    n.w = s.w + 1;
    Some(n)
}

/// Every final state reachable from the start, with the run's step count
/// bounded (a deadlock would leave no step and not reach both ends).
fn finals(v: Variant) -> Vec<State> {
    let start = State {
        reg: ENABLED,
        enables: 0,
        window: false,
        h: 0,
        w: 0,
        read: None,
        e0: 0,
        e1: 0,
    };
    let mut out = Vec::new();
    let mut stack = vec![(start, 0u32)];
    while let Some((s, depth)) = stack.pop() {
        assert!(depth < 64, "a run that never ends: {s:?}");
        if s.h == H_DONE && s.w == W_DONE {
            out.push(s);
            continue;
        }
        let next: Vec<State> = [handler_step(v, s), writer_step(v, s)]
            .into_iter()
            .flatten()
            .collect();
        assert!(!next.is_empty(), "deadlock: {s:?}");
        for n in next {
            stack.push((n, depth + 1));
        }
    }
    out
}

/// The old classification: masked, raced (excused) or unmasked.
fn old_class(s: &State) -> &'static str {
    match s.read {
        Some(0) => "masked",
        Some(_) if s.e0 % 2 == 1 || s.e1 != s.e0 => "raced",
        Some(_) => "unmasked",
        None => unreachable!(),
    }
}

#[test]
fn the_old_classification_excuses_a_handler_that_never_masked() {
    let runs = finals(variant(false, false));
    // Atlas's interleaving: the re-arm overlaps the read of a handler that
    // skipped its mask, and the read is filed as raced, not unmasked.
    assert!(runs.iter().any(|s| old_class(s) == "raced"));
    // And a handler that does mask can read nonzero too (the reason the
    // raced class existed): the re-arm lands between its mask and its read.
    let runs = finals(variant(true, false));
    assert!(runs.iter().any(|s| s.read != Some(0)));
}

#[test]
fn with_the_window_a_read_back_means_exactly_what_the_handler_did() {
    let masking = finals(variant(true, true));
    assert!(!masking.is_empty());
    for s in &masking {
        assert_eq!(s.read, Some(0), "a handler that masks read nonzero: {s:?}");
        assert!(!s.window);
    }
    let skipping = finals(variant(false, true));
    assert!(!skipping.is_empty());
    for s in &skipping {
        assert_eq!(
            s.read,
            Some(ENABLED),
            "a handler that skipped its mask read 0: {s:?}"
        );
    }
    // Every run ends with the writer's value in the register: the re-arm is
    // never lost, only ordered after the read-back (or before the mask).
    for s in masking.iter().chain(&skipping) {
        assert_eq!(s.enables, 2);
    }
}

#[test]
fn both_halves_of_the_window_are_needed() {
    // Without either half, a handler that masks can read nonzero again.
    for (writer_waits, handler_checks) in [(false, true), (true, false)] {
        let runs = finals(Variant {
            masks: true,
            protocol: true,
            writer_waits,
            handler_checks,
        });
        assert!(
            runs.iter().any(|s| s.read != Some(0)),
            "writer_waits={writer_waits} handler_checks={handler_checks}"
        );
    }
}
