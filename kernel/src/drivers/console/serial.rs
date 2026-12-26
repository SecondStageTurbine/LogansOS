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

use crate::sync::spin::Mutex;
use core::fmt::{self, Write};
#[cfg(any(
    feature = "fb-progress-console",
    feature = "power-stop-cpus",
    serial_b0
))]
use core::sync::atomic::{AtomicBool, Ordering};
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
    #[cfg(serial_b0)]
    let mut owner = false;
    crate::arch::x86_64::without_interrupts(|| {
        // B0: a panic claim overrides the stopped world (the gate is before
        // the first byte).
        #[cfg(serial_b0)]
        if gate(Entry::Stopped) {
            owner = true;
            return;
        }
        #[cfg(serial_verdict)]
        if !presence::uart_present() {
            return;
        }
        // SAFETY: COM1 is initialized; this handle takes no lock and only
        // writes bytes.
        let mut port = unsafe { SerialPort::new(COM1) };
        let _ = port.write_fmt(args);
        #[cfg(feature = "neo-test-com1-count")]
        note_com1_write();
    });
    #[cfg(serial_b0)]
    if owner {
        uart_panicking(args);
    }
}

/// Whether K4 has stopped the other CPUs (`log::flush` skips the sink then).
#[cfg(feature = "power-stop-cpus")]
pub fn stopped_world() -> bool {
    STOPPED_WORLD.load(Ordering::Acquire)
}

/// Set by the panic handler (`enter_panic`): from then on `_print` never
/// waits for `SERIAL`. (B0 routes on its claim word instead: `gate`.)
#[cfg(feature = "fb-progress-console")]
static PANICKING: AtomicBool = AtomicBool::new(false);
/// The UART has been initialized (raw panic writes need that). With the
/// presence probe, only a UART that answered is initialized.
#[cfg(any(feature = "fb-progress-console", serial_b0))]
static READY: AtomicBool = AtomicBool::new(false);

/// Serial phase B0 (`docs/THINK-2026-12-13-serial-phase-b0.md`): the first
/// panic's CPU (its APIC id, read with CPUID, never through GS), or
/// `NO_PANIC`. Console builds have the same claim in `progress::panic_takeover`.
#[cfg(serial_b0)]
static PANIC_CPU: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(NO_PANIC);
#[cfg(serial_b0)]
const NO_PANIC: u32 = u32::MAX;
/// B0: the forced (lock-free) write's marker line has been written.
#[cfg(serial_b0)]
static FORCED_MARKED: AtomicBool = AtomicBool::new(false);

/// This CPU's APIC id, without GS (the derivation `panic_takeover` uses).
#[cfg(serial_b0)]
fn cpu_apic_id() -> u32 {
    use core::arch::x86_64::{__cpuid, __cpuid_count};
    let max_leaf = __cpuid(0).eax;
    // Leaf 0xB only when it exists; otherwise `panic_cpu_id` ignores these.
    let (leaf_b_ebx, leaf_b_edx) = if max_leaf >= 0xb {
        let leaf_b = __cpuid_count(0xb, 0);
        (leaf_b.ebx, leaf_b.edx)
    } else {
        (0, 0)
    };
    crate::drivers::fb::progress_logic::panic_cpu_id(
        max_leaf,
        leaf_b_ebx,
        leaf_b_edx,
        __cpuid(1).ebx,
    )
}

/// OT-134 F0b: the claim word, for the fatal reporter, which claims it by
/// the same compare-exchange and the same identity.
#[cfg(all(serial_b0, not(feature = "fatal-report-via-panic")))]
pub fn panic_claim_word() -> &'static core::sync::atomic::AtomicU32 {
    &PANIC_CPU
}

