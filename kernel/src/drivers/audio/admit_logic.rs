// SPDX-License-Identifier: MPL-2.0
//! The audio admission decision (OT-126 rung 1A, I-14(c)): whether one HD
//! Audio controller may be given Bus Master Enable, and under what
//! containment.
//!
//! Whether the machine needs this proof at all is decided machine-wide
//! (`drivers/dma_isolation_logic.rs`): on a machine with an IOMMU we drive,
//! the requester must be proven remapped to the fenced DMA arena ((c2),
//! [`precheck`] and [`postcheck`]); on a machine with no IOMMU, or one we do
//! not drive, it runs under the fenced arena alone ((c1)), with a notice;
//! unreadable firmware tables refuse.
//!
//! Pure, so the host crate `tools/audio-hda-logic-tests` checks every
//! refusal. `iommu::admit_audio_requester` gathers the facts and acts in the
//! order of [`Refusal`]'s variants; this file decides.
//!
//! Why the existing calls are not enough: `iommu::enabled()` is true when
//! any unit translates, and `fence_source_id()` returns `true` after
//! invalidation waits whose timeout it does not report. Neither says that
//! THIS requester's unit translates, that its context entry names the fence
//! domain, or that the caches were flushed.
//!
//! Layout facts (the DMAR device scope and RMRR structures) are from ACPICA's
//! `actbl1.h` as FreeBSD carries it (`ACPI_DMAR_DEVICE_SCOPE`,
//! `ACPI_DMAR_PCI_PATH`, `ACPI_DMAR_RESERVED_MEMORY`), fetched raw.

/// Why admission was refused. In check order; the first that applies is
/// reported. Bus mastering stays off on every one.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Refusal {
    /// The ACPI tables could not be read, so whether the machine has an
    /// IOMMU is unknown.
    FirmwareTablesUnreadable,
    /// The machine-wide isolation state was not decided before this driver
    /// started (`dma_isolation::init` did not run first).
    IsolationUnknown,
    /// Proof of remapping was asked of a kernel built without `vtd`. Not
    /// reached today: the machine-wide decision asks for proof only when
    /// `vtd` is built.
    NoVtd,
    /// The machine has a DMAR but VT-d did not come up (or the DMAR lists no
    /// usable unit).
    NotInitialised,
    /// More than one remapping unit: which one covers this requester is not
    /// worked out here, so the answer is no.
    MultipleUnits,
    /// The one unit neither has INCLUDE_PCI_ALL nor names this requester in
    /// its device scope.
    UnitDoesNotCoverDevice,
    /// The unit, or the requester, is not on PCI segment 0.
    Segment,
    /// An RMRR's device scope could not be resolved to a function.
    RmrrUnparsed,
    /// An RMRR names this requester: it must reach memory outside the arena.
    RmrrNamesDevice,
    /// The unit's own Translation Enable Status is clear.
    UnitNotTranslating,
    /// The fenced DMA arena is not set up.
    ArenaUnset,
    /// The arena does not fit below the unit's address width.
    AddressWidth,
    /// The fence domain could not be built.
    DomainUnavailable,
    /// The requester's context entry, read back, is not present or does not
    /// name the fence domain and its root.
    ContextMismatch,
    /// A context-cache or IOTLB invalidation did not complete.
    InvalidationTimeout,
}

impl Refusal {
    pub const fn label(self) -> &'static str {
        match self {
            Refusal::FirmwareTablesUnreadable => "firmware-tables-unreadable",
            Refusal::IsolationUnknown => "isolation-unknown",
            Refusal::NoVtd => "no-vtd-build",
            Refusal::NotInitialised => "vtd-not-initialised",
            Refusal::MultipleUnits => "multiple-remapping-units",
            Refusal::UnitDoesNotCoverDevice => "unit-does-not-cover-device",
            Refusal::Segment => "not-segment-0",
            Refusal::RmrrUnparsed => "rmrr-scope-unparsed",
            Refusal::RmrrNamesDevice => "rmrr-names-device",
            Refusal::UnitNotTranslating => "unit-not-translating",
            Refusal::ArenaUnset => "arena-unset",
            Refusal::AddressWidth => "address-width",
            Refusal::DomainUnavailable => "fence-domain-unavailable",
            Refusal::ContextMismatch => "context-mismatch",
            Refusal::InvalidationTimeout => "invalidation-timeout",
        }
    }
}

