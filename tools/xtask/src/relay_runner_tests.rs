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
            "#!/usr/bin/env bash\n[ \"$1\" = clean ] || exit 1\n\
             t=\"${CARGO_TARGET_DIR:-target}\"; [ \"${2:-}\" = --target-dir ] && t=\"$3\"\n\
             echo \"$(pwd -P) removes=$t env=${CARGO_TARGET_DIR-unset}\" >> \"$BOX/cargo-ran\"\nrm -r \"$t\"\n",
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
            .env("REPO", self.root.join("workers/relay-runner-repo"))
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
            .map(|l| {
                let dir = l.split(' ').next().unwrap();
                dir.rsplit('/').next().unwrap().to_string()
            })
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
    let b = Scratch::new("local", &["dirty", "untracked", "ahead", "branch", "stash"]);
    // A stash is work on no branch and no remote (Atlas, relay 817, item 1).
    fs::write(b.coder("stash").join("file"), "stashed work").unwrap();
    git(&b.coder("stash"), &["stash", "push", "-q"]);
    assert_eq!(git(&b.coder("stash"), &["status", "--porcelain"]), "");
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
        ("dirty", "1 uncommitted path(s)"),
        ("untracked", "1 uncommitted path(s)"),
        ("ahead", "1 commit(s) not on any remote"),
        ("branch", "1 commit(s) not on any remote"),
        ("stash", "1 stash entry(ies)"),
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
        log.contains("atlas-review-3 left alone: 1 commit(s) not on any remote"),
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
    let floor = at("  if low_on_space; then\n    status_cycle; sleep \"$INTERVAL\"; continue");
    assert!(floor < at("if git -C \"$REPO\" fetch -q origin main"));
    assert!(floor < at("      begin_relay \"$id\""));
    assert!(at("      clean_after_relay \"$coder\" \"$id\"") < at("      lock_release \"$lock\""));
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

/// Atlas, relay 817, item 1: a checkout is removed whole, so an ignored file
/// in it that is not build output blocks the removal; `target/`,
/// `.ci-artifacts/` and `__pycache__/` do not. A stash blocks it too. And a
/// git command that fails is not read as "nothing found".
#[cfg(unix)]
#[test]
fn a_checkout_with_an_ignored_file_or_a_stash_is_left_alone() {
    let b = Scratch::new("ignored", &["atlas", "chad"]);
    let atlas = b.coder("atlas");
    fs::write(
        atlas.join(".gitignore"),
        "target/\n*.key\n.ci-artifacts/\n__pycache__/\n",
    )
    .unwrap();
    git(&atlas, &["commit", "-q", "-am", "ignore more"]);
    git(&atlas, &["push", "-q", "origin", "main"]);
    let add = |name: &str| {
        let path = b.root.join("tmp").join(name);
        git(
            &atlas,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                name,
                path.to_str().unwrap(),
                "main",
            ],
        );
        path
    };
    let key = add("with-key");
    fs::write(key.join("important.key"), "a secret").unwrap();
    let generated = add("generated-only");
    for dir in ["target", ".ci-artifacts", "tools/__pycache__"] {
        fs::create_dir_all(generated.join(dir)).unwrap();
        fs::write(generated.join(dir).join("out"), "generated").unwrap();
    }
    let log = b.clean("atlas");
    assert!(key.join("important.key").exists(), "{log}");
    assert!(
        log.contains(
            "with-key left alone: ignored file(s) that are not build output: important.key"
        ),
        "{log}"
    );
    assert!(!generated.exists(), "{log}");
    // An ignored file in the coder's own folder is not at risk from `cargo
    // clean`, which removes only `target/`: it stays, and the clean runs.
    fs::write(atlas.join("mine.key"), "kept").unwrap();
    assert_eq!(b.cargo_ran(), ["atlas"]);
    assert!(atlas.join("mine.key").exists() && !atlas.join("target").exists());

    // A stash in the clone blocks its checkouts and its own clean.
    let chad = b.coder("chad");
    let wt = b.root.join("tmp/chad-review");
    git(
        &chad,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "c1",
            wt.to_str().unwrap(),
            "origin/main",
        ],
    );
    fs::write(chad.join("file"), "stashed").unwrap();
    git(&chad, &["stash", "push", "-q"]);
    let log = b.clean("chad");
    assert!(wt.exists() && chad.join("target/big").exists(), "{log}");
    assert!(
        log.contains("chad-review left alone: 1 stash entry(ies)"),
        "{log}"
    );

    // git failing is "not clean", never "nothing found".
    let (code, _) = b.sh(
        &[],
        "git() { case \" $* \" in *\" status \"*) return 1 ;; *) command git \"$@\" ;; esac; }\n\
         [ \"$(tree_state \"$WORKERS/atlas\")\" = 'git status failed' ]",
    );
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&b.root);
}

/// Atlas, relay 817, item 2: a name in the workers folder that is a link to
/// another coder's clone is not that coder's folder.
#[cfg(unix)]
#[test]
fn a_link_to_another_coders_clone_is_refused() {
    let b = Scratch::new("link", &["chad"]);
    std::os::unix::fs::symlink(b.coder("chad"), b.coder("atlas")).unwrap();
    std::os::unix::fs::symlink(b.root.join("seed"), b.coder("outside")).unwrap();
    for name in ["atlas", "outside"] {
        let log = b.clean(name);
        assert!(
            log.contains(&format!(
                "{name} is not a real folder of that name in the workers folder"
            )),
            "{log}"
        );
    }
    assert!(b.cargo_ran().is_empty(), "{:?}", b.cargo_ran());
    assert!(b.coder("chad").join("target/big").exists());
    let _ = fs::remove_dir_all(&b.root);
}

