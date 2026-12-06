// SPDX-License-Identifier: MPL-2.0
//! OT-127 I4: one dominant hue per app chip
//! (`docs/THINK-2026-12-04-interface-gap-and-ladder.md` §6b: each tool has
//! its own hue and silhouette, so apps are told apart faster).
//!
//! The limit is the room's meaning: a colour that states something must
//! never be mistaken for an app, for any owner, colour blind or not. So the
//! rule is perceptual, not a hue angle: under normal vision and under each
//! of protanopia, deuteranopia and tritanopia (Machado, Oliveira and
//! Fernandes 2009, severity 1), every app accent stays at least
//! [`MIN_FROM_RESERVED`] CIEDE2000 units from every [`RESERVED`] colour, and
//! those stay [`MIN_RESERVED_APART`] from each other. Under normal vision
//! the apps are also [`MIN_BETWEEN`] apart. Under a simulation two apps may
//! come close (the greens do, under protanopia); colour is never what tells
//! two apps apart, their icon's silhouette and their name are. The checks
//! live in `colour_vision_tests`.
//!
//! The hue goes on the chip's icon accent (today every icon's accent is
//! Electric Blue). Arthur, the Lens and Install keep the system colour: they
//! are not apps.
//!
//! **Wired** (`app-hues` with `app-icons` and `app-chips`): each app chip's
//! icon is a variant of its master with this hue in place of the one
//! Electric Blue accent (`icons::APPS_HUED`, rasterised and pinned by
//! `tools/icon-raster`). The scene's own accents (the focus accent, the held
//! dot, the running dot, the tick, the status mark) stay Electric Blue, the
//! system's colour. `app_hues_tests::rendered` checks the painted Spine: the
//! hue changes only the icons' ink; each solid accent pixel is the hue,
//! at 3:1 or more against every ground pixel of its chip (WCAG 1.4.11);
//! and the chip's name, drawn in `LABEL_SECONDARY` and unchanged by the
//! hue, is at 4.5:1 or more on that ground (WCAG 1.4.3).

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

/// Each app's accent, in the hue families of the first proposal (lime,
/// green, teal, violet, rose) with lightness and saturation moved until the
/// colour-vision check passes: HSV (70, 0.4, 1.0), (135, 0.4, 0.75),
/// (155, 0.8, 0.75), (294, 0.36, 0.76), (350, 0.9, 0.92). Settings was
/// (290, 0.4, 0.75), `#B373BF`, until the rendered check
/// (`app_hues_tests::rendered`) found it at 2.85:1 on the Spine's real glass
/// chip; `#BB7CC2` is the nearest violet (3.0 CIEDE2000 away) that keeps
/// 3:1 there (3.15:1) and every colour-vision floor.
pub const fn hue(app: App) -> u32 {
    match app {
        App::Editor => 0x00EE_FF99,
        App::Files => 0x0073_BF86,
        App::Terminal => 0x0026_BF80,
        App::Settings => 0x00BB_7CC2,
        App::Browser => 0x00EB_173B,
    }
}

/// The name under each chip: with the icon, what tells two apps apart.
pub const fn name(app: App) -> &'static str {
    match app {
        App::Editor => "Editor",
        App::Files => "Files",
        App::Terminal => "Terminal",
        App::Settings => "Settings",
        App::Browser => "Browser",
    }
}

/// The untrusted glass over the room's void: `TrustState::Untrusted`'s tint
/// (frost 96, no vibrancy) over `backdrop::VOID`. The trust KATs check it
/// against `material::glass`.
pub const UNTRUSTED_GREY: u32 = 0x0065_6878;

/// The colours that carry meaning in the room, which no app may resemble:
/// owned and tethered (Electric Blue), denied (magenta), the undo light
/// (gold), Arthur's light (cyan, `presence`) and untrusted (grey).
pub const RESERVED: [(&str, u32); 5] = [
    ("trust: owned and tethered", ELECTRIC_BLUE),
    ("trust: denied", MAGENTA),
    ("the undo light", 0x00F2_C14E),
    ("Arthur's light", 0x0040_E0FF),
    ("trust: untrusted", UNTRUSTED_GREY),
];

/// CIEDE2000 floors. A difference of about 1 is just noticeable between two
/// patches side by side; these ask for several times that, since a chip and
/// a trust light are seldom side by side.
///
/// Every app accent from every reserved colour, under every simulation.
pub const MIN_FROM_RESERVED: f32 = 8.0;
/// The reserved colours from each other, under every simulation. The floor
/// is set by the existing pair, Electric Blue and magenta, at 7.3 under
/// deuteranopia; each trust state also has its own halo shape.
pub const MIN_RESERVED_APART: f32 = 7.0;
/// The apps from each other, under normal vision only.
pub const MIN_BETWEEN: f32 = 6.0;
