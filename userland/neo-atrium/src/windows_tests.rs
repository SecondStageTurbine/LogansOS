// SPDX-License-Identifier: MPL-2.0
//! A1b's window-set KATs (`docs/THINK-2026-12-06-a1b-n-windows.md` §7, items
//! 1-4, 6 and 7). Every expected rect is worked out by hand from the layout
//! constants (PAD 8, TITLE_H 34, GLOW 14), never taken from the code under
//! test.
//!
//! The work area is a 1920 x 1080 screen's: x 84.., y 36.., 1836 x 1044.
//! A 640 x 400 client has a 656 x 442 frame. The cascade's range is x
//! 98..=1250, y 50..=624, so the first window opens centred at (674, 337)
//! and the second at (706, 369):
//!
//! | | frame | client | frame and light |
//! |---|---|---|---|
//! | A | (674, 337, 656, 442) | (682, 371, 640, 400) | (660, 323, 684, 470) |
//! | B | (706, 369, 656, 442) | (714, 403, 640, 400) | (692, 355, 684, 470) |
//!
//! **Mutations** (each made by hand in `windows.rs`, one at a time, with
//! `cargo test -p neo-atrium windows`; each fails exactly the KATs named,
//! as run at the commit that added this table):
//!
//! | # | Change in `windows.rs` | Fails |
//! |---|---|---|
//! | M1 | `get`: drop `.filter(\|w\| w.id.generation == id.generation)` | `removal_ends_every_reference_to_that_generation`, `a_dead_generations_commit_presents_nothing` |
//! | M2 | `uncovered`: `region.subtract(&client_rect(&above.frame))` becomes `region.subtract(&above.frame)` | `uncovered_takes_away_the_client_rects_above`, `a_commit_repaints_only_what_shows`, `two_clients_above_fragment_what_shows` |
//! | M3 | `live`: drop the `if self.frozen { return Err(Refused::Frozen); }` | `a_frozen_set_changes_nothing_but_an_ended_client` |
//! | M4 | `minimise`: compute `had_focus` after `set_state(.., Minimised)` | `minimise_and_restore` |
//! | M5 | `frame_size`: `client_w.wrapping_add(2 * PAD)` in place of `checked_add` | `a_size_that_cannot_be_framed_has_no_room` |
//! | M6 | `blur.rs`: `BLUR_MARGIN` = `3 * BLUR_RADIUS - 1` | `the_screen_frost_equals_the_per_frame_blur_everywhere` |
//! | M7 | `plan`: `if focused == Some(w.id)` becomes `if true` (every window lit) | `composing_the_plan_equals_composing_everything`, `the_plan_starts_at_the_covering_client` |
//! | M8 | `plan`: the occlusion skip keeps the windows below (`Some(s) if pos < s => continue` dropped) | `the_plan_starts_at_the_covering_client` (only: the extra layers are covered, so the pixels stay right; the skip saves work, it doesn't make the pixels) |
//! | M9 | `plan`: `let r = r.intersect(&screen);` dropped | `the_plan_stays_on_the_screen` |
//! | M10 | `commit_damage`: `.filter(\|_\| !self.frozen)` dropped | `a_frozen_set_presents_no_commit` |

extern crate std;

use alloc::vec::Vec;

use super::*;

const A: Id = Id {
    client: 0,
    generation: 0,
};
const B: Id = Id {
    client: 4,
    generation: 0,
};

const A_FRAME: Rect = Rect::new(674, 337, 656, 442);
const A_LIGHT: Rect = Rect::new(660, 323, 684, 470);
const B_FRAME: Rect = Rect::new(706, 369, 656, 442);
const B_LIGHT: Rect = Rect::new(692, 355, 684, 470);

fn area() -> Rect {
    Rect::new(84, 36, 1836, 1044)
}

/// A opened, then B on top of it.
fn two() -> Windows {
    let mut w = Windows::new(area());
    w.open(A, 640, 400).unwrap();
    w.open(B, 640, 400).unwrap();
    w
}

fn order(w: &Windows) -> Vec<usize> {
    w.order().map(|w| w.id.client).collect()
}

#[test]
fn the_frame_geometry_by_hand() {
    assert_eq!(frame_size(640, 400), Some((656, 442)));
    assert_eq!(client_rect(&A_FRAME), Rect::new(682, 371, 640, 400));
    assert_eq!(title_band(&A_FRAME), Rect::new(674, 337, 656, 34));
    assert_eq!(glow_rect(&A_FRAME), A_LIGHT);
}

#[test]
fn open_cascades_and_focuses_the_new_window() {
    let mut w = Windows::new(area());
    let d = w.open(A, 640, 400).unwrap();
    assert_eq!(d.rects(), [A_LIGHT]);
    assert_eq!(w.get(A).unwrap().frame, A_FRAME);
    assert_eq!(w.focused(), Some(A));
    let d = w.open(B, 640, 400).unwrap();
    // B's frame and light, then A's light (the focus left it).
    assert_eq!(d.rects(), [B_LIGHT, A_LIGHT]);
    assert_eq!(w.get(B).unwrap().frame, B_FRAME);
    assert_eq!(w.focused(), Some(B));
    assert_eq!(order(&w), [0, 4]);
    // One window per client; no client past the table.
    assert_eq!(w.open(B, 640, 400), Err(Refused::Taken));
    assert_eq!(
        w.open(
            Id {
                client: MAX,
                generation: 0
            },
            640,
            400
        ),
        Err(Refused::Taken)
    );
}

