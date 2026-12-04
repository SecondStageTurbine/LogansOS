// SPDX-License-Identifier: MPL-2.0
//! KATs for the glass picker panel (OT-127 I1b). The 1080p geometry is
//! derived by hand from the module's constants:
//! - PANEL_H = HINT_BASE + 24 = (STANDING_TOP + 40 + 24 + 32) + 24, where
//!   STANDING_TOP = 104 + 7·40 + 12 = 396, so PANEL_H = 516;
//! - panel = ((1920 − 720)/2, (1080 − 516)/2) = (600, 282), 720 × 516;
//! - row i = (600 + 16, 282 + 104 + 40·i), 688 × 40;
//! - standing row = (616, 282 + 396) = (616, 678); its box (624, 689), 18 × 18.

use alloc::vec;
use alloc::vec::Vec;

use crate::layout::Rect;
use crate::picker_panel::{
    Entry, Geometry, PANEL_H, PANEL_W, Target, VISIBLE, View, first_visible, paint, steps,
};
use crate::wide::{dither, mix, widen};

const W: usize = 1920;
const H: usize = 1080;
const SCREEN: Rect = Rect::new(0, 0, W, H);

/// A deterministic room: a colour ramp with a few window-like blocks.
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

const ENTRIES: [Entry<'static>; 9] = [
    Entry {
        name: "a.txt",
        folder: false,
    },
    Entry {
        name: "b.txt",
        folder: false,
    },
    Entry {
        name: "chapter-1.txt",
        folder: false,
    },
    Entry {
        name: "chapter-2.txt",
        folder: false,
    },
    Entry {
        name: "notes.txt",
        folder: false,
    },
    Entry {
        name: "plan.txt",
        folder: false,
    },
    Entry {
        name: "recipes.txt",
        folder: false,
    },
    Entry {
        name: "todo.txt",
        folder: false,
    },
    Entry {
        name: "zebra.txt",
        folder: false,
    },
];

fn view(selected: usize, standing: bool) -> View<'static> {
    View {
        title: "Choose a file for Arthur to read",
        folder: "/neofs/",
        entries: &ENTRIES,
        selected,
        suggested: Some(4),
        standing,
    }
}

fn render(v: &View<'_>, clip: Rect, start: &[u32], room: &[u32]) -> Vec<u32> {
    let g = Geometry::new(SCREEN).expect("1080p holds the panel");
    let mut out = start.to_vec();
    paint(&mut out, W, SCREEN, room, W, v, &g, clip);
    out
}

#[test]
fn geometry_at_1080p_is_the_hand_derived_one() {
    let g = Geometry::new(SCREEN).unwrap();
    assert_eq!(PANEL_H, 516);
    assert_eq!(g.panel, Rect::new(600, 282, PANEL_W, 516));
    assert_eq!(g.row(0), Rect::new(616, 386, 688, 40));
    assert_eq!(g.row(6), Rect::new(616, 626, 688, 40));
    assert_eq!(g.standing(), Rect::new(616, 678, 688, 40));
    assert_eq!(g.standing_box(), Rect::new(624, 689, 18, 18));
    assert_eq!(g.frame(), Rect::new(595, 277, 730, 526));
}

#[test]
fn no_room_means_no_panel() {
    assert!(Geometry::new(Rect::new(0, 0, 783, 1080)).is_none());
    assert!(Geometry::new(Rect::new(0, 0, 1920, 579)).is_none());
    assert!(Geometry::new(Rect::new(0, 0, 784, 580)).is_some());
}

#[test]
fn the_listing_scrolls_like_the_plain_rows() {
    // picker-core's rows(): first = sel − VISIBLE/2, capped at len − VISIBLE.
    assert_eq!(VISIBLE, 7);
    assert_eq!(first_visible(9, 0), 0);
    assert_eq!(first_visible(9, 3), 0);
    assert_eq!(first_visible(9, 4), 1);
    assert_eq!(first_visible(9, 8), 2);
    assert_eq!(first_visible(3, 2), 0);
    assert_eq!(first_visible(0, 0), 0);
}

#[test]
fn a_click_lands_on_the_row_under_it_and_maps_to_key_steps() {
    let g = Geometry::new(SCREEN).unwrap();
    let v = view(8, false); // first visible = 2
    let mid = |r: Rect| (r.x + r.w / 2, r.y + r.h / 2);
    let (x, y) = mid(g.row(0));
    assert_eq!(g.hit(&v, x, y), Some(Target::Entry(2)));
    let (x, y) = mid(g.row(6));
    assert_eq!(g.hit(&v, x, y), Some(Target::Entry(8)));
    let (x, y) = mid(g.standing());
    assert_eq!(g.hit(&v, x, y), Some(Target::Standing));
    assert_eq!(g.hit(&v, 10, 10), None);
    // Rows past the listing's end are not targets.
    let short = View {
        entries: &ENTRIES[..2],
        selected: 0,
        suggested: None,
        ..v
    };
    let (x, y) = mid(g.row(3));
    assert_eq!(g.hit(&short, x, y), None);
    assert_eq!(steps(8, 2), (false, 6));
    assert_eq!(steps(2, 5), (true, 3));
    assert_eq!(steps(4, 4), (true, 0));
}

