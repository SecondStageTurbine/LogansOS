// SPDX-License-Identifier: MPL-2.0
//! 16550 UART serial driver.
//!
//! Used for kernel debug output before — and after — the framebuffer is
//! available. QEMU forwards COM1 to stdout via `-serial stdio`, so every
//! `serial_println!` shows up in your terminal. Hardware boards typically
//! expose a serial console too; this is the same code path.
//!
//! Phase 0 uses this for boot diagnostics. Phase 1 will keep it as the
//! kernel debug log even after we have a graphical console, the same way
//! Linux keeps `dmesg` going forever.

use core::fmt::{self, Write};
#[cfg(any(feature = "fb-progress-console", feature = "power-stop-cpus"))]
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;
use uart_16550::SerialPort;

/// COM1 base I/O port.
const COM1: u16 = 0x3F8;

/// The single serial port the kernel uses. Wrapped in a spin-mutex so
/// we can call `serial_println!` from anywhere — including interrupt
/// handlers — without tearing.
static SERIAL: Mutex<Option<SerialPort>> = Mutex::new(None);

/// OT-90 P3b: set once K4 has stopped the other CPUs. Printing then goes to
/// the UART (and the fb console, which only tries its locks) and never to
/// the log sink, whose lock a parked CPU may hold.
#[cfg(feature = "power-stop-cpus")]
static STOPPED_WORLD: AtomicBool = AtomicBool::new(false);

/// OT-90 P3b: after K4, every print writes the UART without `SERIAL`'s
/// lock (review #6 item 2): a CPU parked by NMI may hold it for good, and a
/// holdout may still be printing through it. Waiting could be forever;
/// forcing the lock could overlap a live owner. A lock-free write can at
/// worst interleave bytes with a holdout's.
#[cfg(feature = "power-stop-cpus")]
pub fn enter_stopped_world() {
    STOPPED_WORLD.store(true, Ordering::Release);
}

/// The stopped world's print: a second handle on COM1 that only writes the
/// transmit register (COM1 was initialized by `init` long before K4).
#[cfg(feature = "power-stop-cpus")]
fn print_stopped(args: fmt::Arguments) {
    crate::arch::x86_64::without_interrupts(|| {
        #[cfg(feature = "serial-probe")]
        if !presence::uart_present() {
            return;
        }
        // SAFETY: COM1 is initialized; this handle takes no lock and only
        // writes bytes.
        let mut port = unsafe { SerialPort::new(COM1) };
        let _ = port.write_fmt(args);
    });
}

/// Whether K4 has stopped the other CPUs (`log::flush` skips the sink then).
#[cfg(feature = "power-stop-cpus")]
pub fn stopped_world() -> bool {
    STOPPED_WORLD.load(Ordering::Acquire)
}

/// Set by the panic handler (`enter_panic`): from then on `_print` never
/// waits for `SERIAL`.
#[cfg(feature = "fb-progress-console")]
static PANICKING: AtomicBool = AtomicBool::new(false);
/// The UART has been initialized (raw panic writes need that).
#[cfg(feature = "fb-progress-console")]
static READY: AtomicBool = AtomicBool::new(false);

/// Initialize the serial port. Must be called exactly once, very early
/// in `_start`, before any `serial_println!`.
pub fn init() {
    // Serial phase A: a COM1 that does not answer is never written (see
    // `presence`). Feature off: today's unconditional init.
    // (`serial_probe_absent`'s control: today's init, no probe.)
    #[cfg(all(
        feature = "serial-probe",
        not(feature = "neo-test-serial-probe-absent-control")
    ))]
    if !presence::probe() {
        presence::report();
        return;
    }
    let mut port = unsafe { SerialPort::new(COM1) };
    port.init();
    *SERIAL.lock() = Some(port);
    #[cfg(feature = "fb-progress-console")]
    READY.store(true, Ordering::Release);
    #[cfg(all(
        feature = "serial-probe",
        not(feature = "neo-test-serial-probe-absent-control")
    ))]
    presence::report();
}

/// `serial_probe_absent`: whether COM1 was programmed (a port object exists,
/// so prints write it).
#[cfg(feature = "neo-test-serial-probe-absent")]
pub fn port_programmed_for_test() -> bool {
    SERIAL.lock().is_some()
}