/// B0: claim the panic for this CPU. False for every panic after the first,
/// on this CPU (a recursion) or another: the caller halts before printing.
#[cfg(serial_b0)]
pub fn panic_claim() -> bool {
    PANIC_CPU
        .compare_exchange(NO_PANIC, cpu_apic_id(), Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

/// B0's UART entry points, for `gate` and its test witness.
#[cfg(serial_b0)]
#[derive(Clone, Copy)]
#[allow(dead_code)] // each entry point exists only with its feature
enum Entry {
    Print = 0,
    PrintIsr = 1,
    WriteBytes = 2,
    UartOnly = 3,
    Stopped = 4,
    Read = 5,
}

/// B0 test witness: entries that halted at the gate, per entry point.
#[cfg(all(serial_b0, feature = "neo-test-serial-b0"))]
static GATE_HALTS: [core::sync::atomic::AtomicU32; 6] =
    [const { core::sync::atomic::AtomicU32::new(0) }; 6];
/// B0 test witness: panics that lost the claim (and halted).
#[cfg(all(serial_b0, feature = "neo-test-serial-b0"))]
static CLAIM_LOSERS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// `panic_serial_nmi_window`'s control: route on a second, later flag (r1's
/// design), which leaves the window the scenario's NMI must not hit.
#[cfg(all(serial_b0, feature = "neo-test-serial-b0-nmi-window-control"))]
static ROUTED_LATE: AtomicBool = AtomicBool::new(false);

/// B0 (`docs/THINK-2026-12-13-serial-phase-b0.md` section 2.1): the first
/// thing every UART entry point does. The claim word is the routing: no
/// panic claimed (false: the entry point runs as on main); claimed by this
/// CPU (true: the owner's path); claimed by another CPU (halt, here, before
/// any lock or byte).
#[cfg(serial_b0)]
#[inline]
fn gate(entry: Entry) -> bool {
    let owner = PANIC_CPU.load(Ordering::Acquire);
    if owner == NO_PANIC {
        return false;
    }
    #[cfg(feature = "neo-test-serial-b0-nmi-window-control")]
    if !ROUTED_LATE.load(Ordering::Acquire) {
        return false;
    }
    if owner != cpu_apic_id() {
        #[cfg(feature = "neo-test-serial-b0")]
        GATE_HALTS[entry as usize].fetch_add(1, Ordering::AcqRel);
        let _ = entry;
        crate::arch::halt_forever();
    }
    true
}

/// `panic_serial_nmi_window`'s control: the late routing flag's store.
#[cfg(all(serial_b0, feature = "neo-test-serial-b0-nmi-window-control"))]
pub fn route_late_for_test() {
    ROUTED_LATE.store(true, Ordering::Release);
}

/// B0 test witness: a lost claim, recorded before the loser halts.
#[cfg(all(serial_b0, feature = "neo-test-serial-b0"))]
pub fn note_claim_loser_for_test() {
    CLAIM_LOSERS.fetch_add(1, Ordering::AcqRel);
}

/// B0 test witness: UART sections a non-owner completed after the claim.
#[cfg(all(serial_b0, feature = "neo-test-serial-b0"))]
static POST_CLAIM_SECTIONS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// B0 test witness: an ordinary (non-owner) UART section ended; counted if
/// the panic was claimed by then.
#[cfg(feature = "neo-test-serial-b0")]
fn note_section_done() {
    #[cfg(serial_b0)]
    if PANIC_CPU.load(Ordering::Acquire) != NO_PANIC {
        POST_CLAIM_SECTIONS.fetch_add(1, Ordering::AcqRel);
    }
}

/// B0 test witness: post-claim ordinary UART sections.
#[cfg(all(serial_b0, feature = "neo-test-serial-b0"))]
pub fn post_claim_sections_for_test() -> u32 {
    POST_CLAIM_SECTIONS.load(Ordering::Acquire)
}

/// B0 test witness: whether a panic has been claimed.
#[cfg(all(serial_b0, feature = "neo-test-serial-b0"))]
pub fn claimed_for_test() -> bool {
    PANIC_CPU.load(Ordering::Acquire) != NO_PANIC
}

/// B0 test witness: lost claims so far.
#[cfg(all(serial_b0, feature = "neo-test-serial-b0"))]
pub fn claim_losers_for_test() -> u32 {
    CLAIM_LOSERS.load(Ordering::Acquire)
}

/// B0 test witness: gate halts per entry point (print, print_isr,
/// write_bytes, uart_only, stopped, read).
#[cfg(all(serial_b0, feature = "neo-test-serial-b0"))]
pub fn gate_halts_for_test() -> [u32; 6] {
    core::array::from_fn(|i| GATE_HALTS[i].load(Ordering::Acquire))
}

/// B0: the owner's UART write. One try of `SERIAL`; if it is held and the
/// port was programmed (`READY`), a lock-free handle, after a one-time
/// marker. Never waits for `SERIAL`; the UART's own per-byte polling stays.
#[cfg(serial_b0)]
fn uart_panicking(args: fmt::Arguments) {
    #[cfg(feature = "neo-test-debugcon-transcript")]
    debugcon_write(args);
    crate::arch::x86_64::without_interrupts(|| match SERIAL.try_lock() {
        Some(mut guard) => {
            if let Some(port) = guard.as_mut() {
                let _ = port.write_fmt(args);
                #[cfg(feature = "neo-test-com1-count")]
                note_com1_write();
            }
        }
        None if READY.load(Ordering::Acquire) => {
            // SAFETY: COM1 was programmed by `init` (READY is stored after);
            // this second handle only polls LSR and writes the transmit
            // register.
            let mut port = unsafe { SerialPort::new(COM1) };
            if !FORCED_MARKED.swap(true, Ordering::AcqRel) {
                let _ = port.write_str("[serial] panic: SERIAL held, unlocked writes (forced=1)\n");
                #[cfg(feature = "neo-test-com1-count")]
                note_com1_write();
            }
            let _ = port.write_fmt(args);
            #[cfg(feature = "neo-test-com1-count")]
            note_com1_write();
        }
        None => {}
    });
}

/// B0 scenarios: the CPU that won the claim.
#[cfg(all(serial_b0, feature = "neo-test-serial-b0"))]
pub fn panic_cpu_for_test() -> Option<u32> {
    match PANIC_CPU.load(Ordering::Acquire) {
        NO_PANIC => None,
        id => Some(id),
    }
}

/// B0 scenarios: this CPU's APIC id.
#[cfg(all(serial_b0, feature = "neo-test-serial-b0"))]
pub fn cpu_id_for_test() -> u32 {
    cpu_apic_id()
}

#[cfg(all(feature = "neo-test-serial-b0", feature = "fb-progress-console"))]
compile_error!("the serial B0 scenarios must be built without `fb-progress-console`");

/// B0 scenarios: whether the forced write ran (its marker was written).
#[cfg(all(serial_b0, feature = "neo-test-serial-b0"))]
pub fn forced_for_test() -> bool {
    FORCED_MARKED.load(Ordering::Acquire)
}

/// Initialize the serial port. Must be called exactly once, very early
/// in `_start`, before any `serial_println!`.
pub fn init() {
    // Serial phase A: a COM1 that does not answer is not programmed or
    // written after the probe (see `presence`); its report waits for the
    // mirror and the sink. Feature off: today's unconditional init.
    // (`serial_probe_absent`'s control: today's init, no probe.)
    #[cfg(all(serial_verdict, not(feature = "neo-test-serial-probe-absent-control")))]
    if !presence::probe() {
        #[cfg(feature = "neo-test-com1-count")]
        COM1_WRITES.store(0, Ordering::Release);
        return;
    }
    let mut port = unsafe { SerialPort::new(COM1) };
    port.init();
    // Serial phase A: the UART's one delivery of the report, on the port
    // just programmed, before anything else can print.
    #[cfg(all(
        feature = "serial-probe",
        not(feature = "neo-test-serial-probe-absent-control")
    ))]
    presence::deliver_to_uart(&mut port);
    *SERIAL.lock() = Some(port);
    #[cfg(any(feature = "fb-progress-console", serial_b0))]
    READY.store(true, Ordering::Release);
    // OT-134 F0b: the fatal reporter may write COM1 from here (it never
    // writes a port that was not initialized, or that the probe found
    // absent).
    #[cfg(not(feature = "fatal-report-via-panic"))]
    neo_fatal::uart::set_ready();
    // The probe scenarios count COM1 writes from here (the epoch, in the
    // probe build and its control alike).
    #[cfg(feature = "neo-test-com1-count")]
    COM1_WRITES.store(0, Ordering::Release);
}

