// SPDX-License-Identifier: MPL-2.0
//! DMAR device scopes, segments and RMRR ranges, kept for OT-132
//! (`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md` §5), and the RMRR
//! preflight that runs before any `TE` write.
//!
//! Pure and kernel-free: `tools/vtd-state-logic-tests` path-includes this file
//! and asserts it against a hand-laid DMAR table (the byte-oracle rule). The
//! one thing a scope needs from the live machine, the secondary and
//! subordinate bus numbers of a bridge on the path, comes in through a
//! closure, so a path the kernel can't walk is kept as `Unresolved`.
//!
//! **Layout** (VT-d specification §8.3, §8.4, §8.3.1; the same offsets as
//! `dmar_logic.rs` and the audio admission check):
//! - DRHD: type, length, flags at 4 (bit 0 `INCLUDE_PCI_ALL`), size at 5,
//!   segment at 6, register base at 8, scopes from 16.
//! - RMRR: type, length, reserved at 4, segment at 6, base at 8, inclusive
//!   limit at 16, scopes from 24.
//! - A device scope: type (1 endpoint, 2 bridge, 3 I/O APIC, 4 HPET,
//!   5 ACPI namespace), length, two reserved bytes, enumeration id, start
//!   bus, then one `(device, function)` pair per hop.

extern crate alloc;

use alloc::vec::Vec;

/// A PCI function on segment 0.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Bdf {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
}

impl Bdf {
    pub const fn new(bus: u8, device: u8, function: u8) -> Self {
        Bdf {
            bus,
            device,
            function,
        }
    }
}

/// One device scope, after the path walk.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// An endpoint function.
    Endpoint(Bdf),
    /// A bridge and every bus behind it, `secondary..=subordinate`.
    Bridge {
        bridge: Bdf,
        secondary: u8,
        subordinate: u8,
    },
    /// An I/O APIC, HPET or namespace scope: not a PCI requester.
    NotPci,
    /// A path through a bridge we couldn't walk, or a malformed entry.
    Unresolved,
}

impl Scope {
    /// Whether this scope names `bdf`, directly or behind its bridge.
    pub const fn names(&self, bdf: Bdf) -> bool {
        match *self {
            Scope::Endpoint(b) => {
                b.bus == bdf.bus && b.device == bdf.device && b.function == bdf.function
            }
            Scope::Bridge {
                secondary,
                subordinate,
                ..
            } => bdf.bus >= secondary && bdf.bus <= subordinate,
            Scope::NotPci | Scope::Unresolved => false,
        }
    }
}

pub const SCOPE_ENDPOINT: u8 = 1;
pub const SCOPE_BRIDGE: u8 = 2;
pub const DRHD_SCOPES_OFFSET: usize = 16;
pub const RMRR_SCOPES_OFFSET: usize = 24;
const SCOPE_HEADER_LEN: usize = 6;

/// Reads a bridge's `(secondary, subordinate)` bus numbers, or `None` if the
/// function isn't a bridge we can read.
pub trait BusLookup {
    fn bridge_buses(&self, bridge: Bdf) -> Option<(u8, u8)>;
}

impl<F: Fn(Bdf) -> Option<(u8, u8)>> BusLookup for F {
    fn bridge_buses(&self, bridge: Bdf) -> Option<(u8, u8)> {
        self(bridge)
    }
}

/// Walk one scope's path: every hop but the last is a bridge whose secondary
/// bus carries the next hop.
fn walk(start_bus: u8, path: &[u8], buses: &impl BusLookup) -> Option<Bdf> {
    let hops = path.len() / 2;
    let mut bus = start_bus;
    for h in 0..hops {
        let bdf = Bdf::new(bus, path[2 * h], path[2 * h + 1]);
        if bdf.device > 31 || bdf.function > 7 {
            return None;
        }
        if h + 1 == hops {
            return Some(bdf);
        }
        bus = buses.bridge_buses(bdf)?.0;
    }
    None
}

