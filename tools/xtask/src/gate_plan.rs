// SPDX-License-Identifier: MPL-2.0
//! `cargo xtask gate-plan` (OT-58): which gate tier a diff needs.
//!
//! - `quick`: the smoke job on the PR; any batch of up to four.
//! - `full-shared`: the 8 shards on the PR; it may share a batch of up to four
//!   with `quick` and other `full-shared` members.
//! - `full-alone`: the 8 shards on the PR, and a batch of one. This is the
//!   SMP/concurrency core (SMP_CORE_PATHS), the machinery that judges a run
//!   and the build environment (GATE_PATHS: the workflow, the scripts, the
//!   kernel's test harness, and all of xtask, this file included), a
//!   `kernel/` path on no list, and any failure to read the diff.
//!
//! Only code under test may share a batch, never the machinery that judges
//! it: a member that changes how scenarios run or how results are collected
//! could turn a batch-mate's regression green (#158's review, item 3).
//!
//! Spec: docs/THINK-2026-11-01-ot58-tiered-gate.md, section 2.3.

use std::path::Path;
use std::process::Command;

use super::{SMOKE_SCENARIOS, quick_tier_scenarios, select_test_scenarios, workspace_root};

/// THINK 2.3.1: a diff that only adds a new scenario (its feature in
/// kernel/Cargo.toml, its TestScenario block, and harness code gated on its
/// feature) keeps the quick tier. Off: any change to the harness or xtask
/// needs the full tier.
const SCENARIO_ONLY_EXCEPTION: bool = true;

/// What a diff needs (THINK section 2.3).
#[derive(Clone, Debug, PartialEq, Eq)]
enum GateTier {
    Quick,
    /// The full tier on the PR, and a batch it may share: nothing in the diff
    /// is in the SMP core or the gate's machinery. With the reasons.
    FullShared(Vec<String>),
    /// The full tier on this change alone, with the reasons.
    FullAlone(Vec<String>),
}

/// The class of one path. The order is the precedence when two lists hold the
/// same entry (a host test forbids that).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PathClass {
    /// SMP_CORE_PATHS: full-alone.
    SmpCore,
    /// GATE_PATHS: full-alone.
    Gate,
    /// SHARED_FULL_PATHS: full-shared.
    SharedFull,
    /// NON_CORE_PATHS: quick.
    NonCore,
}

/// The SMP/concurrency core (THINK 2.3 items 1-5): the full tier alone, never
/// in a shared batch. An entry ending in `/` is a directory. The longest
/// matching entry across the four lists decides, so a non-core file inside a
/// core directory (or a core file inside a non-core directory) is named
/// exactly. A host test pins this list: it may grow, and it must not shrink.
const SMP_CORE_PATHS: &[&str] = &[
    // 1. Scheduler, threads, kill, futex, wait.
    "kernel/src/sched/",
    // 2. Locks.
    "kernel/src/sync/",
    // 3. Memory: buddy/frame (CP-29), slab, heap, TLB shootdown, pmap.
    "kernel/src/mm/",
    // 4. Per-CPU, AP bring-up, entry paths, IPIs, timers, SMAP window, FPU.
    "kernel/src/arch/",
    "kernel/src/main.rs",
    "kernel/src/panic.rs",
    // 5. Cross-CPU work in other directories.
    "kernel/src/ai/par_matmul.rs",
    "kernel/src/ipc/",
    "kernel/src/watchdog.rs",
    "kernel/src/drivers/block/virtio_blk.rs",
    // OT-128 T0b (relay 778 F4): reads every CPU's ready bit and recorded
    // features, and the frame allocator under its lock, on a syscall path.
    "kernel/src/machine_report.rs",
];

/// The machinery that judges a run, and the build environment (THINK 2.3
/// items 6b and 7): the full tier alone. A shared batch would test its other
/// members with a changed judge, or build them in a changed environment.
const GATE_PATHS: &[&str] = &[
    // What plans and runs the gate.
    ".github/workflows/",
    "scripts/",
    // What runs each scenario and decides its result: the kernel's test
    // harness and xtask (the runner, the scenario table, the image builders,
    // and this plan). A scenario-only addition is the one exception, and it
    // is quick (SCENARIO_ONLY_EXCEPTION).
    "kernel/src/test_harness.rs",
    "kernel/src/test_harness_latency_oracle.rs",
    "kernel/src/test_harness_pipe.rs",
    "tools/xtask/",
    // The toolchain, the container, and how the kernel is built and linked.
    "rust-toolchain.toml",
    "Dockerfile",
    "docker-compose.yml",
    ".cargo/",
    "kernel/.cargo/",
    "kernel/build.rs",
    "kernel/linker.ld",
    "kernel/x86_64-neoplutarch.json",
];

/// Paths that need the full tier but may share a batch (THINK 2.3 item 6a):
/// workspace membership and dependencies. They are code under test: the
/// batch run builds and tests the composed tree on all 8 shards, and none of
/// them is cross-CPU kernel code or part of what judges the run.
/// `kernel/Cargo.toml` is special-cased in `classify_gate_tier` and belongs
/// to this class.
const SHARED_FULL_PATHS: &[&str] = &["Cargo.toml", "Cargo.lock"];