/// Atlas, relay 817, item 3: `cargo clean` can only delete the folder's own
/// `target`. The environment's target directory is not passed on, the
/// folder's own is named explicitly, and a folder whose cargo config or
/// `target` link points elsewhere is not cleaned at all.
#[cfg(unix)]
#[test]
fn cargo_clean_cannot_reach_shared_build_output() {
    let b = Scratch::new("target", &["chad", "config", "linked"]);
    let shared = b.root.join("shared-target");
    fs::create_dir_all(&shared).unwrap();
    fs::write(shared.join("big"), "everyone's build output").unwrap();
    let env = [("CARGO_TARGET_DIR", shared.to_str().unwrap())];

    let (code, log) = b.sh(&env, "clean_after_relay chad 7");
    assert_eq!(code, 0, "{log}");
    assert!(shared.join("big").exists(), "the shared target was deleted");
    assert!(!b.coder("chad").join("target").exists());
    let ran = fs::read_to_string(b.root.join("cargo-ran")).unwrap();
    assert!(ran.contains("/workers/chad/target env=unset"), "{ran}");

    // The folder's own cargo config names a target directory: refuse.
    let config = b.coder("config");
    fs::create_dir_all(config.join(".cargo")).unwrap();
    fs::write(
        config.join(".cargo/config.toml"),
        format!("[build]\ntarget-dir = \"{}\"\n", shared.display()),
    )
    .unwrap();
    git(&config, &["add", "-A"]);
    git(&config, &["commit", "-q", "-m", "config"]);
    git(&config, &["push", "-q", "origin", "HEAD:config"]);
    git(&config, &["fetch", "-q", "origin"]);
    // `target` is a link to the shared directory: refuse.
    let linked = b.coder("linked");
    fs::remove_dir_all(linked.join("target")).unwrap();
    std::os::unix::fs::symlink(&shared, linked.join("target")).unwrap();
    for name in ["config", "linked"] {
        let (code, log) = b.sh(&env, &format!("clean_after_relay {name} 7"));
        assert_eq!(code, 0);
        assert!(
            log.contains("left alone: its build output is configured or linked outside the folder"),
            "{name}: {log}"
        );
    }
    assert_eq!(b.cargo_ran(), ["chad"]);
    assert!(shared.join("big").exists());
    let _ = fs::remove_dir_all(&b.root);
}

/// Atlas, relay 817, item 7 and the note on item 5: with both switches off
/// nothing new happens, the pruning of old output included; and a floor that
/// can't be applied says so.
#[cfg(unix)]
#[test]
fn both_switches_off_is_the_old_behaviour() {
    let b = Scratch::new("switches", &["chad"]);
    let off = [("CLEAN_AFTER_RELAY", "0"), ("MIN_FREE_GB", "0")];
    b.free_gib(0);
    let (code, log) = b.sh(
        &off,
        "echo 1 >> \"$STATE/done\"; echo x > \"$STATE/relay-1.out\"\n\
         touch -d '20 days ago' \"$STATE/relay-1.out\"\n\
         prune_outputs; clean_after_relay chad 7; ! low_on_space",
    );
    assert_eq!(code, 0, "{log}");
    assert!(b.root.join("workers/.relay-runner/relay-1.out").exists());
    assert!(b.coder("chad").join("target/big").exists());
    assert!(b.cargo_ran().is_empty());
    assert_eq!(log, "", "nothing is logged either");

    // The floor fails open when free space can't be read, and logs it.
    fs::write(b.root.join("free-kb"), "unknown").unwrap();
    let (code, log) = b.sh(&[], "! low_on_space");
    assert_eq!(code, 0);
    assert!(
        log.contains("free space can't be read")
            && log.contains("the 5 GiB floor is NOT being applied"),
        "{log}"
    );
    assert_eq!(log.lines().count(), 1, "{log}");
    let _ = fs::remove_dir_all(&b.root);
}

// ── The status branch, and a relay's own bookkeeping ─────────────────────────

impl Scratch {
    /// The runner's own clone of the remote, as `$REPO`, with `origin/main`.
    fn with_runner_repo(self) -> Scratch {
        git(
            &self.root.join("workers"),
            &["clone", "-q", "../remote.git", "relay-runner-repo"],
        );
        self
    }

    /// A fresh clone of the remote's status branch: (path of file, content).
    fn status_branch(&self) -> Vec<(String, String)> {
        let dir = self.root.join("read-status");
        let _ = fs::remove_dir_all(&dir);
        let out = Command::new("git")
            .args([
                "clone",
                "-q",
                "--branch",
                "runner/status",
                "remote.git",
                "read-status",
            ])
            .current_dir(&self.root)
            .output()
            .unwrap();
        if !out.status.success() {
            return Vec::new();
        }
        let mut files = Vec::new();
        for sub in ["relays", "runners"] {
            if let Ok(entries) = fs::read_dir(dir.join(sub)) {
                for e in entries.flatten() {
                    files.push((
                        format!("{sub}/{}", e.file_name().to_string_lossy()),
                        fs::read_to_string(e.path()).unwrap(),
                    ));
                }
            }
        }
        files.sort();
        files
    }

    fn state(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.root.join("workers/.relay-runner").join(name))
            .ok()
            .map(|s| s.trim().to_string())
    }
}

/// A marker line: the relay, a state, a count, a class from the fixed list
/// and a time to the minute. Nothing else can be in it.
fn is_marker(line: &str) -> bool {
    let f: Vec<&str> = line.trim_end_matches('\n').split('\t').collect();
    f.len() == 5
        && f[0].chars().all(|c| c.is_ascii_digit())
        && ["gave-up", "done", "running"].contains(&f[1])
        && f[2].chars().all(|c| c.is_ascii_digit())
        && [
            "-",
            "exit-nonzero",
            "empty-reply",
            "no-commit-in-reply",
            "return-not-on-origin",
            "interrupted",
            "no-folder",
            "unverified-done",
            "unknown",
        ]
        .contains(&f[3])
        && f[4].len() == 17
        && f[4].ends_with('Z')
}

