// SPDX-License-Identifier: MPL-2.0
//! OT-127 I1a: *What Arthur holds*, the grants view, drawn as a trusted panel
//! docked beside the Spine (`docs/THINK-2026-12-04-interface-i1-capabilities.md`
//! §1; the docked slot of the interface THINK §6a).
//!
//! Seat L owns what a grant is, what revoking does and the words of each mode;
//! its view model (`arthur_view_core`) feeds this one through [`Row::from_entry`]
//! and [`Vault::from_state`].
//! This module only draws a [`View`] of the WM's report and says which row a
//! key or a click chose. [`revoke_target`] names the row the owner asked to
//! revoke; the WM hands it to Seat L's `revoke()` and draws the result it gets
//! back. Nothing here can grant, revoke or change what a grant means.
//!
//! The view always starts with the vault line (its state only: never an item,
//! an origin or a count), then what Arthur holds now (lent for this request or
//! this turn), then his standing grants (whenever).
//!
//! The panel has the system halo, a double hairline no client material uses,
//! and its words are fixed here or come from the view. It covers the room
//! beside the Spine and leaves every other pixel alone. [`paint`] is a pure
//! function of the room's pixels: any damage rect repainted gives the same
//! pixels as a full paint.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use arthur_view_core::{Entry, Kind, VaultState, outcome};
use neo_text::layout::{draw_line, measure};
use neo_text::{Canvas, Font};

use crate::blur::blur_region;
use crate::layout::{BAR_H, Rect, SPINE_W};
use crate::material::{ELECTRIC_BLUE, Mode, RT_PANEL, glass};
use crate::scene::{LABEL_PRIMARY, LABEL_SECONDARY};
use crate::shape::RoundRect;
use crate::wide::{Wide, dither, mix, widen};

/// The panel's width.
pub const PANEL_W: usize = 480;
/// The gap between the panel and the Spine, the bar and the screen's foot.
pub const GAP: usize = 12;
/// A grant row's height (the chip line and the context line).
pub const ROW_H: usize = 56;
/// A section heading's height.
pub const HEAD_H: usize = 36;
/// The "and N more" line's height.
pub const MORE_H: usize = 28;
/// Inside the panel, from its top: the title's and the vault line's
/// baselines, and where the sections start.
const PAD: usize = 24;
const TITLE_BASE: usize = 44;
const VAULT_BASE: usize = 78;
const LIST_TOP: usize = 100;
/// From the panel's foot: the key hints' baseline, and the space they take.
const HINT_FROM_FOOT: usize = 22;
const FOOT_H: usize = 44;
/// The screen must be at least this tall for the panel (else no panel; the
/// WM shows nothing new).
const MIN_LIST_H: usize = ROW_H * 2 + HEAD_H * 2;
const RADIUS: usize = 14;
const HALO_OUT: usize = 4;
const FROST: u32 = 40;
const VIBRANCY: u32 = 26;
/// A scrim under the panel's footprint only: the room is dimmed toward
/// SCRIM before the blur, so the glass keeps the room's colour while every
/// word clears 4.5:1, and the room beside the panel stays live.
const SCRIM: u32 = 0x0006_0910;
const SCRIM_C: u32 = 190;
const DEEPEN_C: u32 = 120;
const ROW_LIT_C: u32 = 56;
const HAIRLINE_C: u32 = 200;
/// The mark before each row: a filled dot for a lend, a ring for a standing
/// grant ("kept"), both this wide, this far in from the row's left.
const MARK: usize = 10;
const MARK_INSET: usize = 10;
const TITLE_PX: f32 = 20.0;
const ROW_PX: f32 = 15.0;
const SMALL_PX: f32 = 12.0;

/// The words the panel adds.
pub const TITLE: &str = "What Arthur holds";
pub const LENT_HEAD: &str = "LENT NOW";
pub const WHENEVER_HEAD: &str = "WHENEVER";
pub const LENT_EMPTY: &str = "Nothing lent now.";
pub const WHENEVER_EMPTY: &str = "No standing grants.";
pub const CUT: &str = "cut";
/// A failed revoke's second line (Seat L, A0b-2 §2).
pub const NOT_TAKEN_BACK: &str = "Couldn't be taken back. Try again.";
/// A busy revoke's second line (Seat L's `RevokeResult::Busy`): nothing was
/// changed, and the earlier revokes holding it up clear when Arthur is done.
pub const NOT_YET: &str = "Not yet: try again once Arthur is done.";
pub const HINTS: &str = "Delete revoke    \u{2191}\u{2193} choose    Esc close";

