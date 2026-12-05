// SPDX-License-Identifier: MPL-2.0
//! The colour-vision check for the app hues (OT-127 I4), and the KATs that
//! no meaning is carried by colour alone.
//!
//! **Simulation.** Machado, Oliveira and Fernandes (2009), "A
//! Physiologically-based Model for Simulation of Color Vision Deficiency",
//! IEEE TVCG 15(6), severity 1.0 matrices, applied to linear sRGB and clamped
//! to [0, 1]. The numbers are read from colorspacious 1.1.2
//! (`colorspacious/cvd.py`, MIT), which carries the paper's table and applies
//! it in the same space.
//!
//! **Distance.** CIEDE2000 (CIE 142-2001) between CIELAB values (D65 white,
//! the sRGB matrix of IEC 61966-2-1). The implementation is checked against
//! the 34 pairs of Sharma, Wu and Dalal (2005), "The CIEDE2000
//! Color-Difference Formula: Implementation Notes, Supplementary Test Data,
//! and Mathematical Observations", Color Res. Appl. 30(1), table 1, as
//! colour-science 0.4.7 carries them (`colour/difference/tests/test_delta_e.py`,
//! BSD-3-Clause), read from the raw file.

use crate::app_hues::{
    APPS, App, MIN_BETWEEN, MIN_FROM_RESERVED, MIN_RESERVED_APART, RESERVED, UNTRUSTED_GREY, hue,
    name,
};
use crate::material::TrustState;

type Mat = [[f64; 3]; 3];

const NORMAL: Mat = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const PROTANOPIA: Mat = [
    [0.152286, 1.052583, -0.204868],
    [0.114503, 0.786281, 0.099216],
    [-0.003882, -0.048116, 1.051998],
];
const DEUTERANOPIA: Mat = [
    [0.367322, 0.860646, -0.227968],
    [0.280085, 0.672501, 0.047413],
    [-0.011820, 0.042940, 0.968881],
];
const TRITANOPIA: Mat = [
    [1.255528, -0.076749, -0.178779],
    [-0.078411, 0.930809, 0.147602],
    [0.004733, 0.691367, 0.303900],
];
const VISIONS: [(&str, Mat); 4] = [
    ("normal", NORMAL),
    ("protanopia", PROTANOPIA),
    ("deuteranopia", DEUTERANOPIA),
    ("tritanopia", TRITANOPIA),
];

fn linear(c: u32) -> f64 {
    let c = c as f64 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// `rgb` as a viewer with `m`'s vision sees it, in CIELAB (D65).
fn lab(rgb: u32, m: &Mat) -> [f64; 3] {
    let v = [
        linear((rgb >> 16) & 0xFF),
        linear((rgb >> 8) & 0xFF),
        linear(rgb & 0xFF),
    ];
    let s: [f64; 3] = core::array::from_fn(|i| {
        (m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2]).clamp(0.0, 1.0)
    });
    let x = 0.4124 * s[0] + 0.3576 * s[1] + 0.1805 * s[2];
    let y = 0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2];
    let z = 0.0193 * s[0] + 0.1192 * s[1] + 0.9505 * s[2];
    let d: f64 = 6.0 / 29.0;
    let f = |t: f64| {
        if t > d * d * d {
            t.cbrt()
        } else {
            t / (3.0 * d * d) + 4.0 / 29.0
        }
    };
    let (fx, fy, fz) = (f(x / 0.95047), f(y), f(z / 1.08883));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// CIEDE2000, with kL = kC = kH = 1.
