// SPDX-License-Identifier: MPL-2.0
//! `files_core::View` drawn into the client's pixels, through the editor's
//! text layer (T0: neo-text with Inter, `neo_editor::layer`), in the
//! editor's palette, so the two windows look like one family.
//!
//! Layout of the 640 x 400 client (the WM draws the frame around it):
//! - the title band, `y 0..28`: the title, then the location;
//! - [`ROWS`] listing rows of [`ROW_H`] px from [`ROWS_Y`]: the name from
//!   `x 16`, the kind from `x 400`, the size right-aligned at `x 624`; the
//!   selected row on the selection colour;
//! - the footer (an empty or full folder) under them, then the message line;
//! - the hints band, `y 350..400`, one hint per line;
//! - a dialog (rename, or the delete confirmation) as a box over the rows.
//!
//! The whole client is drawn each time: it is one 640 x 400 fill and at most
//! about twenty lines of text, and the app commits it as one band.

use alloc::string::String;
use alloc::vec::Vec;

use files_core::{Dialog, RowView, View};
use neo_edit_core::Measure;
use neo_editor::layer::{T0Layer, TextLayer};
use neo_editor::view::{
    BAND_BG, BG, BUTTON_BG, MESSAGE_TEXT, PROMPT_BG, RULE, SELECTION, STATUS_TEXT, TEXT, TITLE_TEXT,
};
use neo_text::{Canvas, Rect};

pub use neo_editor::view::{HEIGHT, WIDTH};

pub const TITLE_H: i32 = 28;
pub const TEXT_X: i32 = 16;
pub const LOCATION_X: i32 = 96;
pub const ROW_H: i32 = 20;
pub const ROWS_Y: i32 = 36;
/// The listing rows shown at once (a folder holds up to 64; the window
/// scrolls to keep the selection on screen).
pub const ROWS: usize = 12;
pub const KIND_X: i32 = 400;
pub const SIZE_RIGHT: i32 = 624;
pub const NAME_W: i32 = KIND_X - TEXT_X - 16;
pub const FOOTER_Y: i32 = ROWS_Y + ROWS as i32 * ROW_H + 6;
pub const MESSAGE_Y: i32 = FOOTER_Y + ROW_H + 4;
pub const HINTS_Y: i32 = 350;
/// The dialog's box, over the rows.
pub const DIALOG: Rect = Rect::new(100, 110, 440, 104);
/// The rename field, inside the dialog.
pub const FIELD: Rect = Rect::new(116, 140, 408, 24);

/// Draw `view`, its listing from row `top`, into `pixels` (`stride` pixels
/// a row, at least [`WIDTH`] x [`HEIGHT`]). `None` if the buffer is too
/// small for the window.
pub fn paint(
    layer: &mut T0Layer,
    view: &View,
    top: usize,
    pixels: &mut [u32],
    stride: usize,
) -> Option<()> {
    let mut canvas = Canvas::new(pixels, WIDTH, HEIGHT, stride)?;
    let full = Rect::new(0, 0, WIDTH as i32, HEIGHT as i32);
    canvas.fill(full, BG);

    canvas.fill(Rect::new(0, 0, WIDTH as i32, TITLE_H), BAND_BG);
    canvas.fill(Rect::new(0, TITLE_H - 1, WIDTH as i32, 1), RULE);
    let title = Rect::new(0, 0, WIDTH as i32, TITLE_H - 1);
    text(
        layer,
        &mut canvas,
        &view.title,
        TEXT_X,
        4,
        TITLE_TEXT,
        title,
    );
    text(
        layer,
        &mut canvas,
        &view.location,
        LOCATION_X,
        4,
        STATUS_TEXT,
        title,
    );

    draw_rows(layer, &mut canvas, &view.rows, view.selected, top);

    if let Some(footer) = &view.footer {
        text(
            layer,
            &mut canvas,
            footer,
            TEXT_X,
            FOOTER_Y,
            STATUS_TEXT,
            full,
        );
    }
    if let Some(message) = &view.message {
        text(
            layer,
            &mut canvas,
            message,
            TEXT_X,
            MESSAGE_Y,
            MESSAGE_TEXT,
            full,
        );
    }

    canvas.fill(
        Rect::new(0, HINTS_Y, WIDTH as i32, HEIGHT as i32 - HINTS_Y),
        BAND_BG,
    );
    canvas.fill(Rect::new(0, HINTS_Y, WIDTH as i32, 1), RULE);
    for (i, hint) in view.hints.iter().enumerate() {
        let y = HINTS_Y + 3 + i as i32 * (ROW_H + 2);
        text(layer, &mut canvas, hint, TEXT_X, y, STATUS_TEXT, full);
    }

    if let Some(dialog) = &view.dialog {
        draw_dialog(layer, &mut canvas, dialog);
    }
    Some(())
}

