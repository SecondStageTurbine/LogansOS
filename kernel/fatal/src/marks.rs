// SPDX-License-Identifier: MPL-2.0
//! The write side of the two marks a fatal entry makes before anything else
//! (OT-134 note 22.3, "M1"). Their words live here so that the entry's path
//! to the reporter holds no panic edge in any code generation; the kernel's
//! `held::enter_unknown_gs` and `log::enter_terminal_trap` are thin wrappers
//! over these, and every reader stays where it was.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

/// `sync::held`'s state word (relay 973 F6). Bit 0: every CPU's per-CPU area
/// is wired. Above it, in steps of [`UNKNOWN_GS`]: the number of CPUs in a
/// handler that may have been entered with the user's GS base live.
pub static HELD_STATE: AtomicU32 = AtomicU32::new(0);
/// One CPU in such a handler.
pub const UNKNOWN_GS: u32 = 2;

/// A handler that may run with the user's GS base live, first thing: from
/// then on no lock reads GS. Never undone (the handler halts).
#[inline(never)]
pub fn enter_unknown_gs() {
    HELD_STATE.fetch_add(UNKNOWN_GS, Ordering::AcqRel);
}

/// B-38 (relay 1061 open 2): how many CPUs the terminal table names.
pub const TERMINAL_SLOTS: usize = 8;
/// CPUs in a terminal trap, by APIC id plus one. Past the table's end every
/// CPU counts as terminal (`TERMINAL_TRAPS > TERMINAL_SLOTS`).
pub static TERMINAL_TRAP_CPUS: [AtomicU32; TERMINAL_SLOTS] =
    [const { AtomicU32::new(0) }; TERMINAL_SLOTS];
/// Terminal traps entered, never decremented.
pub static TERMINAL_TRAPS: AtomicUsize = AtomicUsize::new(0);

/// An NMI or a fatal kernel trap, before it prints: this CPU's log lines
/// only stage from here. Lock-free, no GS. `id` is the CPU's identity
/// ([`crate::cpu::apic_id`]).
#[inline(never)]
pub fn enter_terminal_trap(id: u32) {
    let n = TERMINAL_TRAPS.fetch_add(1, Ordering::AcqRel);
    if n < TERMINAL_SLOTS {
        TERMINAL_TRAP_CPUS[n & (TERMINAL_SLOTS - 1)].store(id.wrapping_add(1), Ordering::Release);
    }
}

/// OT-134 F0a's machine-wide flag: a fatal report has begun, and no CPU
/// starts a flush of the log sink. Set by the machine-fatal entries (not by
/// the terminal NMI, which halts one CPU only).
pub static FATAL_REPORT: AtomicBool = AtomicBool::new(false);

/// A machine-fatal entry, before it reports. One store; no lock, no GS.
#[inline(never)]
pub fn fatal_report_begins() {
    FATAL_REPORT.store(true, Ordering::Release);
}
