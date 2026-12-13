// SPDX-License-Identifier: MPL-2.0
//! Halted-endpoint recovery for USB bulk and interrupt pipes (B-23): the pure
//! decisions, host-tested in `tools/ehci-logic-tests` (`halt_tests`).
//!
//! The design is `docs/THINK-2026-12-13-usb-halt-recovery.md` (revision 3,
//! cleared for build by relay 986). This file holds every decision that can be
//! made without touching a controller:
//!
//! - which completion codes halt a pipe ([`classify`], §3.1);
//! - whether a transaction-translator buffer is cleared ([`tt_clear`], §3.3);
//! - the per-pipe and per-device budgets and the backoff ([`Window`],
//!   [`PipeRecovery`], §3.4);
//! - the event epoch ([`Epoch`], H12);
//! - the controller sequences themselves, run against a trait the drivers
//!   implement ([`run_xhci`], [`run_ehci`], §3.3), so a fake controller can
//!   drive the races H3, H4, H10 and H14 on the host;
//! - the bounded wait ([`recovery_wait`], §3.6 item 3, H16): two clocks and a
//!   fixed iteration cap, and a yield that never parks on the tick.
//!
//! Every time here is in timer ticks (10 ms each) unless named `tsc`.

#![allow(dead_code)] // consumed by the kernel only with `usb-halt-recovery`

/// Completion codes in the neutral numbering (`usb::host::CC_*`, xHCI §6.4.5).
pub const CC_SUCCESS: u32 = 1;
pub const CC_DATA_BUFFER: u32 = 2;
pub const CC_BABBLE: u32 = 3;
pub const CC_TRANSACTION: u32 = 4;
pub const CC_STALL: u32 = 6;
pub const CC_SHORT_PACKET: u32 = 13;
pub const CC_SPLIT_TRANSACTION: u32 = 36;

/// One timer tick, in milliseconds (`timer::TICKS` advances at 100 Hz).
pub const TICK_MS: u64 = 10;
/// The budget window (§3.4): 10 s.
pub const WINDOW_TICKS: u64 = 10_000 / TICK_MS;
/// Attempts per pipe in any window.
pub const PIPE_ATTEMPTS: usize = 3;
/// Attempts per device in any window, across all its pipes.
pub const DEVICE_ATTEMPTS: usize = 6;
/// The deadline of one attempt (§3.6 item 1): 500 ms from its start.
pub const ATTEMPT_TICKS: u64 = 500 / TICK_MS;
/// The fixed iteration cap of one [`recovery_wait`] (§3.6 item 3). It ends a
/// wait whose clocks have both stopped. With a healthy clock a 500 ms wait
/// takes far fewer iterations: each one polls the controller and yields.
pub const WAIT_ITERATION_CAP: u64 = 1_000_000;

/// Which host controller a pipe is on: their TT rules differ (§3.3).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Host {
    Xhci,
    Ehci,
}

/// The transfer type of a pipe recovery may target. EP0 is never one (§3.3).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PipeKind {
    Bulk,
    Interrupt,
}

/// What one completion means for the pipe (§3.1).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Class {
    /// Success or a short packet: nothing to do.
    Normal,
    /// The pipe is halted: record it and recover it.
    Halting,
    /// An error recovery does not treat: today's behaviour, printed and counted.
    Unclassified,
}

/// The §3.1 table. The EHCI arm's codes come from `ehci_logic::qtd_completion`,
/// which reports only halted qTDs as errors, so its Data Buffer Error (2) is a
/// halt; on xHCI that code doesn't halt the endpoint (Linux's classifier), so it
/// stays today's behaviour.
pub const fn classify(host: Host, code: u32) -> Class {
    match code {
        CC_SUCCESS | CC_SHORT_PACKET => Class::Normal,
        CC_STALL | CC_BABBLE | CC_TRANSACTION => Class::Halting,
        CC_SPLIT_TRANSACTION => match host {
            Host::Xhci => Class::Halting,
            // EHCI has no such code; seeing it there is a mapping bug.
            Host::Ehci => Class::Unclassified,
        },
        CC_DATA_BUFFER => match host {
            Host::Ehci => Class::Halting,
            Host::Xhci => Class::Unclassified,
        },
        _ => Class::Unclassified,
    }
}

