// SPDX-License-Identifier: MPL-2.0
//! The playback stream object a process's `AudioStream` handle names
//! (OT-126 rung 1B), and how its authority ends.
//!
//! **Linearized revoke (design §3.3).** Table membership carries the count
//! (the pipe and GEM `handle_count` model): installing the handle retains,
//! every table removal (close, revoke, process teardown) releases, and a
//! transient copy held by a syscall in flight carries no authority. When the
//! last table entry goes, [`AudioStream::kill`] clears ALIVE and waits out
//! any publish already in its window, so once a close or revoke returns, no
//! later write from any holder publishes a sample. A publish runs with
//! interrupts off and holds nothing but the controller lock it was already
//! under, so the wait is bounded by one copy of at most one period.
//!
//! The release path runs after `CAP_GRAPH` is dropped (where `Detached`
//! releases), with interrupts off, so it takes no lock and touches no
//! hardware: the service thread sees the stream dead and stops the
//! converter within one service pass (bounded residual audio, design §3.3).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

const ALIVE: u32 = 1 << 31;
const PUBLISHING: u32 = !ALIVE;

static NEXT_GEN: AtomicU64 = AtomicU64::new(1);
static KILLS: AtomicU64 = AtomicU64::new(0);

/// How many streams have lost their authority (gate-read).
pub fn kills() -> u64 {
    KILLS.load(Ordering::Relaxed)
}

#[derive(Debug)]
pub struct AudioStream {
    generation: u64,
    /// Table entries naming this stream.
    refs: AtomicU32,
    /// ALIVE, and the count of publishes in their window.
    state: AtomicU32,
}

impl AudioStream {
    pub fn new() -> Self {
        Self {
            generation: NEXT_GEN.fetch_add(1, Ordering::Relaxed),
            refs: AtomicU32::new(0),
            state: AtomicU32::new(ALIVE),
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn alive(&self) -> bool {
        self.state.load(Ordering::Acquire) & ALIVE != 0
    }

    /// A table entry now names this stream.
    pub fn retain(&self) {
        self.refs.fetch_add(1, Ordering::AcqRel);
    }

    /// A table entry naming this stream left. The last one kills it.
    pub fn release(&self) {
        if self.refs.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.kill();
        }
    }

    /// End this stream's authority: no publish starts after this, and any
    /// in its window finishes before this returns. Idempotent.
    pub fn kill(&self) {
        let before = self.state.fetch_and(!ALIVE, Ordering::AcqRel);
        while self.state.load(Ordering::Acquire) & PUBLISHING != 0 {
            core::hint::spin_loop();
        }
        if before & ALIVE != 0 {
            KILLS.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Run `f` (one copy into staging) only while the stream is alive, in a
    /// window a [`kill`](Self::kill) waits out. `None` once killed.
    pub fn publish<R>(&self, f: impl FnOnce() -> R) -> Option<R> {
        crate::arch::x86_64::without_interrupts(|| {
            let mut s = self.state.load(Ordering::Acquire);
            loop {
                if s & ALIVE == 0 {
                    return None;
                }
                match self.state.compare_exchange_weak(
                    s,
                    s + 1,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                ) {
                    Ok(_) => break,
                    Err(now) => s = now,
                }
            }
            let r = f();
            self.state.fetch_sub(1, Ordering::AcqRel);
            Some(r)
        })
    }
}

impl Default for AudioStream {
    fn default() -> Self {
        Self::new()
    }
}