/// The vault's state, as the WM reports it (Seat L's addition 4). Only the
/// state: the panel never shows an item, an origin or a count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Vault {
    NotSetUp,
    Locked,
    /// Unlocked at sign-in, at this local time.
    Unlocked {
        hour: u8,
        minute: u8,
    },
}

impl Vault {
    /// The vault line, always the view's first line.
    pub fn line(self) -> String {
        match self {
            Vault::NotSetUp => String::from("Passwords: not set up."),
            Vault::Locked => String::from("Passwords: locked. Sign in to unlock."),
            Vault::Unlocked { hour, minute } => {
                let mut s = String::new();
                let _ = write!(
                    s,
                    "Passwords: unlocked at sign-in, {hour:02}:{minute:02}. Super+L locks them."
                );
                s
            }
        }
    }
}

impl Vault {
    /// The panel's form of Seat L's `VaultState`. `local` turns the sign-in
    /// time (wall-clock seconds) into the owner's local hour and minute; the
    /// WM has the time zone.
    pub fn from_state(state: VaultState, local: impl Fn(u64) -> (u8, u8)) -> Self {
        match state {
            VaultState::NotSetUp => Vault::NotSetUp,
            VaultState::Locked => Vault::Locked,
            VaultState::Unlocked { since_s } => {
                let (hour, minute) = local(since_s);
                Vault::Unlocked { hour, minute }
            }
        }
    }
}

/// The rights lent (`FileRights` bits) in the picker's mode words: write
/// means "read and change", read alone "read", a listing alone "list".
pub const fn rights_words(bits: u16) -> &'static str {
    const READ: u16 = 1 << 0;
    const WRITE: u16 = 1 << 1;
    const READDIR: u16 = 1 << 3;
    if bits & WRITE != 0 {
        "read and change"
    } else if bits & READ != 0 {
        "read"
    } else if bits & READDIR != 0 {
        "list"
    } else {
        "use"
    }
}

/// How long a grant lasts (Seat L's addition 1, `scope`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scope {
    ThisRequest,
    ThisTurn,
    Whenever,
}

impl Scope {
    pub const fn words(self) -> &'static str {
        match self {
            Scope::ThisRequest => "this request",
            Scope::ThisTurn => "this turn",
            Scope::Whenever => "whenever",
        }
    }
}

impl Scope {
    /// Seat L's scope, or `None` for an entry that has none.
    pub const fn from_view(s: arthur_view_core::Scope) -> Option<Self> {
        match s {
            arthur_view_core::Scope::ThisRequest => Some(Scope::ThisRequest),
            arthur_view_core::Scope::ThisTurn => Some(Scope::ThisTurn),
            arthur_view_core::Scope::Standing => Some(Scope::Whenever),
            arthur_view_core::Scope::None => None,
        }
    }
}

/// One grant, as the WM reports it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Row<'a> {
    /// The object granted: a file's name, a folder, a host.
    pub object: &'a str,
    /// The rights in Seat L's mode words ("read", "read and change").
    pub rights: &'a str,
    pub scope: Scope,
    /// The second line: the turn's intent for a lend, when it was granted
    /// for a standing grant. The WM's words, from the view model.
    pub context: &'a str,
    /// Revoked, and the WM has Seat L's result: the row reads `cut`.
    pub cut: bool,
    /// A revoke of it failed (Seat L's `RevokeResult::Failed`: the record
    /// couldn't be rewritten, so the grant may still stand). The row stays,
    /// its second line saying so ([`NOT_TAKEN_BACK`]).
    pub failed: bool,
    /// A revoke of it was refused as busy (Seat L's `RevokeResult::Busy`):
    /// nothing changed; its second line says when to retry ([`NOT_YET`]).
    pub busy: bool,
}

