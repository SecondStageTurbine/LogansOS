// SPDX-License-Identifier: MPL-2.0
//! OT-128 G1: the Xe3 identify-only probe's pure half: the register offsets,
//! their field decodes and the `xe:` lines. `tools/xe3-probe-logic-tests`
//! checks the decodes against hand-written register values.
//!
//! Offsets and fields are facts from Linux's `xe` register headers at
//! `292ac9b693fa` (`regs/xe_gt_regs.h:16`, `:38`-`:47`, `:648`;
//! `regs/xe_regs.h:35`-`:40`), written here as constants; no code is copied.
//! `docs/NOTE-2026-12-07-ot128-g1-xe3-probe.md` is the plan.

use core::fmt::Write;

pub const VENDOR_INTEL: u16 = 0x8086;
/// The Zenbook's GPU (G0 §1). Any device at the slot is still read.
pub const DEVICE_PTL_B0A0: u16 = 0xB0A0;
/// Linux's `INTEL_PTL_IDS` (`include/drm/intel/pciids.h:871`-`:884` at
/// `292ac9b693fa`). MMIO is read only on these: BAR0 isn't sized (that would
/// write the live display device's BAR), and on these parts BAR0 holds at
/// least the 16 MiB root tile, which `xe` itself requires (`xe_mmio.c:114`).
pub const PTL_IDS: [u16; 13] = [
    0xB080, 0xB081, 0xB082, 0xB083, 0xB084, 0xB085, 0xB086, 0xB087, 0xB08F, 0xB090, 0xB0A0, 0xB0A1,
    0xB0B0,
];

pub fn is_ptl(device: u16) -> bool {
    PTL_IDS.contains(&device)
}

/// The integrated GPU's slot.
pub const SLOT: (u8, u8, u8) = (0, 2, 0);
/// PCI base class: display controller.
pub const CLASS_DISPLAY: u8 = 0x03;

/// `GMD_ID`, the primary GT's IP version.
pub const GMD_ID: u32 = 0xd8c;
/// The media GT's registers start here (`MEDIA_GT_GSI_OFFSET`).
pub const MEDIA_GT_OFFSET: u32 = 0x38_0000;
/// The media GT's `GMD_ID`.
pub const GMD_ID_MEDIA: u32 = MEDIA_GT_OFFSET + GMD_ID;
/// `FORCEWAKE_ACK_GT`: read only, never requested.
pub const FORCEWAKE_ACK_GT: u32 = 0x13_0044;
/// `GGC`: GTT size (GGMS, bits 7:6) and stolen size (GMS, bits 15:8).
pub const GGC: u32 = 0x10_8040;
/// `DSMBASE`, low and high halves (bits 63:20 are the base).
pub const DSMBASE_LO: u32 = 0x10_80C0;
pub const DSMBASE_HI: u32 = 0x10_80C4;

/// Every MMIO offset the probe reads, in order, with its step name. Nothing
/// else in BAR0 is touched.
pub const READS: [(&str, u32); 6] = [
    ("gmd_id", GMD_ID),
    ("gmd_id_media", GMD_ID_MEDIA),
    ("forcewake_ack_gt", FORCEWAKE_ACK_GT),
    ("ggc", GGC),
    ("dsmbase_lo", DSMBASE_LO),
    ("dsmbase_hi", DSMBASE_HI),
];

/// The root tile's MMIO is BAR0's first 16 MiB (`xe_mmio.c:97`); every read
/// is below it.
pub const ROOT_TILE_BYTES: u32 = 16 << 20;

/// A decoded `GMD_ID`: arch (31:22), release (21:14), revision (5:0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GmdId {
    pub arch: u32,
    pub release: u32,
    pub revid: u32,
}

pub const fn gmd_id(v: u32) -> GmdId {
    GmdId {
        arch: v >> 22,
        release: (v >> 14) & 0xff,
        revid: v & 0x3f,
    }
}

/// `GGC`'s fields: GGMS (bits 7:6) and GMS (bits 15:8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ggc {
    pub ggms: u32,
    pub gms: u32,
}

pub const fn ggc(v: u32) -> Ggc {
    Ggc {
        ggms: (v >> 6) & 0x3,
        gms: (v >> 8) & 0xff,
    }
}

