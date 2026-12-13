// SPDX-License-Identifier: MPL-2.0
//! `neo-sign`, run as a program.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use signed_manifest_tests::oracle;

/// A fresh directory for one test.
fn dir(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("neo-sign-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_neo-sign"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run neo-sign")
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let output = run(dir, args);
    assert!(
        output.status.success(),
        "{args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// The command fails with exit code 1 and this text in its message.
fn fails(dir: &Path, args: &[&str], expected: &str) {
    let output = run(dir, args);
    let message = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{args:?}: {message}");
    assert!(
        message.contains(expected),
        "{args:?}: `{message}` lacks `{expected}`"
    );
}

fn seed(dir: &Path, name: &str, ed25519: &[u8; 32], mldsa87: &[u8; 32]) {
    std::fs::write(dir.join(name), [ed25519.as_slice(), mldsa87].concat()).unwrap();
}

/// Lay down the fixture's seeds, public files and artifacts.
fn fixture(name: &str) -> PathBuf {
    let d = dir(name);
    seed(
        &d,
        "root_a.seed",
        &oracle::ROOT_A_ED25519_SEED,
        &oracle::ROOT_A_MLDSA87_SEED,
    );
    seed(
        &d,
        "release_1.seed",
        &oracle::RELEASE_1_ED25519_SEED,
        &oracle::RELEASE_1_MLDSA87_SEED,
    );
    seed(
        &d,
        "root_b.seed",
        &oracle::ROOT_B_ED25519_SEED,
        &oracle::ROOT_B_MLDSA87_SEED,
    );
    seed(
        &d,
        "release_2.seed",
        &oracle::RELEASE_2_ED25519_SEED,
        &oracle::RELEASE_2_MLDSA87_SEED,
    );
    for key in ["release_1", "release_2"] {
        ok(
            &d,
            &[
                "public",
                "--seed",
                &format!("{key}.seed"),
                "--out",
                &format!("{key}.pub"),
            ],
        );
    }
    std::fs::write(d.join("boot.iso"), oracle::BOOT_ISO).unwrap();
    std::fs::write(d.join("kernel.bin"), oracle::KERNEL).unwrap();
    d
}

const ROOT_V1: [&str; 15] = [
    "root",
    "--seed",
    "root_a.seed",
    "--release-public",
    "release_1.pub",
    "--out",
    "root_v1.bin",
    "--root-version",
    "1",
    "--policy-epoch",
    "1",
    "--release-key-version",
    "1",
    "--min-release-key-version",
    "1",
];

const RELEASE: [&str; 29] = [
    "release",
    "--seed",
    "release_1.seed",
    "--out",
    "release.bin",
    "--release-key-version",
    "1",
    "--policy-epoch",
    "1",
    "--kernel-root-version",
    "1",
    "--sequence",
    "7",
    "--applies-over",
    "3",
    "--product",
    "logansos",
    "--platform",
    "x86_64-uefi",
    "--version",
    "0.1.2.345",
    "--created",
    "1800000000",
    "--expires",
    "1900000000",
    // Given kernel first: the tool puts artifacts in the manifest's order.
    "--artifact",
    "kernel:kernel:kernel.bin",
    "--artifact",
    "boot-image:boot.iso:boot.iso",
];

const VERIFY: [&str; 17] = [
    "verify",
    "--root",
    "root_v1.bin",
    "--manifest",
    "release.bin",
    "--product",
    "logansos",
    "--platform",
    "x86_64-uefi",
    "--installed-key-version",
    "1",
    "--installed-sequence",
    "5",
    "--policy-epoch",
    "1",
    "--now",
    "1850000000",
];

/// The tool, given the fixture's seeds and values, writes the hand-laid
/// fixture objects byte for byte, and verifies them.
#[test]
fn it_reproduces_the_hand_laid_fixture() {
    let d = fixture("fixture");
    assert_eq!(
        std::fs::read(d.join("release_1.pub")).unwrap(),
        [
            oracle::openssl("public.release_1"),
            oracle::mldsa87_public(&oracle::RELEASE_1_MLDSA87_SEED)
        ]
        .concat()
    );

    ok(&d, &ROOT_V1);
    assert_eq!(
        std::fs::read(d.join("root_v1.bin")).unwrap(),
        oracle::root_v1_object()
    );

    ok(&d, &RELEASE);
    assert_eq!(
        std::fs::read(d.join("release.bin")).unwrap(),
        oracle::release_object()
    );

    ok(
        &d,
        &[
            "root",
            "--seed",
            "root_b.seed",
            "--previous-seed",
            "root_a.seed",
            "--release-public",
            "release_2.pub",
            "--out",
            "root_v2.bin",
            "--root-version",
            "2",
            "--policy-epoch",
            "2",
            "--release-key-version",
            "2",
            "--min-release-key-version",
            "2",
        ],
    );
    assert_eq!(
        std::fs::read(d.join("root_v2.bin")).unwrap(),
        oracle::root_v2_rotation()
    );

    let mut verify = VERIFY.to_vec();
    verify.extend([
        "--artifact",
        "boot-image:boot.iso:boot.iso",
        "--artifact",
        "kernel:kernel:kernel.bin",
    ]);
    let report = ok(&d, &verify);
    assert!(report.starts_with("ok: Release manifest, sequence 7, version 0.1.2.345, 2 artifacts"));

    // After the rotation the first release key is retired.
    let mut rotated = VERIFY.to_vec();
    rotated.extend(["--rotation", "root_v2.bin"]);
    fails(&d, &rotated, "UntrustedReleaseKey");
}

/// The release names the root its kernel was built against. The argument is
/// required, and a release whose kernel was built against a newer root than
/// the device trusts is refused by `verify`.
#[test]
fn the_kernel_root_version_is_required_and_checked() {
    let d = fixture("kernel-root");
    ok(&d, &ROOT_V1);

    let without: Vec<&str> = RELEASE
        .iter()
        .copied()
        .enumerate()
        .filter(|(i, arg)| {
            *arg != "--kernel-root-version"
                && RELEASE[i.saturating_sub(1)] != "--kernel-root-version"
        })
        .map(|(_, arg)| arg)
        .collect();
    assert_eq!(without.len(), RELEASE.len() - 2);
    fails(&d, &without, "--kernel-root-version");
    assert!(!d.join("release.bin").exists(), "nothing was written");

    // Signed for a kernel built against root 2; the device trusts root 1.
    let mut newer: Vec<&str> = RELEASE.to_vec();
    let at = newer
        .iter()
        .position(|a| *a == "--kernel-root-version")
        .unwrap();
    newer[at + 1] = "2";
    ok(&d, &newer);
    fails(&d, &VERIFY, "KernelRoot");

    // The fixture's value, 1, verifies.
    ok(&d, &RELEASE);
    ok(&d, &VERIFY);
}

#[test]
fn verify_refuses_what_the_contract_refuses() {
    let d = fixture("refuse");
    ok(&d, &ROOT_V1);
    ok(&d, &RELEASE);
    ok(&d, &VERIFY);

    let with = |change: &[(&str, &str)]| -> Vec<String> {
        let mut args: Vec<String> = VERIFY.iter().map(|s| (*s).to_owned()).collect();
        for (name, value) in change {
            let at = args.iter().position(|a| a == name).unwrap();
            args[at + 1] = (*value).to_owned();
        }
        args
    };
    let refused = |change: &[(&str, &str)], expected: &str| {
        let args = with(change);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        fails(&d, &args, expected);
    };
    refused(&[("--installed-sequence", "7")], "Rollback");
    refused(&[("--installed-key-version", "2")], "Rollback");
    // Under a lower installed key version the release starts a new
    // numbering, and may not name a release it applies over.
    refused(&[("--installed-key-version", "0")], "TooOldToUpgrade");
    refused(&[("--installed-sequence", "2")], "TooOldToUpgrade");
    refused(&[("--policy-epoch", "2")], "PolicyEpoch");
    refused(&[("--product", "otheros")], "WrongDevice");
    refused(&[("--now", "1900000001")], "Expired");

    // One changed byte in the manifest; a manifest offered as the root.
    let mut bytes = std::fs::read(d.join("release.bin")).unwrap();
    bytes[64] ^= 1;
    std::fs::write(d.join("tampered.bin"), bytes).unwrap();
    refused(&[("--manifest", "tampered.bin")], "refused");
    refused(&[("--root", "release.bin")], "WrongRole");

    // An artifact whose bytes are not the manifest's, and one it doesn't list.
    std::fs::write(d.join("other.bin"), b"kernel?").unwrap();
    let mut args = VERIFY.to_vec();
    args.extend(["--artifact", "kernel:kernel:other.bin"]);
    fails(&d, &args, "ArtifactMismatch");
    let mut args = VERIFY.to_vec();
    args.extend(["--artifact", "model:kernel:kernel.bin"]);
    fails(&d, &args, "UnknownArtifact");
}

#[test]
fn keygen_takes_its_seed_from_the_entropy_file_and_keeps_it_private() {
    let d = dir("keygen");
    let entropy: Vec<u8> = (0..64).collect();
    std::fs::write(d.join("entropy"), &entropy).unwrap();
    let args = [
        "keygen",
        "--out-seed",
        "k.seed",
        "--out-public",
        "k.pub",
        "--entropy",
        "entropy",
    ];
    ok(&d, &args);
    assert_eq!(std::fs::read(d.join("k.seed")).unwrap(), entropy);
    assert_eq!(std::fs::read(d.join("k.pub")).unwrap().len(), 2624);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(d.join("k.seed"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "the seed file is readable by others");
    }
    // `public` derives the same public file from the seed.
    ok(&d, &["public", "--seed", "k.seed", "--out", "again.pub"]);
    assert_eq!(
        std::fs::read(d.join("k.pub")).unwrap(),
        std::fs::read(d.join("again.pub")).unwrap()
    );

    // An existing seed is never overwritten.
    let output = run(&d, &args);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(std::fs::read(d.join("k.seed")).unwrap(), entropy);

    // Too little entropy is an error, and no key is written.
    std::fs::write(d.join("short"), [7u8; 63]).unwrap();
    fails(
        &d,
        &[
            "keygen",
            "--out-seed",
            "s.seed",
            "--out-public",
            "s.pub",
            "--entropy",
            "short",
        ],
        "too few bytes",
    );
    assert!(!d.join("s.seed").exists() && !d.join("s.pub").exists());

    // The real source works too.
    #[cfg(unix)]
    {
        ok(
            &d,
            &["keygen", "--out-seed", "r.seed", "--out-public", "r.pub"],
        );
        assert_ne!(std::fs::read(d.join("r.seed")).unwrap(), entropy);
    }
}

#[test]
fn hedged_signing_differs_and_fails_without_entropy() {
    let d = fixture("hedged");
    ok(&d, &ROOT_V1);
    let mut hedged = RELEASE.to_vec();
    hedged.push("--hedged");
    std::fs::write(d.join("entropy"), [9u8; 32]).unwrap();
    hedged.extend(["--entropy", "entropy"]);
    ok(&d, &hedged);
    assert_ne!(
        std::fs::read(d.join("release.bin")).unwrap(),
        oracle::release_object()
    );
    ok(&d, &VERIFY);

    std::fs::write(d.join("entropy"), [9u8; 31]).unwrap();
    fails(&d, &hedged, "signing failed");
}

#[test]
fn bad_command_lines_are_refused() {
    let d = fixture("usage");
    fails(&d, &[], "no command");
    fails(&d, &["sign"], "unknown command");
    fails(&d, &["public", "--seed"], "--seed needs a value");
    fails(
        &d,
        &["public", "--seed", "root_a.seed"],
        "--out is required",
    );
    fails(
        &d,
        &[
            "public",
            "--seed",
            "root_a.seed",
            "--out",
            "x",
            "--force",
            "1",
        ],
        "unknown option",
    );
    fails(
        &d,
        &["public", "--seed", "boot.iso", "--out", "x"],
        "exactly 64 bytes",
    );
    fails(
        &d,
        &["public", "--seed", "a", "--seed", "b", "--out", "x"],
        "more than once",
    );

    let change = |name: &str, value: &str| -> Vec<String> {
        let mut args: Vec<String> = RELEASE.iter().map(|s| (*s).to_owned()).collect();
        let at = args.iter().position(|a| a == name).unwrap();
        args[at + 1] = value.to_owned();
        args
    };
    for (name, value, expected) in [
        ("--sequence", "seven", "not a valid number"),
        ("--sequence", "0", "breaks a rule"),
        ("--kernel-root-version", "0", "breaks a rule"),
        ("--kernel-root-version", "one", "not a valid number"),
        ("--applies-over", "7", "breaks a rule"),
        ("--product", "LogansOS", "1 to 16 characters"),
        ("--version", "1.2.3", "MAJOR.MINOR.PATCH.BUILD"),
        (
            "--artifact",
            "firmware:kernel:kernel.bin",
            "unknown artifact kind",
        ),
        ("--artifact", "kernel:kernel", "KIND:NAME:FILE"),
        ("--artifact", "kernel:Kernel:kernel.bin", "breaks a rule"),
        ("--artifact", "kernel:kernel:missing.bin", "missing.bin"),
    ] {
        let args = change(name, value);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        fails(&d, &args, expected);
    }
    // A root that names itself as the release key.
    ok(
        &d,
        &["public", "--seed", "root_a.seed", "--out", "root_a.pub"],
    );
    let mut args = ROOT_V1.to_vec();
    args[4] = "root_a.pub";
    fails(&d, &args, "breaks a rule");
}

/// A seed file that is not exactly 64 bytes is refused, short or long.
#[test]
fn a_seed_file_of_the_wrong_length_is_refused() {
    let d = dir("seed-length");
    for length in [0usize, 63, 65, 4096] {
        std::fs::write(d.join("bad.seed"), vec![7u8; length]).unwrap();
        fails(
            &d,
            &["public", "--seed", "bad.seed", "--out", "bad.pub"],
            "a seed file is exactly 64 bytes",
        );
        assert!(!d.join("bad.pub").exists());
    }
}

/// The text of one function in a source file: from `fn name(` to the next
/// line that closes a top-level or method body at the function's own indent.
fn function_body<'a>(source: &'a str, name: &str) -> &'a str {
    let start = source
        .find(&format!("fn {name}("))
        .unwrap_or_else(|| panic!("`fn {name}` is gone; update this guard"));
    let line_start = source[..start].rfind('\n').map_or(0, |i| i + 1);
    let indent = source[line_start..start]
        .chars()
        .take_while(|c| *c == ' ')
        .count();
    let close = format!("\n{}}}\n", " ".repeat(indent));
    let end = source[start..]
        .find(&close)
        .unwrap_or_else(|| panic!("`fn {name}` has no end"));
    &source[start..start + end]
}

/// Source guard for the security read of rung 2a (relay 578, item 3): every
/// buffer that holds a plaintext seed outside a `Secret` is a `Zeroizing`
/// one, so it is wiped on every path out, and a seed is never read into a
/// plain `Vec`.
#[test]
fn every_plaintext_seed_buffer_is_wiped() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tool = std::fs::read_to_string(root.join("src/main.rs")).unwrap();
    let signer =
        std::fs::read_to_string(root.join("../../userland/signed-manifest-core/src/sign.rs"))
            .unwrap();

    // Every byte-array buffer in the functions that touch a seed is wrapped.
    for (source, name) in [
        (&tool, "seed_file"),
        (&tool, "keygen"),
        (&tool, "signing_pair"),
        (&tool, "split_seeds"),
        (&signer, "generate"),
    ] {
        let body = function_body(source, name);
        for (at, _) in body.match_indices("[0u8;") {
            let before = &body[..at];
            let wrapped = before.ends_with("Zeroizing::new(");
            assert!(
                wrapped,
                "`{name}` holds a seed in a plain array: ...{}",
                &body[at.saturating_sub(40)..at + 8]
            );
        }
        for plain in [
            "Vec<u8>",
            "vec![",
            "read(path)",
            "fs::read(",
            ".to_vec()",
            ".to_owned()",
        ] {
            assert!(
                !body.contains(plain),
                "`{name}` may copy a seed into an unwiped buffer: `{plain}`"
            );
        }
    }

    // No seed is made from an array passed by value: the moved-from array
    // would stay behind unwiped. Seeds are written in place.
    for (source, name) in [(&tool, "neo-sign"), (&signer, "the signer")] {
        assert!(
            !source.contains("Secret::from_bytes("),
            "{name} builds a secret from an array by value"
        );
    }
    assert!(function_body(&signer, "generate").contains("Secret::<32>::fill_with("));
    assert!(function_body(&tool, "split_seeds").contains("Secret::copy_from("));

    // The seed file is read through `seed_file` and nowhere else, and both
    // places that make a seed buffer use a wiping one.
    assert!(function_body(&tool, "signing_pair").contains("seed_file(path)"));
    assert!(function_body(&tool, "seed_file").contains("Zeroizing::new([0u8; 64])"));
    assert!(function_body(&tool, "keygen").contains("Zeroizing::new([0u8; 64])"));
    // `generate` has no buffer of its own any more (asserted above: it
    // draws straight into the `Secret`), so there is none to wrap.
    assert!(!function_body(&signer, "generate").contains("[0u8;"));
    // A seed file is opened in one place: `seed_file`, called only by
    // `signing_pair`. No whole-file `read` is given a seed path.
    assert_eq!(
        tool.matches("seed_file(").count(),
        2,
        "definition + one call"
    );
    for line in tool.lines().filter(|l| l.contains("read(")) {
        assert!(
            !line.to_lowercase().contains("seed") || line.contains("read_exact(seeds"),
            "a seed path is read outside `seed_file`: {line}"
        );
    }
}

