// SPDX-License-Identifier: MPL-2.0
//! The machine's device-isolation state, read once at boot (feature
//! `dma-isolation`; the decision is `dma_isolation_logic::decide`).
//!
//! `init` reads which IOMMU tables the firmware published, decides, logs one
//! `dma:` line, and on a machine with no IOMMU prints the notice once. Drivers
//! and Settings read [`state`] and [`notice_raised`]; nobody decides again.
//!
//! Off (the kill-switch): nothing here is built, nothing is read or printed,
//! and no driver's behaviour depends on it.
//!
//! I-14: no lock (two atomics, written once before any driver starts), no
//! ISR path, no DMA.

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use super::dma_isolation_logic::{self as logic, Isolation};

static STATE: AtomicU8 = AtomicU8::new(0);
static NOTICE_RAISED: AtomicBool = AtomicBool::new(false);
static NOTICE_ON_CONSOLE: AtomicBool = AtomicBool::new(false);
static DONE: AtomicBool = AtomicBool::new(false);

/// Read the firmware tables and decide. Called once, from `kernel_main`,
/// before any DMA-capable driver starts; a second call does nothing.
pub fn init(rsdp_phys: u64) {
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let tables = crate::acpi::iommu_tables(rsdp_phys);
    // An IOMMU can also show itself as a PCI function (AMD-Vi: class 08h,
    // subclass 06h); one present keeps the machine out of `no-iommu`.
    let iommu_pci = crate::drivers::pci::enumerate_all().into_iter().find(|d| {
        d.class_code == logic::PCI_CLASS_SYSTEM && d.subclass == logic::PCI_SUBCLASS_IOMMU
    });
    let state = logic::decide(tables, iommu_pci.is_some(), cfg!(feature = "vtd"));
    STATE.store(state.code(), Ordering::Release);
    if let Some(d) = iommu_pci {
        crate::serial_println!(
            "[ kernel ] dma: iommu pci function {:02x}:{:02x}.{} {:04x}:{:04x}",
            d.bus,
            d.device,
            d.function,
            d.vendor_id,
            d.device_id
        );
    }
    if let Some(t) = tables {
        crate::serial_println!(
            "[ kernel ] dma: isolation={} dmar={} ivrs={} iommu_pci={} vtd_built={}",
            state.name(),
            t.dmar,
            t.ivrs,
            iommu_pci.is_some(),
            cfg!(feature = "vtd")
        );
    } else {
        crate::serial_println!(
            "[ kernel ] dma: isolation={} (ACPI root, FADT or a child table unreadable or damaged)",
            state.name()
        );
    }
    if state.needs_notice() {
        NOTICE_RAISED.store(true, Ordering::Release);
        // The notice goes everywhere the boot log goes: the serial port, the
        // log sink and, in every build that has one, the progress console on
        // the screen (`serial_println!` fans out to it). The product image
        // and the Lenovo run image build it (`fb-progress-console`) and
        // start it before this point; a build without it has no progress
        // console to reach (review 488).
        #[cfg(feature = "fb-progress-console")]
        NOTICE_ON_CONSOLE.store(crate::drivers::fb::progress::is_active(), Ordering::Release);
        crate::serial_println!("[ kernel ] NOTICE: {}", logic::NOTICE);
    }
}

/// The machine's isolation state (`Unknown` before `init`).
pub fn state() -> Isolation {
    Isolation::from_code(STATE.load(Ordering::Acquire))
}

/// Whether the notice was printed while the progress console was drawing
/// (so it reached the screen). Always false without `fb-progress-console`.
pub fn notice_on_progress_console() -> bool {
    NOTICE_ON_CONSOLE.load(Ordering::Acquire)
}

/// Whether the no-IOMMU notice was raised (what a Settings line reads).
pub fn notice_raised() -> bool {
    NOTICE_RAISED.load(Ordering::Acquire)
}
