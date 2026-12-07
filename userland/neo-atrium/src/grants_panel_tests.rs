// SPDX-License-Identifier: MPL-2.0
//! KATs for *What Arthur holds* (OT-127 I1a). The 1080p geometry is derived
//! by hand from the module's constants:
//! - panel = (SPINE_W + 12, BAR_H + 12) = (96, 48), 480 wide,
//!   1080 − 48 − 12 = 1020 tall;
//! - list = (96 + 24 − 12, 48 + 100) = (108, 148), 480 − 24 = 456 wide,
//!   1020 − 100 − 44 = 876 tall;
//! - a heading is 36 tall, a row or an empty line 56, the "and N more" line 28.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use arthur_view_core::{Entry, Kind, Scope as ViewScope, VaultState, outcome};

use crate::contrast::ratio;
use crate::grants_panel::{
    Geometry, Row, RowKey, RowRef, Scope, Section, Slot, Vault, View, lines, paint, paint_ground,
    revoke_target, rights_words, step,
};
use crate::layout::Rect;
use crate::material::Mode as Material;
use crate::scene::{LABEL_PRIMARY, LABEL_SECONDARY};

const W: usize = 1920;
const H: usize = 1080;
const SCREEN: Rect = Rect::new(0, 0, W, H);

/// A deterministic room: a colour ramp with window-like blocks.
fn room() -> Vec<u32> {
    let mut px = vec![0u32; W * H];
    for y in 0..H {
        for x in 0..W {
            let r = (x * 255 / W) as u32;
            let g = (y * 255 / H) as u32;
            let b = if (x / 160 + y / 120) % 2 == 0 {
                0x60
            } else {
                0x20
            };
            px[y * W + x] = (r << 16) | (g << 8) | b;
        }
    }
    px
}

const NOTES: Row<'static> = Row {
    object: "notes.txt",
    rights: "read",
    scope: Scope::ThisRequest,
    context: "turn 3 \u{b7} read my notes",
    cut: false,
    failed: false,
};
const BOOK: Row<'static> = Row {
    object: "book-draft.txt",
    rights: "read and change",
    scope: Scope::Whenever,
    context: "granted in turn 1, 4 December",
    cut: false,
    failed: false,
};

fn geometry() -> Geometry {
    Geometry::new(SCREEN).expect("1080p holds the panel")
}