/// A rotation to version 1 can never be applied (a device takes a rotation
/// only at its root version plus one, and no root has version 0), so the
/// tool refuses it before it reads a seed, signs or writes (relay 577).
#[test]
fn a_rotation_to_version_one_is_refused_before_anything_is_written() {
    let d = fixture("rotation-v1");
    let rotation = |version: &'static str, previous: &'static str| {
        vec![
            "root",
            "--seed",
            "root_b.seed",
            "--previous-seed",
            previous,
            "--release-public",
            "release_1.pub",
            "--out",
            "rotation.bin",
            "--root-version",
            version,
            "--policy-epoch",
            "1",
            "--release-key-version",
            "1",
            "--min-release-key-version",
            "1",
        ]
    };
    for version in ["1", "0"] {
        fails(
            &d,
            &rotation(version, "root_a.seed"),
            "a rotation needs --root-version 2 or higher",
        );
        assert!(!d.join("rotation.bin").exists());
    }
    // It is refused before the previous seed is even opened.
    fails(
        &d,
        &rotation("1", "no-such.seed"),
        "a rotation needs --root-version 2 or higher",
    );
    assert!(!d.join("rotation.bin").exists());

    // Controls: the same command at version 2 signs, and a first root at
    // version 1 without --previous-seed still signs.
    ok(&d, &rotation("2", "root_a.seed"));
    assert!(d.join("rotation.bin").exists());
    let mut first = rotation("1", "root_a.seed");
    let at = first.iter().position(|a| *a == "--previous-seed").unwrap();
    first.drain(at..at + 2);
    let out = first.iter().position(|a| *a == "rotation.bin").unwrap();
    first[out] = "first.bin";
    ok(&d, &first);
    assert!(d.join("first.bin").exists());
}
