// SPDX-License-Identifier: MPL-2.0
//! The attempt loop and its classifier
//! (`Plans/NOTE-2026-12-13-neo-test-retry-policy.md`).

use std::cell::{Cell, RefCell};

use super::neo_test_retry::{
    AttemptFacts, AttemptFailure, GUEST_FAIL_STATUS, GUEST_PASS_STATUS, QemuEnd,
    RETRY_ONLY_INFRASTRUCTURE, Wording, attempt_facts, begin_attempt, behind_host_error, classify,
    first_failure_text, host_error, host_error_message, one_line, record_build_failure,
    record_qemu_end, run_attempts_with, serial_frames, serial_path, take_attempt_record,
};

/// A loopback address that refuses connections. Not a port taken from the
/// system and released: another test running beside this one can be given
/// that port and listen on it. Port 1 is privileged and nothing in the
/// tests binds it.
fn refusing_addr() -> std::net::SocketAddr {
    ([127, 0, 0, 1], 1).into()
}

/// The record is one static: tests that run the loop take turns.
static LOOP: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn facts(runs: u32, end: Option<QemuEnd>) -> AttemptFacts {
    AttemptFacts {
        qemu_runs: runs,
        last_end: end,
        host_error: false,
        build_failed: false,
        serial_begin: true,
        serial_fail: false,
    }
}

/// Each kind of failed attempt, from the facts it leaves.
#[test]
fn each_failure_has_its_class() {
    use AttemptFailure::*;
    // The guest exited with the FAIL status (35).
    assert_eq!(GUEST_FAIL_STATUS, 35);
    assert_eq!(GUEST_PASS_STATUS, 33);
    assert_eq!(
        classify(AttemptFacts {
            serial_fail: true,
            ..facts(1, Some(QemuEnd::Code(35)))
        }),
        GuestFailStatus
    );
    // The FAIL status alone is enough: the frame may be lost.
    assert_eq!(classify(facts(1, Some(QemuEnd::Code(35)))), GuestFailStatus);
    // A FAIL frame without the FAIL status.
    assert_eq!(
        classify(AttemptFacts {
            serial_fail: true,
            ..facts(1, Some(QemuEnd::Code(33)))
        }),
        GuestFailFrame
    );
    // The guest finished (PASS status, or a power-off) and a host check failed.
    assert_eq!(classify(facts(1, Some(QemuEnd::Code(33)))), HostAssertion);
    assert_eq!(classify(facts(2, Some(QemuEnd::Code(0)))), HostAssertion);
    // A timeout, before and after the scenario's BEGIN frame.
    assert_eq!(
        classify(AttemptFacts {
            serial_begin: false,
            ..facts(1, Some(QemuEnd::Timeout))
        }),
        TimeoutBeforeBegin
    );
    assert_eq!(
        classify(facts(1, Some(QemuEnd::Timeout))),
        TimeoutAfterBegin
    );
    // The guest's verdict wins over a timeout: it said FAIL, then hung.
    assert_eq!(
        classify(AttemptFacts {
            serial_fail: true,
            ..facts(1, Some(QemuEnd::Timeout))
        }),
        GuestFailFrame
    );
    // The host could not attach, and the guest gave no verdict: whatever
    // QEMU then did (finished, timed out, or died).
    for end in [QemuEnd::Timeout, QemuEnd::Signal, QemuEnd::Code(1)] {
        assert_eq!(
            classify(AttemptFacts {
                host_error: true,
                ..facts(1, Some(end))
            }),
            HostAttach
        );
    }
    assert_eq!(
        classify(AttemptFacts {
            host_error: true,
            ..facts(1, Some(QemuEnd::Code(33)))
        }),
        HostAttach
    );
    assert_eq!(
        classify(AttemptFacts {
            host_error: true,
            ..facts(0, None)
        }),
        HostAttach
    );
    // A guest verdict wins over a host error and over a build failure in the
    // same attempt (relay 1004): by status, and by frame.
    for (host_error, build_failed) in [(true, false), (false, true), (true, true)] {
        assert_eq!(
            classify(AttemptFacts {
                host_error,
                build_failed,
                ..facts(1, Some(QemuEnd::Code(35)))
            }),
            GuestFailStatus
        );
        for end in [QemuEnd::Code(1), QemuEnd::Code(33), QemuEnd::Timeout] {
            assert_eq!(
                classify(AttemptFacts {
                    host_error,
                    build_failed,
                    serial_fail: true,
                    ..facts(1, Some(end))
                }),
                GuestFailFrame
            );
        }
    }
    // A build failure wins over a host error.
    assert_eq!(
        classify(AttemptFacts {
            host_error: true,
            build_failed: true,
            ..facts(1, Some(QemuEnd::Code(33)))
        }),
        Build
    );
    // QEMU killed by a signal, or a status that is no guest verdict.
    assert_eq!(classify(facts(1, Some(QemuEnd::Signal))), QemuAbnormalExit);
    assert_eq!(classify(facts(1, Some(QemuEnd::Code(1)))), QemuAbnormalExit);
    // No QEMU run at all: the build.
    assert_eq!(classify(facts(0, None)), Build);
}

