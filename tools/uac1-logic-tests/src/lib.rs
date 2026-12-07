// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/drivers/usb/uac1_logic.rs` (OT-126 R4A). The
//! module is mounted by `#[path]`, so these run the exact code the kernel
//! will.
//!
//! **The byte oracle.** Every descriptor below is written out by hand, one
//! field per line, from FreeBSD's `sys/dev/sound/usb/uaudioreg.h` at
//! `de89d4ab0773` (BSD-2-Clause; `fbsd:N` is its line). Each layout was
//! compared field by field with NetBSD's `uaudioreg.h` at `3c2d7e390edc`:
//! they agree except the input terminal's trailing `iTerminal`, which
//! FreeBSD leaves out of its struct (`fbsd:185`) and NetBSD and QEMU's
//! `hw/usb/dev-audio.c` (`f210851c088e`, a 12-byte descriptor at line 144)
//! carry. FreeBSD and NetBSD share a 1999 ancestor, so they are not fully
//! independent; QEMU's descriptors (read back through our xHCI by the
//! `uac1_qemu_usb_audio` cell) are the independent check. **Each oracle is
//! to be checked against USB Audio 1.0 (`audio10.pdf`) section by section
//! when the specification can be fetched here** (PM decision, 2026-12-07).
//! Nothing here is produced by the code under test.

#![allow(dead_code)]

#[path = "../../../kernel/src/drivers/usb/uac1_logic.rs"]
mod uac1_logic;

#[cfg(test)]
mod tests;
