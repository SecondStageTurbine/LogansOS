// SPDX-License-Identifier: MPL-2.0
//! neo-files: the Files window (OT-88 rung F1b).
//!
//! Design: `docs/THINK-2026-10-29-ot88-app-model.md` §2.4 and §4.3, and
//! `Plans/DISPATCH-2026-12-04-seat-j-f1b-files-app.md`. `files-core` (F1a)
//! decides everything Files does and holds no syscall; this crate is the
//! window around it, still with no syscall, so every piece is a host test:
//!
//! - [`keys`]: the key map (HID usages to `files_core::Input`) and the
//!   pointer's row hit-test;
//! - [`window`]: [`window::FilesWindow`], the state the app keeps around
//!   `files_core::Files` (the scroll, the clicks, the broker's last answer);
//! - [`paint`]: `files_core::View` drawn into the client's pixels.
//!
//! `neo-worker`'s `files-app` role runs the WM client around it
//! (`userland/neo-worker/src/files_app.rs`): the handshake, the adapter onto
//! F0's calls under its one root directory cap, and "open with" through the
//! broker (`OP_OPEN_WITH`).
//!
//! Row painting is the seam a trusted picker (`picker-core`) could share
//! later: [`paint::draw_rows`] takes the rows and the selection only.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod keys;
pub mod log;
pub mod paint;
pub mod window;

#[cfg(test)]
mod tests;
