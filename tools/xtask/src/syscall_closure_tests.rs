// SPDX-License-Identifier: MPL-2.0
//! `syscall_closure.rs` against small trees with known answers, then over
//! this repository's own scenario table.
//!
//! The fixture is a kernel with five syscalls (A always, B and B2 behind `b`, C a
//! kill-switch that answers ENOSYS without `c`, D behind `d` in a bound
//! pattern), a library with a wrapper for each, and a program whose source
//! each test supplies.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::syscall_closure::{
    Probe, Report, ScenarioBuild, apply_cfg, check, parse_kernel_syscalls, parse_probes,
    resolve_features,
};

const KERNEL_MANIFEST: &str = "\
[features]
default = []
neo-test = []
b = []
c = []
d = []
scen-plain = [\"neo-test\"]
scen-b = [\"neo-test\", \"b\"]
scen-c = [\"neo-test\", \"c\"]
scen-d = [\"neo-test\", \"d\"]
";

const KERNEL_SYSCALLS: &str = "\
pub const SYS_A: u64 = 1;
#[cfg(feature = \"b\")]
pub const SYS_B: u64 = 2;
pub const SYS_C: u64 = 3;
pub const SYS_D: u64 = 0x4;
#[cfg(feature = \"b\")]
pub const SYS_B2: u64 = 5;
const ENOSYS: i64 = -38;

fn syscall_dispatch(num: u64, a0: u64) -> i64 {
    match num {
        SYS_A => a(a0),
        #[cfg(feature = \"b\")]
        SYS_B => b(a0),
        #[cfg(feature = \"b\")]
        SYS_B2 => b(a0),
        #[cfg(not(feature = \"c\"))]
        SYS_C => ENOSYS,
        #[cfg(feature = \"c\")]
        SYS_C => {
            c(a0)
        }
        #[cfg(feature = \"d\")]
        n @ (SYS_D) => d(n, a0),
        _ => ENOSYS,
    }
}
";

const LIB: &str = "\
#![no_std]
pub const SYS_A: u64 = 1;
pub const SYS_B: u64 = 2;
pub const SYS_C: u64 = 3;
pub const SYS_D: u64 = 4;
pub const SYS_B2: u64 = 5;

pub unsafe fn raw3(num: u64, a0: u64) -> i64 {
    let _ = (num, a0);
    0
}
pub fn sys_a() -> i64 {
    unsafe { raw3(SYS_A, 0) }
}
pub fn sys_b() -> Result<(), i32> {
    if unsafe { raw3(SYS_B, 0) } < 0 { Err(1) } else { Ok(()) }
}
pub fn sys_b2() -> i64 {
    unsafe { raw3(SYS_B2, 0) }
}
pub fn sys_c() -> i64 {
    unsafe { raw3(SYS_C, 0) }
}
#[cfg(feature = \"with-d\")]
pub fn sys_d() -> i64 {
    unsafe { raw3(SYS_D, 0) }
}

pub mod extra;

pub struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        unsafe { raw3(SYS_B, 0) };
    }
}
";

/// A module whose function has a common name: it calls B.
const LIB_EXTRA: &str = "\
pub fn lock() -> i64 {
    unsafe { super::raw3(super::SYS_B, 0) }
}
";

const LIB_MANIFEST: &str = "\
[package]
name = \"lib\"

[features]
default = []
with-d = []
";

const PROGRAM_MANIFEST: &str = "\
[package]
name = \"prog\"

[dependencies]
lib = { path = \"../lib\" }
tiny = { version = \"1\", optional = true }

[features]
default = []
use-b = []
use-d = [\"lib/with-d\"]
other = [\"tiny\"]
";

/// A fixture tree with `main` as the program's source. Returns its root.
fn tree(tag: &str, main: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "xtask-syscall-closure-{tag}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    for (path, text) in [
        ("userland/lib/Cargo.toml", LIB_MANIFEST),
        ("userland/lib/src/lib.rs", LIB),
        ("userland/lib/src/extra.rs", LIB_EXTRA),
        ("userland/prog/Cargo.toml", PROGRAM_MANIFEST),
        ("userland/prog/src/main.rs", main),
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
        fs::write(path, text).expect("write the fixture");
    }
    root
}

fn scenario(root: &Path, name: &str, kernel: &str, program: &[&str]) -> ScenarioBuild {
    ScenarioBuild {
        name: name.to_string(),
        kernel_features: vec!["neo-test".to_string(), kernel.to_string()],
        programs: vec![(
            "prog".to_string(),
            root.join("userland/prog"),
            program.iter().map(|f| (*f).to_string()).collect(),
            None,
        )],
        given: Vec::new(),
    }
}

/// The check for one program source over (scenario name, kernel feature,
/// program features), with `probes` as the allow-list's text.
fn run(tag: &str, main: &str, scenarios: &[(&str, &str, &[&str])], probes: &str) -> Report {
    let root = tree(tag, main);
    let scenarios: Vec<ScenarioBuild> = scenarios
        .iter()
        .map(|(name, kernel, program)| scenario(&root, name, kernel, program))
        .collect();
    let probes = parse_probes(probes).expect("the allow-list parses");
    let report = check(&root, KERNEL_MANIFEST, KERNEL_SYSCALLS, &scenarios, &probes)
        .expect("the check runs");
    let _ = fs::remove_dir_all(&root);
    report
}

fn assert_clean(report: &Report) {
    assert!(report.clean(), "{report:#?}");
}

/// Exactly one finding, naming `syscall` and `scenario`.
fn assert_one(report: &Report, syscall: &str, scenario: &str) {
    assert_eq!(report.findings.len(), 1, "{report:#?}");
    let finding = &report.findings[0];
    assert!(finding.starts_with(&format!("{syscall} (")), "{finding}");
    assert!(finding.contains(scenario), "{finding}");
    assert!(
        report.problems.is_empty() && report.traps.is_empty(),
        "{report:#?}"
    );
}

#[test]
fn a_call_the_kernel_compiles_is_fine() {
    let main = "fn main() { lib::sys_a(); }";
    assert_clean(&run("plain", main, &[("s", "scen-plain", &[])], ""));
}

#[test]
fn a_call_the_kernel_lacks_is_named_with_its_scenario() {
    let main = "fn main() { let _ = lib::sys_b(); }";
    let report = run(
        "lacks",
        main,
        &[("with_b", "scen-b", &[]), ("without_b", "scen-plain", &[])],
        "",
    );
    assert_one(&report, "SYS_B", "without_b");
    assert!(!report.findings[0].contains("with_b,"), "{report:#?}");
    assert!(
        report.findings[0].contains("sys_b"),
        "the path names the wrapper: {report:#?}"
    );
}

/// The call is behind a program feature: the kernel needs the syscall only
/// in the scenario that builds the program with it. The configured-out
/// function returns `Result<(), i32>`: its comma is not the item's end.
#[test]
fn a_call_behind_a_program_feature_counts_only_with_it() {
    let main = "\
#[cfg(feature = \"use-b\")]
fn poke() -> Result<(), i32> {
    lib::sys_b()
}
fn main() {
    #[cfg(feature = \"use-b\")]
    let _ = poke();
    lib::sys_a();
}";
    assert_clean(&run("feature-off", main, &[("s", "scen-plain", &[])], ""));
    assert_one(
        &run("feature-on", main, &[("s", "scen-plain", &["use-b"])], ""),
        "SYS_B",
        "s",
    );
}

/// A feature of the program that turns on a feature of the library.
#[test]
fn a_feature_reaches_the_library_through_the_manifest() {
    let main = "\
fn main() {
    #[cfg(feature = \"use-d\")]
    lib::sys_d();
}";
    assert_clean(&run("dep-off", main, &[("s", "scen-plain", &[])], ""));
    assert_one(
        &run("dep-on", main, &[("s", "scen-plain", &["use-d"])], ""),
        "SYS_D",
        "s",
    );
    assert_clean(&run("dep-on-d", main, &[("s", "scen-d", &["use-d"])], ""));
}

/// `if cfg!(..)` with the feature off: the branch cannot run, and a helper
/// only it calls is not a caller either.
#[test]
fn a_branch_the_build_cannot_take_is_not_a_call() {
    let main = "\
fn helper() {
    let _ = lib::sys_b();
}
fn main() {
    if cfg!(feature = \"use-b\") {
        helper();
    } else {
        lib::sys_a();
    }
}";
    assert_clean(&run("macro-off", main, &[("s", "scen-plain", &[])], ""));
    assert_one(
        &run("macro-on", main, &[("s", "scen-plain", &["use-b"])], ""),
        "SYS_B",
        "s",
    );
}

/// A call behind a runtime condition counts: the check cannot know the
/// condition is never true.
#[test]
fn a_call_behind_a_runtime_condition_counts() {
    let main = "fn main() { if lib::sys_a() == 7 { let _ = lib::sys_b(); } }";
    assert_one(
        &run("runtime", main, &[("s", "scen-plain", &[])], ""),
        "SYS_B",
        "s",
    );
}

/// `.lock()` on the program's own type is not the library module's `lock`
/// unless the program has that module in sight.
#[test]
fn a_common_method_name_is_not_a_call_into_an_unused_module() {
    let own = "\
struct Mine;
impl Mine {
    fn lock(&self) {}
}
fn main() {
    Mine.lock();
}";
    assert_clean(&run("own-lock", own, &[("s", "scen-plain", &[])], ""));
    let theirs = "fn main() { lib::extra::lock(); }";
    assert_one(
        &run("their-lock", theirs, &[("s", "scen-plain", &[])], ""),
        "SYS_B",
        "s",
    );
}

/// A trait method runs without being named: using the type is enough.
#[test]
fn a_trait_method_is_reached_with_its_type() {
    let main = "fn main() { let _guard = lib::Guard; }";
    assert_one(
        &run("drop", main, &[("s", "scen-plain", &[])], ""),
        "SYS_B",
        "s",
    );
}

/// A kill-switch arm (`SYS_C => ENOSYS`) is not a handler.
#[test]
fn an_arm_that_only_refuses_does_not_compile_the_syscall() {
    let main = "fn main() { lib::sys_c(); }";
    assert_one(
        &run("refuses", main, &[("s", "scen-plain", &[])], ""),
        "SYS_C",
        "s",
    );
    assert_clean(&run("handles", main, &[("s", "scen-c", &[])], ""));
}

/// Relay 942 item 1: the refusal in any wrapping is still a refusal, and a
/// body that does anything else is a handler.
#[test]
fn a_refusal_is_recognised_however_it_is_written() {
    let main = "fn main() { lib::sys_a(); }";
    let with_a_as =
        |body: &str| KERNEL_SYSCALLS.replace("SYS_A => a(a0),", &format!("SYS_A => {body}"));
    let findings = |tag: &str, body: &str, kernel_feature: &str| {
        let kernel = with_a_as(body);
        assert_ne!(kernel, KERNEL_SYSCALLS);
        let root = tree(tag, main);
        let scenarios = [scenario(&root, "s", kernel_feature, &[])];
        let report =
            check(&root, KERNEL_MANIFEST, &kernel, &scenarios, &[]).expect("the check runs");
        let _ = fs::remove_dir_all(&root);
        assert!(
            report.problems.is_empty() && report.traps.is_empty(),
            "{body}: {report:#?}"
        );
        report.findings.len()
    };
    for (n, refusal) in [
        "ENOSYS,",
        "{ ENOSYS },",
        "{ ENOSYS }",
        "(ENOSYS),",
        "{ return ENOSYS; }",
        "return ENOSYS,",
        "{ { (ENOSYS) } },",
        "crate::arch::ENOSYS,",
        "{\n            #[cfg(feature = \"b\")]\n            return a(a0);\n            ENOSYS\n        }",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(findings(&format!("refusal-{n}"), refusal, "scen-plain"), 1, "`{refusal}` only refuses");
    }
    for (n, handler) in [
        "{ a(a0) },",
        "{ log(); ENOSYS },",
        "if a0 == 0 { ENOSYS } else { a(a0) },",
        "-ENOSYS,",
        "NOT_ENOSYS,",
        "ENOSYS + 1,",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(
            findings(&format!("handler-{n}"), handler, "scen-plain"),
            0,
            "`{handler}` is a handler"
        );
    }
    // The refusal is configured: with `b` the same arm handles the call.
    let configured = "{\n            #[cfg(feature = \"b\")]\n            return a(a0);\n            #[cfg(not(feature = \"b\"))]\n            return ENOSYS;\n        }";
    assert_eq!(findings("configured-off", configured, "scen-plain"), 1);
    assert_eq!(findings("configured-on", configured, "scen-b"), 0);
}

#[test]
fn a_raw_call_by_number_is_that_syscall() {
    let main = "fn main() { unsafe { lib::raw3(2, 0) }; }";
    let report = run("literal", main, &[("s", "scen-plain", &[])], "");
    assert_one(&report, "SYS_B", "s");
    assert!(report.findings[0].contains("by number"), "{report:#?}");
}

#[test]
fn a_raw_call_with_an_unreadable_number_is_reported() {
    let main = "fn main() { let n = 2; unsafe { lib::raw3(n, 0) }; }";
    let report = run("unreadable", main, &[("s", "scen-plain", &[])], "");
    assert!(!report.clean(), "{report:#?}");
    assert_eq!(report.problems.len(), 1, "{report:#?}");
    assert!(
        report.problems[0].contains("neither a SYS_* name nor a literal"),
        "{report:#?}"
    );
}

// ── The allow-list ───────────────────────────────────────────────────────────

const REASON: &str = "the program reads ENOSYS as no such thing and carries on";

#[test]
fn an_allow_list_entry_covers_its_program_and_scenario_only() {
    let main = "fn main() { let _ = lib::sys_b(); }";
    let scenarios: &[(&str, &str, &[&str])] =
        &[("one", "scen-plain", &[]), ("two", "scen-plain", &[])];
    let both = format!("SYS_B\tprog\t*\t-\t{REASON}\n");
    let report = run("allow-both", main, scenarios, &both);
    assert_clean(&report);
    assert_eq!(report.allowed, 2, "{report:#?}");
    let one = format!("SYS_B\tprog\tone\t-\t{REASON}\n");
    assert_one(&run("allow-one", main, scenarios, &one), "SYS_B", "two");
    let other = format!("SYS_B\tother\t*\t-\t{REASON}\n");
    let report = run("allow-other", main, scenarios, &other);
    assert_eq!(report.findings.len(), 1, "{report:#?}");
    assert_eq!(
        report.stale_probes.len(),
        1,
        "an entry that matches nothing: {report:#?}"
    );
}

/// `!feature`: the entry holds only for a build without the feature.
#[test]
fn an_entry_can_hold_only_without_a_program_feature() {
    let main = "fn main() { let _ = lib::sys_b(); }";
    let entry = format!("SYS_B\tprog\t*\t!use-b\t{REASON}\n");
    assert_clean(&run(
        "unless-off",
        main,
        &[("s", "scen-plain", &[])],
        &entry,
    ));
    let report = run(
        "unless-on",
        main,
        &[("off", "scen-plain", &[]), ("on", "scen-plain", &["use-b"])],
        &entry,
    );
    assert_one(&report, "SYS_B", "on");
}

/// A prefix stands for a counted family: it allows exactly that many
/// syscalls, and a different number (one added later) fails.
#[test]
fn a_prefix_entry_allows_its_counted_family_only() {
    let main = "fn main() { let _ = lib::sys_b(); lib::sys_b2(); lib::sys_c(); }";
    let scenarios: &[(&str, &str, &[&str])] = &[("s", "scen-plain", &[])];
    // SYS_B, SYS_B2 and SYS_C are absent from the plain kernel; the prefix
    // covers the first two and SYS_C is still a finding.
    let two = format!("SYS_B*#2\tprog\ts\t-\t{REASON}\n");
    let report = run("prefix-two", main, scenarios, &two);
    assert_one(&report, "SYS_C", "s");
    assert!(report.stale_probes.is_empty(), "{report:#?}");
    assert_eq!(report.allowed, 2, "{report:#?}");
    // The count is part of the entry: any other number fails, by name.
    for wrong in [3, 4] {
        let entry = format!("SYS_B*#{wrong}\tprog\ts\t-\t{REASON}\n");
        let report = run(&format!("prefix-{wrong}"), main, scenarios, &entry);
        assert_eq!(report.stale_probes.len(), 1, "{report:#?}");
        assert!(
            report.stale_probes[0].contains("now matches 2 syscall(s)"),
            "{report:#?}"
        );
        assert!(
            report.stale_probes[0].contains("SYS_B, SYS_B2"),
            "{report:#?}"
        );
        assert!(!report.clean());
    }
    // A syscall that joins the family later: the old count no longer holds.
    let before = "fn main() { let _ = lib::sys_b(); lib::sys_a(); }";
    let report = run("prefix-grew", before, scenarios, &two);
    assert!(
        report.stale_probes[0].contains("now matches 1 syscall(s)"),
        "{report:#?}"
    );
    // How a prefix must be written.
    for (bad, why) in [
        (
            format!("SYS_B*\tprog\ts\t-\t{REASON}\n"),
            "written with its count",
        ),
        (
            format!("SYS_B*#x\tprog\ts\t-\t{REASON}\n"),
            "the number of syscalls",
        ),
        (format!("SYS_B*#1\tprog\ts\t-\t{REASON}\n"), "two or more"),
        (format!("SYS_*#2\tprog\ts\t-\t{REASON}\n"), "names a family"),
    ] {
        let err = parse_probes(&bad).expect_err(&bad);
        assert!(err.contains(why), "{bad:?}: {err}");
    }
}

#[test]
fn a_stale_entry_fails_the_check() {
    let main = "fn main() { lib::sys_a(); }";
    let entry = format!("SYS_B\tprog\t*\t-\t{REASON}\n");
    let report = run("stale", main, &[("s", "scen-plain", &[])], &entry);
    assert!(!report.clean(), "{report:#?}");
    assert!(
        report.findings.is_empty() && report.stale_probes.len() == 1,
        "{report:#?}"
    );
}

#[test]
fn the_allow_list_refuses_entries_that_say_too_little() {
    let parse = |line: &str| parse_probes(line).map(|p: Vec<Probe>| p.len());
    assert_eq!(
        parse(&format!("# a comment\n\nSYS_B\tprog\t*\t-\t{REASON}\n")),
        Ok(1)
    );
    for (bad, why) in [
        (
            format!("SYS_B\tprog\t*\t{REASON}\n"),
            "five tab-separated fields",
        ),
        (format!("B\tprog\t*\t-\t{REASON}\n"), "SYS_* name"),
        (
            format!("SYS_B\t*\t*\t-\t{REASON}\n"),
            "name the program or the scenario",
        ),
        (
            "SYS_B\tprog\t*\t-\tit is fine\n".to_string(),
            "the reason must say why",
        ),
        (
            format!("SYS_B\tprog\t*\tuse-b\t{REASON}\n"),
            "the fourth field",
        ),
        (
            format!("SYS_B\t*\tone\t!use-b\t{REASON}\n"),
            "name the program",
        ),
    ] {
        let err = parse(&bad).expect_err(&bad);
        assert!(err.contains(why), "{bad:?}: {err}");
    }
}

// ── The kernel side ──────────────────────────────────────────────────────────

/// Seat D's trap: the arm is compiled, its constant is not, so the pattern
/// is a binding that takes every syscall number.
#[test]
fn an_arm_whose_constant_is_configured_out_is_a_trap() {
    let kernel = KERNEL_SYSCALLS.replace(
        "        #[cfg(feature = \"b\")]\n        SYS_B => b(a0),",
        "        SYS_B => b(a0),",
    );
    assert_ne!(kernel, KERNEL_SYSCALLS, "the fixture has the arm");
    let root = tree("trap", "fn main() { lib::sys_a(); }");
    let scenarios = [
        scenario(&root, "without_b", "scen-plain", &[]),
        scenario(&root, "with_b", "scen-b", &[]),
    ];
    let report = check(&root, KERNEL_MANIFEST, &kernel, &scenarios, &[]).expect("the check runs");
    let _ = fs::remove_dir_all(&root);
    assert_eq!(
        report.traps.len(),
        1,
        "only the kernel without `b`: {report:#?}"
    );
    assert!(report.traps[0].contains("`SYS_B =>`"), "{report:#?}");
    assert!(report.traps[0].contains("scen-plain"), "{report:#?}");
    assert!(!report.clean());
}

#[test]
fn the_kernel_parser_refuses_arms_it_cannot_read() {
    let parsed = parse_kernel_syscalls(KERNEL_SYSCALLS).expect("the fixture parses");
    assert_eq!(parsed.consts.len(), 5);
    assert_eq!(parsed.consts["SYS_D"].number, 4);
    assert_eq!(parsed.arms.len(), 6);
    let none = BTreeSet::new();
    assert_eq!(parsed.arms.iter().filter(|a| a.refuses(&none)).count(), 1);
    for (from, to, why) in [
        (
            "SYS_A => a(a0),",
            "other => a(a0),",
            "binds every syscall number",
        ),
        (
            "SYS_A => a(a0),",
            "SYS_MISSING => a(a0),",
            "not a constant here",
        ),
        ("SYS_A => a(a0),", "1 => a(a0),", "is not `SYS_A | SYS_B`"),
        ("        _ => ENOSYS,\n", "", "no `_` arm"),
        (
            "pub const SYS_A: u64 = 1;",
            "pub const SYS_A: u64 = 1;\npub const SYS_A: u64 = 9;",
            "defined twice",
        ),
    ] {
        let kernel = KERNEL_SYSCALLS.replacen(from, to, 1);
        assert_ne!(kernel, KERNEL_SYSCALLS, "{from}");
        let err = parse_kernel_syscalls(&kernel)
            .err()
            .unwrap_or_else(|| panic!("{to} parsed"));
        assert!(err.contains(why), "{to}: {err}");
    }
}

// ── The pieces ───────────────────────────────────────────────────────────────

/// What survives `#[cfg]`, as the identifiers left.
fn survivors(src: &str, features: &[&str]) -> Vec<String> {
    let features: BTreeSet<String> = features.iter().map(|f| (*f).to_string()).collect();
    let mut problems = Vec::new();
    let toks = apply_cfg(src, &features, "fixture.rs", &mut problems);
    assert!(problems.is_empty(), "{problems:?}");
    toks.iter()
        .filter_map(|t| t.ident().map(str::to_string))
        .filter(|i| i.starts_with("keep") || i.starts_with("drop"))
        .collect()
}

#[test]
fn cfg_removes_exactly_the_item_it_is_on() {
    let src = "\
#[cfg(feature = \"x\")]
fn drop_fn() -> Result<(), i32> { drop_body() }
fn keep_fn() {
    #[cfg(feature = \"x\")]
    let drop_let = drop_value(1, 2);
    #[cfg(not(feature = \"x\"))]
    keep_stmt(1, 2);
    let keep_expr = match 1 {
        #[cfg(feature = \"x\")]
        1 => drop_arm(),
        _ => keep_arm(),
    };
    keep_call(
        #[cfg(feature = \"x\")]
        drop_arg,
        keep_arg,
    );
    let keep_sorted = match keep_handle {
        #[cfg(feature = \"x\")]
        Kind::DropA { .. } | Kind::DropB { .. } => drop_struct_arm(),
        #[cfg(feature = \"x\")]
        Kind::DropC { .. } if drop_guard() => {
            drop_block_arm()
        }
        Kind::KeepD { .. } => keep_struct_arm(),
        keep_other => keep_fall(keep_other),
    };
}
#[cfg(any(feature = \"x\", all(feature = \"y\", not(feature = \"z\"))))]
struct KeepOrDrop { keep_field: u8 }
#[cfg(test)]
mod drop_tests { fn drop_test() {} }
";
    let off = survivors(src, &[]);
    assert!(off.iter().all(|i| i.starts_with("keep")), "{off:?}");
    assert_eq!(
        off,
        [
            "keep_fn",
            "keep_stmt",
            "keep_expr",
            "keep_arm",
            "keep_call",
            "keep_arg",
            "keep_sorted",
            "keep_handle",
            "keep_struct_arm",
            "keep_other",
            "keep_fall",
            "keep_other",
        ]
    );
    // A configured-out arm leaves nothing behind: not its pattern, its
    // guard, its `=>`, or its body.
    let mut problems = Vec::new();
    let arrows = apply_cfg(src, &BTreeSet::new(), "fixture.rs", &mut problems)
        .iter()
        .filter(|t| t.text == "=>")
        .count();
    assert_eq!(
        arrows, 3,
        "the first match's `_ =>` and the second's two kept arms"
    );
    let on = survivors(src, &["x"]);
    assert!(
        on.contains(&"drop_fn".to_string()) && on.contains(&"drop_arg".to_string()),
        "{on:?}"
    );
    assert!(!on.contains(&"keep_stmt".to_string()), "{on:?}");
    assert!(
        !on.contains(&"drop_test".to_string()),
        "cfg(test) is never on: {on:?}"
    );
    assert!(survivors(src, &["y"]).contains(&"keep_field".to_string()));
    assert!(!survivors(src, &["y", "z"]).contains(&"keep_field".to_string()));
}

#[test]
fn features_resolve_as_cargo_would() {
    let root = tree("features", "fn main() {}");
    let program = root.join("userland/prog");
    let of = |features: &[&str]| resolve_features(&program, features).expect("resolves");
    let lib = |features: &[&str]| -> Vec<String> {
        of(features)
            .into_iter()
            .find(|(dir, _)| dir.ends_with("lib"))
            .map(|(_, f)| f.into_iter().collect())
            .expect("the library is linked")
    };
    assert_eq!(lib(&[]), ["default"]);
    assert_eq!(lib(&["use-d"]), ["default", "with-d"]);
    // An optional registry crate is a feature of its own name.
    assert!(of(&["other"]).values().any(|f| f.contains("tiny")));
    let err = resolve_features(&program, &["no-such"]).expect_err("an unknown feature");
    assert!(err.contains("no feature `no-such`"), "{err}");
    let _ = fs::remove_dir_all(&root);
}

// ── This repository ──────────────────────────────────────────────────────────

/// The gate: every scenario's programs call only syscalls its kernel
/// compiles, or the call is in `tools/xtask/data/syscall-probes.tsv` with
/// its reason. The same as `cargo xtask syscall-closure`.
#[test]
fn every_scenario_kernel_compiles_the_syscalls_its_programs_call() {
    let report = super::syscall_closure_report().expect("the check runs");
    let lines: Vec<&String> = report
        .problems
        .iter()
        .chain(&report.traps)
        .chain(&report.findings)
        .chain(&report.stale_probes)
        .collect();
    assert!(report.clean(), "cargo xtask syscall-closure:\n{lines:#?}");
    // Not vacuous: the whole table, and more than one build of the programs.
    assert_eq!(
        report.scenarios,
        super::TEST_SCENARIOS.len() - 1,
        "all but the aarch64 lane"
    );
    assert!(report.programs > 4, "{}", report.programs);
}

/// The check reads real calls out of the real programs: with no allow-list,
/// the shell's stdio probe (which only a `pipe` kernel answers) is found in
/// a scenario whose kernel has no `pipe`.
#[test]
fn the_real_tree_gives_findings_without_the_allow_list() {
    let root = super::workspace_root();
    let read = |rel: &str| fs::read_to_string(root.join(rel)).expect(rel);
    let scenarios = super::syscall_closure_scenarios().expect("the scenario table");
    let first: Vec<ScenarioBuild> = scenarios.into_iter().take(1).collect();
    let report = check(
        &root,
        &read("kernel/Cargo.toml"),
        &read("kernel/src/arch/x86_64/syscall.rs"),
        &first,
        &[],
    )
    .expect("the check runs");
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.starts_with("SYS_STDIO_INFO (") && f.contains("neo-shell")),
        "{report:#?}"
    );
}

