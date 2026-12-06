// SPDX-License-Identifier: MPL-2.0
//! OT-127 I0: the Workfield's KATs.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::layout::Rect;
use crate::material::Mode;
use crate::scene::BaseScene;
use crate::workfield::{Geometry, Room, Surface, Workfield};

fn list_root(turn: u32, steps: &[&str]) -> Workfield {
    Workfield {
        turn,
        intent: String::from("list /"),
        trail: steps.iter().map(|s| String::from(*s)).collect(),
        undo_note: String::from("nothing to undo: read-only"),
        members: vec![Surface::client(0, 0), Surface::Lens],
    }
}

/// Open `wf` in `scene`; the damage it left to repaint.
fn open(scene: &mut BaseScene, wf: Workfield) -> Vec<Rect> {
    assert!(scene.open_workfield(wf), "the Workfield must be shown");
    scene.take_workfield_damage()
}

/// The 1080p desktop with the Lens shown, as `desktop_lens_boot` has it.
fn lens_scene(mode: Mode) -> BaseScene {
    let mut scene = BaseScene::with_lens(1920, 1080, 640, 400, mode).unwrap();
    assert!(scene.set_lens(true));
    scene
}

fn paint(scene: &BaseScene) -> Vec<u32> {
    let mut buf = vec![0u32; 1920 * 1080];
    scene.paint(&mut buf, 1920, true);
    buf
}

/// Hand-derived from the 1080p layout: Arthur's frame (674, 337, 656, 442)
/// and the docked Lens's frame (1362, 337, 376, 442) span x 674..1738,
/// y 337..779. The heading starts 132 rows above (205) and is 84 rows tall;
/// the tethers' rows are 289..321 (clear of the focus light at 323); the
/// trail starts 30 rows below the span (809) and is 78 rows tall; the anchor
/// is the span's centre column (674 + 1064/2 = 1206), 44 rows above (293);
/// each tether ends 16 rows above its member's top centre.
#[test]
fn geometry_1080p_hand_derived() {
    let members = [
        Rect::new(674, 337, 656, 442),
        Rect::new(1362, 337, 376, 442),
    ];
    let g = Geometry::new(&members, Rect::new(0, 0, 1920, 1080)).unwrap();
    assert_eq!(g.span, Rect::new(674, 337, 1064, 442));
    assert_eq!(g.heading, Rect::new(674, 205, 1064, 84));
    assert_eq!(g.tethers, Rect::new(674, 289, 1064, 32));
    assert_eq!(g.trail, Rect::new(674, 809, 1064, 78));
    assert_eq!(g.anchor, (1206, 293));
    assert_eq!(g.ends, vec![(1002, 321), (1550, 321)]);
    // Three beads: inset 80 from the span's edges, evenly spaced.
    assert_eq!(g.bead(0, 3), (754, 831));
    assert_eq!(g.bead(1, 3), (1206, 831));
    assert_eq!(g.bead(2, 3), (1658, 831));
    // The scene's own geometry for the 1080p Lens desktop is this one.
    let mut scene = lens_scene(Mode::Glass);
    open(&mut scene, list_root(2, &["asked"]));
    assert_eq!(scene.workfield_geometry(), Some(&g));
}

/// No room above or below: no Workfield (the scene is left as it was).
#[test]
fn no_room_no_workfield() {
    let screen = Rect::new(0, 0, 1920, 1080);
    assert!(Geometry::new(&[Rect::new(674, 131, 656, 442)], screen).is_none());
    assert!(Geometry::new(&[Rect::new(674, 132, 656, 442)], screen).is_some());
    assert!(Geometry::new(&[Rect::new(674, 600, 656, 442)], screen).is_none());
    assert!(Geometry::new(&[], screen).is_none());
}

