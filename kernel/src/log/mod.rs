// SPDX-License-Identifier: MPL-2.0
//! Kernel log fan-out.
//!
//! Serial remains the primary kernel log path. Optional sinks hang off this
//! module so existing `serial_println!` call sites do not need to know about
//! scenario-only capture destinations.

use core::fmt;

pub mod block_sink;
pub mod stage_route;

pub fn write_fmt(args: fmt::Arguments<'_>) {
    block_sink::write_fmt(args);
}

/// B-38: an NMI or a fatal kernel trap, before it prints (`block_sink`).
#[cfg(not(feature = "sink-gate-stage-off"))]
#[inline]
pub fn enter_terminal_trap() {
    block_sink::enter_terminal_trap();
}

pub fn flush() {
    // OT-90 P3b: after K4 a parked CPU may hold the sink's lock; K3 already
    // flushed it.
    #[cfg(feature = "power-stop-cpus")]
    if crate::drivers::console::serial::stopped_world() {
        return;
    }
    block_sink::flush();
}

/// OT-90: the clean shutdown is done with the block sink (K3 flushed it, or
/// the deadline passed); no later print or flush touches it
/// (`block_sink::close`).
#[cfg(feature = "power-clean")]
pub fn close_sink() {
    block_sink::close();
}

/// Stage-only section on this CPU (OT-83 F1, CP-71; see `block_sink`).
pub fn enter_stage_only() -> bool {
    block_sink::enter_stage_only()
}

/// Leave the section entered by [`enter_stage_only`].
pub fn leave_stage_only(was_stage_only: bool) {
    block_sink::leave_stage_only(was_stage_only);
}

/// Normal context: write out what a stage-only section left staged; never
/// waits.
pub fn flush_pending() {
    block_sink::flush_pending();
}

/// Panic path: stage only, never block or flush (`block_sink`).
#[cfg(any(feature = "fb-progress-console", serial_b0))]
pub fn write_fmt_panicking(args: fmt::Arguments<'_>) {
    block_sink::write_fmt_panicking(args);
}

/// OT-134 F0: a fatal report begins; it does no block I/O (`block_sink`).
#[cfg(not(feature = "fatal-report-flushes"))]
pub fn fatal_report_begins() {
    block_sink::fatal_report_begins();
}

/// Whether a fatal report has begun.
#[cfg(all(feature = "neo-test", not(feature = "fatal-report-flushes")))]
pub fn fatal_report_begun() -> bool {
    block_sink::fatal_report_begun()
}

/// Whether this CPU is in a terminal trap and so starts no flush
/// (`block_sink::terminal_cpu_never_flushes`).
#[cfg(all(feature = "neo-test", not(feature = "fatal-report-flushes")))]
pub fn terminal_cpu_never_flushes() -> bool {
    block_sink::terminal_cpu_never_flushes()
}

/// Panic path: one bounded attempt to write the staged lines out.
#[cfg(any(feature = "fb-progress-console", serial_b0))]
pub fn panic_flush() {
    block_sink::panic_flush();
}

/// WIP (OT-134 F0b spike, removed when the reporter lands): keeps the spike
/// in the image so the stack-depth gate can be run on it. Never called.
#[used]
static F0B_SPIKE: extern "C" fn(
    &core::sync::atomic::AtomicU32,
    &[core::sync::atomic::AtomicU32; neo_fatal::cpu::MAX_CPUS],
) -> ! = neo_fatal::neo_fatal_spike;