/// A give-up becomes a marker on `runner/status`: one file per relay, of the
/// fixed shape, in a commit with a fixed author and message. Nothing about
/// the machine, and nothing a CLI printed, is on the branch.
#[cfg(unix)]
#[test]
fn a_give_up_is_pushed_to_the_status_branch() {
    let b = Scratch::new("status", &["chad"]).with_runner_repo();
    let (code, log) = b.sh(
        &[("ONLY", "deepseek")],
        "status_probe; [ \"$STATUS_PUSH\" = 1 ] || exit 3\n\
         echo 3 > \"$STATE/tries-800\"; echo exit-nonzero > \"$STATE/relay-800.class\"\n\
         given_up 800 || exit 4\n\
         given_up 800 || exit 4\n\
         given_up 801 && exit 5\n\
         status_mark 802 running 0 -\n\
         status_mark 803 gave-up 1 \"$HOME/secret path\"\n\
         status_mark 804 gave-up 1 'exit-nonzero\tand more'\n\
         status_push; status_push",
    );
    assert_eq!(code, 0, "{log}");
    let files = b.status_branch();
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        ["relays/800", "relays/802", "runners/deepseek"],
        "{log}"
    );
    assert!(
        files[0].1.starts_with("800\tgave-up\t3\texit-nonzero\t20"),
        "{:?}",
        files[0]
    );
    assert!(
        files[..2].iter().all(|(_, line)| is_marker(line)),
        "{files:?}"
    );
    // The give-up is logged once, and a marker of another shape is refused.
    assert_eq!(
        log.matches("relay 800: given up after 3 tries").count(),
        1,
        "{log}"
    );
    assert_eq!(log.matches("refused a marker").count(), 2, "{log}");
    // The queue is empty once pushed.
    let queued = fs::read_dir(b.root.join("workers/.relay-runner/status-queue"))
        .unwrap()
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .count();
    assert_eq!(queued, 0);

    // The commits: fixed author, committer and message; no code from main.
    let commits = git(
        &b.root.join("read-status"),
        &["log", "--format=%an <%ae>|%cn <%ce>|%s"],
    );
    for line in commits.lines() {
        let f: Vec<&str> = line.split('|').collect();
        assert_eq!(f[0], "relay-runner <runner@invalid>", "{commits}");
        assert_eq!(f[1], "relay-runner <runner@invalid>", "{commits}");
        assert!(
            [
                "relay 800: gave-up",
                "relay 802: running",
                "runner deepseek: alive"
            ]
            .contains(&f[2]),
            "{commits}"
        );
    }
    let tree = git(
        &b.root.join("read-status"),
        &["ls-tree", "-r", "--name-only", "HEAD"],
    );
    assert_eq!(tree, "relays/800\nrelays/802\nrunners/deepseek");
    let all = files.iter().map(|(_, c)| c.as_str()).collect::<String>() + &commits;
    for leak in [
        "/tmp",
        "relay-runner-status",
        "workers",
        "seat@invalid",
        "secret",
    ] {
        assert!(
            !all.contains(leak),
            "`{leak}` is on the status branch: {all}"
        );
    }
    let _ = fs::remove_dir_all(&b.root);
}

/// Two runners (one per engine) push to the same branch: the second finds
/// the branch moved, fetches and replays. And a later state of a relay
/// replaces its file.
#[cfg(unix)]
#[test]
fn two_runners_share_the_status_branch() {
    let b = Scratch::new("status-two", &["chad"]).with_runner_repo();
    let (code, log) = b.sh(
        &[("ONLY", "codex")],
        "status_probe; status_mark 10 running 0 -; status_push",
    );
    assert_eq!(code, 0, "{log}");
    // The other runner has its own state folder and its own checkout.
    let other = b.root.join("other-workers");
    fs::create_dir_all(&other).unwrap();
    git(
        &other,
        &["clone", "-q", "../remote.git", "relay-runner-repo"],
    );
    let (code, log) = b.sh(
        &[("ONLY", "deepseek"), ("WORKERS", other.to_str().unwrap())],
        "status_probe; status_mark 11 gave-up 3 exit-nonzero; status_push",
    );
    assert_eq!(code, 0, "{log}");
    // The first runner again, behind by one commit: it replays, not forces.
    let (code, log) = b.sh(
        &[("ONLY", "codex")],
        "status_probe; status_mark 10 done 0 -; status_push",
    );
    assert_eq!(code, 0, "{log}");
    let files = b.status_branch();
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "relays/10",
            "relays/11",
            "runners/codex",
            "runners/deepseek"
        ],
        "{log}"
    );
    assert!(files[0].1.starts_with("10\tdone\t0\t-\t"), "{files:?}");
    assert!(
        files[1].1.starts_with("11\tgave-up\t3\texit-nonzero\t"),
        "{files:?}"
    );
    let script = fs::read_to_string(workspace_root().join("scripts/relay-runner.sh")).unwrap();
    assert!(!script.contains("push -f") && !script.contains("push --force"));
    let _ = fs::remove_dir_all(&b.root);
}