/// Paths under `kernel/` that may take the quick tier. Together with the
/// three lists above this covers every file under `kernel/` (a host test
/// checks); a `kernel/` path on no list is full-alone.
const NON_CORE_PATHS: &[&str] = &[
    "kernel/assets/",
    "kernel/src/acpi/",
    "kernel/src/ai/",
    "kernel/src/atrium/",
    "kernel/src/drivers/",
    "kernel/src/fs/",
    "kernel/src/init/",
    "kernel/src/loader/",
    "kernel/src/log/",
    "kernel/src/net/",
    "kernel/src/rng/",
    "kernel/src/scenario/",
    "kernel/src/boot_medium.rs",
    "kernel/src/boot_model_logic.rs",
    "kernel/src/boot_modules.rs",
    // #16 (L7.1): write-once TSC stamps and firmware-table reads; no lock,
    // scheduler or per-CPU state.
    "kernel/src/boot_time.rs",
    "kernel/src/boot_time_logic.rs",
    // OT-128 T0b: the record's layout and the CPUID/XCR0 decode, pure (the
    // runtime half, `machine_report.rs`, is SMP core).
    "kernel/src/machine_report_logic.rs",
    "kernel/src/errno.rs",
    "kernel/src/install_bundle_logic.rs",
    "kernel/src/install_ui_logic.rs",
    "kernel/src/installer.rs",
    "kernel/src/installer_ui.rs",
    "kernel/src/limine_file_logic.rs",
    "kernel/src/neofs_model.rs",
    "kernel/src/observability.rs",
    // OT-100 R3: the persistence area's pure decisions (host-tested).
    "kernel/src/persist_logic.rs",
    "kernel/src/user_fault_logic.rs",
    "kernel/src/watchdog_timeline_logic.rs",
    // Pure logic helpers inside the core directories.
    "kernel/src/sched/cap_graph_logic.rs",
    "kernel/src/sched/file_cap_logic.rs",
    "kernel/src/sched/gpu_compute_cap_logic.rs",
    "kernel/src/sched/gpu_submit_cap_logic.rs",
    "kernel/src/sched/handle_info_logic.rs",
    "kernel/src/sched/net_dial_cap_logic.rs",
    "kernel/src/sched/wait_any_logic.rs",
    "kernel/src/mm/hhdm_requirements.rs",
    "kernel/src/mm/inference_stack_logic.rs",
    "kernel/src/mm/mem_account_logic.rs",
    "kernel/src/mm/module_reclaim_logic.rs",
    "kernel/src/arch/x86_64/cpufreq.rs",
    "kernel/src/arch/x86_64/cpufreq_logic.rs",
    "kernel/src/arch/x86_64/ioapic_logic.rs",
    "kernel/src/arch/x86_64/lapic_timer_logic.rs",
    "kernel/src/arch/x86_64/pit.rs",
    "kernel/src/arch/x86_64/refclock.rs",
    "kernel/src/arch/x86_64/rtc.rs",
    "kernel/src/arch/x86_64/rtc_logic.rs",
];

/// How one path classifies: the class of the longest matching entry, or
/// `None` when it is on no list.
fn path_class(path: &str) -> Option<PathClass> {
    let longest = |list: &[&str]| {
        list.iter()
            .filter(|entry| {
                if entry.ends_with('/') {
                    path.starts_with(**entry)
                } else {
                    path == **entry
                }
            })
            .map(|e| e.len())
            .max()
    };
    // `max_by_key` keeps the last of equal keys, so the stricter class goes last.
    [
        (PathClass::NonCore, NON_CORE_PATHS),
        (PathClass::SharedFull, SHARED_FULL_PATHS),
        (PathClass::Gate, GATE_PATHS),
        (PathClass::SmpCore, SMP_CORE_PATHS),
    ]
    .into_iter()
    .filter_map(|(class, list)| longest(list).map(|len| (len, class)))
    .max_by_key(|(len, _)| *len)
    .map(|(_, class)| class)
}

/// One file's part of a `git diff -U0`: its path and its added and removed
/// lines (without the `+`/`-`), grouped by hunk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct FileDiff {
    path: String,
    hunks: Vec<Hunk>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Hunk {
    added: Vec<String>,
    removed: Vec<String>,
}

impl FileDiff {
    fn added(&self) -> impl Iterator<Item = &String> {
        self.hunks.iter().flat_map(|h| h.added.iter())
    }
    fn removes_anything(&self) -> bool {
        self.hunks.iter().any(|h| !h.removed.is_empty())
    }
}

/// Parse `git diff --no-color -U0 --no-renames` output. `---`/`+++` are file
/// headers only between `diff --git` and the file's first `@@`, so a removed
/// line whose text starts with `-- ` is not taken for one. A deleted file's
/// path is its old path; every other file's is its new path. Header paths are
/// decoded from git's quoting (`header_path`); one that can't be is kept raw,
/// and `git_diff_files_in` then refuses the diff.
fn parse_unified_diff(diff: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut in_header = false;
    let mut old_path = String::new();
    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            in_header = true;
            old_path.clear();
            // Fallback for a binary or mode-only change, which has no `+++`.
            let path = match rest.rfind(" \"b/") {
                Some(i) if rest.ends_with('"') => header_path(&rest[i + 1..], "b/"),
                _ => rest.rsplit(" b/").next().unwrap_or_default().to_string(),
            };
            files.push(FileDiff {
                path,
                hunks: Vec::new(),
            });
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if line.starts_with("@@") {
            in_header = false;
            file.hunks.push(Hunk::default());
        } else if in_header {
            if let Some(p) = line.strip_prefix("--- ") {
                old_path = header_path(p, "a/");
            } else if let Some(p) = line.strip_prefix("+++ ") {
                file.path = if p == "/dev/null" {
                    old_path.clone()
                } else {
                    header_path(p, "b/")
                };
            }
        } else if let Some(hunk) = file.hunks.last_mut() {
            if let Some(a) = line.strip_prefix('+') {
                hunk.added.push(a.to_string());
            } else if let Some(r) = line.strip_prefix('-') {
                hunk.removed.push(r.to_string());
            }
        }
    }
    files
}

/// A `---`/`+++` (or `diff --git`) path as git wrote it, without its `a/` or
/// `b/` prefix. git ends a path that holds a space with a tab, and C-quotes a
/// path with a byte outside printable ASCII (`"b/caf\303\251.rs"`). A quoted
/// path that doesn't decode to UTF-8 is returned as written.
fn header_path(p: &str, prefix: &str) -> String {
    let p = p.strip_suffix('\t').unwrap_or(p);
    let p = match p.strip_prefix('"').and_then(|q| q.strip_suffix('"')) {
        Some(q) => match c_unquote(q) {
            Some(u) => u,
            None => return p.to_string(),
        },
        None => p.to_string(),
    };
    match p.strip_prefix(prefix) {
        Some(rest) => rest.to_string(),
        None => p,
    }
}

/// The inside of a git C-quoted path: `\\`, `\"`, `\a \b \t \n \v \f \r`
/// and three-digit octal bytes. `None` for an escape git doesn't write, or bytes
/// that aren't UTF-8.
fn c_unquote(q: &str) -> Option<String> {
    let mut out = Vec::with_capacity(q.len());
    let mut bytes = q.bytes();
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        let e = bytes.next()?;
        out.push(match e {
            b'\\' => b'\\',
            b'"' => b'"',
            b'a' => 0x07,
            b'b' => 0x08,
            b't' => b'\t',
            b'n' => b'\n',
            b'v' => 0x0b,
            b'f' => 0x0c,
            b'r' => b'\r',
            b'0'..=b'3' => {
                let mut v = u32::from(e - b'0');
                for _ in 0..2 {
                    let d = bytes.next()?;
                    if !(b'0'..=b'7').contains(&d) {
                        return None;
                    }
                    v = v * 8 + u32::from(d - b'0');
                }
                u8::try_from(v).ok()?
            }
            _ => return None,
        });
    }
    String::from_utf8(out).ok()
}