#[test]
fn the_cascade_wraps_to_the_top_left_and_refuses_what_cant_fit() {
    // An 800 x 600 area: x range 14..=130, y range 14..=144.
    let mut w = Windows::new(Rect::new(0, 0, 800, 600));
    for (client, at) in [(0, (72, 79)), (1, (104, 111)), (2, (14, 14)), (3, (46, 46))] {
        w.open(
            Id {
                client,
                generation: 0,
            },
            640,
            400,
        )
        .unwrap();
        let f = w
            .get(Id {
                client,
                generation: 0,
            })
            .unwrap()
            .frame;
        assert_eq!((f.x, f.y), at, "client {client}");
    }
    let mut small = Windows::new(Rect::new(0, 0, 600, 400));
    assert_eq!(small.open(A, 640, 400), Err(Refused::NoRoom));
    assert!(small.focused().is_none());
}

#[test]
fn raise_focuses_and_damages_both_lights() {
    let mut w = two();
    let d = w.raise(A).unwrap();
    assert_eq!(d.rects(), [A_LIGHT, B_LIGHT]);
    assert_eq!(w.focused(), Some(A));
    assert_eq!(order(&w), [4, 0]);
    // Already on top: nothing.
    assert!(w.raise(A).unwrap().rects().is_empty());
    assert_eq!(
        w.raise(Id {
            client: 2,
            generation: 0
        }),
        Err(Refused::Unknown)
    );
}

#[test]
fn minimise_and_restore() {
    let mut w = two();
    // B had the focus: its light (taken before), then A's, which gains it.
    let d = w.minimise(B).unwrap();
    assert_eq!(d.rects(), [B_LIGHT, A_LIGHT]);
    assert_eq!(w.focused(), Some(A));
    assert_eq!(w.get(B).unwrap().state, State::Minimised);
    assert_eq!(w.minimise(B), Err(Refused::State));
    assert_eq!(w.raise(B), Err(Refused::State));
    // Its place in the order is kept; it isn't hit and presents nothing.
    assert_eq!(order(&w), [0, 4]);
    assert_eq!(w.hit(1340, 500), None);
    assert!(w.commit_damage(B, Rect::new(0, 0, 640, 400)).is_empty());
    // Minimising an unfocused window damages only its own light.
    let mut w2 = two();
    assert_eq!(w2.minimise(A).unwrap().rects(), [A_LIGHT]);
    // Restore: on top and focused.
    let d = w.restore(B).unwrap();
    assert_eq!(d.rects(), [B_LIGHT, A_LIGHT]);
    assert_eq!(w.focused(), Some(B));
    assert_eq!(w.restore(B), Err(Refused::State));
}

#[test]
fn hit_finds_the_top_window_and_the_part() {
    let w = two();
    // Only A: its title band, its client.
    assert_eq!(w.hit(700, 340), Some((A, Part::Title)));
    assert_eq!(w.hit(690, 380), Some((A, Part::Client)));
    // Under both: B is on top.
    assert_eq!(w.hit(720, 380), Some((B, Part::Title)));
    assert_eq!(w.hit(710, 500), Some((B, Part::Border)));
    assert_eq!(w.hit(800, 500), Some((B, Part::Client)));
    // Only B (past A's right edge, 1330).
    assert_eq!(w.hit(1340, 500), Some((B, Part::Client)));
    // A's bottom border, below B's client? B's client ends at y 803, A's
    // frame at 779: (676, 775) is A's left border.
    assert_eq!(w.hit(676, 775), Some((A, Part::Border)));
    assert_eq!(w.hit(50, 50), None);
    // A light is not part of the window.
    assert_eq!(w.hit(665, 330), None);
}

#[test]
fn uncovered_takes_away_the_client_rects_above() {
    let w = two();
    // A's frame and light minus B's client (714, 403, 640, 400): the
    // overlap is (714, 403, 630, 390); left are the band above it and the
    // strip to its left.
    let r = w.uncovered(A, A_LIGHT);
    assert_eq!(
        r.rects(),
        [Rect::new(660, 323, 684, 80), Rect::new(660, 403, 54, 390)]
    );
    // Nothing above B.
    assert_eq!(w.uncovered(B, B_LIGHT).rects(), [B_LIGHT]);
    // A frame (not a client) above hides nothing: B's border strip over A.
    let strip = Rect::new(706, 400, 8, 3);
    assert_eq!(w.uncovered(A, strip).rects(), [strip]);
}

