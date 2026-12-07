// SPDX-License-Identifier: MPL-2.0
//! What `iommu::init` did, turned into the machine's isolation state (OT-132,
//! `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md` §3, §3.1, §4.3, §4.4).
//!
//! Pure and kernel-free: `tools/vtd-state-logic-tests` path-includes this file
//! and checks every row of the §3 table, the §3.1 capability intersection,
//! the "proven off" predicate, both invalidation completion contracts and the
//! §4.3 rollback decision. The kernel side reads the registers and feeds the
//! values in; nothing here touches hardware.
//!
//! **Register facts used here** (VT-d specification, revision 4.0; checked
//! against the field accessors in Linux's `drivers/iommu/intel/iommu.h`, read
//! for the bit positions only):
//! - `VER` major version: bits 7:4.
//! - `CAP`: `SAGAW` 12:8, `MGAW` 21:16 (width minus one), `SLLPS` 37:34
//!   (bit 35 is 1 GiB pages), `DWD` 54, `DRD` 55.
//! - `ECAP`: `C` (coherent page walks) bit 0, `QI` bit 1.
//! - `CCMD`: `ICC` 63, `CIRG` 62:61, `CAIG` 60:59 (01b is global).
//! - The IOTLB register: `IVT` 63, `IIRG` 61:60, `IAIG` 58:57 (01b is global;
//!   00b means the request was not performed).
//! - `FSTS`: `IQE` 4, `ICE` 5, `ITE` 6.
//! - `GSTS`: `TES` 31, `RTPS` 30, `QIES` 26.
//! - `PMEN` (0x64): `EPM` 31, `PRS` 0.

// ── Register fields ──────────────────────────────────────────────────────────

/// `VER` major version (bits 7:4).
pub const fn ver_major(ver: u32) -> u8 {
    ((ver >> 4) & 0xf) as u8
}

/// `CAP.SAGAW` (bits 12:8): one bit per supported second-level page-walk
/// depth (bit 1 = 39-bit, 3 levels; bit 2 = 48-bit, 4 levels).
pub const fn cap_sagaw(cap: u64) -> u8 {
    ((cap >> 8) & 0x1f) as u8
}

/// `CAP.MGAW` as a width in bits (the field holds the width minus one).
pub const fn cap_mgaw_bits(cap: u64) -> u8 {
    (((cap >> 16) & 0x3f) + 1) as u8
}

/// `CAP.SLLPS` bit 35: 1 GiB second-level pages.
pub const fn cap_1g_pages(cap: u64) -> bool {
    (cap >> 35) & 1 == 1
}

/// `CAP.DRD` (bit 55) and `CAP.DWD` (bit 54): the IOTLB invalidation can ask
/// the unit to drain pending DMA reads / writes.
pub const fn cap_drain(cap: u64) -> (bool, bool) {
    ((cap >> 55) & 1 == 1, (cap >> 54) & 1 == 1)
}

/// `ECAP.C` (bit 0): the unit's page walks snoop the CPU caches.
pub const fn ecap_coherent(ecap: u64) -> bool {
    ecap & 1 == 1
}

/// `ECAP.QI` (bit 1): queued invalidation is supported.
pub const fn ecap_qi(ecap: u64) -> bool {
    (ecap >> 1) & 1 == 1
}

pub const GSTS_TES: u32 = 1 << 31;
pub const GSTS_RTPS: u32 = 1 << 30;
pub const GSTS_QIES: u32 = 1 << 26;
pub const PMEN_EPM: u32 = 1 << 31;
pub const PMEN_PRS: u32 = 1 << 0;
pub const FSTS_IQE: u32 = 1 << 4;
pub const FSTS_ICE: u32 = 1 << 5;
pub const FSTS_ITE: u32 = 1 << 6;
/// The three invalidation error bits of `FSTS`.
pub const FSTS_INVALIDATION_ERRORS: u32 = FSTS_IQE | FSTS_ICE | FSTS_ITE;

/// The 39-bit identity domain's address width (§3.1: every unit's `MGAW`
/// must be at least this).
pub const IDENTITY_WIDTH_BITS: u8 = 39;
/// `SAGAW` bit for the 39-bit, 3-level walk the identity domain uses.
pub const SAGAW_39BIT: u8 = 1 << 1;

