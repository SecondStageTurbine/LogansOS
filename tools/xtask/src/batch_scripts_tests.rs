// SPDX-License-Identifier: MPL-2.0
//! OT-58 S2b (docs/THINK-2026-11-01-ot58-tiered-gate.md, 2.4 and 2.5): the
//! batch scripts on a throwaway git repository, and the workflow's batch
//! guards. Dexter's #47 review found a quick batch that could pass for a full
//! one (2.3), a plan step that could hide a failed plan (2.7), and a revert
//! that took another lane's merge with it (2.6); each has a test here.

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

fn script(dir: &Path, name: &str, args: &[&str]) -> (bool, String) {
    let out = Command::new("bash")
        .arg(workspace_root().join("scripts").join(name))
        .args(args)
        .current_dir(dir)
        .env("GIT_COMMITTER_NAME", "seat")
        .env("GIT_COMMITTER_EMAIL", "seat@invalid")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", dir)
        .output()
        .expect("run script");
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

fn scratch_repo(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ot58-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["config", "user.name", "seat"]);
    git(&dir, &["config", "user.email", "seat@invalid"]);
    dir
}

/// A commit on a side branch off `from`, adding `file`; returns its SHA.
fn side_commit(dir: &Path, from: &str, branch: &str, file: &str) -> String {
    git(dir, &["checkout", "-q", "-B", branch, from]);
    fs::write(dir.join(file), file).unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", file]);
    git(dir, &["rev-parse", "HEAD"])
}

fn assemble(dir: &Path, base: &str, heads: &[&str]) -> (String, String) {
    let mut args = vec![base];
    args.extend_from_slice(heads);
    let (ok, out) = script(dir, "batch-assemble.sh", &args);
    assert!(ok, "batch-assemble: {out}");
    let get = |k: &str| {
        out.lines()
            .find_map(|l| l.strip_prefix(k))
            .expect("assemble output")
            .to_string()
    };
    (get("tree="), get("commit="))
}

