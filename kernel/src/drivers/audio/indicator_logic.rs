// SPDX-License-Identifier: MPL-2.0
//! The microphone indicator (OT-126 rung 3), pure: where the strip sits,
//! what it draws, and when it counts as shown.
//!
//! **The rule (rung-3 plan §1, PM decisions D2 and D4).** No capture DMA
//! unless the indicator is visibly on, and it stays on until capture DMA has
//! stopped and the private buffers are zeroed. Only the kernel draws it: in
//! the present step, right after the compositor's frame is copied and under
//! the same framebuffer lock, and on every audio service pass while it is
//! on. No process can draw it, cover it or remove it.
//!
//! Host-tested in `tools/audio-hda-logic-tests`.

/// The strip: a red block with a white dot and "MIC", in the top-right
/// corner, `MARGIN` pixels in from both edges.
pub const STRIP_W: usize = 56;
pub const STRIP_H: usize = 20;
pub const MARGIN: usize = 4;

/// Colours, XRGB8888 (the framebuffer's layout).
pub const RED: u32 = 0x00d0_1818;
pub const WHITE: u32 = 0x00ff_ffff;
/// What an off strip is painted (the compositor's next frame paints over).
pub const OFF: u32 = 0x0000_0000;

/// The strip's rectangle `(x, y, w, h)` on a `width` x `height` screen, or
/// `None` if the screen is too small to hold it (then capture can't start).
pub const fn strip(width: usize, height: usize) -> Option<(usize, usize, usize, usize)> {
    if width < STRIP_W + 2 * MARGIN || height < STRIP_H + 2 * MARGIN {
        return None;
    }
    Some((width - STRIP_W - MARGIN, MARGIN, STRIP_W, STRIP_H))
}

/// 5x7 bitmaps, one row per byte, bit 4 the leftmost pixel.
const M: [u8; 7] = [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11];
const I: [u8; 7] = [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x1f];
const C: [u8; 7] = [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e];

/// The dot: a 6x6 square at (5, 7).
const DOT_X: usize = 5;
const DOT_Y: usize = 7;
const DOT: usize = 6;
/// The letters, drawn twice size (10x14 each, 2 px apart), from (16, 3).
const TEXT_X: usize = 16;
const TEXT_Y: usize = 3;
const SCALE: usize = 2;
const ADVANCE: usize = 5 * SCALE + 2;

/// The colour of the strip's pixel at `(dx, dy)` (strip coordinates) when
/// it is on.
pub fn pixel(dx: usize, dy: usize) -> u32 {
    if (DOT_X..DOT_X + DOT).contains(&dx) && (DOT_Y..DOT_Y + DOT).contains(&dy) {
        return WHITE;
    }
    if dx >= TEXT_X && (TEXT_Y..TEXT_Y + 7 * SCALE).contains(&dy) {
        let n = (dx - TEXT_X) / ADVANCE;
        let gx = (dx - TEXT_X) % ADVANCE;
        let glyph = match n {
            0 => &M,
            1 => &I,
            2 => &C,
            _ => return RED,
        };
        if gx < 5 * SCALE {
            let row = glyph[(dy - TEXT_Y) / SCALE];
            if row & (0x10 >> (gx / SCALE)) != 0 {
                return WHITE;
            }
        }
    }
    RED
}

/// The indicator's state: whether it is meant to be on, the generation of
/// the last request, and the last generation actually drawn. Capture may
/// start only while [`Lamp::visible`].
#[derive(Copy, Clone, Eq, PartialEq, Debug, Default)]
pub struct Lamp {
    on: bool,
    requested: u64,
    shown: u64,
}

impl Lamp {
    pub const fn new() -> Self {
        Self {
            on: false,
            requested: 0,
            shown: 0,
        }
    }

    /// Ask for the indicator: a new generation, not yet shown.
    pub fn request(&mut self) -> u64 {
        self.on = true;
        self.requested += 1;
        self.requested
    }

