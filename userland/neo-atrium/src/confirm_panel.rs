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
use crate::material::{ELECTRIC_BLUE, MAGENTA, Mode, RT_PANEL, glass};
use crate::scene::{LABEL_PRIMARY, LABEL_SECONDARY};
use crate::shape::RoundRect;
use crate::wide::{Wide, dither, mix, widen};

pub const PANEL_W: usize = 760;
pub const PANEL_H: usize = 420;
const MARGIN: usize = 32;
const PAD: usize = 32;
const RADIUS: usize = 16;
const HALO_OUT: usize = 4;
/// Baselines from the panel's top: the act's line, the "you said" rows, the
/// reason line; the buttons' row.
const ACT_BASE: usize = 58;
const SAID_TOP: usize = 84;
const SAID_ROW_H: usize = 36;
const REASON_BASE: usize = 296;
const BUTTON_TOP: usize = 340;
const BUTTON_W: usize = 140;
const BUTTON_H: usize = 44;
const BUTTON_GAP: usize = 16;
const DIM: u32 = 0x0006_0910;
const DIM_C: u32 = 150;
const FROST: u32 = 40;
const VIBRANCY: u32 = 26;
/// A scrim under the panel's footprint only, over the dimmed room: the
/// blur samples the room dimmed further toward DIM, so the glass keeps the
/// room's colour while every word clears 4.5:1.
const SCRIM_C: u32 = 20;
const DEEPEN_C: u32 = 120;
const HAIRLINE_C: u32 = 200;
/// The focused button's fill, and the other's.
const FOCUS_C: u32 = 150;
const BUTTON_C: u32 = 60;
const ACT_PX: f32 = 20.0;
const ROW_PX: f32 = 16.0;
const SMALL_PX: f32 = 13.0;
/// The most mismatched fields shown side by side (the panel's height). Past
/// it the rest are counted and Confirm is off ([`View::confirmable`]).
pub const MAX_SAID: usize = 3;

pub const CANCEL: &str = "Cancel";
pub const CONFIRM: &str = "Confirm";
pub const HINTS: &str = "Enter cancels    Tab then Enter confirms    Esc cancels";
/// In place of the hints when the panel can't show everything in full:
/// Confirm is off, so nothing can be confirmed that the owner can't see.
pub const NOT_SHOWN: &str =
    "Too much to show here in full, so Confirm is off. Cancel, and ask again.";
/// The text width inside the panel.
const TEXT_W: usize = PANEL_W - 2 * PAD;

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

/// A key on the panel. Esc always cancels. Enter acts on the focused button,
/// which is Cancel until Tab moves it. Only Tab moves to Confirm, and only
/// when the panel is `confirmable` ([`View::confirmable`]); Shift+Tab always
/// goes to Cancel, so no key run that starts with Shift+Tab can confirm.
pub fn key(focus: Button, k: PanelKey, confirmable: bool) -> Outcome {
    match k {
        PanelKey::Escape => Outcome::Cancel,
        PanelKey::Enter => match focus {
            Button::Confirm if confirmable => Outcome::Confirm,
            _ => Outcome::Cancel,
        },
        PanelKey::Tab => Outcome::Focus(match focus {
            Button::Cancel if confirmable => Button::Confirm,
            _ => Button::Cancel,
        }),
        PanelKey::BackTab => Outcome::Focus(Button::Cancel),
    }
}

