// SPDX-License-Identifier: MPL-2.0
//! Where an ELF's loadable segments may lie (B-22).
//!
//! A user address space has three parts above the image (`kernel/src/mm/pmap.rs`
//! and `kernel/src/sched/process.rs` hold the constants):
//! - the heap window `[USER_HEAP_BASE, USER_HEAP_LIMIT)`, where every region,
//!   guarded region and borrowed buffer is placed by a cursor that only moves
//!   forward and never checks what is already there;
//! - the gap above it, left for the heap to grow into;
//! - the main thread's stack `[USER_STACK_TOP - USER_STACK_SIZE, USER_STACK_TOP)`,
//!   with an unmapped guard page below it and the page above it, up to the end
//!   of the user half.
//!
//! A segment in any of them would be overwritten by a later mapping (today
//! only a `debug_assert` notices) or would sit inside the stack's guard. So a
//! loadable segment must lie wholly below [`IMAGE_LIMIT`], which is
//! `USER_HEAP_BASE` (the kernel checks that the two agree, and that the stack
//! is above it). No product mapping is placed at a fixed address below it:
//! the test fixtures that map fixed pages (`ABI_PROBE_VA`, `ADMISSION_KILL_VA`)
//! build processes that load no ELF.
//!
//! Pure arithmetic, no kernel types: the host KAT
//! (`tools/elf-range-tests`) runs it unchanged.

/// The first address no loadable segment may touch: `USER_HEAP_BASE`.
pub const IMAGE_LIMIT: u64 = 0x0000_4000_0000_0000;

/// The end of the user half.
pub const USER_HALF_LIMIT: u64 = 0x0000_8000_0000_0000;

const PAGE: u64 = 0x1000;

/// Why a segment's range is refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RangeError {
    /// The range wraps, or reaches past the user half (today's
    /// `SegmentInKernelHalf`).
    OutsideUserHalf,
    /// The range reaches `IMAGE_LIMIT` or above: the heap window, the gap or
    /// the stack and its guards (B-22).
    Reserved,
}

/// The page-aligned range `[start, end)` a segment at `vaddr` of `memsz`
/// bytes maps, if it lies wholly in the image part of the user half.
pub fn segment_pages(vaddr: u64, memsz: u64) -> Result<(u64, u64), RangeError> {
    let byte_end = vaddr
        .checked_add(memsz)
        .ok_or(RangeError::OutsideUserHalf)?;
    if vaddr >= USER_HALF_LIMIT || byte_end > USER_HALF_LIMIT {
        return Err(RangeError::OutsideUserHalf);
    }
    let start = vaddr & !(PAGE - 1);
    // Cannot overflow: byte_end <= USER_HALF_LIMIT.
    let end = (byte_end + PAGE - 1) & !(PAGE - 1);
    if end > IMAGE_LIMIT || start >= IMAGE_LIMIT {
        return Err(RangeError::Reserved);
    }
    Ok((start, end))
}