/// Whether recovery clears the parent hub's TT buffer (§3.3 step 6, H8).
/// `split` is true for a full- or low-speed device reached through a
/// high-speed hub's TT. Never for interrupt pipes. xHCI follows Linux's xHCI
/// rule (any halting code, functional STALL included); EHCI follows Linux's
/// EHCI rule (any halting code except STALL: some hubs' TTs malfunction if
/// cleared after one).
pub const fn tt_clear(host: Host, kind: PipeKind, split: bool, code: u32) -> bool {
    if !split {
        return false;
    }
    if !matches!(kind, PipeKind::Bulk) {
        return false;
    }
    if !matches!(classify(host, code), Class::Halting) {
        return false;
    }
    match host {
        Host::Xhci => true,
        Host::Ehci => code != CC_STALL,
    }
}

/// The backoff before attempt `k` (0-based) of a window (§3.4): 20, 40, 80 ms,
/// then 80 ms for any later attempt a device's budget still allows.
pub const fn backoff_ticks(k: usize) -> u64 {
    match k {
        0 => 20 / TICK_MS,
        1 => 40 / TICK_MS,
        _ => 80 / TICK_MS,
    }
}

/// A sliding window of attempt start times: at most `N` in any
/// [`WINDOW_TICKS`]. A success never resets it (§3.4).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Window<const N: usize> {
    starts: [Option<u64>; N],
}

impl<const N: usize> Default for Window<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Window<N> {
    pub const fn new() -> Self {
        Self { starts: [None; N] }
    }

    /// Attempts started within the window ending at `now`.
    pub fn used(&self, now: u64) -> usize {
        self.starts
            .iter()
            .filter(|s| s.is_some_and(|t| now.saturating_sub(t) < WINDOW_TICKS))
            .count()
    }

    /// Whether another attempt may start at `now`.
    pub fn allows(&self, now: u64) -> bool {
        self.used(now) < N
    }

    /// Charge one attempt at `now`. False (and nothing charged) if the window
    /// is full.
    pub fn charge(&mut self, now: u64) -> bool {
        if !self.allows(now) {
            return false;
        }
        // Reuse an expired or empty entry; the window has one by `allows`.
        for s in self.starts.iter_mut() {
            if s.is_none_or(|t| now.saturating_sub(t) >= WINDOW_TICKS) {
                *s = Some(now);
                return true;
            }
        }
        false
    }
}

/// A pipe's event epoch (H12). Each routed completion is stamped with the
/// pipe's epoch when the router queues it; the drain after a confirmed stop
/// bumps it, so a completion from the old ring that arrives later is
/// recognised and dropped instead of consuming a new buffer at a reused index.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Epoch(pub u32);

impl Epoch {
    pub const fn next(self) -> Self {
        Epoch(self.0.wrapping_add(1))
    }

    /// Whether an event stamped `stamp` belongs to this epoch.
    pub const fn accepts(self, stamp: Epoch) -> bool {
        self.0 == stamp.0
    }
}

/// A pipe's recovery state (§3.2, §3.4).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    /// Halted by `code` at tick `at`; the next attempt may start at `eligible`.
    Halted {
        code: u32,
        at: u64,
        eligible: u64,
    },
    /// One attempt is in flight (H7: the only admission to recovery).
    Recovering {
        code: u32,
    },
    /// Budget spent, the EP0 repair failed, or the controller was killed.
    Dead {
        code: u32,
    },
    /// Admission found the device or its route gone; the hotplug removal path
    /// owns it now.
    Gone,
}

