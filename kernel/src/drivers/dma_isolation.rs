// SPDX-License-Identifier: MPL-2.0
//! The machine's device-isolation state, read once at boot (feature
//! `dma-isolation`; the decision is `dma_isolation_logic::decide`).
//!
//! `init` reads which IOMMU tables the firmware published, decides, logs one
//! `dma:` line, and on a machine with no IOMMU, or one this kernel does not
//! drive, prints the notice once. Drivers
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
/// How many times the notice tries a busy progress console before giving up
/// (each try is one `try_lock` and a spin hint; a line draws in microseconds).
#[cfg(feature = "fb-progress-console")]
const CONSOLE_ATTEMPTS: u32 = 1_000_000;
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
            "[ kernel ] dma: isolation={} notice={} dmar={} ivrs={} iommu_pci={} vtd_built={}",
            state.name(),
            state.needs_notice(),
            t.dmar,
            t.ivrs,
            iommu_pci.is_some(),
            cfg!(feature = "vtd")
        );
    } else {
        crate::serial_println!(
            "[ kernel ] dma: isolation={} notice={} (ACPI root, FADT or a child table unreadable or damaged)",
            state.name(),
            state.needs_notice()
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
        //
        // With a progress console, the notice records whether its own line was
        // drawn there, every glyph (review 488): the serial port and the log
        // sink get it as usual, and the console write waits for a busy console
        // instead of dropping the line. A line that still wasn't drawn says so.
        #[cfg(feature = "fb-progress-console")]
        {
            fn emit(line: core::fmt::Arguments) -> bool {
                crate::drivers::console::serial::print_except_progress(line);
                crate::drivers::fb::progress::write_fmt_drawn(line, CONSOLE_ATTEMPTS)
            }
            let drawn = emit(format_args!("[ kernel ] NOTICE: {}\n", logic::NOTICE));
            NOTICE_ON_CONSOLE.store(drawn, Ordering::Release);
            if !drawn {
                crate::serial_println!(
                    "[ kernel ] dma: the notice was not drawn on the progress console"
                );
            }
        }
        #[cfg(not(feature = "fb-progress-console"))]
        crate::serial_println!("[ kernel ] NOTICE: {}", logic::NOTICE);
    }
}

/// The machine's isolation state (`Unknown` before `init`).
pub fn state() -> Isolation {
    Isolation::from_code(STATE.load(Ordering::Acquire))
}

/// Whether every glyph of the notice's line was drawn on the progress console
/// (recorded by the write itself). Always false without `fb-progress-console`.
pub fn notice_on_progress_console() -> bool {
    NOTICE_ON_CONSOLE.load(Ordering::Acquire)
}

/// Whether the notice is up: devices are not isolated from memory (no IOMMU,
/// or one this kernel doesn't drive). What a Settings line reads.
pub fn notice_raised() -> bool {
    NOTICE_RAISED.load(Ordering::Acquire)
}

/// OT-132 §3: refine a `Remapping` table classification with what VT-d init
/// actually did. Written once, before any DMA driver starts; only a
/// `Remapping` row is refined, so a damaged or AMD table is never
/// relabelled. A refinement to `NotDriven` raises the notice, as #171's own
/// `NotDriven` does (J.c., 2026-12-05).
#[cfg(feature = "vtd")]
pub fn record_vtd(outcome: crate::drivers::iommu::vtd_state_logic::State, reason: &str) {
    use crate::drivers::iommu::vtd_state_logic::State;
    if state() != Isolation::Remapping {
        return;
    }
    let refined = match outcome {
        State::Remapping => Isolation::Remapping,
        State::NoIommu => Isolation::NoIommu,
        State::NotDriven => Isolation::NotDriven,
        State::Unreadable => Isolation::Unreadable,
        State::RemapFailed => Isolation::RemapFailed,
    };
    STATE.store(refined.code(), Ordering::Release);
    crate::serial_println!(
        "[ kernel ] dma: isolation={} reason={} (after vtd init) notice={}",
        refined.name(),
        reason,
        refined.needs_notice()
    );
    if refined.needs_notice() && !NOTICE_RAISED.swap(true, Ordering::AcqRel) {
        #[cfg(feature = "fb-progress-console")]
        {
            let line = format_args!("[ kernel ] NOTICE: {}\n", logic::NOTICE);
            crate::drivers::console::serial::print_except_progress(line);
            let drawn = crate::drivers::fb::progress::write_fmt_drawn(line, CONSOLE_ATTEMPTS);
            NOTICE_ON_CONSOLE.store(drawn, Ordering::Release);
        }
        #[cfg(not(feature = "fb-progress-console"))]
        crate::serial_println!("[ kernel ] NOTICE: {}", logic::NOTICE);
    }
}

