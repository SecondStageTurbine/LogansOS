// SPDX-License-Identifier: MPL-2.0
//! Kernel thread stacks: the canary's two checks, and what happens when one
//! finds it damaged. The pattern and its test are `stack_canary_logic`.
//!
//! **Where it is looked at.**
//! - At every context switch, for the thread being switched out
//!   ([`at_switch`]), under the scheduler lock the switch already holds.
//! - At the top of the timer interrupt's handler, for the thread this CPU
//!   is running ([`in_timer`]). That one runs in interrupt context: it
//!   takes no lock, reads three per-CPU words and the canary, and prints
//!   nothing unless the canary is damaged.
//!
//! **What a damaged canary does.** The machine stops: a panic that names
//! the thread, its stack's bounds and the damaged word. The stack that
//! overflowed is the one the check is running on, so the panic does not
//! run there: [`overflowed`] first moves to this CPU's timer interrupt
//! stack (`gdt.rs`, 20 KiB, static). That stack is free at both sites:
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
        overflowed(Site::Switch, floor, prev.id.0, prev.name, index, value);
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
        overflowed(
            Site::Timer,
            floor,
            id,
            per_cpu::current_name(),
            index,
            value,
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

/// What [`report`] needs, passed through the stack switch by address: it
/// lives on the overflowed stack, above the frames that got there, and is
/// only read.
struct Found {
    site: Site,
    floor: u64,
    id: u64,
    name: &'static str,
    index: usize,
    value: u128,
}

/// The canary is damaged: leave this stack, then panic.
#[cold]
#[inline(never)]
fn overflowed(site: Site, floor: u64, id: u64, name: &'static str, index: usize, value: u128) -> ! {
    let found = Found {
        site,
        floor,
        id,
        name,
        index,
        value,
    };
    let top = per_cpu::timer_stack_top();
    if top == 0 {
        // No per-CPU stack to go to (before trap init): report from here.
        report(&found);
    }
    // SAFETY: interrupts go off first, so nothing can enter on the timer
    // stack while this uses it; `top` is that stack's 16-aligned top, and
    // `report` never returns, so nothing is ever popped from it.
    unsafe {
        core::arch::asm!(
            "cli",
            "mov rsp, {top}",
            "call {report}",
            "ud2",
            top = in(reg) top,
            report = sym report,
            in("rdi") &raw const found,
            options(noreturn),
        );
    }
}

extern "C" fn report(found: &Found) -> ! {
    panic!(
        "kernel thread stack overflow: thread {} '{}' stack {:#x}..{:#x}: canary word {} at {:#x} holds {:#034x} (seen {})",
        found.id,
        found.name,
        found.floor,
        found.floor + STACK_SIZE as u64,
        found.index,
        found.floor + (found.index as u64) * 16,
        found.value,
        match found.site {
            Site::Switch => "at a context switch",
            Site::Timer => "in the timer interrupt",
        }
    );
}
