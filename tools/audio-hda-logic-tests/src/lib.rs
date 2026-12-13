// SPDX-License-Identifier: MPL-2.0
//! Host tests for the HD Audio driver logic
//! (`kernel/src/drivers/audio/hda_logic.rs`) and the audio admission decision
//! (`kernel/src/drivers/audio/admit_logic.rs`).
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

extern crate alloc;

// The kernel's logic files are included whole; the host tests do not call
// every item the kernel does (a label, a helper the driver uses directly).
#[allow(dead_code)]
#[path = "../../../kernel/src/drivers/audio/hda_logic.rs"]
mod hda_logic;

#[allow(dead_code)]
#[path = "../../../kernel/src/drivers/audio/admit_logic.rs"]
mod audio_admit_logic;

#[allow(dead_code)]
#[path = "../../../kernel/src/drivers/audio/abi_logic.rs"]
mod abi_logic;

#[allow(dead_code)]
#[path = "../../../kernel/src/drivers/audio/codec_logic.rs"]
mod codec_logic;

#[allow(dead_code)]
#[path = "../../../kernel/src/drivers/audio/indicator_logic.rs"]
mod indicator_logic;

// The kernel's path to it, for `watchdog_paint_logic`.
mod drivers {
    pub mod audio {
        pub(crate) use crate::indicator_logic;
    }
}

// OT-126 R3 (relay 762): the freeze watchdog's raster. Only the tests call it.
#[allow(dead_code)]
#[path = "../../../kernel/src/watchdog_paint_logic.rs"]
mod watchdog_paint_logic;

/// The playback fixture's tables, which the capture measures correlate
/// against (`crate::audio_fixture` in the file below).
#[allow(dead_code)]
#[path = "../../../userland/libneo/src/audio_fixture.rs"]
mod audio_fixture;

/// Rung 3: the bring-up step's capture measures (its tests run here; libneo
/// itself can't build host tests).
#[allow(dead_code)]
#[path = "../../../userland/libneo/src/audio_measure.rs"]
mod audio_measure;

/// R3B: the capture resampler (its tests run here too).
#[allow(dead_code)]
#[path = "../../../userland/libneo/src/audio_resample.rs"]
mod audio_resample;

#[cfg(test)]
mod abi_tests;

#[cfg(test)]
mod capture_tests;

#[cfg(test)]
mod codec_tests;

#[cfg(test)]
mod model;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod window_model;
