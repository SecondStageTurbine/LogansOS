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

    /// Where an icon's accent is solid, the painted pixel is the app's hue
    /// exactly; it reaches 3:1 against every ground pixel of its chip
    /// (sampled in the icon's box, clear of ink; WCAG 1.4.11); and the chip's
    /// name colour, `LABEL_SECONDARY`, reaches 4.5:1 on that same ground
    /// (WCAG 1.4.3). The name is unchanged by the hue
    /// (`hues_change_only_the_icon_ink`).
    #[test]
    fn painted_accents_are_the_hue_and_show_on_the_chip() {
        for mode in [Mode::Glass, Mode::ReduceTransparency] {
            for look in LOOKS {
                let s = scene(mode, look, true);
                let out = paint(&s);
                for (i, app) in APP_CHIP_APPS.into_iter().enumerate() {
                    let h = hue(app);
                    let rgb = [(h >> 16) as u8, (h >> 8) as u8, h as u8];
                    let (mut solid, mut worst_accent, mut worst_name) =
                        (0, f64::INFINITY, f64::INFINITY);
                    let at = rect(s.layout.app_chip[i]);
                    // The ground is sampled above the name's ink (10 px
                    // Inter: its tallest glyphs rise about 8 px above the
                    // baseline), which the icon box's last rows overlap.
                    let name_top = s.layout.app_chip[i].y + NAME_BASELINE - 12;
                    for y in at.y..at.bottom() {
                        for x in at.x..at.right() {
                            let Some(p) = blob_px(&s, i, x, y) else {
                                continue;
                            };
                            let px = out[y * 1280 + x];
                            if p[3] == 255 && p[..3] == rgb {
                                assert_eq!(px, h, "{mode:?} {look:?} {app:?} ({x},{y})");
                                solid += 1;
                            } else if p[3] == 0 && y < name_top {
                                worst_accent = worst_accent.min(ratio(h, px));
                                worst_name = worst_name.min(ratio(LABEL_SECONDARY, px));
                            }
                        }
                    }
                    assert!(solid > 0, "{mode:?} {look:?} {app:?}: no solid accent");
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
