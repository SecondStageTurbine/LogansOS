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
//! hardware (CP-37: no `CTRL` here). The hardware stop is the service
//! thread's.
//!
//! **The bound (design §3.3, as restated for relay 551 F2).** DMA stops
//! (the stream's RUN reads back clear) within 100 ms of the service pass
//! that sees the stream dead; with the service running normally that pass
//! is the next tick. The mute verbs sent after RUN clears aren't DMA and sit
//! outside the bound. A starved service thread delays the pass itself: that
//! is the I-14(b) class, and its residual is measured and recorded by the
//! `audio_hda_revoke` cell, not claimed to be 100 ms. The guard on the
//! write side is this module's atomic window (CP-117), not a lock.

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
    /// A capture (microphone) stream (rung 3); playback otherwise. Fixed at
    /// open: `audio_write` needs playback, `audio_read` capture (EPERM).
    capture: bool,
    /// Table entries naming this stream.
    refs: AtomicU32,
    /// ALIVE, and the count of publishes in their window.
    state: AtomicU32,
}

impl AudioStream {
    pub fn new() -> Self {
        Self::with_direction(false)
    }

    /// A capture stream (rung 3).
    #[cfg(feature = "audio-capture")]
    pub fn new_capture() -> Self {
        Self::with_direction(true)
    }

    fn with_direction(capture: bool) -> Self {
        Self {
            generation: NEXT_GEN.fetch_add(1, Ordering::Relaxed),
            capture,
            refs: AtomicU32::new(0),
            state: AtomicU32::new(ALIVE),
        }
    }

    pub fn is_capture(&self) -> bool {
        self.capture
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
            #[cfg(feature = "neo-test-audio-hda-revoke")]
            race::kill_waiting();
            core::hint::spin_loop();
        }
        if before & ALIVE != 0 {
            KILLS.fetch_add(1, Ordering::Relaxed);
        }
        #[cfg(feature = "neo-test-audio-hda-revoke")]
        race::killed();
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
            // The revoke cell's barrier: inside the window, before the copy.
            #[cfg(feature = "neo-test-audio-hda-revoke")]
            race::in_window();
            let r = f();
            // Inside the window the kill waits out (Dexter, relay 553).
            #[cfg(feature = "neo-test-audio-hda-revoke")]
            race::published();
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

/// The revoke cell's two-CPU race (Dexter F5): an armed publish stops in
/// its window until released, so a kill on another CPU can be seen waiting
/// for it; and the order in which the publish and the kill finish.
#[cfg(feature = "neo-test-audio-hda-revoke")]
pub mod race {
    use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    static ARMED: AtomicBool = AtomicBool::new(false);
    static REACHED: AtomicBool = AtomicBool::new(false);
    static RELEASE: AtomicBool = AtomicBool::new(false);
    static SEQ: AtomicU64 = AtomicU64::new(1);
    static PUBLISH_DONE: AtomicU64 = AtomicU64::new(0);
    static KILL_DONE: AtomicU64 = AtomicU64::new(0);
    /// A kill saw a publish in its window and is waiting for it.
    static KILL_WAITING: AtomicBool = AtomicBool::new(false);
    static LAST_KILL_TICK: AtomicU64 = AtomicU64::new(0);

    pub fn arm() {
        REACHED.store(false, Ordering::SeqCst);
        RELEASE.store(false, Ordering::SeqCst);
        PUBLISH_DONE.store(0, Ordering::SeqCst);
        KILL_DONE.store(0, Ordering::SeqCst);
        KILL_WAITING.store(false, Ordering::SeqCst);
        ARMED.store(true, Ordering::SeqCst);
    }

    pub fn reached() -> bool {
        REACHED.load(Ordering::SeqCst)
    }

    /// Whether a kill has been seen waiting on an open publish window.
    pub fn kill_is_waiting() -> bool {
        KILL_WAITING.load(Ordering::SeqCst)
    }

    pub(super) fn kill_waiting() {
        KILL_WAITING.store(true, Ordering::SeqCst);
    }

    pub fn release() {
        RELEASE.store(true, Ordering::SeqCst);
    }

    /// `(publish finished, kill finished)` sequence numbers (0: not yet).
    pub fn order() -> (u64, u64) {
        (
            PUBLISH_DONE.load(Ordering::SeqCst),
            KILL_DONE.load(Ordering::SeqCst),
        )
    }

    /// The tick of the last kill that ended a stream's authority.
    pub fn last_kill_tick() -> u64 {
        LAST_KILL_TICK.load(Ordering::SeqCst)
    }

    pub(super) fn in_window() {
        if ARMED.swap(false, Ordering::SeqCst) {
            REACHED.store(true, Ordering::SeqCst);
            // Bounded: a cell that never releases fails on its own clock.
            for _ in 0..2_000_000_000u64 {
                if RELEASE.load(Ordering::SeqCst) {
                    break;
                }
                core::hint::spin_loop();
            }
            PUBLISH_DONE.store(u64::MAX, Ordering::SeqCst); // marks "the armed one"
        }
    }

    pub(super) fn published() {
        if PUBLISH_DONE.load(Ordering::SeqCst) == u64::MAX {
            PUBLISH_DONE.store(SEQ.fetch_add(1, Ordering::SeqCst), Ordering::SeqCst);
        }
    }

    pub(super) fn killed() {
        LAST_KILL_TICK.store(
            crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed),
            Ordering::SeqCst,
        );
        KILL_DONE.store(SEQ.fetch_add(1, Ordering::SeqCst), Ordering::SeqCst);
    }
}
