// SPDX-License-Identifier: MPL-2.0
//! The Files window's view log (the scenarios' read-back): one line each for
//! the location, every shown row, the footer, the message and the dialog.
//! Every part that can hold a name goes through libneo's log escaper
//! (relay 495: a name with U+2028 written raw forged a second log line),
//! so each line is one line of printable ASCII.

use alloc::vec::Vec;

use files_core::{Dialog, View};

#[path = "../../libneo/src/log_escape.rs"]
mod escape;

use crate::paint;

/// `parts`, with each `(text, true)` part escaped.
fn line(parts: &[(&[u8], bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    for &(text, escaped) in parts {
        if escaped {
            escape::log_escape(text, |piece| out.extend_from_slice(piece));
        } else {
            out.extend_from_slice(text);
        }
    }
    out
}

fn dec(n: usize) -> Vec<u8> {
    alloc::format!("{n}").into_bytes()
}

/// The view's log lines, the window scrolled to `top`.
pub fn view_lines(view: &View, top: usize) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    lines.push(line(&[
        (b"FILES location=", false),
        (view.location.as_bytes(), true),
    ]));
    for (i, row) in paint::rows_text(view, top).iter().enumerate() {
        lines.push(line(&[
            (b"FILES row=", false),
            (&dec(i), false),
            (b" ", false),
            (row.as_bytes(), true),
        ]));
    }
    let footer = view.footer.as_deref().unwrap_or_default();
    lines.push(line(&[
        (b"FILES rows=", false),
        (&dec(view.rows.len()), false),
        (b" footer=|", false),
        (footer.as_bytes(), true),
        (b"|", false),
    ]));
    let message = view.message.as_deref().unwrap_or_default();
    lines.push(line(&[
        (b"FILES message=|", false),
        (message.as_bytes(), true),
        (b"|", false),
    ]));
    lines.push(match &view.dialog {
        Some(Dialog::Rename { field, .. }) => line(&[
            (b"FILES dialog=rename field=|", false),
            (field.as_bytes(), true),
            (b"|", false),
        ]),
        Some(Dialog::ConfirmDelete { name, .. }) => line(&[
            (b"FILES dialog=delete name=|", false),
            (name.as_bytes(), true),
            (b"|", false),
        ]),
        None => Vec::from(&b"FILES dialog=none"[..]),
    });
    lines
}
