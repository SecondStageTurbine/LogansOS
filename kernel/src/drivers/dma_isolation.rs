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
static DONE: AtomicBool = AtomicBool::new(false);

/// Read the firmware tables and decide. Called once, from `kernel_main`,
/// before any DMA-capable driver starts; a second call does nothing.
pub fn init(rsdp_phys: u64) {
    if DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let tables = crate::acpi::iommu_tables(rsdp_phys);
    let state = logic::decide(tables, cfg!(feature = "vtd"));
    STATE.store(state.code(), Ordering::Release);
    if let Some(t) = tables {
        crate::serial_println!(
            "[ kernel ] dma: isolation={} dmar={} ivrs={} vtd_built={}",
            state.name(),
            t.dmar,
            t.ivrs,
            cfg!(feature = "vtd")
        );
    } else {
        crate::serial_println!(
            "[ kernel ] dma: isolation={} (ACPI root or FADT unreadable)",
            state.name()
        );
    }
    if state.needs_notice() {
        NOTICE_RAISED.store(true, Ordering::Release);
        crate::serial_println!("[ kernel ] NOTICE: {}", logic::NOTICE);
    }
}

/// The machine's isolation state (`Unknown` before `init`).
pub fn state() -> Isolation {
    Isolation::from_code(STATE.load(Ordering::Acquire))
}

/// Whether the no-IOMMU notice was raised (what a Settings line reads).
pub fn notice_raised() -> bool {
    NOTICE_RAISED.load(Ordering::Acquire)
}
