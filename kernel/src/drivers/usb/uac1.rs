// SPDX-License-Identifier: MPL-2.0
//! OT-126 R4A: what the UAC1 parser made of each audio function the host
//! enumerated. Read-only: no interface is selected, no request is sent, no
//! driver binds (isochronous transport is R4B). Off by default
//! (`uac1-parse`); with it off nothing here is compiled.

use alloc::vec::Vec;

use super::uac1_logic::{self, AudioFunction, PathKind, UacError};
use crate::serial_println;
use crate::sync::SwitchMutex;

/// One enumerated configuration that carries an audio interface.
#[derive(Clone, Debug)]
pub struct Seen {
    pub vendor_id: u16,
    pub product_id: u16,
    pub function: Result<AudioFunction, UacError>,
}

static SEEN: SwitchMutex<Vec<Seen>> = SwitchMutex::new(Vec::new());

/// Called by the host for every configuration set it reads. Only a set
/// with an audio-class interface is parsed and kept.
pub fn note(vendor_id: u16, product_id: u16, raw: &[u8]) {
    if !has_audio_interface(raw) {
        return;
    }
    let function = uac1_logic::parse(raw);
    match &function {
        Ok(f) => {
            let paths = uac1_logic::paths(f);
            let count = |k| paths.iter().filter(|p| p.kind == k).count();
            serial_println!(
                "uac1: {:04x}:{:04x} control={} adc={:#06x} units={} stream_alts={} playback={} capture={} monitor={} others={}",
                vendor_id,
                product_id,
                f.control_interface,
                f.bcd_adc,
                f.units.len(),
                f.streams.len(),
                count(PathKind::Playback),
                count(PathKind::Capture),
                count(PathKind::Monitor),
                f.others.len()
            );
        }
        Err(e) => {
            serial_println!(
                "uac1: {:04x}:{:04x} not parsed: {:?}",
                vendor_id,
                product_id,
                e
            );
        }
    }
    SEEN.lock().push(Seen {
        vendor_id,
        product_id,
        function,
    });
}

/// Every audio function seen so far (gate-read).
#[allow(dead_code)]
pub fn seen() -> Vec<Seen> {
    SEEN.lock().clone()
}

/// An interface descriptor of class 1 anywhere in the set (the same total
/// walk as the parser: bLength under 2 or past the end stops it).
fn has_audio_interface(raw: &[u8]) -> bool {
    let mut off = 0usize;
    while off + 2 <= raw.len() {
        let len = raw[off] as usize;
        if len < 2 || off + len > raw.len() {
            return false;
        }
        if raw[off + 1] == 0x04 && len >= 9 && raw[off + 5] == uac1_logic::CLASS_AUDIO {
            return true;
        }
        off += len;
    }
    false
}