#[test]
fn a_commit_repaints_only_what_shows() {
    let w = two();
    // A's whole surface: (682, 371, 640, 400) minus B's client.
    let r = w.commit_damage(A, Rect::new(0, 0, 640, 400));
    assert_eq!(
        r.rects(),
        [Rect::new(682, 371, 640, 32), Rect::new(682, 403, 32, 368)]
    );
    // B's damage moves onto the screen.
    let r = w.commit_damage(B, Rect::new(10, 10, 5, 5));
    assert_eq!(r.rects(), [Rect::new(724, 413, 5, 5)]);
    // Damage past the surface is cut to it.
    let r = w.commit_damage(B, Rect::new(630, 390, 50, 50));
    assert_eq!(r.rects(), [Rect::new(1344, 793, 10, 10)]);
    // A's damage wholly under B: nothing presented.
    assert!(w.commit_damage(A, Rect::new(100, 100, 10, 10)).is_empty());
    // An unknown window: nothing.
    assert!(
        w.commit_damage(
            Id {
                client: 2,
                generation: 0
            },
            Rect::new(0, 0, 1, 1)
        )
        .is_empty()
    );
}

#[test]
fn compose_starts_at_the_highest_window_that_covers_the_rect() {
    let w = two();
    // Inside B's client: start at B (position 1 of the shown, bottom up).
    assert_eq!(w.first_visible(&Rect::new(800, 500, 10, 10)), Some(1));
    // Inside A's client only (B's client starts at x 714): start at A.
    assert_eq!(w.first_visible(&Rect::new(690, 380, 10, 10)), Some(0));
    // Across both clients' edge, or on the desktop: from the base.
    assert_eq!(w.first_visible(&Rect::new(700, 500, 30, 10)), Some(0));
    assert_eq!(w.first_visible(&Rect::new(670, 500, 30, 10)), None);
    assert_eq!(w.first_visible(&Rect::new(100, 100, 5, 5)), None);
}

#[test]
fn a_move_damages_the_old_and_the_new_place_apart() {
    let mut w = two();
    let (d, f) = w.move_to(A, 100, 60).unwrap();
    assert_eq!(f, Rect::new(100, 60, 656, 442));
    assert_eq!(d.rects(), [A_LIGHT, Rect::new(86, 46, 684, 470)]);
    // Kept inside the area with its light.
    assert_eq!(w.move_to(A, 0, 0).unwrap().1, Rect::new(98, 50, 656, 442));
    assert_eq!(
        w.move_to(A, 5000, 5000).unwrap().1,
        Rect::new(1250, 624, 656, 442)
    );
    // To where it is: nothing to repaint.
    assert!(w.move_to(A, 1250, 624).unwrap().0.rects().is_empty());
    // A move doesn't change the order or the focus.
    assert_eq!(w.focused(), Some(B));
    assert_eq!(order(&w), [0, 4]);
}

#[test]
fn super_tab_walks_the_stack_from_the_bottom() {
    let mut w = Windows::new(area());
    assert_eq!(w.next_in_order(), None);
    w.open(A, 640, 400).unwrap();
    assert_eq!(w.next_in_order(), None, "one window: nowhere to go");
    w.open(B, 640, 400).unwrap();
    let c = Id {
        client: 3,
        generation: 0,
    };
    w.open(c, 640, 400).unwrap();
    // A, B, C: Super+Tab raises A, then B, then C, then A again.
    let mut seen = Vec::new();
    for _ in 0..4 {
        let next = w.next_in_order().unwrap();
        w.raise(next).unwrap();
        seen.push(next.client);
    }
    assert_eq!(seen, [0, 4, 3, 0]);
    // A minimised window is skipped.
    w.minimise(B).unwrap();
    assert_eq!(w.next_in_order(), Some(c));
}

#[test]
fn removal_ends_every_reference_to_that_generation() {
    let mut w = two();
    // CP-12: a grab names (4, 0). The client ends while B has the focus.
    let grab = B;
    let d = w.remove(B).unwrap();
    assert_eq!(d.rects(), [B_LIGHT, A_LIGHT]);
    assert!(!w.is_live(grab));
    assert_eq!(w.focused(), Some(A));
    assert_eq!(order(&w), [0]);
    // A new client takes slot 4 at the next generation: the old grab still
    // names nothing, and an operation on it is refused.
    let reused = Id {
        client: 4,
        generation: 1,
    };
    w.open(reused, 640, 400).unwrap();
    assert!(!w.is_live(grab));
    assert!(w.is_live(reused));
    assert_eq!(w.raise(grab), Err(Refused::Unknown));
    assert_eq!(w.remove(grab), Err(Refused::Unknown));
    // Removing a window without the focus damages only its light.
    let mut w2 = two();
    assert_eq!(w2.remove(A).unwrap().rects(), [A_LIGHT]);
    // A minimised window leaves no damage.
    let mut w3 = two();
    w3.minimise(A).unwrap();
    assert!(w3.remove(A).unwrap().rects().is_empty());
}

#[test]
fn a_frozen_set_changes_nothing_but_an_ended_client() {
    let mut w = two();
    w.freeze();
    assert!(w.frozen());
    let c = Id {
        client: 3,
        generation: 0,
    };
    assert_eq!(w.open(c, 640, 400), Err(Refused::Frozen));
    assert_eq!(w.raise(A), Err(Refused::Frozen));
    assert_eq!(w.minimise(B), Err(Refused::Frozen));
    assert_eq!(w.restore(B), Err(Refused::Frozen));
    assert_eq!(w.move_to(B, 100, 100), Err(Refused::Frozen));
    assert_eq!(w.next_in_order(), None);
    assert_eq!(w.focused(), Some(B));
    assert_eq!(order(&w), [0, 4]);
    // An ended client still goes; the focus falls to the next one down.
    w.remove(B).unwrap();
    assert_eq!(w.focused(), Some(A));
    w.thaw();
    assert!(w.raise(A).is_ok());
}