/// Serial phase A test hook: COM1 writes since the end of `init` (every
/// writer counts, whatever its path).
#[cfg(feature = "neo-test-com1-count")]
static COM1_WRITES: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

#[cfg(feature = "neo-test-com1-count")]
#[inline]
pub fn note_com1_write() {
    COM1_WRITES.fetch_add(1, Ordering::Relaxed);
}

#[cfg(feature = "neo-test-com1-count")]
pub fn com1_writes_after_probe_for_test() -> u64 {
    COM1_WRITES.load(Ordering::Acquire)
}

/// `serial_probe_absent`: with no UART, the transcript goes to QEMU's debug
/// console (port 0xE9, write-only, never waits).
#[cfg(feature = "neo-test-debugcon-transcript")]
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
#[cfg(serial_verdict)]
pub mod presence {
    #[cfg(feature = "serial-probe")]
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
    /// (B0 builds without `serial-probe` use the verdict only, with no report.)
    #[cfg(feature = "serial-probe")]
    fn with_line<R>(f: impl FnOnce(fmt::Arguments) -> R) -> R {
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
        ))
    }

    /// Deliveries per recipient: successful ones and failed attempts, each
    /// counted (an increment, so a second delivery shows as 2). Never
    /// attempted is (0, 0). No delivery is retried.
    #[cfg(feature = "serial-probe")]
    static DELIVERED_UART: AtomicU8 = AtomicU8::new(0);
    #[cfg(feature = "serial-probe")]
    static DELIVERED_MIRROR: AtomicU8 = AtomicU8::new(0);
    #[cfg(feature = "serial-probe")]
    static DELIVERED_SINK: AtomicU8 = AtomicU8::new(0);
    #[cfg(feature = "serial-probe")]
    static MIRROR_FAILED: AtomicU8 = AtomicU8::new(0);
    #[cfg(feature = "serial-probe")]
    static SINK_FAILED: AtomicU8 = AtomicU8::new(0);

    /// The UART's delivery: on the port `init` just programmed, before it is
    /// published (only the BSP runs; no lock is needed).
    #[cfg(feature = "serial-probe")]
    pub fn deliver_to_uart(port: &mut uart_16550::SerialPort) {
        use core::fmt::Write;
        with_line(|args| {
            let _ = port.write_fmt(args);
        });
        DELIVERED_UART.fetch_add(1, Ordering::AcqRel);
    }

    /// The mirror's delivery, from `progress::start` (BSP, before any AP):
    /// exclusive and acknowledged (every glyph drawn).
    #[cfg(all(feature = "serial-probe", feature = "fb-progress-console"))]
    pub fn deliver_to_mirror() {
        // `serial_probe_absent`'s control has no probe and so no report.
        if cfg!(feature = "neo-test-serial-probe-absent-control") {
            return;
        }
        if with_line(crate::drivers::fb::progress::write_fmt_exclusive) {
            DELIVERED_MIRROR.fetch_add(1, Ordering::AcqRel);
        } else {
            MIRROR_FAILED.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// The sink's delivery, from a successful `install` (normal context,
    /// IF=1): staged in the sink, or failed if the sink is degraded.
    #[cfg(feature = "serial-probe")]
    pub fn deliver_to_sink() {
        if cfg!(feature = "neo-test-serial-probe-absent-control") {
            return;
        }
        if with_line(crate::log::block_sink::write_fmt_waiting) {
            DELIVERED_SINK.fetch_add(1, Ordering::AcqRel);
        } else {
            // Degraded (or gone) between install and this delivery: the line
            // is lost and recorded as a failed attempt, not as never tried.
            SINK_FAILED.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// The mirror delivery's outcome, for the boot summary: `ok`, `failed`,
    /// or `none` (the mirror never started).
    #[cfg(feature = "serial-probe")]
    pub fn mirror_delivery() -> &'static str {
        if DELIVERED_MIRROR.load(Ordering::Acquire) != 0 {
            "ok"
        } else if MIRROR_FAILED.load(Ordering::Acquire) != 0 {
            "failed"
        } else {
            "none"
        }
    }

    /// The sink delivery's outcome, for the summaries: `ok`, `failed`, or
    /// `none` (no sink installed).
    #[cfg(feature = "serial-probe")]
    pub fn sink_delivery() -> &'static str {
        if DELIVERED_SINK.load(Ordering::Acquire) != 0 {
            "ok"
        } else if SINK_FAILED.load(Ordering::Acquire) != 0 {
            "failed"
        } else {
            "none"
        }
    }

    /// The probe scenarios: successful deliveries (uart, mirror, sink).
    #[cfg(feature = "neo-test-serial-probe-hooks")]
    pub fn deliveries_for_test() -> (u8, u8, u8) {
        (
            DELIVERED_UART.load(Ordering::Acquire),
            DELIVERED_MIRROR.load(Ordering::Acquire),
            DELIVERED_SINK.load(Ordering::Acquire),
        )
    }

    /// The probe scenarios: failed attempts (mirror, sink).
    #[cfg(feature = "neo-test-serial-probe-hooks")]
    pub fn failures_for_test() -> (u8, u8) {
        (
            MIRROR_FAILED.load(Ordering::Acquire),
            SINK_FAILED.load(Ordering::Acquire),
        )
    }

    /// The probe scenarios: the verdict (`None` before the probe ran).
    #[cfg(feature = "neo-test-serial-probe-hooks")]
    pub fn verdict_for_test() -> Option<bool> {
        match STATE.load(Ordering::Acquire) {
            PRESENT => Some(true),
            ABSENT => Some(false),
            _ => None,
        }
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
#[cfg(any(feature = "fb-progress-console", serial_b0))]
fn print_panicking(args: fmt::Arguments) {
    print_unlocked(args);
    crate::log::write_fmt_panicking(args);
}

/// [`print_panicking`]'s screen and UART halves, without the log sink.
#[cfg(any(feature = "fb-progress-console", serial_b0))]
fn print_unlocked(args: fmt::Arguments) {
    #[cfg(feature = "fb-progress-console")]
    crate::drivers::fb::progress::write_fmt(args);
    #[cfg(all(
        feature = "fb-progress-console",
        feature = "neo-test-debugcon-transcript"
    ))]
    debugcon_write(args);
    #[cfg(serial_b0)]
    uart_panicking(args);
    #[cfg(feature = "fb-progress-console")]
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
                    #[cfg(feature = "neo-test-com1-count")]
                    note_com1_write();
                }
            }
            None if READY.load(Ordering::Acquire) => {
                // SAFETY: COM1 was initialized by `init`; on the panic path a
                // second, lock-free handle only writes the transmit register.
                let mut port = unsafe { SerialPort::new(COM1) };
                let _ = port.write_fmt(args);
                #[cfg(feature = "neo-test-com1-count")]
                note_com1_write();
            }
            None => {}
        }
    });
}

