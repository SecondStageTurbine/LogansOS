// SPDX-License-Identifier: MPL-2.0
//! OT-127 I1b: the file picker drawn as glass
//! (`docs/THINK-2026-12-04-interface-i1-capabilities.md` §2).
//!
//! Seat L's `picker-core` holds the picker's state and meaning; this module
//! only changes how it looks. Every word comes from `Picker::rows()` (the
//! mode's fixed title, the folder, the entries, the standing choice) or is
//! fixed here; none is Arthur's. The one thing the WM adds is the name Arthur
//! suggested, which only labels its row: `notes.txt  (Arthur suggested)`.
//! What is lent is always the selected row, which [`View::selected_path`]
//! takes from `Picker::selected_path`.
//!
//! The panel's mark is its place and frame: centred over the room, which is
//! dimmed everywhere behind it, with the system halo (a solid double
//! hairline no client material uses). A pointer click on a row is turned into
//! the keys' own inputs ([`click`]: Up or Down to the row, then Pick), so the
//! pointer and the keyboard can't pick different files.
//!
//! **"Outside every client rectangle" is a layer, not a place** (the THINK's
//! §2, Seat L's trusted-view rule). While the picker is up the WM holds the
//! client and composites only its own frames, so [`paint`] takes `base`: the
//! WM's own scene (backdrop and chrome) with **no client surface in it**,
//! never the composed frame. No client pixel reaches the panel, the halo or
//! anywhere else on the screen, even when a client's window covers the whole
//! screen (where no geometry could keep the panel outside it). The KAT
//! `a_full_screen_client_never_reaches_the_frame` holds the WM to that: the
//! picker frame of a session whose client paints a hostile picture over the
//! whole screen equals the frame of a session with no client at all. The WM
//! wiring (`desktop-picker-glass`) must pass the base, and
//! `desktop_picker_glass_boot` checks it on the screendump.
//!
//! [`paint`] is a pure function of `base`'s pixels.

use alloc::string::String;
use alloc::vec::Vec;

use neo_text::layout::{draw_line, measure};
use neo_text::{Canvas, Font};
use picker_core::{Input, Picker};

use crate::blur::blur_region;
use crate::layout::Rect;
use crate::material::{ELECTRIC_BLUE, Mode, RT_PANEL, glass};
use crate::scene::{LABEL_PRIMARY, LABEL_SECONDARY};
use crate::shape::RoundRect;
use crate::wide::{Wide, dither, mix, widen};

/// The rows of the listing shown at once (`Picker::rows`' window).
pub const VISIBLE: usize = 7;
pub const PANEL_W: usize = 640;
const MARGIN: usize = 32;
const PAD: usize = 32;
const RADIUS: usize = 16;
const HALO_OUT: usize = 4;
const TITLE_BASE: usize = 50;
const DIR_BASE: usize = 76;
const LIST_TOP: usize = 96;
const ROW_H: usize = 40;
const STANDING_GAP: usize = 12;
const STANDING_H: usize = 36;
const FOOT_H: usize = 24;
const KEYS_H: usize = 40;
const BOX: usize = 18;
const DIM: u32 = 0x0006_0910;
const DIM_C: u32 = 150;
const FROST: u32 = 40;
const VIBRANCY: u32 = 26;
const DEEPEN_C: u32 = 132;
const HAIRLINE_C: u32 = 200;
/// The selected row's fill.
const LIT_C: u32 = 150;
const TITLE_PX: f32 = 20.0;
const ROW_PX: f32 = 16.0;
const SMALL_PX: f32 = 13.0;
const TEXT_W: usize = PANEL_W - 2 * PAD;
/// Where a row's name starts, after its glyph.
const NAME_X: usize = PAD + 30;