fn de00(p: [f64; 3], q: [f64; 3]) -> f64 {
    let [l1, a1, b1] = p;
    let [l2, a2, b2] = q;
    let c7 = |c: f64| c.powi(7) / (c.powi(7) + 25f64.powi(7));
    let cb = (a1.hypot(b1) + a2.hypot(b2)) / 2.0;
    let g = 0.5 * (1.0 - c7(cb).sqrt());
    let (a1p, a2p) = ((1.0 + g) * a1, (1.0 + g) * a2);
    let (c1p, c2p) = (a1p.hypot(b1), a2p.hypot(b2));
    let h = |a: f64, b: f64| {
        if a == 0.0 && b == 0.0 {
            0.0
        } else {
            b.atan2(a).to_degrees().rem_euclid(360.0)
        }
    };
    let (h1, h2) = (h(a1p, b1), h(a2p, b2));
    let dl = l2 - l1;
    let dc = c2p - c1p;
    let dh = if c1p * c2p == 0.0 {
        0.0
    } else {
        let d = h2 - h1;
        if d > 180.0 {
            d - 360.0
        } else if d < -180.0 {
            d + 360.0
        } else {
            d
        }
    };
    let dhh = 2.0 * (c1p * c2p).sqrt() * (dh / 2.0).to_radians().sin();
    let lb = (l1 + l2) / 2.0;
    let cbp = (c1p + c2p) / 2.0;
    let hb = if c1p * c2p == 0.0 {
        h1 + h2
    } else if (h1 - h2).abs() <= 180.0 {
        (h1 + h2) / 2.0
    } else if h1 + h2 < 360.0 {
        (h1 + h2 + 360.0) / 2.0
    } else {
        (h1 + h2 - 360.0) / 2.0
    };
    let cos = |deg: f64| deg.to_radians().cos();
    let t = 1.0 - 0.17 * cos(hb - 30.0) + 0.24 * cos(2.0 * hb) + 0.32 * cos(3.0 * hb + 6.0)
        - 0.20 * cos(4.0 * hb - 63.0);
    let dth = 30.0 * (-((hb - 275.0) / 25.0).powi(2)).exp();
    let rc = 2.0 * c7(cbp).sqrt();
    let sl = 1.0 + 0.015 * (lb - 50.0).powi(2) / (20.0 + (lb - 50.0).powi(2)).sqrt();
    let sc = 1.0 + 0.045 * cbp;
    let sh = 1.0 + 0.015 * cbp * t;
    let rt = -(2.0 * dth).to_radians().sin() * rc;
    ((dl / sl).powi(2) + (dc / sc).powi(2) + (dhh / sh).powi(2) + rt * (dc / sc) * (dhh / sh))
        .sqrt()
}

fn distance(a: u32, b: u32, m: &Mat) -> f64 {
    de00(lab(a, m), lab(b, m))
}