/// The note's rule, as step three will switch it on: which classes the loop
/// tries again.
#[test]
fn only_infrastructure_is_retried_under_the_rule() {
    use AttemptFailure::*;
    let all = [
        Build,
        HostAttach,
        QemuAbnormalExit,
        TimeoutBeforeBegin,
        TimeoutAfterBegin,
        GuestFailStatus,
        GuestFailFrame,
        HostAssertion,
    ];
    for class in all {
        assert!(
            class.retried(false),
            "{class:?}: today every failure is retried"
        );
    }
    let retried: Vec<AttemptFailure> = all.into_iter().filter(|c| c.retried(true)).collect();
    assert_eq!(retried, [HostAttach, QemuAbnormalExit, TimeoutBeforeBegin]);
    // Each class has its own word, for the table.
    let mut words: Vec<&str> = all.iter().map(|c| c.word()).collect();
    words.sort_unstable();
    words.dedup();
    assert_eq!(words.len(), all.len());
}

/// Step one changes no behaviour: the rule is off. Checked at compile time.
const _: () = assert!(!RETRY_ONLY_INFRASTRUCTURE, "step three, not this change");

#[test]
fn frames_are_read_from_the_serial_log() {
    let log = "boot\nNEO_TEST/1 event=BEGIN name=x\nwork\nNEO_TEST/1 event=FAIL name=x reason=y\n";
    assert_eq!(serial_frames(log), (true, true));
    assert_eq!(
        serial_frames("NEO_TEST/1 event=BEGIN name=x\nNEO_TEST/1 event=PASS name=x\n"),
        (true, false)
    );
    assert_eq!(
        serial_frames("no frames; event=FAIL in prose\n"),
        (false, false)
    );
    assert_eq!(
        serial_frames("NEO_TEST/1 event=BEGINNING\n"),
        (false, false)
    );
    assert_eq!(
        serial_path("`x` emitted FAIL; serial=/tmp/x.attempt1.serial.log"),
        Some("/tmp/x.attempt1.serial.log")
    );
    assert_eq!(
        serial_path("QEMU timed out; serial=/tmp/a.log; more"),
        Some("/tmp/a.log")
    );
    assert_eq!(serial_path("no log named"), None);
}

#[test]
fn a_failure_message_fits_one_table_cell() {
    assert_eq!(one_line("a\tb\nc   d"), "a b c d");
    let long = one_line(&"x".repeat(1000));
    assert_eq!(long.chars().count(), 243);
    assert!(long.ends_with("..."));
}

/// Run the loop over a script of attempt results; return its result, how
/// many attempts ran and which attempts `on_failed` saw.
fn run(
    script: &[Result<(), &str>],
    attempts: usize,
    only_infrastructure: bool,
    class_facts: impl Fn(&str) -> AttemptFacts,
) -> (Result<(), String>, usize, Vec<usize>) {
    let ran = Cell::new(0usize);
    let seen = RefCell::new(Vec::new());
    let result = run_attempts_with(
        "scn",
        attempts,
        Wording::QEMU,
        only_infrastructure,
        |err| class_facts(err),
        |n| {
            ran.set(n);
            script[n - 1].map_err(str::to_string)
        },
        |n, _| seen.borrow_mut().push(n),
    );
    (result, ran.get(), seen.into_inner())
}

fn guest_fail(_: &str) -> AttemptFacts {
    facts(1, Some(QemuEnd::Code(GUEST_FAIL_STATUS)))
}

