// SPDX-License-Identifier: MPL-2.0
//! OT-131 item 1: decoding the BE211's identity, pure. The kernel side
//! (`probe.rs`, feature `iwl-be211-probe`) reads PCI config space and four
//! CSRs; this turns those raw words into the lines the Zenbook's screen
//! shows and the verdict on which firmware image the radio needs.
//!
//! Register meanings from the pinned Linux headers (`torvalds/linux` @
//! `c3500c5ef648855b0063e763d3847688fe68711d`, iwlwifi `iwl-csr.h`,
//! `iwl-config.h`, `iwl-drv.c` name assembly), read for the field layout.
//!
//! - `CSR_HW_REV` (0x028): bits 15:4 MAC type (SC = 0x048), bits 3:0 MAC
//!   step (0 = A) for every family from 8000 on.
//! - `CSR_HW_RF_ID` (0x09c): bits 23:12 RF type (WH = 0x113), 11:8 RF step
//!   (1 = B), bit 28 CDB, bit 29 jacket. A blank OTP reads RF type 0; the
//!   reference driver then reads the CRF id from peripheral (PRPH) space,
//!   which needs NIC access (register writes). The probe does not.
//! - The firmware prefix is `iwlwifi-<mac>-<mac step>0-<rf><cdb ? "4">-<rf step>0`.

#![allow(dead_code)] // the kernel probe consumes a subset; the rest is host-tested

pub const VENDOR_INTEL: u16 = 0x8086;
pub const DEVICE_BE211: u16 = 0xE340;

pub mod csr {
    pub const HW_IF_CONFIG: u32 = 0x000;
    pub const GP_CNTRL: u32 = 0x024;
    pub const HW_REV: u32 = 0x028;
    pub const HW_RF_ID: u32 = 0x09c;
}

pub const MAC_TYPE_SC: u16 = 0x048;
pub const MAC_TYPE_SC2: u16 = 0x049;
pub const MAC_TYPE_SC2F: u16 = 0x04A;
pub const RF_TYPE_FM: u16 = 0x112;
pub const RF_TYPE_WH: u16 = 0x113;

/// The pinned image's prefix and the steps it serves.
pub const PINNED_PREFIX: &str = "iwlwifi-sc-a0-wh-b0";

pub fn mac_type(hw_rev: u32) -> u16 {
    ((hw_rev & 0x000F_FFF0) >> 4) as u16
}
pub fn mac_step(hw_rev: u32) -> u8 {
    (hw_rev & 0xF) as u8
}
pub fn rf_type(rf_id: u32) -> u16 {
    ((rf_id & 0x0FFF_F000) >> 12) as u16
}
pub fn rf_step(rf_id: u32) -> u8 {
    ((rf_id >> 8) & 0xF) as u8
}
pub fn rf_cdb(rf_id: u32) -> bool {
    rf_id & (1 << 28) != 0
}
pub fn rf_jacket(rf_id: u32) -> bool {
    rf_id & (1 << 29) != 0
}

/// Step number to the filename letter: 0xE (TC) reads as 'a', 0xF as 'z'.
pub fn step_letter(step: u8) -> u8 {
    match step {
        0xF => b'z',
        0xE => b'a',
        s => b'a' + (s & 0xF),
    }
}

/// Subsystem-id fields the device table keys on.
pub fn subsys_rf_id(subsys: u16) -> u8 {
    ((subsys & 0x00F0) >> 4) as u8
}
pub fn subsys_bw_limited(subsys: u16) -> bool {
    subsys & 0x0200 != 0
}

/// The raw words the kernel probe collects.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Raw {
    pub bdf: (u8, u8, u8),
    pub vendor: u16,
    pub device: u16,
    pub subsys_vendor: u16,
    pub subsys: u16,
    pub revision: u8,
    /// class << 16 | subclass << 8 | prog-if.
    pub class: u32,
    /// PCI COMMAND as found, before the probe touched it.
    pub command: u16,
    /// BAR0 low and high dwords as found.
    pub bar0_lo: u32,
    pub bar0_hi: u32,
    /// `None` when the CSRs were not read (BAR0 unusable).
    pub csrs: Option<Csrs>,
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Csrs {
    pub hw_if_config: u32,
    pub gp_cntrl: u32,
    pub hw_rev: u32,
    pub rf_id: u32,
}