#[test]
fn outside_the_frame_the_room_is_only_dimmed() {
    let room = room();
    let out = render(&view(4, false), SCREEN, &room, &room);
    let frame = Geometry::new(SCREEN).unwrap().frame();
    for y in (0..H).step_by(7) {
        for x in (0..W).step_by(5) {
            if frame.contains(x, y) {
                continue;
            }
            let want = dither(mix(widen(0x0006_0910), widen(room[y * W + x]), 150), x, y);
            assert_eq!(out[y * W + x], want, "({x}, {y})");
        }
    }
}

#[test]
fn a_damage_repaint_equals_a_full_paint() {
    let room = room();
    let v = view(4, true);
    let full = render(&v, SCREEN, &room, &room);
    // Damage boxes across the panel's edges, a row, the title and the hints.
    for clip in [
        Rect::new(590, 270, 120, 90),
        Rect::new(900, 380, 300, 100),
        Rect::new(600, 660, 400, 120),
        Rect::new(1200, 700, 140, 120),
        Rect::new(0, 0, 200, 200),
    ] {
        let part = render(&v, clip, &full, &room);
        assert_eq!(part, full, "clip {clip:?}");
    }
}

#[test]
fn toggling_standing_or_moving_changes_only_the_panel() {
    let room = room();
    let frame = Geometry::new(SCREEN).unwrap().frame();
    let base = render(&view(4, false), SCREEN, &room, &room);
    for other in [view(4, true), view(5, false), view(0, false)] {
        let out = render(&other, SCREEN, &room, &room);
        let mut changed = 0;
        for y in 0..H {
            for x in 0..W {
                if out[y * W + x] != base[y * W + x] {
                    assert!(frame.contains(x, y), "({x}, {y}) changed outside the panel");
                    changed += 1;
                }
            }
        }
        assert!(changed > 0);
    }
}

#[test]
fn the_title_the_suggestion_and_the_standing_box_have_ink() {
    let room = room();
    let g = Geometry::new(SCREEN).unwrap();
    let plain = render(&view(4, false), SCREEN, &room, &room);
    // Bright text pixels in the title band (y 282+30 ..= 282+60, from x 628).
    let bright = |img: &[u32], r: Rect| {
        let mut n = 0;
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                let p = img[y * W + x];
                if (p >> 16) & 0xFF > 0xD0 && (p >> 8) & 0xFF > 0xD0 && p & 0xFF > 0xD0 {
                    n += 1;
                }
            }
        }
        n
    };
    assert!(bright(&plain, Rect::new(628, 312, 400, 30)) > 150);
    // The suggested entry (index 4) is row 4 (first visible 1 for selection
    // 4): its "Arthur suggested" note sits right of the name.
    let suggested_row = g.row(3);
    let without = View {
        suggested: None,
        ..view(4, false)
    };
    let none = render(&without, SCREEN, &room, &room);
    let note = Rect::new(720, suggested_row.y, 400, suggested_row.h);
    let diff = (note.y..note.bottom())
        .flat_map(|y| (note.x..note.right()).map(move |x| (x, y)))
        .filter(|&(x, y)| plain[y * W + x] != none[y * W + x])
        .count();
    assert!(diff > 50, "the suggestion note has ink ({diff})");
    // The standing box is filled blue only when on.
    let on = render(&view(4, true), SCREEN, &room, &room);
    let b = g.standing_box();
    let c = on[(b.y + 9) * W + b.x + 9];
    assert!(
        c & 0xFF > 0xC0 && (c >> 16) & 0xFF < 0x80,
        "box filled: {c:06x}"
    );
    let c = plain[(b.y + 9) * W + b.x + 9];
    assert!(c & 0xFF < 0xC0, "box empty when off: {c:06x}");
}

/// Host preview: writes the panel over a room to a PPM.
#[test]
#[ignore = "host preview: writes a PPM only when NEO_ATRIUM_PICKER_PREVIEW is set"]
fn picker_preview() {
    let Ok(path) = std::env::var("NEO_ATRIUM_PICKER_PREVIEW") else {
        return;
    };
    let room = room();
    let out = render(&view(4, true), SCREEN, &room, &room);
    let mut ppm = std::format!("P6\n{W} {H}\n255\n").into_bytes();
    for p in out {
        ppm.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
    }
    std::fs::write(path, ppm).unwrap();
}