/// §5 item 2: while a trusted view or the lock is up, every window's commit
/// is copied and none is presented; after the thaw the same commit presents
/// again.
#[test]
fn a_frozen_set_presents_no_commit() {
    let mut w = two();
    let whole = Rect::new(0, 0, 640, 400);
    // B on top: its whole client shows. (714, 403, 640, 400) by hand.
    assert_eq!(
        w.commit_damage(B, whole).rects(),
        [Rect::new(714, 403, 640, 400)]
    );
    w.freeze();
    assert!(w.commit_damage(B, whole).rects().is_empty());
    assert!(w.commit_damage(A, whole).rects().is_empty());
    w.thaw();
    assert_eq!(
        w.commit_damage(B, whole).rects(),
        [Rect::new(714, 403, 640, 400)]
    );
}

#[test]
fn the_stack_is_bounded_by_the_client_table() {
    let mut w = Windows::new(area());
    for client in 0..MAX {
        w.open(
            Id {
                client,
                generation: 0,
            },
            320,
            200,
        )
        .unwrap();
    }
    assert_eq!(w.order().count(), MAX);
    // CP-54: every walk is over at most MAX windows.
    assert_eq!(w.shown().count(), MAX);
    assert!(w.hit(10, 10).is_none());
}

#[test]
fn minus_cuts_a_rect_into_up_to_four() {
    let r = Rect::new(0, 0, 10, 10);
    let pieces: Vec<Rect> = minus(&r, &Rect::new(3, 4, 2, 2))
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect();
    assert_eq!(
        pieces,
        [
            Rect::new(0, 0, 10, 4),
            Rect::new(0, 6, 10, 4),
            Rect::new(0, 4, 3, 2),
            Rect::new(5, 4, 5, 2),
        ]
    );
    // Disjoint: the rect itself.
    assert_eq!(minus(&r, &Rect::new(20, 20, 2, 2))[0], r);
    // Wholly covered: nothing left.
    assert!(
        minus(&r, &Rect::new(0, 0, 10, 10))
            .iter()
            .all(Rect::is_empty)
    );
}

#[test]
fn a_region_that_would_overflow_keeps_its_bounding_rect() {
    let big = Rect::new(0, 0, 100, 100);
    let mut region = Region::of(big);
    // Five holes, each inside the full-width band below the last: each
    // splits that band in four, so 1 + 3 x 5 = 16 rects.
    let holes = [
        Rect::new(40, 40, 2, 2),
        Rect::new(10, 50, 2, 2),
        Rect::new(20, 60, 2, 2),
        Rect::new(30, 70, 2, 2),
        Rect::new(50, 80, 2, 2),
    ];
    for h in &holes {
        region.subtract(h);
    }
    assert_eq!(region.rects().len(), REGION_MAX);
    let area: usize = region.rects().iter().map(|r| r.w * r.h).sum();
    assert_eq!(area, 100 * 100 - 5 * 4);
    // A sixth would need 19: the region gives up to its bounds, which only
    // repaints more.
    region.subtract(&Rect::new(60, 90, 2, 2));
    assert_eq!(region.rects(), [big]);
}

/// Janus, relay 624: the boundaries. Rects are half-open (`x..x + w`), and
/// inside a frame the title band wins over the client, the client over the
/// border.
#[test]
fn hit_boundaries_are_half_open_and_title_first() {
    let mut w = Windows::new(area());
    w.open(A, 640, 400).unwrap();
    // A's frame: x 674..1330, y 337..779; title y 337..371; client x
    // 682..1322, y 371..771.
    assert_eq!(w.hit(674, 337), Some((A, Part::Title)));
    assert_eq!(w.hit(1329, 337), Some((A, Part::Title)));
    assert_eq!(w.hit(1330, 337), None);
    assert_eq!(w.hit(673, 337), None);
    assert_eq!(w.hit(682, 370), Some((A, Part::Title)));
    assert_eq!(w.hit(682, 371), Some((A, Part::Client)));
    assert_eq!(w.hit(681, 371), Some((A, Part::Border)));
    assert_eq!(w.hit(1321, 770), Some((A, Part::Client)));
    assert_eq!(w.hit(1322, 770), Some((A, Part::Border)));
    assert_eq!(w.hit(1321, 771), Some((A, Part::Border)));
    assert_eq!(w.hit(700, 778), Some((A, Part::Border)));
    assert_eq!(w.hit(700, 779), None);
}

