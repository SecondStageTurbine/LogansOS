// SPDX-License-Identifier: MPL-2.0
//! Does a syscall accept the kind of handle a program gives it?
//! (`Plans/NOTE-2026-12-13-syscall-kind-check.md`.)
//!
//! The known answer is #235's third miss: `SYS_CLOSE` of a dial capability,
//! refused in both lineage kernels before the fix and accepted after it. The
//! two fixtures are `sys_close_impl` as it stood at each commit.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::syscall_closure::{
    KernelBodies, KindVerdict, Report, ScenarioBuild, check, check_with_kinds, eval_pred,
    feature_closure, kernel_handle_kinds, parse_kernel_syscalls, user_reach,
};

const BEFORE: &str = include_str!("fixtures/sys_close_k1_before.rs.txt");
const AFTER: &str = include_str!("fixtures/sys_close_k1_after.rs.txt");

/// The features of the K1 kernels that `sys_close_impl` reads, as they are
/// in `kernel/Cargo.toml` at #235's head.
const MANIFEST: &str = "\
[features]
default = []
neo-test = []
net-dial-cap = []
net-dial-public-only = [\"net-dial-cap\"]
net-socket-lineage = [\"net-dial-cap\"]
ipc-try-send = []
close-object-handles = []
atrium-compositor-g1 = []
pipe = []
serial-stdin = []
usb-hid = []
neo-test-net-socket-lineage = [\"neo-test\", \"net-socket-lineage\", \"ipc-try-send\"]
neo-test-net-socket-lineage-off = [\"neo-test\", \"net-dial-cap\", \"ipc-try-send\"]
neo-test-fetch-broker = [\"neo-test\", \"net-dial-public-only\"]
neo-test-objects = [\"neo-test\", \"close-object-handles\"]
neo-test-objects-g1 = [\"neo-test\", \"close-object-handles\", \"atrium-compositor-g1\"]
neo-test-pipe = [\"neo-test\", \"pipe\"]
";

const LINEAGE: &str = "neo-test-net-socket-lineage";
const LINEAGE_OFF: &str = "neo-test-net-socket-lineage-off";

/// What `syscall` does with a `kind` handle in the kernel `src` built with
/// `feature`.
fn verdict_in(src: &str, manifest: &str, feature: &str, syscall: &str, kind: &str) -> KindVerdict {
    let table = super::parse_features(manifest);
    let closure: BTreeSet<String> =
        feature_closure(&table, &["neo-test", feature]).expect("the closure");
    let kernel = parse_kernel_syscalls(src).expect("the fixture parses");
    let arm = kernel
        .arms
        .iter()
        .find(|a| {
            a.names.iter().any(|n| n == syscall) && a.cfgs.iter().all(|p| eval_pred(p, &closure))
        })
        .expect("the syscall's arm");
    KernelBodies::read(src, &closure).verdict(&arm.body, kind)
}

fn close(src: &str, feature: &str, kind: &str) -> KindVerdict {
    verdict_in(src, MANIFEST, feature, "SYS_CLOSE", kind)
}

fn refused(v: &KindVerdict) -> bool {
    matches!(v, KindVerdict::Refused(_))
}

/// The known answer, on the kernel's own code at the two commits.
#[test]
fn closing_a_dial_capability_is_refused_before_the_fix_and_accepted_after() {
    for kernel in [LINEAGE, LINEAGE_OFF] {
        let before = close(BEFORE, kernel, "NetDial");
        let KindVerdict::Refused(why) = &before else {
            panic!(
                "{kernel}: before the fix the close of a dial capability is refused, got {before:?}"
            );
        };
        // The reason names the fall-through and the helper that refuses.
        assert!(
            why.contains("closes_object") && why.contains("returns false"),
            "{why}"
        );
        assert_eq!(
            close(AFTER, kernel, "NetDial"),
            KindVerdict::Accepted,
            "{kernel}: after the fix"
        );
    }
    // The kernel the arm was written for accepts it at both commits.
    assert_eq!(
        close(BEFORE, "neo-test-fetch-broker", "NetDial"),
        KindVerdict::Accepted
    );
    assert_eq!(
        close(AFTER, "neo-test-fetch-broker", "NetDial"),
        KindVerdict::Accepted
    );
}

/// Seat D's controls, from the same body: object kinds need
/// `close-object-handles`; a TCP socket is never closable by SYS_CLOSE; files
/// and channels always are; a pipe end needs `pipe`.
#[test]
fn the_other_kinds_of_sys_close() {
    for src in [BEFORE, AFTER] {
        for kernel in [
            LINEAGE,
            LINEAGE_OFF,
            "neo-test-fetch-broker",
            "neo-test-objects",
            "neo-test-objects-g1",
            "neo-test-pipe",
        ] {
            assert_eq!(
                close(src, kernel, "File"),
                KindVerdict::Accepted,
                "{kernel}"
            );
            assert_eq!(
                close(src, kernel, "Channel"),
                KindVerdict::Accepted,
                "{kernel}"
            );
            assert!(
                refused(&close(src, kernel, "TcpSocket")),
                "{kernel}: no arm, and the fall-through refuses"
            );
            assert!(refused(&close(src, kernel, "TcpListener")), "{kernel}");
        }
        // `closes_object` has three definitions; one survives per kernel.
        assert!(refused(&close(src, LINEAGE, "Process")));
        assert_eq!(
            close(src, "neo-test-objects", "Process"),
            KindVerdict::Accepted
        );
        assert!(
            refused(&close(src, "neo-test-objects", "Buffer")),
            "a buffer needs the compositor too"
        );
        assert_eq!(
            close(src, "neo-test-objects-g1", "Buffer"),
            KindVerdict::Accepted
        );
        assert_eq!(
            close(src, "neo-test-objects-g1", "InputFocus"),
            KindVerdict::Accepted
        );
        assert!(refused(&close(src, LINEAGE, "Pipe")));
        assert_eq!(close(src, "neo-test-pipe", "Pipe"), KindVerdict::Accepted);
    }
}

// ── The reader, shape by shape ───────────────────────────────────────────────

/// A kernel whose `SYS_X` handler body is `body` (with any helpers after it).
fn kernel_with(body: &str) -> String {
    format!(
        "pub const SYS_X: u64 = 7;\nconst ENOSYS: i64 = -38;\n\
         fn syscall_dispatch(num: u64, a0: u64) -> i64 {{\n    match num {{\n        SYS_X => sys_x_impl(a0),\n        _ => ENOSYS,\n    }}\n}}\n\
         {body}\n"
    )
}

const PLAIN: &str = "[features]\ndefault = []\nneo-test = []\non = []\nplain = [\"neo-test\"]\nwith-on = [\"neo-test\", \"on\"]\n";

fn x(body: &str, feature: &str, kind: &str) -> KindVerdict {
    verdict_in(&kernel_with(body), PLAIN, feature, "SYS_X", kind)
}

#[test]
fn a_named_arm_decides() {
    let body = "fn sys_x_impl(a0: u64) -> i64 {
    match lookup(a0) {
        Handle::A { .. } => do_a(),
        Handle::B { .. } => EBADF,
        Handle::C { .. } | Handle::D { .. } => { return EPERM; }
        #[cfg(feature = \"on\")]
        Handle::E { .. } => do_e(),
        _ => EBADF,
    }
}";
    assert_eq!(x(body, "plain", "A"), KindVerdict::Accepted);
    assert!(
        refused(&x(body, "plain", "B")),
        "an arm whose body is an errno"
    );
    assert!(
        refused(&x(body, "plain", "C")) && refused(&x(body, "plain", "D")),
        "`return EPERM;` in a block"
    );
    // A configured-out arm does not exist: the kind falls through.
    assert!(refused(&x(body, "plain", "E")));
    assert_eq!(x(body, "with-on", "E"), KindVerdict::Accepted);
    assert!(refused(&x(body, "plain", "Unnamed")));
}

#[test]
fn the_fall_through_decides_for_a_kind_no_arm_names() {
    let accepts = "fn sys_x_impl(a0: u64) -> i64 {
    match lookup(a0) {
        Handle::A { .. } => EBADF,
        _ => generic(),
    }
}";
    assert!(refused(&x(accepts, "plain", "A")));
    assert_eq!(
        x(accepts, "plain", "B"),
        KindVerdict::Accepted,
        "a fall-through that is not a refusal"
    );

    // The fall-through itself is configured: one of the two survives.
    let configured = "fn sys_x_impl(a0: u64) -> i64 {
    match lookup(a0) {
        Handle::A { .. } => do_a(),
        #[cfg(feature = \"on\")]
        _ => generic(),
        #[cfg(not(feature = \"on\"))]
        _ => EBADF,
    }
}";
    assert!(refused(&x(configured, "plain", "B")));
    assert_eq!(x(configured, "with-on", "B"), KindVerdict::Accepted);

    // The fall-through asks a helper, which has a definition per kernel.
    let helper = "fn sys_x_impl(a0: u64) -> i64 {
    let ok = check(a0, |h| match h {
        Handle::A { .. } => true,
        other => allowed(other),
    });
    ok as i64
}
#[cfg(feature = \"on\")]
fn allowed(h: &Handle) -> bool {
    matches!(h, Handle::B { .. } | Handle::C { .. })
}
#[cfg(not(feature = \"on\"))]
fn allowed(_: &Handle) -> bool {
    false
}";
    assert_eq!(x(helper, "plain", "A"), KindVerdict::Accepted);
    assert!(refused(&x(helper, "plain", "B")));
    assert_eq!(x(helper, "with-on", "B"), KindVerdict::Accepted);
    assert_eq!(x(helper, "with-on", "C"), KindVerdict::Accepted);
    assert!(
        refused(&x(helper, "with-on", "D")),
        "not in the helper's list"
    );
}

/// What the check does not understand is reported, never passed.
#[test]
fn what_cannot_be_read_is_cannot_tell() {
    let cannot = |v: KindVerdict| matches!(v, KindVerdict::CannotTell(_));
    // The fall-through hands the handle to something outside the file.
    let outside = "fn sys_x_impl(a0: u64) -> i64 {
    check(a0, |h| match h {
        Handle::A { .. } => true,
        other => crate::elsewhere::allowed(other),
    }) as i64
}";
    assert_eq!(x(outside, "plain", "A"), KindVerdict::Accepted);
    assert!(
        cannot(x(outside, "plain", "B")),
        "{:?}",
        x(outside, "plain", "B")
    );
    // A helper that does not sort by kind.
    let opaque = "fn sys_x_impl(a0: u64) -> i64 {
    check(a0, |h| match h {
        Handle::A { .. } => true,
        other => allowed(other),
    }) as i64
}
fn allowed(h: &Handle) -> bool {
    h.rights().contains(CLOSE)
}";
    assert!(cannot(x(opaque, "plain", "B")));
    // Nothing in the body sorts handles at all.
    let none = "fn sys_x_impl(a0: u64) -> i64 { do_it(a0) }";
    assert!(cannot(x(none, "plain", "A")));
    // The handler is not in this file.
    let kernel = "pub const SYS_X: u64 = 7;\nconst ENOSYS: i64 = -38;\nfn syscall_dispatch(num: u64, a0: u64) -> i64 {\n    match num {\n        SYS_X => crate::other::sys_x(a0),\n        _ => ENOSYS,\n    }\n}\n";
    assert!(cannot(verdict_in(kernel, PLAIN, "plain", "SYS_X", "A")));
}

/// A second match, on what the operation returned: a kind the first accepted
/// and the second turns into an error is refused.
#[test]
fn a_kind_refused_by_name_in_the_result_match_is_refused() {
    let body = "fn sys_x_impl(a0: u64) -> i64 {
    let removed = take(a0, |h| matches!(h, Handle::A { .. } | Handle::B { .. }));
    match removed {
        Ok(Handle::A { .. }) => 0,
        Ok(Handle::B { .. }) => EBADF,
        Ok(_) => 0,
        Err(e) => e,
    }
}";
    assert_eq!(x(body, "plain", "A"), KindVerdict::Accepted);
    assert!(refused(&x(body, "plain", "B")));
    // The result match's `Ok(_) => 0` does not make an unlisted kind accepted.
    assert!(refused(&x(body, "plain", "C")));
}

// ── Declarations, end to end ─────────────────────────────────────────────────

const LIB: &str = "\
#![no_std]
pub const SYS_WRITE: u64 = 1;
pub const SYS_CLOSE: u64 = 14;
pub unsafe fn raw3(num: u64, a0: u64) -> i64 {
    let _ = (num, a0);
    0
}
pub fn sys_write() -> i64 {
    unsafe { raw3(SYS_WRITE, 0) }
}
pub fn sys_close(h: u32) -> i64 {
    unsafe { raw3(SYS_CLOSE, h as u64) }
}
/// A typed wrapper: the declaration is in it.
pub fn sys_close_net_dial(h: u32) -> i64 {
    crate::kernel_accepts!(SYS_CLOSE, NetDial);
    unsafe { raw3(SYS_CLOSE, h as u64) }
}
";

fn tree(tag: &str, main: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("xtask-syscall-kind-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for (path, text) in [
        (
            "userland/lib/Cargo.toml",
            "[package]\nname = \"lib\"\n\n[features]\ndefault = []\n",
        ),
        ("userland/lib/src/lib.rs", LIB),
        (
            "userland/prog/Cargo.toml",
            "[package]\nname = \"prog\"\n\n[dependencies]\nlib = { path = \"../lib\" }\n\n[features]\ndefault = []\nleg = []\n",
        ),
        ("userland/prog/src/main.rs", main),
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
        fs::write(path, text).expect("write the fixture");
    }
    root
}

fn scenario(root: &Path, name: &str, kernel: &str, features: &[&str]) -> ScenarioBuild {
    ScenarioBuild {
        name: name.to_string(),
        kernel_features: vec!["neo-test".to_string(), kernel.to_string()],
        programs: vec![(
            "prog".to_string(),
            root.join("userland/prog"),
            features.iter().map(|f| (*f).to_string()).collect(),
            None,
        )],
        given: Vec::new(),
    }
}

fn run(tag: &str, kernel_src: &str, main: &str, scenarios: &[(&str, &str, &[&str])]) -> Report {
    let root = tree(tag, main);
    let builds: Vec<ScenarioBuild> = scenarios
        .iter()
        .map(|(n, k, f)| scenario(&root, n, k, f))
        .collect();
    let kinds: BTreeSet<String> = ["File", "Channel", "NetDial", "Process", "TcpSocket"]
        .iter()
        .map(|k| (*k).to_string())
        .collect();
    let report = check_with_kinds(&root, MANIFEST, kernel_src, &builds, &[], Some(&kinds))
        .expect("the check runs");
    let _ = fs::remove_dir_all(&root);
    report
}

const T9: &str = "\
fn main() {
    lib::sys_write();
    lib::kernel_accepts!(SYS_CLOSE, NetDial);
    if lib::sys_close(3) != 0 {
        lib::sys_write();
    }
}";

