// SPDX-License-Identifier: MPL-2.0
//! OT-134 F0b: code a fatal entry runs, closed under the stack-depth gate.
//!
//! Rules for everything in this crate (the gate, `cargo xtask stack-depth`,
//! is what holds them):
//! - no call through a pointer: no `core::fmt`, no trait object, no closure
//!   passed on;
//! - no path to a panic: wrapping arithmetic, masked indices, no slicing;
//! - no lock, no GS, no allocation.
//!
//! The kernel hands its own words in as plain references. Nothing handed in
//! is ever called.
#![no_std]

// The profile override is what makes the above checkable: without it the
// library's atomic helpers keep their panic arms and every index its bounds
// check. `overflow-checks` and `opt-level` are set in the same block of the
// workspace Cargo.toml, which an xtask host test holds.
#[cfg(debug_assertions)]
compile_error!(
    "neo-fatal must be built with its profile override ([profile.dev.package.neo-fatal] in the \
     workspace Cargo.toml: opt-level 3, debug-assertions off, overflow-checks off)"
);

pub mod cpu;
pub mod entry;
pub mod marks;
pub mod record;
pub mod report;
pub mod screen;
pub mod slots;
pub mod test_tail;
pub mod uart;

pub use entry::{Trap, stop, trap};
pub use record::{Kind, Record};
pub use report::{Env, panic_walks, report};

use core::sync::atomic::{AtomicU32, Ordering};

/// The claim word's "nobody" value (serial B0's and the progress console's
/// `NO_PANIC`).
pub const NO_OWNER: u32 = u32::MAX;

/// How a fatal entry stands to the claim.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Claim {
    /// This CPU took it now.
    Won,
    /// This CPU already held it (an ordinary panic owned it and was
    /// interrupted).
    Held,
    /// Another CPU holds it.
    Lost,
}

/// One compare-exchange on the claim word the panic shares.
#[inline(never)]
pub fn claim(word: &AtomicU32, id: u32) -> Claim {
    match word.compare_exchange(NO_OWNER, id, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Claim::Won,
        Err(owner) if owner == id => Claim::Held,
        Err(_) => Claim::Lost,
    }
}

/// The reporter's halt: interrupts off, `hlt`, and back through the `cli`
/// (an NMI wakes a `hlt`). No call and no stack movement inside the loop.
#[inline(never)]
pub fn halt() -> ! {
    loop {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: stops this CPU; touches no memory and no stack.
        unsafe {
            core::arch::asm!("cli", "hlt", options(nomem, nostack))
        };
        #[cfg(not(target_arch = "x86_64"))]
        core::hint::spin_loop();
    }
}
