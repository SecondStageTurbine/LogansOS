// SPDX-License-Identifier: MPL-2.0
//! KATs for the app hues (OT-127 I4).

use crate::app_hues::{
    APPS, MIN_BETWEEN, MIN_FROM_RESERVED, MIN_SATURATION, RESERVED, hue, hue_distance, hue_sat,
};

#[test]
fn hue_sat_matches_hand_values() {
    assert_eq!(hue_sat(0x00FF_0000), (0, 100));
    assert_eq!(hue_sat(0x0000_FF00), (120, 100));
    assert_eq!(hue_sat(0x0000_00FF), (240, 100));
    assert_eq!(hue_sat(0x00FF_00FF), (300, 100));
    assert_eq!(hue_sat(0x0080_8080), (0, 0));
    assert_eq!(hue_distance(350, 10), 20);
    assert_eq!(hue_distance(10, 190), 180);
}

#[test]
fn every_app_hue_is_clear_of_every_reserved_colour() {
    for app in APPS {
        let (h, s) = hue_sat(hue(app));
        assert!(s >= MIN_SATURATION, "{app:?} saturation {s}");
        for (name, rgb) in RESERVED {
            let (rh, _) = hue_sat(rgb);
            let d = hue_distance(h, rh);
            assert!(
                d >= MIN_FROM_RESERVED,
                "{app:?} ({h}°) is {d}° from {name} ({rh}°)"
            );
        }
    }
}

#[test]
fn the_apps_are_apart_from_each_other() {
    for (i, a) in APPS.iter().enumerate() {
        for b in &APPS[i + 1..] {
            let d = hue_distance(hue_sat(hue(*a)).0, hue_sat(hue(*b)).0);
            assert!(d >= MIN_BETWEEN, "{a:?} and {b:?} are {d}° apart");
        }
    }
}

/// An accent is non-text UI: 3:1 against the chip's own floor (WCAG 1.4.11).
#[test]
fn every_accent_shows_on_the_chip() {
    const CHIP: u32 = 0x0022_2A3C;
    for app in APPS {
        let r = crate::contrast::ratio(hue(app), CHIP);
        assert!(r >= 3.0, "{app:?}: {r:.2}");
    }
}

/// `NEO_ATRIUM_HUES_PREVIEW=out.ppm cargo test -p neo-atrium --lib --
/// --ignored hues_preview`: the five app chips today (every accent Electric
/// Blue) beside the same chips with their own hues.
#[test]
#[ignore = "host preview: writes a PPM only when NEO_ATRIUM_HUES_PREVIEW is set"]
fn hues_preview() {
    extern crate std;
    use alloc::vec;
    use neo_text::layout::draw_line;
    use neo_text::{Canvas, Font};

    let Ok(path) = std::env::var("NEO_ATRIUM_HUES_PREVIEW") else {
        return;
    };
    const W: usize = 640;
    const H: usize = 420;
    let mut px = vec![0x000A_0E27u32; W * H];
    let names = ["Editor", "Files", "Terminal", "Settings", "Browser"];
    let letters = ["E", "F", "T", "S", "B"];
    for (col, themed) in [(80usize, false), (380, true)] {
        for (i, app) in APPS.iter().enumerate() {
            let (x, y) = (col, 40 + i * 72);
            let accent = if themed {
                hue(*app)
            } else {
                crate::material::ELECTRIC_BLUE
            };
            let chip = crate::shape::RoundRect::new(x, y, 56, 56, 12);
            let ring = crate::shape::RoundRect::new(x + 8, y + 6, 40, 40, 20);
            let hole = crate::shape::RoundRect::new(x + 11, y + 9, 34, 34, 17);
            for yy in y..y + 56 {
                for xx in x..x + 56 {
                    let c = chip.coverage(xx, yy);
                    let a = ring.coverage(xx, yy).saturating_sub(hole.coverage(xx, yy));
                    let base = crate::wide::mix(
                        crate::wide::widen(0x0022_2A3C),
                        crate::wide::widen(px[yy * W + xx]),
                        c,
                    );
                    let out = crate::wide::mix(crate::wide::widen(accent), base, a);
                    px[yy * W + xx] = crate::wide::dither(out, xx, yy);
                }
            }
        }
    }
    let mut font = Font::from_bytes(neo_text::fonts::INTER_REGULAR).unwrap();
    let mut canvas = Canvas::new(&mut px, W, H, W).unwrap();
    let clip = neo_text::Rect::new(0, 0, W as i32, H as i32);
    for (col, title) in [(80.0, "today"), (380.0, "a hue per app")] {
        draw_line(
            &mut canvas,
            &mut font,
            14.0,
            title,
            col,
            24,
            0x00C8_CDD2,
            clip,
        );
        for (i, (n, l)) in names.iter().zip(letters).enumerate() {
            let y = 40 + i * 72;
            draw_line(
                &mut canvas,
                &mut font,
                18.0,
                l,
                col + 22.0,
                y as i32 + 33,
                0x00FF_FFFF,
                clip,
            );
            draw_line(
                &mut canvas,
                &mut font,
                14.0,
                n,
                col + 72.0,
                y as i32 + 33,
                0x00C8_CDD2,
                clip,
            );
        }
    }
    crate::tests::write_ppm(&path, &px, W, H);
}
