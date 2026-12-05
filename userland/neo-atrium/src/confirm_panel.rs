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
//! from Seat L's view model (`arthur_view_core::confirm::ConfirmView`), which
//! the WM's matcher fills from the structured request, or is fixed here;
//! none is Arthur's. Cancel is the default: Enter cancels until Tab has moved
//! to Confirm, and Esc always cancels ([`key`]). The confirm never offers
//! "always". [`paint`] is a pure function of the room's pixels.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use arthur_view_core::confirm::{Act, ConfirmView, Field, Reason, Source};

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

/// The act's verb, capitalised, as the field table starts.
pub const fn verb(act: Act) -> &'static str {
    match act {
        Act::Pay => "Pay",
        Act::Send => "Send",
        Act::Delete => "Delete",
        Act::Submit => "Submit",
    }
}

/// Where an instruction that isn't the owner's came from, for case (c).
pub const fn source_words(source: Source) -> &'static str {
    match source {
        Source::Page => "it came from text on a web page",
        Source::File => "it came from a file",
        Source::Message => "it came from a message",
        Source::Memory => "it came from Arthur's memory",
        Source::NoTurn => "you haven't asked for anything just now",
        Source::StaleTurn => "it comes from a request of yours that has already finished",
    }
}

/// The confirm as the panel draws it: Seat L's view model, what Arthur was
/// working on (for case a), and the keyboard's focus.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    pub confirm: &'a ConfirmView,
    /// The turn's intent, for (a). Empty: there is none to name.
    pub working_on: &'a str,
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

/// A field's name as the table shows it: "amount" is "Amount".
fn title(name: &str) -> String {
    let mut c = name.chars();
    let mut s = String::new();
    if let Some(f) = c.next() {
        s.extend(f.to_uppercase());
        s.push_str(c.as_str());
    }
    s
}

impl View<'_> {
    /// The act as a field table: `Pay · Amount 45.00 USD · Payee Ada`.
    pub fn act_line(&self) -> String {
        let mut s = String::from(verb(self.confirm.act));
        for f in &self.confirm.fields {
            let _ = write!(s, " \u{b7} {} {}", title(f.name), f.about_to);
        }
        s
    }

    /// The fields shown side by side: those that don't match what the owner
    /// said, at most [`MAX_SAID`]. Only for (b): for (a) and (c) there is no
    /// "you said" column.
    pub fn mismatches(&self) -> impl Iterator<Item = &Field> {
        let shown = matches!(self.confirm.reason, Reason::Fields(_));
        self.confirm
            .mismatched()
            .filter(move |_| shown)
            .take(MAX_SAID)
    }

    /// One mismatched field, side by side:
    /// `You said 40.00 USD · About to pay 45.00 USD`, or, when the owner
    /// didn't give this field, `Not in what you said · About to pay …`.
    pub fn said_line(&self, f: &Field) -> String {
        let mut s = String::new();
        let verb = verb(self.confirm.act).to_lowercase();
        match &f.said {
            Some(said) => {
                let _ = write!(s, "You said {said} \u{b7} About to {verb} {}", f.about_to);
            }
            None => {
                let _ = write!(
                    s,
                    "Not in what you said \u{b7} About to {verb} {}",
                    f.about_to
                );
            }
        }
        s
    }

    /// The reason line(s), one fixed string per case; for (b) one line per
    /// mismatched field, in the act's order.
    pub fn reason_lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        match &self.confirm.reason {
            Reason::NotNamed => {
                let mut s = String::from("Arthur reached this on its own");
                if !self.working_on.is_empty() {
                    let _ = write!(s, " while working on \u{201c}{}\u{201d}", self.working_on);
                }
                s.push('.');
                out.push(s);
            }
            Reason::Fields(_) => {
                for f in self.confirm.mismatched().take(MAX_SAID) {
                    let mut s = String::new();
                    if f.said.is_some() {
                        let _ = write!(s, "The {} isn't what you said.", f.name);
                    } else {
                        let _ = write!(s, "The {} wasn't in what you said.", f.name);
                    }
                    out.push(s);
                }
            }
            Reason::NotFromOwner(source) => {
                let mut s = String::new();
                let _ = write!(s, "This didn't start from you: {}.", source_words(*source));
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
