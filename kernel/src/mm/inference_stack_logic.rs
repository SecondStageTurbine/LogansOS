// SPDX-License-Identifier: MPL-2.0
//! B1c (F5): the pure arithmetic of the dedicated real-LM inference stack —
//! its layout, guard classification, canary and high-water scan. Kernel-free
//! and host-tested (`tools/module-reclaim-logic-tests` mounts it by `#[path]`).
//!
//! Layout, from low to high addresses, starting at a 2 MiB-aligned `region`:
//!
//! ```text
//! region            region+GUARD_LOW        +SIZE                  region+REGION_LEN
//! | low guard (64 KiB unmapped) | stack (mapped, 4 KiB pages) | high guard (4 KiB unmapped) |
//! ```
//!
//! The stack grows down from `stack_top()`; overflowing it touches the low
//! guard, and the CPU cannot push the `#PF` frame onto that same unmapped
//! page, so the fault escalates to `#DF`, which runs on its own IST stack.

/// Bytes of usable stack: the depth the real-brain forward has always run
/// with (the 256 KiB thread stack of the real-brain test builds).
pub const SIZE: u64 = 256 * 1024;
/// Where the stack sits in its region: how much unmapped address space lies
/// below it. Address space only — nothing backs it. Two layouts exist so
/// that both are host-tested whichever one a kernel is built with.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Layout {
    pub guard_low: u64,
}

/// 64 KiB below the stack, not one page: the kernel target emits no stack
/// probes, so a single frame larger than the guard could step over it.
pub const NARROW: Layout = Layout {
    guard_low: 64 * 1024,
};
/// OT-129 rung 2b.3: 1 MiB below the stack. The signature verifier's
/// largest frame is 43,640 B, too near 64 KiB to rest on; the build bounds
/// the largest untouched gap between stack accesses against this extent.
pub const WIDE: Layout = Layout {
    guard_low: 1024 * 1024,
};
/// The layout this kernel is built with: wide with `signed-install` (which
/// turns `inference-stack-wide-guard` on), otherwise the one every other
/// build has always had.
pub const LAYOUT: Layout = if cfg!(feature = "inference-stack-wide-guard") {
    WIDE
} else {
    NARROW
};

impl Layout {
    /// The whole reserved virtual span.
    pub const fn region_len(self) -> u64 {
        self.guard_low + SIZE + GUARD_HIGH
    }

    /// The lowest mapped stack byte.
    pub const fn stack_bottom(self, region: u64) -> u64 {
        region + self.guard_low
    }

    /// One past the highest mapped stack byte.
    pub const fn stack_top(self, region: u64) -> u64 {
        region + self.guard_low + SIZE
    }

    /// Classify `addr` against the unmapped extents of the region at
    /// `region` (0: no stack mapped).
    pub const fn guard_hit(self, region: u64, addr: u64) -> Option<GuardHit> {
        if region == 0 {
            return None;
        }
        if addr >= region && addr < region + self.guard_low {
            return Some(GuardHit::Low);
        }
        let high = region + self.guard_low + SIZE;
        if addr >= high && addr < high + GUARD_HIGH {
            return Some(GuardHit::High);
        }
        None
    }

    /// Candidate region bases: see [`region_candidates`].
    pub fn region_candidates(self, heap_lo: u64, heap_hi: u64, image_lo: u64) -> [Option<u64>; 3] {
        let len = self.region_len();
        let above = heap_hi
            .checked_add(GAP)
            .and_then(|a| a.checked_add(ALIGN - 1))
            .map(|a| a & !(ALIGN - 1))
            .filter(|a| a.checked_add(len).is_some());
        let below = |lo: u64| {
            lo.checked_sub(GAP)
                .and_then(|b| b.checked_sub(len))
                .map(|b| b & !(ALIGN - 1))
        };
        [above, below(heap_lo), below(image_lo)]
    }
}

/// Unmapped address space below the stack, in this kernel's layout.
pub const GUARD_LOW: u64 = LAYOUT.guard_low;
/// One unmapped page above the stack (an underflow past the top).
pub const GUARD_HIGH: u64 = 4096;
/// The whole reserved virtual span.
pub const REGION_LEN: u64 = LAYOUT.region_len();
/// The canary occupies the lowest mapped bytes of the stack.
pub const CANARY_LEN: usize = 64;
pub const CANARY_BYTE: u8 = 0xC5;
/// Every byte above the canary is filled with this before each call, so the
/// deepest byte the call wrote is the lowest byte that is no longer `FILL_BYTE`.
pub const FILL_BYTE: u8 = 0x5A;

/// Region alignment, and the unmapped gap kept between the region and the
/// heap or kernel image beside it.
pub const ALIGN: u64 = 2 * 1024 * 1024;
pub const GAP: u64 = 2 * 1024 * 1024;

/// Candidate region bases, in preference order: above the heap; below the
/// heap (the heap sits under the kernel image); below the kernel image
/// (KASLR near the canonical ceiling: the heap sits directly above the
/// image and runs to the top, so neither heap-side slot fits). `None` is a
/// slot that wraps the address space. The caller still checks each slot
/// against the live page tables, the image, the heap and the HHDM.
pub fn region_candidates(heap_lo: u64, heap_hi: u64, image_lo: u64) -> [Option<u64>; 3] {
    LAYOUT.region_candidates(heap_lo, heap_hi, image_lo)
}

/// The lowest mapped stack byte.
pub const fn stack_bottom(region: u64) -> u64 {
    LAYOUT.stack_bottom(region)
}

/// One past the highest mapped stack byte: the initial `rsp` (16-aligned).
pub const fn stack_top(region: u64) -> u64 {
    LAYOUT.stack_top(region)
}

/// Which guard page (if any) an address falls in.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum GuardHit {
    /// The low guard: a stack overflow.
    Low,
    /// The high guard: an underflow (a return or pop past the top).
    High,
}

/// Classify `addr` against the guard pages of the region at `region`.
/// `region == 0` means no inference stack was mapped.
pub const fn guard_hit(region: u64, addr: u64) -> Option<GuardHit> {
    LAYOUT.guard_hit(region, addr)
}

/// Is the canary (the lowest `CANARY_LEN` bytes of `stack`) intact?
pub fn canary_intact(stack: &[u8]) -> bool {
    stack.len() >= CANARY_LEN && stack[..CANARY_LEN].iter().all(|&b| b == CANARY_BYTE)
}

/// Bytes of stack used by the call: from the top down to the lowest byte that
/// no longer holds `FILL_BYTE` (the canary region counts as used only if it
/// was overwritten). `stack` is the whole mapped stack, lowest byte first.
pub fn depth_used(stack: &[u8]) -> usize {
    let mut lowest = stack.len();
    for (i, &b) in stack.iter().enumerate() {
        let expected = if i < CANARY_LEN {
            CANARY_BYTE
        } else {
            FILL_BYTE
        };
        if b != expected {
            lowest = i;
            break;
        }
    }
    stack.len() - lowest
}

/// Prepare `stack` (lowest byte first) for a call: canary, then fill.
pub fn prepare(stack: &mut [u8]) {
    let canary = CANARY_LEN.min(stack.len());
    stack[..canary].fill(CANARY_BYTE);
    stack[canary..].fill(FILL_BYTE);
}
