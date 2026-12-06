// SPDX-License-Identifier: MPL-2.0
//! OT-tick-1 (`tick_preempt_ring3`, relay 381): a role per spawn, read from
//! the channel at handle 0.
//!
//! - **1, a spinner:** spins in ring 3 forever with no syscall, the shape of
//!   an idle WM or Arthur without `desktop-park`. neo-init kills it.
//! - **2, the compute process:** for [`RUN_NS`] of the monotonic clock,
//!   reads the time-stamp counter in a tight loop and keeps the worst gap
//!   between two consecutive reads: how long the process went without the
//!   CPU. It sends 24 bytes, little-endian: the worst gap in ns, the number of
//!   reads, and the calibrated TSC rate in kHz (0 when the calibration is
//!   degenerate, see [`calibrate`]). Then it exits 0.
//!
//! Why the TSC and not the monotonic clock: `sys_clock_gettime` counts
//! 100 Hz ticks, so a gap read from it is rounded to 10 ms. Waiting through
//! two other slices then reads as three ticks (30 ms: the last read in tick
//! T, the next in tick T+3), which left the 30 ms budget no slack at all. The
//! TSC resolves the gap itself, about 20 ms for two other slices.

use libneo::{CLOCK_MONOTONIC, Handle, sys_clock_gettime, sys_recv, sys_send};

const PARENT: Handle = Handle(0);
/// How long the compute process measures.
const RUN_NS: u64 = 5_000_000_000;

pub fn run() -> i32 {
    let mut role = [0u8; 1];
    if sys_recv(PARENT, &mut role) != 1 {
        return 1;
    }
    match role[0] {
        1 => spin(),
        2 => compute(),
        _ => 2,
    }
}

fn spin() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// The TSC rates [`calibrate`] accepts: 1 MHz to 100 GHz, in kHz. Outside
/// it the counter is stopped, wrapped or not a clock, and no gap read from it
/// means anything.
const TSC_KHZ_MIN: u64 = 1_000;
const TSC_KHZ_MAX: u64 = 100_000_000;

fn rdtsc() -> u64 {
    // SAFETY: RDTSC reads a counter and touches no memory. The kernel never
    // sets CR4.TSD, so it is allowed in ring 3.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// The TSC rate in kHz over the whole run: `cycles` counted across `ns` of
/// the monotonic clock. Once per run, never per gap, so the tick clock's
/// 10 ms rounding is at most 10 ms in the 5 s run (0.2 %). `None` when the
/// rate is degenerate (no time passed, no cycles, or outside
/// [`TSC_KHZ_MIN`]..=[`TSC_KHZ_MAX`]).
pub fn calibrate(cycles: u64, ns: u64) -> Option<u64> {
    if ns == 0 {
        return None;
    }
    let khz = (u128::from(cycles) * 1_000_000 / u128::from(ns)) as u64;
    (TSC_KHZ_MIN..=TSC_KHZ_MAX).contains(&khz).then_some(khz)
}

/// `cycles` at `khz` in ns.
pub fn cycles_to_ns(cycles: u64, khz: u64) -> u64 {
    (u128::from(cycles) * 1_000_000 / u128::from(khz.max(1))) as u64
}

fn compute() -> i32 {
    // A kernel without the clock (ENOSYS) would never end the run: say so
    // at once (exit 4) instead.
    let now = || sys_clock_gettime(CLOCK_MONOTONIC).ok();
    let Some(start) = now() else {
        return 4;
    };
    let tsc_start = rdtsc();
    let mut prev = tsc_start;
    let mut worst = 0u64;
    let mut reads = 0u64;
    let mut elapsed = 0u64;
    while elapsed < RUN_NS {
        let tsc = rdtsc();
        worst = worst.max(tsc.wrapping_sub(prev));
        prev = tsc;
        reads += 1;
        let Some(t) = now() else {
            return 4;
        };
        elapsed = t.saturating_sub(start);
    }
    let (worst_ns, khz) = match calibrate(prev.wrapping_sub(tsc_start), elapsed) {
        Some(khz) => (cycles_to_ns(worst, khz), khz),
        None => (0, 0),
    };
    let mut out = [0u8; 24];
    out[..8].copy_from_slice(&worst_ns.to_le_bytes());
    out[8..16].copy_from_slice(&reads.to_le_bytes());
    out[16..].copy_from_slice(&khz.to_le_bytes());
    if sys_send(PARENT, &out) != 24 {
        return 3;
    }
    0
}
