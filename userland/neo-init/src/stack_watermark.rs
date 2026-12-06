// SPDX-License-Identifier: MPL-2.0
//! Test only (`wm-stack-watermark`): how deep neo-init's stack has been.
//!
//! The WM runs on its process's first thread, whose stack is the kernel's
//! fixed window `[USER_STACK_TOP - USER_STACK_SIZE, USER_STACK_TOP)`
//! (`kernel/src/sched/process.rs`), with an unmapped guard page below it.
//! In a debug build its session loop alone took most of those 64 KiB, and a
//! client ending in a login session faulted at the guard page. [`paint`],
//! first thing at `_start`, fills the unused stack below the current
//! pointer with a pattern; [`high_water`] later finds the lowest word that
//! no longer holds it. `login_terminal_lock` fails above its margin, so the
//! loop's frames can't grow back towards the guard page unnoticed.

/// `kernel/src/sched/process.rs`: `USER_STACK_TOP` and `USER_STACK_SIZE`.
const STACK_TOP: usize = 0x0000_7fff_ffff_f000;
const STACK_SIZE: usize = 64 * 1024;
const PATTERN: u64 = 0x5741_5445_524d_4b21;
/// Left alone below the pointer at `_start` (this function's own frame).
const SLACK: usize = 1024;

/// Fill `[bottom, sp - SLACK)` with the pattern.
pub fn paint() {
    let sp: usize;
    // SAFETY: reads the stack pointer; no memory is touched.
    unsafe { core::arch::asm!("mov {}, rsp", out(reg) sp, options(nomem, nostack)) };
    let bottom = STACK_TOP - STACK_SIZE;
    let end = (sp - SLACK) & !7;
    let mut at = bottom;
    while at < end {
        // SAFETY: `[bottom, end)` is this thread's own stack, below every
        // live frame (`SLACK` under the pointer at `_start`), and mapped.
        unsafe { (at as *mut u64).write_volatile(PATTERN) };
        at += 8;
    }
}

/// The deepest the stack has been since [`paint`], in bytes from its top.
pub fn high_water() -> usize {
    let mut at = STACK_TOP - STACK_SIZE;
    // SAFETY: as in `paint`: the stack's own pages, read only.
    while at < STACK_TOP && unsafe { (at as *const u64).read_volatile() } == PATTERN {
        at += 8;
    }
    STACK_TOP - at
}
