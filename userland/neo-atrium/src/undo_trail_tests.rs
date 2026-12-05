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

use crate::layout::Rect;
use crate::material::Mode;
use crate::scene::BaseScene;
use crate::undo_trail::{BeadState, FAILED, Trail, UndoResult, undid_line};
use crate::workfield::{Surface, Workfield, handle};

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
    assert_eq!(FAILED, "can't undo: the file has changed since");
}

/// An Undone record (an `ACTION_UNDO` action, action 4, with its own
/// sequence) is a plain bead: nothing undoes an undo.
#[test]
fn an_undone_record_is_a_plain_bead() {
    let mut es = entries();
    es.push(e(
        Kind::Action,
        outcome::ACTION_DONE,
        4,
        16,
        4,
        "/neofs/notes.txt",
    ));
    let t = Trail::of_turn(&es, 4);
    assert_eq!(
        t.beads.last().map(|b| (b.log_seq, b.state)),
        Some((16, BeadState::Plain))
    );
}

// The trail drawn on the Workfield (OT-127 I2): the 1080p Lens desktop with
// turn 4's Workfield open, its five steps as beads.

fn scene_with_turn4() -> BaseScene {
    let mut scene = BaseScene::with_lens(1920, 1080, 640, 400, Mode::Glass).unwrap();
    assert!(scene.set_lens(true));
    let wf = Workfield {
        turn: 4,
        intent: String::from("tidy my notes"),
        trail: ["read", "write", "list", "write", "write"]
            .iter()
            .map(|s| String::from(*s))
            .collect(),
        undo_note: String::from("drag back to undo"),
        members: vec![Surface::client(0, 0), Surface::Lens],
    };
    assert!(scene.open_workfield(wf));
    scene.take_workfield_damage();
    scene
}

fn paint(scene: &BaseScene) -> Vec<u32> {
    let mut buf = vec![0u32; 1920 * 1080];
    scene.paint(&mut buf, 1920, true);
    buf
}

fn bead(scene: &BaseScene, i: usize) -> (usize, usize) {
    scene.workfield_geometry().unwrap().bead(i, 5)
}

