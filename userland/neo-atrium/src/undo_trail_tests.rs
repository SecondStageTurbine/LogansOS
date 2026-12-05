// SPDX-License-Identifier: MPL-2.0
//! KATs for the undo trail's model (OT-127 I2a), on a hand-built turn.
//!
//! Turn 4, in log order: 10 read notes.txt (plain), 11 write notes.txt
//! (armed), 12 list /neofs (plain), 13 write plan.txt (armed), 14 write
//! notes.txt (already undone: used). Turn 5's write (15, armed) is not in
//! turn 4's trail. The entries are given out of order on purpose.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use arthur_view_core::{Entry, Kind, Scope, outcome};

use crate::undo_trail::{BeadState, Trail, undid_line};

fn e(kind: Kind, out: u8, turn: u64, log_seq: u64, action: u16, path: &str) -> Entry {
    Entry {
        kind,
        outcome: out,
        turn,
        log_seq,
        time_s: 1_796_356_800,
        action,
        rights: 0,
        scope: Scope::None,
        path: String::from(path),
        intent: String::from("tidy my notes"),
    }
}

fn entries() -> Vec<Entry> {
    let done = outcome::ACTION_DONE;
    vec![
        e(Kind::Action, done, 4, 13, 3, "/neofs/plan.txt"),
        e(
            Kind::Undo,
            outcome::UNDO_AVAILABLE,
            4,
            13,
            4,
            "/neofs/plan.txt",
        ),
        e(Kind::Action, done, 4, 10, 1, "/neofs/notes.txt"),
        e(Kind::Action, done, 4, 11, 3, "/neofs/notes.txt"),
        e(
            Kind::Undo,
            outcome::UNDO_AVAILABLE,
            4,
            11,
            4,
            "/neofs/notes.txt",
        ),
        e(Kind::Action, done, 4, 12, 2, "/neofs"),
        e(Kind::Action, done, 4, 14, 3, "/neofs/notes.txt"),
        e(Kind::Undo, outcome::UNDO_USED, 4, 14, 4, "/neofs/notes.txt"),
        e(Kind::Action, done, 5, 15, 3, "/neofs/notes.txt"),
        e(
            Kind::Undo,
            outcome::UNDO_AVAILABLE,
            5,
            15,
            4,
            "/neofs/notes.txt",
        ),
    ]
}

fn states(t: &Trail) -> Vec<(u64, BeadState)> {
    t.beads.iter().map(|b| (b.log_seq, b.state)).collect()
}

#[test]
fn a_turns_actions_become_beads_in_log_order() {
    let t = Trail::of_turn(&entries(), 4);
    assert_eq!(
        states(&t),
        vec![
            (10, BeadState::Plain),
            (11, BeadState::Armed),
            (12, BeadState::Plain),
            (13, BeadState::Armed),
            (14, BeadState::Used),
        ]
    );
    assert!(t.at_now());
    assert_eq!(t.point, 5);
    assert_eq!(t.previewed().count(), 0);
    assert_eq!(t.back_line(), None);
}

#[test]
fn back_steps_over_armed_beads_only() {
    let mut t = Trail::of_turn(&entries(), 4);
    t.back();
    assert_eq!(t.point, 3);
    t.back();
    assert_eq!(t.point, 1);
    t.back();
    assert_eq!(t.point, 1, "nothing armed before 11: the handle stays");
    t.forward();
    assert_eq!(t.point, 3);
    t.forward();
    assert!(t.at_now());
    t.back();
    t.reset();
    assert!(t.at_now());
}

#[test]
fn the_preview_and_the_plan_are_the_armed_steps_after_the_handle() {
    let mut t = Trail::of_turn(&entries(), 4);
    t.back();
    assert_eq!(t.plan(), vec![13]);
    assert_eq!(
        t.back_line().as_deref(),
        Some("Back 1 step: plan.txt as it was before turn 4")
    );
    t.back();
    let shown: Vec<u64> = t.previewed().map(|b| b.log_seq).collect();
    assert_eq!(shown, vec![11, 13]);
    assert_eq!(t.plan(), vec![13, 11], "newest first");
    assert_eq!(
        t.back_line().as_deref(),
        Some("Back 2 steps: notes.txt and plan.txt as they were before turn 4")
    );
}

#[test]
fn a_drag_lands_on_the_next_armed_step_or_now() {
    let mut t = Trail::of_turn(&entries(), 4);
    t.drag_to(0, 1);
    assert_eq!(t.point, 1);
    t.drag_to(1, 2);
    assert_eq!(t.point, 3, "half way is bead 3 (of 5, rounded), armed");
    t.drag_to(4, 5);
    assert!(t.at_now(), "bead 4 is used: nothing armed after it");
    t.drag_to(7, 5);
    assert!(t.at_now(), "past the end clamps to now");
    t.drag_to(1, 0);
    assert!(t.at_now(), "a zero-width trail moves nothing");
}

#[test]
fn an_undone_step_turns_used_and_leaves_the_plan() {
    let mut t = Trail::of_turn(&entries(), 4);
    t.back();
    t.back();
    t.mark_used(13);
    assert_eq!(t.beads[3].state, BeadState::Used);
    assert_eq!(t.plan(), vec![11]);
    t.mark_used(10);
    assert_eq!(
        t.beads[0].state,
        BeadState::Plain,
        "a plain bead stays plain"
    );
    t.mark_used(99);
    assert_eq!(t.plan(), vec![11]);
}

#[test]
fn another_turn_and_unrecorded_actions_are_never_armed() {
    let t5 = Trail::of_turn(&entries(), 5);
    assert_eq!(states(&t5), vec![(15, BeadState::Armed)]);
    let unrecorded = vec![
        e(Kind::Action, outcome::ACTION_DONE, 6, 0, 3, "/neofs/a.txt"),
        e(Kind::Undo, outcome::UNDO_AVAILABLE, 6, 0, 4, "/neofs/a.txt"),
    ];
    let t6 = Trail::of_turn(&unrecorded, 6);
    assert_eq!(
        states(&t6),
        vec![(0, BeadState::Plain)],
        "log_seq 0 is no record: no undo matches it"
    );
}

#[test]
fn the_undo_bead_counts_steps() {
    assert_eq!(undid_line(1), "you undid 1 step");
    assert_eq!(undid_line(2), "you undid 2 steps");
}