impl<'a> Row<'a> {
    /// A row from a view-model entry, if it is a grant (active or revoked)
    /// with a scope. `context` is the second line, which the WM words (the
    /// turn's intent, or when it was granted).
    pub fn from_entry(entry: &'a Entry, context: &'a str) -> Option<Self> {
        if entry.kind != Kind::Grant {
            return None;
        }
        Some(Self {
            object: &entry.path,
            rights: rights_words(entry.rights),
            scope: Scope::from_view(entry.scope)?,
            context,
            cut: entry.outcome == outcome::GRANT_REVOKED,
            failed: false,
            busy: false,
        })
    }

    /// The chip's words: `object · rights · scope`. The same words the chip
    /// on the tether shows.
    pub fn chip(&self) -> String {
        let mut s = String::new();
        let _ = write!(
            s,
            "{} \u{b7} {} \u{b7} {}",
            self.object,
            self.rights,
            self.scope.words()
        );
        s
    }
}

/// Which list a row is in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Section {
    Lent,
    Whenever,
}

/// A row by its list and its index there.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RowRef {
    pub section: Section,
    pub index: usize,
}

/// A row's identity, which survives the list changing under it: its list,
/// its object, its rights and its scope (the grant `revoke` would name).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RowKey {
    pub section: Section,
    pub object: String,
    pub rights: String,
    pub scope: Scope,
}

impl Row<'_> {
    /// This row's identity in `section`.
    pub fn key(&self, section: Section) -> RowKey {
        RowKey {
            section,
            object: String::from(self.object),
            rights: String::from(self.rights),
            scope: self.scope,
        }
    }
}

/// What the panel shows.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    pub vault: Vault,
    pub lent: &'a [Row<'a>],
    pub whenever: &'a [Row<'a>],
    /// The selected row, by identity. When the list changes the selection
    /// follows the row; a row that left the list leaves nothing selected.
    pub selected: Option<&'a RowKey>,
}

impl<'a> View<'a> {
    /// The rows in order: `lent`, then `whenever`.
    pub fn len(&self) -> usize {
        self.lent.len() + self.whenever.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The `i`-th row over both lists.
    pub fn row_ref(&self, i: usize) -> Option<RowRef> {
        if i < self.lent.len() {
            Some(RowRef {
                section: Section::Lent,
                index: i,
            })
        } else if i < self.len() {
            Some(RowRef {
                section: Section::Whenever,
                index: i - self.lent.len(),
            })
        } else {
            None
        }
    }

    pub fn row(&self, r: RowRef) -> Option<&Row<'a>> {
        match r.section {
            Section::Lent => self.lent.get(r.index),
            Section::Whenever => self.whenever.get(r.index),
        }
    }

    /// The `i`-th row's identity.
    pub fn key(&self, i: usize) -> Option<RowKey> {
        let r = self.row_ref(i)?;
        Some(self.row(r)?.key(r.section))
    }

    /// Where the selected row is now (over `lent` then `whenever`), if it is
    /// still in the list.
    pub fn selected_index(&self) -> Option<usize> {
        let want = self.selected?;
        (0..self.len()).find(|&i| self.key(i).as_ref() == Some(want))
    }
}

/// The selection after Down (`down`) or Up, clamped to the rows. With no
/// selection, or one whose row has left the list, either key selects the
/// first row. The index comes from the current list, so it is always in
/// range.
pub fn step(view: &View<'_>, down: bool) -> Option<RowKey> {
    let len = view.len();
    if len == 0 {
        return None;
    }
    let i = match view.selected_index() {
        None => 0,
        Some(i) if down => (i + 1).min(len - 1),
        Some(i) => i.saturating_sub(1),
    };
    view.key(i)
}

/// The row Delete asks to revoke: the selected row, found by its identity in
/// the current list, unless it is cut. If the selected row has left the
/// list, nothing: Delete never names a row the owner didn't select. The WM
/// passes the row to Seat L's `revoke()`; this decides nothing else.
pub fn revoke_target(view: &View<'_>) -> Option<RowRef> {
    let r = view.row_ref(view.selected_index()?)?;
    (!view.row(r)?.cut).then_some(r)
}

/// One laid-out line of the list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Slot {
    Head(Section),
    /// A section with no rows: its empty line.
    Empty(Section),
    /// The row with this index over both lists.
    Row(usize),
    /// This many rows did not fit.
    More(usize),
}

/// Where the panel is on an output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Geometry {
    pub panel: Rect,
    /// The session's material: frosted glass, or Reduce Transparency's
    /// opaque panel (no blur, nothing of the room under the panel).
    pub mode: Mode,
}

