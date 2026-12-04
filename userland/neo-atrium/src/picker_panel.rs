// SPDX-License-Identifier: MPL-2.0
//! OT-127 I1b: the file picker drawn as a glass trusted panel
//! (`docs/THINK-2026-12-04-interface-i1-capabilities.md` §2).
//!
//! Seat L's `picker-core` owns the picker's meaning: the mode, the listing,
//! the selection, the standing choice and the outcome. This module only
//! draws a [`View`] of that state. Nothing here can change what a pick
//! grants.
//!
//! The panel sits in the middle of the room, which is dimmed behind it,
//! outside every client rectangle. It has the system halo: a double hairline
//! that no client material uses. Its title is the mode's fixed words. The
//! suggested row says it was Arthur's suggestion. A pointer click maps to a
//! [`Target`], which the WM turns into the same inputs the keys give.
//!
//! [`paint`] is a pure function of the room's pixels: any damage rect
//! repainted gives the same pixels as a full paint.

use neo_text::layout::{draw_line, measure};
use neo_text::{Canvas, Font};

use crate::blur::blur_region;
use crate::layout::Rect;
use crate::material::{ELECTRIC_BLUE, RT_PANEL, glass};
use crate::scene::{LABEL_PRIMARY, LABEL_SECONDARY};
use crate::shape::RoundRect;
use crate::wide::{Wide, dither, mix, widen};

/// Rows of the listing shown at once.
pub const VISIBLE: usize = 7;
/// The panel's size.
pub const PANEL_W: usize = 720;
pub const PANEL_H: usize = HINT_BASE + 24;
/// One listing row's height.
pub const ROW_H: usize = 40;
/// The rows inside the panel, from its top: the title's and the folder's
/// baselines, the listing's top, the standing row's top, the foot note's
/// and the key hints' baselines.
const PAD: usize = 28;
const TITLE_BASE: usize = 54;
const FOLDER_BASE: usize = 86;
const LIST_TOP: usize = 104;
const STANDING_TOP: usize = LIST_TOP + VISIBLE * ROW_H + 12;
const FOOT_BASE: usize = STANDING_TOP + ROW_H + 24;
const HINT_BASE: usize = FOOT_BASE + 32;
/// The room must leave this much around the panel, or there is no panel
/// (the WM keeps the plain view).
const MARGIN: usize = 32;
const RADIUS: usize = 16;
/// The outer hairline of the system halo, this far outside the panel.
const HALO_OUT: usize = 4;
/// The room behind the panel: mixed toward `DIM` at coverage `DIM_C`.
const DIM: u32 = 0x0006_0910;
const DIM_C: u32 = 150;
/// The panel's glass: frost and vibrancy weights (out of 256).
const FROST: u32 = 40;
const VIBRANCY: u32 = 26;
/// The glass is deepened toward the panel colour at this coverage, so white
/// text stays legible over a bright room.
const DEEPEN_C: u32 = 120;
/// The selected row's light, and the hairlines' coverage.
const ROW_LIT_C: u32 = 92;
const HAIRLINE_C: u32 = 200;
/// The standing box: its size and its inset from the row's left edge.
const BOX: usize = 18;
const BOX_INSET: usize = 8;
const TITLE_PX: f32 = 22.0;
const ROW_PX: f32 = 16.0;
const SMALL_PX: f32 = 13.0;

/// The words the panel adds. The title is the mode's, passed in [`View`].
pub const SUGGESTED: &str = "Arthur suggested";
pub const STANDING: &str = "Let Arthur use this whenever it needs to";
pub const STANDING_NOTE: &str = "Kept until you revoke it in What Arthur holds.";
pub const EMPTY: &str = "Nothing here to choose";
pub const HINTS: &str = "Enter pick    Esc cancel    Space whenever    \u{2191}\u{2193} choose";

/// One entry of the listing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Entry<'a> {
    pub name: &'a str,
    pub folder: bool,
}

/// What the panel shows: a view of `picker-core`'s state.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    /// The mode's fixed words (`Mode::title()`).
    pub title: &'a str,
    /// The folder shown, absolute.
    pub folder: &'a str,
    pub entries: &'a [Entry<'a>],
    pub selected: usize,
    /// The entry Arthur suggested, if it is in the listing.
    pub suggested: Option<usize>,
    pub standing: bool,
}

/// The first entry shown: the selection kept near the middle, the same rule
/// as `picker-core`'s plain rows.
pub fn first_visible(len: usize, selected: usize) -> usize {
    selected
        .saturating_sub(VISIBLE / 2)
        .min(len.saturating_sub(VISIBLE))
}

