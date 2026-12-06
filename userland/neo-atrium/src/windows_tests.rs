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
    assert_eq!(frame_size(640, 400), (656, 442));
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
