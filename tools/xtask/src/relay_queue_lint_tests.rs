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
