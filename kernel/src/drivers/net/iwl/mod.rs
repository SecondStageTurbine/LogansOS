// SPDX-License-Identifier: MPL-2.0
//! OT-131 item 1: the BE211 (Intel Wi-Fi 7, 8086:E340) identity probe, for
//! the first Zenbook run. Feature `iwl-be211-probe`; off ⇒ not compiled.
//! No driver binds; nothing is loaded into the device.
//!
//! **Exactly what it touches** (and nothing else):
//! - PCI config space of the function, reads: vendor/device and class (the
//!   bus scan), COMMAND (0x04), BAR0 (0x10, and 0x14 when BAR0 is 64-bit),
//!   subsystem vendor/id (0x2C/0x2E), and the power-management capability's
//!   PMCSR (the capability list walk is reads only).
//! - PCI COMMAND, at most two writes, and only when firmware left memory
//!   decode off: set MEMORY (bit 1) before the CSR reads, then write the
//!   original value back. Each is a dword write of COMMAND with a zero STATUS
//!   half, so STATUS's write-one-to-clear error bits are never cleared. I/O decode and BUS MASTER are never set: the
//!   device can start no DMA because of this probe.
//! - Four 32-bit MMIO reads through BAR0: `CSR_HW_IF_CONFIG` (0x000),
//!   `CSR_GP_CNTRL` (0x024), `CSR_HW_REV` (0x028), `CSR_HW_RF_ID` (0x09c).
//!   No MMIO write: no NIC-access request, no wake, no reset, no PRPH read
//!   (the CRF/CNVI ids need those and wait for a later rung).
//! - The ACPI DSDT and SSDTs, read as bytes from memory and searched for the
//!   Wi-Fi platform objects' names; no AML is evaluated.
//!
//! The lines it prints start `iwl:` and are kept for [`evidence_summary`],
//! which `main` re-prints just above the touchpad check so they are on the
//! screen for the photo. The failure-mode and discriminator section is in
//! `docs/NOTE-2026-12-05-be211-groundwork.md` §1.

extern crate alloc;

use crate::sync::spin::Mutex;
use alloc::string::String;
use alloc::vec::Vec;

use crate::drivers::pci;
use crate::serial_println;

#[path = "probe_logic.rs"]
mod probe_logic;
pub use probe_logic::Verdict;
use probe_logic::{Csrs, Raw, csr};

/// What the boot probe found.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ProbeStatus {
    NotRun,
    /// No 8086:E340 on the bus.
    Absent,
    /// Found; the verdict on its identity.
    Found(Verdict),
}

static STATUS: Mutex<ProbeStatus> = Mutex::new(ProbeStatus::NotRun);
static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

const COMMAND: u8 = 0x04;
const CMD_MEMORY: u16 = 1 << 1;

fn say(line: &str) {
    serial_println!("{}", line);
    LINES.lock().push(String::from(line));
}

/// Write PCI COMMAND as a whole dword whose STATUS half is zero
/// ([`probe_logic::command_dword`]), so no write-one-to-clear STATUS bit is
/// cleared. `pci::config_write16` read-modify-writes the dword and would
/// replay STATUS (relay 511 finding 1).
pub fn write_command(dev: pci::Device, command: u16) {
    pci::config_write32(dev, COMMAND, probe_logic::command_dword(command));
}

/// Read the four identity CSRs through memory BAR `bar` of `dev`, with
/// memory decode on for the reads only. Returns the words and whether this
/// call had to set the decode bit. `None` if the BAR cannot be mapped.
///
/// PCI COMMAND is restored to exactly the value it was read as, whatever
/// the reads returned. (The gate's control build skips the restore, and the
/// scenario must then fail.)
pub fn read_csrs(dev: pci::Device, bar: u8) -> Option<(Csrs, bool)> {
    let cmd = pci::config_read16(dev, COMMAND);
    let set = cmd & CMD_MEMORY == 0;
    if set {
        write_command(dev, cmd | CMD_MEMORY);
    }
    let csrs = pci::map_bar_region(dev, bar, 0, 0x1000).map(|v| {
        let base = v.as_u64();
        // SAFETY: `map_bar_region` mapped one uncached page at the BAR's
        // base; every offset read is below 0x100 and 4-byte aligned, and
        // these registers have no read side effects.
        let rd = |off: u32| unsafe { core::ptr::read_volatile((base + off as u64) as *const u32) };
        Csrs {
            hw_if_config: rd(csr::HW_IF_CONFIG),
            gp_cntrl: rd(csr::GP_CNTRL),
            hw_rev: rd(csr::HW_REV),
            rf_id: rd(csr::HW_RF_ID),
        }
    });
    if set && !cfg!(feature = "neo-test-iwl-be211-absent-control") {
        write_command(dev, cmd);
    }
    csrs.map(|c| (c, set))
}