// ── §3.1 several units ───────────────────────────────────────────────────────

/// One unit's capabilities, as read before anything is written.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UnitCaps {
    pub ver: u32,
    pub cap: u64,
    pub ecap: u64,
}

/// How invalidations are issued on a unit (§4.4).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Interface {
    /// `CCMD` and the IOTLB register (`VER` major below 6).
    Register,
    /// The invalidation queue (`VER` major 6 or later, `ECAP.QI` set).
    Queued,
}

/// What every unit has in common, when they are compatible.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Common {
    /// The `SAGAW` bits every unit supports.
    pub sagaw: u8,
    /// Page-table writes must be flushed with `clflush` (some unit isn't
    /// coherent).
    pub flush_tables: bool,
}

/// Which field made the units incompatible (the `unsupported:<what>:<unit>`
/// reason).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Unsupported {
    /// No unit at all.
    NoUnits,
    /// The intersection of `SAGAW` lacks the 39-bit walk.
    Sagaw,
    /// A unit lacks 1 GiB second-level pages.
    Pages1G,
    /// A unit's `MGAW` is below the identity's 39 bits.
    Mgaw,
    /// `VER` 6 or later without `ECAP.QI`: no invalidation interface we may use.
    Invalidation,
    /// A malformed RMRR range scoped to a non-USB device (§5).
    RmrrRange,
    /// An RMRR reaching above the identity's 512 GiB (§5).
    RmrrAboveIdentity,
    /// A unit, scope or RMRR outside segment 0 (§5).
    Segment,
    /// More remapping units than a round's fixed array holds (relay 706 F9).
    TooManyUnits,
    /// The boot framebuffer reaches above the identity's 512 GiB (§8.4 V8):
    /// translation would cut off the iGPU's scanout.
    FbAboveIdentity,
    /// No framebuffer response, so the preflight can't check the scanout's
    /// coverage (relay 707 F12): fail closed.
    FbUnknown,
}

impl Unsupported {
    pub const fn name(self) -> &'static str {
        match self {
            Unsupported::NoUnits => "no-units",
            Unsupported::Sagaw => "sagaw",
            Unsupported::Pages1G => "1g-pages",
            Unsupported::Mgaw => "mgaw",
            Unsupported::Invalidation => "invalidation",
            Unsupported::RmrrRange => "rmrr-range",
            Unsupported::RmrrAboveIdentity => "rmrr-above-identity",
            Unsupported::Segment => "segment",
            Unsupported::FbAboveIdentity => "fb-above-identity",
            Unsupported::FbUnknown => "fb-unknown",
            Unsupported::TooManyUnits => "too-many-units",
        }
    }
}

/// The interface a unit uses, or `None` when it has none we may use
/// (§4.4: from `VER` 6 the specification rejects register invalidation).
pub const fn interface(caps: UnitCaps) -> Option<Interface> {
    if ver_major(caps.ver) < 6 {
        Some(Interface::Register)
    } else if ecap_qi(caps.ecap) {
        Some(Interface::Queued)
    } else {
        None
    }
}

/// §3.1: every unit's capabilities, checked before any `TE` write. On a
/// mismatch, the field and the index of the first unit that fails it. The
/// `SAGAW` check is on the intersection, so its unit is the first whose bits
/// remove the 39-bit walk.
pub fn intersect(units: &[UnitCaps]) -> Result<Common, (Unsupported, usize)> {
    if units.is_empty() {
        return Err((Unsupported::NoUnits, 0));
    }
    let mut sagaw = 0x1f;
    let mut flush_tables = false;
    for (i, u) in units.iter().enumerate() {
        sagaw &= cap_sagaw(u.cap);
        if sagaw & SAGAW_39BIT == 0 {
            return Err((Unsupported::Sagaw, i));
        }
        if !cap_1g_pages(u.cap) {
            return Err((Unsupported::Pages1G, i));
        }
        if cap_mgaw_bits(u.cap) < IDENTITY_WIDTH_BITS {
            return Err((Unsupported::Mgaw, i));
        }
        if interface(*u).is_none() {
            return Err((Unsupported::Invalidation, i));
        }
        flush_tables |= !ecap_coherent(u.ecap);
    }
    Ok(Common {
        sagaw,
        flush_tables,
    })
}