/// Janus, relay 624: a bottom window under two other clients, which overlap
/// it apart from each other, leaves six fragments. A's client (682, 371,
/// 640, 400) minus C's client (708, 434, 320, 200), then minus D's
/// (1038, 534, 320, 200), cut by `minus` in its order (above, below, left,
/// right of each cut, piece by piece).
#[test]
fn two_clients_above_fragment_what_shows() {
    let mut w = Windows::new(area());
    w.open(A, 640, 400).unwrap();
    let c = Id {
        client: 1,
        generation: 0,
    };
    let d = Id {
        client: 2,
        generation: 0,
    };
    w.open(c, 320, 200).unwrap();
    w.open(d, 320, 200).unwrap();
    assert_eq!(
        w.move_to(c, 700, 400).unwrap().1,
        Rect::new(700, 400, 336, 242)
    );
    assert_eq!(
        w.move_to(d, 1030, 500).unwrap().1,
        Rect::new(1030, 500, 336, 242)
    );
    let r = w.commit_damage(A, Rect::new(0, 0, 640, 400));
    assert_eq!(
        r.rects(),
        [
            Rect::new(682, 371, 640, 63),
            Rect::new(682, 734, 640, 37),
            Rect::new(682, 634, 356, 100),
            Rect::new(682, 434, 26, 200),
            Rect::new(1028, 434, 294, 100),
            Rect::new(1028, 534, 10, 100),
        ]
    );
    // The fragments are A's client less both: 256000 - 64000 - 284 x 200.
    let area: usize = r.rects().iter().map(|r| r.w * r.h).sum();
    assert_eq!(area, 135_200);
}

/// Janus, relay 624 item 2: a queued commit from a client that has ended,
/// whose slot the next client took, presents nothing and names nothing.
#[test]
fn a_dead_generations_commit_presents_nothing() {
    let mut w = two();
    let old = B;
    w.remove(old).unwrap();
    let new = Id {
        client: 4,
        generation: 1,
    };
    w.open(new, 640, 400).unwrap();
    assert!(w.commit_damage(old, Rect::new(0, 0, 640, 400)).is_empty());
    assert!(!w.commit_damage(new, Rect::new(0, 0, 640, 400)).is_empty());
    assert!(w.uncovered(old, B_LIGHT).is_empty());
    // A duplicate of the live id is refused; so is any stale one.
    assert_eq!(w.open(new, 640, 400), Err(Refused::Taken));
    assert_eq!(w.minimise(old), Err(Refused::Unknown));
    assert_eq!(w.move_to(old, 0, 0), Err(Refused::Unknown));
}

/// Janus, relay 624 item 4: a client ends while a trusted view is up. The
/// removal is applied, nothing else moves, and on thaw the focus is the top
/// shown window that is left.
#[test]
fn a_client_ending_under_a_trusted_view_reconciles_at_thaw() {
    let mut w = two();
    let c = Id {
        client: 3,
        generation: 0,
    };
    w.open(c, 640, 400).unwrap();
    w.minimise(A).unwrap();
    // Order A (minimised), B, C; C focused.
    w.freeze();
    w.remove(c).unwrap();
    assert_eq!(w.focused(), Some(B));
    assert_eq!(order(&w), [0, 4]);
    assert_eq!(w.get(A).unwrap().state, State::Minimised);
    w.thaw();
    assert_eq!(w.focused(), Some(B));
    // The last shown window ending under the view leaves no focus.
    w.freeze();
    w.remove(B).unwrap();
    w.thaw();
    assert_eq!(w.focused(), None);
}

/// Janus, relay 629: a client size whose frame can't be represented, or
/// doesn't fit the area, is `NoRoom`, never a wrapped frame.
#[test]
fn a_size_that_cannot_be_framed_has_no_room() {
    assert_eq!(frame_size(usize::MAX, 1), None);
    assert_eq!(frame_size(1, usize::MAX), None);
    assert_eq!(
        frame_size(usize::MAX - 2 * PAD, 0),
        Some((usize::MAX, TITLE_H + PAD))
    );
    let mut w = Windows::new(area());
    for (cw, ch) in [
        (usize::MAX, 1),
        (1, usize::MAX),
        (usize::MAX - 2 * PAD, 1),
        (1, usize::MAX - TITLE_H - PAD),
        (1837, 400),
    ] {
        assert_eq!(w.open(A, cw, ch), Err(Refused::NoRoom), "{cw} x {ch}");
    }
    assert!(w.focused().is_none());
    assert_eq!(w.order().count(), 0);
    // The largest client that fits: the area less the light both sides and
    // the frame's own borders, 1836 - 28 - 16 by 1044 - 28 - 42.
    w.open(A, 1792, 974).unwrap();
    assert_eq!(w.get(A).unwrap().frame, Rect::new(98, 50, 1808, 1016));
    let mut w = Windows::new(area());
    assert_eq!(w.open(A, 1793, 974), Err(Refused::NoRoom));
    assert_eq!(w.open(A, 1792, 975), Err(Refused::NoRoom));
}