impl Geometry {
    /// The panel docked beside the Spine, below the bar, on `screen`, or
    /// `None` if the screen can't hold it or its far edge would overflow.
    pub fn new(screen: Rect) -> Option<Self> {
        let x = SPINE_W + GAP;
        let y = BAR_H + GAP;
        if screen.w < x + PANEL_W + GAP || screen.h < y + LIST_TOP + MIN_LIST_H + FOOT_H + GAP {
            return None;
        }
        let px = screen.x.checked_add(x)?;
        let py = screen.y.checked_add(y)?;
        let h = screen.h - y - GAP;
        px.checked_add(PANEL_W + HALO_OUT + 1)?;
        py.checked_add(h + HALO_OUT + 1)?;
        Some(Self {
            panel: Rect::new(px, py, PANEL_W, h),
            mode: Mode::Glass,
        })
    }

    /// The same panel in `mode` (the session's Reduce Transparency setting).
    pub const fn with_mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    /// What changing the panel from `old` to `new` repaints. When the laid-
    /// out lines are the same, only the old and the new selected rows; when
    /// they differ (a row came, went or changed, or the list scrolled), the
    /// whole list with its "more" line; a vault change adds the vault line.
    pub fn damage(&self, old: &View<'_>, new: &View<'_>) -> Vec<Rect> {
        let (a, b) = (self.slots(old), self.slots(new));
        let mut out = Vec::new();
        if old.vault != new.vault {
            out.push(Rect::new(
                self.panel.x,
                self.panel.y + TITLE_BASE,
                self.panel.w,
                LIST_TOP - TITLE_BASE,
            ));
        }
        let same_rows = a == b
            && (0..old.len()).all(|i| {
                old.row_ref(i).and_then(|r| old.row(r)) == new.row_ref(i).and_then(|r| new.row(r))
            });
        if !same_rows {
            out.push(self.list());
            return out;
        }
        for v in [old, new] {
            if let Some(i) = v.selected_index()
                && let Some((_, r)) = a.iter().find(|(s, _)| *s == Slot::Row(i))
            {
                out.push(*r);
            }
        }
        out
    }

    /// The panel with its outer hairline: every pixel the panel draws.
    pub fn frame(&self) -> Rect {
        self.panel.grow(HALO_OUT + 1)
    }

    /// The list's area: below the vault line, above the key hints.
    pub fn list(&self) -> Rect {
        let p = self.panel;
        Rect::new(
            p.x + PAD - 12,
            p.y + LIST_TOP,
            PANEL_W - 2 * (PAD - 12),
            p.h - LIST_TOP - FOOT_H,
        )
    }

    /// The list laid out for `view`: each slot with its rectangle, top to
    /// bottom. The selected row is always shown: when the rows don't fit,
    /// the list starts late enough to show it, and a last line counts the
    /// rows left out.
    pub fn slots(&self, view: &View<'_>) -> Vec<(Slot, Rect)> {
        let mut all: Vec<Slot> = Vec::new();
        for (section, rows, base) in [
            (Section::Lent, view.lent.len(), 0),
            (Section::Whenever, view.whenever.len(), view.lent.len()),
        ] {
            all.push(Slot::Head(section));
            if rows == 0 {
                all.push(Slot::Empty(section));
            }
            all.extend((0..rows).map(|i| Slot::Row(base + i)));
        }
        let h = |s: &Slot| match s {
            Slot::Head(_) => HEAD_H,
            Slot::Empty(_) => ROW_H,
            Slot::Row(_) => ROW_H,
            Slot::More(_) => MORE_H,
        };
        let list = self.list();
        let fits = |from: usize| -> usize {
            // How many slots from `from` fit, leaving room for a More line
            // when some are left out.
            let mut used = 0;
            let mut n = 0;
            for s in &all[from..] {
                let left = all.len() - from - n - 1;
                let need = h(s) + if left > 0 { MORE_H } else { 0 };
                if used + need > list.h {
                    break;
                }
                used += h(s);
                n += 1;
            }
            n
        };
        let sel = view
            .selected_index()
            .and_then(|i| all.iter().position(|s| *s == Slot::Row(i)));
        let mut first = 0;
        if let Some(sel) = sel {
            while first < sel && first + fits(first) <= sel {
                first += 1;
            }
        }
        let shown = fits(first);
        let mut out = Vec::with_capacity(shown + 1);
        let mut y = list.y;
        for s in &all[first..first + shown] {
            out.push((*s, Rect::new(list.x, y, list.w, h(s))));
            y += h(s);
        }
        let hidden = all[..first]
            .iter()
            .chain(&all[first + shown..])
            .filter(|s| matches!(s, Slot::Row(_)))
            .count();
        if hidden > 0 {
            out.push((Slot::More(hidden), Rect::new(list.x, y, list.w, MORE_H)));
        }
        out
    }