/// `serial_probe_absent`: with no UART, the transcript goes to QEMU's debug
/// console (port 0xE9, write-only, never waits).
#[cfg(feature = "neo-test-serial-probe-absent")]
fn debugcon_write(args: fmt::Arguments) {
    struct Debugcon;
    impl Write for Debugcon {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            let mut port: x86_64::instructions::port::Port<u8> =
                x86_64::instructions::port::Port::new(0xe9);
            for &b in s.as_bytes() {
                // SAFETY: QEMU's isa-debugcon; a write has no other effect.
                unsafe { port.write(b) };
            }
            Ok(())
        }
    }
    crate::arch::x86_64::without_interrupts(|| {
        let _ = Debugcon.write_fmt(args);
    });
}

/// Serial phase A (`docs/THINK-2026-12-13-serial-phase-a.md` section 1): is a
/// 16550 at COM1? Decided once, before the port is programmed, and kept so the
/// verdict can be reported to each recipient (the boot mirror, a block log
/// sink) when it becomes ready: an absent UART's report must not be lost.
#[cfg(feature = "serial-probe")]
pub mod presence {
    use core::fmt;
    use core::sync::atomic::{AtomicU8, Ordering};
    use x86_64::instructions::port::Port;

    const UNKNOWN: u8 = 0;
    const PRESENT: u8 = 1;
    const ABSENT: u8 = 2;
    static STATE: AtomicU8 = AtomicU8::new(UNKNOWN);
    /// Both scratch patterns read back (1) or not (0).
    static SCR_OK: AtomicU8 = AtomicU8::new(0);
    /// The line-status register as the probe read it.
    static LSR: AtomicU8 = AtomicU8::new(0);

    /// Probe COM1: the scratch register must hold two patterns (it is saved
    /// and restored), and LSR must not read all ones (an I/O read nothing
    /// decodes; Linux's 8250 driver treats it as "no UART here"). Returns
    /// whether a UART answered. Runs once, on the BSP, before any print.
    pub fn probe() -> bool {
        let mut scratch: Port<u8> = Port::new(super::COM1 + 7);
        let mut lsr: Port<u8> = Port::new(super::COM1 + 5);
        // SAFETY: legacy COM1 registers. Reads have no side effect on a
        // 16550's scratch or line-status registers; the scratch register's
        // value is put back.
        let (ok, status) = unsafe {
            let saved = scratch.read();
            scratch.write(0x5a);
            let a = scratch.read();
            scratch.write(0xa5);
            let b = scratch.read();
            scratch.write(saved);
            (a == 0x5a && b == 0xa5, lsr.read())
        };
        let present = crate::drivers::console::serial_logic::presence_verdict(ok, status);
        SCR_OK.store(ok as u8, Ordering::Relaxed);
        LSR.store(status, Ordering::Relaxed);
        STATE.store(if present { PRESENT } else { ABSENT }, Ordering::Release);
        present
    }

    /// Whether COM1 may be written: not before the probe said absent.
    #[inline]
    pub fn uart_present() -> bool {
        STATE.load(Ordering::Acquire) != ABSENT
    }

    /// The report line's arguments, from the stored verdict (never the port).
    fn with_line(f: impl FnOnce(fmt::Arguments)) {
        let state = STATE.load(Ordering::Acquire);
        let word = match state {
            PRESENT => "present",
            ABSENT => "absent",
            _ => "unknown",
        };
        f(format_args!(
            "uart: com1 {} scr_ok={} lsr={:#04x}\n",
            word,
            SCR_OK.load(Ordering::Relaxed),
            LSR.load(Ordering::Relaxed)
        ));
    }

    /// The verdict, through every recipient that is up (at `init`, the UART
    /// alone when present).
    pub fn report() {
        with_line(super::_print);
    }

    /// The verdict to the boot mirror, which starts after the probe.
    #[cfg(feature = "fb-progress-console")]
    pub fn report_to_mirror() {
        with_line(crate::drivers::fb::progress::write_fmt);
        #[cfg(feature = "neo-test-serial-probe-absent")]
        MIRROR_REPORTED.store(
            crate::drivers::fb::progress::active_for_test(),
            Ordering::Release,
        );
    }