/// What a pointer click landed on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    /// The entry with this index in the listing.
    Entry(usize),
    /// The standing choice.
    Standing,
}

/// Where the panel is on an output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Geometry {
    pub panel: Rect,
}

impl Geometry {
    /// The panel centred on `screen` (at the origin), or `None` if the screen
    /// can't hold it with [`MARGIN`] around it.
    pub fn new(screen: Rect) -> Option<Self> {
        if screen.w < PANEL_W + 2 * MARGIN || screen.h < PANEL_H + 2 * MARGIN {
            return None;
        }
        Some(Self {
            panel: Rect::new(
                screen.x + (screen.w - PANEL_W) / 2,
                screen.y + (screen.h - PANEL_H) / 2,
                PANEL_W,
                PANEL_H,
            ),
        })
    }

    /// The panel with its outer hairline: everything the panel draws over
    /// the dimmed room.
    pub fn frame(&self) -> Rect {
        self.panel.grow(HALO_OUT + 1)
    }

    /// The listing's `i`-th visible row (`i < VISIBLE`).
    pub fn row(&self, i: usize) -> Rect {
        Rect::new(
            self.panel.x + PAD - 12,
            self.panel.y + LIST_TOP + i * ROW_H,
            PANEL_W - 2 * (PAD - 12),
            ROW_H,
        )
    }

    /// The standing choice's row.
    pub fn standing(&self) -> Rect {
        Rect::new(
            self.panel.x + PAD - 12,
            self.panel.y + STANDING_TOP,
            PANEL_W - 2 * (PAD - 12),
            ROW_H,
        )
    }

    /// The standing choice's box.
    pub fn standing_box(&self) -> Rect {
        let row = self.standing();
        Rect::new(row.x + BOX_INSET, row.y + (ROW_H - BOX) / 2, BOX, BOX)
    }

    /// What a click at `(x, y)` lands on, for `view`.
    pub fn hit(&self, view: &View<'_>, x: usize, y: usize) -> Option<Target> {
        if self.standing().contains(x, y) {
            return Some(Target::Standing);
        }
        let first = first_visible(view.entries.len(), view.selected);
        (0..VISIBLE)
            .filter(|&i| first + i < view.entries.len())
            .find(|&i| self.row(i).contains(x, y))
            .map(|i| Target::Entry(first + i))
    }
}

/// The key steps that move the selection from `selected` to `target`:
/// (`true` for Down, the number of steps). The WM sends that many Up or Down
/// inputs and then Pick, so a click goes through the same path as the keys.
pub fn steps(selected: usize, target: usize) -> (bool, usize) {
    if target >= selected {
        (true, target - selected)
    } else {
        (false, selected - target)
    }
}

/// A one-pixel ring: a rounded shape and the same shape one pixel in.
struct Ring {
    outer: RoundRect,
    inner: RoundRect,
}

impl Ring {
    fn new(outer: RoundRect) -> Self {
        let inner = outer.inset1();
        Self { outer, inner }
    }

    fn coverage(&self, x: usize, y: usize) -> u32 {
        self.outer
            .coverage(x, y)
            .saturating_sub(self.inner.coverage(x, y))
    }
}