/// The known answer through the whole check: a fixture copy of K1's T9 leg,
/// declared, against the kernel before and after the fix.
#[test]
fn the_leg_that_closes_a_dial_capability_is_reported_before_the_fix_only() {
    let scenarios: &[(&str, &str, &[&str])] = &[
        ("net_socket_lineage", LINEAGE, &[]),
        ("net_socket_lineage_off", LINEAGE_OFF, &[]),
        ("fetch_broker", "neo-test-fetch-broker", &[]),
    ];
    let before = run("before", BEFORE, T9, scenarios);
    assert_eq!(before.findings.len(), 1, "{before:#?}");
    let finding = &before.findings[0];
    assert!(
        finding.starts_with(
            "SYS_CLOSE given a `NetDial` handle (a check of the kind, not of the slot, rights or state): prog declares it (userland/prog/src/main.rs:3)"
        ),
        "{finding}"
    );
    assert!(
        finding.contains("in 2 scenario kernel(s) the syscall refuses it"),
        "{finding}"
    );
    assert!(
        finding.contains("net_socket_lineage, net_socket_lineage_off"),
        "both lineage kernels: {finding}"
    );
    assert!(!finding.contains("fetch_broker"), "{finding}");
    assert!(
        finding.contains("closes_object"),
        "it says where the refusal is: {finding}"
    );
    assert!(before.problems.is_empty(), "{before:#?}");
    assert_eq!(before.kind_pairs, 3);

    let after = run("after", AFTER, T9, scenarios);
    assert!(after.clean(), "nothing on the fix: {after:#?}");
    assert_eq!(after.kind_pairs, 3);
}