/// `Picker::rows`' line for an empty listing.
const EMPTY_LINE: &str = "  (nothing here to choose)";
pub const SUGGESTED: &str = "  (Arthur suggested)";
pub const STANDING: &str = "Let Arthur use this whenever it needs to";
pub const STANDING_FOOT: &str = "Kept until you revoke it in What Arthur holds.";
pub const NOTHING: &str = "Nothing here to choose.";
pub const KEYS: &str = "Up/Down choose    Enter picks    Space whenever    Esc cancels";
pub const KEYS_NO_STANDING: &str = "Up/Down choose    Enter picks    Esc cancels";

/// One shown entry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    /// The name as the listing shows it (a folder's ends in `/`).
    pub name: String,
    pub selected: bool,
    pub folder: bool,
    /// Arthur suggested it (it was pre-selected for that reason only).
    pub suggested: bool,
}

/// The picker as the panel draws it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct View {
    pub title: String,
    pub dir: String,
    pub rows: Vec<Row>,
    /// `None`: "whenever" isn't offered (`Picker::without_standing`).
    pub standing: Option<bool>,
    selected_path: Option<String>,
}

impl View {
    /// The view of `picker`, whose request suggested `suggestion` (the name
    /// the WM pre-selected, as `Picker::new` was given it).
    pub fn new(picker: &Picker, suggestion: &str) -> Self {
        let lines = picker.rows(VISIBLE);
        let title = String::from(picker.mode().title());
        let dir = lines.get(1).cloned().unwrap_or_default();
        let mut rows = Vec::new();
        let mut standing = None;
        for line in lines.iter().skip(2) {
            if let Some(rest) = line.strip_prefix("[x] ") {
                debug_assert_eq!(rest, STANDING);
                standing = Some(true);
            } else if let Some(rest) = line.strip_prefix("[ ] ") {
                debug_assert_eq!(rest, STANDING);
                standing = Some(false);
            } else if line == EMPTY_LINE && picker.selected_path().is_none() {
                // Seat L's empty-listing line (a real entry of that name
                // would be selectable): no rows.
            } else if let Some(name) = line
                .strip_prefix("> ")
                .map(|n| (n, true))
                .or_else(|| line.strip_prefix("  ").map(|n| (n, false)))
            {
                let (name, selected) = name;
                let folder = name.ends_with('/');
                let bare = name.strip_suffix('/').unwrap_or(name);
                rows.push(Row {
                    name: String::from(name),
                    selected,
                    folder,
                    suggested: !suggestion.is_empty() && bare == suggestion,
                });
            }
            // The keys line is drawn from this module's own words.
        }
        Self {
            title,
            dir,
            rows,
            standing,
            selected_path: picker.selected_path(),
        }
    }

    /// What a pick now would lend: the picker's own selected path.
    pub fn selected_path(&self) -> Option<&str> {
        self.selected_path.as_deref()
    }

    /// The selected row's index among the shown rows.
    pub fn selected(&self) -> Option<usize> {
        self.rows.iter().position(|r| r.selected)
    }

    /// A row's words: its name, and the suggestion's label on Arthur's row.
    pub fn row_text(&self, i: usize) -> Option<String> {
        let row = self.rows.get(i)?;
        let mut s = row.name.clone();
        if row.suggested {
            s.push_str(SUGGESTED);
        }
        Some(s)
    }

    pub fn keys_line(&self) -> &'static str {
        if self.standing.is_some() {
            KEYS
        } else {
            KEYS_NO_STANDING
        }
    }

    /// The foot under the standing choice: what "whenever" means, shown only
    /// while it is on.
    pub fn foot(&self) -> Option<&'static str> {
        (self.standing == Some(true)).then_some(STANDING_FOOT)
    }
}

/// `s` cut to fit `width` pixels at `px` in Inter, with "…" when cut.
pub fn fit(s: &str, px: f32, width: usize) -> String {
    let Some(font) = Font::from_bytes(neo_text::fonts::INTER_REGULAR) else {
        return String::from(s);
    };
    if measure(&font, px, s) <= width as f32 {
        return String::from(s);
    }
    let mut cut = String::new();
    for c in s.chars() {
        cut.push(c);
        let mut probe = cut.clone();
        probe.push('\u{2026}');
        if measure(&font, px, &probe) > width as f32 {
            cut.pop();
            break;
        }
    }
    cut.push('\u{2026}');
    cut
}

