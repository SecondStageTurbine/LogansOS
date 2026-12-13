// SPDX-License-Identifier: MPL-2.0
//! OT-127 I3b-1: how far the calling process's generation has got, kept by
//! the kernel (`docs/THINK-2026-12-13-interface-i3b-presence-live.md` §2.1).
//!
//! Two fields of the process (`Process::decoded`, `Process::infer_phase`),
//! written only here, only by the generating thread, and read by a holder of
//! that process's INSPECT right through `SYS_INSPECT` version 2. The WM reads
//! them to light the room at the rate Arthur's model actually produces
//! tokens; no process can write them, so the light is never a process's word
//! about itself.
//!
//! Ordering (the pitfall bank, CP-11 and CP-13): `decoded` is a pure counter
//! that orders nothing else, so `Relaxed` on both sides is enough; a reader
//! needs only that it never goes backwards, which one atomic location gives
//! under any ordering. `infer_phase` is advisory (it picks the waiting level
//! or the rate) and is read without `decoded`: nothing is derived from the
//! pair, so a phase one step stale costs one frame of the wrong level.

// The items serve whichever generate paths the image builds (`real-lm`'s
// greedy loop, `ai-generate`'s, the constrained and masked steps); an image
// with none of them still resets the phase at every inference syscall's end.
#![allow(dead_code)]

use crate::sched::process;
use core::sync::atomic::Ordering;

/// No generation in progress.
pub const IDLE: u8 = 0;
/// Reading the prompt (the KV prefill): work, no tokens yet.
pub const PREFILL: u8 = 1;
/// Producing tokens.
pub const DECODE: u8 = 2;

// The ABI's values (`SYS_INSPECT` v2's `infer_phase`) are these.
const _: () = assert!(DECODE as u32 == crate::arch::x86_64::syscall::INFER_PHASE_DECODE);

/// The calling process's generation is now in `phase`.
pub fn phase(phase: u8) {
    if let Some(proc) = process::get(crate::sched::current_pid()) {
        proc.infer_phase.store(phase, Ordering::Relaxed);
    }
}

/// The calling process produced one token: counted after the token exists,
/// so a step that fails before its token counts nothing.
pub fn token() {
    if let Some(proc) = process::get(crate::sched::current_pid()) {
        proc.decoded.fetch_add(1, Ordering::Relaxed);
    }
}