/// What the DMAR table says, as far as admission needs it.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Topology {
    /// DRHD remapping units in the table.
    pub units: usize,
    /// Whether the first unit covers this requester, and its PCI segment.
    pub covers: bool,
    pub segment: u16,
    /// What the RMRRs say about this requester.
    pub rmrr: RmrrVerdict,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum RmrrVerdict {
    /// No RMRR names the requester, and every scope was resolved.
    Clear,
    /// A scope names the requester.
    NamesDevice,
    /// A scope could not be resolved (a bridge, a multi-hop path, a
    /// truncated entry).
    Unparsed,
}

/// The checks before anything is changed: topology, the unit's translation
/// status, the arena against the unit's address width.
pub const fn precheck(
    topology: Topology,
    unit_translating: bool,
    arena: Option<(u64, u64)>,
    addr_width_bits: u8,
) -> Result<(), Refusal> {
    if topology.units == 0 {
        return Err(Refusal::NotInitialised);
    }
    if topology.units != 1 {
        return Err(Refusal::MultipleUnits);
    }
    if topology.segment != 0 {
        return Err(Refusal::Segment);
    }
    if !topology.covers {
        return Err(Refusal::UnitDoesNotCoverDevice);
    }
    match topology.rmrr {
        RmrrVerdict::Clear => {}
        RmrrVerdict::Unparsed => return Err(Refusal::RmrrUnparsed),
        RmrrVerdict::NamesDevice => return Err(Refusal::RmrrNamesDevice),
    }
    if !unit_translating {
        return Err(Refusal::UnitNotTranslating);
    }
    let Some((base, len)) = arena else {
        return Err(Refusal::ArenaUnset);
    };
    if len == 0 {
        return Err(Refusal::ArenaUnset);
    }
    let Some(end) = base.checked_add(len) else {
        return Err(Refusal::AddressWidth);
    };
    if addr_width_bits == 0 || addr_width_bits > 63 || end > (1u64 << addr_width_bits) {
        return Err(Refusal::AddressWidth);
    }
    Ok(())
}

/// Context-entry fields (legacy mode): low bit 0 present, low bits 3:2 the
/// translation type, low 63:12 the second-level root; high bits 23:8 the
/// domain id.
const CTX_PRESENT: u64 = 1 << 0;
const CTX_TYPE_MASK: u64 = 0b11 << 2;
const CTX_ROOT_MASK: u64 = 0xffff_ffff_ffff_f000;

/// The checks after the context entry is written and the caches flushed:
/// the entry as read back from the table, and both invalidations.
pub const fn postcheck(
    context: [u64; 2],
    fence_root: u64,
    fence_domain_id: u16,
    context_invalidated: bool,
    iotlb_invalidated: bool,
) -> Result<(), Refusal> {
    let low = context[0];
    let high = context[1];
    let present = low & CTX_PRESENT != 0;
    // Type 00 is second-level translation; anything else (pass-through
    // included) is not the fence.
    let translated = low & CTX_TYPE_MASK == 0;
    let root = low & CTX_ROOT_MASK;
    let domain = ((high >> 8) & 0xffff) as u16;
    if !present || !translated || root != fence_root || domain != fence_domain_id {
        return Err(Refusal::ContextMismatch);
    }
    if !context_invalidated || !iotlb_invalidated {
        return Err(Refusal::InvalidationTimeout);
    }
    Ok(())
}

use crate::acpi::dmar_logic::{
    self as dmar, DMAR_SCOPE_BRIDGE, DMAR_SCOPE_ENDPOINT, DMAR_TYPE_DRHD, DMAR_TYPE_RMRR,
    RemapStruct,
};

/// Device scopes start here in an RMRR structure (after the 4-byte header,
/// reserved, segment, base and end address).
pub const RMRR_SCOPES_OFFSET: usize = dmar::RMRR_SCOPES_OFFSET;
/// Device scopes start here in a DRHD structure (after the 4-byte header,
/// flags, reserved, segment and register base).
pub const DRHD_SCOPES_OFFSET: usize = dmar::DRHD_SCOPES_OFFSET;