/// OT-134 F0a: the line of a **terminal NMI**. The NMI halts this CPU and
/// the machine goes on, so this is not a fatal report for the machine: the
/// log sink is not shut, and the line takes the ordinary log route, which on
/// this CPU only stages (B-38's terminal mark, set before this), for another
/// CPU to write out. What it shares with a fatal line: the screen and the
/// UART never wait for `SERIAL`, which the interrupted code may hold, and a
/// CPU that does not own a claimed panic halts at the gate.
#[cfg(not(feature = "fatal-report-flushes"))]
pub fn print_terminal(args: fmt::Arguments) {
    #[cfg(serial_b0)]
    let _ = gate(Entry::Print);
    #[cfg(any(feature = "fb-progress-console", serial_b0))]
    {
        print_unlocked(args);
        crate::log::write_fmt(args);
    }
    #[cfg(not(any(feature = "fb-progress-console", serial_b0)))]
    _print(args);
}

/// OT-134 F0: a line of a fatal trap's report, printed where the trap was
/// taken. Like a panic's lines it never waits for `SERIAL`, whose holder may
/// be the very code that faulted; it claims nothing, so other CPUs go on
/// printing. In a kernel with neither panic route (`serial-panic-blocking`)
/// it is an ordinary print.
#[cfg(not(feature = "fatal-report-flushes"))]
pub fn print_fatal(args: fmt::Arguments) {
    // If a panic is already claimed by another CPU, this CPU halts here,
    // as it would at any print (B0's gate: one owner writes unlocked,
    // CP-125). With no panic, or as its owner, the line goes out.
    #[cfg(serial_b0)]
    let _ = gate(Entry::Print);
    #[cfg(any(feature = "fb-progress-console", serial_b0))]
    print_panicking(args);
    #[cfg(not(any(feature = "fb-progress-console", serial_b0)))]
    _print(args);
}

