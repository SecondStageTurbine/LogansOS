// SPDX-License-Identifier: MPL-2.0
//! Whether this machine can isolate devices from memory, decided once from the
//! firmware tables (pure; host-tested in `tools/dma-isolation-logic-tests`).
//!
//! J.c.'s rule (2026-12-04, `CLAUDE.md` I-14): a driver's DMA needs the
//! IOMMU (I-14(c2)) on a machine that has one we drive; on a machine that
//! exposes **no IOMMU at all** (no DMAR and no IVRS) it may run under the
//! fenced arena alone (I-14(c1)), and the OS says so once, plainly; an IOMMU
//! that is present but not driven, or tables that can't be read, refuse.
//! Absence is decided from the firmware tables, never from a build flag.
//!
//! This module is that decision, in one place, so drivers (USB now, audio
//! next) and Settings read it instead of deciding again.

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
}

/// The decision. `tables` is `None` when the ACPI root (or the FADT every
/// ACPI system has) could not be read. `vtd_built` is whether this kernel
/// has the VT-d driver.
///
/// | tables          | `vtd` built | state        |
/// |-----------------|-------------|--------------|
/// | unreadable      | any         | `Unreadable` |
/// | IVRS (any DMAR) | any         | `NotDriven`  |
/// | DMAR, no IVRS   | yes         | `Remapping`  |
/// | DMAR, no IVRS   | no          | `NotDriven`  |
/// | neither         | any         | `NoIommu`    |
pub const fn decide(tables: Option<Tables>, vtd_built: bool) -> Isolation {
    match tables {
        None => Isolation::Unreadable,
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
    /// (I-14(c1) without (c2)). Only on a machine with no IOMMU at all.
    pub const fn arena_only_allowed(self) -> bool {
        matches!(self, Isolation::NoIommu)
    }

    /// Whether the boot log carries the no-IOMMU notice for this state.
    pub const fn needs_notice(self) -> bool {
        matches!(self, Isolation::NoIommu)
    }

    /// A short name for log and summary lines.
    pub const fn name(self) -> &'static str {
        match self {
            Isolation::Unknown => "unknown",
            Isolation::Remapping => "remapping",
            Isolation::NoIommu => "no-iommu",
            Isolation::NotDriven => "iommu-not-driven",
            Isolation::Unreadable => "tables-unreadable",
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
        }
    }

    /// The inverse of [`Isolation::code`]; an unknown byte is `Unknown`.
    pub const fn from_code(code: u8) -> Isolation {
        match code {
            1 => Isolation::Remapping,
            2 => Isolation::NoIommu,
            3 => Isolation::NotDriven,
            4 => Isolation::Unreadable,
            _ => Isolation::Unknown,
        }
    }
}

/// The notice, as J.c. worded the Settings text, for the boot log.
pub const NOTICE: &str = "this machine can't isolate devices from memory (no IOMMU): \
device DMA runs in the fenced arena only";