/// What a click landed on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Hit {
    /// The `i`-th shown row.
    Row(usize),
    /// The standing choice's line.
    Standing,
}

/// A click as the keys' inputs: on a row, Up or Down to it and then Pick;
/// on the standing line, the Space toggle. Nothing for a row that isn't
/// shown, or when nothing is selected.
pub fn click(view: &View, hit: Hit) -> Vec<Input> {
    match hit {
        Hit::Standing if view.standing.is_some() => alloc::vec![Input::ToggleStanding],
        Hit::Standing => Vec::new(),
        Hit::Row(i) => {
            let Some(from) = view.selected() else {
                return Vec::new();
            };
            if i >= view.rows.len() {
                return Vec::new();
            }
            let step = if i < from { Input::Up } else { Input::Down };
            let mut inputs = alloc::vec![step; from.abs_diff(i)];
            inputs.push(Input::Pick);
            inputs
        }
    }
}

/// Where the panel is on an output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Geometry {
    pub panel: Rect,
    /// The session's material: frosted glass, or Reduce Transparency's
    /// opaque panel (no blur, nothing of the room under the panel).
    pub mode: Mode,
}

/// The panel's height for a view with `standing` offered.
pub const fn panel_h(standing: bool) -> usize {
    LIST_TOP
        + VISIBLE * ROW_H
        + if standing {
            STANDING_GAP + STANDING_H + FOOT_H
        } else {
            0
        }
        + KEYS_H
}

impl Geometry {
    /// The panel centred on `screen`, or `None` if the screen can't hold it
    /// (or its far edge would overflow).
    pub fn new(screen: Rect, standing: bool) -> Option<Self> {
        let h = panel_h(standing);
        if screen.w < PANEL_W + 2 * MARGIN || screen.h < h + 2 * MARGIN {
            return None;
        }
        let x = screen.x.checked_add((screen.w - PANEL_W) / 2)?;
        let y = screen.y.checked_add((screen.h - h) / 2)?;
        x.checked_add(PANEL_W + HALO_OUT + 1)?;
        y.checked_add(h + HALO_OUT + 1)?;
        Some(Self {
            panel: Rect::new(x, y, PANEL_W, h),
            mode: Mode::Glass,
        })
    }

    /// The same panel in `mode` (the session's Reduce Transparency setting).
    pub const fn with_mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    /// The panel with its halo.
    pub fn frame(&self) -> Rect {
        self.panel.grow(HALO_OUT + 1)
    }

    /// The `i`-th shown row.
    pub fn row(&self, i: usize) -> Option<Rect> {
        (i < VISIBLE).then(|| {
            let p = self.panel;
            Rect::new(
                p.x + PAD - 12,
                p.y + LIST_TOP + i * ROW_H,
                PANEL_W - 2 * (PAD - 12),
                ROW_H - 4,
            )
        })
    }

    /// The standing choice's line (its box and words).
    pub fn standing(&self) -> Rect {
        let p = self.panel;
        Rect::new(
            p.x + PAD - 12,
            p.y + LIST_TOP + VISIBLE * ROW_H + STANDING_GAP,
            PANEL_W - 2 * (PAD - 12),
            STANDING_H,
        )
    }

    /// What a click at `(x, y)` lands on, for `view`.
    pub fn hit(&self, view: &View, x: usize, y: usize) -> Option<Hit> {
        if view.standing.is_some() && self.standing().contains(x, y) {
            return Some(Hit::Standing);
        }
        (0..view.rows.len().min(VISIBLE))
            .find(|&i| self.row(i).is_some_and(|r| r.contains(x, y)))
            .map(Hit::Row)
    }
}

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

