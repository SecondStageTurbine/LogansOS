// SPDX-License-Identifier: MPL-2.0
//! The screen without a lock (OT-134 note 22.2): one published descriptor
//! and a band of text at the top rows.
//!
//! Publication (`publish`): the mode is validated first; an unsupported one
//! is not published. Geometry, the font and the keep-out rectangle are
//! stored, then the base **last, with release ordering**. The base is the
//! ready flag: zero means "no screen".
//!
//! The reporter loads the base **first, with acquire ordering**. Zero: it
//! skips the screen at once. Non-zero: it then reads the geometry, which
//! was stored before the base. Every pixel store is clipped to the band, to
//! the published allocation, and out of the keep-out rectangle.
//!
//! Precondition (F0b's, stated in `fb::init`): the published mapping and
//! geometry never change. A future mode change that unmaps the old base
//! needs a publication protocol of its own before it is enabled.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// Glyph cell, in pixels (the kernel's 8x16 font).
pub const GLYPH_WIDTH: usize = 8;
pub const GLYPH_HEIGHT: usize = 16;
/// Glyphs published: printable ASCII, `0x20..0x80`.
pub const GLYPHS: usize = 96;
/// Text rows of the band.
pub const BAND_ROWS: usize = 24;

const FG: u32 = 0x00ff_ffff;
const BG: u32 = 0x0060_0018;

static BASE: AtomicUsize = AtomicUsize::new(0);
static WIDTH: AtomicUsize = AtomicUsize::new(0);
static HEIGHT: AtomicUsize = AtomicUsize::new(0);
static PITCH: AtomicUsize = AtomicUsize::new(0);
/// A rectangle the band never stores in (the microphone indicator's strip,
/// which the kernel owns against every framebuffer writer: OT-126 R3).
/// Zero width: none.
static KEEP: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
/// The font: each glyph's sixteen rows as two words, top row in the low
/// byte of the first.
static FONT: [AtomicU64; GLYPHS * 2] = [const { AtomicU64::new(0) }; GLYPHS * 2];

/// Pixel stores the band made (test observers; 22.7 groups 2, 5, 9).
static GLYPH_STORES: AtomicU32 = AtomicU32::new(0);
/// Times the reporter found no published base and skipped the screen.
static SKIPPED: AtomicU32 = AtomicU32::new(0);
/// Test kernels (22.7 group 9): `publish` is between its first geometry
/// store and its base store.
static PUBLISHING: AtomicBool = AtomicBool::new(false);
/// Test kernels: the reporter read the geometry while `PUBLISHING` was set,
/// which the correct order (base last) cannot do.
static GEOMETRY_READ_WHILE_PUBLISHING: AtomicBool = AtomicBool::new(false);

/// A mode the band can draw in.
pub const fn supported(base: usize, width: usize, height: usize, pitch: usize, bpp: usize) -> bool {
    base != 0
        && bpp == 32
        && (cfg!(feature = "publish-small-anyway")
            || (width >= GLYPH_WIDTH && height >= GLYPH_HEIGHT))
        && width <= usize::MAX / 4
        && pitch >= width * 4
}

/// One glyph of the font, before [`publish`]. `index` is the character
/// minus `0x20`.
pub fn set_glyph(index: usize, rows: &[u8; GLYPH_HEIGHT]) {
    if index >= GLYPHS {
        return;
    }
    let mut low = 0u64;
    let mut high = 0u64;
    let mut row = 0;
    while row < 8 {
        low |= (rows[row] as u64) << (8 * row);
        high |= (rows[row + 8] as u64) << (8 * row);
        row += 1;
    }
    FONT[index * 2].store(low, Ordering::Relaxed);
    FONT[index * 2 + 1].store(high, Ordering::Relaxed);
}

/// The base [`publish_geometry`] validated, until [`publish_base`] stores
/// it as the ready flag.
static PENDING_BASE: AtomicUsize = AtomicUsize::new(0);

