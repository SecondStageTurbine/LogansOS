// SPDX-License-Identifier: MPL-2.0
//! `scripts/unbanked-returns.sh` on a scratch repository: a `main`, and
//! reviewer branches under `refs/remotes/origin/` as a fetch would leave them.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::workspace_root;

fn git(dir: &Path, args: &[&str]) -> String {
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
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

struct Repo {
    dir: PathBuf,
}

impl Repo {
    /// `main` holds `Plans/RETURN-banked.md` and `Plans/RETURN-reused.md`.
    fn new(tag: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("unbanked-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Plans")).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        let repo = Repo { dir };
        repo.write("Plans/RETURN-banked.md", "banked");
        repo.write("Plans/RETURN-reused.md", "the first review");
        repo.write("Plans/NOTE.md", "not a RETURN");
        git(&repo.dir, &["add", "-A"]);
        git(&repo.dir, &["commit", "-q", "-m", "main"]);
        git(
            &repo.dir,
            &["update-ref", "refs/remotes/origin/main", "HEAD"],
        );
        repo
    }

    fn write(&self, path: &str, text: &str) {
        let full = self.dir.join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }

    /// A remote-tracking branch off `main` that adds or rewrites `files`.
    fn branch(&self, name: &str, files: &[(&str, &str)]) {
        git(&self.dir, &["checkout", "-q", "-B", "work", "main"]);
        for (path, text) in files {
            self.write(path, text);
        }
        git(&self.dir, &["add", "-A"]);
        git(&self.dir, &["commit", "-q", "--allow-empty", "-m", name]);
        git(
            &self.dir,
            &["update-ref", &format!("refs/remotes/origin/{name}"), "HEAD"],
        );
        git(&self.dir, &["checkout", "-q", "main"]);
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let out = Command::new("bash")
            .arg(workspace_root().join("scripts/unbanked-returns.sh"))
            .args(args)
            .current_dir(&self.dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", &self.dir)
            .output()
            .expect("run unbanked-returns");
        (
            out.status.code().expect("exit code"),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }
}

fn scratch(tag: &str) -> Repo {
    let r = Repo::new(tag);
    r.branch("codex/a-chad", &[("Plans/RETURN-a.md", "a")]);
    r.branch(
        "deepseek/b-dexter",
        &[("Plans/RETURN-b1.md", "b1"), ("Plans/RETURN-b2.md", "b2")],
    );
    r.branch("prometheus/c", &[("Plans/RETURN-c.md", "c")]);
    // Not RETURN files, or not where RETURNs live.
    r.branch(
        "codex/other-files",
        &[
            ("Plans/NOTE-x.md", "x"),
            ("Plans/RETURN-x.txt", "x"),
            ("Plans/sub/RETURN-x.md", "x"),
            ("docs/RETURN-x.md", "x"),
        ],
    );
    // Only what main already has.
    r.branch("codex/nothing-new", &[]);
    // The path is on main; the content is not (a reused file name).
    r.branch(
        "codex/reused-janus",
        &[("Plans/RETURN-reused.md", "the second review")],
    );
    // Prefixes that are not scanned by default.
    r.branch("claude/seat", &[("Plans/RETURN-seat.md", "s")]);
    r.branch("dexter/d", &[("Plans/RETURN-d.md", "d")]);
    r
}

#[cfg(unix)]
#[test]
fn it_lists_returns_that_are_not_on_main() {
    let r = scratch("list");
    let (code, out, err) = r.run(&[]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(
        out,
        "origin/codex/a-chad Plans/RETURN-a.md\n\
         origin/deepseek/b-dexter Plans/RETURN-b1.md\n\
         origin/deepseek/b-dexter Plans/RETURN-b2.md\n\
         origin/prometheus/c Plans/RETURN-c.md\n",
        "{err}"
    );

    // --changed adds the reused file name.
    let (code, out, _) = r.run(&["--changed"]);
    assert_eq!(code, 1);
    assert!(
        out.contains("origin/codex/reused-janus Plans/RETURN-reused.md changed\n"),
        "{out}"
    );
    assert_eq!(out.lines().count(), 5, "{out}");

    // --prefix replaces the default three.
    let (code, out, _) = r.run(&["--prefix", "origin/dexter/", "--prefix", "origin/claude/"]);
    assert_eq!(code, 1);
    assert_eq!(
        out,
        "origin/claude/seat Plans/RETURN-seat.md\norigin/dexter/d Plans/RETURN-d.md\n"
    );

    // Banking them (the files reach main) empties the list: exit 0, no output.
    for (path, text) in [
        ("Plans/RETURN-a.md", "a"),
        ("Plans/RETURN-b1.md", "b1"),
        ("Plans/RETURN-b2.md", "b2 with the PM's note added"),
        ("Plans/RETURN-c.md", "c"),
    ] {
        r.write(path, text);
    }
    git(&r.dir, &["add", "-A"]);
    git(&r.dir, &["commit", "-q", "-m", "bank"]);
    git(&r.dir, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let (code, out, err) = r.run(&[]);
    assert_eq!((code, out.as_str(), err.as_str()), (0, "", ""));
    let _ = fs::remove_dir_all(&r.dir);
}

#[cfg(unix)]
#[test]
fn the_ignore_file_drops_known_exceptions() {
    let r = scratch("ignore");
    let ignore = r.dir.join("ignore.txt");
    fs::write(
        &ignore,
        "# known exceptions\n\
         \n\
         origin/codex/a-chad Plans/RETURN-a.md   # this file on this branch\n\
         Plans/RETURN-b1.md\n\
         origin/prometheus/* Plans/RETURN-*\n\
         origin/codex/a-chad Plans/RETURN-b2.md  # another branch's file: no effect\n",
    )
    .unwrap();
    let (code, out, err) = r.run(&["--ignore", ignore.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(out, "origin/deepseek/b-dexter Plans/RETURN-b2.md\n");

    // The default ignore file is scripts/unbanked-returns.ignore, if present.
    r.write("scripts/unbanked-returns.ignore", "Plans/RETURN-*\n");
    let (code, out, err) = r.run(&[]);
    assert_eq!((code, out.as_str()), (0, ""), "{err}");
    let _ = fs::remove_dir_all(&r.dir);
}

/// It changes nothing, uses no network, and a bad argument, ref or ignore
/// file is an error (2), never an empty list.
#[cfg(unix)]
#[test]
fn it_is_read_only_and_refuses_what_it_cannot_read() {
    let r = scratch("usage");
    let refs_before = git(&r.dir, &["for-each-ref"]);
    let (code, _, _) = r.run(&["--changed"]);
    assert_eq!(code, 1);
    assert_eq!(git(&r.dir, &["for-each-ref"]), refs_before);
    assert_eq!(git(&r.dir, &["status", "--porcelain"]), "");
    let bad = r.dir.join("bad-ignore.txt");
    fs::write(&bad, "one two three\n").unwrap();
    for args in [
        &["--bogus"][..],
        &["--main"],
        &["--main", "origin/no-such"],
        &["--ignore", "no-such-file"],
        &["--ignore", bad.to_str().unwrap()],
    ] {
        let (code, out, err) = r.run(args);
        assert_eq!((code, out.as_str()), (2, ""), "{args:?}: {err}");
    }
    let script = fs::read_to_string(workspace_root().join("scripts/unbanked-returns.sh")).unwrap();
    for word in ["git fetch", "git push", "curl", "gh "] {
        let used = script
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .any(|l| l.contains(word));
        assert!(!used, "the script must not use `{word}`");
    }
    let _ = fs::remove_dir_all(&r.dir);
}
