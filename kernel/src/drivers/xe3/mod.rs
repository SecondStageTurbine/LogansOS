// SPDX-License-Identifier: MPL-2.0
//! OT-128 G1: the Xe3 identify-only probe, for the Zenbook run. Feature
//! `xe3-probe`; off ⇒ not compiled. Binds nothing, loads nothing.
//! `docs/NOTE-2026-12-07-ot128-g1-xe3-probe.md` is the plan and its failure
//! table.
//!
//! **Exactly what it touches** (and nothing else):
//! - PCI config space of the display function at `00:02.0`, reads only:
//!   COMMAND, BAR0 and BAR2 (with their upper halves), subsystem, and the
//!   power-management capability's PMCSR (the capability walk reads only).
//!   No BAR sizing; COMMAND is never written (the device is scanning out the
//!   console).
//! - Six 32-bit MMIO reads through BAR0, at [`probe_logic::READS`]'s
//!   offsets, all inside the 16 MiB root tile, and only on a Panther Lake ID
//!   with memory decode on, in D0. No MMIO write: no forcewake request, no
//!   GGTT, no reset.
//!
//! Bus mastering is never set. The lines start `xe:`; `main` prints them
//! again above the touchpad check for the photo ([`evidence_summary`]).

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;
use spin::Mutex;

use crate::drivers::pci;
use crate::serial_println;

#[path = "probe_logic.rs"]
pub mod probe_logic;
use probe_logic::Line;

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The offsets the last [`read_registers`] call read, for the scenario.
#[cfg(feature = "neo-test-xe3-probe")]
static READ_LOG: Mutex<Vec<u32>> = Mutex::new(Vec::new());

const COMMAND: u8 = 0x04;

fn say(line: &str) {
    serial_println!("{}", line);
    LINES.lock().push(String::from(line));
}

/// Why a read can't be made: the page can't be mapped, or it already lies
/// under a huge-page kernel mapping (failure F12: mapping it would panic, and
/// that mapping may be cacheable).
enum ReadSkip {
    MapFailed,
    HugeMapped,
}

/// The six reads, in [`probe_logic::READS`] order, from one uncached page
/// mapping each. A `begin` line goes out before each read (failure F10).
/// Every page is checked for an existing huge mapping before anything is
/// mapped or read.
fn read_registers(dev: pci::Device) -> Result<[u32; 6], ReadSkip> {
    #[cfg(feature = "neo-test-xe3-probe")]
    READ_LOG.lock().clear();
    let base = match pci::bar(dev, 0) {
        Some(pci::PciBar::Memory32 { base, .. } | pci::PciBar::Memory64 { base, .. }) => base,
        _ => return Err(ReadSkip::MapFailed),
    };
    for &(_, off) in probe_logic::READS.iter() {
        let page = base
            .checked_add(u64::from(off & !0xfff))
            .ok_or(ReadSkip::MapFailed)?;
        if crate::mm::hhdm_huge_mapped(x86_64::PhysAddr::new(page)) {
            return Err(ReadSkip::HugeMapped);
        }
    }
    let mut raw = [0u32; 6];
    for (slot, &(name, off)) in raw.iter_mut().zip(probe_logic::READS.iter()) {
        debug_assert!(off < probe_logic::ROOT_TILE_BYTES && off % 4 == 0);
        let mut l = Line::new();
        let _ = write!(l, "xe: begin step={} off={:#08x}", name, off);
        say(l.as_str());
        crate::log::flush();
        let page = off & !0xfff;
        let v = pci::map_bar_region(dev, 0, page, 0x1000).ok_or(ReadSkip::MapFailed)?;
        // SAFETY: `map_bar_region` mapped the uncached page at BAR0 + `page`;
        // the offset within it is 4-byte aligned, inside the root tile, and
        // these registers have no read side effects (`xe` reads them before
        // any GT setup).
        *slot =
            unsafe { core::ptr::read_volatile((v.as_u64() + (off - page) as u64) as *const u32) };
        #[cfg(feature = "neo-test-xe3-probe")]
        READ_LOG.lock().push(off);
        let mut l = Line::new();
        let _ = write!(
            l,
            "xe: mmio off={:#08x} val={:#010x} allones={}",
            off,
            *slot,
            u8::from(*slot == u32::MAX)
        );
        say(l.as_str());
    }
    Ok(raw)
}

