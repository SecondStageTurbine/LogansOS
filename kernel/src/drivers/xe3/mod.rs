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

/// Test only: set by the scenario before its re-run, so the controls can
/// target the boot run or the re-run.
#[cfg(feature = "neo-test-xe3-probe")]
static CONTROL_RERUN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Test only: arm the re-run controls.
#[cfg(feature = "neo-test-xe3-probe")]
pub fn arm_rerun_for_test() {
    CONTROL_RERUN.store(true, core::sync::atomic::Ordering::SeqCst);
}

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

/// The kernel's config-read backend for `probe_logic::read_header`.
struct Config(pci::Device);

impl probe_logic::ConfigRead for Config {
    fn read16(&mut self, off: u8) -> u16 {
        pci::config_read16(self.0, off)
    }
    fn read32(&mut self, off: u8) -> u32 {
        pci::config_read32(self.0, off)
    }
}

/// Report the found function: config reads only. Returns false when its
/// header isn't type 0, so nothing past the common header was interpreted.
fn report(dev: pci::Device) -> bool {
    let ptl = dev.vendor_id == probe_logic::VENDOR_INTEL && probe_logic::is_ptl(dev.device_id);
    step("begin", "header");
    let mut l = Line::new();
    let _ = write!(
        l,
        "xe: pci {:02x}:{:02x}.{} {:04x}:{:04x} rev={:#04x} class={:06x} ptl={}",
        dev.bus,
        dev.device,
        dev.function,
        dev.vendor_id,
        dev.device_id,
        dev.revision_id,
        dev.class_triplet(),
        u8::from(ptl)
    );
    say(l.as_str());
    // Every header read, in the order `read_header` defines (relay 752 item
    // 2): the type-0 fields (subsystem IDs, BARs) are read only for a type-0
    // header. The host KATs check that order on a stub.
    let header_type = dev.header_type;
    let h = probe_logic::read_header(&mut Config(dev), header_type);
    let command = h.command;
    let mut l = Line::new();
    let _ = write!(
        l,
        "xe: command={:#06x} decode={} bus_master={} status={:#06x}",
        command,
        if command & 0x2 != 0 { "on" } else { "off" },
        u8::from(command & 0x4 != 0),
        h.status
    );
    say(l.as_str());
    let Some(t0) = h.type0 else {
        let mut l = Line::new();
        let _ = write!(l, "xe: header_type={:#04x} type0=0", header_type);
        say(l.as_str());
        step("end", "header");
        return false;
    };
    let mut l = Line::new();
    let _ = write!(
        l,
        "xe: subsys={:04x}:{:04x}",
        t0.subsys_vendor, t0.subsys_id
    );
    say(l.as_str());
    // BAR0 (GTTMMADR) and BAR2 (the aperture): raw, and decoded only as the
    // spec defines. No extent.
    for (idx, lo, hi) in t0.bars {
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
    // The PM capability's whole extent is checked before PMCSR is read
    // (relay 745 item 2); the shared helper reads `cap + 4` unchecked.
    match pci::capability_offset(dev, probe_logic::CAP_PM) {
        None => {
            let _ = l.write_str("none state=unknown");
        }
        Some(cap) => match probe_logic::pm_csr_offset(cap) {
            Some(off) => {
                let p = pci::config_read16(dev, off);
                let _ = write!(l, "{:#06x} state={}", p, probe_logic::power_state(p));
            }
            None => {
                let _ = write!(l, "malformed cap={:#04x} state=unknown", cap);
            }
        },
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
    // its own scenario check. The first two act on the scenario's re-run
    // only (armed by the harness), the third on the boot run only.
    // Flips bus mastering, so the re-run changes COMMAND.
    #[cfg(feature = "neo-test-xe3-probe-control")]
    if CONTROL_RERUN.load(core::sync::atomic::Ordering::SeqCst) {
        pci::config_write32(dev, 0x04, u32::from(command ^ 0x4));
    }
    #[cfg(feature = "neo-test-xe3-probe-control-same")]
    if CONTROL_RERUN.load(core::sync::atomic::Ordering::SeqCst) {
        pci::config_write32(dev, 0x04, u32::from(command));
    }
    #[cfg(feature = "neo-test-xe3-probe-control-boot")]
    if !CONTROL_RERUN.load(core::sync::atomic::Ordering::SeqCst) {
        pci::config_write32(dev, 0x04, u32::from(command));
    }
    true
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
            let type0 = report(dev);
            let ptl =
                dev.vendor_id == probe_logic::VENDOR_INTEL && probe_logic::is_ptl(dev.device_id);
            let mut l = Line::new();
            let outcome = if type0 {
                probe_logic::outcome(true, ptl)
            } else {
                probe_logic::OUTCOME_UNSUPPORTED_HEADER
            };
            let _ = write!(l, "xe: done outcome={}", outcome);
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