/// The runner finds out at start whether it can push. If it can't, it logs
/// once, pushes nothing, keeps the markers queued, and relays run as before.
/// RUNNER_STATUS=0 writes no markers at all.
#[cfg(unix)]
#[test]
fn a_runner_that_cannot_push_carries_on() {
    let b = Scratch::new("status-nopush", &["chad"]).with_runner_repo();
    let repo = b.root.join("workers/relay-runner-repo");
    git(
        &repo,
        &[
            "remote",
            "set-url",
            "--push",
            "origin",
            "/nonexistent/remote.git",
        ],
    );
    let (code, log) = b.sh(
        &[],
        "status_probe; [ \"$STATUS_PUSH\" = 0 ] || exit 3\n\
         echo 3 > \"$STATE/tries-7\"; given_up 7 || exit 4\n\
         status_push; status_push",
    );
    assert_eq!(code, 0, "{log}");
    assert_eq!(
        log.matches("a dry-run push to runner/status failed")
            .count(),
        1,
        "{log}"
    );
    assert!(b.status_branch().is_empty());
    let queued = b.state("status-queue/7").expect("the marker stays queued");
    assert!(
        is_marker(&queued) && queued.starts_with("7\tgave-up\t3\tunknown\t"),
        "{queued}"
    );

    // Once the runner can push (a restart probes again), the queue drains.
    git(
        &repo,
        &[
            "remote",
            "set-url",
            "--push",
            "origin",
            b.root.join("remote.git").to_str().unwrap(),
        ],
    );
    let (code, log) = b.sh(&[], "status_probe; status_push");
    assert_eq!(code, 0, "{log}");
    assert_eq!(b.status_branch()[0].0, "relays/7");

    let (code, _) = b.sh(
        &[("RUNNER_STATUS", "0")],
        "status_probe; status_mark 9 gave-up 3 unknown; status_push; [ ! -e \"$STATUS_QUEUE/9\" ]",
    );
    assert_eq!(code, 0);
    assert_eq!(
        b.status_branch().len(),
        2,
        "relays/7 and the liveness file only"
    );
    let _ = fs::remove_dir_all(&b.root);
}

/// An interrupted run (the runner stopped, or the box restarted, mid-relay)
/// does not cost a try: a try is counted when a run finishes without a
/// RETURN, not when it starts. Interruptions are counted on their own, and
/// only a relay that is interrupted again and again is given up on, as
/// `interrupted`.
#[cfg(unix)]
#[test]
fn an_interrupted_run_does_not_cost_a_try() {
    let b = Scratch::new("interrupted", &["chad"]).with_runner_repo();
    // Three starts with no finish: the box restarted each time.
    let (code, log) = b.sh(
        &[],
        "begin_relay 5; begin_relay 5; begin_relay 5; given_up 5 && exit 3; exit 0",
    );
    assert_eq!(code, 0, "{log}");
    assert_eq!(
        b.state("tries-5"),
        None,
        "an interrupted run cost a try: {log}"
    );
    assert_eq!(b.state("interrupts-5").as_deref(), Some("2"));
    assert_eq!(
        log.matches("its last run was interrupted").count(),
        2,
        "{log}"
    );

    // Runs that finish without a RETURN cost one try each; the third is the last.
    let (code, log) = b.sh(
        &[],
        "end_relay 5 failed exit-nonzero; given_up 5 && exit 3\n\
         begin_relay 5; end_relay 5 failed no-commit-in-reply; given_up 5 && exit 4\n\
         begin_relay 5; end_relay 5 failed exit-nonzero; given_up 5 || exit 5",
    );
    assert_eq!(code, 0, "{log}");
    assert_eq!(b.state("tries-5").as_deref(), Some("3"));
    assert_eq!(
        b.state("interrupts-5").as_deref(),
        Some("2"),
        "a finished run is not an interruption"
    );
    assert!(b.state("started-5").is_none());
    let marker = b.state("status-queue/5").unwrap();
    assert!(
        marker.starts_with("5\tgave-up\t3\texit-nonzero\t"),
        "{marker}"
    );

    // A relay that is interrupted every time is given up on in the end, and
    // says why. It never spent a try.
    let (code, log) = b.sh(
        &[("MAX_INTERRUPTS", "3")],
        "for n in 1 2 3; do begin_relay 6; given_up 6 && exit 3; done\n\
         begin_relay 6; given_up 6 || exit 4",
    );
    assert_eq!(code, 0, "{log}");
    assert_eq!(b.state("tries-6"), None);
    let marker = b.state("status-queue/6").unwrap();
    assert!(
        marker.starts_with("6\tgave-up\t0\tinterrupted\t"),
        "{marker}"
    );
    let _ = fs::remove_dir_all(&b.root);
}