/// The build and the check take a scenario's features from one place.
#[test]
fn the_check_uses_the_features_the_build_uses() {
    let plan = super::user_feature_plan(Some("mount-authority-test")).expect("a plan");
    let scenarios = super::syscall_closure_scenarios().expect("the scenario table");
    let s = scenarios
        .iter()
        .find(|s| s.name == "mount_authority")
        .expect("the scenario");
    let of = |program: &str| {
        &s.programs
            .iter()
            .find(|(name, _, _, _)| name == program)
            .expect(program)
            .2
    };
    assert_eq!(of("neo-init"), &plan.init);
    assert_eq!(of("neo-worker"), &plan.worker);
    assert_eq!(of("neo-shell"), &plan.shell);
    assert_eq!(of("neo-arthur"), &plan.arthur);
    assert!(
        !plan.init.is_empty(),
        "the scenario builds neo-init with its test feature"
    );
    assert_eq!(
        s.kernel_features[..2],
        ["neo-test", "neo-test-mount-authority"]
    );
    // The kernel's defaults are part of what it compiles.
    assert!(
        s.kernel_features.iter().any(|f| f == "user-copy-fixup"),
        "{:?}",
        s.kernel_features
    );
}

/// The programs a scenario stages besides the four are read too, from the
/// binary's own root file: the broker and its content process dial, and a
/// fault probe only writes and exits, through its crate's library.
#[test]
fn staged_programs_are_read_from_their_own_binary() {
    let root = super::workspace_root();
    let calls = |dir: &str, bin: &str, features: &[&str]| -> BTreeSet<String> {
        let mut problems = Vec::new();
        let calls = super::syscall_closure::user_calls(
            &root,
            &root.join(dir),
            Some(bin),
            features,
            &mut problems,
        )
        .expect("the program is read");
        assert!(problems.is_empty(), "{problems:?}");
        calls.into_iter().map(|c| c.name).collect()
    };
    let broker = calls(
        "userland/fetch-broker",
        "src/main.rs",
        &["fixture-loopback"],
    );
    let content = calls(
        "userland/fetch-broker",
        "src/content.rs",
        &["fixture-loopback"],
    );
    assert!(
        broker.contains("SYS_NET_DIAL") && broker.contains("SYS_GETRANDOM"),
        "{broker:?}"
    );
    // The content process dials too, to prove it is refused.
    assert!(
        content.contains("SYS_NET_DIAL") && content.contains("SYS_SEND"),
        "{content:?}"
    );
    let probe = calls("userland/fault-probe", "src/bin/ud.rs", &[]);
    assert!(
        probe.contains("SYS_WRITE") && probe.contains("SYS_EXIT"),
        "{probe:?}"
    );
    assert!(
        !probe.contains("SYS_NET_DIAL") && !probe.contains("SYS_SEND"),
        "{probe:?}"
    );
}

