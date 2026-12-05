// SPDX-License-Identifier: MPL-2.0
//! OT-127 I0: the Workfield, one intent and everything it touched
//! (`docs/THINK-2026-12-04-interface-gap-and-ladder.md` §2; J.c.'s Q1 answer:
//! ordinary windows tethered to the intent by lines of light).
//!
//! The WM draws it; no client can. Above the windows that an intent opened:
//! a small "Workfield · turn N" label, the intent itself, and a line of light
//! under it. From that line, one tether runs down to each member window. Below
//! the windows, the turn's trail: one bead per step the WM saw, newest
//! brightest, with a note that says whether anything can be undone.
//!
//! Everything here is a pure function of the pixel position over the base
//! pixel below it, so repainting any damage rect gives the same pixels as a
//! full paint. Off (`workfield` not built), nothing here exists.

use alloc::string::String;
use alloc::vec::Vec;
use neo_text::layout::{draw_line, measure};
use neo_text::{Canvas, Font};

use crate::layout::Rect;
use crate::material::ELECTRIC_BLUE;
use crate::scene::{LABEL_PRIMARY, LABEL_SECONDARY};
use crate::wide::{dither, mix, widen};

/// Most trail steps one Workfield shows.
pub const MAX_STEPS: usize = 6;
/// The intent's size, and the labels'.
pub const INTENT_PX: f32 = 24.0;
pub const LABEL_PX: f32 = 12.0;
/// Rows above the members' top: the region's top, the label's and the
/// intent's baselines, the line of light, the tethers' anchor, the tethers'
/// ends (clear of the focus light, which reaches 14 px above a frame).
pub const ABOVE: usize = 132;
const LABEL_BASE: usize = 112;
const INTENT_BASE: usize = 72;
const LINE_Y: usize = 56;
const ANCHOR_Y: usize = 44;
const TETHER_END: usize = 16;
/// Rows below the members' bottom: the trail region's top, the beads'
/// centre, their labels' and the note's baselines, the region's height.
const TRAIL_TOP: usize = 30;
const BEAD_Y: usize = 22;
const BEAD_LABEL_BASE: usize = 48;
const NOTE_BASE: usize = 68;
pub const TRAIL_H: usize = 78;
/// Beads sit this far in from the members' outer edges.
const BEAD_INSET: usize = 80;

/// One intent and what it touched, as the WM saw it. A view of the turn: the
/// records themselves are Seat L's (OT-125 view model, THINK §4.1); until that
/// crate lands the WM fills this from what it does itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Workfield {
    /// The WM's number for the intent it handed Arthur (1 = the session's first).
    pub turn: u32,
    /// The intent, as typed.
    pub intent: String,
    /// The steps seen so far, oldest first (at most [`MAX_STEPS`] shown).
    pub trail: Vec<String>,
    /// What the trail says about undo (e.g. "nothing to undo: read-only").
    pub undo_note: String,
    /// The surfaces the turn opened or used, by identity, in tether order.
    /// A surface is a member of at most one Workfield ([`Room`]).
    pub members: Vec<Surface>,
}

/// A surface a Workfield can hold, by identity (not by where it is).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Surface {
    /// The client in the WM's slot `slot` (0 = Arthur), shown in the window
    /// frame while it is the front client. `generation` is the WM's count
    /// of clients that slot has held: a slot reused by a new client is a
    /// different surface, so it never inherits the old one's membership or
    /// tether.
    Client { slot: u8, generation: u32 },
    /// The Lens, shown beside the frame.
    Lens,
}

impl Surface {
    pub const fn client(slot: u8, generation: u32) -> Self {
        Self::Client { slot, generation }
    }
}

/// The most Workfields a room keeps. Past it the oldest goes first, except
/// the one holding the front surface, which is in use: the oldest other one
/// goes instead.
pub const MAX_FIELDS: usize = 8;

/// The room's Workfields, oldest first. Every operation keeps two rules:
/// a surface is a member of at most one Workfield, and a Workfield with no
/// members is gone.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Room {
    fields: Vec<Workfield>,
    /// The surface in front, whose Workfield the cap never evicts.
    front: Option<Surface>,
}