/// `fb_panic_holding_serial` control: the panic path waits for `SERIAL` (the
/// pre-fix behaviour, which hangs when the panicking CPU holds it).
#[cfg(feature = "fb-progress-console")]
const fn panic_serial_waits() -> bool {
    cfg!(feature = "neo-test-fb-panic-holding-serial-control")
}

/// `fb_panic_holding_serial`: panic while this CPU holds `SERIAL`, as a CPU
/// that panicked mid-print does. The guard is never released.
#[cfg(any(
    feature = "neo-test-fb-panic-holding-serial",
    feature = "neo-test-serial-b0"
))]
pub fn panic_holding_lock_for_test() -> ! {
    let guard = SERIAL.lock();
    core::mem::forget(guard);
    panic!("fb_panic_holding_serial: panicked holding SERIAL");
}

/// `fatal_report_holding_serial`: take `SERIAL` and keep it, as code that
/// faults in the middle of a print would.
#[cfg(feature = "neo-test-fatal-report-holding-serial")]
pub fn hold_lock_for_test() {
    core::mem::forget(SERIAL.lock());
}

/// `ot90_stop_wedged`: take `SERIAL` (waiting for a holder to finish) and
/// never release it.
#[cfg(any(
    feature = "neo-test-ot90-stop-wedged",
    feature = "neo-test-serial-b0-wedged"
))]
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
    // `panic_serial_nested_admission`'s control: r2's gate, at entry.
    #[cfg(all(serial_b0, feature = "neo-test-serial-b0-nested-control"))]
    if gate(Entry::Print) {
        print_panicking(args);
        return;
    }
    #[cfg(feature = "fb-progress-console")]
    if PANICKING.load(Ordering::Acquire) {
        print_panicking(args);
        return;
    }
    // OT-134 F0: a test kernel's fatal trap does not panic; what it and the
    // harness print afterwards must not wait for `SERIAL` either. (In the
    // product the trap panics at once, and the panic's claim routes.)
    #[cfg(all(
        feature = "neo-test",
        not(feature = "fatal-report-flushes"),
        any(feature = "fb-progress-console", serial_b0)
    ))]
    if crate::log::fatal_report_begun() {
        print_fatal(args);
        return;
    }
    #[cfg(feature = "power-stop-cpus")]
    if STOPPED_WORLD.load(Ordering::Acquire) {
        print_stopped(args);
        #[cfg(feature = "fb-progress-console")]
        crate::drivers::fb::progress::write_fmt(args);
        return;
    }
    // `panic_serial_nested_admission`: an interrupt-context print at this
    // point (IF=1, before the UART section), as a timer tick would.
    #[cfg(feature = "neo-test-serial-b0-nested")]
    crate::test_harness::serial_b0_nested_hook();
    #[cfg(serial_b0)]
    let mut owner = false;
    #[cfg(not(feature = "serial-timing"))]
    crate::arch::x86_64::without_interrupts(|| {
        // B0 (r3): the gate is the section's first statement, after IF=0
        // and before the lock: no interrupt can admit a second section here.
        #[cfg(all(serial_b0, not(feature = "neo-test-serial-b0-nested-control")))]
        if gate(Entry::Print) {
            owner = true;
            return;
        }
        if let Some(port) = SERIAL.lock().as_mut() {
            // `write_fmt` on SerialPort is infallible in practice (writes go
            // to a hardware FIFO), so we ignore the Result.
            let _ = port.write_fmt(args);
            #[cfg(feature = "neo-test-com1-count")]
            note_com1_write();
            #[cfg(feature = "neo-test-serial-b0")]
            note_section_done();
        }
    });
    // Serial phase A: the same write, timed (lock wait included: the caller
    // pays it). Counted only when a port exists.
    #[cfg(feature = "serial-timing")]
    crate::arch::x86_64::without_interrupts(|| {
        // B0 (r3): the gate is the section's first statement, after IF=0
        // and before the lock: no interrupt can admit a second section here.
        #[cfg(all(serial_b0, not(feature = "neo-test-serial-b0-nested-control")))]
        if gate(Entry::Print) {
            owner = true;
            return;
        }
        // Both endpoints inside the IF-off section, on this CPU: the lock
        // wait and the write, never a preemption or a migration.
        let t0 = timing::now();
        if let Some(port) = SERIAL.lock().as_mut() {
            let _ = port.write_fmt(args);
            #[cfg(feature = "neo-test-com1-count")]
            note_com1_write();
            #[cfg(feature = "neo-test-serial-b0")]
            note_section_done();
            timing::UART.record(t0);
        }
    });
    #[cfg(serial_b0)]
    if owner {
        print_panicking(args);
        return;
    }
    // OT-61 C1.1: feed the silence watchdog. "No panic, total silence" is the
    // shape of the threads_futex hang, so the absence of output is the most
    // general trigger available for a self-describing state dump.
    #[cfg(feature = "neo-test")]
    crate::sched::wake_trace::note_output();
    crate::log::write_fmt(args);
    #[cfg(feature = "neo-test-debugcon-transcript")]
    debugcon_write(args);
    // Zenbook lane: the screen is the log on a target with no serial port.
    #[cfg(all(feature = "fb-progress-console", not(feature = "serial-timing")))]
    crate::drivers::fb::progress::write_fmt(args);
    // Serial phase A: the mirror half: each attempt made while the mirror was
    // on, dropped draws included (elapsed time, preemption included).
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
            #[cfg(feature = "neo-test-com1-count")]
            note_com1_write();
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
    // `panic_serial_nested_admission`'s control: r2's gate, at entry.
    #[cfg(all(serial_b0, feature = "neo-test-serial-b0-nested-control"))]
    if gate(Entry::PrintIsr) {
        uart_panicking(args);
        return;
    }
    #[cfg(feature = "power-stop-cpus")]
    if STOPPED_WORLD.load(Ordering::Acquire) {
        print_stopped(args);
        return;
    }
    #[cfg(serial_b0)]
    let mut owner = false;
    crate::arch::x86_64::without_interrupts(|| {
        // B0 (r3): the gate is the section's first statement, after IF=0
        // and before the lock: no interrupt can admit a second section here.
        #[cfg(all(serial_b0, not(feature = "neo-test-serial-b0-nested-control")))]
        if gate(Entry::PrintIsr) {
            owner = true;
            return;
        }
        // `panic_serial_nested_admission`: hold this admitted section until
        // the panic is claimed on CPU 0.
        #[cfg(feature = "neo-test-serial-b0-nested")]
        crate::test_harness::serial_b0_nested_hold();
        if let Some(port) = SERIAL.lock().as_mut() {
            let _ = port.write_fmt(args);
            #[cfg(feature = "neo-test-com1-count")]
            note_com1_write();
            #[cfg(feature = "neo-test-serial-b0")]
            note_section_done();
        }
    });
    // B0: UART only, as this entry point always is.
    #[cfg(serial_b0)]
    if owner {
        uart_panicking(args);
    } else {
        #[cfg(feature = "neo-test")]
        crate::sched::wake_trace::note_output();
    }
    // The dump's own output re-arms the silence window, which is what makes
    // successive dumps self-space instead of repeating every tick.
    #[cfg(all(not(serial_b0), feature = "neo-test"))]
    crate::sched::wake_trace::note_output();
}

