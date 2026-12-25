// SPDX-License-Identifier: MPL-2.0
//! neo-test's one attempt loop, and what each failed attempt was
//! (`Plans/NOTE-2026-12-13-neo-test-retry-policy.md`).
//!
//! Every scenario runs through [`run_attempts`]. A failed attempt is
//! classified from facts recorded where they arise (QEMU's exit, a timeout, a
//! host error) and from the attempt's serial log, never from the wording of
//! the error. The scenario's attempt count and its first failure go to the
//! timing table, so a pass that needed a retry is `pass-retried`, counted in
//! the summary and listed in the batch report.
//!
//! **Step one (this file as it stands): the classification only labels.**
//! What is retried is unchanged: every failure, up to
//! `NEO_TEST_ATTEMPTS`. Step three is [`RETRY_ONLY_INFRASTRUCTURE`].

use std::fs;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

/// The note's rule, off: a scenario's own verdict is final and only an
/// infrastructure-shaped failure is retried. While `false`, every failed
/// attempt is retried, as before this file.
pub(crate) const RETRY_ONLY_INFRASTRUCTURE: bool = false;

/// What a failed attempt was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AttemptFailure {
    /// The scenario's kernel, userland or image did not build: no QEMU ran.
    Build,
    /// The host could not start QEMU or attach to it (a port refused).
    HostAttach,
    /// QEMU ended by a signal, or with a status that is no guest verdict.
    QemuAbnormalExit,
    /// QEMU hit the scenario's timeout before the guest's BEGIN frame: the
    /// boot never reached the scenario.
    TimeoutBeforeBegin,
    /// QEMU hit the timeout after BEGIN: a hang or a slow runner.
    TimeoutAfterBegin,
    /// The guest exited with the FAIL status.
    GuestFailStatus,
    /// The guest printed a FAIL frame (and did not exit with the FAIL status).
    GuestFailFrame,
    /// The guest finished without saying FAIL and a host-side check on the
    /// run failed: a required line, a capture, a budget.
    HostAssertion,
}

impl AttemptFailure {
    /// The word in the timing table and the batch report.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Build => "build",
            Self::HostAttach => "host-attach",
            Self::QemuAbnormalExit => "qemu-abnormal-exit",
            Self::TimeoutBeforeBegin => "timeout-before-begin",
            Self::TimeoutAfterBegin => "timeout-after-begin",
            Self::GuestFailStatus => "guest-fail-status",
            Self::GuestFailFrame => "guest-fail-frame",
            Self::HostAssertion => "host-assertion",
        }
    }

    /// Infrastructure-shaped: not the scenario's verdict, and not a
    /// deterministic build error. Under the note's rule only these are
    /// retried in the loop (a timeout after BEGIN has `--rerun-timeouts`).
    pub(crate) fn is_infrastructure(self) -> bool {
        matches!(
            self,
            Self::HostAttach | Self::QemuAbnormalExit | Self::TimeoutBeforeBegin
        )
    }

    /// Whether the loop tries again after this failure.
    pub(crate) fn retried(self, only_infrastructure: bool) -> bool {
        !only_infrastructure || self.is_infrastructure()
    }
}

/// How the attempt's last QEMU run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QemuEnd {
    /// It exited with this status code.
    Code(i32),
    /// It was killed by a signal (no status code).
    Signal,
    /// It hit the scenario's timeout and was killed by the harness.
    Timeout,
}

/// The facts a failed attempt is classified from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AttemptFacts {
    /// QEMU runs made by this attempt.
    pub qemu_runs: u32,
    /// How the last of them ended.
    pub last_end: Option<QemuEnd>,
    /// The host failed to start QEMU or attach to it during this attempt.
    pub host_error: bool,
    /// A build of the scenario's artifacts failed during this attempt.
    pub build_failed: bool,
    /// The attempt's serial log holds a BEGIN frame.
    pub serial_begin: bool,
    /// The attempt's serial log holds a FAIL frame.
    pub serial_fail: bool,
}

/// The guest's verdict statuses, as the host sees QEMU's debug exit.
pub(crate) const GUEST_PASS_STATUS: i32 = ((super::TEST_EXIT_SUCCESS << 1) | 1) as i32;
pub(crate) const GUEST_FAIL_STATUS: i32 = ((super::TEST_EXIT_FAILURE << 1) | 1) as i32;