    /// `serial_probe_absent`: the report reached the mirror while it was on.
    #[cfg(feature = "neo-test-serial-probe-absent")]
    static MIRROR_REPORTED: core::sync::atomic::AtomicBool =
        core::sync::atomic::AtomicBool::new(false);

    #[cfg(feature = "neo-test-serial-probe-absent")]
    pub fn mirror_reported_for_test() -> bool {
        MIRROR_REPORTED.load(Ordering::Acquire)
    }

    /// `serial_probe_absent`: the verdict (`None` before the probe ran).
    #[cfg(feature = "neo-test-serial-probe-absent")]
    pub fn verdict_for_test() -> Option<bool> {
        match STATE.load(Ordering::Acquire) {
            PRESENT => Some(true),
            ABSENT => Some(false),
            _ => None,
        }
    }

    /// The verdict to a block log sink that has just been installed.
    pub fn report_to_sink() {
        with_line(crate::log::write_fmt);
    }
}

/// Panic path (Janus F4): from here on every print goes to the screen FIRST
/// and never blocks on `SERIAL`, whose holder may be the CPU that panicked.
/// Called once by the panic handler, after the console takeover.
#[cfg(feature = "fb-progress-console")]
pub fn enter_panic() {
    PANICKING.store(true, Ordering::Release);
}

/// A print on the panic path: the screen mirror first, then the UART through
/// `SERIAL` if it is free, else directly (an interleaved byte with another
/// CPU is the price; waiting could be forever). The log sink only ever
/// try-locks.
#[cfg(feature = "fb-progress-console")]
fn print_panicking(args: fmt::Arguments) {
    crate::drivers::fb::progress::write_fmt(args);
    crate::arch::x86_64::without_interrupts(|| {
        let guard = if panic_serial_waits() {
            Some(SERIAL.lock())
        } else {
            SERIAL.try_lock()
        };
        match guard {
            Some(mut guard) => {
                if let Some(port) = guard.as_mut() {
                    let _ = port.write_fmt(args);
                }
            }
            None if READY.load(Ordering::Acquire) => {
                // SAFETY: COM1 was initialized by `init`; on the panic path a
                // second, lock-free handle only writes the transmit register.
                let mut port = unsafe { SerialPort::new(COM1) };
                let _ = port.write_fmt(args);
            }
            None => {}
        }
    });
    crate::log::write_fmt_panicking(args);
}

/// `fb_panic_holding_serial` control: the panic path waits for `SERIAL` (the
/// pre-fix behaviour, which hangs when the panicking CPU holds it).
#[cfg(feature = "fb-progress-console")]
const fn panic_serial_waits() -> bool {
    cfg!(feature = "neo-test-fb-panic-holding-serial-control")
}

/// `fb_panic_holding_serial`: panic while this CPU holds `SERIAL`, as a CPU
/// that panicked mid-print does. The guard is never released.
#[cfg(feature = "neo-test-fb-panic-holding-serial")]
pub fn panic_holding_lock_for_test() -> ! {
    let guard = SERIAL.lock();
    core::mem::forget(guard);
    panic!("fb_panic_holding_serial: panicked holding SERIAL");
}

/// `ot90_stop_wedged`: take `SERIAL` (waiting for a holder to finish) and
/// never release it.
#[cfg(feature = "neo-test-ot90-stop-wedged")]
pub fn hold_forever_for_test() {
    loop {
        if let Some(guard) = SERIAL.try_lock() {
            core::mem::forget(guard);
            return;
        }
        core::hint::spin_loop();
    }
}

/// `fb_gp_holding_serial` (#52 review, item 4): a kernel-mode #GP while this
/// CPU holds `SERIAL`, as a fault in the middle of a print would be. The
/// guard is never released; the fatal-trap path must reach the panic screen
/// without printing first.
#[cfg(feature = "neo-test-fb-gp-holding-serial")]
pub fn gp_holding_lock_for_test() -> ! {
    x86_64::instructions::interrupts::disable();
    let guard = SERIAL.lock();
    core::mem::forget(guard);
    // SAFETY: a load through a non-canonical address raises #GP(0) before
    // any memory is read; the fatal path never returns here.
    unsafe {
        core::arch::asm!(
            "mov {0}, qword ptr [{0}]",
            inout(reg) 0x8000_0000_0000_0000u64 => _,
            options(nostack, readonly)
        );
    }
    panic!("fb_gp_holding_serial: the non-canonical load did not fault");
}

