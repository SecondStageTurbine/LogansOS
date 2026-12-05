// SPDX-License-Identifier: MPL-2.0
//! OT-127 I1c: the confirm for a consequential act, drawn as a trusted panel,
//! and the line an act done without one leaves
//! (`docs/THINK-2026-12-04-interface-i1-capabilities.md` §3).
//!
//! J.c.'s rule: an explicit instruction from the owner is the consent, so a
//! consequential act (pay, send, delete, submit, enroll) runs without a
//! confirm when it is exactly what he said. Seat L's matcher (deterministic,
//! no model) decides when a confirm is shown, and why: (a) Arthur reached the
//! act on its own, (b) a material detail differs from what the owner said,
//! (c) the instruction didn't come from the owner on the trusted channel.
//!
//! This module only draws that decision. Every word on the panel is built
//! from the structured request the WM passes in [`View`] or is fixed here;
//! none is Arthur's. Cancel is the default: Enter cancels until Tab has moved
//! to Confirm, and Esc always cancels ([`key`]). The confirm never offers
//! "always". [`paint`] is a pure function of the room's pixels.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use neo_text::layout::{draw_line, measure};
use neo_text::{Canvas, Font};

use crate::blur::blur_region;
use crate::layout::Rect;
use crate::material::{ELECTRIC_BLUE, MAGENTA, RT_PANEL, glass};
use crate::scene::{LABEL_PRIMARY, LABEL_SECONDARY};
use crate::shape::RoundRect;
use crate::wide::{Wide, dither, mix, widen};

pub const PANEL_W: usize = 760;
pub const PANEL_H: usize = 360;
const MARGIN: usize = 32;
const PAD: usize = 32;
const RADIUS: usize = 16;
const HALO_OUT: usize = 4;
/// Baselines from the panel's top: the act's line, the "you said" rows, the
/// reason line; the buttons' row.
const ACT_BASE: usize = 58;
const SAID_TOP: usize = 84;
const SAID_ROW_H: usize = 36;
const REASON_BASE: usize = 236;
const BUTTON_TOP: usize = 280;
const BUTTON_W: usize = 140;
const BUTTON_H: usize = 44;
const BUTTON_GAP: usize = 16;
const DIM: u32 = 0x0006_0910;
const DIM_C: u32 = 150;
const FROST: u32 = 40;
const VIBRANCY: u32 = 26;
const DEEPEN_C: u32 = 120;
const HAIRLINE_C: u32 = 200;
/// The focused button's fill, and the other's.
const FOCUS_C: u32 = 170;
const BUTTON_C: u32 = 60;
const ACT_PX: f32 = 20.0;
const ROW_PX: f32 = 16.0;
const SMALL_PX: f32 = 13.0;
/// The most mismatched fields shown side by side (the panel's height).
pub const MAX_SAID: usize = 3;

pub const CANCEL: &str = "Cancel";
pub const CONFIRM: &str = "Confirm";
pub const HINTS: &str = "Enter cancels    Tab then Enter confirms    Esc cancels";

/// Where the instruction came from, for case (c).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    Page,
    File,
    Message,
    Memory,
}

impl Source {
    pub const fn words(self) -> &'static str {
        match self {
            Source::Page => "text on a web page",
            Source::File => "a file",
            Source::Message => "a message",
            Source::Memory => "Arthur's memory",
        }
    }
}

/// One material field of the act (Seat L's table per kind).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Field<'a> {
    /// The field's name, as the act line shows it: "Amount", "To".
    pub label: &'a str,
    /// The field as a noun, for its reason line: "amount", "recipient".
    pub noun: &'a str,
    /// What the act is about to use.
    pub value: &'a str,
    /// What the owner said for this field, when the matcher found it differs
    /// (case b). `None`: it matches, or there is no owner's word (a, c).
    pub said: Option<&'a str>,
}

