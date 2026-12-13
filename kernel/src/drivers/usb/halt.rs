// SPDX-License-Identifier: MPL-2.0
//! Halted-endpoint recovery for USB bulk and interrupt pipes (B-23, feature
//! `usb-halt-recovery`; `docs/THINK-2026-12-13-usb-halt-recovery.md`).
//!
//! The pure decisions are in `halt_logic`; the controller steps in
//! `xhci::halt` and `ehci::halt`. This module is the glue the class drivers
//! use:
//!
//! - [`Guard`]: one recoverable pipe's bookkeeping, kept in the class
//!   driver's state next to its [`Pipe`]. A drain hands each completion to
//!   [`Guard::on_completion`]; a halting one is recorded and the drain keeps
//!   the buffer instead of reposting it (§3.2 "Record").
//! - [`Guard::admit`] and [`attempt`]: the service step's take, recover and
//!   return (§3.2 steps 1-4). The class driver takes its device and the pipe
//!   out under its lock, releases the lock, calls [`attempt`], and puts them
//!   back.
//! - The `usb-service` kernel thread ([`start`]): wakes every tick while any
//!   pipe is halted and calls each registered [`Service`].
//! - The counters for the `usb-summary` block and the log lines.
//!
//! I-14: no governance lock is taken; no new DMA destination appears (the
//! rings, the EHCI arena and the report spans are already fenced); recovery
//! is preemptible (the entry assertion) and every wait is bounded.

extern crate alloc;

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use super::halt_logic::{self as hl, Admit, Class, Deadline, Host, Outcome, PipeKind, State};
use super::host::{Claimed, Pipe};
use crate::sync::SwitchMutex;

// --- Counters (the usb-summary block) -----------------------------------------

pub static HALTS: AtomicU64 = AtomicU64::new(0);
pub static ATTEMPTS: AtomicU64 = AtomicU64::new(0);
pub static RECOVERIES: AtomicU64 = AtomicU64::new(0);
pub static GIVE_UPS: AtomicU64 = AtomicU64::new(0);
pub static GONE: AtomicU64 = AtomicU64::new(0);
pub static UNCLASSIFIED: AtomicU64 = AtomicU64::new(0);
pub static TX_DROPPED: AtomicU64 = AtomicU64::new(0);
/// Device clears answered with a STALL and accepted after the EP0 repair
/// (Linux usbnet's -EPIPE rule; QEMU's usb-net never implements the request).
pub static CLEAR_STALLED: AtomicU64 = AtomicU64::new(0);

/// Pipes now Halted (waiting for an attempt): the service thread runs every
/// tick while this is non-zero.
static HALTED: AtomicUsize = AtomicUsize::new(0);

/// Test-only (H9's control): the drains skip the record step, so a halting
/// completion is handled as today while the service keeps running.
#[cfg(feature = "neo-test")]
pub static SUPPRESS_RECORD: AtomicBool = AtomicBool::new(false);

/// The counters, in the order the summary prints them.
pub fn counters() -> [u64; 8] {
    [
        HALTS.load(Ordering::Relaxed),
        ATTEMPTS.load(Ordering::Relaxed),
        RECOVERIES.load(Ordering::Relaxed),
        GIVE_UPS.load(Ordering::Relaxed),
        GONE.load(Ordering::Relaxed),
        UNCLASSIFIED.load(Ordering::Relaxed),
        TX_DROPPED.load(Ordering::Relaxed),
        CLEAR_STALLED.load(Ordering::Relaxed),
    ]
}

/// One line for the `usb-summary` block.
pub fn log_summary() {
    let [
        halts,
        attempts,
        recoveries,
        give_ups,
        gone,
        unclassified,
        tx_dropped,
        clear_stalled,
    ] = counters();
    crate::serial_println!(
        "usb-summary: halt halts={} attempts={} recovered={} gave_up={} gone={} unclassified={} tx_dropped={} clear_stalled={}",
        halts,
        attempts,
        recoveries,
        give_ups,
        gone,
        unclassified,
        tx_dropped,
        clear_stalled
    );
}

// --- Clocks -------------------------------------------------------------------

pub fn ticks() -> u64 {
    crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed)
}