/// Whether `SERIAL` is held (by anyone).
#[cfg(feature = "neo-test-fb-panic-holding-serial")]
pub fn locked_for_test() -> bool {
    SERIAL.is_locked()
}

/// Write a formatted string to the serial port. If the port hasn't been
/// initialized yet, the bytes are silently dropped — this is intentional
/// so that very-early panics don't recurse.
pub fn _print(args: fmt::Arguments) {
    #[cfg(feature = "fb-progress-console")]
    if PANICKING.load(Ordering::Acquire) {
        print_panicking(args);
        return;
    }
    #[cfg(feature = "power-stop-cpus")]
    if STOPPED_WORLD.load(Ordering::Acquire) {
        print_stopped(args);
        #[cfg(feature = "fb-progress-console")]
        crate::drivers::fb::progress::write_fmt(args);
        return;
    }
    #[cfg(not(feature = "serial-timing"))]
    crate::arch::x86_64::without_interrupts(|| {
        if let Some(port) = SERIAL.lock().as_mut() {
            // `write_fmt` on SerialPort is infallible in practice (writes go
            // to a hardware FIFO), so we ignore the Result.
            let _ = port.write_fmt(args);
        }
    });
    // Serial phase A: the same write, timed (lock wait included: the caller
    // pays it). Counted only when a port exists.
    #[cfg(feature = "serial-timing")]
    {
        let t0 = timing::now();
        let wrote = crate::arch::x86_64::without_interrupts(|| {
            if let Some(port) = SERIAL.lock().as_mut() {
                let _ = port.write_fmt(args);
                true
            } else {
                false
            }
        });
        if wrote {
            timing::UART.record(t0);
        }
    }
    // OT-61 C1.1: feed the silence watchdog. "No panic, total silence" is the
    // shape of the threads_futex hang, so the absence of output is the most
    // general trigger available for a self-describing state dump.
    #[cfg(feature = "neo-test")]
    crate::sched::wake_trace::note_output();
    crate::log::write_fmt(args);
    #[cfg(feature = "neo-test-serial-probe-absent")]
    debugcon_write(args);
    // Zenbook lane: the screen is the log on a target with no serial port.
    #[cfg(all(feature = "fb-progress-console", not(feature = "serial-timing")))]
    crate::drivers::fb::progress::write_fmt(args);
    // Serial phase A: the mirror half, timed while the mirror is drawing.
    #[cfg(all(feature = "fb-progress-console", feature = "serial-timing"))]
    {
        let t0 = timing::now();
        if crate::drivers::fb::progress::write_fmt_timed(args) {
            timing::MIRROR.record(t0);
        }
    }
}

/// `_print` without the progress-console mirror: the serial port and the log
/// sink only. The no-IOMMU notice writes the console itself, through
/// `progress::write_fmt_drawn`, so it can record that the line was drawn
/// (review 488 on #171) without drawing it twice.
#[cfg(all(feature = "dma-isolation", feature = "fb-progress-console"))]
pub fn print_except_progress(args: fmt::Arguments) {
    if PANICKING.load(Ordering::Acquire) {
        _print(args);
        return;
    }
    crate::arch::x86_64::without_interrupts(|| {
        if let Some(port) = SERIAL.lock().as_mut() {
            let _ = port.write_fmt(args);
        }
    });
    #[cfg(feature = "neo-test")]
    crate::sched::wake_trace::note_output();
    crate::log::write_fmt(args);
}

