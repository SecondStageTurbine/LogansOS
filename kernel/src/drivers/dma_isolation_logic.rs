// SPDX-License-Identifier: MPL-2.0
//! Whether this machine can isolate devices from memory, decided once from the
//! firmware tables (pure; host-tested in `tools/dma-isolation-logic-tests`).
//!
//! J.c.'s rule (2026-12-04, `CLAUDE.md` I-14): a driver's DMA needs the
//! IOMMU (I-14(c2)) on a machine that has one we drive; on a machine that
//! exposes **no IOMMU at all** (no DMAR and no IVRS) it may run under the
//! fenced arena alone (I-14(c1)), and the OS says so once, plainly. J.c.,
//! 2026-12-05: an IOMMU that is present but not driven is treated the same
//! way, with the same notice, until OT-132 (VT-d in shipped images) and the
//! AMD-Vi work close the gap; tables that can't be read still refuse.
//! Presence and absence are decided from the firmware tables and PCI, never
//! from a build flag.
//!
//! This module is that decision, in one place, so drivers (USB now, audio
//! next) and Settings read it instead of deciding again.
//!
//! **What the decision depends on (review 488):** the firmware's ACPI tables,
//! the PCI functions present, and one compile-time fact, whether this kernel
//! has the VT-d driver (`vtd`). A DMAR is "an IOMMU we drive" only when it
//! does. Nothing runtime-settable enters it: no command line, no setting, no
//! caller. The build can't turn a machine with an IOMMU into `no-iommu`: with
//! or without `vtd`, a DMAR or IVRS table, or an IOMMU PCI function, keeps
//! the machine out of `no-iommu`.
//!
//! **How conservative absence is (review 489):** `no-iommu` needs a readable
//! ACPI root, a FADT, every child table intact (a sane header and a valid
//! checksum), no DMAR, no IVRS, and no PCI function of class 08h subclass 06h
//! (an IOMMU, as AMD-Vi presents itself). A damaged or unreadable child gives
//! `tables-unreadable`. A DMAR the firmware cleanly left out (no root entry,
//! nothing damaged) can't be told from absence: the firmware is in the trusted
//! base, as it is for every other table we read.

/// Which IOMMU tables the firmware published, as read from the ACPI root.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Tables {
    /// A DMAR table (Intel VT-d).
    pub dmar: bool,
    /// An IVRS table (AMD-Vi).
    pub ivrs: bool,
}

/// The machine's device-isolation state.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Isolation {
    /// The tables have not been read yet, or `dma-isolation` is off.
    Unknown,
    /// An IOMMU this kernel drives (a DMAR, with `vtd` built): a driver must
    /// prove its device is remapped (I-14(c2)) before it starts DMA.
    Remapping,
    /// The machine exposes no IOMMU (no DMAR, no IVRS): DMA may run in the
    /// fenced arena alone (I-14(c1)), with the notice.
    NoIommu,
    /// An IOMMU is present that this kernel does not drive (an IVRS, or a
    /// DMAR without `vtd`): refuse DMA that needs isolation.
    NotDriven,
    /// The ACPI root could not be read: "no table" would not mean "no
    /// IOMMU", so treat it as ambiguous and refuse.
    Unreadable,
    /// OT-132: VT-d init failed and some unit is not proven off: it may still
    /// translate with tables we don't vouch for. Every DMA driver, storage
    /// included, refuses.
    #[cfg(feature = "vtd")]
    RemapFailed,
}

/// One child table of the ACPI root, as the walk found it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Child {
    pub signature: [u8; 4],
    /// Its header was readable, its length sane and its checksum valid.
    pub intact: bool,
}

/// PCI class 08h (base system peripheral), subclass 06h: an IOMMU.
pub const PCI_CLASS_SYSTEM: u8 = 0x08;
pub const PCI_SUBCLASS_IOMMU: u8 = 0x06;

/// Whether `len` bytes at physical `phys` lie inside a CPU with `phys_bits`
/// physical address bits (checked before any byte is read; review 489
/// re-check). Zero is never a table address. `phys_bits` outside 32..=52 is
/// clamped to that range.
pub fn in_phys_range(phys: u64, len: u64, phys_bits: u32) -> bool {
    let limit = 1u64 << phys_bits.clamp(32, 52);
    phys != 0 && len != 0 && phys.checked_add(len).is_some_and(|end| end <= limit)
}

/// Which IOMMU tables the root's children hold, or `None` if any child is
/// damaged or unreadable (it could have been an IOMMU table), or if no intact
/// FADT is among them (every ACPI system has one: without it, "no IOMMU
/// table" would not mean "no IOMMU").
pub fn tables_from(children: impl IntoIterator<Item = Child>) -> Option<Tables> {
    let mut t = Tables {
        dmar: false,
        ivrs: false,
    };
    let mut fadt = false;
    for c in children {
        if !c.intact {
            return None;
        }
        fadt |= &c.signature == b"FACP";
        t.dmar |= &c.signature == b"DMAR";
        t.ivrs |= &c.signature == b"IVRS";
    }
    fadt.then_some(t)
}