/// The verdict, one per discriminator branch of the run.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Verdict {
    /// BAR0 is unassigned (base 0): firmware left the device without MMIO.
    Bar0Unassigned,
    /// BAR0 is an I/O BAR or reserved type: not this device's layout.
    Bar0NotMem,
    /// CSRs read all-ones: the device did not answer (D3, link down, decode off).
    NoResponse,
    /// CSRs read zero for HW_REV: powered but not a sane MAC.
    HwRevZero,
    /// The MAC is not SC: a different platform than the research assumed.
    UnexpectedMac { mac: u16 },
    /// RF type 0: blank OTP; the CRF id is in PRPH space (a later rung).
    RfBlank,
    /// An RF other than WH.
    UnexpectedRf { rf: u16 },
    /// SC + WH, but a step or CDB the pinned image does not serve.
    NotPinnedStep,
    /// SC-A + WH-B, not CDB: the pinned `...-c109.ucode` applies.
    Pinned,
}

impl Verdict {
    pub fn tag(self) -> &'static str {
        match self {
            Verdict::Bar0Unassigned => "BAR0-UNASSIGNED",
            Verdict::Bar0NotMem => "BAR0-NOT-MEM",
            Verdict::NoResponse => "NO-RESPONSE",
            Verdict::HwRevZero => "HWREV-ZERO",
            Verdict::UnexpectedMac { .. } => "UNEXPECTED-MAC",
            Verdict::RfBlank => "RF-BLANK-OTP",
            Verdict::UnexpectedRf { .. } => "UNEXPECTED-RF",
            Verdict::NotPinnedStep => "STEP-NOT-PINNED",
            Verdict::Pinned => "PINNED-IMAGE-MATCHES",
        }
    }
}

/// BAR0's base, if it is a usable memory BAR.
pub fn bar0_base(lo: u32, hi: u32) -> Result<u64, Verdict> {
    if lo & 1 != 0 {
        return Err(Verdict::Bar0NotMem);
    }
    let ty = (lo >> 1) & 3;
    let base = match ty {
        0 => (lo & 0xFFFF_FFF0) as u64,
        2 => ((hi as u64) << 32) | (lo & 0xFFFF_FFF0) as u64,
        _ => return Err(Verdict::Bar0NotMem),
    };
    if base == 0 {
        return Err(Verdict::Bar0Unassigned);
    }
    Ok(base)
}

pub fn verdict(c: &Csrs) -> Verdict {
    if c.hw_rev == 0xFFFF_FFFF && c.rf_id == 0xFFFF_FFFF {
        return Verdict::NoResponse;
    }
    if c.hw_rev == 0xFFFF_FFFF {
        return Verdict::NoResponse;
    }
    if c.hw_rev == 0 {
        return Verdict::HwRevZero;
    }
    let mac = mac_type(c.hw_rev);
    if mac != MAC_TYPE_SC {
        return Verdict::UnexpectedMac { mac };
    }
    let rf = rf_type(c.rf_id);
    if rf == 0 {
        return Verdict::RfBlank;
    }
    if rf != RF_TYPE_WH {
        return Verdict::UnexpectedRf { rf };
    }
    if mac_step(c.hw_rev) == 0 && rf_step(c.rf_id) == 1 && !rf_cdb(c.rf_id) {
        Verdict::Pinned
    } else {
        Verdict::NotPinnedStep
    }
}

