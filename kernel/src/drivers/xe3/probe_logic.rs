// SPDX-License-Identifier: MPL-2.0
//! OT-128 G1: the Xe3 identify-only probe's pure half: the identity tables,
//! the decodes of standard PCI fields and the `xe:` line buffer.
//! `tools/xe3-probe-logic-tests` checks them against hand-written values.
//! `docs/NOTE-2026-12-07-ot128-g1-xe3-probe.md` is the design (revision 2,
//! after relay 733: config space only; no MMIO).

pub const VENDOR_INTEL: u16 = 0x8086;
/// The Zenbook's GPU (G0 §1).
pub const DEVICE_PTL_B0A0: u16 = 0xB0A0;
/// The integrated GPU's slot.
pub const SLOT: (u8, u8, u8) = (0, 2, 0);
/// PCI base class: display controller.
pub const CLASS_DISPLAY: u8 = 0x03;

/// Linux's `INTEL_PTL_IDS` (`include/drm/intel/pciids.h:871`-`:884` at
/// `292ac9b693fa`): whether the identity is the part G0 planned for.
pub const PTL_IDS: [u16; 13] = [
    0xB080, 0xB081, 0xB082, 0xB083, 0xB084, 0xB085, 0xB086, 0xB087, 0xB08F, 0xB090, 0xB0A0, 0xB0A1,
    0xB0B0,
];

pub fn is_ptl(device: u16) -> bool {
    PTL_IDS.contains(&device)
}

/// Standard capability IDs the probe looks for (PCI Local Bus 3.0 Appendix
/// H; PCIe Base §7.5): power management, MSI, PCI Express, MSI-X.
pub const CAP_PM: u8 = 0x01;
pub const CAP_MSI: u8 = 0x05;
pub const CAP_PCIE: u8 = 0x10;
pub const CAP_MSIX: u8 = 0x11;

/// The PM capability's PMCSR offset, if the whole capability fits in the
/// 256-byte configuration space (relay 745 item 2). The PM capability is 8
/// bytes (ID, next, PMC, PMCSR, bridge extension, data; PCI PM 1.2 §3.2), so
/// its header must sit at or below `0xF8`, dword-aligned, in the
/// capability area (`>= 0x40`). `None` is the `pm=malformed` outcome: no
/// field past the header is read. Checked arithmetic throughout.
pub const PM_CAP_LEN: u8 = 8;

pub fn pm_csr_offset(cap: u8) -> Option<u8> {
    if cap < 0x40 || cap & 0x3 != 0 {
        return None;
    }
    // The capability's last byte must exist; then PMCSR (at +4) does too.
    cap.checked_add(PM_CAP_LEN - 1)?;
    cap.checked_add(4)
}

/// PCI header type 0 (a general device): its layout (BARs at `0x10`-`0x24`,
/// subsystem IDs at `0x2C`/`0x2E`) is what the probe interprets. Bit 7 is the
/// multi-function flag.
pub const fn is_type0(header_type: u8) -> bool {
    header_type & 0x7F == 0
}

/// The PMCSR power state (bits 1:0) as `D0`…`D3hot`. A readable PMCSR can't
/// report D3cold: in D3cold, config space itself doesn't answer.
pub const fn power_state(pmcsr: u16) -> &'static str {
    match pmcsr & 3 {
        0 => "D0",
        1 => "D1",
        2 => "D2",
        _ => "D3hot",
    }
}

/// A BAR's raw config dwords, decoded only as the spec defines them: memory
/// or I/O, 64-bit or not, prefetchable, and the programmed base. The extent
/// is never inferred (sizing writes the BAR, and alignment gives no lower
/// bound), so there is no size field.
/// Config-space reads, as the probe makes them (relay 752 item 2). The kernel
/// backs this with `pci::config_read16`/`config_read32`; the host KATs back it
/// with a stub that records every offset read, so the read order is tested,
/// not just the predicates.
pub trait ConfigRead {
    fn read16(&mut self, off: u8) -> u16;
    fn read32(&mut self, off: u8) -> u32;
}

/// The fields only a type-0 header defines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Type0 {
    /// `0x2C`: subsystem vendor ID.
    pub subsys_vendor: u16,
    /// `0x2E`: subsystem ID.
    pub subsys_id: u16,
    /// BAR0 (`0x10`) and BAR2 (`0x18`): (index, low dword, high dword; 0
    /// unless the low dword says 64-bit).
    pub bars: [(u8, u32, u32); 2],
}

/// What the header step read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub command: u16,
    pub status: u16,
    /// `None` for any header that isn't type 0: nothing past the common
    /// fields was read.
    pub type0: Option<Type0>,
}

/// The header step's reads, in order: COMMAND (`0x04`) and STATUS (`0x06`),
/// which every header type shares; then, only for a type-0 header, the
/// subsystem IDs (`0x2C`, `0x2E`) and BAR0/BAR2 with their upper dwords when
/// 64-bit. A type-1 or type-2 header lays out `0x10`-`0x3F` differently, so
/// none of those offsets is read for it.
pub fn read_header<C: ConfigRead>(c: &mut C, header_type: u8) -> Header {
    let command = c.read16(0x04);
    let status = c.read16(0x06);
    if !is_type0(header_type) {
        return Header {
            command,
            status,
            type0: None,
        };
    }
    let subsys_vendor = c.read16(0x2C);
    let subsys_id = c.read16(0x2E);
    let mut bars = [(0u8, 0u32, 0u32); 2];
    for (slot, (idx, off)) in bars.iter_mut().zip([(0u8, 0x10u8), (2, 0x18)]) {
        let lo = c.read32(off);
        let hi = if bar(lo, 0).is64 {
            c.read32(off + 4)
        } else {
            0
        };
        *slot = (idx, lo, hi);
    }
    Header {
        command,
        status,
        type0: Some(Type0 {
            subsys_vendor,
            subsys_id,
            bars,
        }),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar {
    pub is_io: bool,
    pub is64: bool,
    pub prefetch: bool,
    pub base: u64,
}

pub const fn bar(lo: u32, hi: u32) -> Bar {
    if lo & 1 != 0 {
        return Bar {
            is_io: true,
            is64: false,
            prefetch: false,
            base: (lo & !0x3) as u64,
        };
    }
    let is64 = (lo >> 1) & 3 == 2;
    Bar {
        is_io: false,
        is64,
        prefetch: lo & 0x8 != 0,
        base: (if is64 { (hi as u64) << 32 } else { 0 }) | (lo & !0xf) as u64,
    }
}

/// The probe's terminal outcome.
pub const fn outcome(found: bool, ptl: bool) -> &'static str {
    match (found, ptl) {
        (false, _) => "absent",
        (true, true) => "identified_ptl",
        (true, false) => "identified_other",
    }
}

/// The outcome for a found function whose header isn't type 0: its fields
/// past the common header aren't interpreted.
pub const OUTCOME_UNSUPPORTED_HEADER: &str = "unsupported_header";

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
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl Default for Line {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Write for Line {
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