/// What a device-scope list says about one function.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
enum ScopeScan {
    /// A one-hop endpoint scope names it.
    Names,
    /// No scope names it, and every scope was resolved.
    Absent,
    /// No scope names it directly, but a bridge or a multi-hop path (or a
    /// malformed entry) could not be resolved.
    Unresolved,
}

/// Walk the device scopes of `s` (a DRHD or an RMRR) with the shared parser,
/// [`dmar::device_scopes`].
///
/// An endpoint with one `(device, function)` hop is the function
/// `(start bus, device, function)`. An endpoint with a longer path, or a
/// bridge, needs the bus numbers behind bridges to resolve, which is not done
/// here. I/O APIC, HPET and namespace scopes are not PCI requesters. A list
/// the parser stopped early on (a malformed entry) is unresolved unless an
/// entry before the break named the function.
fn scan_scopes(s: &RemapStruct<'_>, bus: u8, device: u8, function: u8) -> ScopeScan {
    let mut out = ScopeScan::Absent;
    let mut scopes = dmar::device_scopes(s);
    for scope in scopes.by_ref() {
        let one_hop = scope.path.len() == 2;
        if scope.entry_type == DMAR_SCOPE_ENDPOINT && one_hop {
            if scope.start_bus == bus && scope.path[0] == device && scope.path[1] == function {
                return ScopeScan::Names;
            }
        } else if scope.entry_type == DMAR_SCOPE_ENDPOINT || scope.entry_type == DMAR_SCOPE_BRIDGE {
            out = ScopeScan::Unresolved;
        }
    }
    if scopes.malformed() {
        return ScopeScan::Unresolved;
    }
    out
}

/// One DRHD structure (its full bytes, header included): its PCI segment,
/// and whether it covers the requester `(bus, device, function)`. It does
/// when it has INCLUDE_PCI_ALL, or when a one-hop endpoint scope names the
/// function. A function that might sit behind a listed bridge is not
/// covered here (fail closed). A structure too short to read is segment
/// 0xffff, not covering.
///
/// QEMU's `intel-iommu` describes its unit the second way: flags 0 and one
/// scope per function on the root bus (`hw/i386/acpi-build.c`,
/// `insert_scope`, read at v8.2.2 and v10.2.3).
pub fn drhd_coverage(drhd: &[u8], bus: u8, device: u8, function: u8) -> (u16, bool) {
    if drhd.len() < DRHD_SCOPES_OFFSET {
        return (u16::MAX, false);
    }
    let s = RemapStruct {
        kind: DMAR_TYPE_DRHD,
        bytes: drhd,
    };
    let segment = dmar::drhd_segment(&s).unwrap_or(u16::MAX);
    if dmar::drhd_include_pci_all(&s) == Some(true) {
        return (segment, true);
    }
    let named = scan_scopes(&s, bus, device, function);
    (segment, named == ScopeScan::Names)
}

/// What one RMRR structure (its full bytes, header included) says about the
/// requester `(bus, device, function)` on segment 0. Any scope that cannot
/// be resolved is `Unparsed` (fail closed), unless a scope names the
/// requester outright. An RMRR on another segment is `Clear`.
pub fn rmrr_verdict(rmrr: &[u8], bus: u8, device: u8, function: u8) -> RmrrVerdict {
    if rmrr.len() < RMRR_SCOPES_OFFSET {
        return RmrrVerdict::Unparsed;
    }
    let s = RemapStruct {
        kind: DMAR_TYPE_RMRR,
        bytes: rmrr,
    };
    if dmar::rmrr_segment(&s) != Some(0) {
        return RmrrVerdict::Clear;
    }
    match scan_scopes(&s, bus, device, function) {
        ScopeScan::Names => RmrrVerdict::NamesDevice,
        ScopeScan::Absent => RmrrVerdict::Clear,
        ScopeScan::Unresolved => RmrrVerdict::Unparsed,
    }
}

/// Combine per-RMRR verdicts: any `Unparsed` wins (checked first), then any
/// `NamesDevice`.
pub fn combine(verdicts: impl Iterator<Item = RmrrVerdict>) -> RmrrVerdict {
    let mut out = RmrrVerdict::Clear;
    for v in verdicts {
        match v {
            RmrrVerdict::Unparsed => return RmrrVerdict::Unparsed,
            RmrrVerdict::NamesDevice => out = RmrrVerdict::NamesDevice,
            RmrrVerdict::Clear => {}
        }
    }
    out
}