/// "Done" means the RETURN file the queue line names is on the branch it
/// names, on origin; not "the reply holds something that looks like a
/// commit". Only a line that names no file and branch falls back to the old
/// rule, and then says so.
#[cfg(unix)]
#[test]
fn done_means_the_return_is_on_origin() {
    let b = Scratch::new("done", &["chad"]).with_runner_repo();
    // The reviewer pushed its RETURN on its branch.
    let chad = b.coder("chad");
    git(&chad, &["checkout", "-q", "-b", "codex/review-chad"]);
    fs::create_dir_all(chad.join("Plans")).unwrap();
    fs::write(chad.join("Plans/RETURN-1.md"), "pass").unwrap();
    git(&chad, &["add", "-A"]);
    git(&chad, &["commit", "-q", "-m", "RETURN"]);
    git(&chad, &["push", "-q", "origin", "codex/review-chad"]);

    let named = "review; RETURN `Plans/RETURN-1.md` on `codex/review-chad`";
    let missing_file = "review; RETURN `Plans/RETURN-2.md` on `codex/review-chad`";
    let missing_branch = "review; RETURN `Plans/RETURN-1.md` on `codex/not-pushed`";
    let unnamed = "Section 12";
    let reply = |text: &str| format!("printf '%s' '{text}' > \"$STATE/relay-9.last\"");
    let check = |rc: u32, section: &str, last: &str, want: &str| {
        let (code, _) = b.sh(
            &[("WANT", want)],
            &format!(
                "{}\n[ \"$(relay_outcome 9 {rc} '{section}')\" = \"$WANT\" ]",
                reply(last)
            ),
        );
        assert_eq!(
            code, 0,
            "rc={rc} section=`{section}` reply=`{last}` should be `{want}`"
        );
    };
    // The RETURN is on origin: done, whatever the CLI said or exited with.
    check(0, named, "pushed abc1234", "done -");
    check(0, named, "", "done -");
    check(1, named, "", "done -");
    // The reply names a commit but the RETURN is not on origin: not done.
    check(
        0,
        missing_file,
        "pushed abc1234",
        "failed return-not-on-origin",
    );
    check(
        0,
        missing_branch,
        "pushed abc1234",
        "failed return-not-on-origin",
    );
    check(
        0,
        missing_file,
        "I could not do it",
        "failed no-commit-in-reply",
    );
    check(0, missing_file, "", "failed empty-reply");
    check(1, missing_file, "pushed abc1234", "failed exit-nonzero");
    // The line names no file and branch: the old rule, marked as unverified.
    check(0, unnamed, "pushed abc1234", "done unverified-done");
    check(0, unnamed, "blocked", "failed no-commit-in-reply");
    check(1, unnamed, "pushed abc1234", "failed exit-nonzero");
    // A branch name that is not one is never passed to git as a ref, and is
    // never "done by the old rule" either: the line did name a RETURN.
    check(
        0,
        "RETURN `Plans/RETURN-1.md` on `-x`",
        "abc1234",
        "failed return-not-on-origin",
    );
    check(
        0,
        "RETURN `Plans/RETURN-1.md` on `--upload-pack=x`",
        "abc1234",
        "failed return-not-on-origin",
    );

    // end_relay records it: done goes to `done` and to the status queue.
    let (code, log) = b.sh(
        &[],
        "begin_relay 9; end_relay 9 done -; grep -qx 9 \"$STATE/done\" || exit 3\n\
         begin_relay 10; end_relay 10 done unverified-done\n\
         begin_relay 11; end_relay 11 failed return-not-on-origin; grep -qx 11 \"$STATE/done\" && exit 4; exit 0",
    );
    assert_eq!(code, 0, "{log}");
    assert!(
        b.state("status-queue/9")
            .unwrap()
            .starts_with("9\tdone\t0\t-\t")
    );
    assert!(
        b.state("status-queue/10")
            .unwrap()
            .starts_with("10\tdone\t0\tunverified-done\t")
    );
    assert_eq!(b.state("tries-11").as_deref(), Some("1"));
    assert_eq!(
        b.state("relay-11.class").as_deref(),
        Some("return-not-on-origin")
    );

    // The loop uses these, in this order, and the old rule is gone from it.
    let script = fs::read_to_string(workspace_root().join("scripts/relay-runner.sh")).unwrap();
    let at = |needle: &str| script.find(needle).unwrap_or_else(|| panic!("`{needle}`"));
    assert!(at("      given_up \"$id\" && continue") < at("      begin_relay \"$id\""));
    assert!(
        at("      begin_relay \"$id\"")
            < at("      outcome=$(relay_outcome \"$id\" \"$rc\" \"$section\")")
    );
    assert!(at("      outcome=$(relay_outcome") < at("      end_relay \"$id\""));
    assert!(!script.contains("&& echo \"$id\" >> \"$STATE/done\""));
    let _ = fs::remove_dir_all(&b.root);
}

/// A relay whose coder has no folder is reported once, and that report does
/// not hide a later give-up on the same relay once the folder exists.
#[cfg(unix)]
#[test]
fn a_missing_folder_is_reported_once_and_hides_nothing() {
    let b = Scratch::new("nofolder", &["chad"]).with_runner_repo();
    let (code, log) = b.sh(
        &[],
        "no_folder 4 \"$WORKERS/nobody\" || exit 3; no_folder 4 \"$WORKERS/nobody\" || exit 3\n\
         no_folder 4 \"$WORKERS/chad\" && exit 4; exit 0",
    );
    assert_eq!(code, 0, "{log}");
    assert_eq!(log.matches("relay 4: no folder").count(), 1, "{log}");
    assert!(
        !log.contains("nobody"),
        "the folder's path is not logged: {log}"
    );
    let marker = b.state("status-queue/4").unwrap();
    assert!(marker.starts_with("4\tgave-up\t0\tno-folder\t"), "{marker}");
    // The folder appears, the relay runs and fails three times: that give-up
    // is reported too.
    let (code, log) = b.sh(
        &[],
        "for n in 1 2 3; do begin_relay 4; end_relay 4 failed exit-nonzero; done; given_up 4 || exit 3",
    );
    assert_eq!(code, 0, "{log}");
    let marker = b.state("status-queue/4").unwrap();
    assert!(
        marker.starts_with("4\tgave-up\t3\texit-nonzero\t"),
        "{marker}"
    );
    let script = fs::read_to_string(workspace_root().join("scripts/relay-runner.sh")).unwrap();
    assert!(script.contains("      no_folder \"$id\" \"$dir\" && continue"));
    let _ = fs::remove_dir_all(&b.root);
}

// ── Relay 854 (Atlas): the reviewer's concrete inputs ───────────────────────

