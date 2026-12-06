// SPDX-License-Identifier: MPL-2.0
//! KATs for the app hues (OT-127 I4).

use crate::app_hues::{APPS, hue};

/// An accent is non-text UI: 3:1 against the chip's own floor (WCAG 1.4.11).
#[test]
fn every_accent_shows_on_the_chip() {
    const CHIP: u32 = 0x0022_2A3C;
    for app in APPS {
        let r = crate::contrast::ratio(hue(app), CHIP);
        assert!(r >= 3.0, "{app:?}: {r:.2}");
    }
}

/// The hues as the Spine paints them (`app-chips` with `app-icons`; CI's
/// `app-chips,app-icons,install-chip` step runs these). Atlas's relay 569
/// item 4: the rendered pixels, not the palette alone.
#[cfg(all(feature = "app-chips", feature = "app-icons"))]
mod rendered {
    use alloc::vec::Vec;

    use crate::app_hues::hue;
    use crate::contrast::ratio;
    use crate::icons::{APP_CHIP_APPS, APPS_HUED, NAME_BASELINE, SIZE, rect};
    use crate::layout::APP_CHIPS;
    use crate::material::Mode;
    use crate::scene::{BaseScene, ChipLook, LABEL_SECONDARY};

    const LOOKS: [ChipLook; 3] = [ChipLook::NotRunning, ChipLook::Front, ChipLook::Background];

    fn scene(mode: Mode, look: ChipLook, hued: bool) -> BaseScene {
        let mut s = BaseScene::with_home(1280, 800, 640, 400, mode).unwrap();
        s.set_app_chips(true);
        for i in 0..APP_CHIPS {
            s.set_app_look(i, look);
        }
        s.set_app_hues(hued);
        s
    }

    fn paint(s: &BaseScene) -> Vec<u32> {
        crate::tests::render_scene(s, true).0
    }

    /// The icon pixel under `(x, y)` on app chip `i`, if it is in its box
    /// and its label box (the painted part).
    fn blob_px(s: &BaseScene, i: usize, x: usize, y: usize) -> Option<[u8; 4]> {
        let l = s.layout;
        let at = rect(l.app_chip[i]);
        if !at.contains(x, y) || !l.app_label[i].contains(x, y) {
            return None;
        }
        let k = ((y - at.y) * SIZE + (x - at.x)) * 4;
        let b = APPS_HUED[i];
        Some([b[k], b[k + 1], b[k + 2], b[k + 3]])
    }

    /// Turning the hues on changes only the icons' ink: the chip's ground,
    /// its name, the dots and the rest of the room are the same pixels.
    #[test]
    fn hues_change_only_the_icon_ink() {
        for mode in [Mode::Glass, Mode::ReduceTransparency] {
            for look in LOOKS {
                let plain_scene = scene(mode, look, false);
                let plain = paint(&plain_scene);
                let hued = paint(&scene(mode, look, true));
                let mut changed = [0usize; APP_CHIPS];
                for (k, (a, b)) in plain.iter().zip(&hued).enumerate() {
                    if a == b {
                        continue;
                    }
                    let (x, y) = (k % 1280, k / 1280);
                    let i = (0..APP_CHIPS)
                        .find(|&i| blob_px(&plain_scene, i, x, y).is_some_and(|p| p[3] > 0))
                        .unwrap_or_else(|| {
                            panic!("{mode:?} {look:?}: ({x},{y}) changed off the icons' ink")
                        });
                    changed[i] += 1;
                }
                assert!(
                    changed.iter().all(|&n| n > 0),
                    "{mode:?} {look:?}: {changed:?}"
                );
            }
        }
    }