/// A failed attempt's class. Order matters.
///
/// 1. The guest's own verdict (its FAIL status, then a FAIL frame in the
///    serial log) wins over everything: the guest said it, so nothing the
///    host recorded in the same attempt may hide it.
/// 2. A build failure, wherever in the attempt: a second boot's artifacts
///    can fail to build after a first boot passed.
/// 3. A host error (the host could not start QEMU or attach to it).
/// 4. The timeouts.
/// 5. A host assertion: the run finished and a host check on it failed.
///
/// A host error outranks a timeout and a host assertion because it can cause
/// both: keys that were never sent leave the guest waiting, or leave the
/// output the host checks for unwritten. Those are the host's reading of
/// what the guest did not do; a FAIL frame is the guest's own statement.
///
/// The limit of that rule (relay 1012, accepted by the PM): an attempt with
/// a recorded host error and a failed host assertion (or a timeout) is
/// host-attach, and under the rule it is retried. The two may be unrelated,
/// so this can retry a failure the scenario owns. What exposes it is the
/// listing of passes that needed a retry: the first failure of such an
/// attempt names both facts ([`first_failure_text`]). The rule is revisited
/// before [`RETRY_ONLY_INFRASTRUCTURE`] is ever turned on.
pub(crate) fn classify(f: AttemptFacts) -> AttemptFailure {
    if f.last_end == Some(QemuEnd::Code(GUEST_FAIL_STATUS)) {
        return AttemptFailure::GuestFailStatus;
    }
    if f.serial_fail {
        return AttemptFailure::GuestFailFrame;
    }
    if f.build_failed || (f.qemu_runs == 0 && !f.host_error) {
        return AttemptFailure::Build;
    }
    if f.host_error {
        return AttemptFailure::HostAttach;
    }
    match f.last_end {
        Some(QemuEnd::Timeout) if f.serial_begin => AttemptFailure::TimeoutAfterBegin,
        Some(QemuEnd::Timeout) => AttemptFailure::TimeoutBeforeBegin,
        // The guest's PASS status, or 0 (a guest power-off: the OT-90 and
        // two-boot scenarios end that way): the run finished, so what failed
        // is a check on it.
        Some(QemuEnd::Code(GUEST_PASS_STATUS)) | Some(QemuEnd::Code(0)) => {
            AttemptFailure::HostAssertion
        }
        Some(QemuEnd::Code(_)) | Some(QemuEnd::Signal) | None => AttemptFailure::QemuAbnormalExit,
    }
}

/// What the attempt would be without its recorded host error, when that is
/// a different class: the fact a host-attach class stands in front of.
pub(crate) fn behind_host_error(f: AttemptFacts) -> Option<AttemptFailure> {
    if !f.host_error || f.qemu_runs == 0 || classify(f) != AttemptFailure::HostAttach {
        return None;
    }
    Some(classify(AttemptFacts {
        host_error: false,
        ..f
    }))
}

/// The first-failure text of a failed attempt. For an attempt classed
/// host-attach in front of another fact, it names both: the host error and
/// what the attempt was without it, so the listing shows what coincided.
pub(crate) fn first_failure_text(f: AttemptFacts, err: &str, host_message: Option<&str>) -> String {
    let Some(behind) = behind_host_error(f) else {
        return one_line(err);
    };
    let host = match host_message {
        Some(m) if !err.contains(m) => format!("host error: {}; ", bounded(m, 100)),
        Some(_) => String::new(),
        None => "a host error was recorded; ".to_string(),
    };
    one_line(&format!("[{host}without it: {}] {err}", behind.word()))
}

// ── Facts, recorded where they arise ─────────────────────────────────────────

const END_NONE: i32 = i32::MIN;
const END_SIGNAL: i32 = i32::MIN + 1;
const END_TIMEOUT: i32 = i32::MIN + 2;

/// How the most recent QEMU run ended (`run_with_timeout_and_dump`).
static LAST_END: AtomicI32 = AtomicI32::new(END_NONE);
/// QEMU runs since the process started (never reset: an attempt's count is a
/// difference).
static QEMU_RUN_COUNT: AtomicU32 = AtomicU32::new(0);
/// The host failed to start QEMU or attach to it.
static HOST_ERROR: AtomicBool = AtomicBool::new(false);
/// A build of the scenario's artifacts failed.
static BUILD_FAILED: AtomicBool = AtomicBool::new(false);
/// The first host error's message in this attempt.
static HOST_ERROR_MESSAGE: Mutex<Option<String>> = Mutex::new(None);

