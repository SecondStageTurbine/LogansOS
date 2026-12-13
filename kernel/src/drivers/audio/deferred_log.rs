// SPDX-License-Identifier: MPL-2.0
//! The audio driver's log lines, printed off every path that services audio.
//!
//! Printing takes the serial lock and writes COM1 byte by byte, and with the
//! framebuffer progress console built in it also drew the line on screen
//! under the framebuffer lock: on QEMU a line cost about 20 ms. Done under
//! the driver lock (interrupts off) it starved the other stream's service
//! into a lost lap (the capture START lock, 2026-12-13; CP-118). So once the
//! `hda-log` kernel thread runs, [`hda_log!`] formats the line into a stack
//! buffer and copies it into a fixed slot, and that thread prints the slots
//! every tick, to the serial port and the log sink only, never the screen.
//! Before it runs (probe, or a controller that never started) lines print at
//! once, so no boot diagnostic waits on a thread that may never exist.
//!
//! **Nothing allocates.** The slots are a static array; a line longer than
//! [`LINE`] bytes is cut and ends in `~`. So a line logged under the driver
//! lock costs a format into the stack and one copy under the queue lock.
//!
//! **The queue lock is a leaf**, at `lock_order::AUDIO_LOG`, above the
//! driver lock (`AUDIO_DRIVER`): a line may be queued while the driver lock
//! is held, never the other way round, and nothing else is taken while the
//! queue lock is held. Nothing is printed under it: a flush copies one line
//! out, drops the lock, prints. The debug lockdep checks the order at every
//! acquire; `audio_hda_log_order` is the cell that shows it would catch an
//! inversion.
//!
//! **Lines can be dropped, and the drop count is evidence.** Past [`CAP`]
//! lines between flushes, further lines are counted, not kept. The count is
//! printed with the next flush, stays in [`dropped_total`] for the driver's
//! report (`QUERY_LOG_DROPPED`), and neo-init puts it on each audio leg's
//! verdict line. Every fact a dropped line could carry that a verdict needs
//! (laps lost, restarts, overruns, quarantine and its reason) is also a
//! counter in the report, so a drop loses detail, never a verdict.
//!
//! **Flushes.** The `hda-log` thread, every tick; its last flush when the
//! controller is quarantined or stopped (it sees the state within a tick);
//! a stream's STOP, after the driver lock is released (`hda::control`); a
//! test harness before it reads the driver's state; and the panic handler,
//! which never waits for the queue lock ([`panic_flush`]).

use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::sync::irqsafe_mutex::IrqSafeMutex;

/// Lines kept between flushes.
pub const CAP: usize = 64;
/// Bytes kept of one line.
pub const LINE: usize = 160;

/// One line, formatted on the stack. Longer text is cut and ends in `~`.
pub struct LineBuf {
    buf: [u8; LINE],
    len: usize,
    cut: bool,
}

impl LineBuf {
    pub const fn new() -> Self {
        Self {
            buf: [0; LINE],
            len: 0,
            cut: false,
        }
    }

    pub fn as_str(&self) -> &str {
        // Only whole UTF-8 sequences are copied in (`write_str`).
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("audio-hda: (unprintable line)")
    }
}

impl Default for LineBuf {
    fn default() -> Self {
        Self::new()
    }
}

impl Write for LineBuf {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if self.cut {
            return Ok(());
        }
        let room = LINE - 1 - self.len; // one byte stays for the `~`
        let take = if s.len() <= room {
            s.len()
        } else {
            let mut n = room;
            while !s.is_char_boundary(n) {
                n -= 1;
            }
            self.cut = true;
            n
        };
        self.buf[self.len..self.len + take].copy_from_slice(&s.as_bytes()[..take]);
        self.len += take;
        if self.cut {
            self.buf[self.len] = b'~';
            self.len += 1;
        }
        Ok(())
    }
}

struct Ring {
    lines: [[u8; LINE]; CAP],
    lens: [u8; CAP],
    head: usize,
    count: usize,
}

impl Ring {
    const fn new() -> Self {
        Self {
            lines: [[0; LINE]; CAP],
            lens: [0; CAP],
            head: 0,
            count: 0,
        }
    }

    fn push(&mut self, line: &LineBuf) -> bool {
        if self.count == CAP {
            return false;
        }
        let at = (self.head + self.count) % CAP;
        self.lines[at][..line.len].copy_from_slice(&line.buf[..line.len]);
        self.lens[at] = line.len as u8;
        self.count += 1;
        true
    }

    fn pop(&mut self, out: &mut LineBuf) -> bool {
        if self.count == 0 {
            return false;
        }
        let len = usize::from(self.lens[self.head]);
        out.buf[..len].copy_from_slice(&self.lines[self.head][..len]);
        out.len = len;
        self.head = (self.head + 1) % CAP;
        self.count -= 1;
        true
    }
}

const _: () = assert!(LINE <= u8::MAX as usize);

static QUEUE: IrqSafeMutex<Ring> =
    IrqSafeMutex::new_ordered(Ring::new(), crate::sync::lock_order::AUDIO_LOG);