// Sharma, Wu and Dalal (2005), table 1, as colour-science 0.4.7 carries it
const SHARMA: [([f64; 3], [f64; 3], f64); 34] = [
    (
        [50.0000, 2.6772, -79.7751],
        [50.0000, 0.0000, -82.7485],
        2.0425,
    ),
    (
        [50.0000, 3.1571, -77.2803],
        [50.0000, 0.0000, -82.7485],
        2.8615,
    ),
    (
        [50.0000, 2.8361, -74.0200],
        [50.0000, 0.0000, -82.7485],
        3.4412,
    ),
    (
        [50.0000, -1.3802, -84.2814],
        [50.0000, 0.0000, -82.7485],
        1.0000,
    ),
    (
        [50.0000, -1.1848, -84.8006],
        [50.0000, 0.0000, -82.7485],
        1.0000,
    ),
    (
        [50.0000, -0.9009, -85.5211],
        [50.0000, 0.0000, -82.7485],
        1.0000,
    ),
    (
        [50.0000, 0.0000, 0.0000],
        [50.0000, -1.0000, 2.0000],
        2.3669,
    ),
    (
        [50.0000, -1.0000, 2.0000],
        [50.0000, 0.0000, 0.0000],
        2.3669,
    ),
    (
        [50.0000, 2.4900, -0.0010],
        [50.0000, -2.4900, 0.0009],
        7.1792,
    ),
    (
        [50.0000, 2.4900, -0.0010],
        [50.0000, -2.4900, 0.0010],
        7.1792,
    ),
    (
        [50.0000, 2.4900, -0.0010],
        [50.0000, -2.4900, 0.0011],
        7.2195,
    ),
    (
        [50.0000, 2.4900, -0.0010],
        [50.0000, -2.4900, 0.0012],
        7.2195,
    ),
    (
        [50.0000, -0.0010, 2.4900],
        [50.0000, 0.0009, -2.4900],
        4.8045,
    ),
    (
        [50.0000, -0.0010, 2.4900],
        [50.0000, 0.0010, -2.4900],
        4.8045,
    ),
    (
        [50.0000, -0.0010, 2.4900],
        [50.0000, 0.0011, -2.4900],
        4.7461,
    ),
    (
        [50.0000, 2.5000, 0.0000],
        [50.0000, 0.0000, -2.5000],
        4.3065,
    ),
    (
        [50.0000, 2.5000, 0.0000],
        [73.0000, 25.0000, -18.0000],
        27.1492,
    ),
    (
        [50.0000, 2.5000, 0.0000],
        [61.0000, -5.0000, 29.0000],
        22.8977,
    ),
    (
        [50.0000, 2.5000, 0.0000],
        [56.0000, -27.0000, -3.0000],
        31.9030,
    ),
    (
        [50.0000, 2.5000, 0.0000],
        [58.0000, 24.0000, 15.0000],
        19.4535,
    ),
    ([50.0000, 2.5000, 0.0000], [50.0000, 3.1736, 0.5854], 1.0000),
    ([50.0000, 2.5000, 0.0000], [50.0000, 3.2972, 0.0000], 1.0000),
    ([50.0000, 2.5000, 0.0000], [50.0000, 1.8634, 0.5757], 1.0000),
    ([50.0000, 2.5000, 0.0000], [50.0000, 3.2592, 0.3350], 1.0000),
    (
        [60.2574, -34.0099, 36.2677],
        [60.4626, -34.1751, 39.4387],
        1.2644,
    ),
    (
        [63.0109, -31.0961, -5.8663],
        [62.8187, -29.7946, -4.0864],
        1.2630,
    ),
    (
        [61.2901, 3.7196, -5.3901],
        [61.4292, 2.2480, -4.9620],
        1.8731,
    ),
    (
        [35.0831, -44.1164, 3.7933],
        [35.0232, -40.0716, 1.5901],
        1.8645,
    ),
    (
        [22.7233, 20.0904, -46.6940],
        [23.0331, 14.9730, -42.5619],
        2.0373,
    ),
    (
        [36.4612, 47.8580, 18.3852],
        [36.2715, 50.5065, 21.2231],
        1.4146,
    ),
    (
        [90.8027, -2.0831, 1.4410],
        [91.1528, -1.6435, 0.0447],
        1.4441,
    ),
    (
        [90.9257, -0.5406, -0.9208],
        [88.6381, -0.8985, -0.7239],
        1.5381,
    ),
    (
        [6.7747, -0.2908, -2.4247],
        [5.8714, -0.0985, -2.2286],
        0.6377,
    ),
    (
        [2.0776, 0.0795, -1.1350],
        [0.9033, -0.0636, -0.5514],
        0.9082,
    ),
];

#[test]
fn de00_matches_sharmas_pairs() {
    for (i, (p, q, want)) in SHARMA.iter().enumerate() {
        let got = de00(*p, *q);
        assert!((got - want).abs() < 1e-4, "pair {}: {got} vs {want}", i + 1);
        // CIEDE2000 is symmetric; the data checks both orders.
        assert!(
            (de00(*q, *p) - want).abs() < 1e-4,
            "pair {} reversed",
            i + 1
        );
    }
}

/// Hand values: sRGB white is L* 100 with no chroma (to 0.02: the sRGB
/// matrix's four places put white a hair off D65).
#[test]
fn lab_matches_hand_values() {
    let w = lab(0x00FF_FFFF, &NORMAL);
    assert!(
        (w[0] - 100.0).abs() < 0.02 && w[1].abs() < 0.02 && w[2].abs() < 0.02,
        "{w:?}"
    );
    let k = lab(0, &NORMAL);
    assert_eq!(k, [0.0, 0.0, 0.0]);
    // Pure red under normal vision: L* 53.24, a* 80.09, b* 67.20 (the
    // textbook value).
    let r = lab(0x00FF_0000, &NORMAL);
    assert!((r[0] - 53.24).abs() < 0.05, "{r:?}");
    assert!((r[1] - 80.09).abs() < 0.1, "{r:?}");
    assert!((r[2] - 67.20).abs() < 0.1, "{r:?}");
}

