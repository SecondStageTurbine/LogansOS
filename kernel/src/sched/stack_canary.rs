// SPDX-License-Identifier: MPL-2.0
//! Kernel thread stacks: the canary's two checks, and what happens when one
//! finds it damaged. The pattern and its test are `stack_canary_logic`.
//!
//! **Where it is looked at.**
//! - At every context switch, for the thread being switched out
//!   ([`at_switch`]), under the scheduler lock the switch already holds.
//! - At the top of the timer interrupt's handler, for the thread this CPU
//!   is running ([`in_timer`]). That one runs in interrupt context: it
//!   takes no lock, reads one per-CPU word and the canary, and prints
//!   nothing unless the canary is damaged.
//!
//! **What a damaged canary does.** The machine stops: a panic that names
//! the thread, its stack's bounds and the damaged word. The stack that
//! overflowed is the one the check is running on, so the panic does not
//! run there: [`overflowed`] first moves to this CPU's timer interrupt
//! stack (`gdt.rs`, 20 KiB, static), carrying what the panic prints in
//! registers, so that nothing is read from the overflowed stack once it is
//! left (relay 1043 F1). That stack is free at both sites:
//! the timer's entry stub left it for the interrupted stack before the
//! handler ran, and no second timer interrupt can arrive with interrupts
//! off, which the failure path makes sure of first.
//!
//! **What it does not do.** See `stack_canary_logic`: this detects after
//! the fact. Feature `kthread-stack-unchecked` removes all of it.

use super::stack_canary_logic as logic;
use super::thread::{STACK_SIZE, Thread};
use crate::arch::x86_64::per_cpu;

/// Where a damaged canary was seen.
#[derive(Copy, Clone)]
#[repr(u64)]
pub enum Site {
    Switch = 0,
    Timer = 1,
}

/// Every context switch, after the scheduler made `next` current and
/// before it switches stacks: check the thread going out, and publish the
/// one coming in for [`in_timer`].
#[inline]
pub fn at_switch(prev: &Thread, next: &Thread) {
    if let Some(floor) = prev.stack_floor()
        && let Some((index, value)) = damaged(floor)
    {
        overflowed(
            pack(Site::Switch, index, prev.name),
            floor,
            prev.id.0,
            prev.name.as_ptr(),
            value as u64,
            (value >> 64) as u64,
        );
    }
    per_cpu::set_current_stack(next.stack_floor().unwrap_or(0), next.name);
}

/// The timer interrupt's handler, first thing: the thread this CPU is
/// running. Lock-free; `floor` is 0 for a thread that owns no stack (the
/// adopted boot thread) and before the first switch.
#[inline]
pub fn in_timer() {
    let floor = per_cpu::current_stack_floor();
    if floor != 0
        && let Some((index, value)) = damaged(floor)
    {
        // Only now the thread's id and name: the passing path reads one
        // per-CPU word and the canary.
        let id = per_cpu::current_thread_id_relaxed();
        let name = per_cpu::current_name();
        overflowed(
            pack(Site::Timer, index, name),
            floor,
            id,
            name.as_ptr(),
            value as u64,
            (value >> 64) as u64,
        );
    }
}

/// The canary's highest damaged word, if any, for the stack at `floor`.
#[inline]
fn damaged(floor: u64) -> Option<(usize, u128)> {
    // SAFETY: `floor` is the base of a live kernel thread stack: the
    // outgoing thread's at a switch (the scheduler owns it), or the one
    // this CPU published at its last switch, which stays allocated while
    // it is current here. The canary words are only ever read after
    // creation (or damaged by an overflow, which is what this looks for).
    let low = unsafe { core::slice::from_raw_parts(floor as *const u128, logic::WORDS) };
    logic::first_damaged(low)
}

/// The site, the damaged word's index and the name's length in one word,
/// so that everything [`report`] prints fits the six argument registers.
#[inline]
fn pack(site: Site, index: usize, name: &'static str) -> u64 {
    site as u64 | (index as u64) << 8 | (name.len() as u64) << 16
}

