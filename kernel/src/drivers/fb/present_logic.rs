// SPDX-License-Identifier: MPL-2.0
//! The present blit's row copy, as plain arithmetic over bytes.
//!
//! A client's pixels are little-endian XRGB8888 `u32`s and so is the
//! framebuffer (`fb::init` refuses anything but 32 bpp; the channel masks are
//! never consulted, the old loop stored each `u32` as read). On x86-64, which
//! is little-endian, rebuilding each `u32` from its four bytes and storing it
//! writes those same four bytes: the row copy is a byte copy. The old
//! per-pixel loop did it at opt-level 0 in the debug kernel, 2 M times for a
//! full frame, with interrupts off (lost keys, 2026-12-06): one
//! `copy_nonoverlapping` per row does the same bytes.

/// Whole pixels a row copy writes: `src_len / 4` (whole pixels only),
/// clipped to the `width - dst_x` pixels left in the row. Zero when `dst_x`
/// is off the row.
pub fn row_copy_px(width: usize, dst_x: usize, src_len: usize) -> usize {
    if dst_x >= width {
        return 0;
    }
    (src_len / 4).min(width - dst_x)
}

/// The row copy over a byte row of `width` pixels: `src`'s first
/// [`row_copy_px`] pixels land at pixel `dst_x`. Returns the pixels written.
/// `row` must be at least `width * 4` bytes.
pub fn copy_row(row: &mut [u8], width: usize, dst_x: usize, src: &[u8]) -> usize {
    let px = row_copy_px(width, dst_x, src.len());
    if px == 0 {
        return 0;
    }
    let at = dst_x * 4;
    row[at..at + px * 4].copy_from_slice(&src[..px * 4]);
    px
}
