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
    /// A USB host controller whose early quiesce failed (§4.1): identity,
    /// bus mastering off (or uncontained), never counted as contained
    /// (relay 725 N3).
    UsbQuiesceFailed,
    /// A USB4 router (`0x0c0340`): not quiesced, not driven.
    Usb4,
    /// EHCI or a UHCI/OHCI companion on a boot where VT-d is being enabled:
    /// never driven, bus mastering cleared before VT-d (design §4.1, relay
    /// 760 F6).
    UsbWithheld,
    /// A withheld controller firmware may still own: its config-space take
    /// didn't complete (no release within the bound, SMI enables that won't
    /// clear, an unreadable or malformed legacy capability) or can't be done
    /// there at all (OHCI). Bus mastering off, never counted as contained
    /// (relay 788 F6).
    UsbFirmwareKept,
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
    /// The iGPU's GOP scanout (we neither start nor stop it).
    Display,
    /// New GPU work on the iGPU (`accel-intel`): only in the graphics
    /// domain, so only on `Remapping` (relay 724 (a)). Not from `classify`
    /// (it is the same function as `Display`); the accelerator names it.
    Gpu,
    /// A function no driver here binds: every class but the few
    /// [`classify`] names or knows to be non-DMA (an NPU, ISH/HECI,
    /// Thunderbolt, another NIC or storage class; relay 725 N1).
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
    /// Identity, bus mastering off (or uncontained), not counted as
    /// contained: a USB controller whose quiesce failed.
    QuiesceFailed,
    /// The narrowed graphics domain (census only: the iGPU when narrowing
    /// is on).
    Graphics,
    /// The census saw bus mastering on where the table says it is off.
    Uncontained,
    /// Not driven, bus mastering off, no domain claimed (a withheld EHCI
    /// where no unit translates, or whose blocked re-point didn't hold).
    BmeOff,
    /// Not driven, bus mastering off, firmware may still own it: not
    /// counted as contained.
    FirmwareKept,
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
            Action::QuiesceFailed => {
                // Relay 761: no domain claimed here; the census's `domain=`
                // says what holds (identity, physical or unknown).
                "dma=quiesce-failed (not driven, bus mastering off, not counted as contained)"
            }
            Action::Graphics => "dma=graphics (narrowed graphics domain)",
            Action::Uncontained => "dma=UNCONTAINED (bus mastering on where it must be off)",
            Action::BmeOff => "dma=not-driven (bus mastering off)",
            Action::FirmwareKept => {
                "dma=firmware-kept (not driven, bus mastering off, firmware may still own it: not counted as contained)"
            }
        }
    }

    /// Whether the refusal sweep clears this function's bus mastering:
    /// every action that says it is off.
    pub const fn sweeps(self) -> bool {
        matches!(
            self,
            Action::Refuse
                | Action::Halted
                | Action::Blocked
                | Action::QuiesceFailed
                | Action::BmeOff
                | Action::FirmwareKept
        )
    }
}

/// §6: the action for `class` on `state`. `Unknown` (not yet decided) is
/// treated as the refusing column.
pub const fn action(state: Isolation, class: Class) -> Action {
    if let Class::UsbQuiesceFailed = class {
        return Action::QuiesceFailed;
    }
    if let Class::UsbFirmwareKept = class {
        return Action::FirmwareKept;
    }
    match state {
        Isolation::Remapping => match class {
            Class::UsbBound | Class::Rtl8125 { .. } | Class::Wifi | Class::Audio | Class::Gpu => {
                Action::Fence
            }
            Class::UsbUnbound | Class::UsbWithheld => Action::Blocked,
            Class::Paravirtual | Class::Storage | Class::Display => Action::Identity,
            Class::Usb4 | Class::Unclaimed => Action::AsFirmware,
            Class::UsbQuiesceFailed => Action::QuiesceFailed,
            Class::UsbFirmwareKept => Action::FirmwareKept,
        },
        Isolation::NoIommu | Isolation::NotDriven => match class {
            Class::UsbBound | Class::Wifi | Class::Audio => Action::ArenaOnly,
            Class::Rtl8125 { opt_in: true } => Action::ArenaOnly,
            Class::Rtl8125 { opt_in: false } | Class::Gpu => Action::Refuse,
            Class::UsbUnbound => Action::Halted,
            Class::UsbWithheld => Action::BmeOff,
            Class::Paravirtual | Class::Storage | Class::Display => Action::Physical,
            Class::Usb4 | Class::Unclaimed => Action::AsFirmware,
            Class::UsbQuiesceFailed => Action::QuiesceFailed,
            Class::UsbFirmwareKept => Action::FirmwareKept,
        },
        _ => refusing(class),
    }
}