impl Room {
    /// Open (or update) `wf`'s turn. Its members leave any other Workfield.
    pub fn open(&mut self, wf: Workfield) {
        for f in self.fields.iter_mut().filter(|f| f.turn != wf.turn) {
            f.members.retain(|m| !wf.members.contains(m));
        }
        match self.fields.iter_mut().find(|f| f.turn == wf.turn) {
            Some(f) => *f = wf,
            None => self.fields.push(wf),
        }
        self.tidy();
    }

    /// `surface` is gone (closed, or its client died): it leaves its
    /// Workfield, and with it its tether.
    pub fn release(&mut self, surface: Surface) {
        for f in &mut self.fields {
            f.members.retain(|m| *m != surface);
        }
        self.tidy();
    }

    /// The turn's Workfield ends.
    pub fn end(&mut self, turn: u32) {
        self.fields.retain(|f| f.turn != turn);
    }

    /// The turn whose Workfield holds `surface`, if any.
    pub fn holder(&self, surface: Surface) -> Option<u32> {
        self.fields
            .iter()
            .find(|f| f.members.contains(&surface))
            .map(|f| f.turn)
    }

    pub fn fields(&self) -> &[Workfield] {
        &self.fields
    }

    /// `surface` is in front (in use): the cap keeps its Workfield.
    pub fn set_front(&mut self, surface: Option<Surface>) {
        self.front = surface;
    }

    fn tidy(&mut self) {
        self.fields.retain(|f| !f.members.is_empty());
        while self.fields.len() > MAX_FIELDS {
            let front = self.front;
            let oldest = self
                .fields
                .iter()
                .position(|f| front.is_none_or(|s| !f.members.contains(&s)))
                .expect("past the cap, at most one Workfield holds the front");
            self.fields.remove(oldest);
        }
    }
}

/// Where a Workfield draws, for its member windows' frames.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Geometry {
    /// The label, the intent and the line of light.
    pub heading: Rect,
    /// The tethers' rows.
    pub tethers: Rect,
    /// The beads, their labels and the undo note.
    pub trail: Rect,
    /// The members' union (the frames' outer bounds).
    pub span: Rect,
    /// The tethers start here and end above each member's top centre.
    pub anchor: (usize, usize),
    pub ends: Vec<(usize, usize)>,
}

impl Geometry {
    /// The Workfield around `members` (window frames) on `screen`, or `None`
    /// if there is no room above or below them.
    pub fn new(members: &[Rect], screen: Rect) -> Option<Self> {
        let first = *members.first()?;
        let span = members.iter().fold(first, |u, m| u.union(m));
        if span.y < screen.y + ABOVE || span.bottom() + TRAIL_TOP + TRAIL_H > screen.bottom() {
            return None;
        }
        let top = span.y - ABOVE;
        let heading = Rect::new(span.x, top, span.w, ABOVE - ANCHOR_Y - 4);
        let tethers = Rect::new(
            span.x,
            span.y - ANCHOR_Y - 4,
            span.w,
            ANCHOR_Y + 4 - TETHER_END,
        );
        let trail = Rect::new(span.x, span.bottom() + TRAIL_TOP, span.w, TRAIL_H);
        let anchor = (span.x + span.w / 2, span.y - ANCHOR_Y);
        let ends = members
            .iter()
            .map(|m| (m.x + m.w / 2, m.y - TETHER_END))
            .collect();
        Some(Self {
            heading,
            tethers,
            trail,
            span,
            anchor,
            ends,
        })
    }

    /// The three regions a Workfield paints (for damage).
    pub fn regions(&self) -> [Rect; 3] {
        [self.heading, self.tethers, self.trail]
    }

    /// Bead `i`'s centre of `n`: evenly spaced, inset from the span's edges.
    pub fn bead(&self, i: usize, n: usize) -> (usize, usize) {
        let y = self.trail.y + BEAD_Y;
        let left = self.span.x + BEAD_INSET;
        let width = self.span.w.saturating_sub(2 * BEAD_INSET);
        if n <= 1 {
            return (left + width / 2, y);
        }
        (left + width * i / (n - 1), y)
    }
}

/// Blend `color` at coverage `c` (0..=255) over `dst`'s pixel, dithered.
fn blend(dst: &mut [u32], stride: usize, x: usize, y: usize, color: u32, c: u32) {
    if c == 0 {
        return;
    }
    let p = &mut dst[y * stride + x];
    *p = dither(mix(widen(color), widen(*p), c.min(255)), x, y);
}