/// Why an attempt failed or recovery ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Admission,
    Quiesce,
    /// The endpoint was Running or Stopped without a hard Reset in this series
    /// (§3.3 xHCI step 2).
    Origin,
    Drain,
    EmptyRing,
    DeviceClear,
    Ep0Repair,
    Tt,
    LockAdmission,
    Deadline,
}

/// How one attempt ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Every stage confirmed: the pipe restarts empty, both toggles DATA0.
    Recovered,
    /// A stage failed; another attempt may follow if the budget allows.
    Failed(Stage),
    /// Terminal: no further attempt.
    Dead(Stage),
    /// Terminal: the device or its route is gone.
    Gone,
}

/// What the service step does with a pipe at `now` (§3.2 step 1).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Admit {
    /// Nothing to do (Running, Recovering, Dead, Gone, or still backing off).
    Wait,
    /// Start attempt `k` (1-based within the window) now; both budgets charged.
    Go { k: usize },
    /// The budget is spent: the pipe is now Dead. Print the give-up line.
    GiveUp { tries: usize },
}

/// One pipe's recovery bookkeeping. The device's budget is passed in, so a
/// device with several pipes can't take one budget per pipe.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PipeRecovery {
    pub state: State,
    pub epoch: Epoch,
    pub window: Window<PIPE_ATTEMPTS>,
    /// A hard Reset Endpoint completed in the current series of attempts
    /// (since the halt was recorded), with no traffic since (§3.3 xHCI step 2).
    pub series_reset: bool,
}

impl Default for PipeRecovery {
    fn default() -> Self {
        Self::new()
    }
}

impl PipeRecovery {
    pub const fn new() -> Self {
        Self {
            state: State::Running,
            epoch: Epoch(0),
            window: Window::new(),
            series_reset: false,
        }
    }

    /// Whether submits and reposts to this pipe are held (§3.2): anything but
    /// Running.
    pub fn held(&self) -> bool {
        !matches!(self.state, State::Running)
    }

    /// The drain saw a halting completion at `now` (§3.2 "Record"). Only a
    /// Running pipe records; a second halting completion from the same ring is
    /// already covered. Returns true if this call recorded the halt.
    pub fn record(&mut self, code: u32, now: u64) -> bool {
        if !matches!(self.state, State::Running) {
            return false;
        }
        let k = self.window.used(now);
        self.state = State::Halted {
            code,
            at: now,
            eligible: now + backoff_ticks(k),
        };
        self.series_reset = false;
        true
    }

    /// The service step at `now`. Only a recorded halt authorises an attempt
    /// (H9). Charges both budgets on `Go`.
    pub fn admit(&mut self, device: &mut Window<DEVICE_ATTEMPTS>, now: u64) -> Admit {
        let State::Halted { code, eligible, .. } = self.state else {
            return Admit::Wait;
        };
        if now < eligible {
            return Admit::Wait;
        }
        if !self.window.allows(now) || !device.allows(now) {
            self.state = State::Dead { code };
            return Admit::GiveUp {
                tries: self.window.used(now),
            };
        }
        self.window.charge(now);
        device.charge(now);
        self.state = State::Recovering { code };
        Admit::Go {
            k: self.window.used(now),
        }
    }

    /// An attempt ended at `now` with `outcome` (§3.2 step 4).
    pub fn finish(&mut self, outcome: Outcome, now: u64) {
        let code = match self.state {
            State::Recovering { code } => code,
            _ => return,
        };
        self.state = match outcome {
            Outcome::Recovered => {
                self.series_reset = false;
                State::Running
            }
            Outcome::Failed(_) => {
                let k = self.window.used(now);
                State::Halted {
                    code,
                    at: now,
                    eligible: now + backoff_ticks(k),
                }
            }
            Outcome::Dead(_) => State::Dead { code },
            Outcome::Gone => State::Gone,
        };
    }

    /// The controller (or the hotplug path) declared the pipe dead outright.
    pub fn kill(&mut self) {
        let code = match self.state {
            State::Halted { code, .. } | State::Recovering { code } | State::Dead { code } => code,
            _ => 0,
        };
        self.state = State::Dead { code };
    }
}