/// The decision. `tables` is `None` when the ACPI root, the FADT every ACPI
/// system has, or any child table could not be read intact.
/// `iommu_pci_function` is whether a PCI function of class 08h subclass 06h
/// is present. `vtd_built` is whether this kernel has the VT-d driver.
///
/// | tables          | IOMMU PCI fn | `vtd` built | state        |
/// |-----------------|--------------|-------------|--------------|
/// | unreadable      | any          | any         | `Unreadable` |
/// | any             | yes          | any         | `NotDriven`  |
/// | IVRS (any DMAR) | no           | any         | `NotDriven`  |
/// | DMAR, no IVRS   | no           | yes         | `Remapping`  |
/// | DMAR, no IVRS   | no           | no          | `NotDriven`  |
/// | neither         | no           | any         | `NoIommu`    |
pub const fn decide(
    tables: Option<Tables>,
    iommu_pci_function: bool,
    vtd_built: bool,
) -> Isolation {
    match tables {
        None => Isolation::Unreadable,
        Some(_) if iommu_pci_function => Isolation::NotDriven,
        Some(Tables { ivrs: true, .. }) => Isolation::NotDriven,
        Some(Tables {
            dmar: true,
            ivrs: false,
        }) => {
            if vtd_built {
                Isolation::Remapping
            } else {
                Isolation::NotDriven
            }
        }
        Some(Tables {
            dmar: false,
            ivrs: false,
        }) => Isolation::NoIommu,
    }
}

impl Isolation {
    /// Whether a driver may run its DMA under the fenced arena alone
    /// (I-14(c1) without (c2)): on a machine with no IOMMU at all, and on one
    /// whose IOMMU this kernel does not drive (J.c., 2026-12-05: "runs like
    /// no-iommu" until OT-132 and the AMD-Vi work close the gap; revisit this
    /// the moment either lands). Never where we drive the IOMMU, and never
    /// when the tables are unreadable or the state is not yet decided.
    pub const fn arena_only_allowed(self) -> bool {
        matches!(self, Isolation::NoIommu | Isolation::NotDriven)
    }

    /// Whether the boot log carries the notice for this state: exactly the
    /// states where the arena alone is allowed.
    pub const fn needs_notice(self) -> bool {
        self.arena_only_allowed()
    }

    /// A short name for log and summary lines.
    pub const fn name(self) -> &'static str {
        match self {
            Isolation::Unknown => "unknown",
            Isolation::Remapping => "remapping",
            Isolation::NoIommu => "no-iommu",
            Isolation::NotDriven => "iommu-not-driven",
            Isolation::Unreadable => "tables-unreadable",
            #[cfg(feature = "vtd")]
            Isolation::RemapFailed => "remap-failed",
        }
    }

    /// A one-byte code for an atomic (and for a later Settings read).
    pub const fn code(self) -> u8 {
        match self {
            Isolation::Unknown => 0,
            Isolation::Remapping => 1,
            Isolation::NoIommu => 2,
            Isolation::NotDriven => 3,
            Isolation::Unreadable => 4,
            #[cfg(feature = "vtd")]
            Isolation::RemapFailed => 5,
        }
    }

    /// The inverse of [`Isolation::code`]; an unknown byte is `Unknown`.
    pub const fn from_code(code: u8) -> Isolation {
        match code {
            1 => Isolation::Remapping,
            2 => Isolation::NoIommu,
            3 => Isolation::NotDriven,
            4 => Isolation::Unreadable,
            #[cfg(feature = "vtd")]
            5 => Isolation::RemapFailed,
            _ => Isolation::Unknown,
        }
    }
}

/// Relay 707 F2/F3: the classes a refusing VT-d boot strips of bus
/// mastering: storage (01), network (02), multimedia/audio (04), USB
/// (0c03) and wireless (0d). Bridges (06) are left alone (a bridge's bit
/// gates its whole subtree) and so is display (03: the GOP scanout is the
/// only screen the boot has).
#[cfg(feature = "vtd")]
pub const fn sweeps_class(class: u8, subclass: u8) -> bool {
    matches!(class, 0x01 | 0x02 | 0x04 | 0x0d) || (class == 0x0c && subclass == 0x03)
}

/// The notice, as J.c. worded the Settings text, for the boot log.
pub const NOTICE: &str = "this machine can't isolate devices from memory (no IOMMU that \
this system drives): device DMA runs in the fenced arena only";