// ── §3 proven off ────────────────────────────────────────────────────────────

/// A unit's state as read back on a failure path.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UnitReadback {
    /// `GSTS` on two reads at least 1 ms apart.
    pub gsts: [u32; 2],
    /// The `GCMD` shadow: what we last asked for.
    pub gcmd_shadow: u32,
    /// `PMEN` after clearing `EPM` if it was set.
    pub pmen: u32,
}

/// The status bits whose state must match the command shadow.
const TRACKED: u32 = GSTS_TES | GSTS_RTPS | GSTS_QIES;

/// "Proven off" (§3): `TES = 0` on both reads; no command outstanding (every
/// tracked status bit matches the shadow on both reads, so a shadow that
/// still asks for `TE` is itself a failure); and `PMEN.PRS = 0`. `RTPS` is a
/// one-shot ack: it reads 1 once a root pointer was latched, so the shadow
/// side is compared only for `TES` and `QIES`, and `RTPS` only has to be
/// stable across the two reads.
pub const fn proven_off(r: UnitReadback) -> bool {
    let [a, b] = r.gsts;
    let off = a & GSTS_TES == 0 && b & GSTS_TES == 0;
    let want = r.gcmd_shadow & (GSTS_TES | GSTS_QIES);
    let settled = a & (GSTS_TES | GSTS_QIES) == want
        && b & (GSTS_TES | GSTS_QIES) == want
        && a & TRACKED == b & TRACKED;
    off && settled && r.pmen & PMEN_PRS == 0 && r.pmen & PMEN_EPM == 0
}

// ── §3 the outcome ───────────────────────────────────────────────────────────

/// The tables, as #171 classified them.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TableClass {
    /// No DMAR and no IVRS.
    None,
    /// The tables couldn't be read, or are ambiguous.
    Unreadable,
    /// An IVRS (AMD) or an IOMMU PCI function.
    Amd,
    /// A DMAR, and this kernel has `vtd`.
    Dmar,
}

/// The step that failed after a `TE` write (`startup-failed:<step>`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Setting the root table pointer.
    RootPointer,
    /// Enabling the invalidation queue.
    Qi,
    /// An invalidation round.
    Invalidate,
    /// Setting `TE` and waiting for `TES`.
    Enable,
    /// Clearing the protected memory regions.
    Pmr,
}

impl Step {
    pub const fn name(self) -> &'static str {
        match self {
            Step::RootPointer => "rtp",
            Step::Qi => "qi",
            Step::Invalidate => "invalidate",
            Step::Enable => "te",
            Step::Pmr => "pmr",
        }
    }
}

/// What `iommu::init` found and did, before the readback.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Init {
    /// The units are incompatible (§3.1), before any `TE` write.
    Unsupported(Unsupported, usize),
    /// A table allocation failed, before any `TE` write.
    Alloc,
    /// A unit was translating at entry and wouldn't turn off (§3.2).
    FirmwareTranslation(usize),
    /// An RMRR is in usable RAM that is already handed out (§5).
    RmrrConflict,
    /// A step failed after a `TE` write; the failure path ran.
    StartupFailed(Step),
    /// Every unit enabled: `TES = 1`, every invalidation completed, PMRs off,
    /// preflight passed.
    Enabled,
    /// The boot entry asked VT-d not to enable (§8: the run image's
    /// comparison entries).
    Skipped(Skip),
}

/// Why a boot left translation off on purpose (§8).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Skip {
    /// `vtd=preflight`: everything up to the first `TE` write, then stop.
    Preflight,
    /// `vtd=off`: VT-d init not run.
    Disabled,
}

impl Skip {
    pub const fn name(self) -> &'static str {
        match self {
            Skip::Preflight => "preflight-only",
            Skip::Disabled => "disabled-at-boot",
        }
    }
}

/// The state, OT-132's refinement of #171's.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum State {
    Remapping,
    NoIommu,
    NotDriven,
    Unreadable,
    /// Some unit may still be translating with tables we didn't build or
    /// can't vouch for: every DMA driver, storage included, refuses.
    RemapFailed,
}