/// First half of the publication, once, at `fb::init`: validate the mode
/// and store everything but the base. Returns false, publishing nothing,
/// for a mode the band cannot draw in. `keep` is `(x, y, width, height)` of
/// the rectangle never to store in.
///
/// With the test feature `publish-base-first` (22.7 group 9's control) the
/// order is the broken one: the base first and the pitch in the second
/// half.
pub fn publish_geometry(
    base: usize,
    width: usize,
    height: usize,
    pitch: usize,
    bpp: usize,
    keep: Option<(usize, usize, usize, usize)>,
) -> bool {
    if !supported(base, width, height, pitch, bpp) {
        return false;
    }
    PUBLISHING.store(true, Ordering::Release);
    #[cfg(feature = "publish-base-first")]
    BASE.store(base, Ordering::Release);
    WIDTH.store(width, Ordering::Relaxed);
    HEIGHT.store(height, Ordering::Relaxed);
    let (kx, ky, kw, kh) = keep.unwrap_or_default();
    KEEP[0].store(kx, Ordering::Relaxed);
    KEEP[1].store(ky, Ordering::Relaxed);
    KEEP[2].store(kw, Ordering::Relaxed);
    KEEP[3].store(kh, Ordering::Relaxed);
    #[cfg(not(feature = "publish-base-first"))]
    PITCH.store(pitch, Ordering::Relaxed);
    #[cfg(feature = "publish-base-first")]
    PENDING_PITCH.store(pitch, Ordering::Relaxed);
    PENDING_BASE.store(base, Ordering::Relaxed);
    true
}

#[cfg(feature = "publish-base-first")]
static PENDING_PITCH: AtomicUsize = AtomicUsize::new(0);

/// Second half: the base, last, with release ordering. It is the ready
/// flag. A no-op if [`publish_geometry`] refused the mode.
pub fn publish_base() {
    let base = PENDING_BASE.load(Ordering::Relaxed);
    if base == 0 {
        return;
    }
    #[cfg(feature = "publish-base-first")]
    PITCH.store(PENDING_PITCH.load(Ordering::Relaxed), Ordering::Relaxed);
    #[cfg(not(feature = "publish-base-first"))]
    BASE.store(base, Ordering::Release);
    PUBLISHING.store(false, Ordering::Release);
}

/// (glyph stores, skips, geometry read while publishing), for the test
/// observers.
pub fn witness() -> (u32, u32, bool) {
    (
        GLYPH_STORES.load(Ordering::Acquire),
        SKIPPED.load(Ordering::Acquire),
        GEOMETRY_READ_WHILE_PUBLISHING.load(Ordering::Acquire),
    )
}

/// The band's geometry, as the reporter read it.
#[derive(Clone, Copy)]
pub(crate) struct Band {
    base: usize,
    width: usize,
    pitch: usize,
    /// Pixel rows of the band (clipped to the screen).
    rows_px: usize,
    /// Glyph columns.
    cols: usize,
    keep: (usize, usize, usize, usize),
    col: usize,
    row: usize,
}

/// Whether the pixel at (`x`, `y`) may be stored: inside the band and the
/// published allocation, outside the keep-out rectangle.
pub(crate) const fn may_store(
    x: usize,
    y: usize,
    width: usize,
    pitch: usize,
    rows_px: usize,
    keep: (usize, usize, usize, usize),
) -> bool {
    if y >= rows_px || x >= width {
        return false;
    }
    // `x < width <= usize::MAX / 4` (`supported`), so this cannot wrap.
    if x * 4 + 4 > pitch {
        return false;
    }
    let (kx, ky, kw, kh) = keep;
    let in_keep = kw != 0 && kh != 0 && x >= kx && x - kx < kw && y >= ky && y - ky < kh;
    !in_keep
}

impl Band {
    /// The published screen, or `None` (counted) when there is none.
    #[inline(never)]
    pub(crate) fn load() -> Option<Band> {
        let base = BASE.load(Ordering::Acquire);
        if base == 0 {
            SKIPPED.fetch_add(1, Ordering::AcqRel);
            return None;
        }
        // Test witness (group 9): reading the geometry of a descriptor that
        // is still being published. With the base stored last this branch
        // is never taken while `PUBLISHING` is set.
        if PUBLISHING.load(Ordering::Acquire) {
            GEOMETRY_READ_WHILE_PUBLISHING.store(true, Ordering::Release);
        }
        let width = WIDTH.load(Ordering::Relaxed);
        let height = HEIGHT.load(Ordering::Relaxed);
        let pitch = PITCH.load(Ordering::Relaxed);
        let band_px = BAND_ROWS * GLYPH_HEIGHT;
        Some(Band {
            base,
            width,
            pitch,
            rows_px: if height < band_px { height } else { band_px },
            cols: width / GLYPH_WIDTH,
            keep: (
                KEEP[0].load(Ordering::Relaxed),
                KEEP[1].load(Ordering::Relaxed),
                KEEP[2].load(Ordering::Relaxed),
                KEEP[3].load(Ordering::Relaxed),
            ),
            col: 0,
            row: 0,
        })
    }