/// Serial-ONLY formatted write, safe to call from an interrupt handler.
///
/// `_print` also feeds `crate::log::write_fmt`, whose block-device sink takes a
/// plain spin lock with interrupts **enabled** (`log::block_sink::write_fmt` →
/// `SINK.lock()`). A diagnostic printed from the timer ISR through that path
/// would self-deadlock the moment a tick landed while this same CPU already
/// held the sink lock. This variant touches only COM1, inside
/// `without_interrupts` — the identical discipline `_print` already uses for the
/// UART itself, which is why `serial_println!` is documented as callable from
/// interrupt handlers. QEMU forwards COM1 to the captured serial log, which is
/// exactly where a gate diagnostic has to land.
///
/// `neo-test`-gated: no production kernel path prints from an ISR. OT-90's
/// power paths (`power-control`) use it too, with interrupts disabled for the
/// register writes.
#[cfg(any(feature = "neo-test", feature = "power-control"))]
pub fn _print_isr(args: fmt::Arguments) {
    #[cfg(feature = "power-stop-cpus")]
    if STOPPED_WORLD.load(Ordering::Acquire) {
        print_stopped(args);
        return;
    }
    crate::arch::x86_64::without_interrupts(|| {
        if let Some(port) = SERIAL.lock().as_mut() {
            let _ = port.write_fmt(args);
        }
    });
    // The dump's own output re-arms the silence window, which is what makes
    // successive dumps self-space instead of repeating every tick.
    #[cfg(feature = "neo-test")]
    crate::sched::wake_trace::note_output();
}

/// Write raw bytes to the serial port. Used by `sys_write` to forward user
/// process output verbatim — no formatting, no UTF-8 validation, just bytes.
/// Same silent-drop-before-init contract as `_print`.
pub fn write_bytes(bytes: &[u8]) {
    #[cfg(not(feature = "serial-timing"))]
    crate::arch::x86_64::without_interrupts(|| {
        if let Some(port) = SERIAL.lock().as_mut() {
            for &b in bytes {
                port.send(b);
            }
        }
    });
    // Serial phase A: timed, as in `_print`.
    #[cfg(feature = "serial-timing")]
    {
        let t0 = timing::now();
        let wrote = crate::arch::x86_64::without_interrupts(|| {
            if let Some(port) = SERIAL.lock().as_mut() {
                for &b in bytes {
                    port.send(b);
                }
                true
            } else {
                false
            }
        });
        if wrote {
            timing::UART.record(t0);
        }
    }
    // Userland output counts as liveness too — the battery's own progress lines
    // arrive through here, and they are what stops when it hangs.
    #[cfg(feature = "neo-test")]
    crate::sched::wake_trace::note_output();
    if let Ok(s) = core::str::from_utf8(bytes) {
        crate::log::write_fmt(format_args!("{}", s));
    }
}

/// Try to read one byte from COM1 without blocking. Used by the default-off
/// serial stdin syscall path.
#[cfg(feature = "serial-stdin")]
pub fn try_read_byte() -> Option<u8> {
    crate::arch::x86_64::without_interrupts(|| {
        let mut serial = SERIAL.lock();
        let port = serial.as_mut()?;
        // SAFETY: `uart_16550` performs the 16550 PIO/MMIO-equivalent RX read
        // only after its line-status check reports a queued byte; the serial
        // mutex keeps the port register access serialized with writers.
        port.try_receive().ok()
    })
}

/// Serial phase A (`docs/THINK-2026-12-13-serial-phase-a.md` section 2): what
/// a print costs on this machine, per half (the UART write with its lock wait;
/// the boot mirror's draw). Shared relaxed counters, not per-CPU: early prints
/// run before GS is set up, and the shared line's traffic is small against a
/// UART write.
#[cfg(feature = "serial-timing")]
pub mod timing {
    use core::sync::atomic::{AtomicU64, Ordering};

    pub struct Half {
        count: AtomicU64,
        total: AtomicU64,
        worst: AtomicU64,
    }

    pub static UART: Half = Half::new();
    pub static MIRROR: Half = Half::new();

    #[inline]
    pub fn now() -> u64 {
        // SAFETY: RDTSC has no side effects.
        unsafe { core::arch::x86_64::_rdtsc() }
    }

    impl Half {
        const fn new() -> Self {
            Self {
                count: AtomicU64::new(0),
                total: AtomicU64::new(0),
                worst: AtomicU64::new(0),
            }
        }