/// The wrapper carries the declaration: a program that calls it has declared
/// the pair, and one that does not has not.
#[test]
fn a_typed_wrapper_declares_for_every_program_that_reaches_it() {
    let uses =
        "fn main() { lib::sys_write(); if lib::sys_close_net_dial(3) != 0 { lib::sys_write(); } }";
    let report = run("wrapper", BEFORE, uses, &[("s", LINEAGE, &[])]);
    assert_eq!(report.findings.len(), 1, "{report:#?}");
    assert!(
        report.findings[0].contains("libneo's `sys_close_net_dial`"),
        "{report:#?}"
    );
    let plain = "fn main() { lib::sys_write(); let _ = lib::sys_close(3); }";
    let report = run("no-wrapper", BEFORE, plain, &[("s", LINEAGE, &[])]);
    assert!(report.clean() && report.kind_pairs == 0, "{report:#?}");
}

/// `kernel_refuses!`: the leg asserts the refusal, and the check holds the
/// kernel to it.
#[test]
fn a_declared_refusal_must_be_refused() {
    let main = "fn main() { lib::sys_write(); lib::kernel_refuses!(SYS_CLOSE, TcpSocket); let _ = lib::sys_close(3); }";
    assert!(run("refuses-ok", BEFORE, main, &[("s", LINEAGE, &[])]).clean());
    let wrong = "fn main() { lib::sys_write(); lib::kernel_refuses!(SYS_CLOSE, File); let _ = lib::sys_close(3); }";
    let report = run("refuses-wrong", BEFORE, wrong, &[("s", LINEAGE, &[])]);
    assert_eq!(report.findings.len(), 1, "{report:#?}");
    assert!(
        report.findings[0].contains("the syscall accepts it"),
        "{report:#?}"
    );
}

