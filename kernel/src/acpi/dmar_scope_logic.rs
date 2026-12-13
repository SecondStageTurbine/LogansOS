// SPDX-License-Identifier: MPL-2.0
//! Which remapping unit covers a function, the RMRR range check and the RMRR
//! preflight, for OT-132 (`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`
//! §3.1, §5).
//!
//! **Reused, not re-parsed:** the device scopes themselves are read by Seat
//! K's `dmar_logic` (OT-123 E11): `device_scopes` walks a structure's scope
//! list (and says when it was cut short), `scope_source_id` resolves a path
//! through PCI-to-PCI bridges only, and `scope_match` says whether a list
//! names a requester. This file only decides, from those answers.
//!
//! Pure and kernel-free: `tools/vtd-state-logic-tests` path-includes it with
//! `dmar_logic.rs` and asserts both against a DMAR table laid out by hand
//! (the byte-oracle rule).

extern crate alloc;

use alloc::vec::Vec;

use super::dmar_logic::ScopeMatch;

/// One remapping unit, as coverage needs it: its segment, whether it has
/// `INCLUDE_PCI_ALL`, and what its scope list says about the function
/// asked about (`scope_match(...).cut_short(malformed)`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UnitScope {
    pub segment: u16,
    pub include_all: bool,
    pub names: ScopeMatch,
}

/// Which unit covers the function (segment 0): the first unit without
/// `INCLUDE_PCI_ALL` whose scopes name it, else the first `INCLUDE_PCI_ALL`
/// unit (the specification lists those last). `Err(())` when a unit's
/// scopes couldn't be resolved and no earlier unit named the function: it
/// might be that unit's, so the caller fails closed. `Ok(None)`: no unit
/// covers it.
pub fn covering_unit(units: &[UnitScope]) -> Result<Option<usize>, ()> {
    for (i, u) in units.iter().enumerate() {
        if u.segment != 0 || u.include_all {
            continue;
        }
        match u.names {
            ScopeMatch::Names => return Ok(Some(i)),
            ScopeMatch::Unresolved => return Err(()),
            ScopeMatch::Absent => {}
        }
    }
    Ok(units.iter().position(|u| u.segment == 0 && u.include_all))
}

// ── §5 the RMRR preflight ────────────────────────────────────────────────────

pub const PAGE: u64 = 4096;
/// The identity domain covers the low 512 GiB.
pub const IDENTITY_END: u64 = 512 << 30;

/// Why an RMRR range is malformed.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RangeError {
    /// `base > limit`.
    Reversed,
    /// `base`, or `limit + 1`, isn't page-aligned.
    Misaligned,
    /// `limit + 1` overflows.
    Overflow,
}

/// An RMRR's `[base, limit]` as a page-aligned half-open `[base, end)`, with
/// the end computed with an overflow check (Linux's `rmrr_sanity_check` makes
/// the same check on the exclusive end).
pub const fn rmrr_range(base: u64, limit: u64) -> Result<(u64, u64), RangeError> {
    if base > limit {
        return Err(RangeError::Reversed);
    }
    let Some(end) = limit.checked_add(1) else {
        return Err(RangeError::Overflow);
    };
    if !base.is_multiple_of(PAGE) || !end.is_multiple_of(PAGE) {
        return Err(RangeError::Misaligned);
    }
    Ok((base, end))
}

/// What the memory map and the frame allocator say about a range.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Memory {
    /// Every byte is reserved (or not RAM at all).
    Reserved,
    /// Some of it is usable RAM, and none of those frames is allocated: the
    /// kernel reserves them now.
    UsableFree,
    /// Some of its usable frames are already handed out.
    UsableAllocated,
}

/// One RMRR, as the preflight needs it. `usb_only` is whether every PCI
/// scope resolved (`scope_source_id`) to a USB host controller; a scope that
/// didn't resolve, or a list cut short, makes it `false` (fail closed).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RmrrFacts {
    pub segment: u16,
    pub base: u64,
    pub limit: u64,
    pub usb_only: bool,
}

/// What the preflight decided for one RMRR.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RmrrLine {
    /// Kept: `reserve` if its usable frames must be reserved now.
    Kept { reserve: bool },
    /// Malformed, and scoped to USB only (or nothing): ignored with a line.
    IgnoredMalformed(RangeError),
}

/// The preflight's refusal (an `Init` reason for `vtd_state_logic`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A malformed range scoped to a non-USB device.
    Range(RangeError),
    /// A range that reaches above the identity coverage.
    AboveIdentity,
    /// A scope or structure in another segment.
    Segment,
    /// In usable RAM that is already handed out, or overlapping an arena.
    Conflict,
}

/// The §5 preflight over every RMRR, in table order. `memory` classifies a
/// range; `arenas` are the half-open ranges of `dma_arena` and
/// `graphics_arena`.
pub fn preflight(
    rmrrs: &[RmrrFacts],
    memory: impl Fn(u64, u64) -> Memory,
    arenas: &[(u64, u64)],
) -> Result<Vec<RmrrLine>, (usize, Refusal)> {
    let mut lines = Vec::new();
    for (i, r) in rmrrs.iter().enumerate() {
        if r.segment != 0 {
            return Err((i, Refusal::Segment));
        }
        let (base, end) = match rmrr_range(r.base, r.limit) {
            Ok(range) => range,
            Err(e) if r.usb_only => {
                lines.push(RmrrLine::IgnoredMalformed(e));
                continue;
            }
            Err(e) => return Err((i, Refusal::Range(e))),
        };
        if end > IDENTITY_END {
            return Err((i, Refusal::AboveIdentity));
        }
        if arenas.iter().any(|&(a, b)| base < b && a < end) {
            return Err((i, Refusal::Conflict));
        }
        match memory(base, end) {
            Memory::Reserved => lines.push(RmrrLine::Kept { reserve: false }),
            Memory::UsableFree => lines.push(RmrrLine::Kept { reserve: true }),
            Memory::UsableAllocated => return Err((i, Refusal::Conflict)),
        }
    }
    Ok(lines)
}