    /// What a click at `(x, y)` lands on: a row, by its index over both lists.
    pub fn hit(&self, view: &View<'_>, x: usize, y: usize) -> Option<usize> {
        self.slots(view).into_iter().find_map(|(s, r)| match s {
            Slot::Row(i) if r.contains(x, y) => Some(i),
            _ => None,
        })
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

/// The mark's box for the row slot `r`.
fn mark_box(r: Rect) -> Rect {
    Rect::new(r.x + MARK_INSET, r.y + 13, MARK, MARK)
}

/// The panel's pixels without its words: the room outside the frame, the
/// panel, the selected row's light, the marks and hairlines. [`paint`]
/// draws [`lines`] over it; the contrast KAT checks each line against it.
#[allow(clippy::too_many_arguments)]
pub fn paint_ground(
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
    let at_room = |x: usize, y: usize| -> u32 { room[y * room_stride + x] };
    let p = g.panel;
    let frame = g.frame();
    let panel = RoundRect::new(p.x, p.y, p.w, p.h, RADIUS);
    let halo = Ring::new(RoundRect::new(
        p.x - HALO_OUT,
        p.y - HALO_OUT,
        p.w + 2 * HALO_OUT,
        p.h + 2 * HALO_OUT,
        RADIUS + HALO_OUT,
    ));
    let edge = Ring::new(panel.clone());
    let slots = g.slots(view);
    let lit = view.selected_index().and_then(|sel| {
        slots.iter().find_map(|(s, r)| {
            (*s == Slot::Row(sel)).then(|| RoundRect::new(r.x, r.y + 2, r.w, r.h - 4, 8))
        })
    });
    // Each shown row's mark: a filled dot for a lend, a ring for a kept
    // grant, none for a cut row.
    let marks: Vec<(RoundRect, bool)> = slots
        .iter()
        .filter_map(|(s, r)| match s {
            Slot::Row(i) => {
                let rr = view.row_ref(*i)?;
                let row = view.row(rr)?;
                if row.cut {
                    return None;
                }
                let b = mark_box(*r);
                Some((
                    RoundRect::new(b.x, b.y, b.w, b.h, MARK / 2),
                    rr.section == Section::Whenever,
                ))
            }
            _ => None,
        })
        .collect();
    let marks: Vec<(RoundRect, Option<Ring>)> = marks
        .into_iter()
        .map(|(rr, kept)| {
            let ring = kept.then(|| Ring::new(rr.clone()));
            (rr, ring)
        })
        .collect();
    let glassed = p.intersect(&clip);
    // Reduce Transparency: the panel is opaque, so no blur is made.
    let opaque = g.mode == Mode::ReduceTransparency;
    let blurred = (!glassed.is_empty() && !opaque).then(|| {
        blur_region(
            |x, y| mix(widen(SCRIM), widen(at_room(x, y)), SCRIM_C),
            screen.w,
            screen.h,
            (glassed.x, glassed.y, glassed.w, glassed.h),
        )
    });
    let blue = widen(ELECTRIC_BLUE);
    let line = widen(LABEL_SECONDARY);
    for y in clip.y..clip.bottom() {
        for x in clip.x..clip.right() {
            if !frame.contains(x, y) {
                dst[y * stride + x] = at_room(x, y);
                continue;
            }
            let below: Wide = widen(at_room(x, y));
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
                if let Some(lit) = &lit {
                    px = mix(blue, px, lit.coverage(x, y) * ROW_LIT_C / 255);
                }
                for (dot, ring) in &marks {
                    px = match ring {
                        Some(ring) => mix(blue, px, ring.coverage(x, y)),
                        None => mix(blue, px, dot.coverage(x, y)),
                    };
                }
                out = mix(px, below, cov);
            }
            out = mix(line, out, edge.coverage(x, y) * HAIRLINE_C / 255);
            out = mix(line, out, halo.coverage(x, y) * HAIRLINE_C / 255);
            dst[y * stride + x] = dither(out, x, y);
        }
    }
}

/// Paint the panel for `view` at `g` into `dst`, over `room` (the room's
/// pixels, `room_stride` wide), clipped to `clip`. Pixels outside
/// [`Geometry::frame`] are the room's, unchanged.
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
    paint_ground(dst, stride, screen, room, room_stride, view, g, clip);
    let clip = clip.intersect(&screen);
    let inside = g.panel.intersect(&clip);
    if inside.is_empty() {
        return;
    }
    let Some(mut font) = Font::from_bytes(neo_text::fonts::INTER_REGULAR) else {
        return;
    };
    let Some(mut canvas) = Canvas::new(dst, screen.w, screen.h, stride) else {
        return;
    };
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
            l.x,
            l.base as i32,
            l.color,
            clip_t,
        );
    }
}