fn at(buf: &[u32], (x, y): (usize, usize)) -> (u32, u32, u32) {
    let c = buf[y * 1920 + x];
    ((c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF)
}

#[test]
fn no_marks_draws_the_i0_trail_bit_for_bit() {
    let mut scene = scene_with_turn4();
    let plain = paint(&scene);
    scene.set_trail_marks(4, None);
    assert!(paint(&scene) == plain);
    let t = Trail::of_turn(&entries(), 4);
    scene.set_trail_marks(4, Some(t.marks()));
    assert!(paint(&scene) != plain);
    scene.set_trail_marks(4, None);
    assert!(
        paint(&scene) == plain,
        "clearing the marks restores the I0 trail"
    );
    // Marks for another turn draw nothing on this one.
    scene.set_trail_marks(5, Some(t.marks()));
    assert!(paint(&scene) == plain);
}

#[test]
fn setting_marks_damages_the_trail_only() {
    let mut scene = scene_with_turn4();
    let trail = scene.workfield_geometry().unwrap().trail;
    let t = Trail::of_turn(&entries(), 4);
    scene.set_trail_marks(4, Some(t.marks()));
    assert_eq!(scene.take_workfield_damage(), vec![trail]);
    scene.set_trail_marks(4, Some(t.marks()));
    assert!(
        scene.take_workfield_damage().is_empty(),
        "unchanged: no damage"
    );
    scene.set_trail_marks(9, Some(t.marks()));
    assert_eq!(
        scene.take_workfield_damage(),
        vec![trail],
        "another turn's marks replace this trail's: it is repainted without them"
    );
    scene.set_trail_marks(7, Some(t.marks()));
    assert!(
        scene.take_workfield_damage().is_empty(),
        "neither the old marks (turn 9) nor the new (turn 7) are the shown trail's"
    );
}

/// Bead 1 is armed (a warm shadow around it), bead 4 used (hollow), bead 0
/// plain. With the handle back at bead 1, bead 1 is previewed (dimmer).
#[test]
fn armed_used_previewed_and_the_handle_each_show() {
    let mut scene = scene_with_turn4();
    let plain = paint(&scene);
    let mut t = Trail::of_turn(&entries(), 4);
    scene.set_trail_marks(4, Some(t.marks()));
    let now = paint(&scene);
    // The warm shadow: 9 px right of the armed bead's centre, outside the
    // bead, redder than the plain trail there.
    let (bx, by) = bead(&scene, 1);
    let (r0, _, _) = at(&plain, (bx + 9, by));
    let (r1, _, _) = at(&now, (bx + 9, by));
    assert!(r1 > r0 + 30, "no undo shadow: red {r0} -> {r1}");
    // The used bead is hollow: its centre is far less blue than a plain one.
    let (_, _, b_plain) = at(&plain, bead(&scene, 4));
    let (_, _, b_used) = at(&now, bead(&scene, 4));
    assert!(
        b_used + 60 < b_plain,
        "used bead not hollow: {b_plain} -> {b_used}"
    );
    // A plain bead is unchanged.
    assert_eq!(at(&plain, bead(&scene, 0)), at(&now, bead(&scene, 0)));
    // The handle at "now", after the last bead.
    let g = scene.workfield_geometry().unwrap().clone();
    let h_now = handle(&g, 5, 5);
    assert_eq!(h_now, (bead(&scene, 4).0 + 18, by));
    let (hr, hg, hb) = at(&now, h_now);
    assert!(hr > 200 && hg > 200 && hb > 200, "no handle at now");
    // Back twice: the handle stands between beads 0 and 1, and bead 1 is
    // previewed: its centre is dimmer than at now.
    t.back();
    t.back();
    scene.set_trail_marks(4, Some(t.marks()));
    let back = paint(&scene);
    let h_back = handle(&g, 5, 1);
    assert_eq!(h_back.0, (bead(&scene, 0).0 + bead(&scene, 1).0) / 2);
    let (hr, _, _) = at(&back, h_back);
    assert!(hr > 200, "no handle between beads 0 and 1");
    let (_, _, b_now) = at(&now, bead(&scene, 1));
    let (_, _, b_back) = at(&back, bead(&scene, 1));
    assert!(
        b_back + 20 < b_now,
        "previewed bead not dimmed: {b_now} -> {b_back}"
    );
    assert!(at(&back, h_now).0 < 200, "the handle left now");
}

#[test]
fn a_damage_repaint_of_the_trail_matches_a_full_paint() {
    let mut scene = scene_with_turn4();
    let mut t = Trail::of_turn(&entries(), 4);
    t.back();
    scene.set_trail_marks(4, Some(t.marks()));
    scene.take_workfield_damage();
    let full = paint(&scene);
    let mut pieces = vec![0u32; 1920 * 1080];
    scene.paint(&mut pieces, 1920, true);
    let trail = scene.workfield_geometry().unwrap().trail;
    let halves = [
        Rect::new(trail.x, trail.y, trail.w / 2, trail.h),
        Rect::new(
            trail.x + trail.w / 2,
            trail.y,
            trail.w - trail.w / 2,
            trail.h,
        ),
    ];
    for h in halves {
        for y in h.y..h.bottom() {
            for x in h.x..h.right() {
                pieces[y * 1920 + x] = 0;
            }
        }
        scene.paint_rect(&mut pieces, 1920, true, h);
    }
    assert!(full == pieces);
}

/// `NEO_ATRIUM_UNDO_PREVIEW=out.ppm cargo test -p neo-atrium --lib --
/// --ignored undo_preview`: turn 4's Workfield with the handle back two
/// steps, as a PPM.
#[test]
#[ignore = "host preview: writes a PPM only when NEO_ATRIUM_UNDO_PREVIEW is set"]
fn undo_preview() {
    extern crate std;
    let Ok(path) = std::env::var("NEO_ATRIUM_UNDO_PREVIEW") else {
        return;
    };
    let mut scene = scene_with_turn4();
    let mut t = Trail::of_turn(&entries(), 4);
    t.back();
    t.back();
    scene.set_trail_marks(4, Some(t.marks()));
    let buf = paint(&scene);
    crate::tests::write_ppm(&path, &buf, 1920, 1080);
}

/// Jarvis's input: a failed action (outcome `ACTION_FAILED`) with an
/// available undo entry of the same sequence is not offered.
#[test]
fn only_a_completed_action_is_armed() {
    let es = vec![
        e(
            Kind::Action,
            outcome::ACTION_FAILED,
            4,
            11,
            3,
            "/neofs/notes.txt",
        ),
        e(
            Kind::Undo,
            outcome::UNDO_AVAILABLE,
            4,
            11,
            4,
            "/neofs/notes.txt",
        ),
    ];
    let mut t = Trail::of_turn(&es, 4);
    assert_eq!(states(&t), vec![(11, BeadState::Plain)]);
    t.back();
    assert!(t.plan().is_empty());
}

/// Jarvis's input: seqs 13 and 11 previewed, `undo(13)` refused. The plan
/// stops there: 11 is not asked for, the trail says why, and only a reset
/// clears it.
#[test]
fn a_refused_undo_stops_the_plan() {
    let mut t = Trail::of_turn(&entries(), 4);
    t.back();
    t.back();
    assert_eq!(t.plan(), vec![13, 11]);
    assert!(!t.apply(13, UndoResult::Failed));
    assert!(t.plan().is_empty(), "nothing after a refusal");
    assert_eq!(t.refused_line(), Some(FAILED));
    assert_eq!(t.beads[3].state, BeadState::Armed, "the refused step stays");
    t.reset();
    assert_eq!(t.refused_line(), None);
    t.back();
    t.back();
    assert!(t.apply(13, UndoResult::Undone));
    assert!(
        t.apply(11, UndoResult::Gone),
        "gone is drawn as used, and goes on"
    );
    assert_eq!(t.beads[1].state, BeadState::Used);
    assert!(t.plan().is_empty());
}

/// Jarvis's input: seven armed actions. The Workfield draws six, so the
/// trail holds six, and no plan ever names the seventh.
#[test]
fn nothing_past_the_drawn_beads_is_planned() {
    let mut es = Vec::new();
    for seq in 20..27 {
        es.push(e(
            Kind::Action,
            outcome::ACTION_DONE,
            8,
            seq,
            3,
            "/neofs/a.txt",
        ));
        es.push(e(
            Kind::Undo,
            outcome::UNDO_AVAILABLE,
            8,
            seq,
            4,
            "/neofs/a.txt",
        ));
    }
    let mut t = Trail::of_turn(&es, 8);
    assert_eq!(t.beads.len(), crate::workfield::MAX_STEPS);
    for _ in 0..10 {
        t.back();
        assert!(!t.plan().contains(&26));
    }
    assert_eq!(t.plan(), vec![25, 24, 23, 22, 21, 20]);
}

/// Jarvis's input: `drag_to(usize::MAX, usize::MAX)` on a two-bead trail.
#[test]
fn a_drag_at_the_far_end_does_not_overflow() {
    let es = vec![
        e(Kind::Action, outcome::ACTION_DONE, 4, 11, 3, "/neofs/a.txt"),
        e(
            Kind::Undo,
            outcome::UNDO_AVAILABLE,
            4,
            11,
            4,
            "/neofs/a.txt",
        ),
        e(Kind::Action, outcome::ACTION_DONE, 4, 12, 3, "/neofs/b.txt"),
        e(
            Kind::Undo,
            outcome::UNDO_AVAILABLE,
            4,
            12,
            4,
            "/neofs/b.txt",
        ),
    ];
    let mut t = Trail::of_turn(&es, 4);
    t.drag_to(usize::MAX, usize::MAX);
    assert!(t.at_now());
    t.drag_to(0, usize::MAX);
    assert_eq!(t.point, 0);
    t.drag_to(usize::MAX / 2, usize::MAX);
    assert_eq!(t.point, 1);
}

/// Jarvis's sequence: turn 4 shown with marks, then marks for turn 5 set.
/// The shown trail is damaged, and repainting only that matches a full
/// paint of the trail without marks.
#[test]
fn replacing_the_shown_marks_repaints_the_trail() {
    let mut scene = scene_with_turn4();
    let plain = paint(&scene);
    let t = Trail::of_turn(&entries(), 4);
    scene.set_trail_marks(4, Some(t.marks()));
    scene.take_workfield_damage();
    let mut buf = paint(&scene);
    scene.set_trail_marks(5, Some(t.marks()));
    for r in scene.take_workfield_damage() {
        scene.paint_rect(&mut buf, 1920, true, r);
    }
    assert!(buf == plain);
}