/// Write raw bytes to the serial port. Used by `sys_write` to forward user
/// process output verbatim — no formatting, no UTF-8 validation, just bytes.
/// Same silent-drop-before-init contract as `_print`.
pub fn write_bytes(bytes: &[u8]) {
    // B0: no user bytes after a panic (the owner drops them; another CPU
    // halts at the gate).
    #[cfg(serial_b0)]
    let mut owner = false;
    #[cfg(not(feature = "serial-timing"))]
    crate::arch::x86_64::without_interrupts(|| {
        // B0 (r3): the gate is the section's first statement, after IF=0
        // and before the lock: no interrupt can admit a second section here.
        #[cfg(serial_b0)]
        if gate(Entry::WriteBytes) {
            owner = true;
            return;
        }
        if let Some(port) = SERIAL.lock().as_mut() {
            for &b in bytes {
                port.send(b);
            }
            #[cfg(feature = "neo-test-com1-count")]
            note_com1_write();
            #[cfg(feature = "neo-test-serial-b0")]
            note_section_done();
        }
    });
    // Serial phase A: timed, as in `_print`.
    #[cfg(feature = "serial-timing")]
    crate::arch::x86_64::without_interrupts(|| {
        // B0 (r3): the gate is the section's first statement, after IF=0
        // and before the lock: no interrupt can admit a second section here.
        #[cfg(serial_b0)]
        if gate(Entry::WriteBytes) {
            owner = true;
            return;
        }
        let t0 = timing::now();
        if let Some(port) = SERIAL.lock().as_mut() {
            for &b in bytes {
                port.send(b);
            }
            #[cfg(feature = "neo-test-com1-count")]
            note_com1_write();
            #[cfg(feature = "neo-test-serial-b0")]
            note_section_done();
            timing::UART.record(t0);
        }
    });
    #[cfg(serial_b0)]
    if owner {
        return;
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
        // B0: no receive after a panic; another CPU halts here (before the
        // lock, inside the IF-off section).
        #[cfg(serial_b0)]
        if gate(Entry::Read) {
            return None;
        }
        let mut serial = SERIAL.lock();
        let port = serial.as_mut()?;
        // SAFETY: `uart_16550` performs the 16550 PIO/MMIO-equivalent RX read
        // only after its line-status check reports a queued byte; the serial
        // mutex keeps the port register access serialized with writers.
        port.try_receive().ok()
    })
}