    /// One character at the cursor. A line longer than the band is cut at
    /// the last whole glyph; lines past the band's last row are not drawn.
    #[inline(never)]
    pub(crate) fn put_byte(&mut self, byte: u8) {
        if byte == b'\n' {
            self.col = 0;
            self.row = self.row.wrapping_add(1);
            return;
        }
        if self.col >= self.cols || self.row >= BAND_ROWS {
            return;
        }
        let index = if (0x20..0x80).contains(&byte) {
            (byte - 0x20) as usize
        } else {
            (b'?' - 0x20) as usize
        };
        let low = FONT[(index * 2) % (GLYPHS * 2)].load(Ordering::Relaxed);
        let high = FONT[(index * 2 + 1) % (GLYPHS * 2)].load(Ordering::Relaxed);
        let x0 = self.col * GLYPH_WIDTH;
        let y0 = self.row * GLYPH_HEIGHT;
        let mut gy = 0;
        while gy < GLYPH_HEIGHT {
            let bits = if gy < 8 {
                (low >> (8 * gy)) as u8
            } else {
                (high >> (8 * (gy - 8))) as u8
            };
            let mut gx = 0;
            while gx < GLYPH_WIDTH {
                let x = x0 + gx;
                let y = y0 + gy;
                if may_store(x, y, self.width, self.pitch, self.rows_px, self.keep) {
                    let on = (bits >> (GLYPH_WIDTH - 1 - gx)) & 1 == 1;
                    let at = self
                        .base
                        .wrapping_add(y.wrapping_mul(self.pitch))
                        .wrapping_add(x * 4);
                    // SAFETY: `may_store` keeps (x, y) inside the published
                    // framebuffer, which is mapped for the kernel's lifetime
                    // (the precondition above).
                    unsafe { (at as *mut u32).write_volatile(if on { FG } else { BG }) };
                    GLYPH_STORES.fetch_add(1, Ordering::Relaxed);
                }
                gx += 1;
            }
            gy += 1;
        }
        self.col += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_modes_are_refused() {
        assert!(supported(0x1000, 640, 480, 2560, 32));
        assert!(!supported(0, 640, 480, 2560, 32), "no base");
        assert!(!supported(0x1000, 640, 480, 2560, 24), "not 32 bpp");
        assert!(
            !supported(0x1000, 640, 480, 2559, 32),
            "pitch under width*4"
        );
        assert!(!supported(0x1000, 7, 480, 2560, 32), "under one glyph wide");
        assert!(
            !supported(0x1000, 640, 15, 2560, 32),
            "under one glyph high"
        );
        assert!(!supported(0x1000, usize::MAX / 2, 480, usize::MAX, 32));
    }

    #[test]
    fn stores_stay_in_the_band_the_allocation_and_out_of_the_keep_rectangle() {
        let keep = (100, 4, 20, 8);
        // Inside.
        assert!(may_store(0, 0, 640, 2560, 384, (0, 0, 0, 0)));
        assert!(may_store(639, 383, 640, 2560, 384, (0, 0, 0, 0)));
        // Past the band, past the width.
        assert!(!may_store(0, 384, 640, 2560, 384, (0, 0, 0, 0)));
        assert!(!may_store(640, 0, 640, 2560, 384, (0, 0, 0, 0)));
        // A pitch that does not hold the pixel (the half-published case:
        // pitch still zero).
        assert!(!may_store(0, 0, 640, 0, 384, (0, 0, 0, 0)));
        assert!(!may_store(1, 0, 640, 7, 384, (0, 0, 0, 0)));
        assert!(may_store(1, 0, 640, 8, 384, (0, 0, 0, 0)));
        // The keep-out rectangle, edges included and excluded.
        assert!(!may_store(100, 4, 640, 2560, 384, keep));
        assert!(!may_store(119, 11, 640, 2560, 384, keep));
        assert!(may_store(99, 4, 640, 2560, 384, keep));
        assert!(may_store(120, 4, 640, 2560, 384, keep));
        assert!(may_store(100, 3, 640, 2560, 384, keep));
        assert!(may_store(100, 12, 640, 2560, 384, keep));
    }
}
