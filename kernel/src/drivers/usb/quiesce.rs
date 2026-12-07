// SPDX-License-Identifier: MPL-2.0
//! Quiesce every USB host controller before VT-d turns on (OT-132,
//! `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md` §2 step 3, §4.1).
//!
//! The Linux early-handoff principle (`drivers/usb/host/pci-quirks.c`, read
//! for the principle only): every USB controller is handed off from
//! firmware, its SMIs disabled, halted and its bus mastering cleared before
//! the IOMMU is enabled, so none needs firmware's DMA, and none needs the
//! identity domain for it.
//!
//! - **xHCI** (prog-if 0x30): Q1-Q5 here.
//! - **EHCI** (0x20): Seat K's OT-123 E11 path already clears its bus
//!   mastering (and its companions') before VT-d and brings it up behind
//!   the fence afterwards; it is not quiesced twice.
//! - **USB4** (0x40) and anything else: skipped, with a line.
//!
//! A step that fails still runs Q5 (config space only). The outcome of
//! every controller is kept for the xHCI bind (only a quiesced controller
//! is bound) and for the census.
//!
//! I-14: process context at boot, before any DMA driver starts; no lock is
//! held across the waits; no governance lock.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use spin::Mutex;
use x86_64::VirtAddr;

use super::quiesce_logic::{self as logic, Handoff, Kind, Outcome, Step};
use super::xhci_silicon_logic as xlogic;
use crate::drivers::pci::{self, Device};

/// A function's bus, device and function numbers.
pub type Bdf = (u8, u8, u8);

/// What the quiesce left each USB host controller as.
static OUTCOMES: Mutex<Vec<(Bdf, Outcome)>> = Mutex::new(Vec::new());
static DONE: AtomicBool = AtomicBool::new(false);

const CLASS_SERIAL_BUS: u8 = 0x0C;
const SUBCLASS_USB: u8 = 0x03;
/// xHCI operational registers: USBCMD, USBSTS (xHCI 1.2 §5.4).
const OP_USBCMD: u64 = 0x00;
const OP_USBSTS: u64 = 0x04;
const USBCMD_RS: u32 = 1 << 0;
const USBCMD_INTE: u32 = 1 << 2;
const USBSTS_HCH: u32 = 1 << 0;
/// The xHCI BAR window mapped for the capability walk.
const XHCI_BAR_WINDOW: u64 = 0x10000;

/// The outcome recorded for `bdf`, if it is a USB host controller.
pub fn outcome(bdf: Bdf) -> Option<Outcome> {
    OUTCOMES
        .lock()
        .iter()
        .find(|(b, _)| *b == bdf)
        .map(|(_, o)| *o)
}

/// Every recorded outcome, for the census.
pub fn outcomes() -> Vec<(Bdf, Outcome)> {
    OUTCOMES.lock().clone()
}

fn mmio_read32(base: VirtAddr, offset: u64) -> u32 {
    // SAFETY: `base` maps the controller's BAR window; offsets are within it.
    unsafe { core::ptr::read_volatile((base.as_u64() + offset) as *const u32) }
}

fn mmio_write32(base: VirtAddr, offset: u64, value: u32) {
    // SAFETY: as for `mmio_read32`.
    unsafe { core::ptr::write_volatile((base.as_u64() + offset) as *mut u32, value) }
}

/// Wait at least `ms` milliseconds for `done` (any TSC up to 10 GHz).
fn wait_ms(ms: u64, mut done: impl FnMut() -> bool) -> bool {
    // SAFETY: RDTSC has no side effects.
    let start = unsafe { core::arch::x86_64::_rdtsc() };
    let budget = xlogic::tsc_cycles_for_ms(ms);
    loop {
        if done() {
            return true;
        }
        if unsafe { core::arch::x86_64::_rdtsc() }.wrapping_sub(start) >= budget {
            return false;
        }
        core::hint::spin_loop();
    }
}