fn is_comment_or_blank(line: &str) -> bool {
    let t = line.trim();
    t.is_empty() || t.starts_with("//") || t.starts_with('#') && !t.starts_with("#[")
}

/// The `neo-test-*` features a kernel/Cargo.toml diff adds, if every changed
/// line there is such an addition (or a comment); `None` otherwise.
fn cargo_toml_test_feature_additions(file: &FileDiff) -> Option<Vec<String>> {
    if file.removes_anything() {
        return None;
    }
    let mut features = Vec::new();
    for line in file.added() {
        if is_comment_or_blank(line) {
            continue;
        }
        let (name, rest) = line.split_once('=')?;
        let name = name.trim();
        if !name.starts_with("neo-test-")
            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            || !rest.trim().starts_with('[')
        {
            return None;
        }
        features.push(name.to_string());
    }
    Some(features)
}

/// THINK 2.3.1 for test_harness.rs: only added lines, each a feature-list arm
/// for a new feature, a comment, or inside an item opened by
/// `#[cfg(feature = "<new>")]` (tracked by brace depth within each hunk).
fn harness_diff_is_scenario_only(file: &FileDiff, new_features: &[String]) -> bool {
    if file.removes_anything() || new_features.is_empty() {
        return false;
    }
    let is_new = |line: &str, prefix: &str, suffix: &str| {
        new_features
            .iter()
            .any(|f| line == format!("{prefix}{f}{suffix}"))
    };
    for hunk in &file.hunks {
        let mut gated = false;
        let mut depth: i64 = 0;
        for line in &hunk.added {
            let t = line.trim();
            if gated {
                depth += t.matches('{').count() as i64 - t.matches('}').count() as i64;
                if depth <= 0 && (t.ends_with(';') || t.ends_with('}') || t.ends_with(',')) {
                    gated = false;
                    depth = 0;
                }
                continue;
            }
            if is_comment_or_blank(t) || is_new(t, "feature = \"", "\",") {
                continue;
            }
            if is_new(t, "#[cfg(feature = \"", "\")]") {
                gated = true;
                depth = 0;
                continue;
            }
            return false;
        }
        if gated {
            return false;
        }
    }
    true
}

/// THINK 2.3.1 for xtask's main.rs: only added lines, forming whole
/// `TestScenario { … }` blocks (in any alignment the diff picked) whose
/// feature is a new one.
fn xtask_diff_is_scenario_only(file: &FileDiff, new_features: &[String]) -> bool {
    if file.removes_anything() || new_features.is_empty() {
        return false;
    }
    let mut opens = 0;
    let mut closes = 0;
    let mut new_feature_lines = 0;
    for line in file.added() {
        let t = line.trim();
        if is_comment_or_blank(t) {
            continue;
        }
        if t == "TestScenario {" {
            opens += 1;
        } else if t == "}," {
            closes += 1;
        } else if let Some(f) = t
            .strip_prefix("feature: \"")
            .and_then(|r| r.strip_suffix("\","))
        {
            if !new_features.iter().any(|n| n == f) {
                return false;
            }
            new_feature_lines += 1;
        } else if !(t.starts_with("name: \"")
            || t.starts_with("user_feature: ")
            || t.starts_with("ignored: ")
            || t.starts_with("limine_kaslr: "))
        {
            return false;
        }
    }
    opens > 0 && opens == closes && new_feature_lines == opens
}

/// Decide the tier from a parsed diff (THINK 2.3). Fail safe: a `kernel/` path
/// on no list is full-alone, and one full-alone path makes the whole diff
/// full-alone, whatever else it holds.
fn classify_gate_tier(files: &[FileDiff]) -> GateTier {
    let new_features = files
        .iter()
        .find(|f| f.path == "kernel/Cargo.toml")
        .map(cargo_toml_test_feature_additions);
    let mut reasons = Vec::new();
    let mut alone = false;
    for file in files {
        let path = file.path.as_str();
        if path == "kernel/Cargo.toml" {
            if !matches!(new_features, Some(Some(_))) {
                reasons.push(format!(
                    "build configuration {path} (changes beyond adding neo-test-* features)"
                ));
            }
            continue;
        }
        let scenario_only = SCENARIO_ONLY_EXCEPTION
            && match (&new_features, path) {
                (Some(Some(new)), "kernel/src/test_harness.rs") => {
                    harness_diff_is_scenario_only(file, new)
                }
                (Some(Some(new)), "tools/xtask/src/main.rs") => {
                    xtask_diff_is_scenario_only(file, new)
                }
                _ => false,
            };
        if scenario_only {
            continue;
        }
        match path_class(path) {
            Some(PathClass::SmpCore) => {
                alone = true;
                reasons.push(format!("core path {path}"));
            }
            Some(PathClass::Gate) => {
                alone = true;
                reasons.push(format!("gate machinery {path}"));
            }
            Some(PathClass::SharedFull) => reasons.push(format!("full-tier path {path}")),
            Some(PathClass::NonCore) => {}
            None if path.starts_with("kernel/") => {
                alone = true;
                reasons.push(format!("unclassified path {path}"));
            }
            None => {}
        }
    }
    if reasons.is_empty() {
        GateTier::Quick
    } else if alone {
        GateTier::FullAlone(reasons)
    } else {
        GateTier::FullShared(reasons)
    }
}

/// `git <args>` in `dir`; its stdout as bytes.
fn git_bytes_in(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| format!("git {}: {e}", args.join(" ")))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

/// `base...head`, parsed.
fn git_diff_files(base: &str, head: &str) -> Result<Vec<FileDiff>, String> {
    git_diff_files_in(&workspace_root(), base, head)
}

