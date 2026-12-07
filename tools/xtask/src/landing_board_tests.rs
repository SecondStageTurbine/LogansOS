// SPDX-License-Identifier: MPL-2.0
//! `scripts/landing-board.sh` on canned input: a `gh` on PATH that answers
//! its three REST calls from files, and a queue file. `gh` returns what each
//! call's `--jq` filter would.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use super::workspace_root;

const A: &str = "aaaaaaa111111111111111111111111111111111";
const B: &str = "bbbbbbb222222222222222222222222222222222";
const C: &str = "ccccccc333333333333333333333333333333333";
const D: &str = "ddddddd444444444444444444444444444444444";
const E: &str = "eeeeeee555555555555555555555555555555555";

struct Board {
    dir: PathBuf,
}

impl Board {
    fn new(tag: &str) -> Board {
        let dir = std::env::temp_dir().join(format!("landing-board-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::create_dir_all(dir.join("gh")).unwrap();
        let gh = dir.join("bin/gh");
        fs::write(
            &gh,
            r#"#!/usr/bin/env bash
set -eu
echo "$*" >>"$FIXTURES/calls"
[[ "$1" == api ]] || { echo "fake gh: only `gh api` is allowed: $*" >&2; exit 1; }
url="$2"
case "$url" in
  graphql*) echo "fake gh: GraphQL" >&2; exit 1 ;;
  repos/o/r/pulls\?state=open\&per_page=100\&page=*) f="pulls-${url##*page=}" ;;
  repos/o/r/actions/runs\?head_sha=*) s="${url#*head_sha=}"; f="runs-${s%%&*}" ;;
  repos/o/r/actions/runs/*/jobs\?filter=latest\&per_page=100) s="${url#*/actions/runs/}"; f="jobs-${s%%/*}" ;;
  *) echo "fake gh: $url" >&2; exit 1 ;;
esac
[[ -e "$FIXTURES/$f" ]] || exit 0
[[ ! -e "$FIXTURES/$f.fail" ]] || exit 1
cat "$FIXTURES/$f"
"#,
        )
        .unwrap();
        Command::new("chmod").arg("+x").arg(&gh).status().unwrap();
        Board { dir }
    }

    fn file(&self, name: &str, text: &str) {
        fs::write(self.dir.join("gh").join(name), text).unwrap();
    }

    /// A CI run's passed jobs: the host jobs plus `shards` of the eight
    /// shards, or the smoke job when `shards` is `None`.
    fn jobs(&self, run: u32, shards: Option<u32>) {
        let mut jobs = String::from("Host Tests, Format & Lint\nBuild Checks\n");
        match shards {
            None => jobs.push_str("QEMU smoke (quick tier)\n"),
            Some(n) => {
                for i in 1..=n {
                    jobs.push_str(&format!("QEMU Integration Tests (shard {i}/8)\n"));
                }
            }
        }
        self.file(&format!("jobs-{run}"), &jobs);
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let queue = self.dir.join("queue.md");
        let path = format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let out = Command::new("bash")
            .arg(workspace_root().join("scripts/landing-board.sh"))
            .args(["--queue", queue.to_str().unwrap()])
            .args(args)
            .current_dir(&self.dir)
            .env("PATH", path)
            .env("FIXTURES", self.dir.join("gh"))
            .env("REPO", "o/r")
            .output()
            .expect("run landing-board");
        (
            out.status.code().expect("exit code"),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    fn queue(&self, text: &str) {
        fs::write(self.dir.join("queue.md"), text).unwrap();
    }
}

/// The queue's relays 9 and 10 are Atlas's relay 793 item 3: a hex string
/// that is part of a branch name or a path, or is the PR's branch name, names
/// no commit, even when the head SHA starts with it.
fn canned(tag: &str) -> Board {
    let b = Board::new(tag);
    // Listed out of order: the board sorts by number.
    b.file(
        "pulls-1",
        &format!(
            "30\t{C}\tseat/c\n10\t{A}\tseat/a\n20\t{B}\tseat/b\n40\t{D}\tseat/d\n50\t{E}\teeeeeee\n"
        ),
    );
    // #10: an older green full tier and a newer quick run. Green wins.
    b.file(
        &format!("runs-{A}"),
        "102\tcompleted\tsuccess\n101\tcompleted\tsuccess\n",
    );
    b.jobs(102, None);
    b.jobs(101, Some(8));
    // #20: seven of eight shards is not a full tier; a newer run is going.
    b.file(
        &format!("runs-{B}"),
        "202\tin_progress\tnone\n201\tcompleted\tsuccess\n",
    );
    b.jobs(201, Some(7));
    // #30: only the quick tier.
    b.file(&format!("runs-{C}"), "301\tcompleted\tsuccess\n");
    b.jobs(301, None);
    // #40: the newest run failed; an older quick run does not hide that.
    b.file(
        &format!("runs-{D}"),
        "402\tcompleted\tfailure\n401\tcompleted\tsuccess\n",
    );
    b.jobs(401, None);
    // #50: no CI run at all.
    b.queue(&format!(
        "# Relay queue\n\n\
         RELAY 1 | chad | GPT | high | Plans/D.md | `seat/a` range `0123abc..aaaaaaa1111` **RETURNED 2026-12-06:** PASS\n\
         RELAY 2 | janus | GPT | high | Plans/D.md | `seat/a` at `aaaaaaa` (re-check of 1)\n\
         RELAY 3 | chad | GPT | high | Plans/D.md | `seat/a` old head `aaaaaaa9999` **RETURNED:** PASS\n\
         RELAY 4 | chad | GPT | high | Plans/D.md | `{B}` RETURNED 2026-12-07**: FAIL on one\n\
         RELAY 5 | chad | GPT | high | Plans/D.md | text that says RETURNED, head `ccccccc3`\n\
         RELAY 6 | chad | GPT | high | Plans/D.md | too short `dddddd`, inside a word xddddddd444, run 4444444\n\
         NOTE 7 | prometheus | local | **RETURNED 2026-12-05:** banked | Plans/D.md | `bbbbbbb2222`\n\
         RELAY 8 | chad | GPT | high | Plans/D.md | `aaaaaaa1` and again `aaaaaaa11` **RETURNED:** PASS\n\
         RELAY 9 | chad | GPT | high | Plans/D.md | branch `seat/ddddddd444` and `fix-ddddddd444-x`, file `ddddddd444.md`, `ddddddd444_old`\n\
         RELAY 10 | chad | GPT | high | Plans/D.md | branch `eeeeeee` named alone, and `seat/eeeeeee5`\n\
         RELAY 11 | chad | GPT | high | Plans/D.md | range `0123abc...ddddddd4444`. **RETURNED:** PASS\n\
         RELAY 12 | chad | GPT | high | Plans/D.md | ends a sentence at ccccccc333. Then tip `ddddddd44`, and a bare ccccccc3333 in text, and `see ccccccc3333`\n\
         not a relay line: `eeeeeee5555` **RETURNED:**\n"
    ));
    b
}

#[cfg(unix)]
#[test]
fn the_board_shows_each_open_pr() {
    let b = canned("board");
    let (code, out, err) = b.run(&[]);
    assert_eq!(code, 0, "{err}");
    let want = "#10\taaaaaaa11\tgreen 101\treturned: 1,8\topen: 2\tseat/a\n\
                #20\tbbbbbbb22\trunning 202\treturned: 4,7\topen: -\tseat/b\n\
                #30\tccccccc33\tquick 301\treturned: -\topen: 5,12\tseat/c\n\
                #40\tddddddd44\tred 402\treturned: 11\topen: 12\tseat/d\n\
                #50\teeeeeee55\tnone\treturned: -\topen: -\teeeeeee\n";
    assert_eq!(out, want, "{err}");

    // --pr limits the board; a PR that is not open is an error, not a blank.
    let (code, out, _) = b.run(&["--pr", "30", "--pr", "10"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "#10\taaaaaaa11\tgreen 101\treturned: 1,8\topen: 2\tseat/a\n\
         #30\tccccccc33\tquick 301\treturned: -\topen: 5,12\tseat/c\n"
    );
    let (code, out, err) = b.run(&["--pr", "99"]);
    assert_eq!((code, out.as_str()), (2, ""), "{err}");
    assert!(err.contains("#99 is not an open PR"), "{err}");

    // REST only: every call was `gh api repos/...`, and none wrote anything.
    let calls = fs::read_to_string(b.dir.join("gh/calls")).unwrap();
    for call in calls.lines() {
        assert!(call.starts_with("api repos/o/r/"), "{call}");
        assert!(
            !call.contains("-X") && !call.contains("--method") && !call.contains(" -f"),
            "{call}"
        );
    }
    let _ = fs::remove_dir_all(&b.dir);
}

/// More than one page of open PRs is read to the end.
#[cfg(unix)]
#[test]
fn the_board_reads_every_page_of_open_prs() {
    let b = Board::new("pages");
    b.queue("");
    let sha = |n: u32| format!("{n:040x}");
    let page = |from: u32, to: u32| {
        (from..=to)
            .map(|n| format!("{n}\t{}\tseat/{n}\n", sha(n)))
            .collect::<String>()
    };
    b.file("pulls-1", &page(1, 100));
    b.file("pulls-2", &page(101, 103));
    let (code, out, err) = b.run(&[]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.lines().count(), 103, "{err}");
    assert!(
        out.ends_with("#103\t000000000\tnone\treturned: -\topen: -\tseat/103\n"),
        "{out}"
    );
    let _ = fs::remove_dir_all(&b.dir);
}

/// What it can't read is an error (2), never a board with holes in it.
#[cfg(unix)]
#[test]
fn the_board_refuses_what_it_cannot_read() {
    let b = canned("errors");
    for args in [
        &["--bogus"][..],
        &["--pr"],
        &["--pr", "x"],
        &["--queue", "no-such-file"],
    ] {
        let (code, out, err) = b.run(args);
        assert_eq!((code, out.as_str()), (2, ""), "{args:?}: {err}");
    }
    b.file("jobs-101.fail", "");
    let (code, out, err) = b.run(&["--pr", "10"]);
    assert_eq!((code, out.as_str()), (2, ""), "{err}");
    fs::remove_file(b.dir.join("gh/jobs-101.fail")).unwrap();
    b.file(&format!("runs-{B}.fail"), "");
    let (code, out, err) = b.run(&["--pr", "20"]);
    assert_eq!((code, out.as_str()), (2, ""), "{err}");
    // A failure part way down prints none of the board, not the first half.
    let (code, out, err) = b.run(&[]);
    assert_eq!((code, out.as_str()), (2, ""), "{err}");
    fs::remove_file(b.dir.join(format!("gh/runs-{B}.fail"))).unwrap();
    b.file("pulls-1.fail", "");
    let (code, out, err) = b.run(&[]);
    assert_eq!((code, out.as_str()), (2, ""), "{err}");
    let _ = fs::remove_dir_all(&b.dir);
}