/// Dropped since the last flush printed the count.
static DROPPED: AtomicU64 = AtomicU64::new(0);
/// Dropped since boot (the report's `QUERY_LOG_DROPPED`).
static DROPPED_TOTAL: AtomicU64 = AtomicU64::new(0);
/// The `hda-log` thread is running.
static LOGGER: AtomicBool = AtomicBool::new(false);
/// neo-test only: flushes other than the panic handler's print nothing
/// (`audio_hda_log_panic` must see its line printed by the panic flush).
#[cfg(feature = "neo-test")]
static HOLD: AtomicBool = AtomicBool::new(false);
/// neo-test only: the panic flush printed the cell's marker line.
#[cfg(feature = "neo-test")]
static PANIC_MARKER: AtomicBool = AtomicBool::new(false);
/// neo-test only: the marker `audio_hda_log_panic` queues.
#[cfg(feature = "neo-test")]
pub const PANIC_MARKER_LINE: &str = "audio-hda: log-panic cell marker (printed by the panic flush)";

/// The `hda-log` thread started: from now on lines are queued. Says so
/// first, printed as before (so it reaches the screen too): an operator
/// reading a screen-only machine sees where the driver's lines stop.
pub fn start() {
    crate::serial_println!(
        "audio-hda: further driver lines go to serial and the log sink only (not the screen); each audio leg's verdict line carries the driver's counters"
    );
    LOGGER.store(true, Ordering::Release);
}

/// The `hda-log` thread is exiting: print what is queued, then print
/// directly again.
pub fn stop() {
    LOGGER.store(false, Ordering::Release);
    flush();
}

/// Lines dropped since boot because the queue was full.
pub fn dropped_total() -> u64 {
    DROPPED_TOTAL.load(Ordering::Relaxed)
}

/// Queue the line for the `hda-log` thread, or print it if that thread
/// isn't running.
pub fn push(args: fmt::Arguments) {
    if !LOGGER.load(Ordering::Acquire) {
        flush();
        crate::serial_println!("{}", args);
        return;
    }
    let mut line = LineBuf::new();
    let _ = line.write_fmt(args);
    if !QUEUE.lock().push(&line) {
        DROPPED.fetch_add(1, Ordering::Relaxed);
        DROPPED_TOTAL.fetch_add(1, Ordering::Relaxed);
    }
}

/// Print every queued line, one at a time, each outside the queue lock.
/// Callers: the `hda-log` thread, a stream's STOP, and a test harness
/// before it reads the driver's state. Never call it with the driver lock
/// held: printing is what that lock must not wait on.
pub fn flush() {
    #[cfg(feature = "neo-test")]
    if HOLD.load(Ordering::Acquire) {
        return;
    }
    let mut line = LineBuf::new();
    loop {
        let got = QUEUE.lock().pop(&mut line);
        if !got {
            break;
        }
        out(format_args!("{}\n", line.as_str()));
    }
    let dropped = DROPPED.swap(0, Ordering::Relaxed);
    if dropped != 0 {
        out(format_args!(
            "audio-hda: {} log line(s) dropped (queue full; {} since boot)\n",
            dropped,
            dropped_total()
        ));
    }
}

/// A flush that never waits for the queue lock: the test harness's exit,
/// which can run on the panic path of a thread that holds it (the
/// `audio_hda_log_order` cell). A held lock leaves the lines queued.
#[allow(dead_code)] // gate-consumed
pub fn flush_if_free() {
    #[cfg(feature = "neo-test")]
    if HOLD.load(Ordering::Acquire) {
        return;
    }
    let mut line = LineBuf::new();
    loop {
        let Some(mut q) = QUEUE.try_lock() else {
            return;
        };
        let got = q.pop(&mut line);
        drop(q);
        if !got {
            break;
        }
        out(format_args!("{}\n", line.as_str()));
    }
    let dropped = DROPPED.swap(0, Ordering::Relaxed);
    if dropped != 0 {
        out(format_args!(
            "audio-hda: {} log line(s) dropped (queue full; {} since boot)\n",
            dropped,
            dropped_total()
        ));
    }
}

/// The panic handler's flush: never waits for the queue lock (this CPU may
/// hold it), prints with the panic path's own serial printing.
pub fn panic_flush() {
    let Some(mut q) = QUEUE.try_lock() else {
        crate::serial_println!("audio-hda: queued log lines not printed (queue lock held)");
        return;
    };
    let mut line = LineBuf::new();
    while q.pop(&mut line) {
        crate::serial_println!("{}", line.as_str());
        #[cfg(feature = "neo-test")]
        if line.as_str() == PANIC_MARKER_LINE {
            PANIC_MARKER.store(true, Ordering::Release);
        }
    }
    drop(q);
    let dropped = DROPPED.swap(0, Ordering::Relaxed);
    if dropped != 0 {
        crate::serial_println!(
            "audio-hda: {} log line(s) dropped (queue full; {} since boot)",
            dropped,
            dropped_total()
        );
    }
}

/// The `hda-log` thread is running (lines are queued, not printed).
#[allow(dead_code)] // gate-consumed
pub fn logger_running() -> bool {
    LOGGER.load(Ordering::Acquire)
}

/// neo-test only: hold every flush but the panic handler's.
#[cfg(feature = "neo-test")]
#[allow(dead_code)] // one cell's seam
pub fn debug_hold() {
    HOLD.store(true, Ordering::Release);
}

/// neo-test only: the panic flush printed [`PANIC_MARKER_LINE`].
#[cfg(feature = "neo-test")]
#[allow(dead_code)] // one cell's seam
pub fn panic_marker_printed() -> bool {
    PANIC_MARKER.load(Ordering::Acquire)
}

/// neo-test only: take the queue lock, then call `f` with it held. The
/// `audio_hda_log_order` cell takes the driver lock inside `f`, which the
/// lockdep must refuse.
#[cfg(feature = "neo-test")]
#[allow(dead_code)] // one cell's seam
pub fn with_queue_locked<R>(f: impl FnOnce() -> R) -> R {
    let _q = QUEUE.lock();
    f()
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