/// Why the confirm is shown: the matcher's case.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reason<'a> {
    /// (a) Arthur reached the act on its own, working on this intent.
    OwnInitiative { intent: &'a str },
    /// (b) One or more fields differ from what the owner said (each with
    /// `said` set).
    Mismatch,
    /// (c) The instruction came from somewhere other than the owner.
    Untrusted { source: Source },
}

/// The confirm, as the WM fills it from the structured request.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    /// The act's verb, capitalised: "Pay", "Send", "Delete".
    pub act: &'a str,
    pub fields: &'a [Field<'a>],
    pub reason: Reason<'a>,
    /// Which button has the keyboard. Cancel when the panel opens.
    pub focus: Button,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Button {
    Cancel,
    Confirm,
}

/// What a key did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    /// Nothing decided: the focus may have moved.
    Focus(Button),
    Cancel,
    Confirm,
}

/// The keys the panel takes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelKey {
    Enter,
    Escape,
    Tab,
    /// Shift+Tab.
    BackTab,
}

/// A key on the panel. Esc always cancels; Enter acts on the focused button,
/// which is Cancel until Tab moves it; Tab and Shift+Tab move between the two.
pub fn key(focus: Button, k: PanelKey) -> Outcome {
    match k {
        PanelKey::Escape => Outcome::Cancel,
        PanelKey::Enter => match focus {
            Button::Cancel => Outcome::Cancel,
            Button::Confirm => Outcome::Confirm,
        },
        PanelKey::Tab | PanelKey::BackTab => Outcome::Focus(match focus {
            Button::Cancel => Button::Confirm,
            Button::Confirm => Button::Cancel,
        }),
    }
}

impl View<'_> {
    /// The act as a field table: `Pay · Amount $45.00 · To Ada`.
    pub fn act_line(&self) -> String {
        let mut s = String::from(self.act);
        for f in self.fields {
            let _ = write!(s, " \u{b7} {} {}", f.label, f.value);
        }
        s
    }

    /// The fields shown side by side (case b): those with `said`, at most
    /// [`MAX_SAID`].
    pub fn mismatches(&self) -> impl Iterator<Item = &Field<'_>> {
        self.fields
            .iter()
            .filter(|f| f.said.is_some())
            .take(MAX_SAID)
    }

    /// One mismatched field, side by side: `You said $40 · About to pay $45`.
    pub fn said_line(&self, f: &Field<'_>) -> String {
        let mut s = String::new();
        let _ = write!(
            s,
            "You said {} \u{b7} About to {} {}",
            f.said.unwrap_or(""),
            self.act.to_lowercase(),
            f.value
        );
        s
    }

    /// The reason line(s), one fixed string per case; for (b) one line per
    /// mismatched field.
    pub fn reason_lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        match self.reason {
            Reason::OwnInitiative { intent } => {
                let mut s = String::new();
                let _ = write!(
                    s,
                    "Arthur reached this on its own while working on \u{201c}{intent}\u{201d}."
                );
                out.push(s);
            }
            Reason::Mismatch => {
                for f in self.mismatches() {
                    let mut s = String::new();
                    let _ = write!(s, "The {} isn't what you said.", f.noun);
                    out.push(s);
                }
            }
            Reason::Untrusted { source } => {
                let mut s = String::new();
                let _ = write!(
                    s,
                    "This didn't start from you: it came from {}.",
                    source.words()
                );
                out.push(s);
            }
        }
        out
    }
}

/// The line an act done on the owner's word leaves under the Workfield's
/// heading (§3.1): what was done, then the turn's own words.
/// `done("Paid $40.00 to Ada", "pay the $40 invoice to Ada")` is
/// `Paid $40.00 to Ada · as you said: “pay the $40 invoice to Ada”`.
pub fn done_line(done: &str, said: &str) -> String {
    let mut s = String::new();
    let _ = write!(s, "{done} \u{b7} as you said: \u{201c}{said}\u{201d}");
    s
}

/// Where the panel is on an output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Geometry {
    pub panel: Rect,
}

impl Geometry {
    /// The panel centred on `screen`, or `None` if the screen can't hold it.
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