/// Item 1. The status branch is not taken from the environment
/// (`STATUS_BRANCH=main` once pushed status commits to main); the liveness
/// file's name is one of four fixed words, never `ONLY`'s text; the commit's
/// identity is fixed even when the runner's environment sets one; and two
/// engines sharing one state folder each write their own liveness.
#[cfg(unix)]
#[test]
fn the_status_branch_and_identity_cannot_be_set_from_outside() {
    let b = Scratch::new("status-env", &["chad"]).with_runner_repo();
    let main_before = git(
        &b.root.join("remote.git"),
        &["rev-parse", "refs/heads/main"],
    );
    let hostile = [
        ("STATUS_BRANCH", "main"),
        ("ONLY", "reviewer"),
        ("GIT_AUTHOR_NAME", "reviewer"),
        ("GIT_AUTHOR_EMAIL", "reviewer@example.invalid"),
        ("GIT_COMMITTER_NAME", "reviewer"),
        ("GIT_COMMITTER_EMAIL", "reviewer@example.invalid"),
    ];
    let (code, log) = b.sh(
        &hostile,
        "[ \"$STATUS_BRANCH\" = runner/status ] || exit 3\n\
         STATUS_BRANCH=main 2>/dev/null; [ \"$STATUS_BRANCH\" = runner/status ] || exit 4\n\
         status_probe; status_mark 1 gave-up 3 unknown; status_push; exit 0",
    );
    assert_eq!(code, 0, "{log}");
    // main is untouched, whatever happened to the status branch.
    assert_eq!(
        git(
            &b.root.join("remote.git"),
            &["rev-parse", "refs/heads/main"]
        ),
        main_before
    );
    let refs = git(
        &b.root.join("remote.git"),
        &["for-each-ref", "--format=%(refname)"],
    );
    assert!(
        refs.lines()
            .all(|r| r == "refs/heads/main" || r == "refs/heads/runner/status"),
        "{refs}"
    );
    assert!(
        b.status_branch()
            .iter()
            .all(|(name, _)| !name.contains("reviewer")),
        "{:?}",
        b.status_branch()
    );

    // With a real engine name and the same hostile identity: fixed identity.
    let mut env = hostile.to_vec();
    env[1] = ("ONLY", "codex");
    let (code, log) = b.sh(
        &env,
        "status_probe; status_mark 2 gave-up 3 unknown; status_push",
    );
    assert_eq!(code, 0, "{log}");
    // A second engine sharing the same state folder writes its own liveness
    // in the same hour.
    env[1] = ("ONLY", "deepseek");
    let (code, log) = b.sh(&env, "status_probe; status_push");
    assert_eq!(code, 0, "{log}");
    let names: Vec<String> = b.status_branch().into_iter().map(|(n, _)| n).collect();
    // (relays/1 was queued by the runner with the odd ONLY, which could not
    // push; the next runner sharing the state folder pushed it.)
    assert_eq!(
        names,
        ["relays/1", "relays/2", "runners/codex", "runners/deepseek"],
        "{log}"
    );
    let commits = git(
        &b.root.join("read-status"),
        &["log", "--format=%an <%ae>|%cn <%ce>|%s"],
    );
    assert!(!commits.contains("reviewer"), "{commits}");
    assert!(
        commits
            .lines()
            .all(|l| l.starts_with("relay-runner <runner@invalid>|relay-runner <runner@invalid>|")),
        "{commits}"
    );
    let _ = fs::remove_dir_all(&b.root);
}

/// Item 2. Status work cannot delay a relay: every call to origin is
/// stopped after STATUS_TIMEOUT seconds, and the loop's one call
/// (`status_cycle`) returns at once and does the work in the background.
/// The dry-run probe pushes to the status branch itself.
#[cfg(unix)]
#[test]
fn a_silent_origin_does_not_delay_the_loop() {
    let b = Scratch::new("status-slow", &["chad"]).with_runner_repo();
    // A git that hangs on anything that talks to origin.
    let real = Command::new("sh")
        .args(["-c", "command -v git"])
        .output()
        .unwrap();
    let real = String::from_utf8_lossy(&real.stdout).trim().to_string();
    let slow = b.root.join("bin/git");
    fs::write(
        &slow,
        format!(
            "#!/usr/bin/env bash\nfor a in \"$@\"; do case \"$a\" in fetch|push|ls-remote) sleep 30 ;; esac; done\nexec '{real}' \"$@\"\n"
        ),
    )
    .unwrap();
    Command::new("chmod").arg("+x").arg(&slow).status().unwrap();
    let (code, log) = b.sh(
        &[("STATUS_TIMEOUT", "1")],
        "status_mark 3 gave-up 3 unknown\n\
         SECONDS=0; status_cycle; [ \"$SECONDS\" -le 1 ] || exit 3\n\
         SECONDS=0; status_probe; [ \"$SECONDS\" -le 8 ] || exit 4\n\
         [ \"$STATUS_PUSH\" = 0 ] || exit 5",
    );
    fs::remove_file(&slow).unwrap();
    assert_eq!(code, 0, "{log}");
    assert!(
        b.state("status-queue/3").is_some(),
        "the marker stays queued"
    );
    assert!(b.status_branch().is_empty());
    let script = fs::read_to_string(workspace_root().join("scripts/relay-runner.sh")).unwrap();
    assert!(
        script.contains("status_net push --dry-run -q origin \"status:refs/heads/$STATUS_BRANCH\"")
    );
    assert!(!script.contains("push-probe"));
    // The loop calls status_cycle, never the synchronous functions.
    let the_loop = &script[script.find("\nwhile true; do").unwrap()..];
    assert!(
        the_loop.contains("status_cycle")
            && !the_loop.contains("status_push")
            && !the_loop.contains("status_probe")
    );
    let _ = fs::remove_dir_all(&b.root);
}