/// Every binary of the staged crates is one the check reads for some
/// scenario, so a new binary cannot be staged unread.
#[test]
fn every_binary_of_a_staged_crate_is_checked() {
    let root = super::workspace_root();
    let mut checked: BTreeSet<(String, String)> = BTreeSet::new();
    for scenario in super::TEST_SCENARIOS {
        for (name, dir, _, _) in super::staged_programs(scenario.name) {
            checked.insert((dir.to_string(), name.to_string()));
        }
    }
    for dir in [super::FETCH_BROKER_DIR, super::FAULT_PROBE_DIR] {
        let manifest = fs::read_to_string(root.join(dir).join("Cargo.toml")).expect("a manifest");
        let mut bins = 0;
        let mut lines = manifest.lines();
        while let Some(line) = lines.next() {
            if line.trim() != "[[bin]]" {
                continue;
            }
            let name = lines
                .by_ref()
                .find_map(|l| {
                    l.trim()
                        .strip_prefix("name = ")
                        .map(|n| n.trim_matches('"').to_string())
                })
                .expect("a [[bin]] has a name");
            assert!(
                checked.contains(&(dir.to_string(), name.clone())),
                "{dir}: `{name}` is not checked"
            );
            bins += 1;
        }
        assert!(bins >= 2, "{dir}: {bins} binaries found");
    }
}

