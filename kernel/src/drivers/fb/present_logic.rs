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

/// The framebuffer's geometry: what a row copy is clipped to and addressed by.
/// Only [`Geometry::new`] makes one, and it checks the geometry fits its buffer,
/// so [`span`] can't name a byte past it (Chad 697).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    width: usize,
    height: usize,
    /// Bytes from one row's start to the next's. At least `width * 4`, and
    /// often more (the Lenovo 80E3's 1366-pixel rows are 5632 bytes apart,
    /// not 5464).
    pitch_bytes: usize,
    /// The framebuffer's length in bytes, at least `height * pitch_bytes`.
    len: usize,
}

impl Geometry {
    /// A framebuffer of `width` x `height` pixels, rows `pitch_bytes` apart,
    /// over `len` bytes. `None` unless every row's pixels fit inside its pitch
    /// (`pitch_bytes >= width * 4`) and every row fits the buffer
    /// (`height * pitch_bytes <= len`), with no product overflowing.
    pub fn new(width: usize, height: usize, pitch_bytes: usize, len: usize) -> Option<Self> {
        if pitch_bytes < width.checked_mul(4)? || height.checked_mul(pitch_bytes)? > len {
            return None;
        }
        Some(Self {
            width,
            height,
            pitch_bytes,
            len,
        })
    }
}

/// Where a row copy of `src_len` bytes to pixel (`dst_x`, `dst_y`) lands:
/// its byte offset from the framebuffer's base, and the whole pixels it
/// writes. `None` when nothing is written (the pixel is off the screen, or
/// the source holds no whole pixel), or when the copy wouldn't end inside
/// the buffer. The kernel copies exactly this span, so the host KAT covers
/// its addressing, not only its clipping. All arithmetic is checked.
pub fn span(
    geometry: Geometry,
    dst_x: usize,
    dst_y: usize,
    src_len: usize,
) -> Option<(usize, usize)> {
    if dst_y >= geometry.height {
        return None;
    }
    let px = row_copy_px(geometry.width, dst_x, src_len);
    if px == 0 {
        return None;
    }
    let at = dst_y
        .checked_mul(geometry.pitch_bytes)?
        .checked_add(dst_x.checked_mul(4)?)?;
    let end = at.checked_add(px.checked_mul(4)?)?;
    if end > geometry.len {
        return None;
    }
    Some((at, px))
}

/// The row copy over a whole framebuffer's bytes (`fb`, at least the
/// geometry's length): the host model of `PresentTarget::copy_row_px`,
/// through the same [`span`]. Returns the pixels written.
pub fn copy_row(
    fb: &mut [u8],
    geometry: Geometry,
    dst_x: usize,
    dst_y: usize,
    src: &[u8],
) -> usize {
    let Some((at, px)) = span(geometry, dst_x, dst_y, src.len()) else {
        return 0;
    };
    fb[at..at + px * 4].copy_from_slice(&src[..px * 4]);
    px
}

/// The long-blit lines a boot prints, at most (Chad 692 item 4): repeated
/// slow presents must not flood the log.
pub const LONG_LINES: u64 = 8;

/// What the `n`th long blit of a boot (from 1) prints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LongLine {
    /// Its own `atrium present long` line.
    Line,
    /// The one line saying the cap is reached.
    Capped,
    /// Nothing: it is only counted (on the max line).
    Counted,
}

pub fn long_line(n: u64) -> LongLine {
    if n <= LONG_LINES {
        LongLine::Line
    } else if n == LONG_LINES + 1 {
        LongLine::Capped
    } else {
        LongLine::Counted
    }
}