/// A Workfield changes pixels only inside its regions and the Lens's title
/// box; clearing it restores the scene bit for bit (the kill-switch's
/// in-process half: with the feature built but no Workfield shown, the scene
/// is today's).
#[test]
fn workfield_draws_only_in_its_regions_and_clears_exactly() {
    for mode in [Mode::Glass, Mode::ReduceTransparency] {
        let mut scene = lens_scene(mode);
        let before = paint(&scene);
        let damage = open(
            &mut scene,
            list_root(2, &["asked", "opened Lens", "answered"]),
        );
        let after = paint(&scene);
        let mut changed = 0;
        for (i, (a, b)) in before.iter().zip(&after).enumerate() {
            if a != b {
                let (x, y) = (i % 1920, i / 1920);
                assert!(
                    damage.iter().any(|r| r.contains(x, y)),
                    "{mode:?}: ({x},{y}) changed outside the damage"
                );
                changed += 1;
            }
        }
        assert!(
            changed > 1000,
            "{mode:?}: the Workfield barely drew ({changed})"
        );
        let g = scene.workfield_geometry().unwrap().clone();
        for r in g.regions() {
            let n = (r.y..r.bottom())
                .flat_map(|y| (r.x..r.right()).map(move |x| (x, y)))
                .filter(|&(x, y)| before[y * 1920 + x] != after[y * 1920 + x])
                .count();
            assert!(n > 0, "{mode:?}: region {r:?} drew nothing");
        }
        scene.end_workfield(2);
        let cleared = scene.take_workfield_damage();
        assert!(
            paint(&scene) == before,
            "{mode:?}: clearing left pixels behind"
        );
        for r in g.regions() {
            assert!(
                cleared.contains(&r),
                "{mode:?}: clearing does not repaint {r:?}"
            );
        }
    }
}

/// Repainting the Workfield's damage alone gives a full paint's pixels.
#[test]
fn workfield_damage_repaint_matches_full_paint() {
    let mut scene = lens_scene(Mode::Glass);
    let damage = open(&mut scene, list_root(7, &["asked", "opened Lens"]));
    let full = paint(&scene);
    let mut part = full.clone();
    for r in &damage {
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                part[y * 1920 + x] = 0xDEAD;
            }
        }
    }
    for r in &damage {
        scene.paint_rect(&mut part, 1920, true, *r);
    }
    assert!(full == part);
}

/// The Lens's title says what it was lent while it is a member, and goes
/// back to "read-only" after.
#[test]
fn lens_title_names_its_holding() {
    let mut scene = lens_scene(Mode::Glass);
    let before = paint(&scene);
    open(&mut scene, list_root(1, &["asked"]));
    let title = scene.layout.lens.unwrap().title_label;
    let after = paint(&scene);
    let differs = (title.y..title.bottom())
        .flat_map(|y| (title.x..title.right()).map(move |x| y * 1920 + x))
        .any(|i| before[i] != after[i]);
    assert!(differs, "the Lens's title did not change");
}

/// Repaint `rects` of `buf` from `scene` (what the WM does with damage).
fn repaint(scene: &BaseScene, buf: &mut [u32], rects: &[Rect]) {
    for r in rects {
        scene.paint_rect(buf, 1920, true, *r);
    }
}

/// Jarvis #133 (1): the Workfield follows its members. A move and a resize
/// of the window under a shown Workfield recompute its geometry; the damage
/// the scene queues (the old place and the new) plus the frames' own
/// regions repaint to exactly a full paint, so nothing stays where it was.
#[test]
fn workfield_follows_a_moved_and_resized_window() {
    let mut scene = lens_scene(Mode::Glass);
    open(&mut scene, list_root(3, &["asked", "opened Lens"]));
    let mut shown = paint(&scene);
    let l = scene.layout;
    // A move (the Lens docked beside it), then a resize at the new place.
    for (x, y, w, h) in [
        (474, 300, l.client.w, l.client.h),
        (474, 300, l.client.w - 80, l.client.h - 40),
    ] {
        let before = scene.layout;
        let old = scene.workfield_geometry().unwrap().clone();
        assert!(scene.place_frame(x, y, w, h), "placed at {x},{y} {w}x{h}");
        let after = scene.layout;
        let g = scene.workfield_geometry().unwrap().clone();
        let lens = after.lens.unwrap().frame;
        assert_eq!(
            g,
            Geometry::new(&[after.frame, lens], after.screen).unwrap(),
            "the geometry is the moved members'"
        );
        assert_ne!(g, old);
        let damage = scene.take_workfield_damage();
        for r in old.regions().into_iter().chain(g.regions()) {
            assert!(damage.contains(&r), "damage misses {r:?}");
        }
        let mut rects = damage;
        for f in [before.frame, after.frame] {
            rects.push(f.grow(80).intersect(&after.screen));
        }
        for f in [before.lens, after.lens].into_iter().flatten() {
            rects.push(f.frame.grow(80).intersect(&after.screen));
        }
        repaint(&scene, &mut shown, &rects);
        assert!(
            shown == paint(&scene),
            "after {x},{y} {w}x{h}: stale Workfield pixels remain"
        );
    }
}