    /// The name's ink box on app chip `i`: Inter at 10 px, centred, on the
    /// chip's name baseline (as `scene::chip_text` draws it), from a full em
    /// above the baseline to the descenders, cut to the chip's label box.
    fn name_box(s: &BaseScene, i: usize, name: &str) -> crate::layout::Rect {
        let font = neo_text::Font::from_bytes(neo_text::fonts::INTER_REGULAR).unwrap();
        let w = neo_text::layout::measure(&font, 10.0, name);
        let chip = s.layout.app_chip[i];
        let cx = chip.x as f32 + chip.w as f32 / 2.0;
        let x0 = (cx - w / 2.0).floor() as usize - 1;
        let base = chip.y + NAME_BASELINE;
        crate::layout::Rect::new(x0, base - 10, w.ceil() as usize + 3, 14)
            .intersect(&s.layout.app_label[i])
    }

    /// Atlas's relay 569 item 4, and 620's coverage: where an icon's accent
    /// is solid, the painted pixel is the app's hue exactly; it reaches 3:1
    /// against every ground pixel of its chip (wholly inside the chip's
    /// hairline, not the running dot; WCAG 1.4.11); and the chip's name
    /// colour, `LABEL_SECONDARY`, reaches 4.5:1 against every ground pixel
    /// under the name's ink box (WCAG 1.4.3). The ground is the same scene
    /// painted with bare chips (no icons, no names). The name is unchanged
    /// by the hue (`hues_change_only_the_icon_ink`).
    #[test]
    fn painted_accents_are_the_hue_and_show_on_the_chip() {
        for mode in [Mode::Glass, Mode::ReduceTransparency] {
            for look in LOOKS {
                let s = scene(mode, look, true);
                let out = paint(&s);
                let mut bare = scene(mode, look, true);
                bare.set_bare_chips(true);
                let ground = paint(&bare);
                for (i, app) in APP_CHIP_APPS.into_iter().enumerate() {
                    let h = hue(app);
                    let rgb = [(h >> 16) as u8, (h >> 8) as u8, h as u8];
                    let mut solid = 0;
                    let at = rect(s.layout.app_chip[i]);
                    for y in at.y..at.bottom() {
                        for x in at.x..at.right() {
                            if let Some(p) = blob_px(&s, i, x, y)
                                && p[3] == 255
                                && p[..3] == rgb
                            {
                                assert_eq!(out[y * 1280 + x], h, "{mode:?} {look:?} {app:?}");
                                solid += 1;
                            }
                        }
                    }
                    assert!(solid > 0, "{mode:?} {look:?} {app:?}: no solid accent");
                    let chip = s.layout.app_chip[i];
                    let dot = s.layout.app_dot[i];
                    let mut worst_accent = f64::INFINITY;
                    let mut grounds = 0;
                    for y in chip.y..chip.bottom() {
                        for x in chip.x..chip.right() {
                            if s.app_inner_coverage(i, x, y) < 255 || dot.contains(x, y) {
                                continue;
                            }
                            worst_accent = worst_accent.min(ratio(h, ground[y * 1280 + x]));
                            grounds += 1;
                        }
                    }
                    let n = name_box(&s, i, crate::app_hues::name(app));
                    assert!(grounds > 1000 && !n.is_empty(), "{app:?}: {grounds} {n:?}");
                    let (mut worst_name, mut inked) = (f64::INFINITY, 0);
                    for y in n.y..n.bottom() {
                        for x in n.x..n.right() {
                            let k = y * 1280 + x;
                            worst_name = worst_name.min(ratio(LABEL_SECONDARY, ground[k]));
                            inked += usize::from(out[k] != ground[k]);
                        }
                    }
                    // The box is on the name: the name's ink is in it.
                    assert!(inked > 20, "{app:?}: name box off the name ({inked})");
                    assert!(
                        worst_accent >= 3.0,
                        "{mode:?} {look:?} {app:?}: accent {worst_accent:.2}:1"
                    );
                    assert!(
                        worst_name >= 4.5,
                        "{mode:?} {look:?} {app:?}: name {worst_name:.2}:1"
                    );
                }
            }
        }
    }
}