/// Item 3. A lock older than the stale limit is cleared only if the run
/// that holds it is gone. A CLI still alive after 240 minutes keeps its
/// lock, so no second run starts in its folder and it is not counted as
/// interrupted; and a run gives back only its own lock.
#[cfg(unix)]
#[test]
fn a_run_that_is_still_alive_keeps_its_lock() {
    let b = Scratch::new("locks", &["chad"]).with_runner_repo();
    let (code, log) = b.sh(
        &[],
        "sleep 60 & alive=$!\n\
         mkdir \"$STATE/lock-alive\" \"$STATE/lock-dead\" \"$STATE/lock-nopid\" \"$STATE/lock-young\"\n\
         echo $alive > \"$STATE/lock-alive/pid\"\n\
         ( exit 0 ) & dead=$!; wait $dead; echo $dead > \"$STATE/lock-dead/pid\"\n\
         echo $dead > \"$STATE/lock-young/pid\"\n\
         touch -d '300 minutes ago' \"$STATE/lock-alive\" \"$STATE/lock-dead\" \"$STATE/lock-nopid\"\n\
         expire_locks\n\
         [ -d \"$STATE/lock-alive\" ] || { kill $alive; exit 3; }\n\
         [ ! -e \"$STATE/lock-dead\" ] || { kill $alive; exit 4; }\n\
         [ ! -e \"$STATE/lock-nopid\" ] || { kill $alive; exit 5; }\n\
         [ -d \"$STATE/lock-young\" ] || { kill $alive; exit 6; }\n\
         lock_release \"$STATE/lock-alive\"; [ -d \"$STATE/lock-alive\" ] || { kill $alive; exit 7; }\n\
         kill $alive\n\
         mkdir \"$STATE/lock-mine\"; lock_hold \"$STATE/lock-mine\"; lock_release \"$STATE/lock-mine\"\n\
         [ ! -e \"$STATE/lock-mine\" ] || exit 8",
    );
    assert_eq!(code, 0, "{log}");
    let script = fs::read_to_string(workspace_root().join("scripts/relay-runner.sh")).unwrap();
    let the_loop = &script[script.find("\nwhile true; do").unwrap()..];
    assert!(the_loop.contains("  expire_locks\n"));
    assert!(the_loop.contains("      lock_hold \"$lock\"\n"));
    assert!(
        !the_loop.contains("-exec rmdir"),
        "the loop still clears locks by age alone"
    );
    let _ = fs::remove_dir_all(&b.root);
}

/// Item 4. The RETURN must be a file at the named path: a directory of that
/// name is not one. A branch name with `+` in it is a branch name and is
/// checked. And when origin can't be asked, the run is neither done nor
/// failed: no try is counted, the relay is not started again, and it is
/// settled, without running it, once origin answers.
#[cfg(unix)]
#[test]
fn the_return_must_be_a_file_and_an_unreachable_origin_is_not_absence() {
    let b = Scratch::new("done-854", &["chad"]).with_runner_repo();
    let chad = b.coder("chad");
    // A tree at Plans/RETURN-1.md, with a child beneath it, and no file there.
    git(&chad, &["checkout", "-q", "-b", "codex/tree-chad"]);
    fs::create_dir_all(chad.join("Plans/RETURN-1.md")).unwrap();
    fs::write(chad.join("Plans/RETURN-1.md/child"), "x").unwrap();
    git(&chad, &["add", "-A"]);
    git(&chad, &["commit", "-q", "-m", "a directory"]);
    git(&chad, &["push", "-q", "origin", "codex/tree-chad"]);
    // A real RETURN on a branch whose name has a plus in it.
    git(
        &chad,
        &["checkout", "-q", "-b", "feature/with+plus", "origin/main"],
    );
    fs::create_dir_all(chad.join("Plans")).unwrap();
    fs::write(chad.join("Plans/RETURN-1.md"), "pass").unwrap();
    git(&chad, &["add", "-A"]);
    git(&chad, &["commit", "-q", "-m", "RETURN"]);
    git(&chad, &["push", "-q", "origin", "feature/with+plus"]);

    let check = |env: &[(&str, &str)], section: &str, want: &str| {
        let mut all = env.to_vec();
        all.push(("WANT", want));
        let (code, log) = b.sh(
            &all,
            &format!(
                "printf abc1234 > \"$STATE/relay-9.last\"\n[ \"$(relay_outcome 9 0 '{section}')\" = \"$WANT\" ]"
            ),
        );
        assert_eq!(code, 0, "`{section}` should be `{want}`: {log}");
    };
    check(
        &[],
        "RETURN `Plans/RETURN-1.md` on `codex/tree-chad`",
        "failed return-not-on-origin",
    );
    check(
        &[],
        "RETURN `Plans/RETURN-1.md` on `feature/with+plus`",
        "done -",
    );
    check(
        &[],
        "RETURN `Plans/RETURN-2.md` on `feature/with+plus`",
        "failed return-not-on-origin",
    );

    // Origin is briefly unreachable just after the CLI pushed its RETURN.
    let repo = b.root.join("workers/relay-runner-repo");
    let url = git(&repo, &["remote", "get-url", "origin"]);
    let section = "RETURN `Plans/RETURN-1.md` on `feature/with+plus`";
    git(
        &repo,
        &["remote", "set-url", "origin", "/nonexistent/remote.git"],
    );
    check(&[], section, "pending -");
    let body = format!(
        "printf abc1234 > \"$STATE/relay-9.last\"\n\
         begin_relay 9; out=$(relay_outcome 9 0 '{section}'); end_relay 9 \"${{out% *}}\" \"${{out#* }}\" 0\n\
         settle_pending 9 '{section}' || exit 3\n\
         settle_pending 9 '{section}' || exit 3\n\
         given_up 9 && exit 4; exit 0"
    );
    let (code, log) = b.sh(&[], &body);
    assert_eq!(code, 0, "{log}");
    assert_eq!(
        b.state("tries-9"),
        None,
        "an unreachable origin cost a try: {log}"
    );
    assert!(b.state("recheck-9").is_some());
    assert!(b.state("started-9").is_none());
    assert_eq!(log.matches("origin could not be asked").count(), 1, "{log}");
    // Origin answers again: settled as done, without the relay being run.
    git(&repo, &["remote", "set-url", "origin", &url]);
    let (code, log) = b.sh(
        &[],
        &format!("settle_pending 9 '{section}' || exit 3; settle_pending 9 '{section}' && exit 4; grep -qx 9 \"$STATE/done\""),
    );
    assert_eq!(code, 0, "{log}");
    assert_eq!(b.state("tries-9"), None);
    assert_eq!(b.state("interrupts-9"), None, "{log}");
    assert!(
        log.contains("relay 9: done (-), settled once origin answered"),
        "{log}"
    );
    // The loop asks before it would start the relay again.
    let script = fs::read_to_string(workspace_root().join("scripts/relay-runner.sh")).unwrap();
    let at = |needle: &str| script.find(needle).unwrap_or_else(|| panic!("`{needle}`"));
    assert!(
        at("      settle_pending \"$id\" \"$section\" && continue")
            < at("      given_up \"$id\" && continue")
    );
    assert!(script.contains("cat-file -t \"refs/relay-check/$id:$path\" 2>/dev/null)\" = blob"));
    let _ = fs::remove_dir_all(&b.root);
}

