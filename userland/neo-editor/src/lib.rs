// SPDX-License-Identifier: MPL-2.0
//! neo-editor: the text editor window (OT-67, rung E2).
//!
//! Design: `docs/THINK-2026-10-29-ot67-editor.md` §2-§5 and §8 (D1-D7), and
//! the app model's §2.3, §2.4, §4.3 and §6.1
//! (`docs/THINK-2026-10-29-ot88-app-model.md`). This crate is the part of the
//! app with no syscalls, so every piece is a host test:
//!
//! - [`editor_logic`]: the key map, the status line's text, the close
//!   prompt's state machine, and the D6 (read-only view) and D7 (the cap)
//!   decisions;
//! - [`layer`]: the [`layer::TextLayer`] trait the editor draws through, and
//!   its T0 implementation over neo-text (Inter, D2);
//! - [`view`]: the window: the document (`neo-edit-core`, E1), scrolling, the
//!   pointer, find, and drawing only the bands that changed.
//!
//! `neo-worker`'s `editor-app` role runs the WM client around it
//! (`userland/neo-worker/src/editor_app.rs`): the handshake, the file handle
//! it was given, saving through W1 (`SYS_FILE_REPLACE`), and the commits.
//! Cut, copy and paste are E3 (they need the WM clipboard, C1).

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod editor_logic;
pub mod layer;
pub mod view;

#[cfg(test)]
mod tests;