/// Quiesce every USB host controller on the bus. Once, before
/// `iommu::init`.
pub fn quiesce_all() {
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    // OT-132 gate seam (vtd_quiesce_fail_*): the second xHCI (device 5) has
    // bus mastering on, and its halt (Q4) or its BAR (Q1) fails.
    #[cfg(any(
        feature = "neo-test-vtd-quiesce-fail-bme",
        feature = "neo-test-vtd-quiesce-fail-bar"
    ))]
    {
        INJECT_DEVICE.store(5, Ordering::Release);
        INJECT_STEP.store(
            if cfg!(feature = "neo-test-vtd-quiesce-fail-bar") {
                1
            } else {
                4
            },
            Ordering::Release,
        );
        if let Some(d) = pci::enumerate_all().into_iter().find(|d| d.device == 5) {
            pci::write_command_dword(
                d,
                pci::command(d) | logic::CMD_MEMORY | logic::CMD_BUS_MASTER,
            );
        }
    }
    for dev in pci::enumerate_all() {
        if dev.class_code != CLASS_SERIAL_BUS || dev.subclass != SUBCLASS_USB {
            continue;
        }
        let bdf = (dev.bus, dev.device, dev.function);
        match logic::kind(dev.prog_if) {
            Kind::Xhci => {
                let o = quiesce_xhci(dev);
                print(bdf, o);
                OUTCOMES.lock().push((bdf, o));
            }
            Kind::Ehci => {
                crate::serial_println!(
                    "[ kernel ] quiesce: ehci {:02x}:{:02x}.{} by OT-123 E11 (bus mastering first), below",
                    bdf.0,
                    bdf.1,
                    bdf.2
                );
            }
            Kind::Usb4 => {
                crate::serial_println!(
                    "[ kernel ] quiesce: skip 0x40 usb4 {:02x}:{:02x}.{}",
                    bdf.0,
                    bdf.1,
                    bdf.2
                );
            }
            Kind::Other(p) => {
                crate::serial_println!(
                    "[ kernel ] quiesce: skip {:#04x} {:02x}:{:02x}.{}",
                    p,
                    bdf.0,
                    bdf.1,
                    bdf.2
                );
            }
        }
    }
    // Relay 706 F6: EHCI's E11 quiesce runs here, before VT-d, not from
    // `usb::init` after it. Gate seam (usb_ehci_vtd_five): firmware left
    // bus mastering on every EHCI.
    #[cfg(feature = "neo-test-usb-ehci-vtd-five")]
    for d in pci::enumerate_all() {
        if d.class_code == CLASS_SERIAL_BUS && d.subclass == SUBCLASS_USB && d.prog_if == 0x20 {
            pci::write_command_dword(
                d,
                pci::command(d) | logic::CMD_MEMORY | logic::CMD_BUS_MASTER,
            );
        }
    }
    #[cfg(feature = "usb-ehci")]
    super::ehci::defer_early();
    let partial: Vec<_> = OUTCOMES
        .lock()
        .iter()
        .filter(|(_, o)| !o.quiesced())
        .copied()
        .collect();
    for ((b, d, f), o) in partial {
        crate::serial_println!(
            "[ kernel ] isolation: partial ({:02x}:{:02x}.{} {})",
            b,
            d,
            f,
            match o {
                Outcome::Uncontained => "UNCONTAINED",
                _ => "quiesce-failed",
            }
        );
    }
}

fn print(bdf: Bdf, o: Outcome) {
    let (b, d, f) = bdf;
    match o {
        Outcome::Quiesced(h) => {
            crate::serial_println!(
                "[ kernel ] quiesce: xhci {:02x}:{:02x}.{} quiesced handoff={}",
                b,
                d,
                f,
                h.name()
            );
        }
        Outcome::Failed(step) => {
            crate::serial_println!(
                "[ kernel ] quiesce: xhci {:02x}:{:02x}.{} quiesce-failed:{}",
                b,
                d,
                f,
                step.name()
            );
        }
        Outcome::Uncontained => {
            crate::serial_println!(
                "[ kernel ] quiesce: xhci {:02x}:{:02x}.{} UNCONTAINED (bus mastering won't clear)",
                b,
                d,
                f
            );
        }
    }
}

