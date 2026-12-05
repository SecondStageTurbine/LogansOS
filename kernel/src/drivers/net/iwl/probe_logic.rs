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
    /// PMCSR (power state in bits 1:0), `None` without a PM capability.
    pub pmcsr: Option<u16>,
    /// `None` when the CSRs were not read (BAR0 unusable).
    pub csrs: Option<Csrs>,
}

/// `CSR_HW_IF_CONFIG` ownership bits and `CSR_GP_CNTRL` state bits.
pub const IF_IAMT_UP: u32 = 1 << 24;
pub const IF_ME_OWN: u32 = 1 << 25;
pub const GP_MAC_CLOCK_READY: u32 = 1 << 0;
pub const GP_INIT_DONE: u32 = 1 << 2;
/// Set when the hardware RF-kill switch allows the radio.
pub const GP_HW_RF_KILL_SW: u32 = 1 << 27;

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

/// The 32-bit config-space value that writes PCI COMMAND (offset 0x04)
/// without touching STATUS (offset 0x06), which shares its dword.
///
/// CF8/CFC config access is a dword at a time here, and STATUS's error bits
/// are write-one-to-clear: replaying the STATUS half that was just read would
/// clear any error bit firmware left set. Its other bits are read-only, so a
/// zero upper half changes nothing in STATUS.
pub fn command_dword(command: u16) -> u32 {
    command as u32
}

/// The PCI power state from PMCSR bits 1:0.
pub fn pm_state(pmcsr: Option<u16>) -> &'static str {
    match pmcsr.map(|v| v & 3) {
        None => "none",
        Some(0) => "D0",
        Some(1) => "D1",
        Some(2) => "D2",
        _ => "D3hot",
    }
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
pub fn lines(r: &Raw, cmd_mem_set_by_probe: bool) -> [Line; 5] {
    use core::fmt::Write;
    let mut l = [
        Line::new(),
        Line::new(),
        Line::new(),
        Line::new(),
        Line::new(),
    ];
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
            let _ = write!(l[4], "iwl: pm {}", pm_state(r.pmcsr));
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
            let bit = |w: u32, m: u32| u8::from(w & m != 0);
            let _ = write!(
                l[4],
                "iwl: pm {} me-own {} amt-up {} rf-switch-on {} mac-clk {} init-done {}",
                pm_state(r.pmcsr),
                bit(c.hw_if_config, IF_ME_OWN),
                bit(c.hw_if_config, IF_IAMT_UP),
                bit(c.gp_cntrl, GP_HW_RF_KILL_SW),
                bit(c.gp_cntrl, GP_MAC_CLOCK_READY),
                bit(c.gp_cntrl, GP_INIT_DONE)
            );
        }
    }
    l
}

// ---------------------------------------------------------------------------
// Platform data presence (item 6's question, answered on the machine): which
// of the Wi-Fi platform objects the reference driver reads appear in the
// DSDT/SSDT bytes, and whether the Wi-Fi `_DSM` UUID is there. A byte search
// only: no AML is evaluated, so "present" means "named in the tables", not
// "returns usable data". The names are AML NameSegs (four ASCII bytes); the
// UUID is the 16-byte buffer `ToUUID` produces.
// ---------------------------------------------------------------------------

/// The ACPI object names the reference driver evaluates (`fw/acpi.h`).
pub const PLATFORM_NAMES: [&[u8; 4]; 14] = [
    b"WRDS", b"EWRD", b"WGDS", b"WSSS", b"EWSS", b"PPAG", b"WTAS", b"SPLC", b"WRDD", b"ECKV",
    b"WBEM", b"DSBR", b"WPFC", b"GLAI",
];

/// `F21202BF-8F78-4DC6-A5B3-1F738E285ADE` as `ToUUID` lays it out: the first
/// three fields little-endian, the last two as written.
pub const WIFI_DSM_UUID: [u8; 16] = [
    0xBF, 0x02, 0x12, 0xF2, 0x78, 0x8F, 0xC6, 0x4D, 0xA5, 0xB3, 0x1F, 0x73, 0x8E, 0x28, 0x5A, 0xDE,
];

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Presence {
    /// Bit i set: `PLATFORM_NAMES[i]` occurs in some block.
    pub names: u16,
    pub dsm_uuid: bool,
    pub blocks: usize,
    pub bytes: usize,
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

pub fn platform_presence<'a>(blocks: impl IntoIterator<Item = &'a [u8]>) -> Presence {
    let mut p = Presence::default();
    for b in blocks {
        p.blocks += 1;
        p.bytes += b.len();
        for (i, n) in PLATFORM_NAMES.iter().enumerate() {
            if contains(b, &n[..]) {
                p.names |= 1 << i;
            }
        }
        p.dsm_uuid |= contains(b, &WIFI_DSM_UUID);
    }
    p
}

/// The line printed when the DSDT/SSDTs can't be read at all (no RSDP, no
/// root table, no or a bad DSDT, a checksum failure). Distinct from the
/// presence lines: unreadable tables say nothing about what the platform
/// carries (P16 in the groundwork note), while `has none` says it carries
/// none of the objects (P14).
pub const ACPI_UNREADABLE_LINE: &str =
    "iwl: acpi UNREADABLE (no RSDP, root table or DSDT, or bad checksum)";

/// Two screen lines: the summary, and the names found.
pub fn platform_lines(p: &Presence) -> [Line; 2] {
    use core::fmt::Write;
    let mut l = [Line::new(), Line::new()];
    let _ = write!(
        l[0],
        "iwl: acpi blocks {} bytes {} dsm-uuid {} names {:04x}",
        p.blocks,
        p.bytes,
        if p.dsm_uuid { "yes" } else { "no" },
        p.names
    );
    let _ = write!(l[1], "iwl: has");
    if p.names == 0 {
        let _ = write!(l[1], " none");
    }
    for (i, n) in PLATFORM_NAMES.iter().enumerate() {
        if p.names & (1 << i) != 0 {
            let _ = write!(l[1], " {}", core::str::from_utf8(&n[..]).unwrap_or("?"));
        }
    }
    l
}
