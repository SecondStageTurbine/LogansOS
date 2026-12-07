// SPDX-License-Identifier: MPL-2.0
//! `scripts/relay-runner.sh`'s disk clean-up, on a scratch workers folder
//! with stand-ins for `cargo` and `df`. The script is sourced with
//! `RELAY_RUNNER_LIB=1`, which defines its functions and runs no loop.
//!
//! The rule under test: after a relay, the runner reclaims build output and
//! throwaway checkouts only from a tree that holds no work that is not also
//! on a remote, and it never touches another coder's folder or anything
//! outside the workers folder.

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

/// A scratch box: `remote.git`, a `workers` folder with one clone per coder
/// (each with build output in an ignored `target/`), and a `bin` with the
/// stand-ins. `cargo clean` records where it ran and removes `target/`.
struct Scratch {
    root: PathBuf,
}

impl Scratch {
    fn new(tag: &str, coders: &[&str]) -> Scratch {
        let root = std::env::temp_dir().join(format!("relay-runner-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("workers")).unwrap();
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(root.join("tmp")).unwrap();
        let seed = root.join("seed");
        fs::create_dir_all(&seed).unwrap();
        git(&seed, &["init", "-q", "-b", "main"]);
        fs::write(seed.join(".gitignore"), "target/\n").unwrap();
        fs::write(seed.join("file"), "file").unwrap();
        git(&seed, &["add", "-A"]);
        git(&seed, &["commit", "-q", "-m", "seed"]);
        git(&root, &["clone", "-q", "--bare", "seed", "remote.git"]);
        for coder in coders {
            git(
                &root.join("workers"),
                &["clone", "-q", "../remote.git", coder],
            );
            let dir = root.join("workers").join(coder);
            git(&dir, &["config", "user.name", "seat"]);
            git(&dir, &["config", "user.email", "seat@invalid"]);
            fs::create_dir_all(dir.join("target")).unwrap();
            fs::write(dir.join("target/big"), "build output").unwrap();
        }
        let exe = |name: &str, body: &str| {
            let path = root.join("bin").join(name);
            fs::write(&path, body).unwrap();
            Command::new("chmod").arg("+x").arg(&path).status().unwrap();
        };
        exe(
            "cargo",
            "#!/usr/bin/env bash\n[ \"$1\" = clean ] || exit 1\npwd -P >> \"$BOX/cargo-ran\"\nrm -r target\n",
        );
        exe(
            "df",
            "#!/usr/bin/env bash\necho 'Filesystem 1024-blocks Used Available Capacity Mounted on'\n\
             echo \"/dev/x 999999999 1 $(cat \"$BOX/free-kb\") 1% /\"\n",
        );
        let b = Scratch { root };
        b.free_gib(50);
        b
    }

    fn coder(&self, name: &str) -> PathBuf {
        self.root.join("workers").join(name)
    }

    fn free_gib(&self, gib: u64) {
        fs::write(self.root.join("free-kb"), (gib * 1024 * 1024).to_string()).unwrap();
    }

    /// Sources the runner as a library and runs `body` in bash: (exit, log).
    fn sh(&self, env: &[(&str, &str)], body: &str) -> (i32, String) {
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let script = format!(
            "source '{}' || exit 90\n{body}\n",
            workspace_root().join("scripts/relay-runner.sh").display()
        );
        let mut cmd = Command::new("bash");
        cmd.arg("-c")
            .arg(script)
            .current_dir(&self.root)
            .env("PATH", path)
            .env("BOX", &self.root)
            .env("WORKERS", self.root.join("workers"))
            .env("RELAY_RUNNER_LIB", "1")
            .env("TMPDIR", self.root.join("tmp"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", &self.root);
        for (k, v) in env {
            cmd.env(k, v);
        }
        let out = cmd.output().expect("run bash");
        let log =
            fs::read_to_string(self.root.join("workers/.relay-runner/log")).unwrap_or_default();
        (out.status.code().expect("exit code"), log)
    }

    fn clean(&self, coder: &str) -> String {
        let (code, log) = self.sh(&[], &format!("clean_after_relay {coder} 7"));
        assert_eq!(code, 0, "{log}");
        log
    }

    /// The folders `cargo clean` ran in.
    fn cargo_ran(&self) -> Vec<String> {
        fs::read_to_string(self.root.join("cargo-ran"))
            .unwrap_or_default()
            .lines()
            .map(|l| l.rsplit('/').next().unwrap().to_string())
            .collect()
    }
}

/// A folder with nothing uncommitted and nothing unpushed: its build output
/// goes, the folder and its checkout stay, and no other coder's is touched.
#[cfg(unix)]
#[test]
fn a_clean_folder_is_cleaned_and_only_that_folder() {
    let b = Scratch::new("clean", &["chad", "janus"]);
    let log = b.clean("chad");
    assert_eq!(b.cargo_ran(), ["chad"]);
    assert!(!b.coder("chad").join("target").exists());
    assert!(b.coder("chad").join("file").exists() && b.coder("chad").join(".git").is_dir());
    assert!(
        b.coder("janus").join("target/big").exists(),
        "another coder's folder was touched"
    );
    assert!(log.contains("relay 7: cargo clean in"), "{log}");
    assert!(
        log.contains("free space 50 GiB before clean-up, 50 GiB after"),
        "{log}"
    );
    let _ = fs::remove_dir_all(&b.root);
}

/// Uncommitted work (a modified file, or an untracked one) or a commit that
/// is on no remote: nothing is cleaned, and the log says what was found.
#[cfg(unix)]
#[test]
fn a_folder_with_work_that_is_only_local_is_left_alone() {
    let b = Scratch::new("local", &["dirty", "untracked", "ahead", "branch"]);
    fs::write(b.coder("dirty").join("file"), "changed").unwrap();
    fs::write(b.coder("untracked").join("RETURN.md"), "not yet committed").unwrap();
    fs::write(b.coder("ahead").join("new"), "new").unwrap();
    git(&b.coder("ahead"), &["add", "-A"]);
    git(&b.coder("ahead"), &["commit", "-q", "-m", "not pushed"]);
    // Unpushed work on a branch that is not checked out counts too.
    let branch = b.coder("branch");
    git(&branch, &["checkout", "-q", "-b", "side"]);
    fs::write(branch.join("side"), "side").unwrap();
    git(&branch, &["add", "-A"]);
    git(&branch, &["commit", "-q", "-m", "side, not pushed"]);
    git(&branch, &["checkout", "-q", "main"]);
    for (coder, why) in [
        (
            "dirty",
            "1 uncommitted path(s), 0 commit(s) not on any remote",
        ),
        (
            "untracked",
            "1 uncommitted path(s), 0 commit(s) not on any remote",
        ),
        (
            "ahead",
            "0 uncommitted path(s), 1 commit(s) not on any remote",
        ),
        (
            "branch",
            "0 uncommitted path(s), 1 commit(s) not on any remote",
        ),
    ] {
        let log = b.clean(coder);
        assert!(
            b.coder(coder).join("target/big").exists(),
            "{coder}: build output was removed"
        );
        assert!(
            log.contains(&format!("left alone, nothing cleaned: {why}")),
            "{coder}: {log}"
        );
    }
    assert!(b.cargo_ran().is_empty(), "{:?}", b.cargo_ran());
    // Pushed, the same folder is cleaned.
    git(&b.coder("ahead"), &["push", "-q", "origin", "main"]);
    b.clean("ahead");
    assert_eq!(b.cargo_ran(), ["ahead"]);
    let _ = fs::remove_dir_all(&b.root);
}

/// Throwaway checkouts a review made with `git worktree add`: a clean one
/// is removed wherever it sits, because the coder's folder registered it
/// (relay 798: the box's space was in review checkouts under the system temp
/// directory). One with local-only work is left alone, and so are another
/// coder's checkouts and a directory nobody registered.
#[cfg(unix)]
#[test]
fn only_a_clean_checkout_inside_the_workers_folder_is_removed() {
    let b = Scratch::new("checkouts", &["atlas", "chad"]);
    let atlas = b.coder("atlas");
    let workers = b.root.join("workers");
    let add = |path: &Path, branch: &str| {
        git(
            &atlas,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                branch,
                path.to_str().unwrap(),
                "origin/main",
            ],
        );
        fs::create_dir_all(path.join("target")).unwrap();
        fs::write(path.join("target/big"), "build output").unwrap();
    };
    let clean = workers.join("atlas-review-1");
    let dirty = workers.join("atlas-review-2");
    let ahead = workers.join("atlas-review-3");
    let outside = b.root.join("outside-review");
    let temp = b.root.join("tmp/review-clean");
    let temp_dirty = b.root.join("tmp/review-dirty");
    add(&temp, "t1");
    add(&temp_dirty, "t2");
    fs::write(temp_dirty.join("RETURN.md"), "not committed").unwrap();
    // Another coder's throwaway checkout in the same temp directory.
    git(
        &b.coder("chad"),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "c1",
            b.root.join("tmp/chad-review").to_str().unwrap(),
            "origin/main",
        ],
    );
    add(&clean, "r1");
    add(&dirty, "r2");
    add(&ahead, "r3");
    add(&outside, "r4");
    let outside_dirty = b.root.join("outside-review-dirty");
    add(&outside_dirty, "r5");
    fs::write(outside_dirty.join("RETURN.md"), "not committed").unwrap();
    // A directory outside the workers folder that nobody registered.
    let stray = b.root.join("tmp/not-registered");
    fs::create_dir_all(stray.join("target")).unwrap();
    // A checkout atlas registered inside chad's folder.
    let in_chad = b.coder("chad").join("target/atlas-checkout");
    add(&in_chad, "r6");
    fs::write(dirty.join("RETURN.md"), "not committed").unwrap();
    fs::write(ahead.join("RETURN.md"), "committed, not pushed").unwrap();
    git(&ahead, &["add", "-A"]);
    git(&ahead, &["commit", "-q", "-m", "RETURN"]);

    let log = b.clean("atlas");
    assert!(!clean.exists(), "the clean checkout is still there: {log}");
    assert!(dirty.join("RETURN.md").exists() && dirty.join("target/big").exists());
    assert!(ahead.join("RETURN.md").exists());
    assert!(
        !outside.exists(),
        "the clean registered checkout outside the workers folder is still there: {log}"
    );
    assert!(outside_dirty.join("RETURN.md").exists(), "{log}");
    assert!(
        log.contains("outside-review-dirty left alone: 1 uncommitted path(s)"),
        "{log}"
    );
    assert!(
        stray.join("target").exists(),
        "an unregistered directory was touched"
    );
    assert!(in_chad.join("file").exists(), "{log}");
    assert!(
        log.contains("atlas-checkout is inside another coder's folder, left alone"),
        "{log}"
    );
    assert!(log.contains("removed checkout"), "{log}");
    assert!(
        !temp.exists(),
        "the clean checkout under the temp directory is still there: {log}"
    );
    assert!(temp_dirty.join("RETURN.md").exists());
    assert!(
        log.contains("review-dirty left alone: 1 uncommitted path(s)"),
        "{log}"
    );
    assert!(
        b.root.join("tmp/chad-review/file").exists(),
        "another coder's checkout was removed"
    );
    assert!(
        log.contains("atlas-review-2 left alone: 1 uncommitted path(s)"),
        "{log}"
    );
    assert!(
        log.contains("atlas-review-3 left alone: 0 uncommitted path(s), 1 commit(s)"),
        "{log}"
    );
    // r3's commit is on no remote, so the folder's own build output stays too.
    assert!(atlas.join("target/big").exists());
    assert!(b.cargo_ran().is_empty());
    // The worker folders themselves are never removed, clean or not.
    assert!(atlas.join(".git").is_dir() && b.coder("chad").join(".git").is_dir());

    // Once that RETURN is pushed, the checkout and the build output both go.
    git(&ahead, &["push", "-q", "origin", "r3"]);
    git(&atlas, &["fetch", "-q", "origin"]);
    b.clean("atlas");
    assert!(!ahead.exists());
    assert_eq!(b.cargo_ran(), ["atlas"]);
    let _ = fs::remove_dir_all(&b.root);
}

/// Names that are not a coder's own clone inside the workers folder are
/// refused, and CLEAN_AFTER_RELAY=0 turns the clean-up off.
#[cfg(unix)]
#[test]
fn the_clean_up_stays_inside_one_coders_clone() {
    let b = Scratch::new("bounds", &["chad"]);
    fs::create_dir_all(b.root.join("workers/not-a-clone/target")).unwrap();
    git(
        &b.coder("chad"),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "wt",
            "../linked",
            "origin/main",
        ],
    );
    fs::write(b.root.join("workers/linked/keep"), "uncommitted").unwrap();
    for name in [
        "..",
        "../seed",
        "chad/..",
        "",
        "no-such-coder",
        "not-a-clone",
        "linked",
        ".relay-runner",
    ] {
        let (code, _) = b.sh(&[], &format!("clean_after_relay '{name}' 7"));
        assert_eq!(code, 0, "{name}");
    }
    assert!(b.cargo_ran().is_empty(), "{:?}", b.cargo_ran());
    assert!(b.root.join("workers/not-a-clone/target").exists());
    assert!(b.root.join("workers/linked/keep").exists());
    let (code, _) = b.sh(&[("CLEAN_AFTER_RELAY", "0")], "clean_after_relay chad 7");
    assert_eq!(code, 0);
    assert!(b.cargo_ran().is_empty());
    assert!(b.coder("chad").join("target/big").exists());
    let _ = fs::remove_dir_all(&b.root);
}

/// Under the floor the runner starts nothing and says so once per cycle; the
/// floor is 5 GiB unless MIN_FREE_GB says otherwise, and 0 turns it off.
#[cfg(unix)]
#[test]
fn the_free_space_floor() {
    let b = Scratch::new("floor", &["chad"]);
    let low = |env: &[(&str, &str)]| b.sh(env, "low_on_space").0 == 0;
    b.free_gib(4);
    assert!(low(&[]));
    let (_, log) = b.sh(&[], "true");
    assert!(
        log.contains("free space 4 GiB is under the floor of 5 GiB: no relay started this cycle"),
        "{log}"
    );
    assert_eq!(log.lines().count(), 1, "one line per check: {log}");
    b.free_gib(5);
    assert!(!low(&[]));
    assert!(low(&[("MIN_FREE_GB", "20")]));
    b.free_gib(0);
    assert!(!low(&[("MIN_FREE_GB", "0")]));
    // If df can't say, the floor does not block the queue.
    fs::write(b.root.join("free-kb"), "unknown").unwrap();
    assert!(!low(&[]));

    // The loop checks the floor before it reads the queue, so a relay does
    // not spend a try; and it cleans before it releases the coder's lock.
    let script = fs::read_to_string(workspace_root().join("scripts/relay-runner.sh")).unwrap();
    let at = |needle: &str| script.find(needle).unwrap_or_else(|| panic!("`{needle}`"));
    let floor = at("  if low_on_space; then\n    sleep \"$INTERVAL\"; continue");
    assert!(floor < at("if git -C \"$REPO\" fetch -q origin main"));
    assert!(floor < at("echo $((tries + 1)) > \"$STATE/tries-$id\""));
    assert!(
        at("      clean_after_relay \"$coder\" \"$id\"") < at("      rmdir \"$lock\" 2>/dev/null")
    );
    for never in ["rm -rf", "rm -r ", "--force", "worktree remove -f"] {
        assert!(!script.contains(never), "the runner must not use `{never}`");
    }
    let _ = fs::remove_dir_all(&b.root);
}

/// `relay-<id>.out` files older than 14 days go, for finished relays only.
#[cfg(unix)]
#[test]
fn old_output_of_finished_relays_is_pruned() {
    let b = Scratch::new("outputs", &["chad"]);
    let (code, _) = b.sh(
        &[],
        "echo 1 >> \"$STATE/done\"; echo 2 >> \"$STATE/done\"\n\
         for f in relay-1.out relay-2.out relay-3.out relay-1.last; do echo x > \"$STATE/$f\"; done\n\
         touch -d '20 days ago' \"$STATE/relay-1.out\" \"$STATE/relay-3.out\" \"$STATE/relay-1.last\"\n\
         prune_outputs",
    );
    assert_eq!(code, 0);
    let state = b.root.join("workers/.relay-runner");
    assert!(
        !state.join("relay-1.out").exists(),
        "old and finished: should be gone"
    );
    assert!(state.join("relay-2.out").exists(), "finished but recent");
    assert!(state.join("relay-3.out").exists(), "old but not finished");
    assert!(
        state.join("relay-1.last").exists(),
        "only .out files are pruned"
    );
    let _ = fs::remove_dir_all(&b.root);
}