/// Jarvis #133 (2): a surface is a member of at most one Workfield; a
/// Workfield whose last member goes is gone; release removes a member
/// wherever it is.
#[test]
fn room_keeps_one_workfield_per_surface() {
    let field = |turn, members: &[Surface]| Workfield {
        members: members.to_vec(),
        ..list_root(turn, &["asked"])
    };
    let mut room = Room::default();
    room.open(field(1, &[Surface::client(0, 0), Surface::Lens]));
    assert_eq!(room.holder(Surface::Lens), Some(1));
    // Turn 2 takes the Lens: turn 1 keeps only Arthur.
    room.open(field(2, &[Surface::Lens]));
    assert_eq!(room.holder(Surface::Lens), Some(2));
    assert_eq!(room.fields()[0].members, vec![Surface::client(0, 0)]);
    // Turn 3 takes Arthur too: turn 1 has no member left and is gone.
    room.open(field(3, &[Surface::client(0, 0)]));
    let turns: Vec<u32> = room.fields().iter().map(|f| f.turn).collect();
    assert_eq!(turns, vec![2, 3]);
    // The Lens's client died: turn 2 loses it, and with it its last member.
    room.release(Surface::Lens);
    assert_eq!(room.holder(Surface::Lens), None);
    let turns: Vec<u32> = room.fields().iter().map(|f| f.turn).collect();
    assert_eq!(turns, vec![3]);
    room.end(3);
    assert!(room.fields().is_empty());
}

/// Jarvis #133 (2): the Lens leaves the scene without `lens::end`: it
/// leaves the Workfield, its tether goes, and the scene is exactly one whose
/// Workfield never held the Lens. (The WM noticing the Lens's process die and
/// hiding it is `desktop_workfield_death_boot`'s, which starts from the kill.)
#[test]
fn a_lens_gone_from_the_scene_leaves_its_workfield_with_its_tether() {
    let mut scene = lens_scene(Mode::Glass);
    open(&mut scene, list_root(4, &["asked", "opened Lens"]));
    assert_eq!(scene.workfield_geometry().unwrap().ends.len(), 2);
    assert!(scene.set_lens(false));
    assert_eq!(scene.room().holder(Surface::Lens), None);
    let g = scene
        .workfield_geometry()
        .expect("Arthur is still a member");
    assert_eq!(g.ends.len(), 1, "only Arthur's tether remains");
    let mut expect = BaseScene::with_lens(1920, 1080, 640, 400, Mode::Glass).unwrap();
    assert!(expect.open_workfield(Workfield {
        members: vec![Surface::client(0, 0)],
        ..list_root(4, &["asked", "opened Lens"])
    }));
    assert!(paint(&scene) == paint(&expect));
}

/// Jarvis #133 (2): an app launched directly after an intent is not
/// tethered. With the Terminal (slot 3) in front, Arthur's frame isn't on
/// screen: only the Lens is tethered, the Terminal never; with neither
/// member on screen nothing is drawn, and Arthur back in front brings it
/// back.
#[test]
fn a_directly_launched_app_stays_untethered() {
    let mut scene = lens_scene(Mode::Glass);
    open(&mut scene, list_root(5, &["asked", "opened Lens"]));
    scene.set_front(3, 1);
    assert_eq!(scene.room().holder(Surface::client(3, 1)), None);
    let g = scene.workfield_geometry().unwrap();
    let lens = scene.layout.lens.unwrap().frame;
    assert_eq!(g.ends, vec![(lens.x + lens.w / 2, lens.y - 16)]);
    assert!(scene.set_lens(false));
    assert!(scene.workfield_geometry().is_none(), "no member on screen");
    assert_eq!(scene.room().holder(Surface::client(0, 0)), Some(5));
    scene.set_front(0, 0);
    assert_eq!(scene.workfield_geometry().unwrap().ends.len(), 1);
}

/// Jarvis re-check (3): a member is a slot in its generation. A new client
/// in the slot a member's client left is a different surface: it inherits
/// neither the membership nor the tether.
#[test]
fn a_reused_slot_inherits_no_membership_or_tether() {
    let mut scene = lens_scene(Mode::Glass);
    scene.set_front(3, 1);
    open(
        &mut scene,
        Workfield {
            members: vec![Surface::client(3, 1), Surface::Lens],
            ..list_root(6, &["asked", "opened Lens"])
        },
    );
    assert_eq!(scene.workfield_geometry().unwrap().ends.len(), 2);
    // Slot 3's client ended without a release, and a new one took it.
    scene.set_front(3, 2);
    assert_eq!(scene.room().holder(Surface::client(3, 2)), None);
    let lens = scene.layout.lens.unwrap().frame;
    assert_eq!(
        scene.workfield_geometry().unwrap().ends,
        vec![(lens.x + lens.w / 2, lens.y - 16)],
        "only the Lens is tethered, not the slot's new client"
    );
}