// --- The deadline and the bounded wait (§3.6, H14, H16) ---------------------

/// One attempt's absolute deadline, in both clocks (§3.6 item 3). `tsc_limit`
/// is `None` when the TSC isn't calibrated: then only the tick and the
/// iteration cap bound a wait.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Deadline {
    pub end_tick: u64,
    pub start_tsc: u64,
    pub tsc_limit: Option<u64>,
}

impl Deadline {
    /// The deadline [`ATTEMPT_TICKS`] after `now_tick`. `tsc_hz` 0 means
    /// uncalibrated.
    pub fn attempt(now_tick: u64, now_tsc: u64, tsc_hz: u64) -> Self {
        Self::after(now_tick, now_tsc, tsc_hz, ATTEMPT_TICKS)
    }

    pub fn after(now_tick: u64, now_tsc: u64, tsc_hz: u64, ticks: u64) -> Self {
        Self {
            end_tick: now_tick + ticks,
            start_tsc: now_tsc,
            tsc_limit: (tsc_hz != 0).then(|| tsc_hz / 1000 * TICK_MS * ticks),
        }
    }

    /// Whether either clock says the deadline has passed.
    pub fn passed(&self, now_tick: u64, now_tsc: u64) -> bool {
        if now_tick >= self.end_tick {
            return true;
        }
        self.tsc_limit
            .is_some_and(|limit| now_tsc.wrapping_sub(self.start_tsc) >= limit)
    }

    /// The tick deadline as the existing xHCI waits take it (`until`).
    pub const fn until(&self) -> Option<u64> {
        Some(self.end_tick)
    }
}

/// The clocks and the yield a [`recovery_wait`] runs on. The kernel's adapter
/// reads `timer::TICKS` and the TSC and calls `sched::yield_now`, which runs
/// any ready thread and otherwise returns at once; it never sleeps on the tick.
pub trait Clocks {
    fn ticks(&mut self) -> u64;
    fn tsc(&mut self) -> u64;
    fn yield_now(&mut self);
}

/// How a [`recovery_wait`] ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WaitEnd {
    Done,
    Deadline,
    Cap,
}

/// Poll `done` until it is true, the deadline passes in either clock, or
/// `cap` iterations have run, whatever the clocks say (H16). Each iteration
/// yields once. The deadline is checked before each poll, so an expired
/// deadline beats a completion (relay 394's rule for the existing waits).
pub fn recovery_wait(
    clocks: &mut impl Clocks,
    deadline: &Deadline,
    cap: u64,
    mut done: impl FnMut() -> bool,
) -> WaitEnd {
    let mut n = 0u64;
    loop {
        if deadline.passed(clocks.ticks(), clocks.tsc()) {
            return WaitEnd::Deadline;
        }
        if done() {
            return WaitEnd::Done;
        }
        n += 1;
        if n >= cap {
            return WaitEnd::Cap;
        }
        clocks.yield_now();
    }
}

// --- The controller sequences (§3.3), against a trait -----------------------

/// xHCI endpoint context states (xHCI §6.2.3), as the sequence needs them.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EpState {
    Disabled,
    Running,
    Halted,
    Stopped,
    Error,
}

impl EpState {
    pub const fn from_raw(raw: u8) -> Self {
        match raw {
            0 => EpState::Disabled,
            1 => EpState::Running,
            2 => EpState::Halted,
            3 => EpState::Stopped,
            _ => EpState::Error,
        }
    }
}

/// An admission check's answer (§3.3 step 1, H4).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Admission {
    /// Generation unchanged and every port on the route connected.
    Yes,
    /// The device or a port on its route is gone: terminal, no reset.
    Gone,
    /// The route couldn't be read just now (a hub busy with another request
    /// past the deadline): a failed stage, not a verdict on the device.
    Unknown,
}

/// A device clear's result (§3.3 step 5).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClearResult {
    Ok,
    /// EP0 itself stalled: the host's EP0 is now halted (H10).
    Ep0Stalled,
    Failed,
}