/// The listing's rows from `top`: name, kind and size, the selected one on
/// the selection colour. The part a trusted picker could share.
pub fn draw_rows(
    layer: &mut T0Layer,
    canvas: &mut Canvas<'_>,
    rows: &[RowView],
    selected: Option<usize>,
    top: usize,
) {
    for (i, row) in rows.iter().enumerate().skip(top).take(ROWS) {
        let y = ROWS_Y + (i - top) as i32 * ROW_H;
        let band = Rect::new(0, y, WIDTH as i32, ROW_H);
        if selected == Some(i) {
            canvas.fill(band, SELECTION);
        }
        let name = Rect::new(TEXT_X, y, NAME_W, ROW_H);
        text(layer, canvas, &row.label, TEXT_X, y, TEXT, name);
        text(layer, canvas, &row.kind, KIND_X, y, STATUS_TEXT, band);
        let x = SIZE_RIGHT - ceil(width(layer, &row.size));
        text(layer, canvas, &row.size, x, y, STATUS_TEXT, band);
    }
}

fn draw_dialog(layer: &mut T0Layer, canvas: &mut Canvas<'_>, dialog: &Dialog) {
    canvas.fill(DIALOG, PROMPT_BG);
    let (x, w) = (DIALOG.x + 16, DIALOG.width - 32);
    let clip = Rect::new(x, DIALOG.y, w, DIALOG.height);
    match dialog {
        Dialog::Rename { title, field, hint } => {
            text(layer, canvas, title, x, DIALOG.y + 8, TITLE_TEXT, clip);
            canvas.fill(FIELD, BUTTON_BG);
            let inside = Rect::new(FIELD.x + 4, FIELD.y, FIELD.width - 8, FIELD.height);
            text(layer, canvas, field, FIELD.x + 6, FIELD.y + 2, TEXT, inside);
            // The caret, after what is typed.
            let caret = FIELD.x + 6 + ceil(width(layer, field)) + 1;
            canvas.fill(Rect::new(caret, FIELD.y + 4, 2, FIELD.height - 8), TEXT);
            text(layer, canvas, hint, x, DIALOG.y + 72, STATUS_TEXT, clip);
        }
        Dialog::ConfirmDelete {
            question,
            name,
            hint,
        } => {
            text(layer, canvas, question, x, DIALOG.y + 8, TITLE_TEXT, clip);
            text(layer, canvas, name, x, DIALOG.y + 36, TEXT, clip);
            text(layer, canvas, hint, x, DIALOG.y + 72, STATUS_TEXT, clip);
        }
    }
}

/// One line of text with its row's top at `y`.
fn text(
    layer: &mut T0Layer,
    canvas: &mut Canvas<'_>,
    line: &str,
    x: i32,
    y: i32,
    color: u32,
    clip: Rect,
) {
    let baseline = y + layer.baseline();
    layer.draw(canvas, line, (x as f32, baseline), color, clip);
}

/// The least whole pixel at or past `x` (no_std has no `f32::ceil`).
fn ceil(x: f32) -> i32 {
    -(neo_text::raster::floor(-x) as i32)
}

/// A line's advance in pixels.
pub fn width(layer: &T0Layer, line: &str) -> f32 {
    let mut stops: Vec<(usize, f32)> = Vec::new();
    Measure::boundaries(layer, line, &mut stops);
    stops.last().map_or(0.0, |&(_, x)| x)
}

/// The rows as the window shows them, `|label|kind|size|` with `>` before
/// the selected one: the scenarios' read-back of the listing.
pub fn rows_text(view: &View, top: usize) -> Vec<String> {
    let mut out = Vec::new();
    for (i, row) in view.rows.iter().enumerate().skip(top).take(ROWS) {
        let mut line = String::new();
        if view.selected == Some(i) {
            line.push('>');
        }
        line.push('|');
        line.push_str(&row.label);
        line.push('|');
        line.push_str(&row.kind);
        line.push('|');
        line.push_str(&row.size);
        line.push('|');
        out.push(line);
    }
    out
}