/// Report one display function: config reads, then the MMIO reads unless a
/// config fact rules them out. `known_part` is whether its ID is Panther
/// Lake's (the scenario forces it for a stand-in device).
fn report(dev: pci::Device, known_part: bool) {
    let command = pci::config_read16(dev, COMMAND);
    #[cfg(feature = "neo-test-xe3-probe-control")]
    pci::config_write32(dev, COMMAND, u32::from(command | 0x4));
    let pmcsr = pci::power_management_csr(dev);
    let mut l = Line::new();
    let _ = write!(
        l,
        "xe: pci {:02x}:{:02x}.{} {:04x}:{:04x} rev={:#04x} class={:06x} subsys={:04x}:{:04x} ptl={}",
        dev.bus,
        dev.device,
        dev.function,
        dev.vendor_id,
        dev.device_id,
        dev.revision_id,
        dev.class_triplet(),
        pci::config_read16(dev, 0x2C),
        pci::config_read16(dev, 0x2E),
        u8::from(known_part)
    );
    say(l.as_str());
    let mut l = Line::new();
    let _ = write!(
        l,
        "xe: command={:#06x} decode={} bus_master={} pmcsr=",
        command,
        if command & 0x2 != 0 { "on" } else { "off" },
        u8::from(command & 0x4 != 0)
    );
    match pmcsr {
        Some(p) => {
            let _ = write!(l, "{:#06x} state={}", p, probe_logic::power_state(p));
        }
        None => {
            let _ = l.write_str("none state=unknown");
        }
    }
    say(l.as_str());
    let mut bar0_is_mem = false;
    for (idx, off) in [(0u8, 0x10u8), (2, 0x18)] {
        let lo = pci::config_read32(dev, off);
        let is_mem = lo & 1 == 0;
        let is64 = is_mem && (lo >> 1) & 3 == 2;
        let hi = if is64 {
            pci::config_read32(dev, off + 4)
        } else {
            0
        };
        if idx == 0 {
            bar0_is_mem = is_mem && lo & !0xf != 0;
        }
        let mut l = Line::new();
        let _ = write!(
            l,
            "xe: bar{} raw_lo={:#010x} raw_hi={:#010x} mem={} 64bit={} prefetch={} base={:#x}",
            idx,
            lo,
            hi,
            u8::from(is_mem),
            u8::from(is64),
            u8::from(lo & 0x8 != 0),
            ((hi as u64) << 32) | (lo & !0xf) as u64
        );
        say(l.as_str());
    }
    match probe_logic::mmio_skip(known_part, command, pmcsr, bar0_is_mem) {
        Some(why) => {
            let mut l = Line::new();
            let _ = write!(l, "xe: mmio skipped reason={}", why);
            say(l.as_str());
        }
        None => match read_registers(dev) {
            Ok(raw) => probe_logic::decoded_lines(&raw, say),
            Err(ReadSkip::MapFailed) => say("xe: mmio skipped reason=map_failed"),
            Err(ReadSkip::HugeMapped) => say("xe: mmio skipped reason=hhdm_huge_page"),
        },
    }
}

/// The boot probe. Runs once; prints and keeps its lines.
pub fn identity_probe() {
    LINES.lock().clear();
    let devs = pci::enumerate_all();
    let (b, d, f) = probe_logic::SLOT;
    let at_slot = devs.iter().copied().find(|x| {
        x.bdf() == (b, d, f)
            && x.vendor_id == probe_logic::VENDOR_INTEL
            && x.class_code == probe_logic::CLASS_DISPLAY
    });
    match at_slot {
        Some(dev) => report(dev, probe_logic::is_ptl(dev.device_id)),
        None => {
            say("xe: absent slot=00:02.0");
            for x in devs
                .iter()
                .filter(|x| x.class_code == probe_logic::CLASS_DISPLAY)
                .take(4)
            {
                let mut l = Line::new();
                let _ = write!(
                    l,
                    "xe: display-class {:02x}:{:02x}.{} {:04x}:{:04x} cls={:06x}",
                    x.bus,
                    x.device,
                    x.function,
                    x.vendor_id,
                    x.device_id,
                    x.class_triplet()
                );
                say(l.as_str());
            }
        }
    }
    say("xe: done");
    crate::log::flush();
}

/// Header of the re-printed block.
pub const SUMMARY_HEADER: &str = "xe-summary: ---- Xe3 identity ----";

/// Print the kept lines again under [`SUMMARY_HEADER`]; returns how many.
pub fn evidence_summary() -> usize {
    let lines = LINES.lock();
    serial_println!("{}", SUMMARY_HEADER);
    if lines.is_empty() {
        serial_println!("xe: (probe did not run)");
    }
    for l in lines.iter() {
        serial_println!("{}", l);
    }
    crate::log::flush();
    lines.len()
}

/// Test hook: run the found-device path on `dev` as though it were a Panther
/// Lake part (the stand-in device of the QEMU scenario), and return the kept
/// lines and the offsets read.
#[cfg(feature = "neo-test-xe3-probe")]
pub fn report_stand_in_for_test(dev: pci::Device) -> (Vec<String>, Vec<u32>) {
    LINES.lock().clear();
    report(dev, true);
    (LINES.lock().clone(), READ_LOG.lock().clone())
}

/// Test hook: the kept lines.
#[cfg(feature = "neo-test-xe3-probe")]
pub fn kept_lines() -> Vec<String> {
    LINES.lock().clone()
}
