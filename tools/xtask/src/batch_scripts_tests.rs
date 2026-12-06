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

/// OT-58 stacked batches, the void-and-refire rule. B's run was stacked on A:
/// it tested `main + A + B`. It may land only when `main` is `main + A`.
///   - A not landed yet: not yet (4).
///   - A landed as planned: land (0), and the commit to push has the run's tree.
///   - docs landed on top of A: land (0), on the new main, same code.
///   - A was bounced and came back changed, or was dropped, or other code
///     landed: VOID (3). The run tested a tree main will never be.
///   - the run re-fired on the new stack: land (0).
#[test]
fn a_stacked_run_is_void_when_its_stack_changes() {
    let (dir, base) = repo_with_base("void");
    let a = side_commit(&dir, &base, "a", "a");
    let b = side_commit(&dir, &base, "b", "b");
    let (_, lands_on) = assemble(&dir, &base, &[&a]);
    let (tree, landed_b) = assemble(&dir, &lands_on, &[&b]);
    let check = |main: &str, lands_on: &str, tree: &str| {
        script_code(&dir, "batch-land-check.sh", &[lands_on, tree, &b], main)
    };

    // A has not landed: main is still the base.
    assert_eq!(check(&base, &lands_on, &tree).0, 4);

    // A landed as planned.
    let (code, out) = check(&lands_on, &lands_on, &tree);
    assert_eq!(code, 0, "{out}");
    assert_eq!(value(&out, "commit="), landed_b);
    assert_eq!(value(&out, "tree="), tree);

    // Docs landed after A: still good, assembled on the new main.
    git(&dir, &["checkout", "-q", "-B", "docs-after-a", &lands_on]);
    fs::create_dir_all(dir.join("Plans")).unwrap();
    fs::write(dir.join("Plans/note.md"), "note").unwrap();
    git(&dir, &["add", "Plans/note.md"]);
    git(&dir, &["commit", "-q", "-m", "docs"]);
    let with_docs = git(&dir, &["rev-parse", "HEAD"]);
    let (code, out) = check(&with_docs, &lands_on, &tree);
    assert_eq!(code, 0, "{out}");
    let on_docs = value(&out, "commit=");
    assert_eq!(
        git(&dir, &["rev-parse", &format!("{on_docs}^1")]),
        with_docs
    );
    assert_eq!(
        git(&dir, &["show", &format!("{on_docs}:Plans/note.md")]),
        "note"
    );

    // Code landed after A that the run never saw: void.
    git(&dir, &["checkout", "-q", "-B", "code-after-a", &lands_on]);
    fs::write(dir.join("other"), "other").unwrap();
    git(&dir, &["add", "other"]);
    git(&dir, &["commit", "-q", "-m", "other code"]);
    let with_code = git(&dir, &["rev-parse", "HEAD"]);
    assert_eq!(check(&with_code, &lands_on, &tree).0, 3);

    // A was bounced and came back with a fix: main is base + A', not base + A.
    git(&dir, &["checkout", "-q", "-B", "a", &a]);
    fs::write(dir.join("a"), "a, fixed").unwrap();
    git(&dir, &["add", "a"]);
    git(&dir, &["commit", "-q", "-m", "fix a"]);
    let a_fixed = git(&dir, &["rev-parse", "HEAD"]);
    let (_, after_a_fixed) = assemble(&dir, &base, &[&a_fixed]);
    assert_eq!(check(&after_a_fixed, &lands_on, &tree).0, 3);

    // A was dropped from the queue and something else landed instead.
    let c = side_commit(&dir, &base, "c", "c");
    let (_, after_c) = assemble(&dir, &base, &[&c]);
    assert_eq!(check(&after_c, &lands_on, &tree).0, 3);

    // Re-fired on the new stack (base + A'), B lands.
    let (new_tree, new_landed) = assemble(&dir, &after_a_fixed, &[&b]);
    assert_ne!(new_tree, tree);
    let (code, out) = check(&after_a_fixed, &after_a_fixed, &new_tree);
    assert_eq!(code, 0, "{out}");
    assert_eq!(value(&out, "commit="), new_landed);

    // The wrong members for the run's tree are refused, whatever main is.
    let (code, _) = script_code(
        &dir,
        "batch-land-check.sh",
        &[&lands_on, &tree, &c],
        &lands_on,
    );
    assert_eq!(code, 1);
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

    let plan = fs::read_to_string(workspace_root().join("scripts/batch-plan.sh")).unwrap();
    assert!(plan.contains("\"$here/batch-stack.sh\" \"$base\" \"${entries[@]}\""));
    assert!(plan.contains("if [[ \"$staged\" != \"$tree\" ]]; then"));
    // A run is started by main's workflow and plan, so nothing is stacked on
    // a PR that changes them, and the stack may not change a member's tier.
    assert!(plan.contains(
        "controller=(.github scripts/batch-plan.sh scripts/batch-assemble.sh scripts/batch-stack.sh scripts/batch-land-check.sh)"
    ));
    assert!(plan.contains("nothing can be stacked on it. Land it first."));
    assert!(plan.contains("if [[ \"$staged_tier\" != \"${tiers[$i]}\" ]]; then"));
    // A full-alone PR is alone in its own batch, in the stack as anywhere.
    assert!(plan.contains("if [[ \"$tier\" != quick && ${batch_size[$i]} -gt 1 ]]; then"));
}