/// Relay 863, item 2. STATUS_TIMEOUT is a positive whole number of seconds,
/// 300 at most; anything else is the default, 30. (0 means "no limit" to the
/// timeout program.)
#[cfg(unix)]
#[test]
fn the_status_timeout_is_a_bounded_whole_number() {
    let b = Scratch::new("timeout-value", &["chad"]).with_runner_repo();
    for (given, want) in [
        ("0", "30"),
        ("00", "30"),
        ("007", "30"),
        ("-1", "30"),
        ("abc", "30"),
        ("1.5", "30"),
        ("301", "30"),
        ("99999999999999999999", "30"),
        ("", "30"),
        ("1", "1"),
        ("5", "5"),
        ("300", "300"),
    ] {
        let (code, _) = b.sh(
            &[("STATUS_TIMEOUT", given), ("WANT", want)],
            "[ \"$STATUS_TIMEOUT\" = \"$WANT\" ]",
        );
        assert_eq!(code, 0, "STATUS_TIMEOUT=`{given}` should become {want}");
    }
    let (code, _) = b.sh(&[], "unset STATUS_TIMEOUT; [ 1 = 1 ]");
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&b.root);
}

/// Relay 863, item 2. On a box with no `timeout` program nothing could stop
/// a call to origin that hangs, so no status work is done at all: one log
/// line, no call to origin, markers queued, and a relay's RETURN is not
/// looked for on origin (the old rule, marked unverified).
#[cfg(unix)]
#[test]
fn without_a_timeout_program_no_status_work_is_done() {
    let b = Scratch::new("no-timeout", &["chad"]).with_runner_repo();
    // A git that would hang for a minute on any call to origin, and says so.
    let real = Command::new("sh")
        .args(["-c", "command -v git"])
        .output()
        .unwrap();
    let real = String::from_utf8_lossy(&real.stdout).trim().to_string();
    let slow = b.root.join("bin/git");
    fs::write(
        &slow,
        format!(
            "#!/usr/bin/env bash\nfor a in \"$@\"; do case \"$a\" in fetch|push|ls-remote) echo \"$a\" >> \"$BOX/origin-calls\"; sleep 60 ;; esac; done\nexec '{real}' \"$@\"\n"
        ),
    )
    .unwrap();
    Command::new("chmod").arg("+x").arg(&slow).status().unwrap();
    let section = "RETURN `Plans/RETURN-1.md` on `codex/review-chad`";
    let (code, log) = b.sh(
        &[],
        &format!(
            "have_timeout() {{ return 1; }}\n\
             SECONDS=0\n\
             status_probe; [ \"$STATUS_PUSH\" = 0 ] || exit 3\n\
             status_mark 3 gave-up 3 unknown; status_push; status_probe; status_push\n\
             status_net ls-remote origin && exit 4\n\
             origin_git ls-remote origin && exit 5\n\
             printf abc1234 > \"$STATE/relay-9.last\"\n\
             [ \"$(relay_outcome 9 0 '{section}')\" = 'done unverified-done' ] || exit 6\n\
             printf blocked > \"$STATE/relay-9.last\"\n\
             [ \"$(relay_outcome 9 0 '{section}')\" = 'failed no-commit-in-reply' ] || exit 7\n\
             [ \"$SECONDS\" -le 5 ] || exit 8"
        ),
    );
    fs::remove_file(&slow).unwrap();
    assert_eq!(code, 0, "{log}");
    assert!(
        !b.root.join("origin-calls").exists(),
        "origin was called: {}",
        fs::read_to_string(b.root.join("origin-calls")).unwrap_or_default()
    );
    assert_eq!(
        log.matches("there is no timeout program here").count(),
        2,
        "one line per probe: {log}"
    );
    assert!(
        b.state("status-queue/3").is_some(),
        "the marker stays queued"
    );
    assert_eq!(b.state("status-can-push").as_deref(), Some("0"));
    // The loop probes once per start, so the line is logged once per run.
    let script = fs::read_to_string(workspace_root().join("scripts/relay-runner.sh")).unwrap();
    assert!(script.contains("    [ -e \"$STATE/status-can-push\" ] || status_probe\n"));
    assert!(
        !script.contains("else\n    status_git \"$@\""),
        "an unbounded fallback is back"
    );
    let _ = fs::remove_dir_all(&b.root);
}