/// Jarvis re-check (4): past the cap the oldest Workfield goes, except the
/// one holding the front surface, which is in use.
#[test]
fn the_cap_keeps_the_front_workfield() {
    let field = |turn: u32| Workfield {
        members: vec![Surface::client(turn as u8 - 1, 0)],
        ..list_root(turn, &["asked"])
    };
    let mut room = Room::default();
    room.set_front(Some(Surface::client(0, 0)));
    for turn in 1..=8 {
        room.open(field(turn));
    }
    room.open(field(9));
    let turns: Vec<u32> = room.fields().iter().map(|f| f.turn).collect();
    assert_eq!(turns, vec![1, 3, 4, 5, 6, 7, 8, 9], "turn 1 is in front");
    // With turn 1 no longer in front, it is the oldest again.
    room.set_front(Some(Surface::client(8, 0)));
    room.open(field(10));
    let turns: Vec<u32> = room.fields().iter().map(|f| f.turn).collect();
    assert_eq!(turns, vec![3, 4, 5, 6, 7, 8, 9, 10]);
}

/// `NEO_ATRIUM_WORKFIELD_PREVIEW=/out.ppm cargo test -p neo-atrium --features
/// workfield -- --ignored workfield_preview`: the 1080p Lens desktop with a
/// Workfield, as a PPM (a host look; the scenario's capture is the proof).
#[test]
#[ignore = "host preview: writes a PPM only when NEO_ATRIUM_WORKFIELD_PREVIEW is set"]
fn workfield_preview() {
    extern crate std;
    let Ok(path) = std::env::var("NEO_ATRIUM_WORKFIELD_PREVIEW") else {
        return;
    };
    let mut scene = lens_scene(Mode::Glass);
    open(
        &mut scene,
        list_root(2, &["asked", "opened Lens", "answered"]),
    );
    let (buf, _) = crate::tests::render_scene(&scene, true);
    crate::tests::write_ppm(&path, &buf, 1920, 1080);
}

/// I4: the Workfield's words stand on the bare desktop (no backing of their
/// own), so the desktop under its heading and trail must hold 4.5:1 for both
/// text colours at every pixel, in both materials. The ground is the scene
/// without the Workfield; the regions are where every word is drawn.
/// Discriminator: the words are drawn inside the regions (the check is on
/// the pixels they can land on).
#[test]
fn every_word_ground_meets_4_5_to_1_on_the_desktop() {
    use crate::contrast::ratio;
    use crate::scene::{LABEL_PRIMARY, LABEL_SECONDARY};
    let members = [
        Rect::new(674, 337, 656, 442),
        Rect::new(1362, 337, 376, 442),
    ];
    let g = Geometry::new(&members, Rect::new(0, 0, 1920, 1080)).unwrap();
    for mode in [Mode::Glass, Mode::ReduceTransparency] {
        let base = paint(&lens_scene(mode));
        let mut scene = lens_scene(mode);
        open(&mut scene, list_root(3, &["read /", "list /", "sort"]));
        let shown = paint(&scene);
        for (name, r) in [("heading", g.heading), ("trail", g.trail)] {
            let mut inked = 0;
            for y in r.y..r.bottom() {
                for x in r.x..r.right() {
                    let k = y * 1920 + x;
                    if shown[k] != base[k] {
                        inked += 1;
                    }
                    for ink in [LABEL_PRIMARY, LABEL_SECONDARY] {
                        let q = ratio(ink, base[k]);
                        assert!(q >= 4.5, "{mode:?} {name} ({x},{y}) {ink:06x}: {q:.2}:1");
                    }
                }
            }
            assert!(inked > 500, "{mode:?} {name}: only {inked} pixels drawn");
        }
        // Nothing of the Workfield is drawn outside its regions (the
        // members' own frames change too: the Lens names its holding).
        for y in 0..1080 {
            for x in 0..1920 {
                let k = y * 1920 + x;
                if shown[k] != base[k] && !members.iter().any(|m| m.contains(x, y)) {
                    assert!(
                        g.regions().iter().any(|r| r.contains(x, y)),
                        "{mode:?} ({x},{y}) drawn outside the regions"
                    );
                }
            }
        }
    }
}
