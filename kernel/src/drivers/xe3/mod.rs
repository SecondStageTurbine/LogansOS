// SPDX-License-Identifier: MPL-2.0
//! OT-128 G1: the Xe3 identify-only probe, for the Zenbook run. Feature
//! `xe3-probe`; off ⇒ not compiled. Binds nothing, loads nothing, and
//! touches no MMIO. `docs/NOTE-2026-12-07-ot128-g1-xe3-probe.md` (revision 2,
//! after relay 733) is the design and its failure table.
//!
//! **Exactly what it touches:** PCI configuration reads of the display
//! function at `00:02.0`, all spec-defined fields: the header (IDs, COMMAND,
//! STATUS, revision, class, header type, BAR0-BAR3 raw, subsystem) and the
//! capability list, walked with the bounded `find_capability`, for the PM
//! (PMCSR), MSI, PCI Express and MSI-X capabilities. No configuration write
//! (no BAR sizing, no COMMAND change), no BAR mapping, no MMIO read.
//!
//! Every step is bracketed by `xe: begin step=…` / `xe: end step=…`, and the
//! probe ends with one `xe: done outcome=…` line. The lines are kept and
//! printed again above the touchpad check ([`evidence_summary`]).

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

fn say(line: &str) {
    serial_println!("{}", line);
    LINES.lock().push(String::from(line));
}

fn step(edge: &str, name: &str) {
    let mut l = Line::new();
    let _ = write!(l, "xe: {} step={}", edge, name);
    say(l.as_str());
}

/// Is `d` the function to report? The Intel display function at `00:02.0`;
/// the QEMU scenario also accepts its stand-in there.
fn is_target(d: &pci::Device) -> bool {
    let (b, dv, f) = probe_logic::SLOT;
    let vendor_ok = d.vendor_id == probe_logic::VENDOR_INTEL
        || cfg!(feature = "neo-test-xe3-probe") && d.vendor_id == 0x1234;
    d.bdf() == (b, dv, f) && vendor_ok && d.class_code == probe_logic::CLASS_DISPLAY
}

/// Report the found function: config reads only.
fn report(dev: pci::Device) {
    let ptl = dev.vendor_id == probe_logic::VENDOR_INTEL && probe_logic::is_ptl(dev.device_id);
    step("begin", "header");
    let command = pci::config_read16(dev, 0x04);
    let status = pci::config_read16(dev, 0x06);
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
        u8::from(ptl)
    );
    say(l.as_str());
    let mut l = Line::new();
    let _ = write!(
        l,
        "xe: command={:#06x} decode={} bus_master={} status={:#06x}",
        command,
        if command & 0x2 != 0 { "on" } else { "off" },
        u8::from(command & 0x4 != 0),
        status
    );
    say(l.as_str());
    // BAR0 (GTTMMADR) and BAR2 (the aperture), each with its upper dword when
    // 64-bit: raw, and decoded only as the spec defines. No extent.
    for (idx, off) in [(0u8, 0x10u8), (2, 0x18)] {
        let lo = pci::config_read32(dev, off);
        let hi = if probe_logic::bar(lo, 0).is64 {
            pci::config_read32(dev, off + 4)
        } else {
            0
        };
        let b = probe_logic::bar(lo, hi);
        let mut l = Line::new();
        let _ = write!(
            l,
            "xe: bar{} raw_lo={:#010x} raw_hi={:#010x} io={} 64bit={} prefetch={} base={:#x} extent=unknown",
            idx,
            lo,
            hi,
            u8::from(b.is_io),
            u8::from(b.is64),
            u8::from(b.prefetch),
            b.base
        );
        say(l.as_str());
    }
    step("end", "header");

    step("begin", "capabilities");
    let mut l = Line::new();
    let _ = l.write_str("xe: pm=");
    match pci::power_management_csr(dev) {
        Some(p) => {
            let _ = write!(l, "{:#06x} state={}", p, probe_logic::power_state(p));
        }
        None => {
            let _ = l.write_str("none state=unknown");
        }
    }
    let _ = write!(
        l,
        " msi={} pcie={} msix={}",
        u8::from(pci::has_capability(dev, probe_logic::CAP_MSI)),
        u8::from(pci::has_capability(dev, probe_logic::CAP_PCIE)),
        u8::from(pci::has_capability(dev, probe_logic::CAP_MSIX))
    );
    say(l.as_str());
    step("end", "capabilities");

    // Test-only controls: writes the probe must never make, each caught by
    // its own scenario check.
    // Flips bus mastering, so every run changes COMMAND (the boot run's flip
    // is still in place when the scenario's run reads `before`).
    #[cfg(feature = "neo-test-xe3-probe-control")]
    pci::config_write32(dev, 0x04, u32::from(command ^ 0x4));
    #[cfg(feature = "neo-test-xe3-probe-control-same")]
    pci::config_write32(dev, 0x04, u32::from(command));
}

/// The boot probe. Runs once; prints and keeps its lines.
pub fn identity_probe() {
    LINES.lock().clear();
    #[cfg(feature = "neo-test-xe3-probe")]
    pci::xe3_probe_window(true);
    step("begin", "discovery");
    let devs = pci::enumerate_all();
    let target = devs.iter().copied().find(is_target);
    step("end", "discovery");
    match target {
        Some(dev) => {
            report(dev);
            let ptl =
                dev.vendor_id == probe_logic::VENDOR_INTEL && probe_logic::is_ptl(dev.device_id);
            let mut l = Line::new();
            let _ = write!(l, "xe: done outcome={}", probe_logic::outcome(true, ptl));
            say(l.as_str());
        }
        None => {
            say("xe: absent_or_unreadable slot=00:02.0");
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
            say("xe: done outcome=absent");
        }
    }
    #[cfg(feature = "neo-test-xe3-probe")]
    pci::xe3_probe_window(false);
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

/// Test hook: the kept lines.
#[cfg(feature = "neo-test-xe3-probe")]
pub fn kept_lines() -> Vec<String> {
    LINES.lock().clone()
}
