// SPDX-License-Identifier: MPL-2.0
//! OT-127 I3b-1: how far the calling process's generation has got, kept by
//! the kernel (`docs/THINK-2026-12-13-interface-i3b-presence-live.md` §2.1).
//!
//! Two fields of the process (`Process::decoded`, `Process::infer_state`),
//! written only here, only by the generating thread, and read by a holder of
//! that process's INSPECT right through `SYS_INSPECT` version 2. The WM reads
//! them to light the room at the rate Arthur's model actually produces
//! tokens; no process can write them, so the light is never a process's word
//! about itself.
//!
//! Ordering (the pitfall bank, CP-11 and CP-13): `decoded` is a pure counter
//! that orders nothing else, so `Relaxed` on both sides is enough; a reader
//! needs only that it never goes backwards, which one atomic location gives
//! under any ordering. The phase (`infer_state`) is advisory (it picks the waiting level
//! or the rate) and is read without `decoded`: nothing is derived from the
//! pair, so a phase one step stale costs one frame of the wrong level.

// The items serve whichever generate paths the image builds (`real-lm`'s
// greedy loop, `ai-generate`'s, the constrained and masked steps). Where the
// phase is set and cleared (relay 890 (3)): only the generation syscalls set
// it (`SYS_GENERATE`, `SYS_GENERATE_CONSTRAINED`, `SYS_GENERATE_MASKED`, and
// `SYS_INFER`'s inventory route), and every one of them runs inside
// `inference_syscall`, which clears it on every exit, error and kill
// included. Graph inference (`SYS_INFER`'s graph route) bypasses that wrapper
// and never sets a phase, so it is not shown at all. The kernel-mode test
// harness calls the loops directly, outside any syscall; whatever it sets
// stays, which only a test kernel sees.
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

/// The phase in a packed `Process::infer_state` word.
pub fn phase_of(state: u64) -> u32 {
    (state & 0xff) as u32
}

fn pack(owner_tid: u64, phase: u8) -> u64 {
    (owner_tid << 8) | u64::from(phase)
}

/// The calling thread's generation is now in `phase` (`PREFILL` or `DECODE`);
/// the calling thread owns it until it clears it. A second generating thread
/// of the same process takes it over: the light shows the latest generation.
pub fn phase(phase: u8) {
    let tid = crate::arch::x86_64::per_cpu::current_thread_id();
    if let Some(proc) = process::get(crate::sched::current_pid()) {
        proc.infer_state.store(pack(tid, phase), Ordering::Relaxed);
    }
}

/// Relay 890 (3): the generation syscall `proc`'s calling thread was in has
/// ended (any exit: a result, an early error, a cancel, a kill). Back to
/// `IDLE`, but only if this thread still owns the phase: a sibling thread's
/// generation, started since, keeps its phase. `proc` is the `Arc` the
/// syscall took at entry, so this works on a process already torn down (a
/// kill makes `process::get` miss it).
pub fn clear(proc: &process::Process) {
    let tid = crate::arch::x86_64::per_cpu::current_thread_id();
    let mut cur = proc.infer_state.load(Ordering::Relaxed);
    while cur >> 8 == tid && phase_of(cur) != u32::from(IDLE) {
        match proc.infer_state.compare_exchange_weak(
            cur,
            pack(0, IDLE),
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => return,
            Err(now) => cur = now,
        }
    }
}

/// The calling process produced one token: counted after the token exists,
/// so a step that fails before its token counts nothing.
pub fn token() {
    if let Some(proc) = process::get(crate::sched::current_pid()) {
        proc.decoded.fetch_add(1, Ordering::Relaxed);
    }
}
