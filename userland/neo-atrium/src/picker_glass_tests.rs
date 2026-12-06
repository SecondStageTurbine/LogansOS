// SPDX-License-Identifier: MPL-2.0
//! OT-127 I1b: the glass picker's KATs (`picker_glass`).

use alloc::string::String;
use alloc::vec::Vec;

use picker_core::{Input, Kind, Mode, Outcome, Picker};

use crate::contrast::ratio;
use crate::layout::Rect;
use crate::material::Mode as Material;
use crate::picker_glass::*;
use crate::scene::{LABEL_PRIMARY, LABEL_SECONDARY};

const SCREEN: Rect = Rect::new(0, 0, 1280, 800);

fn files(names: &[&'static str]) -> Vec<(&'static [u8], Kind)> {
    names.iter().map(|n| (n.as_bytes(), Kind::File)).collect()
}

fn picker(names: &[&'static str], suggestion: &str) -> Picker {
    Picker::new(Mode::Open, "/neofs/", suggestion, files(names))
}

fn names(view: &View) -> Vec<&str> {
    view.rows.iter().map(|r| r.name.as_str()).collect()
}

/// The view is `Picker::rows`, row for row: the mode's title, the folder,
/// the entries in the picker's order with its selection, the standing line.
#[test]
fn view_is_the_pickers_rows() {
    let p = picker(&["b.txt", "a.txt", "c.txt", ".hidden"], "b.txt");
    let v = View::new(&p, "b.txt");
    assert_eq!(v.title, "Choose a file for Arthur to read");
    assert_eq!(v.dir, "/neofs/");
    assert_eq!(names(&v), ["a.txt", "b.txt", "c.txt"]);
    assert_eq!(v.selected(), Some(1));
    assert_eq!(v.standing, Some(false));
    for (i, line) in p.rows(VISIBLE)[2..5].iter().enumerate() {
        assert!(line.ends_with(&v.rows[i].name), "{line}");
        assert_eq!(line.starts_with("> "), v.rows[i].selected);
    }
}

#[test]
fn title_is_the_modes_fixed_words() {
    for mode in [Mode::Open, Mode::Folder, Mode::Edit] {
        let kind = if mode == Mode::Folder {
            Kind::Folder
        } else {
            Kind::File
        };
        let p = Picker::new(mode, "/neofs/", "", [(&b"x"[..], kind)]);
        let v = View::new(&p, "");
        assert_eq!(v.title, mode.title());
        if mode == Mode::Folder {
            assert!(v.rows[0].folder && v.rows[0].name == "x/");
        }
    }
}

/// The chip-text control (THINK §6): Arthur suggests `a.txt`, the owner
/// moves to `b.txt`. The label stays on Arthur's row; the lit row, and what
/// a pick lends, is the owner's.
#[test]
fn suggestion_labels_its_row_and_the_pick_is_the_owners() {
    let mut p = picker(&["a.txt", "b.txt"], "a.txt");
    let v = View::new(&p, "a.txt");
    assert_eq!(v.row_text(0).as_deref(), Some("a.txt  (Arthur suggested)"));
    assert_eq!(v.row_text(1).as_deref(), Some("b.txt"));
    assert_eq!(p.input(Input::Down), None);
    let v = View::new(&p, "a.txt");
    assert!(v.rows[0].suggested && !v.rows[0].selected);
    assert!(v.rows[1].selected && !v.rows[1].suggested);
    assert_eq!(v.selected_path(), Some("/neofs/b.txt"));
    assert_eq!(
        p.input(Input::Pick),
        Some(Outcome::Picked {
            path: String::from("/neofs/b.txt"),
            standing: false
        })
    );
}

/// A suggestion that isn't in the listing labels nothing, and a name that
/// merely contains it is not labelled.
#[test]
fn suggestion_labels_only_its_exact_row() {
    let p = picker(&["notes.txt", "notes.txt.bak"], "missing.txt");
    let v = View::new(&p, "missing.txt");
    assert!(v.rows.iter().all(|r| !r.suggested));
    let v = View::new(&p, "notes.txt");
    assert_eq!(
        v.rows.iter().map(|r| r.suggested).collect::<Vec<_>>(),
        [true, false]
    );
}

/// A click on any shown row picks exactly what the keys would: the click's
/// inputs, run on the picker, lend that row's path.
#[test]
fn a_click_picks_what_the_keys_would() {
    let all = [
        "a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt", "h.txt", "i.txt", "j.txt",
    ];
    for start in all {
        let p = picker(&all, start);
        let v = View::new(&p, start);
        for (i, row) in v.rows.iter().enumerate() {
            let mut q = p.clone();
            let mut out = None;
            for input in click(&v, Hit::Row(i)) {
                out = q.input(input);
            }
            let want = alloc::format!("/neofs/{}", row.name);
            assert_eq!(
                out,
                Some(Outcome::Picked {
                    path: want,
                    standing: false
                }),
                "start {start}, row {i}"
            );
        }
        assert!(click(&v, Hit::Row(v.rows.len())).is_empty());
    }
}

/// The geometry's hits are the rows the panel draws, and a click through it
/// picks that row.
#[test]
fn hits_follow_the_drawn_rows() {
    let p = picker(&["a.txt", "b.txt", "c.txt"], "c.txt");
    let v = View::new(&p, "c.txt");
    let g = Geometry::new(SCREEN, true).unwrap();
    for i in 0..3 {
        let r = g.row(i).unwrap();
        assert_eq!(g.hit(&v, r.x + 5, r.y + r.h / 2), Some(Hit::Row(i)));
    }
    // Past the shown rows, nothing.
    let r = g.row(3).unwrap();
    assert_eq!(g.hit(&v, r.x + 5, r.y + 5), None);
    let s = g.standing();
    assert_eq!(g.hit(&v, s.x + 5, s.y + 5), Some(Hit::Standing));
    let mut q = p.clone();
    for input in click(&v, Hit::Standing) {
        q.input(input);
    }
    assert!(q.standing());
    // Without "whenever", its line is no target.
    let v = View::new(&p.clone().without_standing(), "c.txt");
    assert_eq!(g.hit(&v, s.x + 5, s.y + 5), None);
    assert!(click(&v, Hit::Standing).is_empty());
}

/// Centred; refused on a screen that can't hold it or at the far edge of
/// the address space.
#[test]
fn geometry_is_centred_and_bounded() {
    for standing in [false, true] {
        let g = Geometry::new(SCREEN, standing).unwrap();
        let p = g.panel;
        assert_eq!(p.w, PANEL_W);
        assert_eq!(p.h, panel_h(standing));
        assert_eq!(p.x, (SCREEN.w - p.w) / 2);
        assert_eq!(p.y, (SCREEN.h - p.h) / 2);
        let s = g.standing();
        assert!(g.row(VISIBLE - 1).unwrap().bottom() <= s.y || !standing);
        assert!(p.right() <= SCREEN.right() && p.bottom() <= SCREEN.bottom());
    }
    assert!(Geometry::new(Rect::new(0, 0, 600, 800), true).is_none());
    assert!(Geometry::new(Rect::new(0, 0, 1280, 500), true).is_none());
    assert!(Geometry::new(Rect::new(usize::MAX - 900, 0, 1280, 800), true).is_none());
    assert!(Geometry::new(Rect::new(0, usize::MAX - 500, 1280, 800), true).is_none());
}

#[test]
fn standing_foot_only_when_on_and_keys_match_the_offer() {
    let mut p = picker(&["a.txt"], "a.txt");
    let v = View::new(&p, "a.txt");
    assert_eq!(v.foot(), None);
    assert_eq!(v.keys_line(), KEYS);
    p.input(Input::ToggleStanding);
    let v = View::new(&p, "a.txt");
    assert_eq!(v.standing, Some(true));
    assert_eq!(v.foot(), Some(STANDING_FOOT));
    let v = View::new(&p.clone().without_standing(), "a.txt");
    assert_eq!(v.standing, None);
    assert_eq!(v.foot(), None);
    assert_eq!(v.keys_line(), KEYS_NO_STANDING);
}

/// An empty listing has no rows (and nothing to click); a real file named
/// like the empty line is still a row.
#[test]
fn empty_listing_and_a_file_named_like_it() {
    let p = picker(&[], "");
    let v = View::new(&p, "");
    assert!(v.rows.is_empty() && v.selected_path().is_none());
    assert!(click(&v, Hit::Row(0)).is_empty());
    let p = picker(&["(nothing here to choose)"], "");
    let v = View::new(&p, "");
    assert_eq!(names(&v), ["(nothing here to choose)"]);
}

/// More entries than fit: the window is `Picker::rows`', and the selection
/// is always among the shown rows.
#[test]
fn long_listing_keeps_the_selection_shown() {
    let all = [
        "a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt", "h.txt", "i.txt", "j.txt",
        "k.txt", "l.txt",
    ];
    let mut p = picker(&all, "a.txt");
    for _ in 0..all.len() {
        let v = View::new(&p, "a.txt");
        assert_eq!(v.rows.len(), VISIBLE);
        let sel = v.selected().expect("selection shown");
        assert_eq!(
            v.selected_path().map(String::from),
            Some(alloc::format!("/neofs/{}", v.rows[sel].name))
        );
        p.input(Input::Down);
    }
}

#[test]
fn a_long_name_is_cut_with_an_ellipsis() {
    let long = "a-very-long-file-name-that-goes-on-and-on-past-the-panel.txt";
    let cut = fit(long, 16.0, 200);
    assert!(cut.ends_with('\u{2026}') && cut.chars().count() < long.chars().count());
    assert_eq!(fit("short.txt", 16.0, 200), "short.txt");
}

/// The panel's backgrounds keep text legible over a white room and a black
/// room (WCAG 4.5:1): primary text on glass and on the lit row, secondary
/// text on glass. Sampled from the painted pixels, clear of the words.
#[test]
fn text_stays_legible_over_any_room() {
    let p = picker(&["a.txt", "b.txt", "c.txt"], "b.txt");
    let v = View::new(&p, "b.txt");
    let g = Geometry::new(SCREEN, true).unwrap();
    for room_px in [0x00FF_FFFFu32, 0x0000_0000] {
        let room = alloc::vec![room_px; SCREEN.w * SCREEN.h];
        let mut dst = alloc::vec![0u32; SCREEN.w * SCREEN.h];
        paint(&mut dst, SCREEN.w, SCREEN, &room, SCREEN.w, &v, &g, SCREEN);
        let at = |x: usize, y: usize| dst[y * SCREEN.w + x];
        let lit = g.row(1).unwrap();
        let plain = g.row(2).unwrap();
        // Right ends of the rows: no words there.
        let lit_bg = at(lit.right() - 20, lit.y + lit.h / 2);
        let glass_bg = at(plain.right() - 20, plain.y + plain.h / 2);
        assert!(ratio(LABEL_PRIMARY, lit_bg) >= 4.5, "lit {lit_bg:06x}");
        assert!(
            ratio(LABEL_PRIMARY, glass_bg) >= 4.5,
            "glass {glass_bg:06x}"
        );
        assert!(
            ratio(LABEL_SECONDARY, glass_bg) >= 4.5,
            "secondary {glass_bg:06x}"
        );
    }
}

/// The room is dimmed everywhere off the panel, and outside the frame the
/// output is exactly the dimmed room: nothing of a client shows undimmed
/// beside the picker.
#[test]
fn outside_the_frame_is_the_dimmed_room() {
    let p = picker(&["a.txt"], "a.txt");
    let v = View::new(&p, "a.txt");
    let g = Geometry::new(SCREEN, true).unwrap();
    let room: Vec<u32> = (0..SCREEN.w * SCREEN.h)
        .map(|i| (i as u32).wrapping_mul(2_654_435_761) & 0x00FF_FFFF)
        .collect();
    let mut dst = alloc::vec![0u32; SCREEN.w * SCREEN.h];
    paint(&mut dst, SCREEN.w, SCREEN, &room, SCREEN.w, &v, &g, SCREEN);
    let frame = g.frame();
    let mut checked = 0;
    for y in (0..SCREEN.h).step_by(7) {
        for x in (0..SCREEN.w).step_by(5) {
            if frame.contains(x, y) {
                continue;
            }
            let i = y * SCREEN.w + x;
            assert_eq!(dst[i], dimmed_room(room[i], x, y), "({x},{y})");
            checked += 1;
        }
    }
    assert!(checked > 10_000);
}

/// A clip paints only inside itself.
#[test]
fn paint_stays_in_its_clip() {
    let p = picker(&["a.txt", "b.txt"], "a.txt");
    let v = View::new(&p, "a.txt");
    let g = Geometry::new(SCREEN, true).unwrap();
    let room = alloc::vec![0x0030_4050u32; SCREEN.w * SCREEN.h];
    let mut dst = alloc::vec![0x0012_3456u32; SCREEN.w * SCREEN.h];
    let clip = g.row(1).unwrap();
    paint(&mut dst, SCREEN.w, SCREEN, &room, SCREEN.w, &v, &g, clip);
    for y in 0..SCREEN.h {
        for x in 0..SCREEN.w {
            if !clip.contains(x, y) {
                assert_eq!(dst[y * SCREEN.w + x], 0x0012_3456, "({x},{y})");
            }
        }
    }
}

fn busy_room() -> Vec<u32> {
    (0..SCREEN.w * SCREEN.h)
        .map(|i| (i as u32).wrapping_mul(2_654_435_761) & 0x00FF_FFFF)
        .collect()
}

fn render(v: &View, clip: Rect, start: &[u32], room: &[u32]) -> Vec<u32> {
    let g = Geometry::new(SCREEN, v.standing.is_some()).unwrap();
    let mut out = start.to_vec();
    paint(&mut out, SCREEN.w, SCREEN, room, SCREEN.w, v, &g, clip);
    out
}

/// Repainting any damage rect over a full paint changes nothing: the glass
/// under a clip is the same glass a full paint makes (ported from the first
/// I1b draft, f9662cfb3).
#[test]
fn a_damage_repaint_equals_a_full_paint() {
    let room = busy_room();
    let mut p = picker(&["a.txt", "b.txt", "c.txt", "d.txt"], "b.txt");
    p.input(Input::ToggleStanding);
    let v = View::new(&p, "b.txt");
    let full = render(&v, SCREEN, &room, &room);
    let g = Geometry::new(SCREEN, true).unwrap();
    let f = g.frame();
    for clip in [
        Rect::new(f.x - 10, f.y - 10, 120, 90),
        g.row(1).unwrap(),
        g.standing(),
        Rect::new(f.x + 200, f.bottom() - 60, 300, 100),
        Rect::new(0, 0, 200, 200),
    ] {
        assert_eq!(render(&v, clip, &full, &room), full, "clip {clip:?}");
    }
}

/// Moving the selection or toggling "whenever" changes pixels only inside
/// the panel's frame.
#[test]
fn moving_or_toggling_changes_only_the_panel() {
    let room = busy_room();
    let p = picker(&["a.txt", "b.txt", "c.txt"], "a.txt");
    let base = render(&View::new(&p, "a.txt"), SCREEN, &room, &room);
    let frame = Geometry::new(SCREEN, true).unwrap().frame();
    for input in [Input::Down, Input::ToggleStanding] {
        let mut q = p.clone();
        q.input(input);
        let out = render(&View::new(&q, "a.txt"), SCREEN, &room, &room);
        let mut changed = 0;
        for (i, (a, b)) in out.iter().zip(&base).enumerate() {
            if a != b {
                let (x, y) = (i % SCREEN.w, i / SCREEN.w);
                assert!(frame.contains(x, y), "({x}, {y}) changed outside the panel");
                changed += 1;
            }
        }
        assert!(changed > 0, "{input:?} changed nothing");
    }
}

/// Jarvis 615 item 5: a client whose window covers the whole screen paints
/// a hostile picture (stripes, and white blocks like a fake panel's rows).
/// The WM paints the picker from its own base, so the frame, panel and halo
/// included, equals the frame of a session with no client at all. The
/// discriminator: had the composed frame been passed instead, the panel
/// would differ.
#[test]
fn a_full_screen_client_never_reaches_the_frame() {
    let base: Vec<u32> = (0..SCREEN.w * SCREEN.h)
        .map(|i| 0x0010_1828 + ((i % SCREEN.w) as u32 & 0x0F))
        .collect();
    let client = Rect::new(0, 0, SCREEN.w, SCREEN.h);
    let composed: Vec<u32> = (0..SCREEN.w * SCREEN.h)
        .map(|i| {
            let (x, y) = (i % SCREEN.w, i / SCREEN.w);
            if !client.contains(x, y) {
                base[i]
            } else if (y / 40) % 2 == 0 && x % 300 < 240 {
                0x00FF_FFFF
            } else if x % 3 == 0 {
                0x00FF_00FF
            } else {
                0x0000_0000
            }
        })
        .collect();
    let mut p = picker(&["a.txt", "b.txt", "c.txt"], "b.txt");
    p.input(Input::ToggleStanding);
    let v = View::new(&p, "b.txt");
    let g = Geometry::new(SCREEN, true).unwrap();
    // The session with the hostile client: the WM passes its base.
    let with_client = render(&v, SCREEN, &composed, &base);
    // The session with no client.
    let no_client = render(&v, SCREEN, &base, &base);
    assert_eq!(with_client, no_client);
    // Discriminator: from the composed frame the panel would not match.
    let wrong = render(&v, SCREEN, &base, &composed);
    let f = g.frame();
    let differs = (f.y..f.bottom())
        .flat_map(|y| (f.x..f.right()).map(move |x| y * SCREEN.w + x))
        .any(|i| wrong[i] != no_client[i]);
    assert!(differs, "the hostile picture would have shown through");
}

/// Jarvis 615 item 6: the lowest WCAG ratio between each line's colour and
/// every ground pixel under its ink box (glass, lit row, dither included),
/// over a white room, a black room and a busy one, for every view shape,
/// is at least 4.5:1.
#[test]
fn every_text_pixel_background_meets_4_5_to_1() {
    let rooms: [(&str, Vec<u32>); 3] = [
        ("white", alloc::vec![0x00FF_FFFF; SCREEN.w * SCREEN.h]),
        ("black", alloc::vec![0; SCREEN.w * SCREEN.h]),
        ("busy", busy_room()),
    ];
    let mut on = picker(&["a.txt", "b.txt", "c.txt"], "b.txt");
    on.input(Input::ToggleStanding);
    let views = [
        (
            "suggested",
            View::new(&picker(&["a.txt", "b.txt"], "a.txt"), "a.txt"),
        ),
        ("whenever on", View::new(&on, "b.txt")),
        (
            "no whenever",
            View::new(&picker(&["a.txt"], "a.txt").without_standing(), "a.txt"),
        ),
        ("empty", View::new(&picker(&[], ""), "")),
    ];
    for (room_name, room) in &rooms {
        for (view_name, v) in &views {
            for mode in [Material::Glass, Material::ReduceTransparency] {
                let g = Geometry::new(SCREEN, v.standing.is_some())
                    .unwrap()
                    .with_mode(mode);
                let mut ground = alloc::vec![0u32; SCREEN.w * SCREEN.h];
                paint_ground(&mut ground, SCREEN.w, SCREEN, room, SCREEN.w, v, &g, SCREEN);
                for l in lines(v, &g) {
                    let b = l.ink_box().intersect(&g.panel);
                    assert!(!b.is_empty(), "{view_name}: `{}` has no box", l.text);
                    let mut worst = f64::INFINITY;
                    for y in b.y..b.bottom() {
                        for x in b.x..b.right() {
                            worst = worst.min(ratio(l.color, ground[y * SCREEN.w + x]));
                        }
                    }
                    assert!(
                        worst >= 4.5,
                        "{room_name} room, {view_name}, {mode:?}: `{}` at {worst:.2}:1",
                        l.text
                    );
                }
            }
        }
    }
}

/// I4: in Reduce Transparency the panel is opaque: wholly inside it, the
/// pixels are the same over any room (nothing of the room shows through),
/// while off the panel the room is still dimmed as in Glass.
#[test]
fn reduce_transparency_panel_ignores_the_room() {
    let mut p = picker(&["a.txt", "b.txt", "c.txt"], "b.txt");
    p.input(Input::ToggleStanding);
    let v = View::new(&p, "b.txt");
    let g = Geometry::new(SCREEN, true)
        .unwrap()
        .with_mode(Material::ReduceTransparency);
    let paint_over = |room: &[u32]| {
        let mut out = alloc::vec![0u32; SCREEN.w * SCREEN.h];
        paint(&mut out, SCREEN.w, SCREEN, room, SCREEN.w, &v, &g, SCREEN);
        out
    };
    let white = paint_over(&alloc::vec![0x00FF_FFFF; SCREEN.w * SCREEN.h]);
    let busy = paint_over(&busy_room());
    let inner = Rect::new(
        g.panel.x + 20,
        g.panel.y + 20,
        g.panel.w - 40,
        g.panel.h - 40,
    );
    for y in inner.y..inner.bottom() {
        for x in inner.x..inner.right() {
            let k = y * SCREEN.w + x;
            assert_eq!(white[k], busy[k], "({x},{y}) shows the room");
        }
    }
    // Glass, by contrast, carries the room into the panel.
    let gg = g.with_mode(Material::Glass);
    let mut a = alloc::vec![0u32; SCREEN.w * SCREEN.h];
    let mut b = a.clone();
    let white_room = alloc::vec![0x00FF_FFFF; SCREEN.w * SCREEN.h];
    paint(
        &mut a,
        SCREEN.w,
        SCREEN,
        &white_room,
        SCREEN.w,
        &v,
        &gg,
        SCREEN,
    );
    paint(
        &mut b,
        SCREEN.w,
        SCREEN,
        &busy_room(),
        SCREEN.w,
        &v,
        &gg,
        SCREEN,
    );
    let k = (inner.y + 5) * SCREEN.w + inner.x + 5;
    assert_ne!(a[k], b[k], "the discriminator: Glass shows the room");
    // Off the frame, both modes dim the room the same way.
    for (x, y) in [(5, 5), (SCREEN.w - 5, SCREEN.h - 5)] {
        let k = y * SCREEN.w + x;
        assert_eq!(white[k], a[k]);
    }
}

/// A damage repaint equals a full paint in Reduce Transparency too.
#[test]
fn reduce_transparency_damage_repaint_equals_a_full_paint() {
    let room = busy_room();
    let p = picker(&["a.txt", "b.txt", "c.txt", "d.txt"], "b.txt");
    let v = View::new(&p, "b.txt");
    let g = Geometry::new(SCREEN, true)
        .unwrap()
        .with_mode(Material::ReduceTransparency);
    let mut full = alloc::vec![0u32; SCREEN.w * SCREEN.h];
    paint(&mut full, SCREEN.w, SCREEN, &room, SCREEN.w, &v, &g, SCREEN);
    for clip in [g.row(1).unwrap(), g.standing(), g.frame()] {
        let mut part = full.clone();
        paint(&mut part, SCREEN.w, SCREEN, &room, SCREEN.w, &v, &g, clip);
        assert_eq!(part, full, "clip {clip:?}");
    }
}

/// `NEO_ATRIUM_PICKER_PREVIEW=/dir cargo test -p neo-atrium -- --ignored
/// picker_preview`: the 1080p glass desktop with the picker over it, as two
/// PPMs (Arthur's suggestion selected; the owner moved down one, with
/// "whenever" on). A host look; the scenario's capture is the proof.
#[test]
#[ignore = "host preview: writes PPMs only when NEO_ATRIUM_PICKER_PREVIEW is set"]
fn picker_preview() {
    extern crate std;
    let Ok(dir) = std::env::var("NEO_ATRIUM_PICKER_PREVIEW") else {
        return;
    };
    let (w, h) = (1920, 1080);
    let screen = Rect::new(0, 0, w, h);
    let scene = crate::scene::BaseScene::new(w, h, 640, 400, crate::material::Mode::Glass).unwrap();
    let (room, _) = crate::tests::render_scene(&scene, true);
    let listing = [
        "budget.txt",
        "letter-to-ada.txt",
        "notes.txt",
        "recipes.txt",
        "todo.txt",
        "trip-plan.txt",
    ];
    let mut p = picker(&listing, "notes.txt");
    let g = Geometry::new(screen, true).unwrap();
    for name in ["picker-suggested", "picker-moved-whenever"] {
        let v = View::new(&p, "notes.txt");
        let mut out = alloc::vec![0u32; w * h];
        paint(&mut out, w, screen, &room, w, &v, &g, screen);
        crate::tests::write_ppm(&alloc::format!("{dir}/{name}.ppm"), &out, w, h);
        p.input(Input::Down);
        p.input(Input::ToggleStanding);
    }
}