/// The assembled batch is the same tree and the same commit on every run, so
/// every job of a batch tests one tree and the PM can re-check it locally.
#[test]
fn batch_assemble_is_deterministic() {
    let dir = scratch_repo("assemble");
    fs::write(dir.join("base"), "base").unwrap();
    git(&dir, &["add", "base"]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    let base = git(&dir, &["rev-parse", "HEAD"]);
    let a = side_commit(&dir, &base, "a", "a");
    let b = side_commit(&dir, &base, "b", "b");
    let first = assemble(&dir, &base, &[&a, &b]);
    let second = assemble(&dir, &base, &[&a, &b]);
    assert_eq!(first, second);
    let _ = fs::remove_dir_all(&dir);
}

/// The first stacked landing was void because the landing worktree signed its
/// commits and the runner did not: same tree, different commit. The assembly
/// gives the same commit under a configuration that signs every commit,
/// appends a merge log, sets an encoding header and has a hook that edits the
/// message.
#[test]
fn batch_assemble_ignores_the_local_git_configuration() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch_repo("assemble-config");
    fs::write(dir.join("base"), "base").unwrap();
    git(&dir, &["add", "base"]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    let base = git(&dir, &["rev-parse", "HEAD"]);
    let a = side_commit(&dir, &base, "a", "a");
    let b = side_commit(&dir, &base, "b", "b");
    let plain = assemble(&dir, &base, &[&a, &b]);

    // A signer that always "succeeds" with a fixed signature block.
    let tools = dir.join(".git").join("fake-tools");
    fs::create_dir_all(tools.join("hooks")).unwrap();
    let exe = |path: &Path, body: &str| {
        fs::write(path, body).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    let signer = tools.join("signer");
    exe(
        &signer,
        "#!/bin/sh\ncat >/dev/null\nprintf '\\n[GNUPG:] SIG_CREATED D\\n' >&2\n\
         printf -- '-----BEGIN PGP SIGNATURE-----\\n\\nZmFrZQ==\\n-----END PGP SIGNATURE-----\\n'\n",
    );
    exe(
        &tools.join("hooks").join("prepare-commit-msg"),
        "#!/bin/sh\necho 'added by a hook' >> \"$1\"\n",
    );
    for (key, value) in [
        ("commit.gpgsign", "true"),
        ("gpg.format", "openpgp"),
        ("gpg.program", signer.to_str().unwrap()),
        ("user.signingkey", "seat"),
        ("merge.log", "true"),
        ("i18n.commitEncoding", "ISO-8859-1"),
        ("core.hooksPath", tools.join("hooks").to_str().unwrap()),
    ] {
        git(&dir, &["config", key, value]);
    }

    // The configuration does change an ordinary merge here: it is signed.
    git(&dir, &["checkout", "-q", "--detach", &base]);
    git(&dir, &["merge", "-q", "--no-ff", "-m", "ordinary", &a]);
    let ordinary = git(&dir, &["cat-file", "commit", "HEAD"]);
    assert!(ordinary.contains("gpgsig "), "{ordinary}");
    assert!(ordinary.contains("added by a hook"), "{ordinary}");

    let configured = assemble(&dir, &base, &[&a, &b]);
    assert_eq!(plain, configured);
    let tip = git(&dir, &["cat-file", "commit", &configured.1]);
    assert!(!tip.contains("gpgsig "), "{tip}");
    let _ = fs::remove_dir_all(&dir);
}

/// Dexter #47 item 2.6: the revert takes the batch's own merges and nothing
/// else. `main` here is: base, an unrelated PR's merge, the batch (members 1
/// and 2), a second batch (member 1), a docs commit. Reverting the first
/// batch must keep the unrelated merge, the second batch and the docs commit.
#[test]
fn revert_batch_reverts_only_the_batch() {
    let dir = scratch_repo("revert");
    fs::write(dir.join("base"), "base").unwrap();
    git(&dir, &["add", "base"]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    let base = git(&dir, &["rev-parse", "HEAD"]);

    // Another lane's PR, merged normally after the batch's base.
    let other = side_commit(&dir, &base, "other", "other");
    git(&dir, &["checkout", "-q", "main"]);
    git(
        &dir,
        &["merge", "-q", "--no-ff", "-m", "Merge other", &other],
    );
    let after_other = git(&dir, &["rev-parse", "HEAD"]);

    // The batch, landed on top (main moved docs-only, as THINK 2.4 allows).
    let m1 = side_commit(&dir, &base, "m1", "m1");
    let m2 = side_commit(&dir, &base, "m2", "m2");
    let (_, tip) = assemble(&dir, &after_other, &[&m1, &m2]);
    // A later batch, and a docs commit after it.
    let n1 = side_commit(&dir, &base, "n1", "n1");
    let (_, tip2) = assemble(&dir, &tip, &[&n1]);
    git(&dir, &["checkout", "-q", "main"]);
    git(&dir, &["reset", "-q", "--hard", &tip2]);
    fs::write(dir.join("docs"), "docs").unwrap();
    git(&dir, &["add", "docs"]);
    git(&dir, &["commit", "-q", "-m", "docs"]);

    let (ok, out) = script(&dir, "revert-batch.sh", &[&base]);
    assert!(ok, "revert-batch: {out}");
    for kept in ["base", "other", "n1", "docs"] {
        assert!(
            dir.join(kept).exists(),
            "{kept} must survive the revert: {out}"
        );
    }
    for gone in ["m1", "m2"] {
        assert!(!dir.join(gone).exists(), "{gone} is the batch's: {out}");
    }
    // One commit, reverting two merges.
    assert_eq!(git(&dir, &["rev-list", "--count", "HEAD^..HEAD"]), "1");
    let msg = git(&dir, &["log", "-1", "--format=%B"]);
    assert_eq!(msg.matches("batch: member").count(), 2, "{msg}");

    // A base with no batch after it is a usage error, not an empty commit.
    let (ok, _) = script(&dir, "revert-batch.sh", &["HEAD"]);
    assert!(!ok);
    let _ = fs::remove_dir_all(&dir);
}

fn workflow() -> String {
    fs::read_to_string(workspace_root().join(".github/workflows/ci.yml")).expect("read ci.yml")
}

/// Dexter #47 items 2.3 and 2.4: the plan job decides the batch's tier before
/// anything else, and only `tier: full` can run a batch; a bisect leg is one
/// job of named scenarios; and the report is green only for the full tier.
#[test]
fn a_batch_is_always_the_full_tier() {
    let ci = workflow();
    let tier = &ci[ci.find("      - id: tier\n").expect("tier step")..];
    let tier = &tier[..tier.find("\n      - name:").expect("end of tier step")];
    let batch_at = tier
        .find("if [ -n \"$BATCH$PREFIX$SCENARIOS\" ]")
        .expect("batch branch");
    let plan_at = tier.find("gate-plan").expect("gate-plan call");
    assert!(batch_at < plan_at, "the batch branch must come first");
    assert!(tier.contains("a batch is the full tier; dispatch it with tier: full"));
    assert!(tier.contains("echo 'shards=[\"bisect\"]'"));

    let qemu = &ci[ci.find("\n  neo-test:\n").unwrap()..ci.find("\n  rng-seed-boot:\n").unwrap()];
    assert!(qemu.contains("rerun=--rerun-timeouts"));
    assert!(qemu.contains("exec cargo neo-test $SCENARIOS --keep-going $rerun"));
    assert!(qemu.contains("exec cargo neo-test --shard \"$SHARD/8\" --keep-going $rerun"));
    // The quick branch can only be taken by the quick shard value.
    assert!(qemu.contains("if [ \"$SHARD\" = quick ]; then"));

    let report = &ci[ci.find("\n  batch-report:\n").expect("batch-report")..];
    assert!(report.contains(
        "[ \"$MODE\" = full ] && [ \"$FULL\" = true ] && [ \"$k\" -eq 8 ] || green=false"
    ));
    assert!(report.contains("Merge evidence: yes"));
    for job in [
        "neo-test",
        "host-checks",
        "build-checks",
        "rng-seed-boot",
        "decoder-fuzz",
    ] {
        assert!(report.contains(&format!("needs.{job}.result")), "{job}");
    }
}

/// Dexter #47 item 2.7: a failed batch plan fails its step. No `| tee` that
/// would return tee's status, and the step runs under `pipefail`.
#[test]
fn a_failed_batch_plan_fails_the_plan_step() {
    let ci = workflow();
    let step = &ci[ci
        .find("      - name: Plan the batch\n")
        .expect("plan step")..];
    let step = &step[..step.find("\n  neo-test:\n").expect("end of plan job")];
    assert!(step.contains("shell: bash"));
    assert!(step.contains("set -euo pipefail"));
    assert!(!step.contains("| tee"));
}

/// The shard count is one number, `CI_QEMU_SHARDS`, and everything that
/// names it agrees: the workflow's matrix (both places), the job name, both
/// `--shard I/N` calls, the `shard-coverage N` step, the batch report's
/// verdict, and the batch plan's evidence rule. A shard added to the matrix
/// but not to the coverage step (or the reverse) would run, or check, a
/// different partition.
#[test]
fn every_place_that_names_the_shard_count_agrees() {
    let n = super::CI_QEMU_SHARDS;
    let ci = workflow();
    let list: Vec<String> = (1..=n).map(|i| i.to_string()).collect();
    let matrix = format!("echo 'shards=[{}]' >> \"$GITHUB_OUTPUT\"", list.join(","));
    assert_eq!(ci.matches(&matrix).count(), 2, "{matrix}");
    // No other numeric shard list.
    assert_eq!(ci.matches("echo 'shards=[1").count(), 2);
    assert!(ci.contains(&format!(
        "format('QEMU Integration Tests (shard {{0}}/{n})', matrix.shard)"
    )));
    assert_eq!(
        ci.matches(&format!("exec cargo neo-test --shard \"$SHARD/{n}\""))
            .count(),
        2
    );
    assert_eq!(ci.matches("exec cargo neo-test --shard").count(), 2);
    assert!(ci.contains(&format!("run: cargo run -p xtask -- shard-coverage {n}\n")));
    assert_eq!(ci.matches("xtask -- shard-coverage").count(), 1);
    assert!(ci.contains(&format!("[ \"$k\" -eq {n} ] || green=false")));
    assert!(ci.contains(&format!("GREEN, full tier ({n} shards + host")));

    let plan = fs::read_to_string(workspace_root().join("scripts/batch-plan.sh")).unwrap();
    assert!(plan.contains(&format!(
        "(shard [1-{n}]/{n}\\\\)$\"))) | unique | length) == {n})"
    )));
}

/// A script's exit code and its stdout (stderr goes to the test's own).
fn script_code(dir: &Path, name: &str, args: &[&str], main_ref: &str) -> (i32, String) {
    let out = Command::new("bash")
        .arg(workspace_root().join("scripts").join(name))
        .args(args)
        .current_dir(dir)
        .env("MAIN_REF", main_ref)
        .env("GIT_COMMITTER_NAME", "seat")
        .env("GIT_COMMITTER_EMAIL", "seat@invalid")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", dir)
        .output()
        .expect("run script");
    (
        out.status.code().expect("exit code"),
        String::from_utf8_lossy(&out.stdout).to_string(),
    )
}

fn value(out: &str, key: &str) -> String {
    out.lines()
        .find_map(|l| l.strip_prefix(key))
        .unwrap_or_else(|| panic!("no {key} in {out:?}"))
        .to_string()
}

/// A repository with a base commit on `main`; returns it and the base SHA.
fn repo_with_base(tag: &str) -> (PathBuf, String) {
    let dir = scratch_repo(tag);
    fs::write(dir.join("base"), "base").unwrap();
    git(&dir, &["add", "base"]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    let base = git(&dir, &["rev-parse", "HEAD"]);
    (dir, base)
}

/// OT-58 stacked batches: `batch-stack.sh` gives the very commit `main` will
/// be once the batches ahead have landed, each as its own landing, and a
/// batch gated on it tests the tree `main` will have after it.
#[test]
fn a_stack_is_the_commit_main_will_be() {
    let (dir, base) = repo_with_base("stack");
    let a = side_commit(&dir, &base, "a", "a");
    let b = side_commit(&dir, &base, "b", "b");
    let c = side_commit(&dir, &base, "c", "c");
    let d = side_commit(&dir, &base, "d", "d");

    // The landings, one after another: A alone, then B and C as one batch.
    let (_, after_a) = assemble(&dir, &base, &[&a]);
    let (_, after_bc) = assemble(&dir, &after_a, &[&b, &c]);

    let (code, out) = script_code(&dir, "batch-stack.sh", &[&base], "main");
    assert_eq!((code, value(&out, "commit=")), (0, base.clone()));
    let (code, out) = script_code(&dir, "batch-stack.sh", &[&base, &a], "main");
    assert_eq!((code, value(&out, "commit=")), (0, after_a.clone()));
    let shared = format!("{b}+{c}");
    let (code, out) = script_code(&dir, "batch-stack.sh", &[&base, &a, &shared], "main");
    assert_eq!((code, value(&out, "commit=")), (0, after_bc.clone()));

    // A CI job merges every head onto the base in one pass. That is the tree
    // the landings give batch by batch, so the run tests what main will be.
    let (one_pass, _) = assemble(&dir, &base, &[&a, &b, &c, &d]);
    let (staged, _) = assemble(&dir, &after_bc, &[&d]);
    assert_eq!(one_pass, staged);

    // An entry that does not merge fails the stack; it never gives a commit.
    git(&dir, &["checkout", "-q", "-B", "clash", &base]);
    fs::write(dir.join("a"), "another a").unwrap();
    git(&dir, &["add", "a"]);
    git(&dir, &["commit", "-q", "-m", "clash"]);
    let clash = git(&dir, &["rev-parse", "HEAD"]);
    let (code, out) = script_code(&dir, "batch-stack.sh", &[&base, &a, &clash], "main");
    assert_eq!(code, 1, "{out}");
    assert!(!out.contains("commit="));
    let _ = fs::remove_dir_all(&dir);
}

/// A stand-in for GitHub's record of batch runs, for the landing check: a
/// `gh` on PATH that answers the three calls `batch-run-record.sh` makes from
/// files in a directory. A run with no file is a missing run.
struct Runs {
    dir: PathBuf,
    repo: PathBuf,
    base: String,
}

impl Runs {
    fn new(repo: &Path, base: &str) -> Runs {
        let dir = repo.join(".fake-gh");
        fs::create_dir_all(&dir).unwrap();
        let gh = dir.join("gh");
        fs::write(
            &gh,
            r#"#!/usr/bin/env bash
a="$*"
case "$a" in
  *"/jobs"*) id="${a#*actions/runs/}"; id="${id%%/*}"; n="${a#*/attempts/}"; n="${n%%/*}"
    cat "$FAKE_GH/job-${id}-${n}" 2>/dev/null || echo "$id" ;;
  *"check-runs/"*) id="${a#*check-runs/}"; cat "$FAKE_GH/record-${id%%/*}" 2>/dev/null ;;
  *"actions/runs/"*) id="${a#*actions/runs/}"; cat "$FAKE_GH/run-${id%% *}" 2>/dev/null || exit 1 ;;
esac
"#,
        )
        .unwrap();
        git(repo, &["update-index", "--refresh"]);
        Command::new("chmod")
            .arg("+x")
            .arg(&gh)
            .status()
            .expect("chmod");
        Runs {
            dir,
            repo: repo.to_path_buf(),
            base: base.to_string(),
        }
    }

    /// A batch run: what it gated, and how it ended.
    #[allow(clippy::too_many_arguments)]
    fn run(
        &self,
        id: u32,
        conclusion: &str,
        attempt: u32,
        stack: &str,
        stack_runs: &str,
        lands_on: &str,
        landing: &str,
        tree: &str,
    ) {
        self.state(id, "workflow_dispatch", "main", conclusion, attempt);
        fs::write(
            self.dir.join(format!("record-{id}")),
            format!(
                "v1|base={}|stack={stack}|stack_runs={stack_runs}|lands_on={lands_on}|landing={landing}|tree={tree}\n",
                self.base
            ),
        )
        .unwrap();
    }

    /// Only how a run ended; its record stays.
    fn state(&self, id: u32, event: &str, branch: &str, conclusion: &str, attempt: u32) {
        fs::write(
            self.dir.join(format!("run-{id}")),
            format!(
                "completed\t{conclusion}\t{event}\t{branch}\t{}\t{attempt}\t.github/workflows/ci.yml\n",
                self.base
            ),
        )
        .unwrap();
    }

    /// The plan job of one attempt of a run gets its own id, as on GitHub,
    /// where a job copied into a later attempt has a new id and no notices.
    fn plan_job(&self, id: u32, attempt: u32, job: u32, record: Option<&str>) {
        fs::write(
            self.dir.join(format!("job-{id}-{attempt}")),
            format!("{job}\n"),
        )
        .unwrap();
        fs::write(self.dir.join(format!("record-{job}")), record.unwrap_or("")).unwrap();
    }

    fn forget(&self, id: u32) {
        let _ = fs::remove_file(self.dir.join(format!("run-{id}")));
    }

    /// `batch-land-check.sh RUN` with `main` at the given commit.
    fn land(&self, id: u32, main: &str) -> (i32, String) {
        let path = format!(
            "{}:{}",
            self.dir.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let out = Command::new("bash")
            .arg(workspace_root().join("scripts/batch-land-check.sh"))
            .arg(id.to_string())
            .current_dir(&self.repo)
            .env("PATH", path)
            .env("FAKE_GH", &self.dir)
            .env("REPO", "owner/name")
            .env("MAIN_REF", main)
            .env("GIT_COMMITTER_NAME", "seat")
            .env("GIT_COMMITTER_EMAIL", "seat@invalid")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", &self.repo)
            .output()
            .expect("run batch-land-check");
        (
            out.status.code().expect("exit code"),
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        )
    }
}

/// A commit on top of `on` that adds one file; returns its SHA.
fn commit_on(dir: &Path, on: &str, branch: &str, file: &str) -> String {
    git(dir, &["checkout", "-q", "-B", branch, on]);
    if let Some(parent) = Path::new(file).parent() {
        fs::create_dir_all(dir.join(parent)).unwrap();
    }
    fs::write(dir.join(file), file).unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", file]);
    git(dir, &["rev-parse", "HEAD"])
}

const LAND: i32 = 0;
const VOID: i32 = 3;
const NOT_YET: i32 = 4;
const NOT_GREEN: i32 = 5;
const NO_RECORD: i32 = 6;
const CONFLICT: i32 = 7;

/// Re-running a batch's failed jobs gives the run a second attempt. Its plan
/// job did not run again: GitHub lists a copy with a new id and no notices
/// (run 47635460766). The record is still read, from the first attempt's plan
/// job, so the batch can land; and the run now reports attempt 2, so a run
/// stacked on its first attempt is still void.
#[test]
fn a_run_with_only_its_failed_jobs_re_run_keeps_its_record() {
    let (dir, base) = repo_with_base("rerun");
    let a = commit_on(&dir, &base, "a", "a.rs");
    let b = commit_on(&dir, &base, "b", "b.rs");
    let (a_tree, a_commit) = assemble(&dir, &base, &[&a]);
    let (b_tree, _) = assemble(&dir, &a_commit, &[&b]);
    let runs = Runs::new(&dir, &base);

    runs.run(7, "success", 2, "", "", &base, &format!("1:{a}"), &a_tree);
    let record = fs::read_to_string(runs.dir.join("record-7")).unwrap();
    fs::remove_file(runs.dir.join("record-7")).unwrap();
    runs.plan_job(7, 1, 71, Some(&record));
    runs.plan_job(7, 2, 72, None);
    let (code, out) = runs.land(7, &base);
    assert_eq!(code, LAND, "{out}");
    assert_eq!(value(&out, "commit="), a_commit);

    // Without a record on any attempt there is still nothing to land.
    runs.plan_job(7, 1, 71, None);
    let (code, out) = runs.land(7, &base);
    assert_eq!(code, NO_RECORD, "{out}");
    runs.plan_job(7, 1, 71, Some(&record));

    // Janus, relay 684, item 2: records that disagree are never resolved by
    // taking the first. Attempt 2's plan ran and recorded another commit to
    // land on: the run has no usable record, and a run stacked on it is void.
    let other = record.replace(&format!("lands_on={base}"), &format!("lands_on={a_commit}"));
    assert_ne!(record, other);
    runs.plan_job(7, 2, 72, Some(&other));
    let (code, out) = runs.land(7, &base);
    assert_eq!(code, CONFLICT, "{out}");
    assert!(out.contains("conflicting batch records"), "{out}");
    assert!(!out.contains("commit="), "{out}");
    runs.run(
        6,
        "success",
        1,
        &format!("1:{a}"),
        "7.2",
        &a_commit,
        &format!("2:{b}"),
        &b_tree,
    );
    let (code, out) = runs.land(6, &a_commit);
    assert_eq!(code, VOID, "{out}");
    // Two notices on one plan job that disagree, and two plan jobs in one
    // attempt that disagree, are refused the same way.
    runs.plan_job(7, 2, 72, None);
    runs.plan_job(7, 1, 71, Some(&format!("{record}{other}")));
    let (code, out) = runs.land(7, &base);
    assert_eq!(code, CONFLICT, "{out}");
    runs.plan_job(7, 1, 71, Some(&record));
    fs::write(runs.dir.join("job-7-1"), "71\n73\n").unwrap();
    fs::write(runs.dir.join("record-73"), &other).unwrap();
    let (code, out) = runs.land(7, &base);
    assert_eq!(code, CONFLICT, "{out}");
    // The same record twice (two attempts, or a repeated notice) is one record.
    fs::write(runs.dir.join("record-73"), format!("{record}{record}")).unwrap();
    runs.plan_job(7, 2, 72, Some(&record));
    let (code, out) = runs.land(7, &base);
    assert_eq!(code, LAND, "{out}");
    runs.plan_job(7, 1, 71, Some(&record));
    runs.plan_job(7, 2, 72, None);

    // A batch stacked on attempt 1 of that run is void; re-fired on attempt 2
    // it lands.
    let stacked = |id: u32, on: &str| {
        runs.run(
            id,
            "success",
            1,
            &format!("1:{a}"),
            on,
            &a_commit,
            &format!("2:{b}"),
            &b_tree,
        );
    };
    stacked(8, "7.1");
    let (code, out) = runs.land(8, &a_commit);
    assert_eq!(code, VOID, "{out}");
    stacked(9, "7.2");
    let (code, out) = runs.land(9, &a_commit);
    assert_eq!(code, LAND, "{out}");
    let _ = fs::remove_dir_all(&dir);
}

/// OT-58 stacked batches, the void-and-refire rule in the middle of a stack
/// (Janus, relay 576, items 4 and 5). A, B and C are stacked: B's run is on
/// A, C's run on A and B. B's run goes red.
///   - A is untouched: it lands.
///   - C is void, whatever `main` is, and it stays void when B is retried on
///     the same inputs, passes and lands the very commit C was gated on. Only
///     the runs tell the retried B from the red one; the commits are equal.
///   - C re-fired on the new stack (A's run, B's retry) lands.
///   - A run behind C is void with it.
#[test]
fn a_red_run_in_the_middle_voids_the_runs_stacked_on_it() {
    let (dir, base) = repo_with_base("middle");
    let a = side_commit(&dir, &base, "a", "a");
    let b = side_commit(&dir, &base, "b", "b");
    let c = side_commit(&dir, &base, "c", "c");
    let d = side_commit(&dir, &base, "d", "d");
    let (tree_a, after_a) = assemble(&dir, &base, &[&a]);
    let (tree_b, after_b) = assemble(&dir, &after_a, &[&b]);
    let (tree_c, after_c) = assemble(&dir, &after_b, &[&c]);
    let (tree_d, _) = assemble(&dir, &after_c, &[&d]);
    let (pa, pb, pc, pd) = (
        format!("1:{a}"),
        format!("2:{b}"),
        format!("3:{c}"),
        format!("4:{d}"),
    );
    let runs = Runs::new(&dir, &base);
    let stack_ab = format!("{pa} {pb}");
    let stack_abc = format!("{pa} {pb} {pc}");
    runs.run(100, "success", 1, "", "", &base, &pa, &tree_a);
    runs.run(200, "failure", 1, &pa, "100.1", &after_a, &pb, &tree_b);
    runs.run(
        300,
        "success",
        1,
        &stack_ab,
        "100.1 200.1",
        &after_b,
        &pc,
        &tree_c,
    );
    runs.run(
        400,
        "success",
        1,
        &stack_abc,
        "100.1 200.1 300.1",
        &after_c,
        &pd,
        &tree_d,
    );

    // B is red. A still lands; B does not; C and D are void already.
    let (code, out) = runs.land(100, &base);
    assert_eq!(code, LAND, "{out}");
    assert_eq!(value(&out, "commit="), after_a);
    assert_eq!(runs.land(200, &after_a).0, NOT_GREEN);
    let (code, out) = runs.land(300, &after_a);
    assert_eq!(code, VOID, "{out}");
    assert!(out.contains("Run 200"), "{out}");
    assert_eq!(runs.land(400, &after_a).0, VOID);

    // B is retried on the same inputs as a new run, passes and lands. main is
    // now exactly the commit the first C was gated on.
    runs.run(201, "success", 1, &pa, "100.1", &after_a, &pb, &tree_b);
    let (code, out) = runs.land(201, &after_a);
    assert_eq!(code, LAND, "{out}");
    assert_eq!(value(&out, "commit="), after_b);
    // The first C is still void: it was stacked on the red run.
    assert_eq!(runs.land(300, &after_b).0, VOID);
    assert_eq!(runs.land(400, &after_b).0, VOID);

    // C re-fired on the new stack lands; D re-fired behind it waits its turn.
    runs.run(
        301,
        "success",
        1,
        &stack_ab,
        "100.1 201.1",
        &after_b,
        &pc,
        &tree_c,
    );
    runs.run(
        401,
        "success",
        1,
        &stack_abc,
        "100.1 201.1 301.1",
        &after_c,
        &pd,
        &tree_d,
    );
    let (code, out) = runs.land(301, &after_b);
    assert_eq!(code, LAND, "{out}");
    assert_eq!(value(&out, "commit="), after_c);
    assert_eq!(runs.land(401, &after_b).0, NOT_YET);
    assert_eq!(runs.land(401, &after_c).0, LAND);

    // The same holds for a run ahead that was cancelled, run again in place
    // (same run, a later attempt), or is gone.
    runs.state(201, "workflow_dispatch", "main", "cancelled", 1);
    assert_eq!(runs.land(301, &after_b).0, VOID);
    runs.state(201, "workflow_dispatch", "main", "success", 2);
    assert_eq!(runs.land(301, &after_b).0, VOID);
    runs.forget(201);
    assert_eq!(runs.land(301, &after_b).0, VOID);
    runs.state(201, "workflow_dispatch", "main", "success", 1);
    assert_eq!(runs.land(301, &after_b).0, LAND);

    // A run ahead that gated some other batch, or sits on other runs, does
    // not count for this stack.
    runs.run(201, "success", 1, &pa, "100.1", &after_a, &pc, &tree_b);
    assert_eq!(runs.land(301, &after_b).0, VOID);
    runs.run(201, "success", 1, &pa, "999.1", &after_a, &pb, &tree_b);
    assert_eq!(runs.land(301, &after_b).0, VOID);
    let _ = fs::remove_dir_all(&dir);
}

/// OT-58 stacked batches: when a batch in the middle comes back with a new
/// head, every run behind it is void, because `main` will never be the
/// commit they were gated on. And a stacked batch lands on exactly that
/// commit (Janus, relay 576, item 2): a docs commit in between voids it. Only
/// a batch that was not stacked may land on `main` plus docs.
#[test]
fn a_stacked_batch_lands_on_exactly_its_commit() {
    let (dir, base) = repo_with_base("exact");
    let a = side_commit(&dir, &base, "a", "a");
    let b = side_commit(&dir, &base, "b", "b");
    let c = side_commit(&dir, &base, "c", "c");
    let (tree_a, after_a) = assemble(&dir, &base, &[&a]);
    let (tree_b, after_b) = assemble(&dir, &after_a, &[&b]);
    let (tree_c, after_c) = assemble(&dir, &after_b, &[&c]);
    let (pa, pb, pc) = (format!("1:{a}"), format!("2:{b}"), format!("3:{c}"));
    let stack_ab = format!("{pa} {pb}");
    let runs = Runs::new(&dir, &base);
    runs.run(100, "success", 1, "", "", &base, &pa, &tree_a);
    runs.run(200, "success", 1, &pa, "100.1", &after_a, &pb, &tree_b);
    runs.run(
        300,
        "success",
        1,
        &stack_ab,
        "100.1 200.1",
        &after_b,
        &pc,
        &tree_c,
    );

    // In order, each on exactly its commit.
    assert_eq!(runs.land(300, &base).0, NOT_YET);
    assert_eq!(runs.land(300, &after_a).0, NOT_YET);
    let (code, out) = runs.land(300, &after_b);
    assert_eq!(code, LAND, "{out}");
    assert_eq!(value(&out, "commit="), after_c);
    assert_eq!(value(&out, "tree="), tree_c);

    // A docs commit on top of the stack's commit: a stacked run is void.
    let docs_after_b = commit_on(&dir, &after_b, "docs-b", "Plans/note.md");
    let (code, out) = runs.land(300, &docs_after_b);
    assert_eq!(code, VOID, "{out}");
    assert!(out.contains("exactly the commit"), "{out}");
    // Code on top: void.
    let code_after_b = commit_on(&dir, &after_b, "code-b", "other");
    assert_eq!(runs.land(300, &code_after_b).0, VOID);

    // A run that was not stacked keeps the serial rule: main plus docs is
    // fine, and it is assembled on that main; main plus code is void.
    let docs_on_base = commit_on(&dir, &base, "docs-base", "docs/note.md");
    let (code, out) = runs.land(100, &docs_on_base);
    assert_eq!(code, LAND, "{out}");
    let landed = value(&out, "commit=");
    assert_eq!(
        git(&dir, &["rev-parse", &format!("{landed}^1")]),
        docs_on_base
    );
    let code_on_base = commit_on(&dir, &base, "code-base", "other");
    assert_eq!(runs.land(100, &code_on_base).0, VOID);

    // B comes back with a new head: main after A and the new B is another
    // commit, so the first C is void, and C re-fired on the new stack lands.
    git(&dir, &["checkout", "-q", "-B", "b", &b]);
    fs::write(dir.join("b"), "b, fixed").unwrap();
    git(&dir, &["add", "b"]);
    git(&dir, &["commit", "-q", "-m", "fix b"]);
    let b2 = git(&dir, &["rev-parse", "HEAD"]);
    let (tree_b2, after_b2) = assemble(&dir, &after_a, &[&b2]);
    let (tree_c2, after_c2) = assemble(&dir, &after_b2, &[&c]);
    let pb2 = format!("2:{b2}");
    runs.run(210, "success", 1, &pa, "100.1", &after_a, &pb2, &tree_b2);
    assert_eq!(runs.land(210, &after_a).0, LAND);
    assert_eq!(runs.land(300, &after_b2).0, VOID);
    let stack_ab2 = format!("{pa} {pb2}");
    runs.run(
        310,
        "success",
        1,
        &stack_ab2,
        "100.1 210.1",
        &after_b2,
        &pc,
        &tree_c2,
    );
    let (code, out) = runs.land(310, &after_b2);
    assert_eq!(code, LAND, "{out}");
    assert_eq!(value(&out, "commit="), after_c2);

    // What is not evidence at all: a run that is not green, a record whose
    // tree its members do not give, a dispatch on a branch other than main,
    // and a run with no record (a bisect leg).
    runs.run(
        320,
        "failure",
        1,
        &stack_ab2,
        "100.1 210.1",
        &after_b2,
        &pc,
        &tree_c2,
    );
    assert_eq!(runs.land(320, &after_b2).0, NOT_GREEN);
    runs.run(
        330,
        "success",
        1,
        &stack_ab2,
        "100.1 210.1",
        &after_b2,
        &pc,
        &tree_c,
    );
    assert_eq!(runs.land(330, &after_b2).0, 1);
    runs.state(310, "workflow_dispatch", "some-branch", "success", 1);
    assert_eq!(runs.land(310, &after_b2).0, NO_RECORD);
    runs.state(310, "pull_request", "main", "success", 1);
    assert_eq!(runs.land(310, &after_b2).0, NO_RECORD);
    runs.state(340, "workflow_dispatch", "main", "success", 1);
    assert_eq!(runs.land(340, &after_b2).0, NO_RECORD);
    let _ = fs::remove_dir_all(&dir);
}

/// OT-58 stacked batches: the workflow passes the stack to the plan, the
/// report names the commit the batch lands on, and a stacked green says when
/// it is void. The plan stacks each batch ahead as its own landing and
/// refuses a plan whose one-pass tree is not the staged one.
#[test]
fn a_stacked_batch_is_planned_and_reported() {
    let ci = workflow();
    assert!(ci.contains("echo \"::error::stack needs a batch\"; exit 1"));
    let step = &ci[ci
        .find("      - name: Plan the batch\n")
        .expect("plan step")..];
    let step = &step[..step.find("\n  neo-test:\n").expect("end of plan job")];
    assert!(step.contains("STACK: ${{ inputs.stack }}"));
    let report = &ci[ci.find("\n  batch-report:\n").expect("batch-report")..];
    assert!(report.contains("LANDS_ON: ${{ needs.nightly-skip.outputs.batch_lands_on }}"));
    assert!(report.contains("this run is void: re-fire it on the new stack"));
    assert!(report.contains("scripts/batch-land-check.sh $RUN_ID"));
    assert!(step.contains("STACK_RUNS: ${{ inputs.stack_runs }}"));
    assert!(step.contains("echo \"::notice title=batch-record::${record}\""));

    let plan = fs::read_to_string(workspace_root().join("scripts/batch-plan.sh")).unwrap();
    assert!(plan.contains("\"$here/batch-stack.sh\" \"$base\" \"${entries[@]}\""));
    assert!(plan.contains("if [[ \"$staged\" != \"$tree\" ]]; then"));
    // A run is started by main's workflow and plan, so nothing is stacked on
    // a PR that changes them, and the stack may not change a member's tier.
    assert!(plan.contains(
        "controller=(.github scripts/batch-plan.sh scripts/batch-assemble.sh scripts/batch-stack.sh scripts/batch-land-check.sh scripts/batch-run-record.sh)"
    ));
    assert!(plan.contains("nothing can be stacked on it. Land it first."));
    assert!(plan.contains("if [[ \"$staged_tier\" != \"${tiers[$i]}\" ]]; then"));
    // Each batch ahead is named with its run, and the plan refuses a run
    // that is already not green or that gated something else.
    assert!(plan.contains("give the run that gates each, in order"));
    assert!(plan.contains("nothing is stacked on a run that is not green"));
    assert!(plan.contains("\"$(field lands_on \"$arec\")\" != \"$under\""));
    // A full-alone PR is alone in its own batch, in the stack as anywhere.
    assert!(plan.contains("if [[ \"$tier\" != quick && ${batch_size[$i]} -gt 1 ]]; then"));
}