/// The three ways a declaration goes stale, each a failure.
#[test]
fn a_stale_declaration_fails() {
    // 1. The program cannot call the syscall it declares for.
    let no_call = "fn main() { lib::sys_write(); lib::kernel_accepts!(SYS_CLOSE, File); }";
    let report = run("stale-call", AFTER, no_call, &[("s", LINEAGE, &[])]);
    assert!(!report.clean(), "{report:#?}");
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.contains("cannot call SYS_CLOSE") && p.contains("stale")),
        "{report:#?}"
    );
    // 2. The kind is not one the kernel has.
    let no_kind =
        "fn main() { lib::kernel_accepts!(SYS_CLOSE, Sprocket); let _ = lib::sys_close(3); }";
    let report = run("stale-kind", AFTER, no_kind, &[("s", LINEAGE, &[])]);
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.contains("`Sprocket` is not a kind of handle")),
        "{report:#?}"
    );
    // 3. The declaration is under a `#[cfg]` no scenario turns on.
    let hidden = "\
fn main() {
    lib::sys_write();
    #[cfg(feature = \"leg\")]
    {
        lib::kernel_accepts!(SYS_CLOSE, File);
        let _ = lib::sys_close(3);
    }
}";
    let report = run("stale-cfg", AFTER, hidden, &[("s", LINEAGE, &[])]);
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.contains("in no scenario's build")),
        "{report:#?}"
    );
    // With a scenario that builds the leg, it is reached, checked and fine.
    let report = run(
        "live-cfg",
        AFTER,
        hidden,
        &[("s", LINEAGE, &[]), ("with_leg", LINEAGE, &["leg"])],
    );
    assert!(report.clean(), "{report:#?}");
    assert_eq!(
        report.kind_pairs, 1,
        "only the build with the leg declares it"
    );
}

