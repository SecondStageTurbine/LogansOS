// SPDX-License-Identifier: MPL-2.0
//! The freeze watchdog's text raster, pure (OT-126 R3, relay 762): the
//! kernel's `watchdog::paint` calls it with a store that writes the
//! framebuffer; `tools/audio-hda-logic-tests` calls it with an array.
//!
//! In a capture build the watchdog never stores inside the microphone
//! strip's rectangle, whether or not the indicator is on: the rectangle is
//! a constant of the display geometry, so there is no indicator state to
//! sample and nothing to race with a START on another CPU.

use crate::drivers::audio::indicator_logic::{self as lamp, Keep};

pub const FG: u32 = 0x00ff_ff00; // yellow
pub const BG: u32 = 0x0000_0000;

/// Paint `lines` (each a buffer and the length of its text; columns past
/// the text are spaces, up to the smaller of the screen width and the
/// buffer) in the bottom-left corner of a `width` x `height` screen, glyph
/// by glyph, through `store(x, y, value)`. `glyph` gives a character's 8x16
/// rows. Nothing is stored inside `keep`.
pub fn paint(
    width: usize,
    height: usize,
    lines: &[(&[u8], usize)],
    glyph: &dyn Fn(u8) -> [u8; 16],
    keep: Keep,
    store: &mut dyn FnMut(usize, usize, u32),
) {
    if width == 0 || height == 0 {
        return;
    }
    let scale = if height >= 1600 { 2 } else { 1 };
    let glyph_w = 8 * scale;
    let glyph_h = 16 * scale;
    let block_h = glyph_h * lines.len();
    if block_h + 4 > height {
        return;
    }
    let top = height - block_h - 4;
    for (row, (buf, len)) in lines.iter().enumerate() {
        let y0 = top + row * glyph_h;
        let columns = (width / glyph_w).min(*len);
        for column in 0..(width / glyph_w).min(buf.len()) {
            let byte = if column < columns { buf[column] } else { b' ' };
            let bitmap = glyph(byte);
            let x0 = column * glyph_w;
            for (gy, bits) in bitmap.iter().enumerate() {
                for sy in 0..scale {
                    let y = y0 + gy * scale + sy;
                    for gx in 0..8 {
                        let on = bits & (0x80 >> gx) != 0;
                        for sx in 0..scale {
                            let x = x0 + gx * scale + sx;
                            if x < width && !lamp::in_keep(keep, x, y) {
                                store(x, y, if on { FG } else { BG });
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The rectangle the watchdog leaves alone on this screen in a capture
/// build: the strip's, always.
pub const fn keep(width: usize, height: usize) -> Keep {
    lamp::strip(width, height)
}
