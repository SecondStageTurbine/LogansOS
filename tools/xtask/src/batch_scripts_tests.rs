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

/// What a member's own CI run passed, on its head.
#[derive(Clone, Copy)]
enum Evidence {
    /// The quick tier's smoke job.
    Smoke,
    /// This many of the four QEMU shards.
    Shards(usize),
}

/// A fixture batch for `batch-plan.sh`: an `origin` with `main` and one
/// `refs/pull/N/head` per member, a clone to run in, and stand-ins for `gh`
/// and `cargo` that answer from files. `gh` returns what its `--jq` filter
/// would (a head SHA, run ids, passed job names); `cargo` returns the tier
/// `gate-plan` would print, or fails when a member has none. Everything else
/// is the real script, with the real `batch-assemble.sh` and real git.
struct PlanFixture {
    dir: PathBuf,
    base: String,
    heads: Vec<String>,
}

impl PlanFixture {
    /// One member per entry, numbered from 1: its `gate-plan` tier (`None`: the
    /// plan fails) and the evidence on its head.
    fn new(tag: &str, members: &[(Option<&str>, Evidence)]) -> Self {
        let dir = scratch_repo(&format!("plan-{tag}"));
        let origin = dir.join("origin");
        fs::create_dir_all(&origin).unwrap();
        git(&origin, &["init", "-q", "-b", "main"]);
        git(
            &origin,
            &["config", "uploadpack.allowAnySHA1InWant", "true"],
        );
        fs::write(origin.join("base"), "base").unwrap();
        git(&origin, &["add", "base"]);
        git(&origin, &["commit", "-q", "-m", "base"]);
        let base = git(&origin, &["rev-parse", "HEAD"]);
        let fixtures = dir.join("fixtures");
        let bin = dir.join("bin");
        fs::create_dir_all(&fixtures).unwrap();
        fs::create_dir_all(&bin).unwrap();
        let mut heads = Vec::new();
        for (i, (tier, evidence)) in members.iter().enumerate() {
            let pr = i + 1;
            let name = format!("m{pr}");
            let sha = side_commit(&origin, &base, &name, &name);
            git(
                &origin,
                &["update-ref", &format!("refs/pull/{pr}/head"), &sha],
            );
            fs::write(fixtures.join(format!("pull-{pr}")), format!("{sha}\n")).unwrap();
            if let Some(tier) = tier {
                fs::write(
                    fixtures.join(format!("tier-{sha}")),
                    format!("tier={tier}\n"),
                )
                .unwrap();
            }
            // Run 100+pr is the member's own green CI run.
            let run = 100 + pr;
            fs::write(fixtures.join(format!("runs-{sha}")), format!("{run}\n")).unwrap();
            let mut jobs = String::from("Host Tests, Format & Lint\nBuild Checks\n");
            match evidence {
                Evidence::Smoke => jobs.push_str("QEMU smoke (quick tier)\n"),
                Evidence::Shards(n) => {
                    for shard in 1..=*n {
                        jobs.push_str(&format!("QEMU Integration Tests (shard {shard}/4)\n"));
                    }
                }
            }
            fs::write(fixtures.join(format!("jobs-{run}")), jobs).unwrap();
            heads.push(sha);
        }
        git(&origin, &["checkout", "-q", "main"]);
        git(&dir, &["clone", "-q", "origin", "work"]);
        fs::write(
            bin.join("gh"),
            r#"#!/usr/bin/env bash
set -eu
[[ "$1" == api ]] || { echo "fake gh: $*" >&2; exit 1; }
shift
[[ "$1" == --paginate ]] && shift
url="$1"
case "$url" in
  repos/*/actions/runs\?head_sha=*) s="${url#*head_sha=}"; f="runs-${s%%&*}" ;;
  repos/*/actions/runs/*/jobs*) s="${url#*/actions/runs/}"; f="jobs-${s%%/*}" ;;
  repos/*/pulls/*) f="pull-${url##*/}" ;;
  *) echo "fake gh: $url" >&2; exit 1 ;;
esac
cat "$FIXTURES/$f"
"#,
        )
        .unwrap();
        // `cargo run -q -p xtask -- gate-plan --base B --head SHA`.
        fs::write(
            bin.join("cargo"),
            "#!/usr/bin/env bash\nset -eu\n[[ \"$6\" == gate-plan ]] || exit 1\ncat \"$FIXTURES/tier-${!#}\"\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for tool in ["gh", "cargo"] {
                fs::set_permissions(bin.join(tool), fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        PlanFixture { dir, base, heads }
    }

    /// Run the plan over `batch` (PR numbers), optionally as a bisect leg.
    fn plan(&self, batch: &str, prefix: Option<usize>) -> (bool, String) {
        let path = format!(
            "{}:{}",
            self.dir.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut cmd = Command::new("bash");
        cmd.arg(workspace_root().join("scripts/batch-plan.sh"))
            .current_dir(self.dir.join("work"))
            .env("PATH", path)
            .env("FIXTURES", self.dir.join("fixtures"))
            .env("BATCH", batch)
            .env("REPO", "owner/repo")
            .env("GH_TOKEN", "none")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", &self.dir)
            .env_remove("BASE_SHA")
            .env_remove("PREFIX");
        if let Some(n) = prefix {
            cmd.env("PREFIX", n.to_string());
        }
        let out = cmd.output().expect("run batch-plan.sh");
        (
            out.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        )
    }

    /// The `members=` value for the first `n` members.
    fn members(&self, n: usize) -> String {
        let pairs: Vec<String> = self.heads[..n]
            .iter()
            .enumerate()
            .map(|(i, sha)| format!("{}:{sha}", i + 1))
            .collect();
        format!("members={}", pairs.join(" "))
    }
}

impl Drop for PlanFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn has_line(out: &str, line: &str) -> bool {
    out.lines().any(|l| l == line)
}

/// Two `full-shared` members, each with 4 green shards on its head, share a
/// batch: the plan passes, lists both in order, and its tree is the one
/// `batch-assemble.sh` builds from the same base and heads.
#[cfg(unix)]
#[test]
fn two_full_shared_members_share_a_batch() {
    let shards = Evidence::Shards(4);
    let f = PlanFixture::new(
        "shared2",
        &[(Some("full-shared"), shards), (Some("full-shared"), shards)],
    );
    let (ok, out) = f.plan("1 2", None);
    assert!(ok, "{out}");
    assert!(has_line(&out, &format!("base={}", f.base)), "{out}");
    assert!(has_line(&out, &f.members(2)), "{out}");
    let heads: Vec<&str> = f.heads.iter().map(String::as_str).collect();
    let (tree, _) = assemble(&f.dir.join("work"), &f.base, &heads);
    assert!(has_line(&out, &format!("tree={tree}")), "{out}");
    assert!(out.contains("PR #1 @") && out.contains("full-shared, green in run 101"));
}

/// A `full-shared` member in each position of a four-member batch, among
/// `quick` ones: the plan passes, and so does every bisect leg (prefix 0 to
/// 4), which plans exactly the first N members.
#[cfg(unix)]
#[test]
fn a_full_shared_member_fits_any_position_and_every_bisect_prefix() {
    for at in 0..4 {
        let mut members = [(Some("quick"), Evidence::Smoke); 4];
        members[at] = (Some("full-shared"), Evidence::Shards(4));
        let f = PlanFixture::new(&format!("mixed{at}"), &members);
        let (ok, out) = f.plan("1 2 3 4", None);
        assert!(ok, "shared at {at}: {out}");
        assert!(has_line(&out, &f.members(4)), "shared at {at}: {out}");
        let full_tree = out
            .lines()
            .find(|l| l.starts_with("tree="))
            .unwrap()
            .to_string();
        for prefix in 0..=4 {
            let (ok, out) = f.plan("1 2 3 4", Some(prefix));
            assert!(ok, "shared at {at}, prefix {prefix}: {out}");
            assert!(
                has_line(&out, &f.members(prefix)),
                "shared at {at}, prefix {prefix}: {out}"
            );
            let tree = out.lines().find(|l| l.starts_with("tree=")).unwrap();
            assert_eq!(tree == full_tree, prefix == 4, "prefix {prefix}: {out}");
        }
    }
}

/// A `full-alone` member is a batch of one. With another member, in either
/// position, the plan fails and names it; a bisect leg of such a batch fails
/// too. A failed `gate-plan`, or a tier the script doesn't know, is
/// full-alone.
#[cfg(unix)]
#[test]
fn a_full_alone_member_is_a_batch_of_one() {
    let shards = Evidence::Shards(4);
    let f = PlanFixture::new(
        "alone",
        &[
            (Some("full-alone"), shards),
            (Some("full-shared"), shards),
            (Some("quick"), Evidence::Smoke),
            (None, shards),
            (Some("full-sharedx"), shards),
        ],
    );
    let (ok, out) = f.plan("1", None);
    assert!(ok, "{out}");
    assert!(has_line(&out, &f.members(1)), "{out}");
    for (batch, pr) in [("1 2", 1), ("2 1", 1), ("3 1", 1), ("2 4", 4), ("5 3", 5)] {
        let (ok, out) = f.plan(batch, None);
        assert!(!ok, "batch `{batch}` must fail: {out}");
        assert!(
            out.contains(&format!(
                "PR #{pr} is full-alone by gate-plan: it can only be gated alone"
            )),
            "batch `{batch}`: {out}"
        );
        assert!(!out.contains("tree="), "batch `{batch}`: {out}");
    }
    // The batch as a whole decides, so no prefix of it can be planned.
    let (ok, out) = f.plan("1 2", Some(1));
    assert!(!ok, "{out}");
    let (ok, out) = f.plan("2 1", Some(1));
    assert!(ok, "the first member alone is full-shared: {out}");
    // A failed plan and an unknown tier are each fine alone.
    for batch in ["4", "5"] {
        let (ok, out) = f.plan(batch, None);
        assert!(ok, "batch `{batch}`: {out}");
        assert!(out.contains("full-alone, green in run"), "{out}");
    }
}

/// A batch holds at most four members, whatever their tiers.
#[cfg(unix)]
#[test]
fn a_batch_of_five_fails_the_plan() {
    let mut members = [(Some("quick"), Evidence::Smoke); 5];
    members[2] = (Some("full-shared"), Evidence::Shards(4));
    let f = PlanFixture::new("five", &members);
    let (ok, out) = f.plan("1 2 3 4 5", None);
    assert!(!ok, "{out}");
    assert!(
        out.contains("a batch holds at most 4 members; this one has 5"),
        "{out}"
    );
    assert!(!out.contains("tree="), "{out}");
    // Nor does a bisect leg of it, even a short one.
    let (ok, _) = f.plan("1 2 3 4 5", Some(2));
    assert!(!ok);
    let (ok, out) = f.plan("1 2 3 4", None);
    assert!(ok, "{out}");
}

/// Each member's evidence follows its tier: a `full-shared` member needs all
/// four shards green on its head (a smoke job, or three shards, is not
/// enough), and a `quick` member needs the smoke job.
#[cfg(unix)]
#[test]
fn a_shared_batch_keeps_each_members_evidence_rule() {
    let f = PlanFixture::new(
        "evidence",
        &[
            (Some("full-shared"), Evidence::Shards(4)),
            (Some("full-shared"), Evidence::Smoke),
            (Some("full-shared"), Evidence::Shards(3)),
            (Some("quick"), Evidence::Shards(4)),
            (Some("quick"), Evidence::Smoke),
        ],
    );
    for (batch, pr, tier) in [
        ("1 2", 2, "full-shared"),
        ("3 1", 3, "full-shared"),
        ("1 4", 4, "quick"),
    ] {
        let (ok, out) = f.plan(batch, None);
        assert!(!ok, "batch `{batch}` must fail: {out}");
        assert!(
            out.contains(&format!("PR #{pr} ({tier}) is not green on its head")),
            "batch `{batch}`: {out}"
        );
    }
    let (ok, out) = f.plan("5 1", None);
    assert!(ok, "{out}");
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
    assert!(qemu.contains("exec cargo neo-test --shard \"$SHARD/4\" --keep-going $rerun"));
    // The quick branch can only be taken by the quick shard value.
    assert!(qemu.contains("if [ \"$SHARD\" = quick ]; then"));

    let report = &ci[ci.find("\n  batch-report:\n").expect("batch-report")..];
    assert!(report.contains(
        "[ \"$MODE\" = full ] && [ \"$FULL\" = true ] && [ \"$k\" -eq 4 ] || green=false"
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