/// Every scope in `scopes` (a structure's bytes from its first scope on). A
/// malformed entry ends the list with `Unresolved`, since what follows can't
/// be trusted.
pub fn parse_scopes(scopes: &[u8], buses: &impl BusLookup) -> Vec<Scope> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < scopes.len() {
        if at + SCOPE_HEADER_LEN > scopes.len() {
            out.push(Scope::Unresolved);
            break;
        }
        let kind = scopes[at];
        let len = scopes[at + 1] as usize;
        if len < SCOPE_HEADER_LEN
            || at + len > scopes.len()
            || !(len - SCOPE_HEADER_LEN).is_multiple_of(2)
        {
            out.push(Scope::Unresolved);
            break;
        }
        let start_bus = scopes[at + 5];
        let path = &scopes[at + SCOPE_HEADER_LEN..at + len];
        out.push(match kind {
            SCOPE_ENDPOINT => {
                walk(start_bus, path, buses).map_or(Scope::Unresolved, Scope::Endpoint)
            }
            SCOPE_BRIDGE => match walk(start_bus, path, buses) {
                Some(bridge) => match buses.bridge_buses(bridge) {
                    Some((secondary, subordinate)) if secondary <= subordinate => Scope::Bridge {
                        bridge,
                        secondary,
                        subordinate,
                    },
                    _ => Scope::Unresolved,
                },
                None => Scope::Unresolved,
            },
            _ => Scope::NotPci,
        });
        at += len;
    }
    out
}

fn rd_u16(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*b.get(off)?, *b.get(off + 1)?]))
}

fn rd_u64(b: &[u8], off: usize) -> Option<u64> {
    let bytes = b.get(off..off + 8)?;
    let mut a = [0u8; 8];
    a.copy_from_slice(bytes);
    Some(u64::from_le_bytes(a))
}

/// A remapping unit, with what it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drhd {
    pub segment: u16,
    pub include_all: bool,
    pub base: u64,
    pub scopes: Vec<Scope>,
}

/// A reserved-memory region, with who uses it. `limit` is inclusive, as the
/// table gives it; nothing here assumes it is well formed (see
/// [`rmrr_range`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rmrr {
    pub segment: u16,
    pub base: u64,
    pub limit: u64,
    pub scopes: Vec<Scope>,
}

/// One DRHD structure's bytes (header included), or `None` if too short.
pub fn parse_drhd(bytes: &[u8], buses: &impl BusLookup) -> Option<Drhd> {
    if bytes.len() < DRHD_SCOPES_OFFSET {
        return None;
    }
    Some(Drhd {
        segment: rd_u16(bytes, 6)?,
        include_all: bytes[4] & 1 != 0,
        base: rd_u64(bytes, 8)?,
        scopes: parse_scopes(&bytes[DRHD_SCOPES_OFFSET..], buses),
    })
}

/// One RMRR structure's bytes (header included), or `None` if too short.
pub fn parse_rmrr(bytes: &[u8], buses: &impl BusLookup) -> Option<Rmrr> {
    if bytes.len() < RMRR_SCOPES_OFFSET {
        return None;
    }
    Some(Rmrr {
        segment: rd_u16(bytes, 6)?,
        base: rd_u64(bytes, 8)?,
        limit: rd_u64(bytes, 16)?,
        scopes: parse_scopes(&bytes[RMRR_SCOPES_OFFSET..], buses),
    })
}

/// Which unit covers `bdf` on segment 0: the first unit whose scopes name it,
/// else the first `INCLUDE_PCI_ALL` unit (the specification lists those
/// last). `None` if none does.
pub fn covering_unit(units: &[Drhd], bdf: Bdf) -> Option<usize> {
    units
        .iter()
        .position(|u| u.segment == 0 && !u.include_all && u.scopes.iter().any(|s| s.names(bdf)))
        .or_else(|| units.iter().position(|u| u.segment == 0 && u.include_all))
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

/// The §5 preflight over every RMRR, in table order. `is_usb` says whether a
/// function is a USB host controller; `memory` classifies a range; `arenas`
/// are the half-open ranges of `dma_arena` and `graphics_arena`. An RMRR with
/// an unresolved scope is treated as naming a non-USB device (fail closed).
pub fn preflight(
    rmrrs: &[Rmrr],
    is_usb: impl Fn(Bdf) -> bool,
    memory: impl Fn(u64, u64) -> Memory,
    arenas: &[(u64, u64)],
) -> Result<Vec<RmrrLine>, (usize, Refusal)> {
    let mut lines = Vec::new();
    for (i, r) in rmrrs.iter().enumerate() {
        if r.segment != 0 {
            return Err((i, Refusal::Segment));
        }
        let usb_only = r.scopes.iter().all(|s| match s {
            Scope::Endpoint(b) => is_usb(*b),
            Scope::NotPci => true,
            Scope::Bridge { .. } | Scope::Unresolved => false,
        });
        let (base, end) = match rmrr_range(r.base, r.limit) {
            Ok(range) => range,
            Err(e) if usb_only => {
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
