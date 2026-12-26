// SPDX-License-Identifier: MPL-2.0
//! The microphone indicator, kernel side (OT-126 rung 3; the rule and the
//! strip are in `indicator_logic`).
//!
//! Drawn only by the kernel: by [`sync`] and in `fb::with_present`, right
//! after a compositor frame is copied to the screen, under the same lock. A
//! process can't draw, cover or remove it. Capture START needs [`visible`];
//! STOP, revoke and quarantine call [`hide`] only after RUN read back clear
//! and the private buffers were zeroed.
//!
//! **Lock discipline (CP-37/CP-56).** The framebuffer lock is held with
//! interrupts on by the compositor's present, which can be preempted, so it
//! is never taken under the audio driver's lock (held with interrupts off).
//! Every draw of the strip goes through [`sync`], which runs with
//! interrupts on and no driver lock held, and decides on or off under the
//! framebuffer lock from [`is_on`]: [`show`] (before START takes the driver
//! lock), the `hda-mic-strip` thread every tick, and a capture control call
//! on its way out. [`hide`] only turns the state off (under the driver
//! lock); the strip clears at the next [`sync`]. So the strip can stay up
//! slightly after capture stopped, never come down before.
//!
//! **Where the screen isn't the kernel's copy, capture can't start.** When
//! the present path flips a client's buffer straight to scanout (atrium's
//! scanout fence on), the kernel's copy isn't what's displayed, so the
//! indicator can't be guaranteed and [`show`] refuses.

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::indicator_logic::Lamp;
use crate::sync::irqsafe_mutex::IrqSafeMutex;

static ON: AtomicBool = AtomicBool::new(false);
/// Taken both under the driver lock (interrupts off) and outside it, so
/// interrupts are off while it is held (CP-37).
static LAMP: IrqSafeMutex<Lamp> = IrqSafeMutex::new(Lamp::new());
static SHOWN_COUNT: AtomicU64 = AtomicU64::new(0);

/// The ordering record (neo-test builds): every indicator and capture-DMA
/// step, in order, for the gate's [`super::indicator_logic::ordering`]
/// check. Overflow is recorded as an unknown event, so it fails the check.
#[cfg(feature = "neo-test")]
static EVENTS: IrqSafeMutex<([u8; 256], usize)> = IrqSafeMutex::new(([0; 256], 0));

/// Record one ordering event (a no-op outside neo-test builds).
#[inline]
pub fn note(_event: u8) {
    #[cfg(feature = "neo-test")]
    {
        let mut ev = EVENTS.lock();
        let (buf, len) = &mut *ev;
        if *len < buf.len() {
            buf[*len] = _event;
            *len += 1;
        } else {
            buf[buf.len() - 1] = b'?';
        }
    }
}

/// The ordering record so far (gate-read).
#[cfg(feature = "neo-test")]
#[allow(dead_code)]
pub fn events() -> alloc::vec::Vec<u8> {
    let ev = EVENTS.lock();
    ev.0[..ev.1].to_vec()
}

/// Whether the indicator is meant to be on (read lock-free by the present
/// hook).
pub fn is_on() -> bool {
    ON.load(Ordering::Acquire)
}

/// On, and its latest request reached the screen: the strip's pixels were
/// written and then read back from the framebuffer under its lock
/// (`fb::mic_sync_checked`, in [`show`]). While it is on, every kernel framebuffer writer skips
/// the strip, so nothing in the kernel takes those pixels away again.
pub fn visible() -> bool {
    LAMP.lock().visible()
}

fn screen_is_the_kernels() -> bool {
    // Either switch can put a client buffer on scanout instead of the
    // kernel's copy (Depak, F3 display-mode note): then the strip can't be
    // guaranteed.
    #[cfg(feature = "atrium-compositor-g1")]
    {
        use crate::atrium::present_backend as pb;
        if pb::scanout_fence_enabled() || pb::mode() == pb::PresentMode::HardwareFlip {
            return false;
        }
    }
    true
}

/// Turn the indicator on and draw it now. True only if it reached the
/// screen; false leaves it requested-but-not-shown (capture refuses).
/// Interrupts on, no driver lock held (it takes the framebuffer lock).
pub fn show() -> bool {
    let generation = {
        let mut lamp = LAMP.lock();
        let g = lamp.request();
        ON.store(true, Ordering::Release);
        g
    };
    // The acknowledgement reads the strip back from the framebuffer.
    let drawn =
        screen_is_the_kernels() && crate::drivers::fb::mic_sync_checked(is_on) == Some(true);
    if drawn {
        LAMP.lock().drawn(generation);
        SHOWN_COUNT.fetch_add(1, Ordering::Relaxed);
        note(super::indicator_logic::event::SHOWN);
    }
    crate::serial_println!(
        "audio-hda: mic indicator on gen={} shown={}",
        generation,
        drawn
    );
    drawn
}

/// Bring the strip on screen in line with [`is_on`], deciding under the
/// framebuffer lock (so a concurrent [`show`] and clear serialize there).
/// `Some(on)` with what was drawn; `None` when nothing can be drawn (no
/// framebuffer, too small, or the screen isn't the kernel's copy). Call
/// with interrupts on and no driver lock held.
pub fn sync() -> Option<bool> {
    if !screen_is_the_kernels() {
        return None;
    }
    crate::drivers::fb::mic_sync(is_on)
}

/// Off. Callers: only after capture DMA stopped (RUN read back clear) and
/// the private buffers were zeroed. Takes no framebuffer lock (it may run
/// under the driver lock): the strip clears at the next [`sync`].
pub fn hide() {
    {
        let mut lamp = LAMP.lock();
        lamp.off();
        ON.store(false, Ordering::Release);
    }
    note(super::indicator_logic::event::OFF);
    crate::serial_println!("audio-hda: mic indicator off");
}

/// How many times the indicator reached the screen (gate-read).
#[allow(dead_code)]
pub fn shown_count() -> u64 {
    SHOWN_COUNT.load(Ordering::Relaxed)
}