/// A view with the row at position `selected` selected, by its identity
/// (the key is leaked: the tests' views borrow it).
fn view<'a>(lent: &'a [Row<'a>], whenever: &'a [Row<'a>], selected: Option<usize>) -> View<'a> {
    let mut v = View {
        vault: Vault::NotSetUp,
        lent,
        whenever,
        selected: None,
    };
    v.selected = selected
        .and_then(|i| v.key(i))
        .map(|k| &*alloc::boxed::Box::leak(alloc::boxed::Box::new(k)));
    v
}

/// `n` lends of distinct files, `file0.txt`…
fn many(n: usize) -> Vec<Row<'static>> {
    (0..n)
        .map(|i| Row {
            object: alloc::boxed::Box::leak(alloc::format!("file{i}.txt").into_boxed_str()),
            ..NOTES
        })
        .collect()
}

#[test]
fn the_panel_docks_beside_the_spine_below_the_bar() {
    let g = geometry();
    assert_eq!(g.panel, Rect::new(96, 48, 480, 1020));
    assert_eq!(g.list(), Rect::new(108, 148, 456, 876));
    assert_eq!(g.frame(), Rect::new(91, 43, 490, 1030));
}

#[test]
fn a_screen_too_small_has_no_panel() {
    assert!(Geometry::new(Rect::new(0, 0, 640, 480)).is_some());
    assert!(Geometry::new(Rect::new(0, 0, 560, 480)).is_none());
    assert!(Geometry::new(Rect::new(0, 0, 1920, 360)).is_none());
}

#[test]
fn the_vault_line_says_the_state_only() {
    assert_eq!(Vault::NotSetUp.line(), "Passwords: not set up.");
    assert_eq!(
        Vault::Locked.line(),
        "Passwords: locked. Sign in to unlock."
    );
    assert_eq!(
        Vault::Unlocked { hour: 9, minute: 2 }.line(),
        "Passwords: unlocked at sign-in, 09:02. Super+L locks them."
    );
}

#[test]
fn a_chip_reads_object_rights_and_scope() {
    assert_eq!(NOTES.chip(), "notes.txt \u{b7} read \u{b7} this request");
    assert_eq!(
        BOOK.chip(),
        "book-draft.txt \u{b7} read and change \u{b7} whenever"
    );
    let turn = Row {
        scope: Scope::ThisTurn,
        ..NOTES
    };
    assert_eq!(turn.chip(), "notes.txt \u{b7} read \u{b7} this turn");
}

fn entry(kind: Kind, outcome: u8, rights: u16, scope: ViewScope) -> Entry {
    Entry {
        kind,
        outcome,
        turn: 3,
        log_seq: 17,
        time_s: 1_796_356_800,
        action: 1,
        rights,
        scope,
        path: String::from("/neofs/todo.txt"),
        intent: String::from("read /neofs/todo.txt"),
    }
}

/// Seat L's AVM2 worked example (a standing read grant on /neofs/todo.txt)
/// becomes a `whenever` row; a revoked one is cut; a live write lend reads
/// "read and change · this turn"; actions, undo entries and scope-less
/// entries are no rows.
#[test]
fn view_model_entries_become_rows() {
    let standing = entry(Kind::Grant, outcome::GRANT_ACTIVE, 1, ViewScope::Standing);
    let row = Row::from_entry(&standing, "granted in turn 3").unwrap();
    assert_eq!(row.chip(), "/neofs/todo.txt \u{b7} read \u{b7} whenever");
    assert!(!row.cut);
    let revoked = entry(Kind::Grant, outcome::GRANT_REVOKED, 1, ViewScope::Standing);
    assert!(Row::from_entry(&revoked, "").unwrap().cut);
    let lend = entry(
        Kind::Grant,
        outcome::GRANT_ACTIVE,
        0b11,
        ViewScope::ThisTurn,
    );
    assert_eq!(
        Row::from_entry(&lend, "").unwrap().chip(),
        "/neofs/todo.txt \u{b7} read and change \u{b7} this turn"
    );
    assert!(Row::from_entry(&entry(Kind::Action, 0, 1, ViewScope::ThisRequest), "").is_none());
    assert!(Row::from_entry(&entry(Kind::Undo, 0, 0, ViewScope::None), "").is_none());
    assert!(Row::from_entry(&entry(Kind::Grant, 0, 1, ViewScope::None), "").is_none());
    assert_eq!(rights_words(1 << 3), "list");
    assert_eq!(rights_words(0), "use");
}

#[test]
fn the_vault_state_becomes_its_line() {
    let local = |s: u64| (((s / 3600) % 24) as u8, ((s / 60) % 60) as u8);
    assert_eq!(
        Vault::from_state(VaultState::NotSetUp, local),
        Vault::NotSetUp
    );
    assert_eq!(Vault::from_state(VaultState::Locked, local), Vault::Locked);
    // 1796356800 is 04:00:00 UTC (Seat L's worked example); +12 min.
    assert_eq!(
        Vault::from_state(
            VaultState::Unlocked {
                since_s: 1_796_357_520
            },
            local
        )
        .line(),
        "Passwords: unlocked at sign-in, 04:12. Super+L locks them."
    );
}

#[test]
fn the_list_lays_out_headings_rows_and_empty_lines() {
    let g = geometry();
    let lent = [NOTES];
    let whenever = [BOOK];
    assert_eq!(
        g.slots(&view(&lent, &whenever, None)),
        vec![
            (Slot::Head(Section::Lent), Rect::new(108, 148, 456, 36)),
            (Slot::Row(0), Rect::new(108, 184, 456, 56)),
            (Slot::Head(Section::Whenever), Rect::new(108, 240, 456, 36)),
            (Slot::Row(1), Rect::new(108, 276, 456, 56)),
        ]
    );
    assert_eq!(
        g.slots(&view(&[], &whenever, None)),
        vec![
            (Slot::Head(Section::Lent), Rect::new(108, 148, 456, 36)),
            (Slot::Empty(Section::Lent), Rect::new(108, 184, 456, 56)),
            (Slot::Head(Section::Whenever), Rect::new(108, 240, 456, 36)),
            (Slot::Row(0), Rect::new(108, 276, 456, 56)),
        ]
    );
}

/// 20 lends, nothing standing. From the top, the heading and 14 rows fit
/// with room for the "more" line (36 + 14·56 + 28 = 848 ≤ 876; a 15th row
/// would need 36 + 15·56 + 28 = 904). Selecting the last row starts the list
/// at row 5: 15 rows fit (15·56 = 840; the next heading would need
/// 840 + 36 + 28 = 904), so rows 5..=19 show and 5 are left out.
#[test]
fn rows_that_dont_fit_are_counted_and_the_selection_stays_shown() {
    let g = geometry();
    let lent = many(20);
    let top = g.slots(&view(&lent, &[], None));
    assert_eq!(top.len(), 16);
    assert_eq!(top[0].0, Slot::Head(Section::Lent));
    assert_eq!(top[14].0, Slot::Row(13));
    assert_eq!(
        top[15],
        (Slot::More(6), Rect::new(108, 148 + 36 + 14 * 56, 456, 28))
    );

    let last = g.slots(&view(&lent, &[], Some(19)));
    let rows: Vec<usize> = last
        .iter()
        .filter_map(|(s, _)| match s {
            Slot::Row(i) => Some(*i),
            _ => None,
        })
        .collect();
    assert_eq!(rows, (5..20).collect::<Vec<_>>());
    assert_eq!(last.first().unwrap().1.y, 148);
    assert_eq!(last.last().unwrap().0, Slot::More(5));
}

#[test]
fn a_click_lands_on_a_row_and_never_on_a_heading() {
    let g = geometry();
    let lent = [NOTES];
    let whenever = [BOOK];
    let v = view(&lent, &whenever, None);
    assert_eq!(g.hit(&v, 300, 160), None);
    assert_eq!(g.hit(&v, 300, 200), Some(0));
    assert_eq!(g.hit(&v, 300, 250), None);
    assert_eq!(g.hit(&v, 300, 300), Some(1));
    assert_eq!(g.hit(&v, 300, 400), None);
    assert_eq!(g.hit(&v, 60, 200), None);
}

#[test]
fn the_keys_move_the_selection_within_the_rows() {
    let lent = [NOTES];
    let whenever = [BOOK];
    let at = |sel: Option<usize>, down: bool| {
        let v = view(&lent, &whenever, sel);
        let k = step(&v, down)?;
        (0..v.len()).find(|&i| v.key(i).as_ref() == Some(&k))
    };
    assert_eq!(at(None, true), Some(0));
    assert_eq!(at(None, false), Some(0));
    assert_eq!(at(Some(0), true), Some(1));
    assert_eq!(at(Some(1), true), Some(1));
    assert_eq!(at(Some(1), false), Some(0));
    assert_eq!(at(Some(0), false), Some(0));
    assert_eq!(step(&view(&[], &[], None), true), None);
}

#[test]
fn delete_names_the_selected_row_unless_it_is_cut() {
    let lent = [NOTES];
    let cut = Row { cut: true, ..BOOK };
    assert_eq!(revoke_target(&view(&lent, &[BOOK], None)), None);
    assert_eq!(
        revoke_target(&view(&lent, &[BOOK], Some(0))),
        Some(RowRef {
            section: Section::Lent,
            index: 0
        })
    );
    assert_eq!(
        revoke_target(&view(&lent, &[BOOK], Some(1))),
        Some(RowRef {
            section: Section::Whenever,
            index: 0
        })
    );
    assert_eq!(revoke_target(&view(&lent, &[cut], Some(1))), None);
    assert_eq!(revoke_target(&view(&lent, &[BOOK], Some(2))), None);
}

fn painted(v: &View<'_>, clips: &[Rect]) -> Vec<u32> {
    let room = room();
    let mut dst = room.clone();
    let g = geometry();
    for &c in clips {
        paint(&mut dst, W, SCREEN, &room, W, v, &g, c);
    }
    dst
}

#[test]
fn outside_its_frame_the_room_is_untouched() {
    let lent = [NOTES];
    let whenever = [BOOK];
    let v = view(&lent, &whenever, Some(0));
    let out = painted(&v, &[SCREEN]);
    let room = room();
    let frame = geometry().frame();
    for y in 0..H {
        for x in 0..W {
            if !frame.contains(x, y) {
                assert_eq!(out[y * W + x], room[y * W + x], "({x},{y})");
            }
        }
    }
    let inside = (frame.y..frame.bottom())
        .flat_map(|y| (frame.x..frame.right()).map(move |x| (x, y)))
        .filter(|&(x, y)| out[y * W + x] != room[y * W + x])
        .count();
    assert!(inside > 400_000, "the panel drew only {inside} pixels");
}

#[test]
fn a_damage_repaint_matches_a_full_paint() {
    let lent = [NOTES];
    let whenever = [BOOK, Row { cut: true, ..BOOK }];
    let v = view(&lent, &whenever, Some(1));
    let full = painted(&v, &[SCREEN]);
    let tiles: Vec<Rect> = (0..4)
        .flat_map(|j| (0..4).map(move |i| Rect::new(i * 480, j * 270, 480, 270)))
        .collect();
    let pieces = painted(&v, &tiles);
    assert!(full == pieces, "a tiled repaint differs from a full paint");
    let odd = painted(
        &v,
        &[Rect::new(0, 0, 200, H), Rect::new(200, 0, W - 200, H)],
    );
    assert!(full == odd, "a split at x=200 (inside the panel) differs");
}

/// The mark before a row: a filled dot for a lend, a ring for a standing
/// grant, none for a cut row. Row 0's mark box is (118, 197), 10 × 10.
#[test]
fn the_mark_says_lent_kept_or_nothing() {
    let blue = |c: u32| (c & 0xFF) as i32 - ((c >> 16) & 0xFF) as i32;
    let at = |v: &View<'_>, x: usize, y: usize| painted(v, &[SCREEN])[y * W + x];
    let lent = [NOTES];
    let dot_centre = at(&view(&lent, &[], None), 123, 202);
    let kept = [BOOK];
    let ring_centre = at(&view(&[], &kept, None), 123, 202 + 92);
    let ring_edge = at(&view(&[], &kept, None), 118, 202 + 92);
    let cut = [Row { cut: true, ..NOTES }];
    let none = at(&view(&cut, &[], None), 123, 202);
    assert!(blue(dot_centre) > 120, "the lend's dot: {dot_centre:06x}");
    assert!(
        blue(ring_edge) > blue(ring_centre) + 40,
        "the ring is hollow"
    );
    assert!(blue(none) < blue(dot_centre) - 80, "a cut row has no mark");
}

#[test]
fn the_selected_row_is_lit() {
    let lent = [NOTES];
    let whenever = [BOOK];
    // A point on row 1's light, clear of its text and mark.
    let (x, y) = (520, 300);
    let lit = painted(&view(&lent, &whenever, Some(1)), &[SCREEN])[y * W + x];
    let unlit = painted(&view(&lent, &whenever, None), &[SCREEN])[y * W + x];
    assert_ne!(lit, unlit);
    assert!(
        (lit & 0xFF) > (unlit & 0xFF),
        "lit {lit:06x} unlit {unlit:06x}"
    );
}

/// `NEO_ATRIUM_GRANTS_PREVIEW=out.ppm cargo test -p neo-atrium --lib --
/// --ignored grants_preview`: the 1080p desktop with *What Arthur holds*
/// open (one lend selected, one standing grant, one cut), as a PPM. A host
/// look for J.c.; the WM rung's scenario capture will be the proof.
#[test]
#[ignore = "host preview: writes a PPM only when NEO_ATRIUM_GRANTS_PREVIEW is set"]
fn grants_preview() {
    extern crate std;
    let Ok(path) = std::env::var("NEO_ATRIUM_GRANTS_PREVIEW") else {
        return;
    };
    let scene = crate::BaseScene::new(W, H, 640, 400, crate::Mode::Glass).unwrap();
    let (room, _) = crate::tests::render_scene(&scene, true);
    let lent = [NOTES];
    let whenever = [
        BOOK,
        Row {
            object: "photos/",
            rights: "read",
            scope: Scope::Whenever,
            context: "granted in turn 2, 4 December",
            cut: true,
            failed: false,
        },
    ];
    let v = view(&lent, &whenever, Some(0));
    let mut dst = room.clone();
    paint(&mut dst, W, SCREEN, &room, W, &v, &geometry(), SCREEN);
    crate::tests::write_ppm(&path, &dst, W, H);
}

/// Atlas's input: `lent = [A, B]` with B selected; the holdings change to
/// `[A, C]`. Delete must not name C: B has left the list, so nothing is
/// selected and Delete names nothing. If B is still there but moved, the
/// selection follows it.
#[test]
fn a_selection_follows_its_row_and_never_lands_on_another() {
    let a = Row {
        object: "a.txt",
        ..NOTES
    };
    let b = Row {
        object: "b.txt",
        ..NOTES
    };
    let c = Row {
        object: "c.txt",
        ..NOTES
    };
    let before = [a, b];
    let picked = view(&before, &[], Some(1)).selected.unwrap();
    assert_eq!(picked.object, "b.txt");
    let after = [a, c];
    let changed = View {
        vault: Vault::NotSetUp,
        lent: &after,
        whenever: &[],
        selected: Some(picked),
    };
    assert_eq!(changed.selected_index(), None);
    assert_eq!(revoke_target(&changed), None, "C must never be named");
    let moved = [b, a];
    let follows = View {
        lent: &moved,
        ..changed
    };
    assert_eq!(follows.selected_index(), Some(0));
    assert_eq!(
        revoke_target(&follows),
        Some(RowRef {
            section: Section::Lent,
            index: 0
        })
    );
    // The same object standing rather than lent is a different row.
    let standing = [Row {
        scope: Scope::Whenever,
        ..b
    }];
    let other = View {
        lent: &[],
        whenever: &standing,
        ..changed
    };
    assert_eq!(revoke_target(&other), None);
}

/// A selection that is no longer in the list can't overflow a step: the
/// next row comes from the current list (Atlas's `usize::MAX` case can't be
/// expressed any more; this is its analogue).
#[test]
fn a_step_from_a_vanished_selection_starts_at_the_top() {
    let gone = RowKey {
        section: Section::Lent,
        object: alloc::string::String::from("gone.txt"),
        rights: alloc::string::String::from("read"),
        scope: Scope::ThisRequest,
    };
    let lent = [NOTES];
    let v = View {
        vault: Vault::NotSetUp,
        lent: &lent,
        whenever: &[BOOK],
        selected: Some(&gone),
    };
    assert_eq!(step(&v, true), v.key(0));
    assert_eq!(step(&v, false), v.key(0));
}

fn transition(old: &View<'_>, new: &View<'_>) {
    let room = room();
    let g = geometry();
    let mut dst = room.clone();
    paint(&mut dst, W, SCREEN, &room, W, old, &g, SCREEN);
    for r in g.damage(old, new) {
        paint(&mut dst, W, SCREEN, &room, W, new, &g, r);
    }
    let mut full = room.clone();
    paint(&mut full, W, SCREEN, &room, W, new, &g, SCREEN);
    assert!(dst == full, "the damage repaint differs from a full paint");
}

/// Atlas's sequence: row 0 selected, then row 1. The damage is both rows'
/// rectangles, and repainting only those matches a full paint.
#[test]
fn a_selection_change_repaint_matches_a_full_paint() {
    let lent = [NOTES];
    let whenever = [BOOK];
    let (old, new) = (
        view(&lent, &whenever, Some(0)),
        view(&lent, &whenever, Some(1)),
    );
    let g = geometry();
    assert_eq!(
        g.damage(&old, &new),
        vec![Rect::new(108, 184, 456, 56), Rect::new(108, 276, 456, 56)]
    );
    transition(&old, &new);
    transition(&new, &view(&lent, &whenever, None));
}

/// The list changing (a row gone, a row cut, rows past the fold) repaints the
/// whole list, and that matches a full paint.
#[test]
fn a_list_change_repaint_matches_a_full_paint() {
    let two = [NOTES, BOOK];
    let one = [NOTES];
    transition(&view(&two, &[], Some(1)), &view(&one, &[], None));
    let cut = [Row { cut: true, ..NOTES }];
    let g = geometry();
    assert_eq!(
        g.damage(&view(&one, &[], None), &view(&cut, &[], None)),
        vec![g.list()]
    );
    transition(&view(&one, &[], None), &view(&cut, &[], None));
    let rows = many(20);
    transition(&view(&rows, &[], Some(0)), &view(&rows, &[], Some(19)));
    let locked = View {
        vault: Vault::Locked,
        ..view(&one, &[], None)
    };
    transition(&view(&one, &[], None), &locked);
}

#[test]
fn geometry_refuses_what_would_overflow() {
    assert!(Geometry::new(Rect::new(usize::MAX - 100, 0, 1920, 1080)).is_none());
    assert!(Geometry::new(Rect::new(0, usize::MAX - 500, 1920, 1080)).is_none());
}

fn painted_in(v: &View<'_>, g: &Geometry, room: &[u32], clips: &[Rect]) -> Vec<u32> {
    let mut dst = room.to_vec();
    for &c in clips {
        paint(&mut dst, W, SCREEN, room, W, v, g, c);
    }
    dst
}

fn rt_geometry() -> Geometry {
    geometry().with_mode(Material::ReduceTransparency)
}

/// Reduce Transparency: wholly inside the panel, the pixels are the same
/// over a white room and the busy one; in Glass they are not (the
/// discriminator). Outside the frame the room is still untouched.
#[test]
fn reduce_transparency_panel_ignores_the_room() {
    let lent = [NOTES];
    let whenever = [BOOK, Row { cut: true, ..BOOK }];
    let v = view(&lent, &whenever, Some(1));
    let white = vec![0x00FF_FFFF; W * H];
    let busy = room();
    let g = rt_geometry();
    let (a, b) = (
        painted_in(&v, &g, &white, &[SCREEN]),
        painted_in(&v, &g, &busy, &[SCREEN]),
    );
    let p = g.panel;
    let inner = Rect::new(p.x + 20, p.y + 20, p.w - 40, p.h - 40);
    for y in inner.y..inner.bottom() {
        for x in inner.x..inner.right() {
            let k = y * W + x;
            assert_eq!(a[k], b[k], "({x},{y}) shows the room");
        }
    }
    let frame = g.frame();
    for y in (0..H).step_by(7) {
        for x in (0..W).step_by(7) {
            if !frame.contains(x, y) {
                assert_eq!(b[y * W + x], busy[y * W + x], "({x},{y})");
            }
        }
    }
    let gg = geometry();
    let (a, b) = (
        painted_in(&v, &gg, &white, &[SCREEN]),
        painted_in(&v, &gg, &busy, &[SCREEN]),
    );
    let k = 700 * W + 300;
    assert_ne!(a[k], b[k], "glass should carry the room");
}

/// In Reduce Transparency every word sits on the panel or on the selected
/// row's light. Each ground is sampled where no word or mark falls, and
/// both text colours (a selected row carries both) clear 4.5:1 on each.
#[test]
fn reduce_transparency_text_contrast() {
    let lent = [NOTES];
    let whenever = [BOOK];
    let g = rt_geometry();
    // (520, 300) is on row 1's light, clear of its text and mark.
    let (x, y) = (520, 300);
    let lit = painted_in(&view(&lent, &whenever, Some(1)), &g, &room(), &[SCREEN])[y * W + x];
    let plain = painted_in(&view(&lent, &whenever, None), &g, &room(), &[SCREEN])[y * W + x];
    assert_ne!(lit, plain, "grounds not sampled");
    for (name, ground) in [("panel", plain), ("lit row", lit)] {
        for ink in [LABEL_PRIMARY, LABEL_SECONDARY] {
            let r = ratio(ink, ground);
            assert!(r >= 4.5, "{ink:06x} on {name} {ground:06x}: {r:.2}:1");
        }
    }
}

fn rt_transition(old: &View<'_>, new: &View<'_>) {
    let busy = room();
    let g = rt_geometry();
    let mut dst = painted_in(old, &g, &busy, &[SCREEN]);
    for r in g.damage(old, new) {
        paint(&mut dst, W, SCREEN, &busy, W, new, &g, r);
    }
    assert!(
        dst == painted_in(new, &g, &busy, &[SCREEN]),
        "the damage repaint differs from a full paint"
    );
}

#[test]
fn reduce_transparency_damage_repaint_equals_a_full_paint() {
    let lent = [NOTES];
    let whenever = [BOOK, Row { cut: true, ..BOOK }];
    let v = view(&lent, &whenever, Some(1));
    let g = rt_geometry();
    let busy = room();
    let full = painted_in(&v, &g, &busy, &[SCREEN]);
    let tiles: Vec<Rect> = (0..4)
        .flat_map(|j| (0..4).map(move |i| Rect::new(i * 480, j * 270, 480, 270)))
        .collect();
    assert!(full == painted_in(&v, &g, &busy, &tiles), "tiled differs");
    rt_transition(&view(&lent, &whenever, Some(0)), &v);
    let one = [NOTES];
    let cut = [Row { cut: true, ..NOTES }];
    rt_transition(&view(&one, &[], None), &view(&cut, &[], None));
}

/// Every line of words, in both materials, over a white, a black and the
/// busy room: with and without a selection, a cut row, empty sections, rows
/// past the fold, and a locked vault. The ground under the line's whole ink
/// box (the panel with its light, marks and hairlines, without the words)
/// is at least 4.5:1 from the line's colour at every pixel.
#[test]
fn every_text_pixel_background_meets_4_5_to_1() {
    let rooms: [(&str, Vec<u32>); 3] = [
        ("white", vec![0x00FF_FFFF; W * H]),
        ("black", vec![0; W * H]),
        ("busy", room()),
    ];
    let lent = [NOTES];
    let whenever = [BOOK, Row { cut: true, ..BOOK }];
    let rows = many(20);
    let failed = [Row {
        failed: true,
        ..BOOK
    }];
    let views = [
        ("unselected", view(&lent, &whenever, None)),
        ("lend selected", view(&lent, &whenever, Some(0))),
        ("grant selected", view(&lent, &whenever, Some(1))),
        ("cut selected", view(&lent, &whenever, Some(2))),
        ("failed selected", view(&lent, &failed, Some(1))),
        ("empty", view(&[], &[], None)),
        ("past the fold", view(&rows, &[], Some(19))),
        (
            "locked",
            View {
                vault: Vault::Locked,
                ..view(&lent, &[], Some(0))
            },
        ),
    ];
    for (room_name, room) in &rooms {
        for (name, v) in &views {
            for mode in [Material::Glass, Material::ReduceTransparency] {
                let g = geometry().with_mode(mode);
                let mut ground = vec![0u32; W * H];
                paint_ground(&mut ground, W, SCREEN, room, W, v, &g, SCREEN);
                for l in lines(v, &g) {
                    let b = l.ink_box().intersect(&g.panel);
                    assert!(!b.is_empty(), "{name}: `{}` has no box", l.text);
                    let mut worst = f64::INFINITY;
                    for y in b.y..b.bottom() {
                        for x in b.x..b.right() {
                            worst = worst.min(ratio(l.color, ground[y * W + x]));
                        }
                    }
                    assert!(
                        worst >= 4.5,
                        "{room_name} room, {name}, {mode:?}: `{}` at {worst:.2}:1",
                        l.text
                    );
                }
            }
        }
    }
}

/// `paint` is `paint_ground` with `lines` drawn over it: every ink pixel
/// falls in some line's box (the KAT above checks the right list).
#[test]
fn the_lines_are_what_paint_draws() {
    let lent = [NOTES];
    let whenever = [BOOK, Row { cut: true, ..BOOK }];
    let v = view(&lent, &whenever, Some(1));
    let g = geometry();
    let busy = room();
    let mut ground = busy.clone();
    paint_ground(&mut ground, W, SCREEN, &busy, W, &v, &g, SCREEN);
    let full = painted(&v, &[SCREEN]);
    let ls = lines(&v, &g);
    assert!(ls.len() >= 8, "{} lines", ls.len());
    for y in 0..H {
        for x in 0..W {
            let k = y * W + x;
            if full[k] != ground[k] {
                assert!(
                    ls.iter().any(|l| l.ink_box().contains(x, y)),
                    "({x},{y}) is ink outside every line's box"
                );
            }
        }
    }
}

/// Backspace revokes (the key decoder has no Delete), so a stray one must
/// never take anything back unseen: with nothing selected (how the view
/// opens) it names no row, and whatever row it names is the selected one,
/// laid out on the panel (never in the "and N more" count) and drawn lit.
#[test]
fn backspace_names_only_a_row_drawn_selected() {
    let g = geometry();
    for n in [0usize, 1, 5, 15, 16, 30] {
        let lent = many(n);
        assert_eq!(revoke_target(&view(&lent, &[BOOK], None)), None, "n={n}");
        for sel in 0..=n {
            let v = view(&lent, &[BOOK], Some(sel));
            let Some(r) = revoke_target(&v) else {
                panic!("n={n} sel={sel}: a selected row is revocable");
            };
            let i = match r.section {
                Section::Lent => r.index,
                Section::Whenever => lent.len() + r.index,
            };
            assert_eq!(Some(i), v.selected_index(), "n={n} sel={sel}");
            assert!(
                g.slots(&v).iter().any(|(s, _)| *s == Slot::Row(i)),
                "n={n} sel={sel}: the named row is on the panel"
            );
        }
    }
    // Drawn lit: the last of 30 (scrolled into view) differs from the same
    // list with nothing selected, inside its own row.
    let lent = many(30);
    let room = room();
    let (on, off) = (view(&lent, &[], Some(29)), view(&lent, &[], None));
    let row = g
        .slots(&on)
        .into_iter()
        .find_map(|(s, r)| (s == Slot::Row(29)).then_some(r))
        .expect("laid out");
    let mut a = vec![0u32; W * H];
    let mut b = vec![0u32; W * H];
    paint(&mut a, W, SCREEN, &room, W, &on, &g, SCREEN);
    paint(&mut b, W, SCREEN, &room, W, &off, &g, SCREEN);
    let lit = (row.y..row.bottom())
        .flat_map(|y| (row.x..row.right()).map(move |x| y * W + x))
        .filter(|&k| a[k] != b[k])
        .count();
    assert!(
        lit > row.w * row.h / 2,
        "the selected row is drawn lit ({lit})"
    );
}

/// A revoke that failed (Seat L's `RevokeResult::Failed`) keeps its row, and
/// the second line says so, in place of the context, never beside it.
#[test]
fn a_failed_revoke_keeps_the_row_and_says_so() {
    use crate::grants_panel::NOT_TAKEN_BACK;
    let failed = [Row {
        failed: true,
        ..BOOK
    }];
    let v = view(&[], &failed, Some(0));
    let ls = lines(&v, &geometry());
    assert!(ls.iter().any(|l| l.text == NOT_TAKEN_BACK));
    assert!(!ls.iter().any(|l| l.text == BOOK.context));
    assert!(ls.iter().any(|l| l.text == BOOK.chip()));
    // Still selectable and revocable: a failed revoke is tried again.
    assert!(revoke_target(&v).is_some());
    let ok = [BOOK];
    let plain = lines(&view(&[], &ok, Some(0)), &geometry());
    assert!(!plain.iter().any(|l| l.text == NOT_TAKEN_BACK));
}