/// Coverage of a segment `width` px wide at pixel `(x, y)`'s centre.
fn segment_coverage(x: usize, y: usize, a: (usize, usize), b: (usize, usize), width: f32) -> u32 {
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    let (ax, ay) = (a.0 as f32 + 0.5, a.1 as f32 + 0.5);
    let (dx, dy) = (b.0 as f32 - a.0 as f32, b.1 as f32 - a.1 as f32);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (qx, qy) = (ax + t * dx - px, ay + t * dy - py);
    let d = libm::sqrtf(qx * qx + qy * qy);
    let cov = (width / 2.0 + 0.5 - d).clamp(0.0, 1.0);
    (cov * 255.0 + 0.5) as u32
}

/// Coverage of a disc of radius `r` centred on pixel `c` at pixel `(x, y)`.
fn disc_coverage(x: usize, y: usize, c: (usize, usize), r: f32) -> u32 {
    let dx = x as f32 - c.0 as f32;
    let dy = y as f32 - c.1 as f32;
    let d = libm::sqrtf(dx * dx + dy * dy);
    ((r + 0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32
}

/// OT-127 I2 (`undo-trail`): how each bead of the trail is drawn, and where
/// the handle is. `beads[i]` is bead `i`'s look (missing: plain); the handle
/// stands before bead `point` (`point` = the bead count: "now", after the
/// last). Built by `undo_trail::Trail::marks`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Marks {
    pub beads: Vec<Mark>,
    pub point: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mark {
    Plain,
    /// Can be undone: a warm shadow under the bead; dimmed while previewed
    /// (at or after the handle).
    Armed,
    /// Undone: a hollow bead.
    Used,
}

/// The undo shadow's colour (the interface THINK's warm undo light).
const UNDO_GOLD: u32 = 0x00F2_C14E;
/// The handle's half height, and its offset from a bead when at an end.
const HANDLE_HALF: usize = 13;
const HANDLE_END: usize = 18;

/// Paint `wf` at `g` into `dst`, clipped to `clip` (the damage being
/// repainted; the base under it is already there).
pub fn paint(
    dst: &mut [u32],
    stride: usize,
    screen: Rect,
    wf: &Workfield,
    g: &Geometry,
    clip: Rect,
) {
    paint_marked(dst, stride, screen, wf, g, clip, None);
}

/// [`paint`], with the trail drawn by `marks` (`None`: exactly [`paint`]).
pub fn paint_marked(
    dst: &mut [u32],
    stride: usize,
    screen: Rect,
    wf: &Workfield,
    g: &Geometry,
    clip: Rect,
    marks: Option<&Marks>,
) {
    let Some(mut font) = Font::from_bytes(neo_text::fonts::INTER_REGULAR) else {
        return;
    };
    let clip = clip.intersect(&screen);
    let steps = &wf.trail[..wf.trail.len().min(MAX_STEPS)];
    let n = steps.len();
    let intent_w = measure(&font, INTENT_PX, &wf.intent);
    let cx = g.anchor.0 as f32;
    // The line of light under the intent, its tethers, and the beads' rail.
    let line_y = g.span.y - LINE_Y;
    let half = (intent_w / 2.0) as usize + 8;
    let line = (g.anchor.0.saturating_sub(half), g.anchor.0 + half);
    let rail = (g.bead(0, n), g.bead(n.saturating_sub(1), n));
    for region in g.regions() {
        let r = region.intersect(&clip);
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                let mut c = 0;
                if y >= line_y && y <= line_y + 1 && x >= line.0 && x < line.1 {
                    c = 230;
                }
                for &end in &g.ends {
                    c = c.max(segment_coverage(x, y, g.anchor, end, 1.4) * 150 / 255);
                }
                if n > 1 {
                    c = c.max(segment_coverage(x, y, rail.0, rail.1, 1.2) * 110 / 255);
                }
                blend(dst, stride, x, y, ELECTRIC_BLUE, c);
                for i in 0..n {
                    let newest = i + 1 == n;
                    let (r, color) = if newest {
                        (6.5, 0x009C_C4FF)
                    } else {
                        (5.0, ELECTRIC_BLUE)
                    };
                    let centre = g.bead(i, n);
                    let mark =
                        marks.map(|m| (m.beads.get(i).copied().unwrap_or(Mark::Plain), m.point));
                    let cov = match mark {
                        None | Some((Mark::Plain, _)) => disc_coverage(x, y, centre, r),
                        Some((Mark::Armed, point)) => {
                            blend(
                                dst,
                                stride,
                                x,
                                y,
                                UNDO_GOLD,
                                disc_coverage(x, y, centre, r + 6.0) * 110 / 255,
                            );
                            let full = disc_coverage(x, y, centre, r);
                            if i >= point { full / 2 } else { full }
                        }
                        Some((Mark::Used, _)) => disc_coverage(x, y, centre, r)
                            .saturating_sub(disc_coverage(x, y, centre, r - 1.8)),
                    };
                    blend(dst, stride, x, y, color, cov);
                }
                if let Some(m) = marks
                    && n > 0
                {
                    let (hx, hy) = handle(g, n, m.point);
                    if x + 1 >= hx && x <= hx + 1 && y + HANDLE_HALF >= hy && y <= hy + HANDLE_HALF
                    {
                        blend(dst, stride, x, y, LABEL_PRIMARY, 230);
                    }
                }
            }
        }
    }
    let Some(mut canvas) = Canvas::new(dst, screen.w, screen.h, stride) else {
        return;
    };
    let to = |b: Rect| {
        let c = b.intersect(&clip);
        neo_text::Rect::new(c.x as i32, c.y as i32, c.w as i32, c.h as i32)
    };
    let heading = to(g.heading);
    if !heading.is_empty() {
        let mut label = String::from("Workfield \u{b7} turn ");
        push_u32(&mut label, wf.turn);
        let lw = measure(&font, LABEL_PX, &label);
        let base = (g.span.y - LABEL_BASE) as i32;
        draw_line(
            &mut canvas,
            &mut font,
            LABEL_PX,
            &label,
            cx - lw / 2.0,
            base,
            LABEL_SECONDARY,
            heading,
        );
        let base = (g.span.y - INTENT_BASE) as i32;
        draw_line(
            &mut canvas,
            &mut font,
            INTENT_PX,
            &wf.intent,
            cx - intent_w / 2.0,
            base,
            LABEL_PRIMARY,
            heading,
        );
    }
    let trail = to(g.trail);
    if !trail.is_empty() {
        for (i, step) in steps.iter().enumerate() {
            let (bx, _) = g.bead(i, n);
            let w = measure(&font, LABEL_PX, step);
            let base = (g.trail.y + BEAD_LABEL_BASE) as i32;
            let color = if i + 1 == n {
                LABEL_PRIMARY
            } else {
                LABEL_SECONDARY
            };
            draw_line(
                &mut canvas,
                &mut font,
                LABEL_PX,
                step,
                bx as f32 - w / 2.0,
                base,
                color,
                trail,
            );
        }
        let w = measure(&font, LABEL_PX, &wf.undo_note);
        let base = (g.trail.y + NOTE_BASE) as i32;
        draw_line(
            &mut canvas,
            &mut font,
            LABEL_PX,
            &wf.undo_note,
            cx - w / 2.0,
            base,
            LABEL_SECONDARY,
            trail,
        );
    }
}

/// The handle's centre column and row: halfway between the beads either side
/// of `point`, or [`HANDLE_END`] beyond the first or last bead.
pub fn handle(g: &Geometry, n: usize, point: usize) -> (usize, usize) {
    let (fx, y) = g.bead(0, n);
    let (lx, _) = g.bead(n.saturating_sub(1), n);
    let x = if point == 0 {
        fx.saturating_sub(HANDLE_END)
    } else if point >= n {
        lx + HANDLE_END
    } else {
        (g.bead(point - 1, n).0 + g.bead(point, n).0) / 2
    };
    (x, y)
}

/// Append `n` in decimal (no formatting machinery in `no_std`).
fn push_u32(s: &mut String, n: u32) {
    let mut digits = [0u8; 10];
    let mut i = digits.len();
    let mut v = n;
    loop {
        i -= 1;
        digits[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    for &d in &digits[i..] {
        s.push(d as char);
    }
}