/// OT-132 §6: on a VT-d image, the states where **every** DMA driver,
/// storage included, refuses: `tables-unreadable` (J.c., 2026-12-05: a
/// damaged DMAR can hide translation firmware left on) and `remap-failed`
/// (a unit may still translate with tables we don't vouch for). `None`
/// when DMA may run.
#[cfg(feature = "vtd")]
pub fn refuses_all_dma() -> Option<&'static str> {
    use crate::drivers::vtd_policy_logic::{Action, Class, action};
    // Relay 724 (c): an undecided state is the refusing column too, so the
    // sweep runs on it (no local exception to the table).
    let s = state();
    (action(s, Class::Storage) == Action::Refuse).then(|| s.name())
}

/// OT-132 §6: before block init, on a state that refuses every DMA driver,
/// clear firmware's bus mastering on every function a DMA driver would own,
/// say what was done and, on an image with `boot-evidence-holds`, hold it on
/// screen 30 s (the screen is the GOP framebuffer; it needs no storage).
#[cfg(feature = "vtd")]
pub fn hold_if_refusing() {
    // Gate seam (the refusing cells): firmware leaves bus mastering on every
    // storage function, so the sweep has something to clear.
    #[cfg(any(
        feature = "neo-test-vtd-unreadable-active-storage",
        feature = "neo-test-vtd-unreadable-units-off",
        feature = "neo-test-vtd-remap-failed",
        feature = "neo-test-vtd-dmar-unparsable",
        feature = "neo-test-vtd-sweep-unnamed"
    ))]
    for d in crate::drivers::pci::enumerate_all() {
        if d.class_code == 0x01 && (d.subclass == 0x06 || d.subclass == 0x08) {
            let c = crate::drivers::pci::command(d);
            crate::drivers::pci::write_command_dword(d, c | 0x6);
        }
    }
    // Gate seam (vtd_sweep_unnamed, relay 725 N1): a class the table doesn't
    // name (QEMU's pci-serial, class 0x0700, stands in for ISH/HECI) has bus
    // mastering on.
    #[cfg(feature = "neo-test-vtd-sweep-unnamed")]
    for d in crate::drivers::pci::enumerate_all() {
        if d.class_code == 0x07 {
            let c = crate::drivers::pci::command(d);
            crate::drivers::pci::write_command_dword(d, c | 0x4);
        }
    }
    #[cfg(feature = "neo-test")]
    STORAGE_BME_BEFORE_BLOCK.store(storage_bme_now(), Ordering::Release);
    let Some(why) = refuses_all_dma() else {
        return;
    };
    // Relay 725: on a table-unreadable boot VT-d init never ran, so the
    // reason is #171's.
    let reason = match crate::drivers::iommu::outcome() {
        Some((_, reason)) => crate::drivers::iommu::reason_text(reason),
        None => alloc::string::String::from("tables-unreadable (ACPI root, FADT or a child table)"),
    };
    let swept = strip_bus_mastering();
    crate::serial_println!(
        "[ kernel ] dma: isolation={} reason={}: bus mastering cleared on {}, already off on {}, UNCONTAINED on {}; left as firmware set them {} (bus mastering on {}: display, USB4, bridges whose downstream functions are each swept, and non-requesters, each named above)",
        why,
        reason,
        swept.cleared,
        swept.already_off,
        swept.stuck,
        swept.left,
        swept.left_on
    );
    #[cfg(feature = "boot-evidence-holds")]
    {
        let start = unsafe { core::arch::x86_64::_rdtsc() };
        // At least 30 s on any TSC up to 10 GHz.
        while unsafe { core::arch::x86_64::_rdtsc() }.wrapping_sub(start) < 300_000_000_000 {
            core::hint::spin_loop();
        }
    }
}