/// The stolen size `xe` derives from GMS (`xe_ttm_stolen_mgr.c:132`-`:139`):
/// 0x00–0x04 → GMS × 32 MiB; 0xF0–0xFE → (GMS − 0xF0 + 1) × 4 MiB; else
/// `None` (xe treats it as invalid).
pub const fn stolen_bytes(gms: u32) -> Option<u64> {
    match gms {
        0x00..=0x04 => Some(gms as u64 * (32 << 20)),
        0xF0..=0xFE => Some((gms as u64 - 0xF0 + 1) * (4 << 20)),
        _ => None,
    }
}

/// `DSMBASE`'s base (bits 63:20).
pub const fn dsm_base(lo: u32, hi: u32) -> u64 {
    (((hi as u64) << 32) | lo as u64) & !((1u64 << 20) - 1)
}

/// The PMCSR power state (bits 1:0) as `D0`…`D3`.
pub const fn power_state(pmcsr: u16) -> &'static str {
    match pmcsr & 3 {
        0 => "D0",
        1 => "D1",
        2 => "D2",
        _ => "D3",
    }
}

/// Why MMIO is skipped, if it is: not a Panther Lake ID, BAR0 not a memory
/// BAR, decode off, or a non-D0 state. Decided from config reads alone,
/// before any MMIO.
pub fn mmio_skip(
    known_part: bool,
    command: u16,
    pmcsr: Option<u16>,
    bar0_is_mem: bool,
) -> Option<&'static str> {
    if !known_part {
        Some("not_ptl")
    } else if !bar0_is_mem {
        Some("bar0_not_mem")
    } else if command & 0x2 == 0 {
        Some("decode_off")
    } else if pmcsr.is_some_and(|p| p & 3 != 0) {
        Some("not_d0")
    } else {
        None
    }
}

/// A short line buffer for `xe:` lines (no allocation to format).
pub struct Line {
    buf: [u8; 160],
    len: usize,
}

impl Line {
    pub const fn new() -> Self {
        Self {
            buf: [0; 160],
            len: 0,
        }
    }

    pub fn as_str(&self) -> &str {
        // SAFETY-free: only `write_str` fills the buffer, with whole `&str`s
        // truncated at a char boundary.
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl Default for Line {
    fn default() -> Self {
        Self::new()
    }
}

impl Write for Line {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let room = self.buf.len() - self.len;
        let mut take = s.len().min(room);
        while !s.is_char_boundary(take) {
            take -= 1;
        }
        self.buf[self.len..self.len + take].copy_from_slice(&s.as_bytes()[..take]);
        self.len += take;
        Ok(())
    }
}

/// The decoded lines for the six raw reads (in [`READS`] order).
pub fn decoded_lines(raw: &[u32; 6], mut out: impl FnMut(&str)) {
    for (name, v) in [("primary", raw[0]), ("media", raw[1])] {
        let g = gmd_id(v);
        let mut l = Line::new();
        let _ = write!(
            l,
            "xe: gmd_id gt={} raw={:#010x} arch={} release={} rev={} allones={}",
            name,
            v,
            g.arch,
            g.release,
            g.revid,
            u8::from(v == u32::MAX)
        );
        out(l.as_str());
    }
    let mut l = Line::new();
    let _ = write!(
        l,
        "xe: forcewake_ack_gt raw={:#010x} allones={}",
        raw[2],
        u8::from(raw[2] == u32::MAX)
    );
    out(l.as_str());
    let g = ggc(raw[3]);
    l = Line::new();
    let _ = write!(
        l,
        "xe: ggc raw={:#010x} ggms={:#x} gtt_8mib={} gms={:#x} stolen_mib=",
        raw[3],
        g.ggms,
        u8::from(g.ggms == 0x3),
        g.gms
    );
    match stolen_bytes(g.gms) {
        Some(b) => {
            let _ = write!(l, "{}", b >> 20);
        }
        None => {
            let _ = l.write_str("invalid");
        }
    }
    out(l.as_str());
    l = Line::new();
    let _ = write!(
        l,
        "xe: dsmbase raw_lo={:#010x} raw_hi={:#010x} base={:#x}",
        raw[4],
        raw[5],
        dsm_base(raw[4], raw[5])
    );
    out(l.as_str());
}
