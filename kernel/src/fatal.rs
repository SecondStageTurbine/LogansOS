// SPDX-License-Identifier: MPL-2.0
//! OT-134 F0b: the kernel's side of the closed fatal reporter (`neo-fatal`).
//!
//! A fatal entry hands the reporter a record and the kernel's own words as
//! plain references (the claim word the panic shares, the CPU registration
//! table). Nothing handed over is ever called. Everything the entry does
//! from that call on is in the `neo-fatal` crate, which is built so that the
//! stack-depth gate can read it as one closed chain (see its `Cargo.toml`).

use core::sync::atomic::AtomicU32;

use x86_64::structures::idt::InterruptStackFrame;

pub use neo_fatal::entry::{MARK_MACHINE_FATAL, MARK_TERMINAL, MARK_UNKNOWN_GS};
pub use neo_fatal::{Kind, Record};

// The reporter reads the CPU's frame as five 64-bit slots.
const _: () = assert!(core::mem::size_of::<InterruptStackFrame>() == 40);
const _: () = assert!(neo_fatal::cpu::MAX_CPUS == crate::arch::x86_64::per_cpu::MAX_CPUS);

/// The marks every machine-fatal entry makes, less what this build has
/// compiled out (#271's kill-switch).
pub const MARKS_ALL: u8 = MARKS_TERMINAL | MARK_MACHINE_FATAL | MARK_UNKNOWN_GS;
/// #271's terminal mark, unless its kill-switch is on.
pub const MARKS_TERMINAL: u8 = if cfg!(feature = "sink-gate-stage-off") {
    0
} else {
    MARK_TERMINAL
};

/// The claim word the panic shares: serial B0's, or the progress console's.
/// A build with neither (`serial-panic-blocking` without the console) has
/// no panic claim; the reporter then claims a word of its own.
fn claim_word() -> &'static AtomicU32 {
    #[cfg(serial_b0)]
    {
        crate::drivers::console::serial::panic_claim_word()
    }
    #[cfg(feature = "fb-progress-console")]
    {
        crate::drivers::fb::progress::panic_claim_word()
    }
    #[cfg(not(any(serial_b0, feature = "fb-progress-console")))]
    {
        static OWN: AtomicU32 = AtomicU32::new(neo_fatal::NO_OWNER);
        &OWN
    }
}

/// The kernel's words, for the reporter.
#[inline(always)]
pub fn env() -> neo_fatal::Env<'static> {
    neo_fatal::Env {
        claim: claim_word(),
        table: crate::arch::x86_64::apic::lapic_id_table(),
    }
}

/// A fatal CPU trap. Never returns.
#[inline(always)]
#[allow(clippy::too_many_arguments)] // the fields of one record
pub fn trap(
    kind: Kind,
    what: &'static str,
    vector: u32,
    sf: &InterruptStackFrame,
    error_code: Option<u64>,
    cr2: Option<u64>,
    marks: u8,
    claims: bool,
) -> ! {
    neo_fatal::trap(
        &neo_fatal::Trap {
            kind,
            what,
            vector,
            frame: sf as *const InterruptStackFrame as *const u64,
            error_code,
            cr2,
            marks,
            claims,
        },
        &env(),
    )
}

/// A fatal stop with a record the caller built. Never returns.
#[inline(always)]
pub fn stop(marks: u8, record: &Record) -> ! {
    neo_fatal::stop(marks, record, &env())
}

/// Boot, before the first trap can be taken: the kernel's load address,
/// for `link_rip`.
pub fn init() {
    // Test kernels: the scenario's name, for the reporter's verdict line.
    #[cfg(feature = "neo-test")]
    neo_fatal::test_tail::set_scenario(crate::test_harness::scenario_name());
    if let Some((_, virt)) = crate::executable_address() {
        neo_fatal::entry::set_load_slide(virt, KERNEL_LINK_BASE);
    }
}

/// Where the kernel is linked (`linker.ld`).
pub const KERNEL_LINK_BASE: u64 = 0xffff_ffff_8000_0000;