fn tsc() -> u64 {
    // SAFETY: RDTSC has no side effects.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// A TSC rate never below the real one, so a deadline in TSC cycles is never
/// shorter than the time it names: the calibrated bound when the LAPIC timer
/// is built, otherwise 10 GHz (the EHCI driver's and the touchpad's rule).
fn tsc_bound_hz() -> u64 {
    #[cfg(feature = "lapic-timer")]
    {
        crate::arch::x86_64::lapic_timer::budget_hz().max(1_000_000_000)
    }
    #[cfg(not(feature = "lapic-timer"))]
    {
        10_000_000_000
    }
}

/// Whether the scheduler runs on this CPU, so a wait may yield. Before it
/// does (the boot DHCP window), the boot thread is the only thread: a wait
/// spins and its TSC deadline still ends it.
pub fn scheduler_ready() -> bool {
    crate::sched::scheduler::scheduler_ready()
}

// --- The entry assertion (H1) -------------------------------------------------

/// Recovery runs only outside every class lock and masking closure: IF=1 (no
/// `IrqSafeMutex` is held, and no HID drain's interrupts-off section is open)
/// and a preemption-disable depth of 0, so the scheduler keeps governance
/// threads running throughout (§3.6 item 5). Before the scheduler exists the
/// boot thread is the only thread and nothing can be starved, so only the
/// depth is checked. A violation is a bug in the caller: it refuses the
/// attempt and says so, rather than recover from the wrong context.
fn entry_ok() -> bool {
    if crate::sched::scheduler::preemption_disabled() {
        return false;
    }
    !scheduler_ready() || crate::arch::x86_64::interrupts_enabled()
}

// --- A recoverable pipe -------------------------------------------------------

/// What a drain does with one completion.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Disposition {
    /// Success or a short packet: as today.
    Normal,
    /// A halting completion: keep the buffer (don't repost or recycle it).
    Hold,
    /// An error recovery doesn't treat: as today (counted).
    Unclassified,
}

/// A line staged under a class lock and printed after it is released (CP-71:
/// the HID device locks run with interrupts off).
#[must_use]
pub enum Staged {
    None,
    Line {
        driver: &'static str,
        device: u8,
        ep: u8,
        what: Line,
    },
}

/// What a staged line says.
pub enum Line {
    Recorded {
        code: u32,
    },
    Recovered {
        ms: u64,
        k: usize,
    },
    Failed {
        code: u32,
        k: usize,
        stage: hl::Stage,
    },
    Dead {
        code: u32,
        stage: Option<hl::Stage>,
        tries: usize,
    },
    Gone,
}

impl Staged {
    pub fn emit(self) {
        let Staged::Line {
            driver,
            device,
            ep,
            what,
        } = self
        else {
            return;
        };
        match what {
            Line::Recorded { code } => {
                crate::serial_println!(
                    "usb: halt driver={} device={} ep={:#04x} code={}: recorded, recovering",
                    driver,
                    device,
                    ep,
                    code
                );
            }
            Line::Recovered { ms, k } => {
                crate::serial_println!(
                    "usb: halt driver={} device={} ep={:#04x} recovered in {} ms (try {}/{})",
                    driver,
                    device,
                    ep,
                    ms,
                    k,
                    hl::PIPE_ATTEMPTS
                );
            }
            Line::Failed { code, k, stage } => {
                crate::serial_println!(
                    "usb: halt driver={} device={} ep={:#04x} code={}: try {}/{} failed at {:?}",
                    driver,
                    device,
                    ep,
                    code,
                    k,
                    hl::PIPE_ATTEMPTS,
                    stage
                );
            }
            Line::Dead { code, stage, tries } => match stage {
                Some(stage) => {
                    crate::serial_println!(
                        "usb: halt driver={} device={} ep={:#04x} code={}: {:?} failed - recovery gave up after {} tries in 10 s - replug the device",
                        driver,
                        device,
                        ep,
                        code,
                        stage,
                        tries
                    );
                }
                None => {
                    crate::serial_println!(
                        "usb: halt driver={} device={} ep={:#04x} code={}: recovery gave up after {} tries in 10 s - replug the device",
                        driver,
                        device,
                        ep,
                        code,
                        tries
                    );
                }
            },
            Line::Gone => {
                crate::serial_println!(
                    "usb: halt driver={} device={} ep={:#04x}: device gone - not recovering",
                    driver,
                    device,
                    ep
                );
            }
        }
    }
}

/// One recoverable pipe (§3.2): its state, the device generation captured
/// when it was configured (H4), and what the log lines name it by.
pub struct Guard {
    pub rec: hl::PipeRecovery,
    driver: &'static str,
    host: Host,
    kind: PipeKind,
    /// The xHCI slot or the EHCI USB address.
    device: u8,
    ep: u8,
    generation: u32,
    /// The tick the current attempt started (for the recovered line).
    started: u64,
}