/// Test seam (OT-132 `vtd_quiesce_fail_bme`): fail Q1 (1) or Q4 (4) on the
/// next xHCI quiesced whose function is `INJECT_DEVICE`. Zero disarms.
#[cfg(feature = "neo-test")]
pub static INJECT_STEP: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
#[cfg(feature = "neo-test")]
pub static INJECT_DEVICE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0xff);

#[cfg(feature = "neo-test")]
fn injected(dev: Device, step: u8) -> bool {
    INJECT_STEP.load(Ordering::Acquire) == step
        && INJECT_DEVICE.load(Ordering::Acquire) == dev.device
}

/// Q1-Q4 on one xHCI; Q5 whatever happened.
fn quiesce_xhci(dev: Device) -> Outcome {
    let mut handoff = Handoff::NoLegacyCap;
    let failure = q1_to_q4(dev, &mut handoff).err();
    // Q5: bus mastering off, INTx off, MSI and MSI-X off; read back.
    let before = pci::command(dev);
    if before != 0xffff {
        pci::write_command_dword(dev, logic::q5_command(before));
    }
    let (msi_off, msix_off) = pci::msi_and_msix_off(dev);
    let after = pci::command(dev);
    logic::outcome(failure, handoff, after, msi_off, msix_off)
}

fn q1_to_q4(dev: Device, handoff: &mut Handoff) -> Result<(), Step> {
    // Q1: memory decode on, bus mastering left as found, the BAR mapped.
    #[cfg(feature = "neo-test")]
    if injected(dev, 1) {
        return Err(Step::Bar);
    }
    let command = pci::command(dev);
    if command == 0xffff {
        return Err(Step::Bar);
    }
    pci::write_command_dword(dev, command | logic::CMD_MEMORY);
    let base = pci::map_bar_region(dev, 0, 0, XHCI_BAR_WINDOW as u32).ok_or(Step::Bar)?;
    let caplength = (mmio_read32(base, 0) & 0xFF) as u64;
    let hcc1 = mmio_read32(base, 0x10);
    if caplength == 0 || mmio_read32(base, 0) == u32::MAX {
        return Err(Step::Bar);
    }

    // Q2 and Q3: the legacy-support capability, if there is one.
    let caps = xlogic::walk_ext_caps(&mut |o| mmio_read32(base, o), hcc1, XHCI_BAR_WINDOW);
    if let Some(stop) = caps.stop {
        crate::serial_println!(
            "[ kernel ] quiesce: xhci capability walk stopped early: {:?}",
            stop
        );
    }
    if let Some(ecp) = logic::legacy_evidence(caps.stop.is_none(), caps.legacy)? {
        if logic::unreadable(mmio_read32(base, ecp)) {
            return Err(Step::Handoff);
        }
        let released =
            |v: u32| logic::handoff_released(v, xlogic::LEGSUP_BIOS_OWNED, xlogic::LEGSUP_OS_OWNED);
        mmio_write32(base, ecp, xlogic::legsup_request(mmio_read32(base, ecp)));
        *handoff = if wait_ms(500, || released(mmio_read32(base, ecp))) {
            Handoff::OsOwned
        } else {
            mmio_write32(base, ecp, xlogic::legsup_force(mmio_read32(base, ecp)));
            if !released(mmio_read32(base, ecp)) {
                return Err(Step::Handoff);
            }
            Handoff::Forced
        };
        let ctl = mmio_read32(base, ecp + 4);
        mmio_write32(base, ecp + 4, xlogic::legctl_disable_smis(ctl));
        if mmio_read32(base, ecp + 4) & xlogic::LEGCTL_SMI_ENABLES != 0 {
            return Err(Step::Smi);
        }
    }

    // Q4: halted, interrupts off, within 50 ms (the specification gives 16).
    #[cfg(feature = "neo-test")]
    if injected(dev, 4) {
        return Err(Step::Halt);
    }
    let op = base + caplength;
    let cmd = mmio_read32(op, OP_USBCMD);
    mmio_write32(op, OP_USBCMD, cmd & !(USBCMD_RS | USBCMD_INTE));
    if !wait_ms(50, || {
        logic::halted(mmio_read32(op, OP_USBSTS)) == Some(true)
    }) {
        return Err(Step::Halt);
    }
    Ok(())
}