        #[inline]
        pub fn record(&self, start: u64) {
            let cycles = now().wrapping_sub(start);
            self.count.fetch_add(1, Ordering::Relaxed);
            self.total.fetch_add(cycles, Ordering::Relaxed);
            self.worst.fetch_max(cycles, Ordering::Relaxed);
        }

        /// (count, total cycles, worst cycles).
        pub fn snapshot(&self) -> (u64, u64, u64) {
            (
                self.count.load(Ordering::Relaxed),
                self.total.load(Ordering::Relaxed),
                self.worst.load(Ordering::Relaxed),
            )
        }
    }

    /// One `serial-timing:` line: microseconds when the TSC rate is known,
    /// cycles (and `tsc_hz=0`) when it is not.
    pub fn summary(when: &str) {
        #[cfg(feature = "lapic-timer")]
        let hz = crate::arch::x86_64::lapic_timer::tsc_hz();
        #[cfg(not(feature = "lapic-timer"))]
        let hz = 0;
        let (un, ut, uw) = UART.snapshot();
        let (mn, mt, mw) = MIRROR.snapshot();
        use crate::drivers::console::serial_logic::cycles_to_us;
        match (
            cycles_to_us(ut, hz),
            cycles_to_us(uw, hz),
            cycles_to_us(mt, hz),
            cycles_to_us(mw, hz),
        ) {
            (Some(ut), Some(uw), Some(mt), Some(mw)) => {
                crate::serial_println!(
                    "serial-timing: at={} uart n={} total_us={} worst_us={} mirror n={} total_us={} worst_us={} tsc_hz={}",
                    when,
                    un,
                    ut,
                    uw,
                    mn,
                    mt,
                    mw,
                    hz
                );
            }
            _ => {
                crate::serial_println!(
                    "serial-timing: at={} uart n={} total_cycles={} worst_cycles={} mirror n={} total_cycles={} worst_cycles={} tsc_hz=0",
                    when,
                    un,
                    ut,
                    uw,
                    mn,
                    mt,
                    mw
                );
            }
        }
    }
}

/// Serial phase A (`print-throttle`): a per-site print budget. The first
/// `limit` calls print `args`; the next prints one line saying the rest are
/// suppressed (`site` names it; the site's own counter keeps the total);
/// later calls print nothing. Lock-free: callable under any lock or from an
/// ISR. Returns whether it printed anything.
#[cfg(feature = "print-throttle")]
pub fn throttled(
    throttle: &crate::drivers::console::serial_logic::Throttle,
    site: &str,
    args: fmt::Arguments,
) -> bool {
    use crate::drivers::console::serial_logic::Verdict;
    // `print_throttle_sites`' control: every line, as before.
    let verdict = if cfg!(feature = "neo-test-print-throttle-sites-control") {
        Verdict::Print
    } else {
        throttle.check()
    };
    match verdict {
        Verdict::Print => {
            crate::serial_println!("{}", args);
            true
        }
        Verdict::Suppress => {
            crate::serial_println!(
                "{}: lines throttled after {} (its counter keeps the total)",
                site,
                throttle.limit()
            );
            true
        }
        Verdict::Silent => false,
    }
}

/// Like `print!` but goes to the serial console.
#[macro_export]
macro_rules! serial_print {
    ($($arg:tt)*) => {
        $crate::drivers::console::serial::_print(format_args!($($arg)*));
    };
}

/// Like `println!` but goes to the serial console.
#[macro_export]
macro_rules! serial_println {
    () => { $crate::serial_print!("\n") };
    ($($arg:tt)*) => {
        $crate::drivers::console::serial::_print(format_args!("{}\n", format_args!($($arg)*)));
    };
}

/// Like `serial_println!` but safe from an interrupt handler: COM1 only, no
/// block-device log sink (see [`crate::drivers::console::serial::_print_isr`]).
#[cfg(any(feature = "neo-test", feature = "power-control"))]
#[macro_export]
macro_rules! serial_println_isr {
    () => { $crate::drivers::console::serial::_print_isr(format_args!("\n")) };
    ($($arg:tt)*) => {
        $crate::drivers::console::serial::_print_isr(format_args!("{}\n", format_args!($($arg)*)));
    };
}