/// The boot probe. Runs once; prints and keeps its lines.
pub fn identity_probe(rsdp_phys: u64) {
    LINES.lock().clear();
    let devs = pci::enumerate_all();
    let found = devs.iter().copied().find(|d| {
        d.vendor_id == probe_logic::VENDOR_INTEL && d.device_id == probe_logic::DEVICE_BE211
    });
    let status = match found {
        None => {
            say("iwl: pci 8086:e340 absent");
            // If the radio enumerates under another id, its function is here.
            for d in devs
                .iter()
                .filter(|d| d.vendor_id == probe_logic::VENDOR_INTEL && d.class_code == 0x02)
                .take(4)
            {
                let mut l = probe_logic::Line::new();
                let _ = core::fmt::Write::write_fmt(
                    &mut l,
                    format_args!(
                        "iwl: intel net-class {:02x}:{:02x}.{} 8086:{:04x} cls {:06x}",
                        d.bus,
                        d.device,
                        d.function,
                        d.device_id,
                        d.class_triplet()
                    ),
                );
                say(l.as_str());
            }
            ProbeStatus::Absent
        }
        Some(dev) => {
            let bar0_lo = pci::config_read32(dev, 0x10);
            let is64 = bar0_lo & 1 == 0 && (bar0_lo >> 1) & 3 == 2;
            let bar0_hi = if is64 {
                pci::config_read32(dev, 0x14)
            } else {
                0
            };
            let mut raw = Raw {
                bdf: dev.bdf(),
                vendor: dev.vendor_id,
                device: dev.device_id,
                subsys_vendor: pci::config_read16(dev, 0x2C),
                subsys: pci::config_read16(dev, 0x2E),
                revision: dev.revision_id,
                class: dev.class_triplet(),
                command: pci::config_read16(dev, COMMAND),
                bar0_lo,
                bar0_hi,
                pmcsr: pci::power_management_csr(dev),
                csrs: None,
            };
            let mut mem_set = false;
            let verdict = match probe_logic::bar0_base(bar0_lo, bar0_hi) {
                Err(v) => v,
                Ok(_) => match read_csrs(dev, 0) {
                    Some((c, set)) => {
                        raw.csrs = Some(c);
                        mem_set = set;
                        probe_logic::verdict(&c)
                    }
                    None => Verdict::Bar0NotMem,
                },
            };
            for l in probe_logic::lines(&raw, mem_set).iter() {
                say(l.as_str());
            }
            ProbeStatus::Found(verdict)
        }
    };
    // Unreadable tables get their own line, never the "no Wi-Fi objects" one
    // (relay 512 item 3: the two mean different next steps).
    match crate::acpi::definition_blocks(rsdp_phys) {
        Some(b) => {
            let presence = probe_logic::platform_presence(b.iter().copied());
            for l in probe_logic::platform_lines(&presence).iter() {
                say(l.as_str());
            }
        }
        None => say(probe_logic::ACPI_UNREADABLE_LINE),
    }
    *STATUS.lock() = status;
    crate::log::flush();
}

pub fn status() -> ProbeStatus {
    *STATUS.lock()
}

/// Header of the re-printed block.
pub const SUMMARY_HEADER: &str = "iwl-summary: ---- BE211 identity ----";

/// Print the kept lines again under [`SUMMARY_HEADER`]; returns how many.
pub fn evidence_summary() -> usize {
    let lines = LINES.lock();
    serial_println!("{}", SUMMARY_HEADER);
    if lines.is_empty() {
        serial_println!("iwl: (probe did not run)");
    }
    for l in lines.iter() {
        serial_println!("{}", l);
    }
    crate::log::flush();
    lines.len()
}

/// Test hook: the kept lines.
#[cfg(feature = "neo-test-iwl-be211-absent")]
pub fn kept_lines() -> Vec<String> {
    LINES.lock().clone()
}