/// §3.3's frost: the backdrop blurred once over the screen equals today's
/// per-frame blur (`blur_region` over the frame) at every pixel of the
/// frame, wherever the frame is: inside, touching each edge, in a corner,
/// one pixel wide, and the whole screen. A wide-valued backdrop with no
/// pattern a box blur would flatten (a hash of x and y).
#[test]
fn the_screen_frost_equals_the_per_frame_blur_everywhere() {
    use crate::blur::blur_region;
    let (sw, sh) = (160, 100);
    let source = |x: usize, y: usize| -> [u32; 3] {
        let h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
        let h = h ^ (h >> 29);
        [
            (h & 0xFFFF) as u32,
            ((h >> 16) & 0xFFFF) as u32,
            ((h >> 32) & 0xFFFF) as u32,
        ]
    };
    let screen = screen_frost(source, sw, sh);
    let rects = [
        (50, 30, 40, 30),
        (0, 0, 30, 20),
        (130, 0, 30, 20),
        (0, 80, 30, 20),
        (130, 80, 30, 20),
        (0, 40, 160, 10),
        (70, 0, 10, 100),
        (20, 21, 1, 1),
        (24, 24, 112, 52),
        (25, 25, 110, 50),
        (0, 0, 160, 100),
    ];
    for (x, y, w, h) in rects {
        let frame = blur_region(source, sw, sh, (x, y, w, h));
        for yy in y..y + h {
            for xx in x..x + w {
                assert_eq!(
                    frame.at(xx, yy),
                    screen.at(xx, yy),
                    "rect ({x}, {y}, {w}, {h}) at ({xx}, {yy})"
                );
            }
        }
    }
}

// --- Compose (§2.2, §7 item 5) ------------------------------------------
//
// An 800 x 600 work area at the screen's origin, two 320 x 200 clients
// (336 x 242 frames). The cascade's range is x 14..=450, y 14..=344:
//
// | | frame | title | client | light |
// |---|---|---|---|---|
// | A | (232, 179, 336, 242) | (232, 179, 336, 34) | (240, 213, 320, 200) | (218, 165, 364, 270) |
// | B | (264, 211, 336, 242) | (264, 211, 336, 34) | (272, 245, 320, 200) | (250, 197, 364, 270) |
//
// Each plane is one solid colour; the light is white at alpha 128 over
// whatever is under it, blended per channel as `(255·a + d·(255 − a)) / 255`
// (floor). The test's own compositor; the WM's is `compose_layers_xrgb8888`.

const SCREEN: (usize, usize) = (800, 600);

fn screen() -> Rect {
    Rect::new(0, 0, SCREEN.0, SCREEN.1)
}
const BASE: u32 = 0x10_10_10;
const LIGHT_A: u32 = 128;

fn plane_px(p: Plane) -> u32 {
    let a = |id: Id| id == A;
    match p {
        Plane::Base => BASE,
        Plane::Light(_) => 0xFF_FF_FF,
        Plane::Frost(id) if a(id) => 0x20_20_A0,
        Plane::Title(id) if a(id) => 0x30_30_C0,
        Plane::Client(id) if a(id) => 0x20_A0_20,
        Plane::Frost(_) => 0xA0_20_20,
        Plane::Title(_) => 0xC0_30_30,
        Plane::Client(_) => 0xA0_A0_20,
    }
}

fn over(src: u32, dst: u32, a: u32) -> u32 {
    let ch = |s: u32, d: u32| (s * a + d * (255 - a)) / 255;
    let mut out = 0;
    for shift in [16, 8, 0] {
        out |= ch((src >> shift) & 0xFF, (dst >> shift) & 0xFF) << shift;
    }
    out
}

fn compose_items(out: &mut [u32], items: &[(Plane, Rect)]) {
    for &(p, r) in items {
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                let i = y * SCREEN.0 + x;
                out[i] = match p {
                    Plane::Light(_) => over(plane_px(p), out[i], LIGHT_A),
                    _ => plane_px(p),
                };
            }
        }
    }
}

/// Every layer over the whole screen, no plan, no skip: the reference.
fn compose_everything(w: &Windows) -> Vec<u32> {
    let screen = Rect::new(0, 0, SCREEN.0, SCREEN.1);
    let mut items = alloc::vec![(Plane::Base, screen)];
    let focused = w.focused();
    for win in w.shown() {
        if focused == Some(win.id) {
            items.push((Plane::Light(win.id), glow_rect(&win.frame)));
        }
        items.push((Plane::Frost(win.id), win.frame));
        items.push((Plane::Title(win.id), title_band(&win.frame)));
        items.push((Plane::Client(win.id), client_rect(&win.frame)));
    }
    let mut out = alloc::vec![0; SCREEN.0 * SCREEN.1];
    compose_items(&mut out, &items);
    out
}

fn compose_windows() -> Windows {
    let mut w = Windows::new(Rect::new(0, 0, SCREEN.0, SCREEN.1));
    w.open(A, 320, 200).unwrap();
    w.open(B, 320, 200).unwrap();
    assert_eq!(w.get(A).unwrap().frame, Rect::new(232, 179, 336, 242));
    assert_eq!(w.get(B).unwrap().frame, Rect::new(264, 211, 336, 242));
    w
}

