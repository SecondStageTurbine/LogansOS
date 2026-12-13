// SPDX-License-Identifier: MPL-2.0
//! The audio driver's log lines, printed off every path that services audio.
//!
//! Printing takes the serial lock and writes COM1 byte by byte: on QEMU a
//! single line cost about 20 ms. Done under the driver lock (interrupts
//! off) it starved the other stream's service into a lost lap; done on the
//! service thread it made the next pass late; done on the way out of a
//! syscall it made the caller miss its own deadline (the capture START
//! lock, 2026-12-13). So once the `hda-log` kernel thread runs,
//! [`hda_log!`] only formats the line and queues it, and that thread prints
//! the queue every tick. Before it runs (probe, or a controller that never
//! started) lines print at once, so no boot diagnostic waits on a thread
//! that may never exist.
//!
//! The queue is bounded: past [`CAP`] lines, further lines are counted, not
//! kept, and the count is printed with the next flush. Its lock is a leaf:
//! nothing else is taken while it is held, and nothing is printed under it.

use alloc::collections::VecDeque;
use alloc::string::String;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::sync::irqsafe_mutex::IrqSafeMutex;

/// Lines kept between flushes.
pub const CAP: usize = 64;

static QUEUE: IrqSafeMutex<VecDeque<String>> = IrqSafeMutex::new(VecDeque::new());
static DROPPED: AtomicU64 = AtomicU64::new(0);
/// The `hda-log` thread is running.
static LOGGER: AtomicBool = AtomicBool::new(false);

/// The `hda-log` thread started: from now on lines are queued.
pub fn start() {
    LOGGER.store(true, Ordering::Release);
}

/// The `hda-log` thread is exiting: print what is queued, then print
/// directly again.
pub fn stop() {
    LOGGER.store(false, Ordering::Release);
    flush();
}

/// Queue the line for the `hda-log` thread, or print it if that thread
/// isn't running.
pub fn push(args: fmt::Arguments) {
    if !LOGGER.load(Ordering::Acquire) {
        flush();
        crate::serial_println!("{}", args);
        return;
    }
    let line = alloc::format!("{}", args);
    let mut q = QUEUE.lock();
    if q.len() < CAP {
        q.push_back(line);
    } else {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}

/// Print every queued line. Callers: the `hda-log` thread, and a test
/// harness before it reads the driver's state (so a cell's serial log is
/// complete when it ends).
pub fn flush() {
    let lines = core::mem::take(&mut *QUEUE.lock());
    for line in lines {
        out(format_args!("{}\n", line));
    }
    let dropped = DROPPED.swap(0, Ordering::Relaxed);
    if dropped != 0 {
        out(format_args!(
            "audio-hda: {} log line(s) dropped (queue full)\n",
            dropped
        ));
    }
}

/// The serial port and the log sink. With the framebuffer progress console
/// built in, not the screen: drawing a line there takes the framebuffer lock
/// for ~20 ms on QEMU, the lock the microphone indicator needs at every
/// capture START.
fn out(args: fmt::Arguments) {
    #[cfg(all(feature = "dma-isolation", feature = "fb-progress-console"))]
    crate::drivers::console::serial::print_except_progress(args);
    #[cfg(not(all(feature = "dma-isolation", feature = "fb-progress-console")))]
    crate::drivers::console::serial::_print(args);
}

/// `serial_println!`'s shape, printed by the `hda-log` thread.
#[macro_export]
macro_rules! hda_log {
    ($($arg:tt)*) => {
        $crate::drivers::audio::deferred_log::push(format_args!($($arg)*))
    };
}