impl Guard {
    pub fn new(driver: &'static str, claimed: &Claimed, pipe: &Pipe, kind: PipeKind) -> Self {
        let (host, device, ep, generation) = match (claimed, pipe) {
            (Claimed::Xhci(c), Pipe::Xhci(p)) => {
                let (slot, dci, _) = super::xhci::halt::pipe_ids(p);
                (
                    Host::Xhci,
                    slot,
                    ((dci >> 1) & 0xf) | ((dci & 1) << 7),
                    super::xhci::slot_generation(c.slot_id),
                )
            }
            #[cfg(feature = "usb-ehci")]
            (Claimed::Ehci(d), Pipe::Ehci(p)) => (
                Host::Ehci,
                super::ehci::halt::address(d),
                super::ehci::halt::endpoint_address(p),
                0,
            ),
            #[cfg(feature = "usb-ehci")]
            _ => (Host::Xhci, 0, 0, 0),
        };
        Guard {
            rec: hl::PipeRecovery::new(),
            driver,
            host,
            kind,
            device,
            ep,
            generation,
            started: 0,
        }
    }

    /// Whether submits and reposts to this pipe are held (anything but
    /// Running).
    pub fn held(&self) -> bool {
        self.rec.held()
    }

    /// Whether the pipe is Dead (the give-up was printed).
    pub fn dead(&self) -> bool {
        matches!(self.rec.state, State::Dead { .. })
    }

    /// Classify one completion and record a halt (§3.1, §3.2). Called under
    /// the class lock; the returned line is printed after it is released.
    pub fn on_completion(&mut self, code: u32) -> (Disposition, Staged) {
        match hl::classify(self.host, code) {
            Class::Normal => (Disposition::Normal, Staged::None),
            Class::Unclassified => {
                UNCLASSIFIED.fetch_add(1, Ordering::Relaxed);
                (Disposition::Unclassified, Staged::None)
            }
            Class::Halting => {
                #[cfg(feature = "neo-test")]
                if SUPPRESS_RECORD.load(Ordering::Acquire) {
                    return (Disposition::Unclassified, Staged::None);
                }
                if self.held() {
                    // Already Halted, Recovering, Dead or Gone: this ring's
                    // other completions are covered by the one record.
                    return (Disposition::Hold, Staged::None);
                }
                self.rec.record(code, ticks());
                HALTS.fetch_add(1, Ordering::Relaxed);
                HALTED.fetch_add(1, Ordering::AcqRel);
                (Disposition::Hold, self.line(Line::Recorded { code }))
            }
        }
    }

    fn line(&self, what: Line) -> Staged {
        Staged::Line {
            driver: self.driver,
            device: self.device,
            ep: self.ep,
            what,
        }
    }

    /// The service step's admission at `now` (§3.2 step 1): Go means the
    /// caller takes the device and the pipe out and calls [`attempt`]. A
    /// give-up's line is returned to print after the lock.
    pub fn admit(&mut self, budget: &mut DeviceBudget, now: u64) -> (Admit, Staged) {
        let was_halted = matches!(self.rec.state, State::Halted { .. });
        let code = self.code();
        let admit = self.rec.admit(&mut budget.0, now);
        let line = match admit {
            Admit::Go { .. } => {
                HALTED.fetch_sub(1, Ordering::AcqRel);
                ATTEMPTS.fetch_add(1, Ordering::Relaxed);
                self.started = now;
                Staged::None
            }
            Admit::GiveUp { tries } => {
                if was_halted {
                    HALTED.fetch_sub(1, Ordering::AcqRel);
                }
                GIVE_UPS.fetch_add(1, Ordering::Relaxed);
                self.line(Line::Dead {
                    code,
                    stage: None,
                    tries,
                })
            }
            Admit::Wait => Staged::None,
        };
        (admit, line)
    }

    fn code(&self) -> u32 {
        match self.rec.state {
            State::Halted { code, .. } | State::Recovering { code } | State::Dead { code } => code,
            _ => 0,
        }
    }

    /// The attempt ended (§3.2 step 4): the state and the counters, under the
    /// class lock; the line is returned to print after it.
    pub fn finish(&mut self, outcome: Outcome, k: usize) -> Staged {
        let now = ticks();
        let tries = self.rec.window.used(now);
        let code = self.code();
        self.rec.finish(outcome, now);
        match outcome {
            Outcome::Recovered => {
                RECOVERIES.fetch_add(1, Ordering::Relaxed);
                self.line(Line::Recovered {
                    ms: now.saturating_sub(self.started) * hl::TICK_MS,
                    k,
                })
            }
            Outcome::Failed(stage) => {
                HALTED.fetch_add(1, Ordering::AcqRel);
                self.line(Line::Failed { code, k, stage })
            }
            Outcome::Dead(stage) => {
                GIVE_UPS.fetch_add(1, Ordering::Relaxed);
                self.line(Line::Dead {
                    code,
                    stage: Some(stage),
                    tries,
                })
            }
            Outcome::Gone => {
                GONE.fetch_add(1, Ordering::Relaxed);
                self.line(Line::Gone)
            }
        }
    }