/// A kind the check cannot read is a problem, not a pass.
#[test]
fn cannot_tell_fails_the_check() {
    let kernel = kernel_with("fn sys_x_impl(a0: u64) -> i64 { do_it(a0) }")
        .replace("SYS_X: u64 = 7", "SYS_CLOSE: u64 = 14")
        .replace("SYS_X =>", "SYS_CLOSE =>")
        + "pub const SYS_WRITE: u64 = 1;\n";
    let kernel = kernel.replace(
        "        _ => ENOSYS,",
        "        SYS_WRITE => w(a0),\n        _ => ENOSYS,",
    );
    let report = run("cannot", &kernel, T9, &[("s", LINEAGE, &[])]);
    assert!(!report.clean() && report.findings.is_empty(), "{report:#?}");
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.contains("cannot be read for it")),
        "{report:#?}"
    );
}

// ── This repository ──────────────────────────────────────────────────────────

/// libneo's list of handle kinds is the kernel's.
#[test]
fn libneo_names_the_kernels_handle_kinds() {
    let root = super::workspace_root();
    let kernel = kernel_handle_kinds(
        &fs::read_to_string(root.join("kernel/src/sched/process.rs")).expect("process.rs"),
    )
    .expect("the kernel's Handle");
    let libneo = fs::read_to_string(root.join("userland/libneo/src/lib.rs")).expect("libneo");
    let list = &libneo[libneo
        .find("pub enum KernelHandleKind {")
        .expect("the enum")..];
    let list = &list[list.find('{').expect("open") + 1..list.find('}').expect("close")];
    let names: BTreeSet<String> = list
        .split(',')
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect();
    assert_eq!(
        names, kernel,
        "userland/libneo's KernelHandleKind and the kernel's Handle differ"
    );
    assert!(
        kernel.contains("NetDial") && kernel.contains("Pipe") && kernel.len() > 15,
        "{kernel:?}"
    );
}

/// The first real declared pair: the fetch broker closes its root dial
/// capability through the wrapper, and its scenario's kernel accepts that.
/// On a kernel without `net-dial-public-only` the same program is reported.
#[test]
fn the_fetch_broker_closes_its_root_dial_capability_on_a_kernel_that_accepts_it() {
    let root = super::workspace_root();
    let dir = root.join("userland/fetch-broker");
    let mut problems = Vec::new();
    let (_, decls) = user_reach(
        &root,
        &dir,
        Some("src/main.rs"),
        &["fixture-loopback"],
        &mut problems,
    )
    .expect("read");
    assert!(
        decls
            .iter()
            .any(|d| d.accepts && d.syscall == "SYS_CLOSE" && d.kind == "NetDial" && !d.in_program),
        "{decls:#?}"
    );
    let read = |rel: &str| fs::read_to_string(root.join(rel)).expect(rel);
    let on = |kernel: &str| {
        let scenarios = [ScenarioBuild {
            name: "fetch_broker".to_string(),
            kernel_features: vec!["neo-test".to_string(), kernel.to_string()],
            programs: vec![(
                "fetch-broker".to_string(),
                dir.clone(),
                vec!["fixture-loopback".to_string()],
                Some("src/main.rs".to_string()),
            )],
            given: Vec::new(),
        }];
        check(
            &root,
            &read("kernel/Cargo.toml"),
            &read("kernel/src/arch/x86_64/syscall.rs"),
            &scenarios,
            &[],
        )
        .expect("the check runs")
    };
    let real = on("neo-test-fetch-broker");
    assert!(
        !real
            .findings
            .iter()
            .any(|f| f.contains("given a `NetDial` handle")),
        "{real:#?}"
    );
    let wrong = on("neo-test-mem-quota");
    assert!(
        wrong.findings.iter().any(|f| f
            .starts_with("SYS_CLOSE given a `NetDial` handle (a check of the kind, not of the slot, rights or state): fetch-broker declares it")
            && f.contains("refuses it")),
        "{wrong:#?}"
    );
}

/// The cast that hid the miss is reported as a warning and fails nothing.
#[test]
fn a_handle_wrapped_as_a_file_handle_is_a_warning() {
    let main = "fn main() { lib::sys_write(); let z = (3u32,); let _ = lib::sys_close(FileHandle(z.0).0); let _ = FileHandle(4); }";
    let report = run("cast", AFTER, main, &[("s", LINEAGE, &[])]);
    assert!(report.clean(), "a warning is not a failure: {report:#?}");
    assert_eq!(report.warnings.len(), 1, "{report:#?}");
    assert!(
        report.warnings[0]
            .starts_with("userland/prog/src/main.rs:1: a handle of another type is wrapped"),
        "{report:#?}"
    );
}

// ── Relay 996: a kind accepted only on a guarded side path ───────────────────