/// The refusing column: `Unreadable`, `RemapFailed` and `Unknown`.
const fn refusing(class: Class) -> Action {
    match class {
        Class::UsbUnbound => Action::Halted,
        Class::UsbQuiesceFailed => Action::QuiesceFailed,
        Class::UsbWithheld => Action::BmeOff,
        Class::UsbFirmwareKept => Action::FirmwareKept,
        Class::Display | Class::Usb4 => Action::AsFirmware,
        _ => Action::Refuse,
    }
}

/// The class of a PCI function, from its class code and IDs. `None` only
/// for the design's deny-list of functions that are not a DMA driver's:
/// bridges (`0x06`), memory controllers (`0x05`), SMBus (`0x0c05`) and an
/// IOMMU function (`0x0806`). Every other class is a DMA requester this
/// table decides for, named or [`Class::Unclaimed`] (relay 725 N1: an NPU
/// `0x12`, ISH/HECI `0x07`, Thunderbolt `0x0880` were skipped by the old
/// allow-list). A USB host controller classifies as [`Class::UsbBound`];
/// the census refines it from what actually happened.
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
        (0x05, _) | (0x06, _) | (0x0c, 0x05) | (0x08, 0x06) => None,
        (0x01, _) if vendor == VIRTIO => Some(Class::Paravirtual),
        (0x01, 0x06) | (0x01, 0x08) => Some(Class::Storage),
        (0x02, _) if vendor == VIRTIO => Some(Class::Paravirtual),
        (0x02, _) if vendor == 0x10ec && device == 0x8125 => Some(Class::Rtl8125 {
            opt_in: rtl8125_opt_in,
        }),
        (0x02, 0x80) if vendor == 0x8086 => Some(Class::Wifi),
        (0x03, _) => Some(Class::Display),
        (0x04, 0x03) => Some(Class::Audio),
        (0x0c, 0x03) if prog_if == 0x40 => Some(Class::Usb4),
        (0x0c, 0x03) => Some(Class::UsbBound),
        _ => Some(Class::Unclaimed),
    }
}

/// The domain the census read from the context entry the hardware walks.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// No unit translates (or this kernel holds no tables).
    Untranslated,
    Identity,
    Fence,
    Graphics,
    Blocked,
    /// Not present, or a domain id this table doesn't name.
    Other,
}

/// What the census knows about one function (relay 725 N2).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Observed {
    pub class: Option<Class>,
    /// A driver for this class is built into this kernel.
    pub driver_built: bool,
    /// Its early quiesce (USB) recorded a failure or UNCONTAINED.
    pub quiesce_failed: bool,
    /// An EHCI/UHCI/OHCI function withheld on a VT-d boot.
    pub withheld: bool,
    /// ... whose config-space take from firmware didn't complete.
    pub firmware_kept: bool,
    pub seen: Seen,
    /// Bus Master Enable, read now.
    pub bme: bool,
}

/// The census's `policy=`: what actually holds for the function, from the
/// table refined by what the kernel saw, never what the class alone would
/// get (relay 725 N2). A function with no driver built is `Unclaimed`; a
/// failed quiesce is its own row; a USB controller in the blocked domain is
/// the unbound row; the graphics domain is reported as such; a fenced row
/// whose entry isn't the fence domain was refused; and bus mastering on
/// where the row says off is UNCONTAINED.
pub const fn census_policy(state: Isolation, o: Observed) -> Option<Action> {
    let Some(mut class) = o.class else {
        return None;
    };
    if o.withheld && o.firmware_kept {
        class = Class::UsbFirmwareKept;
    } else if o.withheld {
        class = Class::UsbWithheld;
    } else if o.quiesce_failed {
        class = Class::UsbQuiesceFailed;
    } else if !o.driver_built {
        class = Class::Unclaimed;
    } else if matches!(class, Class::UsbBound) && matches!(o.seen, Seen::Blocked) {
        class = Class::UsbUnbound;
    }
    if matches!(o.seen, Seen::Graphics) {
        return Some(Action::Graphics);
    }
    let mut a = action(state, class);
    if matches!(a, Action::Fence) && !matches!(o.seen, Seen::Fence) {
        a = Action::Refuse;
    }
    if matches!(a, Action::Blocked) && !matches!(o.seen, Seen::Blocked) {
        a = Action::BmeOff;
    }
    if o.bme && !a.grants_bus_mastering() && !matches!(a, Action::AsFirmware) {
        return Some(Action::Uncontained);
    }
    Some(a)
}
