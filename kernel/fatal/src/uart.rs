// SPDX-License-Identifier: MPL-2.0
//! COM1 without a lock (OT-134 note 22.2): a second handle on the port, as
//! the panic owner already uses, with a **bounded** wait for the
//! transmitter. A byte whose wait runs out is dropped and counted.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const COM1: u16 = 0x3f8;
const LSR: u16 = COM1 + 5;
const LSR_THRE: u8 = 0x20;
/// Polls of the line status register per byte. At 115,200 baud a byte takes
/// about 87 microseconds; a port read is at least a few hundred
/// nanoseconds on hardware, so this is far more than one byte's time and
/// far less than a wait.
pub const POLLS_PER_BYTE: u32 = 200_000;

/// The UART answered at init (`serial::init`): writes are only tried then.
static READY: AtomicBool = AtomicBool::new(false);
/// Bytes dropped because the transmitter did not become ready in time, or
/// because the port is not usable.
static DROPPED: AtomicU32 = AtomicU32::new(0);
/// Test kernels: the transmitter never reads as ready (22.7 group 5).
static NEVER_READY: AtomicBool = AtomicBool::new(false);

/// The kernel's serial init: the port is initialized and present.
pub fn set_ready() {
    READY.store(true, Ordering::Release);
}

/// Test kernels: make every readiness poll fail (`true`), or stop doing so.
pub fn set_never_ready_for_test(never: bool) {
    NEVER_READY.store(never, Ordering::Release);
}

/// Bytes dropped so far.
pub fn dropped() -> u32 {
    DROPPED.load(Ordering::Acquire)
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn inb(port: u16) -> u8 {
    let value: u8;
    // SAFETY: a port read; no memory, no stack.
    unsafe {
        core::arch::asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack, preserves_flags))
    };
    value
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn outb(port: u16, value: u8) {
    // SAFETY: a port write to the UART's transmit register.
    unsafe {
        core::arch::asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags))
    };
}

#[cfg(not(target_arch = "x86_64"))]
fn inb(_port: u16) -> u8 {
    LSR_THRE
}
#[cfg(not(target_arch = "x86_64"))]
fn outb(_port: u16, _value: u8) {}

/// One byte, or a counted drop.
#[inline(never)]
pub(crate) fn put_byte(byte: u8) {
    if !READY.load(Ordering::Acquire) {
        DROPPED.fetch_add(1, Ordering::AcqRel);
        return;
    }
    let never = NEVER_READY.load(Ordering::Acquire);
    let mut polls = 0u32;
    while polls < POLLS_PER_BYTE {
        if !never && inb(LSR) & LSR_THRE != 0 {
            outb(COM1, byte);
            return;
        }
        // 22.7 group 5's control: wait for the transmitter for ever.
        polls = polls.wrapping_add(if cfg!(feature = "uart-unbounded-poll") {
            0
        } else {
            1
        });
    }
    DROPPED.fetch_add(1, Ordering::AcqRel);
}