/// A QEMU run ended. Called beside `record_qemu_run`.
pub(crate) fn record_qemu_end(end: QemuEnd) {
    let raw = match end {
        QemuEnd::Code(code) => code,
        QemuEnd::Signal => END_SIGNAL,
        QemuEnd::Timeout => END_TIMEOUT,
    };
    LAST_END.store(raw, Ordering::Relaxed);
    QEMU_RUN_COUNT.fetch_add(1, Ordering::Relaxed);
}

/// The host could not start QEMU, poll it, or attach to one of its ports.
pub(crate) fn record_host_error() {
    HOST_ERROR.store(true, Ordering::Relaxed);
}

/// Record a host error and pass its message on: for `map_err` at every
/// place the host fails to start QEMU, a helper process, or a connection to
/// one of QEMU's ports.
pub(crate) fn host_error(message: String) -> String {
    record_host_error();
    let mut first = HOST_ERROR_MESSAGE.lock().unwrap_or_else(|e| e.into_inner());
    if first.is_none() {
        *first = Some(message.clone());
    }
    message
}

/// The first host error message recorded in this attempt.
pub(crate) fn host_error_message() -> Option<String> {
    HOST_ERROR_MESSAGE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// A build of the scenario's kernel, userland or image failed.
pub(crate) fn record_build_failure() {
    BUILD_FAILED.store(true, Ordering::Relaxed);
}

/// Forget the last attempt's facts. The loop does this before each attempt.
pub(crate) fn begin_attempt() -> u32 {
    HOST_ERROR.store(false, Ordering::Relaxed);
    BUILD_FAILED.store(false, Ordering::Relaxed);
    *HOST_ERROR_MESSAGE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    LAST_END.store(END_NONE, Ordering::Relaxed);
    QEMU_RUN_COUNT.load(Ordering::Relaxed)
}

/// The facts of the attempt that began with `runs_before` QEMU runs made and
/// has just failed with `err`: what the recorders above saw, and the frames
/// in the serial log `err` names.
pub(crate) fn attempt_facts(err: &str, runs_before: u32) -> AttemptFacts {
    let (serial_begin, serial_fail) = serial_path(err)
        .and_then(|path| fs::read(path).ok())
        .map(|bytes| serial_frames(&String::from_utf8_lossy(&bytes)))
        .unwrap_or((false, false));
    AttemptFacts {
        qemu_runs: QEMU_RUN_COUNT.load(Ordering::Relaxed) - runs_before,
        last_end: last_end(),
        host_error: HOST_ERROR.load(Ordering::Relaxed),
        build_failed: BUILD_FAILED.load(Ordering::Relaxed),
        serial_begin,
        serial_fail,
    }
}

fn last_end() -> Option<QemuEnd> {
    match LAST_END.load(Ordering::Relaxed) {
        END_NONE => None,
        END_SIGNAL => Some(QemuEnd::Signal),
        END_TIMEOUT => Some(QemuEnd::Timeout),
        code => Some(QemuEnd::Code(code)),
    }
}

/// The serial log a failure message names (`serial=<path>`), as
/// `print_serial_tail` finds it.
pub(crate) fn serial_path(err: &str) -> Option<&str> {
    err.split_whitespace()
        .find_map(|word| word.strip_prefix("serial="))
        .map(|p| p.trim_end_matches([';', ',']))
}

/// Whether `serial` holds a BEGIN frame and a FAIL frame.
pub(crate) fn serial_frames(serial: &str) -> (bool, bool) {
    let frame = |event: &str| {
        serial.lines().any(|l| {
            l.contains("NEO_TEST/1 ")
                && l.split_whitespace()
                    .any(|w| w.strip_prefix("event=") == Some(event))
        })
    };
    (frame("BEGIN"), frame("FAIL"))
}

// ── The scenario's record ────────────────────────────────────────────────────

/// What the timing table says about a scenario's attempts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AttemptRecord {
    /// Attempts made (0: the scenario did not go through the loop).
    pub attempts: u32,
    /// The first failed attempt: its class and its message, on one line.
    pub first_failure: Option<(AttemptFailure, String)>,
}

static RECORD: Mutex<AttemptRecord> = Mutex::new(AttemptRecord {
    attempts: 0,
    first_failure: None,
});

/// The record of the scenario that just ran, and reset it.
pub(crate) fn take_attempt_record() -> AttemptRecord {
    std::mem::take(&mut *RECORD.lock().expect("attempt record lock"))
}

/// A failure message for one table cell: one line, no tabs, bounded.
pub(crate) fn one_line(message: &str) -> String {
    bounded(message, 240)
}