/// The xHCI operations one attempt needs. Every command method returns the
/// completion code (`None` when no completion came before the deadline).
pub trait XhciSteps {
    /// The tick clock and TSC, for the stage deadline checks.
    fn now(&mut self) -> (u64, u64);
    /// Generation unchanged, slot enabled, and every port on the route
    /// connected and link-active (H4).
    fn admitted(&mut self) -> Admission;
    fn ep_state(&mut self) -> EpState;
    fn reset_endpoint(&mut self, deadline: &Deadline) -> Option<u32>;
    fn stop_endpoint(&mut self, deadline: &Deadline) -> Option<u32>;
    /// Discard every completion routed to this pipe and bump its epoch.
    fn drain_stale(&mut self);
    /// Zero the ring segment, re-arm its Link TRB, reset the producer to
    /// index 0 cycle 1, then Set TR Dequeue there with DCS=1.
    fn empty_ring(&mut self, deadline: &Deadline) -> Option<u32>;
    fn clear_halt(&mut self, deadline: &Deadline) -> ClearResult;
    /// Reset Endpoint on DCI 1 and Set TR Dequeue for EP0, with the same
    /// stopped-event barrier (H10). True when both completed with success.
    fn repair_ep0(&mut self, deadline: &Deadline) -> bool;
    /// Clear_TT_Buffer on the parent hub.
    fn clear_tt(&mut self, deadline: &Deadline) -> bool;
}

/// Run one xHCI attempt (§3.3). `series_reset` is the pipe's
/// [`PipeRecovery::series_reset`], updated when a hard Reset completes.
/// `tt` is [`tt_clear`]'s answer for this pipe and code.
pub fn run_xhci(
    steps: &mut impl XhciSteps,
    deadline: &Deadline,
    series_reset: &mut bool,
    tt: bool,
) -> Outcome {
    macro_rules! stage {
        () => {{
            let (t, c) = steps.now();
            if deadline.passed(t, c) {
                return Outcome::Failed(Stage::Deadline);
            }
            match steps.admitted() {
                Admission::Yes => {}
                Admission::Gone => return Outcome::Gone,
                Admission::Unknown => return Outcome::Failed(Stage::Admission),
            }
        }};
    }
    const OK: Option<u32> = Some(CC_SUCCESS);

    // 1. Admission.
    stage!();
    // 2. Quiesce, with readback.
    match steps.ep_state() {
        EpState::Halted => {
            if steps.reset_endpoint(deadline) != OK {
                return Outcome::Failed(Stage::Quiesce);
            }
            *series_reset = true;
        }
        EpState::Running => {
            if steps.stop_endpoint(deadline) != OK {
                // A stall that raced the stop leaves it Halted: the Stop then
                // fails with a context-state error; take the Reset (H3).
                if steps.ep_state() != EpState::Halted {
                    return Outcome::Failed(Stage::Quiesce);
                }
                stage!();
                if steps.reset_endpoint(deadline) != OK {
                    return Outcome::Failed(Stage::Quiesce);
                }
                *series_reset = true;
            } else if steps.ep_state() == EpState::Halted {
                stage!();
                if steps.reset_endpoint(deadline) != OK {
                    return Outcome::Failed(Stage::Quiesce);
                }
                *series_reset = true;
            }
        }
        EpState::Stopped => {}
        EpState::Disabled | EpState::Error => return Outcome::Failed(Stage::Quiesce),
    }
    if steps.ep_state() != EpState::Stopped {
        return Outcome::Failed(Stage::Quiesce);
    }
    if !*series_reset {
        // A Stop and Set TR Dequeue don't reset the host's toggle: continuing
        // to the device clear would leave the two sides out of step (H2).
        return Outcome::Failed(Stage::Origin);
    }
    // 3. Drain stale events, bump the epoch.
    stage!();
    steps.drain_stale();
    // 4. Empty ring.
    stage!();
    if steps.empty_ring(deadline) != OK {
        return Outcome::Failed(Stage::EmptyRing);
    }
    // 5. Device clear.
    stage!();
    match steps.clear_halt(deadline) {
        ClearResult::Ok => {}
        ClearResult::Ep0Stalled => {
            // The device answered CLEAR_FEATURE(ENDPOINT_HALT) with a STALL,
            // which halts EP0 on the host side: repair EP0 first (H10). A
            // repaired EP0 then counts the clear as done, as Linux's usbnet
            // treats -EPIPE from usb_clear_halt (the deferred kevent clears
            // its halt flag): a device that refuses the request has no halt
            // it will clear that way, and QEMU's usb-net is one. If the pipe
            // halts again the budget still ends it. A failed repair is Dead.
            if !steps.repair_ep0(deadline) {
                return Outcome::Dead(Stage::Ep0Repair);
            }
        }
        ClearResult::Failed => return Outcome::Failed(Stage::DeviceClear),
    }
    // 6. TT.
    if tt {
        stage!();
        if !steps.clear_tt(deadline) {
            return Outcome::Failed(Stage::Tt);
        }
    }
    // Published only within the deadline.
    stage!();
    Outcome::Recovered
}