/// The std layer, read from the overlay: threads and time are in every
/// std-linked program's reach; the Atrium, channel and input calls are only
/// in a program that names `std::os::neoplutarch`'s function for them.
#[test]
fn std_programs_reach_the_layer_and_only_the_os_calls_they_name() {
    let root = super::workspace_root();
    let layer = super::syscall_closure::StdLayer::read(&root).expect("the overlay is read");
    let base: BTreeSet<&str> = layer.base.iter().map(|c| c.name.as_str()).collect();
    for name in [
        "SYS_WRITE",
        "SYS_EXIT",
        "SYS_MAP_REGION",
        "SYS_THREAD_CREATE",
        "SYS_FUTEX_WAIT",
        "SYS_CLOCK_GETTIME",
        "SYS_OPEN",
        "SYS_GETRANDOM",
        "SYS_PROCESS_SELF",
    ] {
        assert!(
            base.contains(name),
            "{name} is in every std program's reach: {base:?}"
        );
    }
    for name in [
        "SYS_BUFFER_CREATE",
        "SYS_TRY_RECV",
        "SYS_INPUT_FOCUS_RECV",
        "SYS_SEND",
    ] {
        assert!(
            !base.contains(name),
            "{name} is only behind std::os::neoplutarch: {base:?}"
        );
    }
    let os = |dir: &str, bin: &str| -> BTreeSet<String> {
        layer
            .os_calls(&root, &root.join(dir), bin)
            .expect("the program is read")
            .into_iter()
            .map(|c| c.name)
            .collect()
    };
    let io = os("userland/browser-app", "src/io_smoke.rs");
    assert!(
        io.contains("SYS_TRY_RECV") && io.contains("SYS_INPUT_FOCUS_CREATE"),
        "{io:?}"
    );
    assert!(!io.contains("SYS_BUFFER_CREATE"), "{io:?}");
    let atrium = os("userland/swgl-smoke", "src/atrium.rs");
    assert!(
        atrium.contains("SYS_BUFFER_CREATE") && atrium.contains("SYS_BUFFER_COMMIT_DAMAGE"),
        "{atrium:?}"
    );
    assert!(os("userland/std-real-smoke", "src/panic.rs").is_empty());
    // Every syscall the PAL manifest allows is accounted for: in the base or
    // behind an os function.
    let manifest =
        fs::read_to_string(root.join("tools/ot61-pal-manifest.toml")).expect("the manifest");
    let mut every: BTreeSet<String> = base.iter().map(|n| (*n).to_string()).collect();
    for (dir, bin) in [
        ("userland/browser-app", "src/io_smoke.rs"),
        ("userland/swgl-smoke", "src/atrium.rs"),
        ("userland/swgl-smoke", "src/grant_client.rs"),
        ("userland/swgl-smoke", "src/grant_compositor.rs"),
        ("userland/layout-smoke", "src/browser.rs"),
    ] {
        every.extend(os(dir, bin));
    }
    for name in super::a4_gate::parse_allowed_syscalls(&manifest) {
        assert!(
            every.contains(&name),
            "{name} is allowed by the manifest and reached by nothing read"
        );
    }
}
