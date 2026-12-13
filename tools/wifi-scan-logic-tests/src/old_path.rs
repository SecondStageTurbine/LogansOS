// SPDX-License-Identifier: MPL-2.0
//! The MT7601U driver's scan path as it is on `main` at `050fda2162ab`
//! (2026-12-13), frozen: the oracle step 2's replay compares the new
//! `scan_logic` path against (`Plans/NOTE-2026-12-13-wifi-scan-bss-layer.md`
//! §4a). **Never edit this file to make a replay pass.** If the driver's real
//! path changes before step 2 lands, the freeze moves to that commit, with the
//! new copy reviewed as such.
//!
//! Copied from:
//! - `kernel/src/drivers/usb/mt7601u/rx_logic.rs` (`Bss`, `frame_bssid`,
//!   `frame_ssid`, `frame_channel`), verbatim below;
//! - `kernel/src/drivers/usb/mt7601u/mod.rs`: `parse_rx`'s tagging
//!   (`frame_channel` or the tuned channel; the SSID copied up to 32 bytes),
//!   `record_bss` (first sighting wins; `MAX_BSS = 64`), and
//!   `maybe_associate`'s candidate filter and order (SSID equal, the parked
//!   channel if set, then a stable sort by channel), restated as functions.
//!
//! Those files last changed at `d4a7e8397` (2026-12-05).

#![allow(dead_code)]

pub const FC0_BEACON: u8 = 0x80;
pub const FC0_PROBE_RESP: u8 = 0x50;

/// A discovered BSS (the scan-list element).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Bss {
    pub bssid: [u8; 6],
    pub is_probe_resp: bool,
    /// The channel this BSS was heard on (set by the scan loop, 0 if unknown).
    /// W2 ISC-1 needs it to tune the radio before associating.
    pub channel: u8,
    /// The SSID (filled by the scan from the beacon's SSID IE; `ssid_len` bytes
    /// valid). W2 ISC-1 matches the configured target SSID against this.
    pub ssid: [u8; 32],
    pub ssid_len: u8,
}

/// Extract the BSSID from a beacon or probe-response management frame
/// (addr3 = bytes 16..22). `None` if the frame is too short or not a
/// beacon/probe-response.
pub fn frame_bssid(frame: &[u8]) -> Option<Bss> {
    if frame.len() < 24 {
        return None;
    }
    let is_beacon = frame[0] == FC0_BEACON;
    let is_probe = frame[0] == FC0_PROBE_RESP;
    if !is_beacon && !is_probe {
        return None;
    }
    let mut bssid = [0u8; 6];
    bssid.copy_from_slice(&frame[16..22]);
    Some(Bss {
        bssid,
        is_probe_resp: is_probe,
        channel: 0,      // filled by the scan loop (the frame doesn't carry it)
        ssid: [0u8; 32], // filled by the scan from frame_ssid()
        ssid_len: 0,
    })
}

/// Extract the SSID IE (tag 0) from a beacon/probe-response. The fixed body is
/// 12 bytes (timestamp 8 + beacon-interval 2 + capability 2) after the 24-byte
/// MAC header, so IEs start at offset 36. Returns the SSID bytes (may be empty
/// for a hidden SSID), or `None` if absent/malformed.
pub fn frame_ssid(frame: &[u8]) -> Option<&[u8]> {
    const IE_START: usize = 36;
    if frame.len() < IE_START {
        return None;
    }
    let mut off = IE_START;
    while off + 2 <= frame.len() {
        let tag = frame[off];
        let len = frame[off + 1] as usize;
        if off + 2 + len > frame.len() {
            return None;
        }
        if tag == 0 {
            return Some(&frame[off + 2..off + 2 + len]);
        }
        off += 2 + len;
    }
    None
}

/// Extract the AP's ACTUAL operating channel from a beacon/probe-response: the
/// DS Parameter Set IE (tag 3, 1-byte channel) is authoritative; the HT Operation
/// IE (tag 61, byte 0 = primary channel) is the fallback. Returns `None` only if
/// neither IE is present (then the scan keeps the tuned channel).
///
/// This is load-bearing: a strong, close AP on (say) ch6 is heard while the radio
/// is tuned to an OVERLAPPING channel (ch3 is 15 MHz away — both 20 MHz wide), so
/// tagging the BSS with the tuned channel points the supplicant at the WRONG
/// channel. It then transmits auth on ch3 while the AP listens on ch6 → the AP
/// never hears us (directed_to_us=0, success=false), power-independent, with a
/// byte-perfect frame and working RX. Parsing the real channel here fixes it.
pub fn frame_channel(frame: &[u8]) -> Option<u8> {
    const IE_START: usize = 36;
    if frame.len() < IE_START {
        return None;
    }
    let mut ht_primary: Option<u8> = None;
    let mut off = IE_START;
    while off + 2 <= frame.len() {
        let tag = frame[off];
        let len = frame[off + 1] as usize;
        if off + 2 + len > frame.len() {
            break;
        }
        if tag == 3 && len >= 1 {
            return Some(frame[off + 2]); // DS Parameter Set — authoritative
        }
        if tag == 61 && len >= 1 && ht_primary.is_none() {
            ht_primary = Some(frame[off + 2]); // HT Operation primary channel (fallback)
        }
        off += 2 + len;
    }
    ht_primary
}

// --- `mod.rs`, restated -----------------------------------------------------

/// `MAX_BSS` (`mod.rs:252`).
pub const MAX_BSS: usize = 64;

/// `parse_rx`'s per-frame work (`mod.rs:2474-2511`), for one 802.11 frame
/// already out of its RXWI segment: the BSS it would record, if any.
pub fn tag(frame: &[u8], cur_channel: u8) -> Option<Bss> {
    let mut bss = frame_bssid(frame)?;
    bss.channel = frame_channel(frame).unwrap_or(cur_channel);
    if let Some(ssid) = frame_ssid(frame) {
        let n = ssid.len().min(bss.ssid.len());
        bss.ssid[..n].copy_from_slice(&ssid[..n]);
        bss.ssid_len = n as u8;
    }
    Some(bss)
}

/// `record_bss` (`mod.rs:2513-2523`): first sighting wins, at most 64.
pub fn record_bss(list: &mut Vec<Bss>, bss: Bss) -> bool {
    if list.iter().any(|b| b.bssid == bss.bssid) {
        return false;
    }
    if list.len() >= MAX_BSS {
        return false;
    }
    list.push(bss);
    true
}

/// `maybe_associate`'s candidate list (`mod.rs:4061-4110`): the BSSes whose
/// SSID equals the target's, on the parked channel if one is set, in a stable
/// order by channel.
pub fn candidates(list: &[Bss], want: &[u8], stay_ch: u8) -> Vec<([u8; 6], u8)> {
    let mut c: Vec<([u8; 6], u8)> = list
        .iter()
        .filter(|b| b.ssid_len as usize == want.len() && &b.ssid[..want.len()] == want)
        .filter(|b| stay_ch == 0 || b.channel == stay_ch)
        .map(|b| (b.bssid, b.channel))
        .collect();
    c.sort_by_key(|&(_, ch)| ch);
    c
}