/// The reviewer's input: the kind is accepted only inside a condition on
/// another argument, and refused on the path every other call takes.
const SIDE_PATH: &str = "fn sys_x_impl(fd: u64) -> i64 {
    if fd == STDOUT_FD {
        return take(fd, |h| matches!(h, Handle::NetDial { .. })) as i64;
    }
    take(fd, |h| match h {
        Handle::File { .. } => true,
        other => false_for(other),
    }) as i64
}
fn false_for(_: &Handle) -> bool {
    false
}";

#[test]
fn a_kind_accepted_only_under_a_condition_is_not_accepted() {
    let v = x(SIDE_PATH, "plain", "NetDial");
    let KindVerdict::AcceptedUnder(guard) = &v else {
        panic!("accepted only in one slot: {v:?}");
    };
    assert!(
        guard.names.contains("STDOUT_FD") && guard.names.contains("fd"),
        "{guard:?}"
    );
    // The path every call takes still decides the other kinds.
    assert_eq!(x(SIDE_PATH, "plain", "File"), KindVerdict::Accepted);
    assert!(refused(&x(SIDE_PATH, "plain", "Process")));
    // Accepted on the main path too: accepted, whatever the side path says.
    let both = SIDE_PATH.replace(
        "Handle::File { .. } => true,",
        "Handle::File { .. } | Handle::NetDial { .. } => true,",
    );
    assert_eq!(x(&both, "plain", "NetDial"), KindVerdict::Accepted);
    // An `else` block is guarded by the same condition.
    let in_else = "fn sys_x_impl(fd: u64) -> i64 {
    if fd != STDOUT_FD {
        take(fd, |h| matches!(h, Handle::File { .. })) as i64
    } else {
        take(fd, |h| matches!(h, Handle::NetDial { .. })) as i64
    }
}";
    assert!(matches!(
        x(in_else, "plain", "NetDial"),
        KindVerdict::AcceptedUnder(_)
    ));
    assert!(matches!(
        x(in_else, "plain", "File"),
        KindVerdict::AcceptedUnder(_)
    ));
}

/// Through the whole check: an unguarded declaration fails with the
/// condition named; one that names the condition passes; one that names
/// something else fails; a declared refusal fails too (it is accepted for
/// some calls).
#[test]
fn a_declaration_must_name_the_condition_it_relies_on() {
    let kernel = kernel_with(SIDE_PATH)
        .replace("SYS_X: u64 = 7", "SYS_CLOSE: u64 = 14")
        .replace("SYS_X =>", "SYS_CLOSE =>")
        .replace(
            "        _ => ENOSYS,",
            "        SYS_WRITE => w(a0),\n        _ => ENOSYS,",
        )
        + "pub const SYS_WRITE: u64 = 1;\n";
    let leg = |decl: &str| {
        format!(
            "fn main() {{ lib::sys_write(); {decl} if lib::sys_close(1) != 0 {{ lib::sys_write(); }} }}"
        )
    };
    let report = run(
        "guard-bare",
        &kernel,
        &leg("lib::kernel_accepts!(SYS_CLOSE, NetDial);"),
        &[("s", LINEAGE, &[])],
    );
    assert!(!report.clean() && report.findings.is_empty(), "{report:#?}");
    let problem = report
        .problems
        .iter()
        .find(|p| p.contains("accepted only inside the condition"))
        .unwrap_or_else(|| panic!("{report:#?}"));
    assert!(
        problem.contains("STDOUT_FD") && problem.contains("when = "),
        "{problem}"
    );

    let report = run(
        "guard-named",
        &kernel,
        &leg("lib::kernel_accepts!(SYS_CLOSE, NetDial, when = STDOUT_FD);"),
        &[("s", LINEAGE, &[])],
    );
    assert!(report.clean(), "{report:#?}");
    assert_eq!(report.kind_pairs, 1);
    // It passes as an attestation, and says so: listed and counted apart.
    assert_eq!(report.kind_attested, 1, "{report:#?}");
    assert_eq!(report.attested.len(), 1, "{report:#?}");
    let line = &report.attested[0];
    assert!(
        line.contains("accepted under an attested condition")
            && line.contains("when = STDOUT_FD")
            && line.contains("NOT verified"),
        "{line}"
    );

    let report = run(
        "guard-wrong",
        &kernel,
        &leg("lib::kernel_accepts!(SYS_CLOSE, NetDial, when = STDIN_FD);"),
        &[("s", LINEAGE, &[])],
    );
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.contains("`STDIN_FD` is not one of them")),
        "{report:#?}"
    );

    let report = run(
        "guard-refuses",
        &kernel,
        &leg("lib::kernel_refuses!(SYS_CLOSE, NetDial);"),
        &[("s", LINEAGE, &[])],
    );
    assert!(
        !report.clean(),
        "refused for most slots, accepted for one: {report:#?}"
    );
}

