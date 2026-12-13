// SPDX-License-Identifier: MPL-2.0
//! Host tests for the HD Audio driver logic
//! (`kernel/src/drivers/audio/hda_logic.rs`) and the audio admission decision
//! (`kernel/src/drivers/audio/admit_logic.rs`), with the DMAR parser it
//! reads scopes through (`kernel/src/acpi/dmar_logic.rs`).
//!
//! The byte fixtures are laid out by hand. Their source is the Intel High
//! Definition Audio specification rev. 1.0a as banked in
//! `docs/THINK-2026-12-04-audio-rung0-hda-design.md` §1.2 and §1.3 (written by
//! another seat from the raw PDF), cross-checked here against the bit
//! positions in FreeBSD's `hda_reg.h` (`HDA_CMD_CAD_SHIFT` 28,
//! `HDA_CMD_NID_SHIFT` 20, `HDA_CMD_VERB_12BIT_SHIFT` 8,
//! `HDA_CMD_VERB_4BIT_SHIFT` 16) and `hdac_reg.h`, fetched with curl at commit
//! `de89d4ab0773cc0b68ed191c2184621e2db060f6`. They do not come from the
//! encoders under test.
//!
//! The sequences are run against [`model::Controller`], a register model of
//! a controller with fault knobs. Its command engine follows the emulated
//! controller the gate uses (it stops fetching commands when the response
//! count is reached, until RINTFL is written back).

// The kernel's logic files are included whole; the host tests do not call
// every item the kernel does (a label, a helper the driver uses directly).
#[allow(dead_code)]
#[path = "../../../kernel/src/drivers/audio/hda_logic.rs"]
mod hda_logic;

#[allow(dead_code)]
#[path = "../../../kernel/src/drivers/audio/admit_logic.rs"]
mod audio_admit_logic;

// The admission decision reads device scopes with the kernel's shared DMAR
// parser, by its kernel path (`crate::acpi::dmar_logic`).
#[allow(dead_code)]
#[path = "../../../kernel/src/acpi/dmar_logic.rs"]
pub(crate) mod dmar_logic;
mod acpi {
    pub(crate) use super::dmar_logic;
}

#[cfg(test)]
mod model;

#[cfg(test)]
mod tests;
