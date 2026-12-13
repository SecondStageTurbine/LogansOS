// SPDX-License-Identifier: MPL-2.0
//! `scripts/relay-queue-lint.sh` on a throwaway git repository: a queue with
//! one line per kind of finding, and the lines that must not be reported.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::workspace_root;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "seat")
        .env("GIT_AUTHOR_EMAIL", "seat@invalid")
        .env("GIT_COMMITTER_NAME", "seat")
        .env("GIT_COMMITTER_EMAIL", "seat@invalid")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", dir)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repository whose HEAD holds `queue` as `Plans/RELAY-QUEUE.md` and each
/// of `files` (empty).
fn repo(tag: &str, queue: &str, files: &[&str]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("relay-lint-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("Plans")).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join("Plans/RELAY-QUEUE.md"), queue).unwrap();
    for file in files {
        fs::write(dir.join(file), "").unwrap();
    }
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "queue"]);
    dir
}

/// Runs the lint in `dir` against HEAD: (exit code, stdout, stderr).
fn lint(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new("bash")
        .arg(workspace_root().join("scripts/relay-queue-lint.sh"))
        .args(["--ref", "HEAD"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", dir)
        .output()
        .expect("run relay-queue-lint");
    (
        out.status.code().expect("exit code"),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

const D: &str = "Plans/DISPATCH-a.md";

#[cfg(unix)]
#[test]
fn a_clean_queue_has_no_findings() {
    let queue = format!(
        "# Relay queue\n\n`RELAY <id> | <coder folder> | <model> | <effort> | <dispatch path on main> | <section>`\n\n\
         RELAY 1 | chad | GPT | high | {D} | Section 1\n\
         RELAY 2 | janus | GPT | high | {D} | Section 2; RETURN `Plans/RETURN-2.md` on `codex/x` **RETURNED 2026-12-06:** PASS\n\
         RELAY 3 | janus | GPT | high | {D} | re-check of relay 2 (`Plans/RETURN-2.md`); RETURN `Plans/RETURN-3.md`\n\
         RELAY 4 | dexter | DeepSeek | high | {D} | **RETURNED 2026-12-06**: PASS, all four.\n\
         RELAY 7 | chad | GPT | high | {D} | check the lint reports a RETURNED note with no file; RETURN `Plans/RETURN-7.md`\n\
         RELAY 8 | chad | GPT | high | {D} | Section 8; RETURN `Plans/RETURN-2.md` **RETURNED:** PASS\n\
         RELAY 9 | chad | GPT | high | {D} | Section 9; RETURN `Plans/RETURN-2.md` **RETURNED 2026-12-03**: PASS\n\
         RELAY 704 | chad | GPT | high | {D} | relay 804, the text of its line: (2) a RETURNED note is now `**RETURNED` or `RETURNED <yyyy-mm-dd>`, not the bare word; RETURN `Plans/RETURN-704.md` on `codex/x`\n\
         NOTE 5 | prometheus | local | **RETURNED 2026-12-05:** banked | {D} | research\n\
         WITHDRAWN 2026-12-04 (never ran) RELAY 6 | prometheus | Qwen | - | {D} | Section 6\n\
         NOTE 6 | prometheus | local | {D} | a note about relay 6 is not a second relay 6\n\
         NOTE 6 | prometheus | local | {D} | nor is another\n\
         - not a relay line: RELAY 1 | x | y | z | Plans/NOPE.md | w\n"
    );
    let dir = repo("clean", &queue, &[D, "Plans/RETURN-2.md"]);
    let (code, out, err) = lint(&dir, &[]);
    assert_eq!((code, out.as_str()), (0, ""), "{err}");
    assert!(err.contains("no findings"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn each_finding_names_its_relay_and_reason() {
    let queue = format!(
        "RELAY 10 | chad | GPT | high | Plans/DISPATCH-gone.md | Section 10\n\
         RELAY 11 | chad | GPT | high | {D} | Section 11; RETURN `Plans/RETURN-11.md`\n\
         RELAY 12 | chad | GPT | high | {D} | Section 12\n\
         RELAY 12 | janus | GPT | high | {D} | Section 12 again\n\
         RELAY 13 | chad | GPT | high | {D} | Section 13; RETURN `Plans/RETURN-13.md` **RETURNED 2026-12-06:** PASS\n\
         RELAY 14 | chad | GPT | high | the task is this line | Section 14\n\
         RELAY 15 | chad | GPT | high | {D} | Section 15\n\
         WITHDRAWN 2026-12-04 (never ran) RELAY 16 | chad | GPT | high | {D} | Section 16\n\
         RELAY 16 | janus | GPT | high | {D} | Section 16, sent again under the same number\n"
    );
    let dir = repo("findings", &queue, &[D, "Plans/RETURN-11.md"]);
    let (code, out, err) = lint(&dir, &[]);
    assert_eq!(code, 1, "{out}{err}");
    let want = "relay 10: dispatch path is not on main: Plans/DISPATCH-gone.md\n\
                relay 11: RETURN file is on main but the line has no RETURNED note: Plans/RETURN-11.md\n\
                relay 12: the number is on 2 lines\n\
                relay 13: RETURNED note, but its RETURN file is not on main: Plans/RETURN-13.md\n\
                relay 14: no dispatch path on its line\n\
                relay 16: the number is on 2 lines\n";
    assert_eq!(out, want, "{err}");
    assert!(err.contains("6 finding(s)"), "{err}");

    // --from leaves older relays out, except a duplicated number.
    let (code, out, _) = lint(&dir, &["--from", "13"]);
    assert_eq!(code, 1);
    assert_eq!(
        out,
        "relay 12: the number is on 2 lines\n\
         relay 13: RETURNED note, but its RETURN file is not on main: Plans/RETURN-13.md\n\
         relay 14: no dispatch path on its line\n\
         relay 16: the number is on 2 lines\n"
    );
    let (code, out, _) = lint(&dir, &["--from", "15"]);
    assert_eq!(
        (code, out.as_str()),
        (
            1,
            "relay 12: the number is on 2 lines\nrelay 16: the number is on 2 lines\n"
        )
    );

    // --queue reads another file as the queue; files are still HEAD's.
    let other = dir.join("other-queue.md");
    fs::write(
        &other,
        format!("RELAY 20 | chad | GPT | high | {D} | Section 20\n"),
    )
    .unwrap();
    let (code, out, err) = lint(&dir, &["--queue", other.to_str().unwrap()]);
    assert_eq!((code, out.as_str()), (0, ""), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

/// From relay 786 on, a relay's dispatch file is the standing file or one
/// that mentions the relay's number as a whole number. Older relays are not
/// checked, and a dispatch file that is not on main is reported once, as that.
#[cfg(unix)]
#[test]
fn a_recent_relay_points_at_the_standing_file_or_its_own_dispatch() {
    const STANDING: &str = "Plans/DISPATCH-standing-review-relay.md";
    let queue = format!(
        "RELAY 785 | chad | GPT | high | {D} | an older relay on an unrelated file\n\
         RELAY 786 | chad | GPT | high | {STANDING} | the task is this line\n\
         RELAY 787 | chad | GPT | high | Plans/DISPATCH-own.md | Section 787\n\
         RELAY 788 | chad | GPT | high | {D} | points at an unrelated file\n\
         RELAY 789 | chad | GPT | high | Plans/DISPATCH-own.md | only inside a longer number\n\
         RELAY 790 | chad | GPT | high | Plans/DISPATCH-gone.md | not on main\n\
         NOTE 791 | prometheus | local | {D} | a note is a relay line too\n"
    );
    let dir = repo("standing", &queue, &[D, STANDING]);
    fs::write(
        dir.join("Plans/DISPATCH-own.md"),
        "## Relay 787\n\nrun 17890, 2026-12-07, commit a7890b\n",
    )
    .unwrap();
    fs::write(dir.join(D), "## Relay 12\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "dispatches"]);
    let (code, out, err) = lint(&dir, &[]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(
        out,
        format!(
            "relay 788: dispatch file is not the standing file and does not mention relay 788: {D}\n\
             relay 789: dispatch file is not the standing file and does not mention relay 789: Plans/DISPATCH-own.md\n\
             relay 790: dispatch path is not on main: Plans/DISPATCH-gone.md\n\
             relay 791: dispatch file is not the standing file and does not mention relay 791: {D}\n"
        ),
        "{err}"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// It changes nothing, and a bad ref, a missing queue or a bad argument is a
/// usage error (2), never "no findings".
#[cfg(unix)]
#[test]
fn it_is_read_only_and_refuses_what_it_cannot_read() {
    let dir = repo(
        "usage",
        &format!("RELAY 1 | chad | GPT | high | {D} | s\n"),
        &[D],
    );
    let status = |dir: &Path| {
        let out = Command::new("git")
            .args(["status", "--porcelain", "--untracked-files=all"])
            .current_dir(dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let (code, _, _) = lint(&dir, &[]);
    assert_eq!(code, 0);
    assert_eq!(status(&dir), "");
    for args in [
        &["--ref", "no-such-ref"][..],
        &["--from", "abc"],
        &["--queue", "no-such-file"],
        &["--bogus"],
    ] {
        let (code, out, err) = lint(&dir, args);
        assert_eq!((code, out.as_str()), (2, ""), "{args:?}: {err}");
    }
    git(&dir, &["rm", "-q", "Plans/RELAY-QUEUE.md"]);
    git(&dir, &["commit", "-q", "-m", "no queue"]);
    let (code, _, err) = lint(&dir, &[]);
    assert_eq!(code, 2, "{err}");
    let script = fs::read_to_string(workspace_root().join("scripts/relay-queue-lint.sh")).unwrap();
    for word in ["fetch ", "curl", "gh ", "push"] {
        let used = script
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .any(|l| l.contains(word));
        assert!(!used, "the lint must not use `{word}`");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// Commits everything in `dir` with the committer date `epoch` (seconds).
fn commit_at(dir: &Path, epoch: u64) {
    git(dir, &["add", "-A"]);
    let date = format!("@{epoch} +0000");
    let out = Command::new("git")
        .args(["commit", "-q", "-m", "queue"])
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "seat")
        .env("GIT_AUTHOR_EMAIL", "seat@invalid")
        .env("GIT_COMMITTER_NAME", "seat")
        .env("GIT_COMMITTER_EMAIL", "seat@invalid")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", dir)
        .output()
        .expect("git commit");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Check 6: a RELAY line that has been queued for more than `--stale-hours`
/// with no RETURNED and no WITHDRAWN note is overdue (relays 800, 801, 803,
/// 806 and 812 never returned and nothing said so). The age is the age of
/// the commit that last changed the line. NOTE lines, returned relays and
/// withdrawn relays are never overdue.
#[cfg(unix)]
#[test]
fn an_open_relay_queued_long_ago_is_overdue() {
    const T0: u64 = 1_800_000_000;
    const HOUR: u64 = 3600;
    let first = format!(
        "RELAY 1 | chad | GPT | high | {D} | still open\n\
         RELAY 2 | janus | GPT | high | {D} | done **RETURNED 2026-12-06:** PASS\n\
         RELAY 3 | dexter | DeepSeek | high | {D} | **WITHDRAWN 2026-12-13:** never returned; re-queued as 5\n\
         WITHDRAWN 2026-12-04 (never ran) RELAY 4 | prometheus | Qwen | - | {D} | Section 4\n\
         NOTE 6 | prometheus | local | {D} | by hand, not the runner's\n"
    );
    let dir = std::env::temp_dir().join(format!("relay-lint-overdue-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("Plans")).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join(D), "").unwrap();
    fs::write(dir.join("Plans/RELAY-QUEUE.md"), &first).unwrap();
    commit_at(&dir, T0);
    // Relay 5 is queued twenty hours later; the earlier lines are untouched.
    fs::write(
        dir.join("Plans/RELAY-QUEUE.md"),
        format!("{first}RELAY 5 | atlas | GPT | high | {D} | queued later\n"),
    )
    .unwrap();
    commit_at(&dir, T0 + 20 * HOUR);
    let at = |hours: u64| (T0 + hours * HOUR).to_string();
    // Off unless asked: the lint does not go red because time passed.
    let (code, out, err) = lint(&dir, &["--now", &at(400)]);
    assert_eq!((code, out.as_str()), (0, ""), "{err}");
    // The rest of this test asks, at the twelve hours `--overdue` uses.
    let run = |args: &[&str]| {
        let mut all = vec!["--stale-hours", "12"];
        all.extend_from_slice(args);
        lint(&dir, &all)
    };
    let (_, out, _) = lint(&dir, &["--now", &at(21), "--overdue"]);
    assert_eq!(out.lines().count(), 1, "{out}");

    // 21 hours after the first commit: relay 1 is 21 hours old, relay 5 one.
    let (code, out, err) = run(&["--now", &at(21)]);
    assert_eq!(code, 1, "{err}");
    let short = {
        let out = Command::new("git")
            .args(["rev-list", "--max-parents=0", "HEAD"])
            .current_dir(&dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)[..9].to_string()
    };
    assert_eq!(
        out,
        format!(
            "relay 1: overdue, queued 21 hours ago (chad, GPT, commit {short}) with no RETURNED or WITHDRAWN note\n"
        ),
        "{err}"
    );
    // Exactly at the limit is not over it; one hour more is.
    let (code, out, _) = run(&["--now", &at(12)]);
    assert_eq!((code, out.as_str()), (0, ""));
    let (code, _, _) = run(&["--now", &at(13)]);
    assert_eq!(code, 1);
    // 40 hours on, both open relays are overdue, in queue order.
    let (_, out, _) = run(&["--now", &at(40)]);
    assert_eq!(out.lines().count(), 2, "{out}");
    assert!(
        out.contains("relay 5: overdue, queued 20 hours ago (atlas,"),
        "{out}"
    );
    // The limit is --stale-hours; 0 turns the check off; --from applies.
    let (code, out, _) = run(&["--now", &at(40), "--stale-hours", "30"]);
    assert_eq!(code, 1);
    assert_eq!(out.lines().count(), 1, "{out}");
    let (code, out, _) = run(&["--now", &at(40), "--stale-hours", "0"]);
    assert_eq!((code, out.as_str()), (0, ""));
    let (_, out, _) = run(&["--now", &at(40), "--from", "5"]);
    assert_eq!(out.lines().count(), 1, "{out}");
    // A queue given as a file has no history: the check is not made.
    let queue = dir.join("Plans/RELAY-QUEUE.md");
    // The lint says the check was not made (Atlas, relay 836, item 3), and
    // `--overdue`, which asks for nothing else, refuses.
    let (code, out, err) = run(&["--now", &at(40), "--queue", queue.to_str().unwrap()]);
    assert_eq!((code, out.as_str()), (0, ""));
    assert!(
        err.contains("check 6 (overdue relays) was NOT made: --queue gives a file"),
        "{err}"
    );
    let (code, out, err) = lint(
        &dir,
        &[
            "--now",
            &at(40),
            "--overdue",
            "--queue",
            queue.to_str().unwrap(),
        ],
    );
    assert_eq!((code, out.as_str()), (2, ""), "{err}");
    assert!(err.contains("was NOT made"), "{err}");
    // Without check 6 asked for, --queue says nothing about it.
    let (_, _, err) = lint(&dir, &["--queue", queue.to_str().unwrap()]);
    assert!(!err.contains("check 6"), "{err}");
    // Atlas, relay 836, item 1: the age is compared in seconds. Twelve hours
    // and one second is more than twelve hours; twelve hours exactly is not.
    let seconds = |s: u64| (T0 + s).to_string();
    let (code, out, _) = run(&["--now", &seconds(12 * HOUR + 1)]);
    assert_eq!(code, 1);
    assert!(
        out.starts_with("relay 1: overdue, queued 12 hours ago"),
        "{out}"
    );
    let (code, out, _) = run(&["--now", &seconds(12 * HOUR)]);
    assert_eq!((code, out.as_str()), (0, ""));
    for args in [
        &["--stale-hours", "x"][..],
        &["--now", "soon"],
        &["--stale-hours"],
    ] {
        let (code, out, _) = run(args);
        assert_eq!((code, out.as_str()), (2, ""), "{args:?}");
    }

    // scripts/overdue-relays.sh prints the same lines under a heading, and
    // nothing at all when no relay is overdue.
    let overdue = |now: &str| {
        let out = Command::new("bash")
            .arg(workspace_root().join("scripts/overdue-relays.sh"))
            .args(["--ref", "HEAD", "--now", now])
            .current_dir(&dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", &dir)
            .output()
            .expect("run overdue-relays");
        (
            out.status.code().unwrap(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    };
    let (code, out) = overdue(&at(40));
    assert_eq!(code, 1);
    assert!(
        out.starts_with("overdue relays:\nrelay 1: overdue, queued 40 hours ago"),
        "{out}"
    );
    assert_eq!(out.lines().count(), 3, "{out}");
    assert_eq!(overdue(&at(2)), (0, String::new()));
    // Another finding (a dispatch path that is not on main) is not its business.
    fs::write(
        dir.join("Plans/RELAY-QUEUE.md"),
        "RELAY 9 | chad | GPT | high | Plans/DISPATCH-gone.md | open, and a bad path\n",
    )
    .unwrap();
    commit_at(&dir, T0 + 50 * HOUR);
    assert_eq!(overdue(&at(51)), (0, String::new()));
    let (code, out) = overdue(&at(70));
    assert_eq!(code, 1);
    assert_eq!(out.lines().count(), 2, "{out}");
    let _ = fs::remove_dir_all(&dir);
}

/// `scripts/overdue-relays.sh` adds what the runner's status branch says:
/// the relay's marker, and whether that engine's runner has been heard from
/// in the last two hours. If it has not, the line says "runner status
/// unknown"; no marker is never read as "not given up".
#[cfg(unix)]
#[test]
fn overdue_relays_says_what_the_runner_reported() {
    const T0: u64 = 1_800_000_000;
    const HOUR: u64 = 3600;
    let dir = std::env::temp_dir().join(format!("relay-lint-status-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("Plans")).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    fs::write(dir.join(D), "").unwrap();
    fs::write(
        dir.join("Plans/RELAY-QUEUE.md"),
        format!(
            "RELAY 1 | chad | GPT-6.1-Sol | high | {D} | given up on\n\
             RELAY 2 | janus | GPT-6-Luna | high | {D} | no marker, runner alive\n\
             RELAY 3 | dexter | DeepSeek | high | {D} | given up on, runner silent since\n\
             RELAY 4 | depak | DeepSeek | high | {D} | no marker, runner silent\n\
             RELAY 5 | prometheus | Qwen | - | {D} | that engine's runner never reported\n"
        ),
    )
    .unwrap();
    commit_at(&dir, T0);
    let stamp = |epoch: u64| {
        let out = Command::new("date")
            .args(["-u", "-d", &format!("@{epoch}"), "+%Y-%m-%dT%H:%MZ"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let overdue = |args: &[&str]| {
        let out = Command::new("bash")
            .arg(workspace_root().join("scripts/overdue-relays.sh"))
            .args(["--ref", "main", "--now", &(T0 + 40 * HOUR).to_string()])
            .args(args)
            .current_dir(&dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", &dir)
            .output()
            .expect("run overdue-relays");
        (
            out.status.code().unwrap(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    };

    // No status branch here: every line says so.
    let (code, out) = overdue(&["--status-ref", "status"]);
    assert_eq!(code, 1);
    assert_eq!(out.lines().count(), 6, "{out}");
    assert!(
        out.lines()
            .skip(1)
            .all(|l| l.ends_with("; runner status unknown (no status here: fetch it)")),
        "{out}"
    );

    // The runner's branch: markers for 1 and 3; the codex runner was heard
    // from an hour ago, the deepseek runner 30 hours ago, qwen's never.
    git(&dir, &["checkout", "-q", "--orphan", "status"]);
    git(&dir, &["rm", "-rfq", "."]);
    fs::create_dir_all(dir.join("relays")).unwrap();
    fs::create_dir_all(dir.join("runners")).unwrap();
    let when = stamp(T0 + 9 * HOUR);
    fs::write(
        dir.join("relays/1"),
        format!("1\tgave-up\t3\texit-nonzero\t{when}\n"),
    )
    .unwrap();
    fs::write(
        dir.join("relays/3"),
        format!("3\tgave-up\t0\tinterrupted\t{when}\n"),
    )
    .unwrap();
    // A file that is not a marker of the fixed shape is not repeated.
    fs::write(
        dir.join("relays/2"),
        "2\tgave-up\t3\t/home/someone/secret\tsoon\n",
    )
    .unwrap();
    fs::write(
        dir.join("runners/codex"),
        format!("{}\n", stamp(T0 + 39 * HOUR)),
    )
    .unwrap();
    fs::write(
        dir.join("runners/deepseek"),
        format!("{}\n", stamp(T0 + 10 * HOUR)),
    )
    .unwrap();
    commit_at(&dir, T0 + 39 * HOUR);
    git(&dir, &["checkout", "-q", "main"]);

    let (code, out) = overdue(&["--status-ref", "status"]);
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "overdue relays:");
    assert!(
        lines[1].ends_with(&format!(
            "; runner: gave-up, exit-nonzero, after 3 tries ({when})"
        )),
        "{}",
        lines[1]
    );
    assert!(lines[2].ends_with("; runner: no marker"), "{}", lines[2]);
    assert!(
        lines[3].ends_with(&format!(
            "; runner: gave-up, interrupted, after 0 tries ({when}); runner status unknown (the deepseek runner was last heard from 30 hours ago)"
        )),
        "{}",
        lines[3]
    );
    assert!(
        lines[4].ends_with(
            "; runner: no marker; runner status unknown (the deepseek runner was last heard from 30 hours ago)"
        ),
        "{}",
        lines[4]
    );
    assert!(
        lines[5].ends_with(
            "; runner: no marker; runner status unknown (the qwen runner has never been heard from)"
        ),
        "{}",
        lines[5]
    );
    assert!(!out.contains("secret"), "{out}");
    // It reads refs that are already here, and nothing else.
    let script = fs::read_to_string(workspace_root().join("scripts/overdue-relays.sh")).unwrap();
    for word in ["git fetch", "git push", "curl", "gh "] {
        let used = script
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .any(|l| l.contains(word));
        assert!(!used, "overdue-relays must not use `{word}`");
    }
    let _ = fs::remove_dir_all(&dir);
}