#[test]
fn the_composed_screen_by_hand() {
    let w = compose_windows();
    let px = compose_everything(&w);
    let at = |x: usize, y: usize| px[y * SCREEN.0 + x];
    // Nothing there; A's light alone (A isn't focused, so unlit).
    assert_eq!(at(100, 100), BASE);
    assert_eq!(at(220, 170), BASE);
    // B's light over A's title: 0x30 -> (32640 + 6096) / 255 = 151 = 0x97,
    // 0xC0 -> (32640 + 24384) / 255 = 223 = 0xDF.
    assert_eq!(at(255, 200), 0x97_97_DF);
    // B's light over A's client: 0x20 -> 143 = 0x8F, 0xA0 -> 207 = 0xCF.
    assert_eq!(at(255, 300), 0x8F_CF_8F);
    // B's light over the base: 0x10 -> 135 = 0x87.
    assert_eq!(at(605, 300), 0x87_87_87);
    // A's client clear of B and its light.
    assert_eq!(at(245, 300), 0x20_A0_20);
    // B's title, border and client; the light is under the frame.
    assert_eq!(at(268, 230), 0xC0_30_30);
    assert_eq!(at(266, 300), 0xA0_20_20);
    assert_eq!(at(300, 300), 0xA0_A0_20);
    assert_eq!(at(591, 300), 0xA0_A0_20);
    assert_eq!(at(595, 300), 0xA0_20_20);
}

#[test]
fn composing_the_plan_equals_composing_everything() {
    let mut w = compose_windows();
    for step in 0..3 {
        let want = compose_everything(&w);
        // Start from garbage, so a layer the plan leaves out shows.
        let mut got = alloc::vec![0xDEAD_BEEF; SCREEN.0 * SCREEN.1];
        let rects = [
            Rect::new(0, 0, SCREEN.0, SCREEN.1),
            Rect::new(300, 300, 20, 20),
            Rect::new(241, 214, 5, 5),
            Rect::new(250, 200, 40, 120),
            Rect::new(560, 400, 60, 60),
            Rect::new(200, 150, 450, 330),
            Rect::new(255, 300, 2, 2),
        ];
        for r in rects {
            got.iter_mut().for_each(|p| *p = 0xDEAD_BEEF);
            compose_items(&mut got, w.plan(r, screen()).items());
            for y in r.y..r.bottom() {
                for x in r.x..r.right() {
                    let i = y * SCREEN.0 + x;
                    assert_eq!(got[i], want[i], "step {step}, rect {r:?}, at ({x}, {y})");
                }
            }
        }
        // Then: A raised over B; then B moved away.
        match step {
            0 => {
                w.raise(A).unwrap();
            }
            1 => {
                w.move_to(B, 20, 20).unwrap();
            }
            _ => {}
        }
    }
}

#[test]
fn the_plan_starts_at_the_covering_client() {
    let w = compose_windows();
    // Inside B's client: B's client alone.
    assert_eq!(
        w.plan(Rect::new(300, 300, 20, 20), screen()).items(),
        [(Plane::Client(B), Rect::new(300, 300, 20, 20))]
    );
    // Inside A's client, clear of B's light: A's client alone.
    assert_eq!(
        w.plan(Rect::new(241, 214, 5, 5), screen()).items(),
        [(Plane::Client(A), Rect::new(241, 214, 5, 5))]
    );
    // Inside A's client under B's light: A's client, then the light. B's
    // frost, title and client miss the rect, so they're left out.
    assert_eq!(
        w.plan(Rect::new(255, 300, 2, 2), screen()).items(),
        [
            (Plane::Client(A), Rect::new(255, 300, 2, 2)),
            (Plane::Light(B), Rect::new(255, 300, 2, 2)),
        ]
    );
    // On the desktop: the base alone.
    assert_eq!(
        w.plan(Rect::new(10, 10, 5, 5), screen()).items(),
        [(Plane::Base, Rect::new(10, 10, 5, 5))]
    );
    // The whole screen: every layer, A unlit, bounded by PLAN_MAX.
    let all = w.plan(Rect::new(0, 0, SCREEN.0, SCREEN.1), screen());
    assert_eq!(all.items().len(), 1 + 3 + 4);
    assert!(all.items().len() <= PLAN_MAX);
    assert!(w.plan(Rect::default(), screen()).items().is_empty());
}

/// Janus, relay 640: the plan is cut to the screen. A rect over the screen's
/// edge gives entries on the screen only; one wholly off it, or empty, gives
/// none.
#[test]
fn the_plan_stays_on_the_screen() {
    let w = compose_windows();
    let edge = w.plan(Rect::new(799, 599, 2, 2), screen());
    assert_eq!(edge.items(), [(Plane::Base, Rect::new(799, 599, 1, 1))]);
    // From inside B's client to past the right edge (cut at x 800): the
    // base to 800; B's light to 614, its frost to 600, its client to 592.
    // A lies wholly left of x 590, so it gives nothing.
    let wide = w.plan(Rect::new(590, 300, 400, 1), screen());
    for &(_, r) in wide.items() {
        assert!(r.right() <= SCREEN.0 && r.bottom() <= SCREEN.1, "{r:?}");
    }
    assert_eq!(
        wide.items(),
        [
            (Plane::Base, Rect::new(590, 300, 210, 1)),
            (Plane::Light(B), Rect::new(590, 300, 24, 1)),
            (Plane::Frost(B), Rect::new(590, 300, 10, 1)),
            (Plane::Client(B), Rect::new(590, 300, 2, 1)),
        ]
    );
    for off in [
        Rect::new(800, 0, 10, 10),
        Rect::new(0, 600, 10, 10),
        Rect::new(900, 900, 5, 5),
        Rect::new(10, 10, 0, 5),
        Rect::default(),
    ] {
        assert!(w.plan(off, screen()).items().is_empty(), "{off:?}");
    }
}