    /// What [`attempt`] needs from the guard, copied out under the class lock.
    pub fn plan(&self, claimed: &Claimed, pipe: &Pipe) -> Plan {
        let split = match (claimed, pipe) {
            (Claimed::Xhci(c), Pipe::Xhci(_)) => super::xhci::halt::split(c),
            #[cfg(feature = "usb-ehci")]
            (Claimed::Ehci(_), Pipe::Ehci(p)) => super::ehci::halt::split(p),
            #[cfg(feature = "usb-ehci")]
            _ => false,
        };
        Plan {
            generation: self.generation,
            series_reset: self.rec.series_reset,
            tt: hl::tt_clear(self.host, self.kind, split, self.code()),
        }
    }

    /// Put back what [`attempt`] changed (the series' Reset flag).
    pub fn absorb(&mut self, plan: &Plan) {
        self.rec.series_reset = plan.series_reset;
    }
}

/// The device's budget across its pipes (§3.4).
#[derive(Default)]
pub struct DeviceBudget(hl::Window<{ hl::DEVICE_ATTEMPTS }>);

/// One attempt's inputs and the flag it updates.
pub struct Plan {
    generation: u32,
    series_reset: bool,
    tt: bool,
}

/// Run one hard-path attempt (§3.2 step 3) on a device and pipe the caller
/// took out of its class driver, with no class lock held. One deadline,
/// [`hl::ATTEMPT_TICKS`] from now, bounds every wait inside.
pub fn attempt(claimed: &mut Claimed, pipe: &mut Pipe, plan: &mut Plan) -> Outcome {
    if !entry_ok() {
        crate::serial_println!(
            "usb: halt recovery refused: called with interrupts off or preemption disabled (H1)"
        );
        return Outcome::Failed(hl::Stage::Admission);
    }
    let deadline = Deadline::attempt(ticks(), tsc(), tsc_bound_hz());
    match (claimed, pipe) {
        (Claimed::Xhci(c), Pipe::Xhci(p)) => super::xhci::halt::attempt(
            c,
            p,
            plan.generation,
            &deadline,
            &mut plan.series_reset,
            plan.tt,
        ),
        #[cfg(feature = "usb-ehci")]
        (Claimed::Ehci(d), Pipe::Ehci(p)) => super::ehci::halt::attempt(d, p, &deadline, plan.tt),
        #[cfg(feature = "usb-ehci")]
        _ => Outcome::Failed(hl::Stage::Admission),
    }
}

// --- The usb-service thread (§3.2) --------------------------------------------

/// A class driver's per-device service step: for each of its pipes, admit,
/// take, recover and return.
pub trait Service: Send + Sync {
    fn service(&self);
}

static SERVICES: SwitchMutex<Vec<Arc<dyn Service>>> =
    SwitchMutex::new_ordered(Vec::new(), crate::sync::lock_order::USB_CORE);

static STARTED: AtomicBool = AtomicBool::new(false);

/// Register a bound device's service step.
pub fn register(service: Arc<dyn Service>) {
    SERVICES.lock().push(service);
}

/// Run every registered service step once (the thread's body, and the boot
/// DHCP pump's, so a halt in the boot window is recovered within it).
pub fn service_all() {
    if HALTED.load(Ordering::Acquire) == 0 {
        return;
    }
    let services: Vec<Arc<dyn Service>> = SERVICES.lock().clone();
    for s in services {
        s.service();
    }
}

/// Idle period between checks while no pipe is halted: 50 ms. A halt waits
/// at least its 20 ms backoff anyway.
const IDLE_TICKS: u64 = 5;

/// Start `usb-service` once the scheduler exists and a USB controller runs.
/// Independent of `usb-hotplug` (an EHCI-only machine needs it too).
pub fn start() {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let id = crate::sched::kthread::spawn_detached("usb-service", service_thread);
    crate::serial_println!(
        "usb: halt recovery service started (kthread slot={})",
        id.slot()
    );
}

fn service_thread(
    stop: crate::sched::kthread::KthreadStopToken,
) -> crate::sched::kthread::KthreadExitState {
    loop {
        if stop.is_stop_requested() {
            return crate::sched::kthread::KthreadExitState::Success;
        }
        // Nothing is in flight here, so this park may be a CP-81 nap on the
        // tick (§3.6 item 3); the waits inside an attempt never are.
        if HALTED.load(Ordering::Acquire) == 0 {
            super::nap_ticks(IDLE_TICKS);
            continue;
        }
        super::host::poll_events();
        service_all();
        super::nap_ticks(1);
    }
}
