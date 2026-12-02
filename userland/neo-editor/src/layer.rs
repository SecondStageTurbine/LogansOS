// SPDX-License-Identifier: MPL-2.0
//! The text layer (THINK §4.1): the one trait the editor reaches the text
//! engine through, so T2 (shaping, BiDi, fallback) can replace T0 behind it.
//!
//! The T0 implementation, [`T0Layer`], over neo-text with Inter (D2):
//! - **graphemes, not chars:** boundaries are `neo-edit-core`'s grapheme
//!   stops, and wrapping is its grapheme-based [`wrap_line`] over them, never
//!   `neo_text::layout::wrap` (which breaks inside `a` + U+0301);
//! - **a tab is four spaces wide**, in `boundaries`, `wrap` and `draw` alike,
//!   so the caret, the wrap and the pixels agree (T0 itself has no tabs);
//! - **its limits:** no shaping (a combining mark is drawn as its own glyph at
//!   the pen after its base, a missing glyph as `.notdef`), left to right
//!   only. Drawing never changes the bytes.

use alloc::vec::Vec;
use core::ops::Range;

use neo_edit_core::Measure;
use neo_edit_core::cursor::next_grapheme;
use neo_edit_core::wrap::wrap_line;
use neo_text::layout::{draw_line, layout_line};
use neo_text::{Canvas, Font, Rect};

/// THINK §4.1's trait. `Measure` (neo-edit-core's) is its `boundaries`.
pub trait TextLayer: Measure {
    /// A visual row's height, in pixels.
    fn line_height(&self) -> i32;
    /// The baseline's offset from a row's top.
    fn baseline(&self) -> i32;
    /// Soft-wrap `para` at `width`: byte ranges of its visual rows.
    fn wrap(&self, para: &str, width: f32, out: &mut Vec<Range<usize>>);
    /// Draw `line` (one visual row, no `\n`) with its pen at `origin.0` and
    /// its baseline at `origin.1`, clipped to `clip`. `&mut self`: drawing
    /// fills the glyph cache.
    fn draw(
        &mut self,
        canvas: &mut Canvas<'_>,
        line: &str,
        origin: (f32, i32),
        color: u32,
        clip: Rect,
    );
}

/// D2: Inter, at the editor's size.
pub const FONT_PX: f32 = 15.0;
/// A row is this tall (Inter at 15 px is about 18 px from ascent to
/// descent; two more keep the selection off the next row's ink).
pub const ROW_H: i32 = 20;

pub struct T0Layer {
    font: Font<'static>,
    px: f32,
    tab: f32,
    baseline: i32,
}

impl T0Layer {
    pub fn new() -> Option<Self> {
        let font = Font::from_bytes(neo_text::fonts::INTER_REGULAR)?;
        let tab = 4.0 * font.advance(font.glyph_id(' '), FONT_PX);
        let m = font.line_metrics(FONT_PX);
        // The ink centred in the row: the half of what's left above it.
        let ink = m.ascent + m.descent;
        let baseline = neo_text::raster::floor((ROW_H as f32 - ink) / 2.0 + m.ascent + 0.5) as i32;
        Some(Self {
            font,
            px: FONT_PX,
            tab,
            baseline,
        })
    }

    /// `line` split at its tabs: `(start, end)` byte ranges of each run
    /// without a tab, and the x it starts at.
    fn runs(&self, line: &str, mut each: impl FnMut(usize, &str, f32, f32)) {
        let mut x = 0.0f32;
        let mut start = 0usize;
        for (i, c) in line
            .char_indices()
            .chain(core::iter::once((line.len(), '\t')))
        {
            if c != '\t' {
                continue;
            }
            let run = &line[start..i];
            let (_, advance) = layout_line(&self.font, self.px, run);
            each(start, run, x, advance);
            x += advance;
            if i < line.len() {
                x += self.tab;
            }
            start = i + 1;
        }
    }
}

impl Measure for T0Layer {
    fn boundaries(&self, line: &str, out: &mut Vec<(usize, f32)>) {
        out.clear();
        out.push((0, 0.0));
        // The pen at each char of each run, then the stops at the run's
        // grapheme boundaries; a tab is its own grapheme (a control).
        let mut pens: Vec<f32> = Vec::new();
        let mut offsets: Vec<usize> = Vec::new();
        self.runs(line, |start, run, x, advance| {
            if start > 0 {
                // The tab before this run: its own stop, at the run's start.
                out.push((start, x));
            }
            let (glyphs, _) = layout_line(&self.font, self.px, run);
            pens.clear();
            offsets.clear();
            for ((offset, _), glyph) in run.char_indices().zip(&glyphs) {
                offsets.push(offset);
                pens.push(glyph.pen);
            }
            let mut at = 0usize;
            while let Some(next) = next_grapheme(run, at) {
                let pen = match offsets.binary_search(&next) {
                    Ok(i) => pens[i],
                    Err(_) => advance,
                };
                out.push((start + next, x + pen));
                at = next;
            }
        });
    }
}

impl TextLayer for T0Layer {
    fn line_height(&self) -> i32 {
        ROW_H
    }

    fn baseline(&self) -> i32 {
        self.baseline
    }

    fn wrap(&self, para: &str, width: f32, out: &mut Vec<Range<usize>>) {
        *out = wrap_line(self, para, width);
    }

    fn draw(
        &mut self,
        canvas: &mut Canvas<'_>,
        line: &str,
        origin: (f32, i32),
        color: u32,
        clip: Rect,
    ) {
        let mut runs: Vec<(usize, usize, f32)> = Vec::new();
        self.runs(line, |start, run, x, _| {
            runs.push((start, start + run.len(), x))
        });
        for (start, end, x) in runs {
            if start < end {
                draw_line(
                    canvas,
                    &mut self.font,
                    self.px,
                    &line[start..end],
                    origin.0 + x,
                    origin.1,
                    color,
                    clip,
                );
            }
        }
    }
}