/// The canary is damaged: leave this stack, then panic.
///
/// Six words, all in registers: nothing is passed on the stack that
/// overflowed, and [`report`] is handed values, not an address in it. The
/// name is `'static` data. This function's own frame is the last thing the
/// failure path puts on that stack.
#[cold]
#[inline(never)]
fn overflowed(
    packed: u64,
    floor: u64,
    id: u64,
    name: *const u8,
    value_low: u64,
    value_high: u64,
) -> ! {
    let top = per_cpu::timer_stack_top();
    if top == 0 {
        // No per-CPU stack to go to (before trap init): report from here.
        report(packed, floor, id, name, value_low, value_high);
    }
    // SAFETY: interrupts go off first, so nothing can enter on the timer
    // stack while this uses it; `top` is that stack's 16-aligned top, and
    // `report` never returns, so nothing is ever popped from it. The six
    // values are in the SysV argument registers when the stack changes.
    unsafe {
        core::arch::asm!(
            "cli",
            "mov rsp, {top}",
            "call {report}",
            "ud2",
            top = in(reg) top,
            report = sym report,
            in("rdi") packed,
            in("rsi") floor,
            in("rdx") id,
            in("rcx") name,
            in("r8") value_low,
            in("r9") value_high,
            options(noreturn),
        );
    }
}

/// Runs on the timer stack (or, before trap init, where the check ran).
/// Its arguments are values: it reads no memory of the overflowed stack.
extern "C" fn report(
    packed: u64,
    floor: u64,
    id: u64,
    name: *const u8,
    value_low: u64,
    value_high: u64,
) -> ! {
    // OT-134 F0b: the closed reporter. Its record carries both halves of
    // the canary's value, the site and the word's index; the stack's top
    // and the word's address are derived there from these scalars. The
    // machine-fatal mark first, as before.
    #[cfg(not(feature = "fatal-report-via-panic"))]
    {
        let record = crate::fatal::Record::new(crate::fatal::Kind::ThreadStackOverflow)
            .with_what("kernel thread stack overflow")
            .with_detail((packed & 0xffff) | (STACK_SIZE as u64) << 16)
            .with_extra([value_low, value_high, floor, id]);
        // SAFETY: `name` and its length (`packed >> 16`) are one
        // `&'static str`, taken apart by `pack` and its caller.
        let record = unsafe { record.with_name_parts(name, (packed >> 16) as usize) };
        crate::fatal::stop(crate::fatal::MARK_MACHINE_FATAL, &record)
    }
    #[cfg(feature = "fatal-report-via-panic")]
    report_via_panic(packed, floor, id, name, value_low, value_high)
}

/// F0a's path (the kill-switch `fatal-report-via-panic`).
#[cfg(feature = "fatal-report-via-panic")]
#[inline(always)]
fn report_via_panic(
    packed: u64,
    floor: u64,
    id: u64,
    name: *const u8,
    value_low: u64,
    value_high: u64,
) -> ! {
    let index = (packed >> 8) & 0xff;
    let len = (packed >> 16) as usize;
    // SAFETY: `name` and `len` are one `&'static str`, taken apart by
    // `pack` and its caller.
    let name = unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(name, len)) };
    // OT-134 F0: a stack has overflowed, in a switch or in the timer, with
    // whatever locks that code holds: the panic does no block I/O.
    #[cfg(not(feature = "fatal-report-flushes"))]
    crate::log::fatal_report_begins();
    let value = (value_high as u128) << 64 | value_low as u128;
    panic!(
        "kernel thread stack overflow: thread {} '{}' stack {:#x}..{:#x}: canary word {} at {:#x} holds {:#034x} (seen {})",
        id,
        name,
        floor,
        floor + STACK_SIZE as u64,
        index,
        floor + index * 16,
        value,
        if packed & 0xff == Site::Switch as u64 {
            "at a context switch"
        } else {
            "in the timer interrupt"
        }
    );
}