/// Serial phase A: a line to the UART alone (no sink, no mirror, not
/// timed); nothing when there is no port.
#[cfg(feature = "serial-timing")]
fn write_uart_only(args: fmt::Arguments) {
    #[cfg(serial_b0)]
    let mut owner = false;
    crate::arch::x86_64::without_interrupts(|| {
        // B0 (r3): the gate is the section's first statement, after IF=0
        // and before the lock: no interrupt can admit a second section here.
        #[cfg(serial_b0)]
        if gate(Entry::UartOnly) {
            owner = true;
            return;
        }
        if let Some(port) = SERIAL.lock().as_mut() {
            let _ = port.write_fmt(args);
            #[cfg(feature = "neo-test-com1-count")]
            note_com1_write();
            #[cfg(feature = "neo-test-serial-b0")]
            note_section_done();
        }
    });
    #[cfg(serial_b0)]
    if owner {
        uart_panicking(args);
    }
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
    /// Boot summaries the mirror did not draw (stopped, busy, or glyphs lost).
    static SUMMARY_MIRROR_FAILED: AtomicU64 = AtomicU64::new(0);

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

    /// The TSC rate (0 = unknown) and whether CPUID says the TSC is
    /// invariant (leaf 0x80000007, EDX bit 8): without it the mirror half,
    /// measured across a possible migration, is not comparable.
    fn rate() -> (u64, bool) {
        #[cfg(feature = "lapic-timer")]
        let hz = crate::arch::x86_64::lapic_timer::tsc_hz();
        #[cfg(not(feature = "lapic-timer"))]
        let hz = 0;
        let invariant = {
            use core::arch::x86_64::__cpuid;
            let max = __cpuid(0x8000_0000).eax;
            max >= 0x8000_0007 && __cpuid(0x8000_0007).edx & (1 << 8) != 0
        };
        (hz, invariant)
    }

    /// Format the summary from a snapshot into `f` (called once per
    /// recipient with the same values).
    fn with_line<R>(
        when: &str,
        f: impl Fn(core::fmt::Arguments) -> R,
        last: impl FnOnce(R) -> R,
    ) -> R {
        let (hz, invariant) = rate();
        let (un, ut, uw) = UART.snapshot();
        let (mn, mt, mw) = MIRROR.snapshot();
        #[cfg(feature = "serial-probe")]
        let (probe, probe_sink) = (
            super::presence::mirror_delivery(),
            super::presence::sink_delivery(),
        );
        #[cfg(not(feature = "serial-probe"))]
        let (probe, probe_sink) = ("none", "none");
        let summary_failed = SUMMARY_MIRROR_FAILED.load(Ordering::Acquire);
        use crate::drivers::console::serial_logic::cycles_to_us;
        let r = match (
            cycles_to_us(ut, hz),
            cycles_to_us(uw, hz),
            cycles_to_us(mt, hz),
            cycles_to_us(mw, hz),
        ) {
            (Some(ut), Some(uw), Some(mt), Some(mw)) => f(format_args!(
                "serial-timing: at={} uart n={} total_us={} worst_us={} mirror n={} total_us={} worst_us={} tsc_hz={} tsc_invariant={} probe_mirror={} probe_sink={} summary_mirror_failed={}\n",
                when,
                un,
                ut,
                uw,
                mn,
                mt,
                mw,
                hz,
                invariant as u8,
                probe,
                probe_sink,
                summary_failed
            )),
            _ => f(format_args!(
                "serial-timing: at={} uart n={} total_cycles={} worst_cycles={} mirror n={} total_cycles={} worst_cycles={} tsc_hz=0 tsc_invariant={} probe_mirror={} probe_sink={} summary_mirror_failed={}\n",
                when, un, ut, uw, mn, mt, mw, invariant as u8, probe, probe_sink, summary_failed
            )),
        };
        last(r)
    }

    /// The test-exit summary, through every recipient (`_print`), before the
    /// exit's final `log::flush`.
    pub fn summary(when: &str) {
        with_line(when, super::_print, |r| r);
    }

    /// How long the boot summary tries the console before giving up (the
    /// panic takeover's bound: well over a millisecond).
    const SUMMARY_MIRROR_TRIES: u32 = 2_000_000;

    /// The boot summary (image A, just before the mirror stops): one
    /// snapshot, written to the UART alone (if present), then to the mirror
    /// with an acknowledged bounded write. When the mirror did not draw it,
    /// a second UART line says so (with no UART, the photo just lacks it).
    /// Returns whether the mirror drew it.
    pub fn boot_summary() -> bool {
        let drawn = with_line(
            "boot",
            |args| {
                super::write_uart_only(args);
                #[cfg(feature = "fb-progress-console")]
                let drawn =
                    crate::drivers::fb::progress::write_fmt_drawn(args, SUMMARY_MIRROR_TRIES);
                #[cfg(not(feature = "fb-progress-console"))]
                let drawn = false;
                drawn
            },
            |r| r,
        );
        if !drawn {
            // Counted, so a later summary (the exit line) and the sink carry
            // it even when no UART can say so now.
            let n = SUMMARY_MIRROR_FAILED.fetch_add(1, Ordering::AcqRel) + 1;
            super::write_uart_only(format_args!(
                "serial-timing: mirror=not-drawn summary_mirror_failed={}\n",
                n
            ));
            crate::log::write_fmt(format_args!(
                "serial-timing: mirror=not-drawn summary_mirror_failed={}\n",
                n
            ));
        }
        drawn
    }

    /// The probe scenarios run the boot summary (the mirror stays on).
    #[cfg(feature = "neo-test-serial-probe-hooks")]
    pub fn boot_summary_for_test() -> bool {
        boot_summary()
    }
}