// --- The window plane (`BaseScene::paint_window`) ----------------------------

/// Where the window plane is opaque, it is the window view's own pixels,
/// byte for byte (title included); where it is transparent, the window view
/// shows the base there too. A bare base paints the same desktop chrome as
/// the window view everywhere outside the frame and its light.
#[test]
fn the_window_plane_is_the_window_views_frame() {
    use crate::material::Mode;
    use crate::scene::{ARTHUR_TITLE, BaseScene};
    for mode in [Mode::Glass, Mode::ReduceTransparency] {
        let mut scene = BaseScene::new(1280, 800, 640, 400, mode).unwrap();
        let (sw, sh) = (1280, 800);
        let mut window_view = alloc::vec![0u32; sw * sh];
        scene.paint(&mut window_view, sw, true);
        let l = scene.layout;
        let f = l.frame;
        let mut plane = alloc::vec![0u32; f.w * f.h];
        scene.paint_window(&mut plane, &l, ARTHUR_TITLE);
        let (mut opaque, mut clear) = (0, 0);
        for y in f.y..f.bottom() {
            for x in f.x..f.right() {
                let p = plane[(y - f.y) * f.w + (x - f.x)];
                match p >> 24 {
                    0xFF => {
                        opaque += 1;
                        assert_eq!(
                            p & 0x00FF_FFFF,
                            window_view[y * sw + x] & 0x00FF_FFFF,
                            "{mode:?} at ({x}, {y})"
                        );
                    }
                    0 => clear += 1,
                    _ => {}
                }
            }
        }
        // Nearly all of the frame is opaque; only the four rounded corners
        // are not.
        assert!(opaque > f.w * f.h - 4 * 12 * 12, "{mode:?}: {opaque}");
        assert!(clear > 0, "{mode:?}: the corners are cut");
        // The bare base: the same pixels outside the frame's light; inside
        // the frame, no window (the client floor is gone).
        scene.set_bare(true);
        let mut bare = alloc::vec![0u32; sw * sh];
        scene.paint(&mut bare, sw, true);
        let light = l.glow;
        for y in 0..sh {
            for x in 0..sw {
                if !light.contains(x, y) {
                    assert_eq!(
                        bare[y * sw + x],
                        window_view[y * sw + x],
                        "{mode:?} ({x}, {y})"
                    );
                }
            }
        }
        let c = l.client;
        let mid = (c.y + c.h / 2) * sw + c.x + c.w / 2;
        assert_ne!(bare[mid], window_view[mid], "{mode:?}: no client floor");
    }
}

/// A1b wiring: Arthur's window opens where his layout has it, and follows
/// his move and resize.
#[test]
fn a_window_at_a_given_frame_and_a_replaced_frame() {
    let mut w = Windows::new(area());
    let arthur = Rect::new(100, 100, 656, 442);
    assert_eq!(w.open_at(A, arthur).unwrap().rects(), [glow_rect(&arthur)]);
    assert_eq!(w.get(A).unwrap().frame, arthur);
    // The cascade goes on from Arthur's: B opens 32 px right and down of
    // him, not on top of him.
    w.open(B, 640, 400).unwrap();
    assert_eq!(w.get(B).unwrap().frame, Rect::new(132, 132, 656, 442));
    // Outside the area with its light, or empty: refused.
    for bad in [
        Rect::new(97, 100, 656, 442),
        Rect::new(100, 49, 656, 442),
        Rect::new(1300, 100, 656, 442),
        Rect::new(100, 100, 0, 0),
    ] {
        let mut v = Windows::new(area());
        assert_eq!(v.open_at(A, bad), Err(Refused::NoRoom), "{bad:?}");
    }
    assert_eq!(w.open_at(A, arthur), Err(Refused::Taken));
    // A resize from the same corner: the new place holds the old, so the
    // coalescing rule keeps it alone. Order and focus kept.
    let bigger = Rect::new(100, 100, 976, 642);
    let d = w.set_frame(A, bigger).unwrap();
    assert_eq!(d.rects(), [glow_rect(&bigger)]);
    // A move and shrink: the two places, apart.
    let moved = Rect::new(1100, 300, 656, 442);
    let d = w.set_frame(A, moved).unwrap();
    assert_eq!(d.rects(), [glow_rect(&bigger), glow_rect(&moved)]);
    w.set_frame(A, bigger).unwrap();
    assert_eq!(w.get(A).unwrap().frame, bigger);
    assert_eq!(w.focused(), Some(B));
    assert!(w.set_frame(A, bigger).unwrap().rects().is_empty());
    assert_eq!(
        w.set_frame(A, Rect::new(0, 0, 10, 10)),
        Err(Refused::NoRoom)
    );
    w.freeze();
    assert_eq!(w.set_frame(A, arthur), Err(Refused::Frozen));
    assert_eq!(
        w.open_at(
            Id {
                client: 3,
                generation: 0
            },
            arthur
        ),
        Err(Refused::Frozen)
    );
}