/// Each simulation keeps white white (each matrix row sums to 1, to 6
/// places), and protanopia and deuteranopia make red and green much closer
/// than they are with normal vision: a check that the matrices are the
/// right way round.
#[test]
fn the_simulations_behave_like_their_deficiencies() {
    for (v, m) in VISIONS {
        for row in m {
            assert!((row.iter().sum::<f64>() - 1.0).abs() < 2e-6, "{v}");
        }
    }
    let normal = distance(0x00CC_3333, 0x0033_9933, &NORMAL);
    for m in [PROTANOPIA, DEUTERANOPIA] {
        assert!(distance(0x00CC_3333, 0x0033_9933, &m) < normal / 3.0);
    }
    let blue_yellow = distance(0x0033_66FF, 0x0099_9933, &NORMAL);
    assert!(distance(0x0033_66FF, 0x0099_9933, &TRITANOPIA) < blue_yellow / 2.0);
}

#[test]
fn the_reserved_colours_stay_apart_under_every_vision() {
    for (v, m) in VISIONS {
        for (i, (na, a)) in RESERVED.iter().enumerate() {
            for (nb, b) in &RESERVED[i + 1..] {
                let d = distance(*a, *b, &m);
                assert!(
                    d >= MIN_RESERVED_APART as f64,
                    "{v}: {na} and {nb} are {d:.1} apart"
                );
            }
        }
    }
}

#[test]
fn every_app_is_clear_of_every_reserved_colour_under_every_vision() {
    for (v, m) in VISIONS {
        for app in APPS {
            for (n, r) in RESERVED {
                let d = distance(hue(app), r, &m);
                assert!(
                    d >= MIN_FROM_RESERVED as f64,
                    "{v}: {app:?} is {d:.1} from {n}"
                );
            }
        }
    }
}

#[test]
fn the_apps_are_apart_under_normal_vision() {
    for (i, a) in APPS.iter().enumerate() {
        for b in &APPS[i + 1..] {
            let d = distance(hue(*a), hue(*b), &NORMAL);
            assert!(d >= MIN_BETWEEN as f64, "{a:?} and {b:?}: {d:.1}");
        }
    }
}

/// The first proposal's hues fail the check (kept here so the reason for the
/// change stays checkable): Files sits 2.5 from the undo gold under
/// deuteranopia, and Settings 3.3 from the denied magenta under protanopia.
#[test]
fn the_first_proposal_fails_the_check() {
    const FILES_V1: u32 = 0x0065_EB59;
    const SETTINGS_V1: u32 = 0x007E_59EB;
    assert!(distance(FILES_V1, 0x00F2_C14E, &DEUTERANOPIA) < 3.0);
    assert!(distance(SETTINGS_V1, crate::material::MAGENTA, &PROTANOPIA) < 3.5);
}

/// The untrusted grey is the untrusted glass over the void.
#[test]
fn the_untrusted_grey_is_the_untrusted_glass_over_the_void() {
    let t = TrustState::Untrusted.tint();
    let g = crate::material::glass(
        crate::wide::widen(crate::backdrop::VOID),
        t.frost,
        t.vibrancy,
        t.vibrancy_color,
    );
    let got = (g[0] >> 8) << 16 | (g[1] >> 8) << 8 | g[2] >> 8;
    assert_eq!(got, UNTRUSTED_GREY);
}

/// Not by colour alone, trust: every trust state has its own halo shape
/// (`material::TrustState::tint`, the `CapHalo` cue that survives Reduce
/// Transparency), including the three that share Electric Blue.
#[test]
fn every_trust_state_has_its_own_shape() {
    use TrustState::*;
    let states = [Owned, Tethered, UndoArmed, Denied, Untrusted];
    for (i, a) in states.iter().enumerate() {
        for b in &states[i + 1..] {
            assert_ne!(a.tint().halo, b.tint().halo, "{a:?} and {b:?}");
        }
    }
}