/// One line of words on the panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub px: f32,
    pub text: String,
    pub x: f32,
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
            self.x as usize,
            self.base.saturating_sub(up),
            w as usize + 2,
            up + (self.px * 0.35) as usize + 1,
        )
    }
}

/// Every line of words on the panel for `view` at `g`, in drawing order:
/// the one list [`paint`] draws and the contrast KAT checks.
pub fn lines(view: &View<'_>, g: &Geometry) -> Vec<Line> {
    let p = g.panel;
    let slots = g.slots(view);
    let x0 = (p.x + PAD) as f32;
    let mut out = Vec::new();
    let mut text = |px: f32, s: &str, x: f32, base: usize, color: u32| {
        out.push(Line {
            px,
            text: String::from(s),
            x,
            base,
            color,
        });
    };
    text(TITLE_PX, TITLE, x0, p.y + TITLE_BASE, LABEL_PRIMARY);
    text(
        SMALL_PX,
        &view.vault.line(),
        x0,
        p.y + VAULT_BASE,
        LABEL_SECONDARY,
    );
    let row_x = x0 + (MARK_INSET + MARK + 2) as f32;
    let mut more = String::new();
    for (s, r) in &slots {
        match s {
            Slot::Head(section) => {
                let words = match section {
                    Section::Lent => LENT_HEAD,
                    Section::Whenever => WHENEVER_HEAD,
                };
                text(SMALL_PX, words, x0, r.y + 26, LABEL_SECONDARY);
            }
            Slot::Empty(section) => {
                let words = match section {
                    Section::Lent => LENT_EMPTY,
                    Section::Whenever => WHENEVER_EMPTY,
                };
                text(ROW_PX, words, x0, r.y + 24, LABEL_SECONDARY);
            }
            Slot::Row(i) => {
                let Some(row) = view.row_ref(*i).and_then(|rr| view.row(rr)) else {
                    continue;
                };
                let color = if row.cut {
                    LABEL_SECONDARY
                } else {
                    LABEL_PRIMARY
                };
                text(ROW_PX, &row.chip(), row_x, r.y + 24, color);
                // A failed revoke says so in the second line's place, in the
                // primary colour: the grant may still stand.
                if row.failed {
                    text(SMALL_PX, NOT_TAKEN_BACK, row_x, r.y + 44, LABEL_PRIMARY);
                } else if row.busy {
                    text(SMALL_PX, NOT_YET, row_x, r.y + 44, LABEL_PRIMARY);
                } else {
                    text(SMALL_PX, row.context, row_x, r.y + 44, LABEL_SECONDARY);
                }
                if row.cut {
                    text(
                        ROW_PX,
                        CUT,
                        (r.right() - 40) as f32,
                        r.y + 24,
                        LABEL_SECONDARY,
                    );
                }
            }
            Slot::More(n) => {
                more.clear();
                let _ = write!(more, "and {n} more");
                text(SMALL_PX, &more, x0, r.y + 18, LABEL_SECONDARY);
            }
        }
    }
    text(
        SMALL_PX,
        HINTS,
        x0,
        p.bottom() - HINT_FROM_FOOT,
        LABEL_SECONDARY,
    );
    out
}