/// Today's behaviour, kept: every failure is retried up to the attempt
/// count, whatever it was; a pass stops the loop; the last failure's message
/// carries the one before it.
#[test]
fn every_failure_is_retried_as_before() {
    let _turn = LOOP.lock().unwrap_or_else(|e| e.into_inner());
    // First attempt passes: one attempt, no failure recorded.
    let (result, ran, seen) = run(&[Ok(())], 4, false, guest_fail);
    assert!(result.is_ok() && ran == 1 && seen.is_empty());
    let record = take_attempt_record();
    assert_eq!((record.attempts, record.first_failure), (1, None));

    // The scenario's own FAIL, then a pass: retried, and recorded.
    let (result, ran, seen) = run(
        &[Err("said FAIL"), Err("again"), Ok(())],
        4,
        false,
        guest_fail,
    );
    assert!(result.is_ok());
    assert_eq!((ran, seen), (3, vec![1, 2]));
    let record = take_attempt_record();
    assert_eq!(record.attempts, 3);
    assert_eq!(
        record.first_failure,
        Some((AttemptFailure::GuestFailStatus, "said FAIL".to_string())),
        "the first failure, not the last"
    );

    // Every attempt fails: all four run, the error names the last two.
    let (result, ran, seen) = run(
        &[Err("e1"), Err("e2"), Err("e3"), Err("e4")],
        4,
        false,
        guest_fail,
    );
    assert_eq!(ran, 4);
    assert_eq!(
        seen,
        [1, 2, 3, 4],
        "the last attempt's serial tail is printed too"
    );
    assert_eq!(
        result.expect_err("all failed"),
        "`scn` failed after 4 attempts; last error: e4; previous error: e3"
    );
    assert_eq!(take_attempt_record().attempts, 4);

    // One attempt allowed: the bare error, as before.
    let (result, ran, _) = run(&[Err("only")], 1, false, guest_fail);
    assert_eq!((result, ran), (Err("only".to_string()), 1));
    let _ = take_attempt_record();
}

/// Step three, behind its switch: a scenario's own verdict stops at one
/// attempt; an infrastructure failure is still retried, and counted.
#[test]
fn under_the_rule_a_verdict_is_final_and_infrastructure_is_retried() {
    let _turn = LOOP.lock().unwrap_or_else(|e| e.into_inner());
    let frame = |_: &str| AttemptFacts {
        serial_fail: true,
        ..facts(1, Some(QemuEnd::Code(GUEST_PASS_STATUS)))
    };
    let oracle = |_: &str| facts(1, Some(QemuEnd::Code(GUEST_PASS_STATUS)));
    let build = |_: &str| facts(0, None);
    let after_begin = |_: &str| facts(1, Some(QemuEnd::Timeout));
    for (what, class_facts) in [
        (
            "the FAIL status",
            &guest_fail as &dyn Fn(&str) -> AttemptFacts,
        ),
        ("a FAIL frame", &frame),
        ("a host assertion", &oracle),
        ("a build failure", &build),
        ("a timeout after BEGIN", &after_begin),
    ] {
        let (result, ran, _) = run(&[Err("no"), Ok(())], 4, true, class_facts);
        assert_eq!(ran, 1, "{what} is final");
        assert_eq!(result, Err("no".to_string()), "{what}");
        assert_eq!(take_attempt_record().attempts, 1, "{what}");
    }
    let attach = |_: &str| AttemptFacts {
        host_error: true,
        ..facts(0, None)
    };
    let signal = |_: &str| facts(1, Some(QemuEnd::Signal));
    let before_begin = |_: &str| AttemptFacts {
        serial_begin: false,
        ..facts(1, Some(QemuEnd::Timeout))
    };
    for (what, class_facts, class) in [
        (
            "an attach error",
            &attach as &dyn Fn(&str) -> AttemptFacts,
            AttemptFailure::HostAttach,
        ),
        ("a signal", &signal, AttemptFailure::QemuAbnormalExit),
        (
            "a timeout before BEGIN",
            &before_begin,
            AttemptFailure::TimeoutBeforeBegin,
        ),
    ] {
        let (result, ran, _) = run(&[Err("infra"), Ok(())], 4, true, class_facts);
        assert!(result.is_ok(), "{what} is retried");
        assert_eq!(ran, 2, "{what}");
        let record = take_attempt_record();
        assert_eq!(record.attempts, 2, "{what} is counted");
        assert_eq!(
            record.first_failure,
            Some((class, "infra".to_string())),
            "{what}"
        );
    }
    // A verdict after an infrastructure retry is still final.
    let mixed = |err: &str| {
        if err == "infra" {
            attach(err)
        } else {
            guest_fail(err)
        }
    };
    let (result, ran, _) = run(&[Err("infra"), Err("verdict"), Ok(())], 4, true, mixed);
    assert_eq!(ran, 2);
    assert_eq!(
        result.expect_err("the verdict stands"),
        "`scn` failed after 2 attempts; last error: verdict; previous error: infra"
    );
    let _ = take_attempt_record();
}