    /// A draw of `generation` reached the screen.
    pub fn drawn(&mut self, generation: u64) {
        if self.on && generation > self.shown && generation <= self.requested {
            self.shown = generation;
        }
    }

    /// On, and the latest request was drawn.
    pub const fn visible(&self) -> bool {
        self.on && self.requested > 0 && self.shown == self.requested
    }

    pub const fn on(&self) -> bool {
        self.on
    }

    /// Off. Only after capture DMA stopped and the buffers were zeroed.
    pub fn off(&mut self) {
        self.on = false;
    }
}

/// The privacy ordering, as events the driver records (neo-test builds) and
/// the gate checks with [`ordering`].
pub mod event {
    /// The indicator reached the screen.
    pub const SHOWN: u8 = b'S';
    /// START refused: the indicator was not shown.
    pub const REFUSED: u8 = b'X';
    /// Capture RUN set.
    pub const RUN: u8 = b'R';
    /// Capture RUN read back clear.
    pub const RUN_CLEAR: u8 = b'C';
    /// The capture ring (and staging, where the stream ended) zeroed.
    pub const ZEROED: u8 = b'Z';
    /// The indicator turned off.
    pub const OFF: u8 = b'O';
}

/// Check a recorded event sequence against the rule:
/// - RUN only while the indicator is shown (a SHOWN with no OFF since);
/// - ZEROED never while RUN is set;
/// - OFF only with RUN clear and, since the last RUN, the ring zeroed after
///   RUN read back clear;
/// - at the end, RUN clear and the indicator off.
///
/// `Err(i)` names the first event that breaks it (`events.len()` for the
/// end state); an unknown event is a break.
pub fn ordering(events: &[u8]) -> Result<(), usize> {
    let mut shown = false;
    let mut running = false;
    let mut cleared = true;
    let mut zeroed = true;
    for (i, &e) in events.iter().enumerate() {
        match e {
            event::SHOWN => shown = true,
            event::REFUSED if !running => {}
            event::RUN if shown && !running => {
                running = true;
                cleared = false;
                zeroed = false;
            }
            event::RUN_CLEAR => {
                running = false;
                cleared = true;
            }
            event::ZEROED if !running => zeroed = zeroed || cleared,
            event::OFF if !running && cleared && zeroed => shown = false,
            _ => return Err(i),
        }
    }
    if running || shown {
        Err(events.len())
    } else {
        Ok(())
    }
}

/// A rectangle `(x, y, w, h)` kept from framebuffer writers.
pub type Keep = Option<(usize, usize, usize, usize)>;

/// Whether pixel `(x, y)` is inside `keep`.
pub const fn in_keep(keep: Keep, x: usize, y: usize) -> bool {
    match keep {
        Some((kx, ky, kw, kh)) => x >= kx && x < kx + kw && y >= ky && y < ky + kh,
        None => false,
    }
}

/// The parts of row `y`, columns `x0..x1`, a writer may store to: the span
/// minus `keep`, as at most two half-open ranges (an empty one is `(a, a)`).
/// Every framebuffer span store in a capture build goes through this
/// (OT-126 R3, relay 762).
pub const fn split_span(keep: Keep, y: usize, x0: usize, x1: usize) -> [(usize, usize); 2] {
    if x0 >= x1 {
        return [(x0, x0), (x0, x0)];
    }
    let Some((kx, ky, kw, _kh)) = keep else {
        return [(x0, x1), (x1, x1)];
    };
    if !in_keep(keep, kx, y) || x1 <= kx || x0 >= kx + kw {
        return [(x0, x1), (x1, x1)];
    }
    let left = if x0 < kx { (x0, kx) } else { (x0, x0) };
    let right = if x1 > kx + kw {
        (kx + kw, x1)
    } else {
        (x1, x1)
    };
    let _ = ky;
    [left, right]
}