fn bounded(message: &str, max: usize) -> String {
    let flat: String = message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(max) {
        Some((at, _)) => format!("{}...", &flat[..at]),
        None => flat,
    }
}

// ── The loop ─────────────────────────────────────────────────────────────────

/// How one family of scenarios words its attempts.
#[derive(Clone, Copy)]
pub(crate) struct Wording {
    /// Between the scenario's name and "attempt": "", " aarch64", " two-boot".
    pub kind: &'static str,
    /// What is said before the next attempt.
    pub retrying: &'static str,
    /// When every attempt failed, return the last attempt's error as it is,
    /// without "failed after n attempts; ..; previous error: ..". The
    /// Arthur-memory loop always did.
    pub bare_last_error: bool,
}

impl Wording {
    pub(crate) const QEMU: Self = Self {
        kind: "",
        retrying: "after transient QEMU failure candidate",
        bare_last_error: false,
    };
}

/// Run `attempt` up to `attempts` times, until it passes. `on_failed` runs
/// after each failed attempt that will be retried (it prints the serial
/// tail). The attempt count and the first failure are left for
/// [`take_attempt_record`].
///
/// `only_infrastructure` is [`RETRY_ONLY_INFRASTRUCTURE`] outside tests.
pub(crate) fn run_attempts_with(
    name: &str,
    attempts: usize,
    wording: Wording,
    only_infrastructure: bool,
    mut facts: impl FnMut(&str) -> AttemptFacts,
    mut attempt: impl FnMut(usize) -> Result<(), String>,
    mut on_failed: impl FnMut(usize, &str),
) -> Result<(), String> {
    let kind = wording.kind;
    let mut previous_error: Option<String> = None;
    let mut record = AttemptRecord::default();
    let mut result = Err(format!(
        "`{name}` did not complete after {attempts} attempt(s)"
    ));
    for n in 1..=attempts {
        record.attempts = n as u32;
        match attempt(n) {
            Ok(()) => {
                if n > 1 {
                    eprintln!(
                        "[xtask] neo-test: `{name}`{kind} PASS after retry attempt {n}/{attempts}"
                    );
                }
                result = Ok(());
                break;
            }
            Err(err) => {
                let attempt_facts = facts(&err);
                let class = classify(attempt_facts);
                if record.first_failure.is_none() {
                    let text =
                        first_failure_text(attempt_facts, &err, host_error_message().as_deref());
                    record.first_failure = Some((class, text));
                }
                let last = n == attempts || !class.retried(only_infrastructure);
                // The wording of the first line is what log readers match;
                // the class has a line of its own.
                eprintln!("[xtask] neo-test: `{name}`{kind} attempt {n}/{attempts} failed: {err}");
                eprintln!(
                    "[xtask] neo-test: `{name}` attempt {n}/{attempts} was: {}{}",
                    class.word(),
                    if last { " (final)" } else { "" }
                );
                if let Some(behind) = behind_host_error(attempt_facts) {
                    eprintln!(
                        "[xtask] neo-test: `{name}` attempt {n}/{attempts} also: {} \
                         without its host error",
                        behind.word()
                    );
                }
                if !last {
                    on_failed(n, &err);
                    eprintln!("[xtask] neo-test: retrying `{name}` {}", wording.retrying);
                    previous_error = Some(err);
                    continue;
                }
                on_failed(n, &err);
                result = Err(
                    match previous_error.take().filter(|_| !wording.bare_last_error) {
                        Some(previous) => format!(
                            "`{name}` failed after {n}{kind} attempts; last error: {err}; previous error: {previous}"
                        ),
                        None => err,
                    },
                );
                break;
            }
        }
    }
    *RECORD.lock().expect("attempt record lock") = record;
    result
}

/// [`run_attempts_with`] on the real facts: the QEMU runs this attempt made,
/// how the last ended, a host error, and the frames in the attempt's serial
/// log (the one the failure names).
pub(crate) fn run_attempts(
    name: &str,
    wording: Wording,
    mut attempt: impl FnMut(usize) -> Result<(), String>,
    on_failed: impl FnMut(usize, &str),
) -> Result<(), String> {
    let runs_before = std::cell::Cell::new(0u32);
    run_attempts_with(
        name,
        super::test_scenario_attempts(),
        wording,
        RETRY_ONLY_INFRASTRUCTURE,
        |err| attempt_facts(err, runs_before.get()),
        |n| {
            runs_before.set(begin_attempt());
            attempt(n)
        },
        on_failed,
    )
}
