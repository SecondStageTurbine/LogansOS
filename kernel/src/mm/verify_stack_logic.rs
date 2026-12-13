// SPDX-License-Identifier: MPL-2.0
//! OT-129 rung 2b.3: the pure arithmetic of the signature-verification
//! stack: its layout, where it may be mapped, guard classification, the
//! canary and the high-water scan. Kernel-free and host-tested
//! (`tools/module-reclaim-logic-tests` mounts it by `#[path]`).
//!
//! Layout, from low to high addresses, starting at a 2 MiB-aligned `region`:
//!
//! ```text
//! region          region+GUARD_LOW       +SIZE              region+REGION_LEN
//! | unmapped (1 MiB) | stack (mapped, 4 KiB pages) | unmapped (4 KiB) |
//! ```
//!
//! The kernel target emits no stack probes, so one guard page proves
//! nothing: a frame larger than the guard steps over it. The unmapped extent
//! below the stack is therefore 1 MiB of address space (no memory), and the
//! build shows the largest single frame in the image is below that.

/// Bytes of usable stack. The verifier refuses to start with less than
/// 176 KiB below its entry (`signed_manifest_core::verify`), and no
/// interrupt frame lands here (the runner keeps interrupts off).
pub const SIZE: u64 = 192 * 1024;
/// Unmapped address space below the stack.
pub const GUARD_LOW: u64 = 1024 * 1024;
/// One unmapped page above the stack.
pub const GUARD_HIGH: u64 = 4096;
/// The whole reserved virtual span.
pub const REGION_LEN: u64 = GUARD_LOW + SIZE + GUARD_HIGH;
/// The canary occupies the lowest mapped bytes of the stack.
pub const CANARY_LEN: usize = 64;
pub const CANARY_BYTE: u8 = 0xA7;
/// Every byte above the canary holds this before a call, so the deepest
/// byte the call wrote is the lowest byte that no longer does.
pub const FILL_BYTE: u8 = 0x3C;

/// Region alignment, and the unmapped gap kept between the region and
/// whatever sits beside it.
pub const ALIGN: u64 = 2 * 1024 * 1024;
pub const GAP: u64 = 2 * 1024 * 1024;

/// The lowest canonical upper-half address.
const UPPER_HALF: u64 = 0xffff_8000_0000_0000;

/// A span of address space something else owns: `[lo, hi)`.
pub type Span = (u64, u64);

/// Does a region at `region` stay clear of every span in `occupied`, with
/// the gap on both sides, inside the canonical upper half?
pub fn fits(region: u64, occupied: &[Span]) -> bool {
    if region < UPPER_HALF || !region.is_multiple_of(ALIGN) {
        return false;
    }
    let Some(end) = region.checked_add(REGION_LEN) else {
        return false;
    };
    occupied.iter().all(|&(lo, hi)| {
        // Clear of `[lo - GAP, hi + GAP)`.
        end <= lo.saturating_sub(GAP) || region >= hi.saturating_add(GAP)
    })
}

/// Candidate region bases, in preference order: directly above each
/// occupied span, then directly below each. Only candidates that `fits`
/// accepts are returned; the caller still checks the live page tables.
pub fn region_candidates(occupied: &[Span]) -> impl Iterator<Item = u64> + '_ {
    let above = occupied.iter().filter_map(|&(_, hi)| {
        hi.checked_add(GAP)
            .and_then(|a| a.checked_add(ALIGN - 1))
            .map(|a| a & !(ALIGN - 1))
    });
    let below = occupied.iter().filter_map(|&(lo, _)| {
        lo.checked_sub(GAP)
            .and_then(|b| b.checked_sub(REGION_LEN))
            .map(|b| b & !(ALIGN - 1))
    });
    above.chain(below).filter(move |&r| fits(r, occupied))
}

/// The lowest mapped stack byte.
pub const fn stack_bottom(region: u64) -> u64 {
    region + GUARD_LOW
}

/// One past the highest mapped stack byte: the initial `rsp` (16-aligned).
pub const fn stack_top(region: u64) -> u64 {
    region + GUARD_LOW + SIZE
}

/// The lowest address the verifier may use: just above the canary.
pub const fn lowest_usable(region: u64) -> u64 {
    stack_bottom(region) + CANARY_LEN as u64
}

/// Which unmapped extent (if any) an address falls in.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum GuardHit {
    /// Below the stack: an overflow.
    Low,
    /// Above the stack: a return or pop past the top.
    High,
}

/// Classify `addr` against the unmapped extents of the region at `region`.
/// `region == 0` means the stack was never mapped.
pub const fn guard_hit(region: u64, addr: u64) -> Option<GuardHit> {
    if region == 0 {
        return None;
    }
    if addr >= region && addr < region + GUARD_LOW {
        return Some(GuardHit::Low);
    }
    let high = region + GUARD_LOW + SIZE;
    if addr >= high && addr < high + GUARD_HIGH {
        return Some(GuardHit::High);
    }
    None
}

/// Is the canary (the lowest `CANARY_LEN` bytes of `stack`) intact?
pub fn canary_intact(stack: &[u8]) -> bool {
    stack.len() >= CANARY_LEN && stack[..CANARY_LEN] == [CANARY_BYTE; CANARY_LEN]
}

/// Prepare `stack` (lowest byte first) for a call: canary, then fill.
pub fn prepare(stack: &mut [u8]) {
    let canary = CANARY_LEN.min(stack.len());
    stack[..canary].fill(CANARY_BYTE);
    stack[canary..].fill(FILL_BYTE);
}

/// Bytes of stack the call used: from the top down to the lowest byte that
/// no longer holds what `prepare` put there. `stack` is the whole mapped
/// stack, lowest byte first.
///
/// It runs with interrupts off, so it compares whole blocks (a `memcmp`
/// each) and looks byte by byte only inside the first block that differs.
pub fn depth_used(stack: &[u8]) -> usize {
    const BLOCK: usize = 1024;
    const FILL: [u8; BLOCK] = [FILL_BYTE; BLOCK];
    let canary = CANARY_LEN.min(stack.len());
    if let Some(i) = stack[..canary].iter().position(|&b| b != CANARY_BYTE) {
        return stack.len() - i;
    }
    let mut at = canary;
    while at < stack.len() {
        let end = (at + BLOCK).min(stack.len());
        let block = &stack[at..end];
        if block != &FILL[..block.len()] {
            let i = block
                .iter()
                .position(|&b| b != FILL_BYTE)
                .unwrap_or(block.len());
            return stack.len() - (at + i);
        }
        at = end;
    }
    0
}

/// The masked-section budget in TSC cycles: `ms` milliseconds at `tsc_hz`.
/// `None` when the rate is unknown; nothing is then asserted from it.
pub const fn budget_cycles(tsc_hz: u64, ms: u64) -> Option<u64> {
    if tsc_hz == 0 {
        return None;
    }
    Some((tsc_hz / 1000).saturating_mul(ms))
}