/// Relay 1013 item 1, pinned as the stated limit: `when = NAME` checks the
/// spelling only. Here the kernel's condition does not involve the handle at
/// all (`if STDOUT_FD == 1`), and the declaration still passes. That is why
/// it is reported as attested and not as checked.
#[test]
fn limit_a_named_condition_is_an_attestation_not_a_proof() {
    let vacuous = SIDE_PATH.replace("if fd == STDOUT_FD {", "if STDOUT_FD == 1 {");
    let kernel = kernel_with(&vacuous)
        .replace("SYS_X: u64 = 7", "SYS_CLOSE: u64 = 14")
        .replace("SYS_X =>", "SYS_CLOSE =>")
        .replace(
            "        _ => ENOSYS,",
            "        SYS_WRITE => w(a0),\n        _ => ENOSYS,",
        )
        + "pub const SYS_WRITE: u64 = 1;\n";
    let main = "fn main() { lib::sys_write(); lib::kernel_accepts!(SYS_CLOSE, NetDial, when = STDOUT_FD); if lib::sys_close(1) != 0 { lib::sys_write(); } }";
    let report = run("guard-vacuous", &kernel, main, &[("s", LINEAGE, &[])]);
    assert!(report.clean(), "{report:#?}");
    assert_eq!(
        (
            report.kind_pairs,
            report.kind_attested,
            report.attested.len()
        ),
        (1, 1, 1),
        "{report:#?}"
    );
    assert!(report.attested[0].contains("NOT verified"), "{report:#?}");
    // A declaration that passes without `when =` is not attested.
    let both = vacuous.replace(
        "Handle::File { .. } => true,",
        "Handle::File { .. } | Handle::NetDial { .. } => true,",
    );
    let kernel = kernel_with(&both)
        .replace("SYS_X: u64 = 7", "SYS_CLOSE: u64 = 14")
        .replace("SYS_X =>", "SYS_CLOSE =>")
        .replace(
            "        _ => ENOSYS,",
            "        SYS_WRITE => w(a0),\n        _ => ENOSYS,",
        )
        + "pub const SYS_WRITE: u64 = 1;\n";
    let report = run("guard-unneeded", &kernel, main, &[("s", LINEAGE, &[])]);
    assert!(report.clean(), "{report:#?}");
    assert_eq!((report.kind_attested, report.attested.len()), (0, 0));
}

/// Relay 1013 item 4: a sort inside a `match` scrutinee never adds an
/// unguarded acceptance. The reviewer's shape: the scrutinee holds
/// `matches!(h, Handle::NetDial { .. })` and the arms refuse `NetDial`.
/// Before the scrutinee was scanned this was "refused"; pooled unguarded it
/// would be "accepted". It is neither: the scrutinee's sort makes it
/// "accepted under a condition" with nothing to name, which fails whichever
/// way it is declared.
#[test]
fn a_sort_in_a_match_scrutinee_never_adds_an_acceptance() {
    const SHAPE: &str = "fn sys_x_impl(fd: u64) -> i64 {
    take(fd, |h| match (matches!(h, Handle::NetDial { .. }), h) {
        (_, Handle::NetDial { .. }) => false,
        (_, Handle::File { .. }) => true,
        _ => false,
    }) as i64
}";
    let v = x(SHAPE, "plain", "NetDial");
    assert!(
        matches!(&v, KindVerdict::AcceptedUnder(g) if g.names.is_empty()),
        "never accepted outright: {v:?}"
    );
    // Without the scrutinee's sort the arms decide, as before.
    let without = SHAPE.replace("(matches!(h, Handle::NetDial { .. }), h)", "(0, h)");
    assert!(
        refused(&x(&without, "plain", "NetDial")),
        "{:?}",
        x(&without, "plain", "NetDial")
    );
    // The other kinds are read from the arms either way.
    assert_eq!(x(SHAPE, "plain", "File"), KindVerdict::Accepted);
    assert!(refused(&x(SHAPE, "plain", "Process")));

    // The shape the fix was for: the only sort is in the scrutinee. A kind
    // it lists is not "accepted" (the arms decide what its result means);
    // a kind it does not list is refused.
    const ONLY: &str = "fn sys_x_impl(fd: u64) -> i64 {
    match take(fd, |h| matches!(h, Handle::NetDial { .. })) {
        Ok(_) => 0,
        Err(e) => e,
    }
}";
    assert!(matches!(
        x(ONLY, "plain", "NetDial"),
        KindVerdict::AcceptedUnder(g) if g.names.is_empty()
    ));
    assert!(refused(&x(ONLY, "plain", "File")));

    // Through the whole check: both declarations fail, and `when =` cannot
    // rescue it (there is no name to give).
    let kernel = kernel_with(SHAPE);
    for decl in [
        "lib::kernel_accepts!(SYS_X, NetDial);",
        "lib::kernel_refuses!(SYS_X, NetDial);",
        "lib::kernel_accepts!(SYS_X, NetDial, when = fd);",
    ] {
        let main = format!("fn main() {{ {decl} lib::sys_x(); }}");
        let report = run("scrutinee", &kernel, &main, &[("s", LINEAGE, &[])]);
        assert!(
            report
                .problems
                .iter()
                .any(|p| p.contains("inside the scrutinee of the `match`")),
            "{decl}: {report:#?}"
        );
        assert_eq!(report.kind_attested, 0);
    }
}

