// SPDX-License-Identifier: MPL-2.0
//! The audio driver's log lines, printed off every path that services audio.
//!
//! Printing takes the serial lock and writes COM1 byte by byte, and with the
//! framebuffer progress console built in it also drew the line on screen
//! under the framebuffer lock: on QEMU a line cost about 20 ms. Done under
//! the driver lock (interrupts off) it starved the other stream's service
//! into a lost lap (the capture START lock, 2026-12-13; CP-123). So once the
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
//! **Queueing never stops once it starts (relay 911).** `start_service` turns
//! queueing on before it spawns any thread that can log under the driver
//! lock, and nothing turns it off: the `hda-log` thread never exits. So
//! there is no shutdown to race. A line queued after a quarantine or a stop
//! (even one formatted while the controller was being stopped) is drained
//! within a tick, like any other, and nothing prints under the driver lock
//! after the probe. Lines print directly only before `start_service`, from
//! the boot probe, which builds the controller in a local and publishes it
//! to the driver lock only at its end, so it prints with no driver lock
//! held (the screen still gets the probe's lines).
//!
//! **Flushes.** The `hda-log` thread, every tick, forever; a stream's STOP,
//! after the driver lock is released (`hda::control`); a test harness
//! before it reads the driver's state (never waiting for the queue lock);
//! and the panic handler ([`panic_flush`]): it never waits for the queue
//! lock and never prints with it held, and the bounded log-sink flush runs
//! after it (`panic.rs`), so its lines reach the sink.

use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::sync::irqsafe_mutex::IrqSafeMutex;

/// Lines kept between flushes.
pub const CAP: usize = 64;
/// Bytes kept of one line. The longest line the driver writes is the
/// register snapshot (about 260 bytes); a longer one is cut and ends in `~`.
pub const LINE: usize = 320;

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
    lens: [u16; CAP],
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
        self.lens[at] = line.len as u16;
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

const _: () = assert!(LINE <= u16::MAX as usize);

static QUEUE: IrqSafeMutex<Ring> =
    IrqSafeMutex::new_ordered(Ring::new(), crate::sync::lock_order::AUDIO_LOG);
/// Dropped since the last flush printed the count.
static DROPPED: AtomicU64 = AtomicU64::new(0);
/// Dropped since boot (the report's `QUERY_LOG_DROPPED`).
static DROPPED_TOTAL: AtomicU64 = AtomicU64::new(0);
/// Lines are queued (set once by `start_service`, never cleared).
static LOGGER: AtomicBool = AtomicBool::new(false);
/// Ordinary flushes in progress (`debug_hold` waits them out).
#[cfg(feature = "neo-test")]
static FLUSHERS: AtomicU64 = AtomicU64::new(0);
/// neo-test only: flushes other than the panic handler's print nothing
/// (`audio_hda_log_panic` must see its line printed by the panic flush).
#[cfg(feature = "neo-test")]
static HOLD: AtomicBool = AtomicBool::new(false);
/// neo-test only: the panic flush printed the cell's marker line.
#[cfg(feature = "neo-test")]
static PANIC_MARKER: AtomicBool = AtomicBool::new(false);
/// neo-test only: the log thread printed a quarantine's line: 1 if printed,
/// 2 if printed after the service thread acknowledged its exit (the storm
/// cell's gate). Set after the print (relay 925 item 3).
#[cfg(feature = "neo-test")]
static QUARANTINE_LINE: AtomicU64 = AtomicU64::new(0);
/// neo-test only: the storm cell armed the gate (the logger waits for the
/// service's exit before printing a quarantine's line).
#[cfg(feature = "neo-test")]
static QUARANTINE_GATE: AtomicBool = AtomicBool::new(false);

/// neo-test only: wait (as the logger, with naps, bounded) for the service
/// thread's exit when the gate is armed. True if the exit was seen.
#[cfg(feature = "neo-test")]
fn quarantine_gate() -> bool {
    if !QUARANTINE_GATE.load(Ordering::SeqCst) {
        return false;
    }
    for _ in 0..1000 {
        if crate::drivers::audio::hda::service_exited() {
            return true;
        }
        crate::sched::tick_sleep::sleep_ticks(1);
    }
    false
}
/// neo-test only: the panic flush found the queue lock held and printed
/// nothing from the queue (`audio_hda_log_order` requires it).
#[cfg(feature = "neo-test")]
static PANIC_SAW_LOCK_HELD: AtomicBool = AtomicBool::new(false);
/// neo-test only: the drop count the panic flush printed
/// (`audio_hda_log_panic` requires the exact number it overfilled by).
#[cfg(feature = "neo-test")]
static PANIC_DROPPED_PRINTED: AtomicU64 = AtomicU64::new(0);
/// neo-test only: the marker `audio_hda_log_panic` queues.
#[cfg(feature = "neo-test")]
pub const PANIC_MARKER_LINE: &str = "audio-hda: log-panic cell marker (printed by the panic flush)";

/// From now on lines are queued, never printed by the caller. Called by
/// `start_service` before it spawns the service, strip or log thread, so no
/// thread that logs under the driver lock can run before it. Never undone.
/// Says so first, printed as before (screen included): an operator reading
/// a screen-only machine sees where the driver's lines stop.
pub fn start() {
    if LOGGER.load(Ordering::Acquire) {
        return;
    }
    crate::serial_println!(
        "audio-hda: further driver lines go to serial and the log sink only (not the screen); each audio leg's verdict line carries the driver's counters"
    );
    LOGGER.store(true, Ordering::Release);
}