/// The firmware prefix the radio asks for, e.g. `iwlwifi-sc-a0-wh-b0`,
/// written into `out`; returns the length. `None` for a MAC or RF this
/// probe does not name.
pub fn fw_prefix(c: &Csrs, out: &mut [u8; 32]) -> Option<usize> {
    let mac: &[u8] = match mac_type(c.hw_rev) {
        MAC_TYPE_SC => b"sc",
        MAC_TYPE_SC2 | MAC_TYPE_SC2F => b"sc2",
        _ => return None,
    };
    let rf: &[u8] = match rf_type(c.rf_id) {
        RF_TYPE_WH => b"wh",
        RF_TYPE_FM => b"fm",
        _ => return None,
    };
    let mut n = 0;
    let mut put = |s: &[u8]| {
        out[n..n + s.len()].copy_from_slice(s);
        n += s.len();
    };
    put(b"iwlwifi-");
    put(mac);
    put(&[b'-', step_letter(mac_step(c.hw_rev)), b'0', b'-']);
    put(rf);
    if rf_cdb(c.rf_id) {
        put(b"4");
    }
    put(&[b'-', step_letter(rf_step(c.rf_id)), b'0']);
    Some(n)
}

/// A fixed-capacity line buffer, so the kernel probe formats without the
/// heap and the host tests compare exact text.
pub struct Line {
    buf: [u8; 96],
    len: usize,
}

impl Line {
    pub fn new() -> Self {
        Line {
            buf: [0; 96],
            len: 0,
        }
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("?")
    }
}

impl Default for Line {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let b = s.as_bytes();
        let room = self.buf.len() - self.len;
        let n = b.len().min(room);
        self.buf[self.len..self.len + n].copy_from_slice(&b[..n]);
        self.len += n;
        if n < b.len() {
            Err(core::fmt::Error)
        } else {
            Ok(())
        }
    }
}

/// The screen lines, in order. Short enough (≤ 80 columns) that one photo
/// holds them all; every line starts `iwl:` so they are easy to find.
pub fn lines(r: &Raw, cmd_mem_set_by_probe: bool) -> [Line; 4] {
    use core::fmt::Write;
    let mut l = [Line::new(), Line::new(), Line::new(), Line::new()];
    let _ = write!(
        l[0],
        "iwl: {:02x}:{:02x}.{} {:04x}:{:04x} sub {:04x}:{:04x} rev {:02x} cls {:06x}",
        r.bdf.0,
        r.bdf.1,
        r.bdf.2,
        r.vendor,
        r.device,
        r.subsys_vendor,
        r.subsys,
        r.revision,
        r.class
    );
    let _ = write!(
        l[1],
        "iwl: cmd {:04x} bar0 {:08x}:{:08x} mem-set-by-probe {}",
        r.command,
        r.bar0_hi,
        r.bar0_lo,
        if cmd_mem_set_by_probe { "yes" } else { "no" }
    );
    match r.csrs {
        None => {
            let v = bar0_base(r.bar0_lo, r.bar0_hi)
                .err()
                .unwrap_or(Verdict::NoResponse);
            let _ = write!(l[2], "iwl: csr not read");
            let _ = write!(l[3], "iwl: verdict {}", v.tag());
        }
        Some(c) => {
            let _ = write!(
                l[2],
                "iwl: if {:08x} gp {:08x} rev {:08x} rf {:08x}",
                c.hw_if_config, c.gp_cntrl, c.hw_rev, c.rf_id
            );
            let mut p = [0u8; 32];
            let name = fw_prefix(&c, &mut p)
                .and_then(|n| core::str::from_utf8(&p[..n]).ok())
                .unwrap_or("-");
            let _ = write!(
                l[3],
                "iwl: mac {:03x}/{} rf {:03x}/{} cdb {} fw {} {}",
                mac_type(c.hw_rev),
                step_letter(mac_step(c.hw_rev)) as char,
                rf_type(c.rf_id),
                step_letter(rf_step(c.rf_id)) as char,
                rf_cdb(c.rf_id) as u8,
                name,
                verdict(&c).tag()
            );
        }
    }
    l
}