/// An EHCI queue restart's result (§3.3 EHCI steps 2-3).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PauseResult {
    /// Paused, emptied, resumed, each confirmed.
    Paused,
    /// The lock wasn't admitted before the deadline.
    NotAdmitted,
    /// A pause or resume didn't confirm: the controller is killed, as today.
    ControllerKilled,
}

/// The EHCI operations one attempt needs.
pub trait EhciSteps {
    fn now(&mut self) -> (u64, u64);
    /// Generation unchanged; every port on the route connected and enabled.
    fn admitted(&mut self) -> Admission;
    /// Under `CMD_LOCK` (admitted by the deadline): pause the pipe's schedule
    /// (async for bulk, periodic for interrupt) and confirm it, empty the
    /// queue (every qTD token zeroed, tail=head, overlay token 0, so DATA0),
    /// then resume and confirm. A pause or resume that doesn't confirm kills
    /// the controller, as today.
    fn requeue_empty(&mut self, deadline: &Deadline) -> PauseResult;
    /// Discard the pipe's completions and bump its epoch.
    fn drain_stale(&mut self);
    fn clear_halt(&mut self, deadline: &Deadline) -> ClearResult;
    fn clear_tt(&mut self, deadline: &Deadline) -> bool;
}

/// Run one EHCI attempt (§3.3).
pub fn run_ehci(steps: &mut impl EhciSteps, deadline: &Deadline, tt: bool) -> Outcome {
    macro_rules! stage {
        () => {{
            let (t, c) = steps.now();
            if deadline.passed(t, c) {
                return Outcome::Failed(Stage::Deadline);
            }
            match steps.admitted() {
                Admission::Yes => {}
                Admission::Gone => return Outcome::Gone,
                Admission::Unknown => return Outcome::Failed(Stage::Admission),
            }
        }};
    }
    stage!();
    match steps.requeue_empty(deadline) {
        PauseResult::Paused => {}
        PauseResult::NotAdmitted => return Outcome::Failed(Stage::LockAdmission),
        PauseResult::ControllerKilled => return Outcome::Dead(Stage::Quiesce),
    }
    steps.drain_stale();
    stage!();
    match steps.clear_halt(deadline) {
        // A STALL answer is accepted as on xHCI (Linux usbnet's -EPIPE rule).
        // EHCI's control path already restarted the EP0 queue head after it
        // (`control_end` resets a halted control queue), so there is no EP0
        // repair to do here.
        ClearResult::Ok | ClearResult::Ep0Stalled => {}
        ClearResult::Failed => {
            return Outcome::Failed(Stage::DeviceClear);
        }
    }
    if tt {
        stage!();
        if !steps.clear_tt(deadline) {
            return Outcome::Failed(Stage::Tt);
        }
    }
    stage!();
    Outcome::Recovered
}
