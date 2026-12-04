// SPDX-License-Identifier: MPL-2.0
//! OT-127 I0: the Workfield's KATs.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::layout::Rect;
use crate::material::Mode;
use crate::scene::BaseScene;
use crate::workfield::{Geometry, Workfield};

fn list_root(turn: u32, steps: &[&str]) -> Workfield {
    Workfield {
        turn,
        intent: String::from("list /"),
        trail: steps.iter().map(|s| String::from(*s)).collect(),
        undo_note: String::from("nothing to undo: read-only"),
    }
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
    scene.set_workfield(Some(list_root(2, &["asked"]))).unwrap();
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
        let damage = scene
            .set_workfield(Some(list_root(2, &["asked", "opened Lens", "answered"])))
            .unwrap();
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
        let cleared = scene.set_workfield(None).unwrap();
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
    let damage = scene
        .set_workfield(Some(list_root(7, &["asked", "opened Lens"])))
        .unwrap();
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
    scene.set_workfield(Some(list_root(1, &["asked"]))).unwrap();
    let title = scene.layout.lens.unwrap().title_label;
    let after = paint(&scene);
    let differs = (title.y..title.bottom())
        .flat_map(|y| (title.x..title.right()).map(move |x| y * 1920 + x))
        .any(|i| before[i] != after[i]);
    assert!(differs, "the Lens's title did not change");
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
    scene
        .set_workfield(Some(list_root(2, &["asked", "opened Lens", "answered"])))
        .unwrap();
    let (buf, _) = crate::tests::render_scene(&scene, true);
    crate::tests::write_ppm(&path, &buf, 1920, 1080);
}