    pub fn frame(&self) -> Rect {
        self.panel.grow(HALO_OUT + 1)
    }

    /// Cancel sits right of Confirm, at the panel's right edge: the default
    /// where the eye ends.
    pub fn button(&self, b: Button) -> Rect {
        let p = self.panel;
        let right = p.right() - PAD;
        let x = match b {
            Button::Cancel => right - BUTTON_W,
            Button::Confirm => right - 2 * BUTTON_W - BUTTON_GAP,
        };
        Rect::new(x, p.y + BUTTON_TOP, BUTTON_W, BUTTON_H)
    }

    /// The `i`-th side-by-side row.
    pub fn said_row(&self, i: usize) -> Rect {
        let p = self.panel;
        Rect::new(
            p.x + PAD - 8,
            p.y + SAID_TOP + i * SAID_ROW_H,
            PANEL_W - 2 * (PAD - 8),
            SAID_ROW_H - 6,
        )
    }

    /// What a click at `(x, y)` lands on.
    pub fn hit(&self, x: usize, y: usize) -> Option<Button> {
        [Button::Cancel, Button::Confirm]
            .into_iter()
            .find(|&b| self.button(b).contains(x, y))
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

/// Paint the confirm for `view` at `g` into `dst`, over `room` (dimmed
/// everywhere, as the picker does: nothing else is live while it is open),
/// clipped to `clip`.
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
    let buttons: Vec<(RoundRect, Ring, bool)> = [Button::Cancel, Button::Confirm]
        .into_iter()
        .map(|b| {
            let r = g.button(b);
            let rr = RoundRect::new(r.x, r.y, r.w, r.h, 10);
            (rr.clone(), Ring::new(rr), b == view.focus)
        })
        .collect();
    // Each mismatched field's row is outlined in the denied material's colour.
    let outlines: Vec<Ring> = view
        .mismatches()
        .enumerate()
        .map(|(i, _)| {
            let r = g.said_row(i);
            Ring::new(RoundRect::new(r.x, r.y, r.w, r.h, 8))
        })
        .collect();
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
    let denied = widen(MAGENTA);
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
                for (fill, ring, focused) in &buttons {
                    let c = if *focused { FOCUS_C } else { BUTTON_C };
                    px = mix(blue, px, fill.coverage(x, y) * c / 255);
                    px = mix(line, px, ring.coverage(x, y) * HAIRLINE_C / 255);
                }
                for ring in &outlines {
                    px = mix(denied, px, ring.coverage(x, y));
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
    let widths: Vec<f32> = [CANCEL, CONFIRM]
        .iter()
        .map(|s| measure(&font, ROW_PX, s))
        .collect();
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
    let mut text = |px: f32, s: &str, x: f32, base: usize, color: u32| {
        draw_line(&mut canvas, &mut font, px, s, x, base as i32, color, clip_t);
    };
    text(ACT_PX, &view.act_line(), x0, p.y + ACT_BASE, LABEL_PRIMARY);
    for (i, f) in view.mismatches().enumerate() {
        let r = g.said_row(i);
        text(ROW_PX, &view.said_line(f), x0, r.y + 21, LABEL_PRIMARY);
    }
    for (i, l) in view.reason_lines().iter().take(MAX_SAID).enumerate() {
        let base = p.y + REASON_BASE - (view.reason_lines().len().min(MAX_SAID) - 1 - i) * 20;
        text(SMALL_PX, l, x0, base, LABEL_SECONDARY);
    }
    for (b, words, w) in [
        (Button::Cancel, CANCEL, widths[0]),
        (Button::Confirm, CONFIRM, widths[1]),
    ] {
        let r = g.button(b);
        let x = r.x as f32 + (r.w as f32 - w) / 2.0;
        text(ROW_PX, words, x, r.y + 28, LABEL_PRIMARY);
    }
    text(SMALL_PX, HINTS, x0, p.y + BUTTON_TOP + 28, LABEL_SECONDARY);
}