/// A row's glyph: a page (a file) or a tabbed folder, as outlines.
fn glyph(r: Rect, folder: bool) -> Vec<Ring> {
    let x = r.x + PAD - (PAD - 12) - 2;
    let cy = r.y + r.h / 2;
    if folder {
        alloc::vec![
            Ring::new(RoundRect::new(x, cy - 6, 20, 14, 2)),
            Ring::new(RoundRect::new(x, cy - 9, 9, 5, 2)),
        ]
    } else {
        // A narrow page with three text lines, so it never reads as the
        // standing choice's box.
        alloc::vec![
            Ring::new(RoundRect::new(x + 3, cy - 10, 13, 20, 1)),
            Ring::new(RoundRect::new(x + 6, cy - 5, 7, 2, 0)),
            Ring::new(RoundRect::new(x + 6, cy - 1, 7, 2, 0)),
            Ring::new(RoundRect::new(x + 6, cy + 3, 5, 2, 0)),
        ]
    }
}

/// The room's pixel as the picker dims it.
fn dim(px: u32) -> Wide {
    mix(widen(DIM), widen(px), DIM_C)
}

/// The output off the panel and its frame: the room's pixel dimmed (and
/// dithered at `(x, y)`), nothing else.
pub fn dimmed_room(px: u32, x: usize, y: usize) -> u32 {
    dither(dim(px), x, y)
}

/// [`paint`] without the words: the dimmed room, the glass, the lit row,
/// the glyphs, the standing box and the hairlines. The contrast KAT reads
/// the ground under every line [`lines`] draws.
#[allow(clippy::too_many_arguments)]
pub fn paint_ground(
    dst: &mut [u32],
    stride: usize,
    screen: Rect,
    base: &[u32],
    base_stride: usize,
    view: &View,
    g: &Geometry,
    clip: Rect,
) {
    let clip = clip.intersect(&screen);
    if clip.is_empty() {
        return;
    }
    let dimmed = |x: usize, y: usize| -> Wide { dim(base[y * base_stride + x]) };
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
    let lit = view
        .selected()
        .and_then(|i| g.row(i))
        .map(|r| RoundRect::new(r.x, r.y, r.w, r.h, 8));
    let glyphs: Vec<Ring> = view
        .rows
        .iter()
        .enumerate()
        .take(VISIBLE)
        .filter_map(|(i, row)| Some(glyph(g.row(i)?, row.folder)))
        .flatten()
        .collect();
    let s = g.standing();
    let boxed = RoundRect::new(s.x + 12, s.y + (s.h - BOX) / 2, BOX, BOX, 4);
    let box_ring = Ring::new(boxed.clone());
    let checked = view.standing == Some(true);
    let glassed = p.intersect(&clip);
    // Reduce Transparency: the panel is opaque, so no blur is made.
    let opaque = g.mode == Mode::ReduceTransparency;
    let blurred = (!glassed.is_empty() && !opaque).then(|| {
        blur_region(
            dimmed,
            screen.w,
            screen.h,
            (glassed.x, glassed.y, glassed.w, glassed.h),
        )
    });
    let blue = widen(ELECTRIC_BLUE);
    let line = widen(LABEL_SECONDARY);
    let ink = widen(LABEL_PRIMARY);
    for y in clip.y..clip.bottom() {
        for x in clip.x..clip.right() {
            let below = dimmed(x, y);
            let mut out = below;
            let cov = panel.coverage(x, y);
            if cov > 0 && glassed.contains(x, y) && (opaque || blurred.is_some()) {
                let mut px = match &blurred {
                    Some(b) => mix(
                        widen(RT_PANEL),
                        glass(b.at(x, y), FROST, VIBRANCY, ELECTRIC_BLUE),
                        DEEPEN_C,
                    ),
                    None => widen(RT_PANEL),
                };
                if let Some(l) = &lit {
                    px = mix(blue, px, l.coverage(x, y) * LIT_C / 255);
                }
                for g in &glyphs {
                    px = mix(ink, px, g.coverage(x, y));
                }
                if view.standing.is_some() {
                    if checked {
                        px = mix(blue, px, boxed.coverage(x, y));
                    }
                    px = mix(line, px, box_ring.coverage(x, y));
                }
                out = mix(px, below, cov);
            }
            out = mix(line, out, edge.coverage(x, y) * HAIRLINE_C / 255);
            out = mix(line, out, halo.coverage(x, y) * HAIRLINE_C / 255);
            dst[y * stride + x] = dither(out, x, y);
        }
    }
}

