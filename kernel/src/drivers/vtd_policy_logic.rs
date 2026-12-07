// SPDX-License-Identifier: MPL-2.0
//! OT-132 §6 as one table (relays 706 and 707): for each machine-wide
//! isolation state and each class of DMA-capable function, what its driver
//! may do and the words the boot prints for it. Every VT-d driver path
//! (storage, network, the RTL8125, xHCI, EHCI, HD Audio), the refusal sweep
//! and the census read [`action`]; the host test holds the design's table
//! cell by cell, so the code and the design can't disagree.
//!
//! The rule both reviews state: on every state that isn't proven
//! `Remapping`, each class is refused or has bus mastering cleared, unless
//! J.c.'s rule lets it run in the fenced arena alone (no IOMMU, or one this
//! kernel doesn't drive), and the line says exactly that.

use super::dma_isolation_logic::Isolation;

/// A class of DMA-capable PCI function, as §6 lists them.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Class {
    /// A USB host controller this kernel binds (xHCI, or EHCI: "as xHCI").
    UsbBound,
    /// A USB host controller the early quiesce halted and nothing binds.
    UsbUnbound,
    /// A USB4 router (`0x0c0340`): not quiesced, not driven.
    Usb4,
    /// The RTL8125; `opt_in` is the `rtl8125-dma-without-iommu` build.
    Rtl8125 { opt_in: bool },
    /// The BE211 Wi-Fi (#176).
    Wifi,
    /// virtio-net, virtio-blk: the device is the hypervisor.
    Paravirtual,
    /// AHCI, NVMe (also behind VMD).
    Storage,
    /// HD Audio.
    Audio,
    /// The iGPU's GOP scanout.
    Display,
    /// A DMA-capable function no driver here binds (another NIC, another
    /// storage or multimedia class).
    Unclaimed,
}

/// What a class may do on a state.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Its own translated domain, by the checked re-point, then bus
    /// mastering.
    Fence,
    /// The identity domain (every unit translating, 1:1): bus mastering.
    Identity,
    /// No unit translates: bus mastering on physical addresses.
    Physical,
    /// The fenced arena alone, no hardware containment; the notice is up.
    ArenaOnly,
    /// The blocked domain; bus mastering off.
    Blocked,
    /// Halted with bus mastering off; no domain.
    Halted,
    /// Refused: bus mastering cleared and read back.
    Refuse,
    /// Left as firmware set it (we neither start nor stop it).
    AsFirmware,
}

impl Action {
    /// Whether the driver may set Bus Master Enable.
    pub const fn grants_bus_mastering(self) -> bool {
        matches!(
            self,
            Action::Fence | Action::Identity | Action::Physical | Action::ArenaOnly
        )
    }

    /// What the boot prints for it: what holds, never more.
    pub const fn line(self) -> &'static str {
        match self {
            Action::Fence => "dma=fenced (own domain, checked re-point)",
            Action::Identity => "dma=identity (every unit translating, 1:1)",
            Action::Physical => "dma=physical (no unit translates)",
            Action::ArenaOnly => "dma=arena-only (not hardware-contained; notice raised)",
            Action::Blocked => "dma=blocked (blocked domain, bus mastering off)",
            Action::Halted => "dma=halted (bus mastering off, no domain)",
            Action::Refuse => "dma=refused (bus mastering off)",
            Action::AsFirmware => "dma=as-firmware-left (not started or stopped)",
        }
    }
}

/// §6: the action for `class` on `state`. `Unknown` (not yet decided) is
/// treated as the refusing column.
pub const fn action(state: Isolation, class: Class) -> Action {
    match state {
        Isolation::Remapping => match class {
            Class::UsbBound | Class::Rtl8125 { .. } | Class::Wifi | Class::Audio => Action::Fence,
            Class::UsbUnbound => Action::Blocked,
            Class::Paravirtual | Class::Storage | Class::Display => Action::Identity,
            Class::Usb4 | Class::Unclaimed => Action::AsFirmware,
        },
        Isolation::NoIommu | Isolation::NotDriven => match class {
            Class::UsbBound | Class::Wifi | Class::Audio => Action::ArenaOnly,
            Class::Rtl8125 { opt_in: true } => Action::ArenaOnly,
            Class::Rtl8125 { opt_in: false } => Action::Refuse,
            Class::UsbUnbound => Action::Halted,
            Class::Paravirtual | Class::Storage | Class::Display => Action::Physical,
            Class::Usb4 | Class::Unclaimed => Action::AsFirmware,
        },
        _ => refusing(class),
    }
}

/// The refusing column: `Unreadable`, `RemapFailed` and `Unknown`.
const fn refusing(class: Class) -> Action {
    match class {
        Class::UsbUnbound => Action::Halted,
        Class::Display | Class::Usb4 => Action::AsFirmware,
        _ => Action::Refuse,
    }
}

/// The class of a PCI function, from its class code and IDs; `None` for a
/// function that isn't a DMA driver's (bridges, host bridges, SMBus, ...).
/// A USB host controller classifies as [`Class::UsbBound`]; the xHCI path
/// knows which one it binds.
pub const fn classify(
    class: u8,
    subclass: u8,
    prog_if: u8,
    vendor: u16,
    device: u16,
    rtl8125_opt_in: bool,
) -> Option<Class> {
    const VIRTIO: u16 = 0x1af4;
    match (class, subclass) {
        (0x01, _) if vendor == VIRTIO => Some(Class::Paravirtual),
        (0x01, 0x06) | (0x01, 0x08) => Some(Class::Storage),
        (0x01, _) => Some(Class::Unclaimed),
        (0x02, _) if vendor == VIRTIO => Some(Class::Paravirtual),
        (0x02, _) if vendor == 0x10ec && device == 0x8125 => Some(Class::Rtl8125 {
            opt_in: rtl8125_opt_in,
        }),
        (0x02, 0x80) if vendor == 0x8086 => Some(Class::Wifi),
        (0x02, _) | (0x0d, _) => Some(Class::Unclaimed),
        (0x03, _) => Some(Class::Display),
        (0x04, 0x03) => Some(Class::Audio),
        (0x04, _) => Some(Class::Unclaimed),
        (0x0c, 0x03) if prog_if == 0x40 => Some(Class::Usb4),
        (0x0c, 0x03) => Some(Class::UsbBound),
        _ => None,
    }
}