/// `base...head` in the repository at `dir`, parsed.
///
/// Paths and content are read apart, so that only content is ever lossy:
/// - **Paths** come from `git diff --name-only -z`, NUL-separated and never
///   quoted. A path that isn't UTF-8 is an error, which `gate-plan` turns into
///   full-alone. Each parsed file's header path must equal its path there, in
///   order, or the diff is refused the same way, so a path the header parser
///   misreads can never be classified.
/// - **Content** is the `-U0` diff with `core.quotePath` forced on, so every
///   header line is ASCII. It's decoded lossily (`diff_text`): a vendored file
///   need not be UTF-8, and a strict decode sent every such PR to full-alone
///   ("invalid utf-8 sequence"; OT-61 S0, #123).
fn git_diff_files_in(dir: &Path, base: &str, head: &str) -> Result<Vec<FileDiff>, String> {
    let range = format!("{base}...{head}");
    let quoted = ["-c", "core.quotePath=true"];
    let names = git_bytes_in(
        dir,
        &[
            &quoted[..],
            &["diff", "--no-renames", "--name-only", "-z", &range],
        ]
        .concat(),
    )?;
    let paths = names
        .split(|&b| b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| {
            String::from_utf8(p.to_vec())
                .map_err(|_| format!("path isn't UTF-8: {}", String::from_utf8_lossy(p)))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let diff = git_bytes_in(
        dir,
        &[
            &quoted[..],
            &["diff", "--no-color", "-U0", "--no-renames", &range],
        ]
        .concat(),
    )?;
    let files = parse_unified_diff(&diff_text(&diff));
    if files.len() != paths.len() {
        return Err(format!(
            "the diff has {} files, --name-only lists {}",
            files.len(),
            paths.len()
        ));
    }
    for (f, p) in files.iter().zip(&paths) {
        if &f.path != p {
            return Err(format!("header path {:?} isn't {p:?}", f.path));
        }
    }
    Ok(files)
}

/// A diff's bytes as text. Bytes that aren't UTF-8 become U+FFFD in that
/// line's text only. Header lines are ASCII (`core.quotePath` is on), and the
/// plan reads added lines only for scenario and feature names, which are ASCII.
fn diff_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The added lines of `base...HEAD`.
pub(crate) fn git_diff_added_lines(base: &str) -> Result<Vec<String>, String> {
    Ok(git_diff_files(base, "HEAD")?
        .iter()
        .flat_map(|f| f.added().cloned().collect::<Vec<_>>())
        .collect())
}

/// `cargo xtask gate-plan --base REF [--head REF]`: print `tier=quick`,
/// `tier=full-shared` or `tier=full-alone` with its reasons, the non-smoke scenarios the quick tier adds, and those the
/// diff names that go to the full tier only, as one-line `key=value` lines for
/// `$GITHUB_OUTPUT`. Any git failure (no merge base, a shallow fetch) gives
/// `full-alone`, never `quick`.
pub(crate) fn cmd_gate_plan(args: &[String]) -> Result<(), String> {
    let usage = || "usage: cargo xtask gate-plan --base REF [--head REF]".to_string();
    let (base, head) = match args {
        [b, base] if b == "--base" => (base.clone(), "HEAD".to_string()),
        [b, base, h, head] if b == "--base" && h == "--head" => (base.clone(), head.clone()),
        _ => return Err(usage()),
    };
    let (tier, changed, full_only) = match git_diff_files(&base, &head) {
        Ok(files) => {
            let added: Vec<String> = files.iter().flat_map(|f| f.added().cloned()).collect();
            let suite = select_test_scenarios(&[], false, false)?;
            let (quick, full_only) = quick_tier_scenarios(&suite, &added);
            let changed: Vec<&str> = quick
                .iter()
                .map(|s| s.name)
                .filter(|n| !SMOKE_SCENARIOS.contains(n))
                .collect();
            (classify_gate_tier(&files), changed, full_only)
        }
        Err(e) => (
            GateTier::FullAlone(vec![format!("diff unavailable: {e}")]),
            Vec::new(),
            Vec::new(),
        ),
    };
    print!("{}", gate_plan_output(&tier, &changed, &full_only));
    if let GateTier::FullShared(reasons) | GateTier::FullAlone(reasons) = &tier {
        for r in reasons {
            eprintln!("[xtask] gate-plan: {r}");
        }
    }
    Ok(())
}

/// `key=value` lines for `$GITHUB_OUTPUT`, one line each: any newline in a
/// reason (a git error) is flattened.
fn gate_plan_output(tier: &GateTier, changed: &[&str], full_only: &[&str]) -> String {
    let mut out = String::new();
    match tier {
        GateTier::Quick => out.push_str("tier=quick\n"),
        GateTier::FullShared(reasons) | GateTier::FullAlone(reasons) => {
            let flat: Vec<String> = reasons
                .iter()
                .map(|r| r.split_whitespace().collect::<Vec<_>>().join(" "))
                .collect();
            out.push_str(if matches!(tier, GateTier::FullShared(_)) {
                "tier=full-shared\n"
            } else {
                "tier=full-alone\n"
            });
            out.push_str(&format!("reasons={}\n", flat.join("; ")));
        }
    }
    out.push_str(&format!("changed_scenarios={}\n", changed.join(" ")));
    out.push_str(&format!("changed_full_only={}\n", full_only.join(" ")));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// OT-58 S1 fail-safe (THINK 2.3, "totality"): every file under `kernel/`
    /// is on one of the four lists, and every listed path exists.
    #[test]
    fn gate_plan_classifies_every_kernel_file() {
        let root = workspace_root();
        let mut stack = vec![root.join("kernel")];
        let mut seen = 0;
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    if path.file_name().is_some_and(|n| n == "target") {
                        continue;
                    }
                    stack.push(path);
                    continue;
                }
                let rel = path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if rel == "kernel/Cargo.toml" {
                    continue; // special-cased by classify_gate_tier
                }
                assert!(
                    path_class(&rel).is_some(),
                    "`{rel}` is on none of the path lists: classify it"
                );
                seen += 1;
            }
        }
        assert!(seen > 250, "walked only {seen} files");
        for path in all_listed_paths() {
            assert!(
                root.join(path).exists(),
                "listed path `{path}` does not exist"
            );
        }
    }

    fn all_listed_paths() -> impl Iterator<Item = &'static str> {
        SMP_CORE_PATHS
            .iter()
            .chain(GATE_PATHS)
            .chain(SHARED_FULL_PATHS)
            .chain(NON_CORE_PATHS)
            .copied()
    }

    /// The SMP/concurrency core as it stood before `full-shared` existed
    /// (CORE_PATHS items 1-5 at main 496541bf4). Sharing must never move one
    /// of these out of full-alone: an entry may be added here and to
    /// SMP_CORE_PATHS, and none may be removed.
    const SMP_CORE_PINNED: &[&str] = &[
        "kernel/src/sched/",
        "kernel/src/sync/",
        "kernel/src/mm/",
        "kernel/src/arch/",
        "kernel/src/main.rs",
        "kernel/src/panic.rs",
        "kernel/src/ai/par_matmul.rs",
        "kernel/src/ipc/",
        "kernel/src/watchdog.rs",
        "kernel/src/drivers/block/virtio_blk.rs",
    ];

    /// The SMP core did not shrink: every pinned entry is still listed, no
    /// entry is on two lists, and neither of the two new lists reaches inside
    /// an SMP-core directory (a longer entry there would carve a file out).
    #[test]
    fn the_smp_core_class_did_not_shrink() {
        for pinned in SMP_CORE_PINNED {
            assert!(
                SMP_CORE_PATHS.contains(pinned),
                "`{pinned}` left SMP_CORE_PATHS"
            );
            assert_eq!(path_class(pinned), Some(PathClass::SmpCore), "{pinned}");
        }
        let all: Vec<&str> = all_listed_paths().collect();
        for (i, a) in all.iter().enumerate() {
            assert!(!all[i + 1..].contains(a), "`{a}` is listed twice");
        }
        for entry in GATE_PATHS.iter().chain(SHARED_FULL_PATHS) {
            for core in SMP_CORE_PATHS.iter().filter(|c| c.ends_with('/')) {
                assert!(
                    !entry.starts_with(core),
                    "`{entry}` would take a path out of the SMP core `{core}`"
                );
            }
        }
        // A file in each SMP-core entry, classified through the whole plan.
        for path in [
            "kernel/src/sched/scheduler.rs",
            "kernel/src/sched/futex.rs",
            "kernel/src/sync/new_lock.rs",
            "kernel/src/mm/frame.rs",
            "kernel/src/arch/x86_64/smp.rs",
            "kernel/src/main.rs",
            "kernel/src/panic.rs",
            "kernel/src/ai/par_matmul.rs",
            "kernel/src/ipc/mod.rs",
            "kernel/src/watchdog.rs",
            "kernel/src/drivers/block/virtio_blk.rs",
        ] {
            assert_eq!(
                classify_gate_tier(&[file(path, &["x"], &[])]),
                GateTier::FullAlone(vec![format!("core path {path}")])
            );
        }
    }

    #[test]
    fn gate_plan_path_classes() {
        use PathClass::{Gate, NonCore, SharedFull, SmpCore};
        let class = path_class;
        // Core directories, with longer non-core entries inside them.
        assert_eq!(class("kernel/src/sched/scheduler.rs"), Some(SmpCore));
        assert_eq!(class("kernel/src/sched/wake_trace.rs"), Some(SmpCore));
        assert_eq!(class("kernel/src/sched/wait_any_logic.rs"), Some(NonCore));
        assert_eq!(class("kernel/src/mm/frame.rs"), Some(SmpCore));
        assert_eq!(class("kernel/src/mm/mem_account_logic.rs"), Some(NonCore));
        assert_eq!(class("kernel/src/arch/x86_64/gdt.rs"), Some(SmpCore));
        assert_eq!(class("kernel/src/arch/x86_64/rtc.rs"), Some(NonCore));
        // A core file inside a non-core directory.
        assert_eq!(
            class("kernel/src/drivers/block/virtio_blk.rs"),
            Some(SmpCore)
        );
        assert_eq!(class("kernel/src/drivers/block/nvme.rs"), Some(NonCore));
        assert_eq!(class("kernel/src/ai/par_matmul.rs"), Some(SmpCore));
        assert_eq!(class("kernel/src/ai/generate.rs"), Some(NonCore));
        // OT-128 T0b (relay 778 F4): the runtime measurements are SMP core,
        // their pure record and decode aren't.
        assert_eq!(class("kernel/src/machine_report.rs"), Some(SmpCore));
        assert_eq!(class("kernel/src/machine_report_logic.rs"), Some(NonCore));
        // What judges a run, and the build environment: alone.
        assert_eq!(class("kernel/src/test_harness.rs"), Some(Gate));
        assert_eq!(class("kernel/src/test_harness_pipe.rs"), Some(Gate));
        assert_eq!(
            class("kernel/src/test_harness_latency_oracle.rs"),
            Some(Gate)
        );
        assert_eq!(class("tools/xtask/src/main.rs"), Some(Gate));
        assert_eq!(class("tools/xtask/src/vendor_verify.rs"), Some(Gate));
        assert_eq!(class("tools/xtask/src/login_scenarios.rs"), Some(Gate));
        assert_eq!(class("tools/xtask/data/hosted-timings.tsv"), Some(Gate));
        assert_eq!(class("tools/xtask/Cargo.toml"), Some(Gate));
        assert_eq!(class(".github/workflows/ci.yml"), Some(Gate));
        assert_eq!(class("scripts/worker-close-gate.sh"), Some(Gate));
        assert_eq!(class("scripts/batch-plan.sh"), Some(Gate));
        assert_eq!(class("tools/xtask/src/gate_plan.rs"), Some(Gate));
        assert_eq!(class("tools/xtask/src/batch_scripts_tests.rs"), Some(Gate));
        assert_eq!(class("rust-toolchain.toml"), Some(Gate));
        assert_eq!(class("Dockerfile"), Some(Gate));
        assert_eq!(class("docker-compose.yml"), Some(Gate));
        assert_eq!(class(".cargo/config.toml"), Some(Gate));
        assert_eq!(class("kernel/.cargo/config.toml"), Some(Gate));
        assert_eq!(class("kernel/build.rs"), Some(Gate));
        assert_eq!(class("kernel/linker.ld"), Some(Gate));
        assert_eq!(class("kernel/x86_64-neoplutarch.json"), Some(Gate));
        // The full tier, shareable.
        assert_eq!(class("Cargo.toml"), Some(SharedFull));
        assert_eq!(class("Cargo.lock"), Some(SharedFull));
        // Another tool's manifest is not the root one.
        assert_eq!(class("tools/rng-logic-tests/Cargo.toml"), None);
        // Outside kernel/, unlisted is quick; inside, unlisted is unknown.
        assert_eq!(class("userland/neo-init/src/main.rs"), None);
        assert_eq!(class("kernel/src/brand_new_dir/x.rs"), None);
        // A workspace member's own manifest is not the root one.
        assert_eq!(class("userland/neo-init/Cargo.toml"), None);
    }

    /// The tier for one fixture diff per path class, and for mixes: one
    /// full-alone path makes the diff full-alone, wherever it sits.
    #[test]
    fn gate_plan_tier_for_each_path_class() {
        let one = |path: &str| file(path, &["x"], &["y"]);
        let tier =
            |paths: &[&str]| classify_gate_tier(&paths.iter().map(|p| one(p)).collect::<Vec<_>>());
        let shared = |reasons: &[&str]| {
            GateTier::FullShared(reasons.iter().map(|r| r.to_string()).collect())
        };
        let alone =
            |reasons: &[&str]| GateTier::FullAlone(reasons.iter().map(|r| r.to_string()).collect());

        // Quick: non-core kernel, userland, vendored code, docs.
        assert_eq!(
            tier(&[
                "kernel/src/fs/mod.rs",
                "userland/arthur/src/main.rs",
                "third_party/x/src/lib.rs",
                "docs/x.md",
            ]),
            GateTier::Quick
        );
        // Full-shared: each shareable class on its own, then together.
        assert_eq!(
            tier(&["Cargo.lock"]),
            shared(&["full-tier path Cargo.lock"])
        );
        assert_eq!(
            tier(&["Cargo.toml"]),
            shared(&["full-tier path Cargo.toml"])
        );
        assert_eq!(
            tier(&["kernel/Cargo.toml"]),
            shared(&[
                "build configuration kernel/Cargo.toml (changes beyond adding neo-test-* features)"
            ])
        );
        assert_eq!(
            tier(&[
                "kernel/src/fs/mod.rs",
                "Cargo.lock",
                "Cargo.toml",
                "kernel/Cargo.toml",
                "userland/arthur/src/main.rs",
            ]),
            shared(&[
                "full-tier path Cargo.lock",
                "full-tier path Cargo.toml",
                "build configuration kernel/Cargo.toml (changes beyond adding neo-test-* features)",
            ])
        );
        // Full-alone: the SMP core, the gate, and a kernel path on no list.
        assert_eq!(
            tier(&["kernel/src/sched/scheduler.rs"]),
            alone(&["core path kernel/src/sched/scheduler.rs"])
        );
        for gate in [
            ".github/workflows/ci.yml",
            "scripts/batch-plan.sh",
            // The machinery that judges a run never shares a batch (#158's
            // review, item 3): the kernel's harness, and every part of xtask.
            "kernel/src/test_harness.rs",
            "kernel/src/test_harness_latency_oracle.rs",
            "kernel/src/test_harness_pipe.rs",
            "tools/xtask/src/main.rs",
            "tools/xtask/src/login_scenarios.rs",
            "tools/xtask/src/qmp.rs",
            "tools/xtask/src/gate_plan.rs",
            "tools/xtask/src/batch_scripts_tests.rs",
            "tools/xtask/Cargo.toml",
            "rust-toolchain.toml",
            "Dockerfile",
            "kernel/linker.ld",
        ] {
            assert_eq!(tier(&[gate]), alone(&[&format!("gate machinery {gate}")]));
        }
        assert_eq!(
            tier(&["kernel/src/brand_new/x.rs"]),
            alone(&["unclassified path kernel/src/brand_new/x.rs"])
        );
        // Mixed: one SMP-core path among shareable ones, in each position.
        // The same for a harness path and for an xtask path.
        let shareable = ["Cargo.lock", "Cargo.toml", "kernel/Cargo.toml"];
        for alone_path in [
            "kernel/src/sync/spinlock.rs",
            "kernel/src/test_harness.rs",
            "tools/xtask/src/main.rs",
        ] {
            for at in 0..=shareable.len() {
                let mut paths = shareable.to_vec();
                paths.insert(at, alone_path);
                assert!(
                    matches!(tier(&paths), GateTier::FullAlone(_)),
                    "{alone_path} at {at}"
                );
            }
        }
        // Mixed: a gate path, or an unclassifiable one, among shareable ones.
        assert_eq!(
            tier(&["Cargo.lock", "scripts/batch-plan.sh"]),
            alone(&[
                "full-tier path Cargo.lock",
                "gate machinery scripts/batch-plan.sh"
            ])
        );
        assert_eq!(
            tier(&["kernel/src/brand_new/x.rs", "Cargo.toml"]),
            alone(&[
                "unclassified path kernel/src/brand_new/x.rs",
                "full-tier path Cargo.toml",
            ])
        );
    }

    fn file(path: &str, added: &[&str], removed: &[&str]) -> FileDiff {
        FileDiff {
            path: path.to_string(),
            hunks: vec![Hunk {
                added: added.iter().map(|s| s.to_string()).collect(),
                removed: removed.iter().map(|s| s.to_string()).collect(),
            }],
        }
    }

    #[test]
    fn parse_unified_diff_reads_paths_hunks_and_dash_lines() {
        let diff = "diff --git a/docs/a.md b/docs/a.md\n\
                    index 1..2 100644\n\
                    --- a/docs/a.md\n\
                    +++ b/docs/a.md\n\
                    @@ -3 +3 @@\n\
                    --- an old line that began with two dashes\n\
                    ++++ a new line that began with three pluses\n\
                    @@ -9,0 +10 @@\n\
                    +x\n\
                    diff --git a/kernel/src/gone.rs b/kernel/src/gone.rs\n\
                    deleted file mode 100644\n\
                    --- a/kernel/src/gone.rs\n\
                    +++ /dev/null\n\
                    @@ -1 +0,0 @@\n\
                    -fn f() {}\n\
                    diff --git a/blob.png b/blob.png\n\
                    Binary files a/blob.png and b/blob.png differ\n";
        let files = parse_unified_diff(diff);
        assert_eq!(
            files,
            vec![
                FileDiff {
                    path: "docs/a.md".into(),
                    hunks: vec![
                        Hunk {
                            added: vec!["+++ a new line that began with three pluses".into()],
                            removed: vec!["-- an old line that began with two dashes".into()],
                        },
                        Hunk {
                            added: vec!["x".into()],
                            removed: vec![]
                        },
                    ],
                },
                FileDiff {
                    path: "kernel/src/gone.rs".into(),
                    hunks: vec![Hunk {
                        added: vec![],
                        removed: vec!["fn f() {}".into()]
                    }],
                },
                FileDiff {
                    path: "blob.png".into(),
                    hunks: vec![]
                },
            ]
        );
    }

    /// A hunk that isn't UTF-8 (a vendored binary-ish file) doesn't lose the
    /// diff: the files around it are read, and only its own line changes
    /// (U+FFFD for the bad bytes).
    #[test]
    fn parse_unified_diff_reads_past_a_non_utf8_hunk() {
        let mut bytes = b"diff --git a/third_party/x/data.bin b/third_party/x/data.bin\n\
                          --- a/third_party/x/data.bin\n\
                          +++ b/third_party/x/data.bin\n\
                          @@ -0,0 +1 @@\n\
                          +ok "
            .to_vec();
        bytes.extend_from_slice(&[0xff, 0xfe, b'\n']);
        bytes.extend_from_slice(
            b"diff --git a/kernel/src/k.rs b/kernel/src/k.rs\n\
              --- a/kernel/src/k.rs\n\
              +++ b/kernel/src/k.rs\n\
              @@ -0,0 +1 @@\n\
              +fn k() {}\n",
        );
        assert!(
            String::from_utf8(bytes.clone()).is_err(),
            "the fixture isn't UTF-8"
        );
        let files = parse_unified_diff(&diff_text(&bytes));
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["third_party/x/data.bin", "kernel/src/k.rs"]);
        assert_eq!(
            files[0].hunks[0].added,
            vec!["ok \u{fffd}\u{fffd}".to_string()]
        );
        assert_eq!(files[1].hunks[0].added, vec!["fn k() {}".to_string()]);
    }

    /// A throwaway git repository with one base commit; `commit` adds files
    /// (path bytes, content bytes) on top and returns the base.
    struct TempRepo(PathBuf);

    impl TempRepo {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "gate-plan-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let r = TempRepo(dir);
            r.git(&["init", "-q"]);
            fs::write(r.0.join("README.md"), "base\n").unwrap();
            r.git(&["add", "."]);
            r.git(&["commit", "-q", "-m", "base"]);
            r
        }

        fn git(&self, args: &[&str]) -> String {
            let st = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .current_dir(&self.0)
                .output()
                .unwrap();
            assert!(
                st.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&st.stderr)
            );
            String::from_utf8_lossy(&st.stdout).trim().to_string()
        }

        #[cfg(unix)]
        fn commit(&self, files: &[(&[u8], &[u8])]) -> String {
            use std::os::unix::ffi::OsStrExt;
            let base = self.git(&["rev-parse", "HEAD"]);
            for (path, content) in files {
                let p = self.0.join(std::ffi::OsStr::from_bytes(path));
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(p, content).unwrap();
            }
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", "change"]);
            base
        }

        fn diff(&self, base: &str) -> Result<Vec<FileDiff>, String> {
            git_diff_files_in(&self.0, base, "HEAD")
        }
    }

    impl Drop for TempRepo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The failure itself, end to end: a real `git diff` over a commit that
    /// adds a file that isn't UTF-8. Before, `gate-plan` read this as "diff
    /// unavailable: ... invalid utf-8 sequence" and went full-alone.
    #[cfg(unix)]
    #[test]
    fn git_diff_files_reads_a_commit_that_adds_non_utf8_bytes() {
        let repo = TempRepo::new("latin1");
        let base = repo.commit(&[
            (b"third_party/x/latin1.txt", b"caf\xe9\n"),
            (b"README.md", b"base\nmore\n"),
        ]);
        let files = repo.diff(&base).expect("the diff is read");
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["README.md", "third_party/x/latin1.txt"]);
    }

    /// #124's review, item 2: a core file with a non-ASCII name (git quotes
    /// it) beside a Latin-1 vendored file. Before the path fix, the quoted
    /// path matched no core directory and the plan said Quick.
    #[cfg(unix)]
    #[test]
    fn a_quoted_core_path_beside_non_utf8_content_is_full_alone() {
        let repo = TempRepo::new("mixed");
        let base = repo.commit(&[
            (
                "kernel/src/sched/café.rs".as_bytes(),
                b"pub fn scheduling_change() {}\n",
            ),
            (b"third_party/x/latin1.txt", b"caf\xe9\n"),
        ]);
        let files = repo.diff(&base).expect("the diff is read");
        assert_eq!(files[0].path, "kernel/src/sched/café.rs");
        assert_eq!(
            classify_gate_tier(&files),
            GateTier::FullAlone(vec!["core path kernel/src/sched/café.rs".into()])
        );
    }

    /// Exact paths: one with a space (git ends its header path with a tab),
    /// one non-ASCII, and one with a quote and a backslash (C-escaped), each
    /// with content that isn't UTF-8.
    #[cfg(unix)]
    #[test]
    fn git_diff_files_returns_exact_spaced_and_quoted_paths() {
        let repo = TempRepo::new("paths");
        let names = [
            "kernel/src/sched/name space.rs",
            "kernel/src/sched/naïve.rs",
            "docs/a \"q\" b\\c.md",
        ];
        let files: Vec<(&[u8], &[u8])> = names
            .iter()
            .map(|n| (n.as_bytes(), &b"// caf\xe9\n"[..]))
            .collect();
        let base = repo.commit(&files);
        let got = repo.diff(&base).expect("the diff is read");
        let mut paths: Vec<&str> = got.iter().map(|f| f.path.as_str()).collect();
        paths.sort();
        let mut want = names.to_vec();
        want.sort();
        assert_eq!(paths, want);
        assert!(got.iter().all(|f| f.hunks[0].added == ["// caf\u{fffd}"]));
    }

    /// A path whose bytes aren't UTF-8 can't be named exactly, so the diff is
    /// refused, and `gate-plan` takes full-alone ("diff unavailable").
    #[cfg(unix)]
    #[test]
    fn a_non_utf8_path_refuses_the_diff() {
        let repo = TempRepo::new("badpath");
        let base = repo.commit(&[(b"kernel/src/sched/caf\xe9.rs", b"// x\n")]);
        let err = repo.diff(&base).expect_err("a non-UTF-8 path is refused");
        assert!(err.contains("isn't UTF-8"), "{err}");
    }

    /// git's C-quoting, decoded; escapes git doesn't write, and octal bytes
    /// that aren't UTF-8, are refused.
    #[test]
    fn header_path_decodes_git_quoting() {
        assert_eq!(header_path("b/plain.rs", "b/"), "plain.rs");
        assert_eq!(header_path("b/name space.rs\t", "b/"), "name space.rs");
        assert_eq!(header_path(r#""b/caf\303\251.rs""#, "b/"), "café.rs");
        assert_eq!(
            header_path(r#""a/x \"q\" \\ \t.rs""#, "a/"),
            "x \"q\" \\ \t.rs"
        );
        assert_eq!(c_unquote(r"caf\351"), None);
        assert_eq!(c_unquote(r"\q"), None);
        assert_eq!(c_unquote(r"\40"), None);
    }

    /// THINK 2.3: the tier for fixture diffs, including the scenario-only
    /// exception (2.3.1) and its near-misses.
    #[test]
    fn gate_plan_tier_for_fixture_diffs() {
        let quick = |files: &[FileDiff]| classify_gate_tier(files) == GateTier::Quick;
        // Non-core kernel, userland, docs.
        assert!(quick(&[
            file("kernel/src/fs/mod.rs", &["x"], &["y"]),
            file("userland/neo-init/src/main.rs", &["x"], &[]),
            file("docs/x.md", &["x"], &[]),
        ]));
        // Core paths, unknown kernel paths, build configuration.
        assert_eq!(
            classify_gate_tier(&[file("kernel/src/arch/x86_64/syscall.rs", &["x"], &[])]),
            GateTier::FullAlone(vec!["core path kernel/src/arch/x86_64/syscall.rs".into()])
        );
        assert_eq!(
            classify_gate_tier(&[file("kernel/src/brand_new/x.rs", &["x"], &[])]),
            GateTier::FullAlone(vec!["unclassified path kernel/src/brand_new/x.rs".into()])
        );
        let shared =
            |files: &[FileDiff]| matches!(classify_gate_tier(files), GateTier::FullShared(_));
        assert!(shared(&[file(
            "kernel/Cargo.toml",
            &["default = [\"a\"]"],
            &["default = []"]
        )]));
        assert!(shared(&[file(
            "kernel/Cargo.toml",
            &["lapic-timer = []"],
            &[]
        )]));

        // A #13-shaped new scenario: the feature, the xtask block, gated harness code.
        let cargo = file(
            "kernel/Cargo.toml",
            &[
                "# a comment",
                "neo-test-shiny = [\"neo-test\", \"browser-runtime\"]",
            ],
            &[],
        );
        let xtask = file(
            "tools/xtask/src/main.rs",
            &[
                "    TestScenario {",
                "        // what it proves",
                "        name: \"shiny\",",
                "        feature: \"neo-test-shiny\",",
                "        user_feature: Some(\"shiny-test\"),",
                "        ignored: false,",
                "        limine_kaslr: None,",
                "    },",
            ],
            &[],
        );
        // The same block as git may align it: starting inside the previous one.
        let xtask_shifted = file(
            "tools/xtask/src/main.rs",
            &[
                "        name: \"shiny\",",
                "        feature: \"neo-test-shiny\",",
                "        user_feature: None,",
                "        ignored: false,",
                "        limine_kaslr: None,",
                "    },",
                "    TestScenario {",
            ],
            &[],
        );
        let harness = FileDiff {
            path: "kernel/src/test_harness.rs".into(),
            hunks: vec![
                Hunk {
                    added: vec![
                        "#[cfg(feature = \"neo-test-shiny\")]".into(),
                        "const SCENARIO: &str = \"shiny\";".into(),
                    ],
                    removed: vec![],
                },
                Hunk {
                    added: vec!["    feature = \"neo-test-shiny\",".into()],
                    removed: vec![],
                },
                Hunk {
                    added: vec![
                        "    // shiny: neo-init's legs.".into(),
                        "    #[cfg(feature = \"neo-test-shiny\")]".into(),
                        "    {".into(),
                        "        let exit_code = _ipc_smoke();".into(),
                        "        if exit_code == 0 {".into(),
                        "            pass(\"shiny=ok\");".into(),
                        "        }".into(),
                        "        debug_exit(EXIT_FAILURE);".into(),
                        "    }".into(),
                    ],
                    removed: vec![],
                },
            ],
        };
        let userland = file(
            "userland/neo-init/src/main.rs",
            &["mod shiny_tests {}"],
            &[],
        );
        assert!(quick(&[
            cargo.clone(),
            harness.clone(),
            xtask.clone(),
            userland.clone()
        ]));
        assert!(quick(&[
            cargo.clone(),
            harness.clone(),
            xtask_shifted.clone()
        ]));

        // Near-misses: a removed harness line; an ungated harness line; a block
        // gated on an existing feature; an xtask line outside a block; no new
        // feature at all.
        // Each one is a change to the machinery that judges a run, beyond a
        // scenario-only addition, so each is full-alone.
        let mut removed = harness.clone();
        removed.hunks[0].removed.push("const OLD: u8 = 0;".into());
        assert!(!quick(&[cargo.clone(), removed, xtask.clone()]));
        let mut ungated = harness.clone();
        ungated.hunks[1]
            .added
            .push("static EVERYONE: u8 = 1;".into());
        assert!(!quick(&[cargo.clone(), ungated, xtask.clone()]));
        let mut old_feature = harness.clone();
        old_feature.hunks[2].added[1] =
            "    #[cfg(feature = \"neo-test-user-copy-bounds\")]".into();
        assert!(!quick(&[cargo.clone(), old_feature, xtask.clone()]));
        let mut xtask_extra = xtask.clone();
        xtask_extra.hunks[0]
            .added
            .push("        \"shiny\" => Duration::from_secs(900),".into());
        assert_eq!(
            classify_gate_tier(&[cargo.clone(), harness.clone(), xtask_extra]),
            GateTier::FullAlone(vec!["gate machinery tools/xtask/src/main.rs".into()])
        );
        assert!(!quick(&[harness.clone(), xtask.clone()]));
        // An unterminated gated block (the hunk ends inside it).
        let mut open = harness.clone();
        open.hunks[2].added.truncate(5);
        assert!(!quick(&[cargo, open, xtask]));
    }

    #[test]
    fn gate_plan_output_is_one_line_per_key() {
        assert_eq!(
            gate_plan_output(&GateTier::Quick, &["a", "b"], &["c"]),
            "tier=quick\nchanged_scenarios=a b\nchanged_full_only=c\n"
        );
        assert_eq!(
            gate_plan_output(
                &GateTier::FullAlone(vec![
                    "diff unavailable: fatal:\nline two\n".to_string(),
                    "core path x".to_string()
                ]),
                &[],
                &[]
            ),
            "tier=full-alone\nreasons=diff unavailable: fatal: line two; core path x\nchanged_scenarios=\nchanged_full_only=\n"
        );
        assert_eq!(
            gate_plan_output(
                &GateTier::FullShared(vec!["full-tier path Cargo.lock".to_string()]),
                &["a"],
                &[]
            ),
            "tier=full-shared\nreasons=full-tier path Cargo.lock\nchanged_scenarios=a\nchanged_full_only=\n"
        );
    }
}