/// Paint the picker `view` at `g` into `dst`, over `base` (the WM's own
/// scene, no client surface in it: see the module docs), dimmed everywhere,
/// clipped to `clip`.
#[allow(clippy::too_many_arguments)]
pub fn paint(
    dst: &mut [u32],
    stride: usize,
    screen: Rect,
    base: &[u32],
    base_stride: usize,
    view: &View,
    g: &Geometry,
    clip: Rect,
) {
    paint_ground(dst, stride, screen, base, base_stride, view, g, clip);
    let clip = clip.intersect(&screen);
    let p = g.panel;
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
    for l in lines(view, g) {
        draw_line(
            &mut canvas,
            &mut font,
            l.px,
            &l.text,
            l.x as f32,
            l.base as i32,
            l.color,
            clip_t,
        );
    }
}

/// One line of the panel's words, where [`paint`] draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub px: f32,
    pub text: String,
    pub x: usize,
    /// The baseline's row.
    pub base: usize,
    pub color: u32,
}

impl Line {
    /// The box the line's ink can fall in: its measured width, from a full
    /// em above the baseline to the descenders below it.
    pub fn ink_box(&self) -> Rect {
        let w = Font::from_bytes(neo_text::fonts::INTER_REGULAR)
            .map_or(0.0, |f| measure(&f, self.px, &self.text));
        let up = self.px as usize;
        Rect::new(
            self.x,
            self.base.saturating_sub(up),
            w as usize + 1,
            up + (self.px * 0.35) as usize + 1,
        )
    }
}

/// Every line of words on the panel for `view` at `g`, in drawing order:
/// the one list [`paint`] draws and the contrast KAT checks.
pub fn lines(view: &View, g: &Geometry) -> Vec<Line> {
    let p = g.panel;
    let s = g.standing();
    let x0 = p.x + PAD;
    let mut out = Vec::new();
    let mut push = |px: f32, text: String, x: usize, base: usize, color: u32| {
        out.push(Line {
            px,
            text,
            x,
            base,
            color,
        });
    };
    push(
        TITLE_PX,
        fit(&view.title, TITLE_PX, TEXT_W),
        x0,
        p.y + TITLE_BASE,
        LABEL_PRIMARY,
    );
    push(
        SMALL_PX,
        fit(&view.dir, SMALL_PX, TEXT_W),
        x0,
        p.y + DIR_BASE,
        LABEL_SECONDARY,
    );
    if view.rows.is_empty()
        && let Some(r) = g.row(0)
    {
        push(ROW_PX, String::from(NOTHING), x0, r.y + 25, LABEL_SECONDARY);
    }
    for i in 0..view.rows.len().min(VISIBLE) {
        if let (Some(r), Some(words)) = (g.row(i), view.row_text(i)) {
            let words = fit(&words, ROW_PX, PANEL_W - NAME_X - PAD);
            push(ROW_PX, words, p.x + NAME_X, r.y + 25, LABEL_PRIMARY);
        }
    }
    if view.standing.is_some() {
        let x = s.x + 12 + BOX + 14;
        push(ROW_PX, String::from(STANDING), x, s.y + 24, LABEL_PRIMARY);
        if let Some(foot) = view.foot() {
            push(
                SMALL_PX,
                String::from(foot),
                x,
                s.bottom() + 16,
                LABEL_SECONDARY,
            );
        }
    }
    push(
        SMALL_PX,
        fit(view.keys_line(), SMALL_PX, TEXT_W),
        x0,
        p.bottom() - 16,
        LABEL_SECONDARY,
    );
    out
}
