// SPDX-License-Identifier: MPL-2.0
//! Audio drivers (OT-126). Rung 1A: the HD Audio controller's containment
//! and command transport. Rung 1B: the playback route, stream and ABI.
//! Compiled only under `audio-hda`.

pub mod abi_logic;
pub mod admit_logic;
pub mod codec_logic;
pub mod deferred_log;
pub mod hda;
pub mod hda_logic;
#[cfg(feature = "audio-capture")]
pub mod indicator;
#[cfg(feature = "audio-capture")]
pub mod indicator_logic;
pub mod stream;