/// Why, for the boot line. Units are numbered in DMAR order.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    None,
    NoIommuTable,
    TablesUnreadable,
    AmdViNotDriven,
    Unsupported(Unsupported, usize),
    Alloc,
    RmrrConflict,
    StartupFailed(Step),
    /// The first unit not proven off, and what was left on.
    RemapFailed(usize, LeftOn),
    /// Translation left off on purpose by the boot entry.
    Skipped(Skip),
}

/// What a unit that isn't proven off still has on.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LeftOn {
    /// `TES` reads 1.
    Translation,
    /// A status bit doesn't match the command shadow, or isn't stable.
    Command,
    /// `PMEN.PRS` or `EPM` reads 1.
    Pmr,
}

impl LeftOn {
    pub const fn name(self) -> &'static str {
        match self {
            LeftOn::Translation => "tes",
            LeftOn::Command => "command",
            LeftOn::Pmr => "pmr",
        }
    }
}

/// What a unit has left on, or `None` when it is proven off.
pub const fn left_on(r: UnitReadback) -> Option<LeftOn> {
    if proven_off(r) {
        None
    } else if r.gsts[0] & GSTS_TES != 0 || r.gsts[1] & GSTS_TES != 0 {
        Some(LeftOn::Translation)
    } else if r.pmen & (PMEN_PRS | PMEN_EPM) != 0 {
        Some(LeftOn::Pmr)
    } else {
        Some(LeftOn::Command)
    }
}

/// The §3 table. `readback` is every unit's readback after the failure path;
/// it is ignored for `Enabled` and when `iommu::init` didn't run (a table
/// class other than `Dmar`). For a failure path, any unit not proven off
/// makes the state `RemapFailed`, whatever the failure was.
pub fn outcome(tables: TableClass, init: Init, readback: &[UnitReadback]) -> (State, Reason) {
    match tables {
        TableClass::None => return (State::NoIommu, Reason::NoIommuTable),
        TableClass::Unreadable => return (State::Unreadable, Reason::TablesUnreadable),
        TableClass::Amd => return (State::NotDriven, Reason::AmdViNotDriven),
        TableClass::Dmar => {}
    }
    if init == Init::Enabled {
        return (State::Remapping, Reason::None);
    }
    for (i, r) in readback.iter().enumerate() {
        if let Some(what) = left_on(*r) {
            return (State::RemapFailed, Reason::RemapFailed(i, what));
        }
    }
    match init {
        Init::Unsupported(what, unit) => (State::NotDriven, Reason::Unsupported(what, unit)),
        Init::Alloc => (State::NotDriven, Reason::Alloc),
        // A unit that wouldn't turn off reads TES = 1, so the loop above has
        // already returned; reaching here means the caller's readback
        // disagrees with its own report, which is not a state we can vouch for.
        Init::FirmwareTranslation(unit) => (
            State::RemapFailed,
            Reason::RemapFailed(unit, LeftOn::Translation),
        ),
        Init::RmrrConflict => (State::Unreadable, Reason::RmrrConflict),
        Init::StartupFailed(step) => (State::NotDriven, Reason::StartupFailed(step)),
        Init::Skipped(skip) => (State::NotDriven, Reason::Skipped(skip)),
        Init::Enabled => (State::Remapping, Reason::None),
    }
}

// ── §4.4 the completion contract ─────────────────────────────────────────────

/// `CCMD.CAIG` (bits 60:59).
pub const fn ccmd_caig(ccmd: u64) -> u8 {
    ((ccmd >> 59) & 3) as u8
}

/// The IOTLB register's `IAIG` (bits 58:57).
pub const fn iotlb_iaig(iotlb: u64) -> u8 {
    ((iotlb >> 57) & 3) as u8
}

/// The global granularity encoding, in both `CAIG` and `IAIG`.
pub const GRANULARITY_GLOBAL: u8 = 0b01;

/// How an invalidation ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Completion {
    Done,
    /// The busy bit, or the wait status, didn't arrive within the bound.
    Timeout,
    /// It arrived, with the wrong granularity or an error bit.
    Error,
}

