// SPDX-License-Identifier: MPL-2.0
//! A fatal entry's one call into this crate (OT-134 note 22.4): the marks
//! the entry makes before anything else, the record, the report. Everything
//! a fatal entry does from here is in this crate, so the stack-depth gate
//! reads one closed chain from this function to the halt.

use core::sync::atomic::{AtomicU64, Ordering};

use crate::record::{Kind, Record};
use crate::report::Env;
use crate::{cpu, marks};

/// Marks a fatal entry makes, in this order, before the report.
/// The terminal mark (#271): this CPU's log lines only stage.
pub const MARK_TERMINAL: u8 = 1 << 0;
/// The machine-fatal flag (F0a): no CPU starts a flush of the log sink.
pub const MARK_MACHINE_FATAL: u8 = 1 << 1;
/// The unknown-GS mark (#265): no lock reads GS.
pub const MARK_UNKNOWN_GS: u8 = 1 << 2;

/// "No vector" for [`Trap::vector`].
pub const NO_VECTOR: u32 = 0x100;

/// The kernel's load address and its link address, for `link_rip`. Zero
/// until the kernel publishes them: `link_rip` is then `rip`.
static LOAD_BASE: AtomicU64 = AtomicU64::new(0);
static LINK_BASE: AtomicU64 = AtomicU64::new(0);

/// Publish where the kernel was loaded and where it was linked, once.
pub fn set_load_slide(load_base: u64, link_base: u64) {
    LINK_BASE.store(link_base, Ordering::Relaxed);
    LOAD_BASE.store(load_base, Ordering::Release);
}

/// `rip` with the load slide removed (an address `objdump` of the kernel
/// shows). Unchanged below the load base, or before the slide is known.
pub fn link_rip(rip: u64) -> u64 {
    let load = LOAD_BASE.load(Ordering::Acquire);
    if load != 0 && rip >= load {
        LINK_BASE.load(Ordering::Relaxed).wrapping_add(rip - load)
    } else {
        rip
    }
}

/// A CPU trap, as its handler found it.
pub struct Trap {
    pub kind: Kind,
    /// The trap's fixed name.
    pub what: &'static str,
    /// The vector, or [`NO_VECTOR`].
    pub vector: u32,
    /// The CPU's five-word frame (`rip`, `cs`, `rflags`, `rsp`, `ss`), each
    /// a 64-bit slot as the CPU pushed it.
    pub frame: *const u64,
    pub error_code: Option<u64>,
    pub cr2: Option<u64>,
    /// Which of the `MARK_*` to make. Bits the kernel build has compiled
    /// out, or that the handler has already made, are left clear.
    pub marks: u8,
    /// Whether this entry stops the machine and so claims the output. False
    /// for the terminal NMI alone, which halts one CPU.
    pub claims: bool,
}

/// The marks, in the order every fatal entry makes them.
#[inline(never)]
pub fn mark(marks: u8) {
    if marks & MARK_TERMINAL != 0 {
        marks::enter_terminal_trap(cpu::apic_id());
    }
    if marks & MARK_MACHINE_FATAL != 0 {
        marks::fatal_report_begins();
    }
    if marks & MARK_UNKNOWN_GS != 0 {
        marks::enter_unknown_gs();
    }
}

/// A fatal CPU trap: mark, record, report. Never returns.
#[inline(never)]
pub fn trap(trap: &Trap, env: &Env<'_>) -> ! {
    mark(trap.marks);
    let mut record = Record::new(trap.kind).with_what(trap.what);
    if trap.vector != NO_VECTOR {
        record = record.with_vector(trap.vector as u8);
    }
    if !trap.frame.is_null() {
        // SAFETY: the CPU's frame on the handler's own stack (the caller's
        // contract).
        record = unsafe { frame_into(record, trap.frame) };
    }
    if let Some(error) = trap.error_code {
        record = record.with_error_code(error);
    }
    if let Some(cr2) = trap.cr2 {
        record = record.with_cr2(cr2);
    }
    if trap.claims {
        crate::report::report(&record, env)
    } else {
        crate::report::report_local(&record, env)
    }
}

/// `record` with the CPU's frame at `frame` and its `link_rip`.
///
/// # Safety
/// `frame` points at the five 64-bit slots the CPU pushed (`rip`, `cs`,
/// `rflags`, `rsp`, `ss`), on a stack that is mapped.
#[inline(never)]
pub unsafe fn frame_into(record: Record, frame: *const u64) -> Record {
    // SAFETY: the caller's contract.
    let (rip, cs, rflags, rsp, ss) = unsafe {
        (
            frame.read(),
            frame.add(1).read(),
            frame.add(2).read(),
            frame.add(3).read(),
            frame.add(4).read(),
        )
    };
    record
        .with_frame(rip, cs & 0xffff, rflags, rsp, ss & 0xffff)
        .with_link_rip(link_rip(rip))
}

/// A fatal stop that is not a CPU trap, or one whose record the caller
/// built: mark, report. Never returns.
#[inline(never)]
pub fn stop(marks: u8, record: &Record, env: &Env<'_>) -> ! {
    mark(marks);
    crate::report::report(record, env)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_rip_removes_the_slide_once_published() {
        // Before publication (this is the only test that publishes).
        assert_eq!(link_rip(0xffff_ffff_9000_1234), 0xffff_ffff_9000_1234);
        set_load_slide(0xffff_ffff_9000_0000, 0xffff_ffff_8000_0000);
        assert_eq!(link_rip(0xffff_ffff_9000_1234), 0xffff_ffff_8000_1234);
        // Below the load base: unchanged.
        assert_eq!(link_rip(0x1000), 0x1000);
    }
}