/// What the refusal sweep did.
#[cfg(feature = "vtd")]
struct Swept {
    cleared: usize,
    already_off: usize,
    stuck: usize,
    /// Functions left as firmware set them (display, USB4, and the
    /// deny-list's non-DMA functions), and how many of them have bus
    /// mastering on.
    left: usize,
    left_on: usize,
}

/// Relay 707 F2/F3, relay 725 N1: on a refusing state nothing will bind,
/// but firmware may have left bus mastering on. Clear it on every function
/// whose §6 action says bus mastering is off (`Action::sweeps`). That is
/// every function except display, USB4 and the deny-list of non-DMA
/// functions (`vtd_policy_logic::classify`), so a class the table doesn't
/// name (an NPU, ISH/HECI, Thunderbolt) is cleared too. COMMAND is written
/// as a dword with the STATUS half 0 (trap R14) and read back; a bit that
/// won't clear is UNCONTAINED. Each function left alone is named.
#[cfg(feature = "vtd")]
fn strip_bus_mastering() -> Swept {
    use crate::drivers::pci;
    use crate::drivers::vtd_policy_logic::{action, classify};
    let state = state();
    let mut out = Swept {
        cleared: 0,
        already_off: 0,
        stuck: 0,
        left: 0,
        left_on: 0,
    };
    for d in pci::enumerate_all() {
        let class = classify(
            d.class_code,
            d.subclass,
            d.prog_if,
            d.vendor_id,
            d.device_id,
            cfg!(feature = "rtl8125-dma-without-iommu"),
        );
        let command = pci::command(d);
        let sweep = class.is_some_and(|c| action(state, c).sweeps());
        if !sweep {
            out.left += 1;
            let on = command & 0x4 != 0;
            out.left_on += usize::from(on);
            crate::serial_println!(
                "[ kernel ] dma: {:02x}:{:02x}.{} class={:02x}{:02x} left as firmware set it ({}) bme={}",
                d.bus,
                d.device,
                d.function,
                d.class_code,
                d.subclass,
                match class {
                    Some(c) => action(state, c).line(),
                    // Relay 761: a bridge forwards for the functions below
                    // it; each of those was swept on its own.
                    None if d.class_code == 0x06 => {
                        "a bridge: forwards for the functions below it, each swept on its own"
                    }
                    None => "not a DMA requester",
                },
                u8::from(on)
            );
            continue;
        }
        if command & 0x4 == 0 {
            out.already_off += 1;
            continue;
        }
        pci::write_command_dword(d, command & !0x4);
        let now = pci::command(d);
        let word = if now == 0xffff || now & 0x4 != 0 {
            out.stuck += 1;
            "UNCONTAINED (bus mastering won't clear)"
        } else {
            out.cleared += 1;
            "refused: bus mastering 1 -> 0"
        };
        crate::serial_println!(
            "[ kernel ] dma: {:02x}:{:02x}.{} class={:02x}{:02x} {}",
            d.bus,
            d.device,
            d.function,
            d.class_code,
            d.subclass,
            word
        );
    }
    out
}

/// Gate read-back (OT-132): how many AHCI/NVMe functions had bus mastering
/// on just before block init (firmware may have left it on; a refusing
/// boot must not add to it).
#[cfg(all(feature = "vtd", feature = "neo-test"))]
pub static STORAGE_BME_BEFORE_BLOCK: core::sync::atomic::AtomicUsize =
    core::sync::atomic::AtomicUsize::new(usize::MAX);

/// AHCI and NVMe functions with bus mastering on, now.
#[cfg(all(feature = "vtd", feature = "neo-test"))]
pub fn storage_bme_now() -> usize {
    crate::drivers::pci::enumerate_all()
        .into_iter()
        .filter(|d| d.class_code == 0x01 && (d.subclass == 0x06 || d.subclass == 0x08))
        .filter(|d| crate::drivers::pci::command(*d) & 0x4 != 0)
        .count()
}