/// Not by colour alone, apps: every app has its own name under its chip.
#[test]
fn every_app_has_its_own_name() {
    for (i, a) in APPS.iter().enumerate() {
        assert!(!name(*a).is_empty());
        for b in &APPS[i + 1..] {
            assert_ne!(name(*a), name(*b));
        }
    }
}

/// Each app's 40 px icon (`assets/icons`), where it has one yet: Editor's
/// chip has not landed, and when it does its icon joins this list.
fn icon(app: App) -> Option<&'static [u8; 40 * 40 * 4]> {
    match app {
        App::Editor => None,
        App::Files => Some(include_bytes!("../assets/icons/files-40.rgba")),
        App::Terminal => Some(include_bytes!("../assets/icons/terminal-40.rgba")),
        App::Settings => Some(include_bytes!("../assets/icons/settings-40.rgba")),
        App::Browser => Some(include_bytes!("../assets/icons/browser-40.rgba")),
    }
}

/// An icon's drawing: the pixels that read as light on the chip (alpha at
/// least half, luma at least 90). The icons share a dark plate; what tells
/// them apart is what is drawn on it.
fn ink(icon: &[u8; 6400], i: usize) -> bool {
    let p = &icon[i * 4..i * 4 + 4];
    let luma = (p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32) / 10;
    p[3] >= 128 && luma >= 90
}

/// The share of the two icons' combined drawing that only one of them
/// covers, in hundredths.
fn silhouette_difference(a: &[u8; 6400], b: &[u8; 6400]) -> usize {
    let (mut either, mut one) = (0, 0);
    for i in 0..1600 {
        let (x, y) = (ink(a, i), ink(b, i));
        either += (x || y) as usize;
        one += (x != y) as usize;
    }
    one * 100 / either
}

/// Not by colour alone, apps: every pair of app icons differs in drawing by
/// at least half of their combined ink, so a chip is told apart in
/// greyscale. (Outlines alone are not enough: Files and Browser are both
/// box-shaped, and their outlines differ by only 27 in 100.)
#[test]
fn every_app_icon_has_its_own_silhouette() {
    assert_eq!(icon(App::Editor), None, "Editor's icon landed: check it");
    let with: alloc::vec::Vec<_> = APPS.iter().filter_map(|a| Some((*a, icon(*a)?))).collect();
    assert_eq!(with.len(), 4);
    for (i, (a, ia)) in with.iter().enumerate() {
        for (b, ib) in &with[i + 1..] {
            let d = silhouette_difference(ia, ib);
            assert!(d >= 50, "{a:?} and {b:?}: {d}%");
        }
    }
}

/// `rgb` as a viewer with `m`'s vision sees it, back in sRGB (for pictures).
fn simulate(rgb: u32, m: &Mat) -> u32 {
    let v = [
        linear((rgb >> 16) & 0xFF),
        linear((rgb >> 8) & 0xFF),
        linear(rgb & 0xFF),
    ];
    let enc = |i: usize| {
        let c = (m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2]).clamp(0.0, 1.0);
        let s = if c <= 0.0031308 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0).round() as u32
    };
    enc(0) << 16 | enc(1) << 8 | enc(2)
}

#[test]
fn simulate_under_normal_vision_is_the_identity() {
    for c in [
        0u32,
        0x00FF_FFFF,
        0x0012_3456,
        0x00EB_173B,
        crate::material::MAGENTA,
    ] {
        assert_eq!(simulate(c, &NORMAL), c);
    }
}

