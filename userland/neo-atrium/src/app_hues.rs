// SPDX-License-Identifier: MPL-2.0
//! OT-127 I4: one dominant hue per app chip
//! (`docs/THINK-2026-12-04-interface-gap-and-ladder.md` §6b: each tool has
//! its own hue and silhouette, so apps are told apart faster).
//!
//! The limit is the room's meaning: a colour that states something must
//! never be mistaken for an app. So every app hue keeps at least
//! [`MIN_FROM_RESERVED`] degrees of hue from each [`RESERVED`] colour (the
//! trust materials, the undo light, Arthur's light), and at least
//! [`MIN_BETWEEN`] from every other app. Most of the free hue range is green
//! (between the undo gold and Arthur's cyan), so three apps share that band,
//! told apart by hue steps of 35 degrees.
//!
//! The hue goes on the chip's icon accent (today every icon's accent is
//! Electric Blue). Arthur, the Lens and Install keep the system colour: they
//! are not apps.

use crate::material::{ELECTRIC_BLUE, MAGENTA};

/// The apps with a chip (Editor when its chip lands).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum App {
    Editor,
    Files,
    Terminal,
    Settings,
    Browser,
}

pub const APPS: [App; 5] = [
    App::Editor,
    App::Files,
    App::Terminal,
    App::Settings,
    App::Browser,
];

/// Each app's accent: HSV(hue, 0.62, 0.92), hues 80, 115, 150, 255, 345.
pub const fn hue(app: App) -> u32 {
    match app {
        App::Editor => 0x00BA_EB59,
        App::Files => 0x0065_EB59,
        App::Terminal => 0x0059_EBA2,
        App::Settings => 0x007E_59EB,
        App::Browser => 0x00EB_597E,
    }
}

/// The colours that carry meaning in the room, which no app may resemble:
/// owned and tethered (Electric Blue), denied (magenta), the undo light
/// (gold) and Arthur's light (cyan, `presence`). Untrusted is a grey, kept
/// apart by saturation instead ([`MIN_SATURATION`]).
pub const RESERVED: [(&str, u32); 4] = [
    ("trust: owned and tethered", ELECTRIC_BLUE),
    ("trust: denied", MAGENTA),
    ("the undo light", 0x00F2_C14E),
    ("Arthur's light", 0x0040_E0FF),
];

pub const MIN_FROM_RESERVED: u32 = 30;
pub const MIN_BETWEEN: u32 = 30;
/// Saturation, in hundredths: well above the untrusted grey's 11.
pub const MIN_SATURATION: u32 = 50;

/// `rgb`'s hue in degrees and saturation in hundredths (HSV), in integers.
pub fn hue_sat(rgb: u32) -> (u32, u32) {
    let (r, g, b) = (
        ((rgb >> 16) & 0xFF) as i32,
        ((rgb >> 8) & 0xFF) as i32,
        (rgb & 0xFF) as i32,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    if d == 0 {
        return (0, 0);
    }
    let h = if max == r {
        60 * (g - b) / d
    } else if max == g {
        60 * (b - r) / d + 120
    } else {
        60 * (r - g) / d + 240
    };
    (h.rem_euclid(360) as u32, (d * 100 / max) as u32)
}

/// The angle between two hues, 0..=180.
pub fn hue_distance(a: u32, b: u32) -> u32 {
    let d = a.abs_diff(b) % 360;
    d.min(360 - d)
}
