// SPDX-License-Identifier: MPL-2.0
//! The attempt loop and its classifier
//! (`Plans/NOTE-2026-12-13-neo-test-retry-policy.md`).

use std::cell::{Cell, RefCell};

use super::neo_test_retry::{
    AttemptFacts, AttemptFailure, GUEST_FAIL_STATUS, GUEST_PASS_STATUS, QemuEnd,
    RETRY_ONLY_INFRASTRUCTURE, Wording, classify, one_line, run_attempts_with, serial_frames,
    serial_path, take_attempt_record,
};

/// The record is one static: tests that run the loop take turns.
static LOOP: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn facts(runs: u32, end: Option<QemuEnd>) -> AttemptFacts {
    AttemptFacts {
        qemu_runs: runs,
        last_end: end,
        host_error: false,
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
    // A timeout is a timeout even if the guest had already said FAIL.
    assert_eq!(
        classify(AttemptFacts {
            serial_fail: true,
            ..facts(1, Some(QemuEnd::Timeout))
        }),
        TimeoutAfterBegin
    );
    // The host could not attach: whatever QEMU then did.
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