/// `s` cut to fit `width` pixels at `px` in Inter, with "…" when cut; and
/// whether it was cut.
pub fn fit(s: &str, px: f32, width: usize) -> (String, bool) {
    let Some(font) = Font::from_bytes(neo_text::fonts::INTER_REGULAR) else {
        return (String::from(s), false);
    };
    if measure(&font, px, s) <= width as f32 {
        return (String::from(s), false);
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
    (cut, true)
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

    /// The reason lines as drawn: at most [`MAX_SAID`], then a count of any
    /// mismatch the panel has no row for.
    pub fn reason_display(&self) -> Vec<String> {
        let mut reasons: Vec<String> = self.reason_lines().into_iter().take(MAX_SAID).collect();
        let hidden = self.hidden_mismatches();
        if hidden > 0 {
            let mut s = String::new();
            let _ = write!(
                s,
                "And {hidden} more difference{} not shown here.",
                if hidden == 1 { "" } else { "s" }
            );
            reasons.push(s);
        }
        reasons
    }

    /// Mismatched fields the panel has no room to show.
    pub fn hidden_mismatches(&self) -> usize {
        if matches!(self.confirm.reason, Reason::Fields(_)) {
            self.confirm.mismatched().count().saturating_sub(MAX_SAID)
        } else {
            0
        }
    }

    /// Every line the panel draws, at its size, before fitting.
    fn lines(&self) -> Vec<(f32, String)> {
        let mut v = Vec::new();
        v.push((ACT_PX, self.act_line()));
        for f in self.mismatches() {
            v.push((ROW_PX, self.said_line(f)));
        }
        for l in self.reason_lines() {
            v.push((SMALL_PX, l));
        }
        v
    }

    /// The owner may confirm only what the panel shows in full: no hidden
    /// mismatch and no line cut short.
    pub fn confirmable(&self) -> bool {
        self.hidden_mismatches() == 0 && self.lines().iter().all(|(px, l)| !fit(l, *px, TEXT_W).1)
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
    /// The session's material: frosted glass, or Reduce Transparency's
    /// opaque panel (no blur, nothing of the room under the panel).
    pub mode: Mode,
}

impl Geometry {
    /// The panel centred on `screen`, or `None` if the screen can't hold it
    /// or the panel's far edge would overflow.
    pub fn new(screen: Rect) -> Option<Self> {
        if screen.w < PANEL_W + 2 * MARGIN || screen.h < PANEL_H + 2 * MARGIN {
            return None;
        }
        let x = screen.x.checked_add((screen.w - PANEL_W) / 2)?;
        let y = screen.y.checked_add((screen.h - PANEL_H) / 2)?;
        x.checked_add(PANEL_W + HALO_OUT + 1)?;
        y.checked_add(PANEL_H + HALO_OUT + 1)?;
        Some(Self {
            panel: Rect::new(x, y, PANEL_W, PANEL_H),
            mode: Mode::Glass,
        })
    }

    /// The same panel in `mode` (the session's Reduce Transparency setting).
    pub const fn with_mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    /// What a focus change repaints: both buttons.
    pub fn focus_damage(&self) -> Rect {
        self.button(Button::Cancel)
            .union(&self.button(Button::Confirm))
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

    /// The `i`-th side-by-side row (`None` past [`MAX_SAID`]).
    pub fn said_row(&self, i: usize) -> Option<Rect> {
        if i >= MAX_SAID {
            return None;
        }
        let p = self.panel;
        Some(Rect::new(
            p.x + PAD - 8,
            p.y + SAID_TOP + i * SAID_ROW_H,
            PANEL_W - 2 * (PAD - 8),
            SAID_ROW_H - 6,
        ))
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

/// The confirm's pixels without its words: the dimmed room, the panel,
/// its buttons, outlines and hairlines. [`paint`] draws [`lines`] over it;
/// the contrast KAT checks each line against this ground.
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
    let confirmable = view.confirmable();
    // The focused button is lit; Confirm, when it is off, is drawn without
    // a fill (its outline only).
    let buttons: Vec<(RoundRect, Ring, u32)> = [Button::Cancel, Button::Confirm]
        .into_iter()
        .map(|b| {
            let r = g.button(b);
            let rr = RoundRect::new(r.x, r.y, r.w, r.h, 10);
            let fill = if b == Button::Confirm && !confirmable {
                0
            } else if b == view.focus {
                FOCUS_C
            } else {
                BUTTON_C
            };
            (rr.clone(), Ring::new(rr), fill)
        })
        .collect();
    // Each mismatched field's row is outlined in the denied material's colour.
    let outlines: Vec<Ring> = view
        .mismatches()
        .enumerate()
        .filter_map(|(i, _)| {
            let r = g.said_row(i)?;
            Some(Ring::new(RoundRect::new(r.x, r.y, r.w, r.h, 8)))
        })
        .collect();
    let glassed = p.intersect(&clip);
    // Reduce Transparency: the panel is opaque, so no blur is made.
    let opaque = g.mode == Mode::ReduceTransparency;
    let blurred = (!glassed.is_empty() && !opaque).then(|| {
        blur_region(
            |x, y| mix(widen(DIM), dimmed(x, y), SCRIM_C),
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
            if cov > 0 && glassed.contains(x, y) && (opaque || blurred.is_some()) {
                let mut px = match &blurred {
                    Some(b) => mix(
                        widen(RT_PANEL),
                        glass(b.at(x, y), FROST, VIBRANCY, ELECTRIC_BLUE),
                        DEEPEN_C,
                    ),
                    None => widen(RT_PANEL),
                };
                for (fill, ring, c) in &buttons {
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
    let confirmable = view.confirmable();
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
    let widths: Vec<f32> = match Font::from_bytes(neo_text::fonts::INTER_REGULAR) {
        Some(font) => [CANCEL, CONFIRM]
            .iter()
            .map(|s| measure(&font, ROW_PX, s))
            .collect(),
        None => alloc::vec![0.0, 0.0],
    };
    text(
        ACT_PX,
        &fit(&view.act_line(), ACT_PX, TEXT_W).0,
        x0,
        p.y + ACT_BASE,
        LABEL_PRIMARY,
    );
    for (i, f) in view.mismatches().enumerate() {
        if let Some(r) = g.said_row(i) {
            let line = fit(&view.said_line(f), ROW_PX, TEXT_W).0;
            text(ROW_PX, &line, x0, r.y + 21, LABEL_PRIMARY);
        }
    }
    // The reason lines, bottom-aligned above the buttons.
    let reasons = view.reason_display();
    let n = reasons.len();
    for (i, l) in reasons.iter().enumerate() {
        let base = p.y + REASON_BASE - (n - 1 - i) * 20;
        text(
            SMALL_PX,
            &fit(l, SMALL_PX, TEXT_W).0,
            x0,
            base,
            LABEL_SECONDARY,
        );
    }
    for (b, words, w) in [
        (Button::Cancel, CANCEL, widths[0]),
        (Button::Confirm, CONFIRM, widths[1]),
    ] {
        let r = g.button(b);
        let x = r.x as f32 + (r.w as f32 - w) / 2.0;
        let color = if b == Button::Confirm && !confirmable {
            LABEL_SECONDARY
        } else {
            LABEL_PRIMARY
        };
        text(ROW_PX, words, x, r.y + 28, color);
    }
    if confirmable {
        text(SMALL_PX, HINTS, x0, p.y + BUTTON_TOP + 28, LABEL_SECONDARY);
    } else {
        text(SMALL_PX, NOT_SHOWN, x0, p.y + BUTTON_TOP - 8, LABEL_PRIMARY);
    }
    out
}