/// Paint the panel for `view` at `g` into `dst`, over `room` (the room's
/// pixels, `room_stride` wide), clipped to `clip`. Outside [`Geometry::frame`]
/// the room is only dimmed.
#[allow(clippy::too_many_arguments)]
pub fn paint(
    dst: &mut [u32],
    stride: usize,
    screen: Rect,
    room: &[u32],
    room_stride: usize,
    view: &View<'_>,
    g: &Geometry,
    clip: Rect,
) {
    let clip = clip.intersect(&screen);
    if clip.is_empty() {
        return;
    }
    let dimmed =
        |x: usize, y: usize| -> Wide { mix(widen(DIM), widen(room[y * room_stride + x]), DIM_C) };
    let p = g.panel;
    let panel = RoundRect::new(p.x, p.y, p.w, p.h, RADIUS);
    let halo = Ring::new(RoundRect::new(
        p.x - HALO_OUT,
        p.y - HALO_OUT,
        p.w + 2 * HALO_OUT,
        p.h + 2 * HALO_OUT,
        RADIUS + HALO_OUT,
    ));
    let edge = Ring::new(panel.clone());
    let first = first_visible(view.entries.len(), view.selected);
    let lit =
        (view.selected >= first && view.selected < first + VISIBLE && !view.entries.is_empty())
            .then(|| {
                let r = g.row(view.selected - first);
                RoundRect::new(r.x, r.y + 2, r.w, r.h - 4, 8)
            });
    let sbox = g.standing_box();
    let sbox_rr = RoundRect::new(sbox.x, sbox.y, sbox.w, sbox.h, 4);
    let sbox_ring = Ring::new(sbox_rr.clone());
    let glassed = p.intersect(&clip);
    let blurred = (!glassed.is_empty()).then(|| {
        blur_region(
            dimmed,
            screen.w,
            screen.h,
            (glassed.x, glassed.y, glassed.w, glassed.h),
        )
    });
    let blue = widen(ELECTRIC_BLUE);
    let line = widen(LABEL_SECONDARY);
    for y in clip.y..clip.bottom() {
        for x in clip.x..clip.right() {
            let below = dimmed(x, y);
            let mut out = below;
            let cov = panel.coverage(x, y);
            if cov > 0
                && let Some(b) = &blurred
                && glassed.contains(x, y)
            {
                let mut px = mix(
                    widen(RT_PANEL),
                    glass(b.at(x, y), FROST, VIBRANCY, ELECTRIC_BLUE),
                    DEEPEN_C,
                );
                if let Some(lit) = &lit {
                    px = mix(blue, px, lit.coverage(x, y) * ROW_LIT_C / 255);
                }
                if view.standing {
                    px = mix(blue, px, sbox_rr.coverage(x, y));
                } else {
                    px = mix(line, px, sbox_ring.coverage(x, y) * HAIRLINE_C / 255);
                }
                out = mix(px, below, cov);
            }
            out = mix(line, out, edge.coverage(x, y) * HAIRLINE_C / 255);
            out = mix(line, out, halo.coverage(x, y) * HAIRLINE_C / 255);
            dst[y * stride + x] = dither(out, x, y);
        }
    }
    let Some(mut font) = Font::from_bytes(neo_text::fonts::INTER_REGULAR) else {
        return;
    };
    let Some(mut canvas) = Canvas::new(dst, screen.w, screen.h, stride) else {
        return;
    };
    let inside = p.intersect(&clip);
    if inside.is_empty() {
        return;
    }
    let clip_t = neo_text::Rect::new(
        inside.x as i32,
        inside.y as i32,
        inside.w as i32,
        inside.h as i32,
    );
    let x0 = (p.x + PAD) as f32;
    let at = |row: usize| (p.y + row) as i32;
    let mut text = |px: f32, s: &str, x: f32, base: i32, color: u32| {
        draw_line(&mut canvas, &mut font, px, s, x, base, color, clip_t);
    };
    text(TITLE_PX, view.title, x0, at(TITLE_BASE), LABEL_PRIMARY);
    text(SMALL_PX, view.folder, x0, at(FOLDER_BASE), LABEL_SECONDARY);
    if view.entries.is_empty() {
        let r = g.row(0);
        text(ROW_PX, EMPTY, x0, (r.y + 26) as i32, LABEL_SECONDARY);
    }
    for i in 0..VISIBLE {
        let Some(entry) = view.entries.get(first + i) else {
            break;
        };
        let r = g.row(i);
        let base = (r.y + 26) as i32;
        let mut name = alloc::string::String::from(entry.name);
        if entry.folder {
            name.push('/');
        }
        text(ROW_PX, &name, x0, base, LABEL_PRIMARY);
        if view.suggested == Some(first + i) {
            let w = measure_inter(ROW_PX, &name);
            text(SMALL_PX, SUGGESTED, x0 + w + 14.0, base, LABEL_SECONDARY);
        }
    }
    let s = g.standing();
    let sx = (sbox.right() + 14) as f32;
    text(ROW_PX, STANDING, sx, (s.y + 26) as i32, LABEL_PRIMARY);
    if view.standing {
        text(SMALL_PX, STANDING_NOTE, sx, at(FOOT_BASE), LABEL_SECONDARY);
    }
    text(SMALL_PX, HINTS, x0, at(HINT_BASE), LABEL_SECONDARY);
}

/// A text's width in Inter at `px` (0 if the face won't load).
fn measure_inter(px: f32, s: &str) -> f32 {
    Font::from_bytes(neo_text::fonts::INTER_REGULAR).map_or(0.0, |f| measure(&f, px, s))
}