/// Print sites follow-up B (`docs/THINK-2026-12-13-print-sites-followup.md`
/// section B.2): one completion line through its site's throttle. `class`
/// `Some`: the first of each class always prints, then the shared repeat
/// budget; `None`: the budget only. The suppression line is printed once,
/// in place of the repeat that exhausts the budget. Only the print is
/// gated; the caller's counters and repost run regardless.
#[cfg(feature = "print-throttle")]
pub fn throttled(
    throttle: &super::serial_logic::CompletionThrottle,
    class: Option<u8>,
    line: fmt::Arguments,
    suppression: fmt::Arguments,
) {
    use super::serial_logic::LineVerdict;
    // Controls: every line prints; or the new-class rule off.
    if cfg!(feature = "neo-test-print-throttle-control") {
        crate::serial_println!("{}", line);
        return;
    }
    #[cfg(feature = "neo-test-print-throttle-no-new-rule")]
    let class: Option<u8> = {
        let _ = class;
        None
    };
    let verdict = match class {
        Some(class) => throttle.check(class),
        None => throttle.repeat(),
    };
    match verdict {
        LineVerdict::New | LineVerdict::Repeat => {
            crate::serial_println!("{}", line);
        }
        LineVerdict::Suppress => {
            crate::serial_println!("{}", suppression);
        }
        LineVerdict::Silent => {}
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

/// A line of a fatal trap's report (OT-134 F0): never waits for the serial
/// lock. With the kill-switch `fatal-report-flushes` it is `serial_println!`.
#[cfg(not(feature = "fatal-report-flushes"))]
#[macro_export]
macro_rules! fatal_println {
    ($($arg:tt)*) => {
        $crate::drivers::console::serial::print_fatal(format_args!("{}\n", format_args!($($arg)*)));
    };
}
#[cfg(feature = "fatal-report-flushes")]
#[macro_export]
macro_rules! fatal_println {
    ($($arg:tt)*) => {
        $crate::serial_println!($($arg)*);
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