/// Lines dropped since boot because the queue was full.
pub fn dropped_total() -> u64 {
    DROPPED_TOTAL.load(Ordering::Relaxed)
}

/// Queue the line for the `hda-log` thread. Before `start` (the boot probe
/// only, with no driver lock held), print it at once.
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
    {
        FLUSHERS.fetch_add(1, Ordering::SeqCst);
        if HOLD.load(Ordering::SeqCst) {
            FLUSHERS.fetch_sub(1, Ordering::SeqCst);
            return;
        }
    }
    flush_unheld(false);
    #[cfg(feature = "neo-test")]
    FLUSHERS.fetch_sub(1, Ordering::SeqCst);
}

/// The `hda-log` thread's flush: [`flush`], marked as the logger's (the
/// storm cell's witness counts only the logger's prints).
pub fn flush_logger() {
    #[cfg(feature = "neo-test")]
    {
        FLUSHERS.fetch_add(1, Ordering::SeqCst);
        if HOLD.load(Ordering::SeqCst) {
            FLUSHERS.fetch_sub(1, Ordering::SeqCst);
            return;
        }
    }
    flush_unheld(true);
    #[cfg(feature = "neo-test")]
    FLUSHERS.fetch_sub(1, Ordering::SeqCst);
}

#[cfg_attr(not(feature = "neo-test"), allow(unused_variables))]
fn flush_unheld(logger: bool) {
    let mut line = LineBuf::new();
    loop {
        let got = QUEUE.lock().pop(&mut line);
        if !got {
            break;
        }
        #[cfg(feature = "neo-test")]
        let quarantine = logger && line.as_str().starts_with("audio-hda: quarantined ");
        // The storm cell's gate: the logger holds the quarantine's line until
        // the service thread has acknowledged its exit (bounded).
        #[cfg(feature = "neo-test")]
        let after_exit = quarantine && quarantine_gate();
        out(format_args!("{}\n", line.as_str()));
        // Published after the print (relay 925 item 3): the witness can't
        // be seen before the line is out.
        #[cfg(feature = "neo-test")]
        if quarantine {
            QUARANTINE_LINE.store(if after_exit { 2 } else { 1 }, Ordering::SeqCst);
        }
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

/// The panic handler's flush. It never waits for the queue lock (this CPU
/// may hold it) and never prints with it held: each line is copied out
/// under a `try_lock`, the guard dropped, then the line printed with the
/// panic path's own serial printing.
pub fn panic_flush() {
    let mut line = LineBuf::new();
    loop {
        let Some(mut q) = QUEUE.try_lock() else {
            crate::serial_println!("audio-hda: queued log lines not printed (queue lock held)");
            #[cfg(feature = "neo-test")]
            PANIC_SAW_LOCK_HELD.store(true, Ordering::Release);
            break;
        };
        let got = q.pop(&mut line);
        drop(q);
        if !got {
            break;
        }
        crate::serial_println!("{}", line.as_str());
        #[cfg(feature = "neo-test")]
        if line.as_str() == PANIC_MARKER_LINE {
            PANIC_MARKER.store(true, Ordering::Release);
        }
    }
    let dropped = DROPPED.swap(0, Ordering::Relaxed);
    #[cfg(feature = "neo-test")]
    PANIC_DROPPED_PRINTED.store(dropped, Ordering::Release);
    if dropped != 0 {
        crate::serial_println!(
            "audio-hda: {} log line(s) dropped (queue full; {} since boot)",
            dropped,
            dropped_total()
        );
    }
}

/// Lines are being queued, not printed (`start` has run).
#[allow(dead_code)] // gate-consumed
pub fn logger_running() -> bool {
    LOGGER.load(Ordering::Acquire)
}

/// neo-test only: hold every flush but the panic handler's.
#[cfg(feature = "neo-test")]
#[allow(dead_code)] // one cell's seam
pub fn debug_hold() {
    HOLD.store(true, Ordering::SeqCst);
    // An ordinary flush that started before the hold could still take the
    // cell's marker: wait it out. Each side stores then loads the other's
    // variable (SeqCst), so a flush either sees the hold or is counted here.
    while FLUSHERS.load(Ordering::SeqCst) != 0 {
        core::hint::spin_loop();
    }
}

/// neo-test only: the log thread has printed a quarantine's line, after the
/// service thread acknowledged its exit (the storm cell's gate armed).
#[cfg(feature = "neo-test")]
#[allow(dead_code)] // one cell's check
pub fn quarantine_line_printed() -> bool {
    QUARANTINE_LINE.load(Ordering::SeqCst) == 2
}

/// neo-test only: arm the storm cell's gate.
#[cfg(feature = "neo-test")]
#[allow(dead_code)] // one cell's seam
pub fn debug_arm_quarantine_gate() {
    QUARANTINE_GATE.store(true, Ordering::SeqCst);
}

/// neo-test only: the panic flush found the queue lock held.
#[cfg(feature = "neo-test")]
#[allow(dead_code)] // one cell's check
pub fn panic_saw_lock_held() -> bool {
    PANIC_SAW_LOCK_HELD.load(Ordering::Acquire)
}

/// neo-test only: the drop count the panic flush printed (0 if none).
#[cfg(feature = "neo-test")]
#[allow(dead_code)] // one cell's check
pub fn panic_dropped_printed() -> u64 {
    PANIC_DROPPED_PRINTED.load(Ordering::Acquire)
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