/// `NEO_ATRIUM_HUES_PREVIEW=out.ppm cargo test -p neo-atrium --lib --
/// --ignored hues_preview`: the five app chips, each with its icon, accent
/// ring and name, above the five reserved colours, as seen with normal
/// vision and under each simulation (one column each). The first column is
/// today's chips (every accent Electric Blue), for comparison.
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
    const CW: usize = 210;
    const COLS: usize = 5;
    const W: usize = CW * COLS;
    const H: usize = 520;
    // One column, drawn once per accent set, then simulated per column.
    let column = |themed: bool| {
        let mut px = vec![crate::backdrop::VOID; CW * H];
        for (i, app) in APPS.iter().enumerate() {
            let (x, y) = (20usize, 44 + i * 72);
            let accent = if themed {
                hue(*app)
            } else {
                crate::material::ELECTRIC_BLUE
            };
            let chip = crate::shape::RoundRect::new(x, y, 56, 56, 12);
            let ring = crate::shape::RoundRect::new(x + 4, y + 4, 48, 48, 24);
            let hole = crate::shape::RoundRect::new(x + 7, y + 7, 42, 42, 21);
            for yy in y..y + 56 {
                for xx in x..x + 56 {
                    let c = chip.coverage(xx, yy);
                    let a = ring.coverage(xx, yy).saturating_sub(hole.coverage(xx, yy));
                    let base = crate::wide::mix(
                        crate::wide::widen(0x0022_2A3C),
                        crate::wide::widen(px[yy * CW + xx]),
                        c,
                    );
                    let out = crate::wide::mix(crate::wide::widen(accent), base, a);
                    px[yy * CW + xx] = crate::wide::dither(out, xx, yy);
                }
            }
            if let Some(blob) = icon(*app) {
                for iy in 0..40 {
                    for ix in 0..40 {
                        let (xx, yy) = (x + 8 + ix, y + 8 + iy);
                        let k = (iy * 40 + ix) * 4;
                        let p = &mut px[yy * CW + xx];
                        // icons::blend_pixel's formula (`app-icons` is off here).
                        let a = blob[k + 3] as u32;
                        let ch = |sh: u32, v: u8| {
                            ((v as u32 * a + ((*p >> sh) & 0xFF) * (255 - a) + 127) / 255) << sh
                        };
                        *p = ch(16, blob[k]) | ch(8, blob[k + 1]) | ch(0, blob[k + 2]);
                    }
                }
            }
        }
        for (i, (_, c)) in RESERVED.iter().enumerate() {
            let (x, y) = (20 + i * 36, 420);
            for yy in y..y + 28 {
                for xx in x..x + 28 {
                    px[yy * CW + xx] = *c;
                }
            }
        }
        px
    };
    let today = column(false);
    let themed = column(true);
    let mut px = vec![0u32; W * H];
    let cols: [(&str, &[u32], Mat); COLS] = [
        ("today", &today, NORMAL),
        ("normal", &themed, NORMAL),
        ("protanopia", &themed, PROTANOPIA),
        ("deuteranopia", &themed, DEUTERANOPIA),
        ("tritanopia", &themed, TRITANOPIA),
    ];
    for (c, (_, src, m)) in cols.iter().enumerate() {
        for y in 0..H {
            for x in 0..CW {
                px[y * W + c * CW + x] = simulate(src[y * CW + x], m);
            }
        }
    }
    let mut font = Font::from_bytes(neo_text::fonts::INTER_REGULAR).unwrap();
    let mut canvas = Canvas::new(&mut px, W, H, W).unwrap();
    let clip = neo_text::Rect::new(0, 0, W as i32, H as i32);
    for (c, (title, _, _)) in cols.iter().enumerate() {
        let x0 = (c * CW) as f32 + 20.0;
        draw_line(
            &mut canvas,
            &mut font,
            14.0,
            title,
            x0,
            26,
            0x00C8_CDD2,
            clip,
        );
        for (i, app) in APPS.iter().enumerate() {
            let y = 44 + i * 72;
            if icon(*app).is_none() {
                draw_line(
                    &mut canvas,
                    &mut font,
                    18.0,
                    "E",
                    x0 + 22.0,
                    y as i32 + 35,
                    0x00FF_FFFF,
                    clip,
                );
            }
            draw_line(
                &mut canvas,
                &mut font,
                14.0,
                name(*app),
                x0 + 66.0,
                y as i32 + 33,
                0x00C8_CDD2,
                clip,
            );
        }
        draw_line(
            &mut canvas,
            &mut font,
            12.0,
            "reserved",
            x0,
            410,
            0x00C8_CDD2,
            clip,
        );
    }
    crate::tests::write_ppm(&path, &px, W, H);
}