/// Register-based context-cache invalidation: `ccmd` is the last value read,
/// `in_bound` whether `ICC` was seen clear within the bound.
pub const fn register_context_done(ccmd: u64, in_bound: bool) -> Completion {
    if !in_bound || ccmd >> 63 != 0 {
        Completion::Timeout
    } else if ccmd_caig(ccmd) != GRANULARITY_GLOBAL {
        Completion::Error
    } else {
        Completion::Done
    }
}

/// Register-based IOTLB invalidation: `iotlb` is the last value read of the
/// IOTLB register. `IAIG = 0` means the request was not performed: an error.
pub const fn register_iotlb_done(iotlb: u64, in_bound: bool) -> Completion {
    if !in_bound || iotlb >> 63 != 0 {
        Completion::Timeout
    } else if iotlb_iaig(iotlb) != GRANULARITY_GLOBAL {
        Completion::Error
    } else {
        Completion::Done
    }
}

/// Queued invalidation: `status_written` whether the wait descriptor's status
/// dword held the expected value within the bound; `fsts` read after. Any
/// invalidation error bit fails the round, even with the status written.
pub const fn queued_done(status_written: bool, fsts: u32) -> Completion {
    if fsts & FSTS_INVALIDATION_ERRORS != 0 {
        Completion::Error
    } else if !status_written {
        Completion::Timeout
    } else {
        Completion::Done
    }
}

// ── §4.3 the checked re-point ────────────────────────────────────────────────

/// Where a re-point failed.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Round {
    /// After the entry was written not-present, before the new entry.
    One,
    /// After the new entry was written present.
    Two,
}

/// The re-point's result, from the rounds' results. `round1`, `round2` and
/// `cleanup` hold one completion per unit (context and IOTLB already folded,
/// the worse of the two); a round that didn't run is empty.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Repoint {
    /// Both rounds completed on every unit: the entry is live.
    Ok,
    /// A round failed; the entry is not present and the cleanup round
    /// confirmed every cache clear. The bind refuses.
    Refused(Round),
    /// The cleanup round failed on this unit: its caches may still hold the
    /// old or the new translation. Bus mastering is never granted again.
    Unconfirmed(Round, usize),
}

/// Whether every unit's completion in a round is `Done`.
fn all_done(round: &[Completion]) -> bool {
    !round.is_empty() && round.iter().all(|c| *c == Completion::Done)
}

/// §4.3's decision. The caller always runs round 1; runs round 2 only if
/// round 1 completed; and runs the cleanup round only if either failed.
pub fn repoint_result(
    round1: &[Completion],
    round2: &[Completion],
    cleanup: &[Completion],
) -> Repoint {
    let failed = if !all_done(round1) {
        Round::One
    } else if !all_done(round2) {
        Round::Two
    } else {
        return Repoint::Ok;
    };
    match cleanup.iter().position(|c| *c != Completion::Done) {
        Some(unit) => Repoint::Unconfirmed(failed, unit),
        None if cleanup.is_empty() => Repoint::Unconfirmed(failed, 0),
        None => Repoint::Refused(failed),
    }
}

/// The worse of a context and an IOTLB completion (a round's per-unit value).
pub const fn worse(a: Completion, b: Completion) -> Completion {
    match (a, b) {
        (Completion::Done, x) | (x, Completion::Done) => x,
        (Completion::Error, _) | (_, Completion::Error) => Completion::Error,
        _ => Completion::Timeout,
    }
}

/// Relay 707 F6 (§5): every unit on segment 0, the only segment the kernel
/// enumerates. `Err(i)` names the first unit elsewhere, or whose segment
/// couldn't be read.
pub fn segments_supported(segments: &[Option<u16>]) -> Result<(), usize> {
    match segments.iter().position(|s| *s != Some(0)) {
        Some(i) => Err(i),
        None => Ok(()),
    }
}

/// Relay 707 F9: the protected-memory regions are off only when both EPM
/// (enable) and PRS (status) read 0.
pub const fn pmr_off(pmen: u32) -> bool {
    pmen & (PMEN_EPM | PMEN_PRS) == 0
}