/// The batch report's own shell, taken from the workflow and run on timing
/// tables: a retried pass keeps the batch green, is counted, and is listed
/// under its own heading with its attempts and first failure. A failure is
/// still a failure.
#[test]
fn the_batch_report_lists_retried_passes_and_stays_green() {
    use std::fs;
    use std::process::Command;
    let ci = fs::read_to_string(super::workspace_root().join(".github/workflows/ci.yml"))
        .expect("read ci.yml");
    let job = &ci[ci
        .find("\n  batch-report:\n")
        .expect("the batch-report job")..];
    let step = &job[job.find("      - name: Report\n").expect("the Report step")..];
    let body =
        &step[step.find("        run: |\n").expect("its script") + "        run: |\n".len()..];
    let body = &body[..body.find("\n\n  #").expect("the end of the job")];
    let script: String = body
        .lines()
        .map(|l| l.strip_prefix("          ").unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        script.contains("Merge evidence: yes") && script.contains("retried"),
        "{script}"
    );

    const HEADER: &str =
        "scenario\twall_s\tqemu_s\tbuild_s\tqemu_runs\tresult\tattempts\tfirst_failure\n";
    let report = |tag: &str, extra_row: &str| -> (bool, String) {
        let dir =
            std::env::temp_dir().join(format!("xtask-batch-report-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for shard in 1..=8 {
            let d = dir.join(format!("timings/neo-test-timings-shard-{shard}"));
            fs::create_dir_all(&d).expect("mkdir");
            let mut table = format!("{HEADER}plain_{shard}\t10.0\t5.0\t5.0\t1\tpass\t1\t-\n");
            if shard == 3 {
                table.push_str("mem_quota\t26.9\t17.0\t9.9\t2\tpass-retried\t2\tguest-fail-status: `mem_quota` did not exit via debug success\n");
                table.push_str(extra_row);
            }
            fs::write(d.join("timings.tsv"), table).expect("write");
        }
        fs::write(dir.join("report.sh"), &script).expect("write the script");
        let out = Command::new("bash")
            .arg("report.sh")
            .current_dir(&dir)
            .env("RUNNER_TEMP", &dir)
            .env("GITHUB_STEP_SUMMARY", dir.join("summary.md"))
            .env("SHARDS", "[1,2,3,4,5,6,7,8]")
            .env("MODE", "full")
            .env("FULL", "true")
            .env("PREFIX", "")
            .env("STACK", "")
            .env("STACK_RUNS", "")
            .env("LANDING", "")
            .env("LANDS_ON", "abc")
            .env("BASE", "abc")
            .env("MEMBERS", "1:def")
            .env("TREE", "0123")
            .env("RUN_ID", "1")
            .env("RUN_URL", "https://example.invalid/run/1")
            .envs(
                [
                    "PLAN_RESULT",
                    "QEMU_RESULT",
                    "HOST_RESULT",
                    "BUILD_RESULT",
                    "RNG_RESULT",
                    "XSAVE_RESULT",
                    "FUZZ_RESULT",
                ]
                .map(|k| (k, "success")),
            )
            .output()
            .expect("run the report");
        let text = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        let _ = fs::remove_dir_all(&dir);
        (out.status.success(), text)
    };

    let (green, text) = report("retried", "");
    assert!(green, "a retried pass is not a failure:\n{text}");
    assert!(text.contains("Merge evidence: yes"), "{text}");
    assert!(
        text.contains("#### Passed only after a retry (1)"),
        "{text}"
    );
    assert!(
        text.contains("- `mem_quota` (shard 3): 2 attempts; first failure: guest-fail-status: `mem_quota` did not exit via debug success"),
        "{text}"
    );
    assert!(text.contains("#### Scenario failures (0)"), "{text}");

    // A timed-out scenario whose re-run passed on a retry is still listed as
    // a timeout that passed its re-run, and as a retried pass.
    let (green, text) = report(
        "rerun",
        "slow\t200.0\t180.0\t20.0\t1\tFAIL-timeout\t1\ttimeout-after-begin: QEMU timed out\n\
         slow\t30.0\t20.0\t10.0\t2\trerun-pass-retried\t2\thost-attach: connect serial chardev refused\n",
    );
    assert!(green, "{text}");
    assert!(
        text.contains("#### Timeouts that passed their one re-run (1)"),
        "{text}"
    );
    assert!(
        text.contains("#### Passed only after a retry (2)"),
        "{text}"
    );
    assert!(
        text.contains("- `slow` (shard 3): 2 attempts; first failure: host-attach"),
        "{text}"
    );

    // A real failure beside it: not green.
    let (green, text) = report(
        "failed",
        "broken\t9.0\t4.0\t5.0\t4\tFAIL\t4\tguest-fail-status: said FAIL\n",
    );
    assert!(!green, "{text}");
    assert!(
        text.contains("#### Scenario failures (1)") && text.contains("Merge evidence: no"),
        "{text}"
    );
    assert!(
        text.contains("#### Passed only after a retry (1)"),
        "{text}"
    );
}

/// The workflow's step that keeps a retried pass's serial logs, run on a
/// fixture: every attempt's log of a `pass-retried` scenario is collected,
/// and no other scenario's.
#[test]
fn the_serial_logs_of_a_retried_pass_are_kept() {
    use std::fs;
    use std::process::Command;
    let ci = fs::read_to_string(super::workspace_root().join(".github/workflows/ci.yml"))
        .expect("read ci.yml");
    let step = &ci[ci
        .find("      - name: Collect the serial logs of retried passes\n")
        .expect("the collect step")..];
    assert!(step.contains("continue-on-error: true"), "advisory");
    let body =
        &step[step.find("        run: |\n").expect("its script") + "        run: |\n".len()..];
    let body = &body[..body.find("\n\n      - name:").expect("the next step")];
    let script: String = body
        .lines()
        .map(|l| l.strip_prefix("          ").unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n");
    let upload = &step[step
        .find("      - name: Upload the serial logs of retried passes\n")
        .expect("the upload step")..];
    assert!(upload.contains("if: always() && steps.retried_logs.outputs.found == 'true'"));
    assert!(upload.contains("continue-on-error: true"));

    let run = |tag: &str, table: &str| -> (String, Vec<String>) {
        let dir =
            std::env::temp_dir().join(format!("xtask-retried-logs-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let logs = dir.join("target/neo-test");
        fs::create_dir_all(&logs).expect("mkdir");
        fs::write(logs.join("timings.tsv"), table).expect("write");
        for name in [
            "mem_quota.attempt1.serial.log",
            "mem_quota.attempt2.serial.log",
            "mem_quota.serial.log",
            "mem_quota_other.attempt1.serial.log",
            "clean.attempt1.serial.log",
            "two.attempt1.boot1.serial.log",
        ] {
            fs::write(logs.join(name), name).expect("write");
        }
        fs::write(dir.join("collect.sh"), &script).expect("write");
        let output = dir.join("output");
        let out = Command::new("bash")
            .arg("collect.sh")
            .current_dir(&dir)
            .env("GITHUB_OUTPUT", &output)
            .output()
            .expect("run the step");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let mut kept: Vec<String> = fs::read_dir(logs.join("retried-logs"))
            .map(|d| {
                d.map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        kept.sort();
        let found = fs::read_to_string(&output).unwrap_or_default();
        let _ = fs::remove_dir_all(&dir);
        (found, kept)
    };
    const HEADER: &str =
        "scenario\twall_s\tqemu_s\tbuild_s\tqemu_runs\tresult\tattempts\tfirst_failure\n";
    let (found, kept) = run(
        "one",
        &format!(
            "{HEADER}clean\t1.0\t1.0\t0.0\t1\tpass\t1\t-\nmem_quota\t26.9\t17.0\t9.9\t2\tpass-retried\t2\tguest-fail-status: x\nmem_quota_other\t1.0\t1.0\t0.0\t1\tpass\t1\t-\n"
        ),
    );
    assert_eq!(found.trim(), "found=true");
    assert_eq!(
        kept,
        [
            "mem_quota.attempt1.serial.log",
            "mem_quota.attempt2.serial.log",
            "mem_quota.serial.log"
        ],
        "every attempt of the retried scenario, and no other scenario's"
    );
    let (found, kept) = run(
        "none",
        &format!(
            "{HEADER}clean\t1.0\t1.0\t0.0\t1\tpass\t1\t-\nmem_quota\t9.0\t4.0\t5.0\t4\tFAIL\t4\tguest-fail-status: x\n"
        ),
    );
    assert_eq!(found.trim(), "found=false");
    assert!(kept.is_empty(), "{kept:?}");
    let (found, kept) = run(
        "rerun",
        &format!("{HEADER}two\t9.0\t4.0\t5.0\t3\trerun-pass-retried\t2\thost-attach: x\n"),
    );
    assert_eq!(found.trim(), "found=true");
    assert_eq!(kept, ["two.attempt1.boot1.serial.log"]);
}

/// Relay 990 item 1, through the recording path: an HMP-scripted scenario
/// whose monitor refuses connections after the guest began. The script's
/// connect fails, QEMU then runs to its timeout, and the attempt must be a
/// host attach error (retried under the rule), not a timeout after BEGIN.
#[test]
fn a_refused_monitor_connection_is_a_host_attach_error() {
    use std::time::Instant;
    let _turn = LOOP.lock().unwrap_or_else(|e| e.into_inner());
    let addr = refusing_addr();
    let dir = std::env::temp_dir().join(format!("xtask-retry-hmp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    let serial = dir.join("ps2_keyboard.attempt1.serial.log");
    std::fs::write(
        &serial,
        "boot\nNEO_TEST/1 event=BEGIN name=ps2_keyboard\nwaiting for keys\n",
    )
    .expect("write");

    let runs_before = begin_attempt();
    let connect = super::connect_command_target(
        super::CommandTarget::HmpKeyboard {
            addr,
            screenshot_rel: None,
        },
        Instant::now(),
    );
    let err = connect.err().expect("the monitor refuses the connection");
    assert!(err.contains("connect QEMU HMP monitor"), "{err}");
    // The runner then sees QEMU hit its timeout.
    record_qemu_end(QemuEnd::Timeout);
    let timeout = format!(
        "QEMU timed out after 180s for `ps2_keyboard`; serial={}",
        serial.display()
    );
    let facts = attempt_facts(&timeout, runs_before);
    assert!(
        facts.host_error && facts.serial_begin && facts.qemu_runs == 1,
        "{facts:?}"
    );
    assert_eq!(facts.last_end, Some(QemuEnd::Timeout));
    let class = classify(facts);
    assert_eq!(class, AttemptFailure::HostAttach);
    assert!(
        class.retried(true),
        "an attach error is retried under the rule"
    );

    // The same timeout without the refused connection is a timeout after
    // BEGIN: the next attempt starts clean.
    let runs_before = begin_attempt();
    record_qemu_end(QemuEnd::Timeout);
    assert_eq!(
        classify(attempt_facts(&timeout, runs_before)),
        AttemptFailure::TimeoutAfterBegin
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Relay 1004's input: the monitor connection fails (a recorded host error),
/// the serial log holds the guest's FAIL frame, and QEMU ends with a status
/// that is no guest verdict. The guest's verdict must win, and it is final
/// under the rule: a host error must not turn a guest FAIL into a retry.
#[test]
fn a_guest_fail_frame_wins_over_a_refused_monitor_connection() {
    use std::time::Instant;
    let _turn = LOOP.lock().unwrap_or_else(|e| e.into_inner());
    let addr = refusing_addr();
    let dir = std::env::temp_dir().join(format!("xtask-retry-hmp-fail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    let serial = dir.join("ps2_keyboard.attempt1.serial.log");
    std::fs::write(
        &serial,
        "boot\nNEO_TEST/1 event=BEGIN name=ps2_keyboard\nNEO_TEST/1 event=FAIL name=ps2_keyboard reason=no-keys\n",
    )
    .expect("write");

    let runs_before = begin_attempt();
    let connect = super::connect_command_target(
        super::CommandTarget::HmpKeyboard {
            addr,
            screenshot_rel: None,
        },
        Instant::now(),
    );
    assert!(connect.is_err(), "the monitor refuses the connection");
    for end in [QemuEnd::Code(1), QemuEnd::Timeout] {
        record_qemu_end(end);
        let err = format!("`ps2_keyboard` failed; serial={}", serial.display());
        let facts = attempt_facts(&err, runs_before);
        assert!(facts.host_error && facts.serial_fail, "{facts:?}");
        let class = classify(facts);
        assert_eq!(class, AttemptFailure::GuestFailFrame, "{end:?}");
        assert!(
            !class.retried(true),
            "a guest verdict is final under the rule"
        );
    }
    // The FAIL status, with the same recorded host error.
    record_qemu_end(QemuEnd::Code(GUEST_FAIL_STATUS));
    assert_eq!(
        classify(attempt_facts("no serial named", runs_before)),
        AttemptFailure::GuestFailStatus
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Relay 1012's input, pinned as accepted behaviour: a host error recorded
/// in the same attempt as a failed host assertion (one QEMU run, ended with
/// the guest's PASS status, no FAIL frame). The class is host-attach and,
/// under the rule, the attempt is retried, though the assertion may be the
/// scenario's own. What exposes it: the first-failure text names both facts.
#[test]
fn a_host_error_with_a_failed_host_assertion_is_retried_and_names_both() {
    let _turn = LOOP.lock().unwrap_or_else(|e| e.into_inner());
    let input = AttemptFacts {
        qemu_runs: 1,
        last_end: Some(QemuEnd::Code(GUEST_PASS_STATUS)),
        host_error: true,
        build_failed: false,
        serial_begin: true,
        serial_fail: false,
    };
    assert_eq!(classify(input), AttemptFailure::HostAttach);
    assert!(classify(input).retried(true));
    assert_eq!(
        behind_host_error(input),
        Some(AttemptFailure::HostAssertion)
    );
    // Without the host error the same attempt is final.
    let alone = AttemptFacts {
        host_error: false,
        ..input
    };
    assert_eq!(classify(alone), AttemptFailure::HostAssertion);
    assert!(!classify(alone).retried(true));
    assert_eq!(behind_host_error(alone), None);

    let assertion = "`desktop_boot` serial lacks required line `DESKTOP: ready`";
    let host = "connect QEMU HMP monitor 127.0.0.1:4444: Connection refused";
    let text = first_failure_text(input, assertion, Some(host));
    assert!(text.contains(host), "{text}");
    assert!(text.contains("without it: host-assertion"), "{text}");
    assert!(text.contains(assertion), "{text}");
    // The attempt's error is the host error itself: said once.
    let text = first_failure_text(input, host, Some(host));
    assert_eq!(text.matches(host).count(), 1, "{text}");
    assert!(text.contains("without it: host-assertion"), "{text}");
    // A host error with a timeout behind it.
    let timed_out = AttemptFacts {
        last_end: Some(QemuEnd::Timeout),
        ..input
    };
    assert!(
        first_failure_text(timed_out, "QEMU timed out", None)
            .contains("without it: timeout-after-begin")
    );
    // No host error, or a guest verdict: the message alone.
    assert_eq!(first_failure_text(alone, assertion, None), assertion);

    // Through the loop, with the real recorder: attempt 1 has both and is
    // retried under the rule; attempt 2 has the assertion alone and is final.
    let mut seen = Vec::new();
    let result = run_attempts_with(
        "desktop_boot",
        4,
        Wording::QEMU,
        true,
        |_| AttemptFacts {
            host_error: host_error_message().is_some(),
            ..alone
        },
        |n| {
            begin_attempt();
            seen.push(n);
            if n == 1 {
                let _ = host_error(host.to_string());
            }
            Err(assertion.to_string())
        },
        |_, _| {},
    );
    assert!(result.is_err());
    assert_eq!(seen, [1, 2], "retried once, then final");
    let record = take_attempt_record();
    let (class, text) = record.first_failure.expect("first failure");
    assert_eq!(class, AttemptFailure::HostAttach);
    assert!(
        text.contains(host)
            && text.contains("without it: host-assertion")
            && text.contains(assertion),
        "{text}"
    );
}

/// Every place the host starts or attaches to QEMU, or a helper, records a
/// host error with its message (relay 990 item 1: audit all of them).
#[test]
fn every_attach_and_connect_failure_records_a_host_error() {
    let main = std::fs::read_to_string(super::workspace_root().join("tools/xtask/src/main.rs"))
        .expect("main.rs");
    let qmp = std::fs::read_to_string(super::workspace_root().join("tools/xtask/src/qmp.rs"))
        .expect("qmp.rs");
    for (source, message) in [
        (&main, "connect serial chardev"),
        (&main, "connect QEMU HMP monitor"),
        (&main, "set QEMU HMP read timeout"),
        (&main, "set QEMU HMP write timeout"),
        (&main, "set serial chardev read timeout"),
        (&main, "virtio-accel host did not create socket within"),
        (&main, "failed to launch QEMU for"),
        (&main, "poll QEMU for"),
        (&main, "collect QEMU output for"),
        (&main, "collect timed-out QEMU output for"),
        (&main, "poll virtio-accel host"),
        (&main, "virtio-accel host exited before socket ready"),
        (&main, "TCP port: {e}"),
        (&qmp, "qmp: bind loopback"),
        (&qmp, "qmp: QEMU did not connect within"),
    ] {
        let at = source
            .find(message)
            .unwrap_or_else(|| panic!("`{message}` is no longer in the source"));
        let before = &source[at.saturating_sub(220)..at];
        assert!(
            before.contains("host_error(") || before.contains("record_host_error()"),
            "`{message}` is returned without recording a host error"
        );
    }
}

/// Relay 990 item 2: the second boot's artifacts fail to build after the
/// first boot passed. One QEMU run, ended with the guest's PASS status: it
/// is a build failure, not a host assertion.
#[test]
fn a_build_failure_after_a_passed_boot_is_a_build_failure() {
    let _turn = LOOP.lock().unwrap_or_else(|e| e.into_inner());
    let runs_before = begin_attempt();
    record_qemu_end(QemuEnd::Code(GUEST_PASS_STATUS));
    let before = attempt_facts("cargo build failed", runs_before);
    assert_eq!(
        classify(before),
        AttemptFailure::HostAssertion,
        "without the record"
    );
    record_build_failure();
    let facts = attempt_facts("cargo build failed", runs_before);
    assert!(facts.build_failed && facts.qemu_runs == 1, "{facts:?}");
    assert_eq!(classify(facts), AttemptFailure::Build);
    assert!(
        !AttemptFailure::Build.retried(true),
        "a build failure is final under the rule"
    );
    // The next attempt does not inherit it.
    let runs_before = begin_attempt();
    record_qemu_end(QemuEnd::Code(GUEST_PASS_STATUS));
    assert_eq!(
        classify(attempt_facts("x", runs_before)),
        AttemptFailure::HostAssertion
    );

    // Both build entry points record it where the failure arises.
    let main = std::fs::read_to_string(super::workspace_root().join("tools/xtask/src/main.rs"))
        .expect("main.rs");
    for inner in [
        "build_test_artifacts_for_scenario_inner(scenario, mode)",
        "build_test_artifacts_for_arthur_memory_off_inner(scenario, mode)",
    ] {
        let at = main.find(inner).unwrap_or_else(|| panic!("{inner}"));
        assert!(
            main[at..at + 160].contains(".inspect_err(|_| neo_test_retry::record_build_failure())"),
            "{inner}"
        );
    }
}

/// Relay 990 item 3: the Arthur-memory loop returned the last attempt's
/// error as it was, and still does; the other loops name the one before too.
#[test]
fn the_arthur_memory_loop_keeps_its_bare_last_error() {
    let _turn = LOOP.lock().unwrap_or_else(|e| e.into_inner());
    let script: [Result<(), &str>; 3] = [Err("e1"), Err("e2"), Err("e3")];
    let run_with = |wording: Wording| {
        run_attempts_with(
            "arthur_memory",
            3,
            wording,
            false,
            guest_fail,
            |n| script[n - 1].map_err(str::to_string),
            |_, _| {},
        )
    };
    let bare = Wording {
        bare_last_error: true,
        ..Wording::QEMU
    };
    assert_eq!(run_with(bare), Err("e3".to_string()));
    assert_eq!(take_attempt_record().attempts, 3);
    assert_eq!(
        run_with(Wording::QEMU),
        Err(
            "`arthur_memory` failed after 3 attempts; last error: e3; previous error: e2"
                .to_string()
        )
    );
    let _ = take_attempt_record();
    // The Arthur-memory wrapper asks for it.
    let main = std::fs::read_to_string(super::workspace_root().join("tools/xtask/src/main.rs"))
        .expect("main.rs");
    let wrapper = &main[main
        .find("fn run_arthur_memory_scenario_with_retries(")
        .expect("the wrapper")..];
    assert!(wrapper[..600].contains("bare_last_error: true"));
}