/// The real body: in the fetch broker's kernel a dial capability is accepted
/// on the main path as well as in slot 1, so the broker's declaration needs
/// no condition; a pipe end likewise in a `pipe` kernel.
#[test]
fn the_real_close_accepts_its_kinds_on_the_main_path() {
    for src in [BEFORE, AFTER] {
        assert_eq!(
            close(src, "neo-test-fetch-broker", "NetDial"),
            KindVerdict::Accepted
        );
        assert_eq!(close(src, "neo-test-pipe", "Pipe"), KindVerdict::Accepted);
    }
    // Take the main arm away and the slot-1 path is all that accepts it.
    let only_slot = AFTER.replacen(
        "        Handle::NetDial { .. } => true,",
        "        Handle::NetDial { .. } => false,",
        1,
    );
    assert_ne!(only_slot, AFTER);
    let v = close(&only_slot, "neo-test-fetch-broker", "NetDial");
    assert!(
        matches!(&v, KindVerdict::AcceptedUnder(g) if g.names.contains("STDOUT_FD")),
        "{v:?}"
    );
}

// ── Relay 996: the other three limits, pinned ────────────────────────────────
//
// Each test states what the check does today for a shape it does not fully
// read. They are limits, written in the note; a change to any of these
// answers should be a deliberate one.

/// Limit 2: a fall-through with its own logic counts as accepting every kind
/// no arm names, even though it may refuse some by rights or state.
#[test]
fn limit_a_fall_through_with_logic_reads_as_accepting() {
    let body = "fn sys_x_impl(a0: u64) -> i64 {
    take(a0, |h| match h {
        Handle::A { .. } => true,
        other => if has_rights(other) { true } else { false },
    }) as i64
}";
    assert!(
        matches!(x(body, "plain", "B"), KindVerdict::CannotTell(_)),
        "the handle is passed on: cannot tell"
    );
    let opaque = "fn sys_x_impl(a0: u64) -> i64 {
    take(a0, |h| match h {
        Handle::A { .. } => true,
        _ => global_policy(),
    }) as i64
}";
    assert_eq!(
        x(opaque, "plain", "B"),
        KindVerdict::Accepted,
        "limit 2: logic that does not name the handle is read as accepting"
    );
}

/// Limit 3: a refusal outside `syscall.rs` is not read, and a helper chain
/// deeper than two is cannot tell.
#[test]
fn limit_refusals_outside_the_file_or_too_deep() {
    let outside = "fn sys_x_impl(a0: u64) -> i64 {
    crate::policy::refuse_some_kinds(a0)?;
    take(a0, |h| match h {
        Handle::A { .. } | Handle::B { .. } => true,
        _ => false,
    }) as i64
}";
    assert_eq!(
        x(outside, "plain", "B"),
        KindVerdict::Accepted,
        "limit 3: the earlier refusal in another file is not seen"
    );
    let deep = "fn sys_x_impl(a0: u64) -> i64 {
    take(a0, |h| match h { Handle::A { .. } => true, other => one(other) }) as i64
}
fn one(h: &Handle) -> bool { match h { Handle::B { .. } => true, other => two(other) } }
fn two(h: &Handle) -> bool { match h { Handle::C { .. } => true, other => three(other) } }
fn three(h: &Handle) -> bool { matches!(h, Handle::D { .. }) }";
    assert_eq!(x(deep, "plain", "B"), KindVerdict::Accepted);
    assert_eq!(
        x(deep, "plain", "C"),
        KindVerdict::Accepted,
        "two helpers down"
    );
    assert!(
        matches!(x(deep, "plain", "D"), KindVerdict::CannotTell(_)),
        "limit 3: the third helper is beyond the depth"
    );
}

/// Limit 4: when one dispatch arm calls two functions, their sorts are
/// pooled: a kind one of them accepts is accepted.
#[test]
fn limit_two_handlers_in_one_arm_are_pooled() {
    let kernel = "pub const SYS_X: u64 = 7;\nconst ENOSYS: i64 = -38;\n\
fn syscall_dispatch(num: u64, a0: u64) -> i64 {\n    match num {\n        SYS_X => first(a0).max(second(a0)),\n        _ => ENOSYS,\n    }\n}\n\
fn first(a0: u64) -> i64 { take(a0, |h| matches!(h, Handle::A { .. })) as i64 }\n\
fn second(a0: u64) -> i64 { take(a0, |h| matches!(h, Handle::B { .. })) as i64 }\n";
    assert_eq!(
        verdict_in(kernel, PLAIN, "plain", "SYS_X", "A"),
        KindVerdict::Accepted
    );
    assert_eq!(
        verdict_in(kernel, PLAIN, "plain", "SYS_X", "B"),
        KindVerdict::Accepted,
        "limit 4: accepted by the second handler only"
    );
    assert!(refused(&verdict_in(kernel, PLAIN, "plain", "SYS_X", "C")));
}
