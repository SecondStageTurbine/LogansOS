// SPDX-License-Identifier: MPL-2.0
//! The cryptography inventory for `signed-manifest-core`, and the
//! kill-switch: what links this crate, and what it links.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

use pq_core::suite::Algorithm;
use serde_json::Value;

type Crates = BTreeSet<(String, String)>;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn json(path: &str) -> Value {
    serde_json::from_slice(&std::fs::read(repo_root().join(path)).expect(path)).expect("JSON")
}

fn listed(inventory: &Value) -> Crates {
    inventory["linked"]
        .as_array()
        .expect("linked")
        .iter()
        .map(|e| {
            (
                e["name"].as_str().unwrap().to_owned(),
                e["version"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// The crates Cargo links into `signed-manifest-core` on this host, proc
/// macros included, the crate itself excluded.
fn linked_closure() -> Crates {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let output = Command::new(cargo)
        .current_dir(repo_root())
        .args(["tree", "-p", "signed-manifest-core", "-e", "normal"])
        .args(["--prefix", "none", "--locked", "--offline"])
        .output()
        .expect("run cargo tree");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| {
            let mut parts = line.split(' ');
            let name = parts.next()?;
            let version = parts.next()?.strip_prefix('v')?;
            (name != "signed-manifest-core").then(|| (name.to_owned(), version.to_owned()))
        })
        .collect()
}

#[test]
fn the_linked_closure_is_pq_cores_inventory_plus_ours() {
    let ours = json("userland/signed-manifest-core/crypto-inventory.json");
    let base = json("userland/pq-core/crypto-inventory.json");
    let (ours, base) = (listed(&ours), listed(&base));
    assert!(ours.is_disjoint(&base), "a crate is in both inventories");
    let mut expected: Crates = ours.union(&base).cloned().collect();
    expected.insert(("pq-core".to_owned(), "0.0.1".to_owned()));

    let closure = linked_closure();
    let undeclared: Vec<_> = closure.difference(&expected).collect();
    let stale: Vec<_> = expected.difference(&closure).collect();
    assert!(
        undeclared.is_empty(),
        "linked, not in an inventory: {undeclared:?}"
    );
    assert!(stale.is_empty(), "in an inventory, not linked: {stale:?}");
}

#[test]
fn algorithms_are_named_and_sized() {
    let inventory = json("userland/signed-manifest-core/crypto-inventory.json");
    let algorithms = inventory["algorithms"].as_array().unwrap();
    let named: BTreeSet<&str> = algorithms
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        named.len(),
        algorithms.len(),
        "an algorithm is listed twice"
    );
    for entry in inventory["linked"].as_array().unwrap() {
        for algorithm in entry["provides"].as_array().unwrap() {
            let algorithm = algorithm.as_str().unwrap();
            assert!(
                named.contains(algorithm),
                "{}: provides unnamed {algorithm}",
                entry["name"]
            );
        }
    }

    let find = |name: &str| algorithms.iter().find(|a| a["name"] == name).unwrap();
    let id = |a: &Value| {
        u16::from_str_radix(a["suite_id"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap()
    };
    let size = |a: &Value, key: &str| a["sizes"][key].as_u64().unwrap() as usize;
    let offered: Vec<&str> = algorithms
        .iter()
        .filter(|a| a["status"] == "offered")
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(offered, ["Ed25519", "SHA-512"]);

    let ed25519 = find("Ed25519");
    assert_eq!(id(ed25519), Algorithm::Ed25519.id());
    assert_eq!(
        size(ed25519, "public_key"),
        signed_manifest_core::keys::ED25519_PUBLIC_KEY_LEN
    );
    assert_eq!(
        size(ed25519, "signature"),
        signed_manifest_core::envelope::ED25519_SIGNATURE_LEN
    );
    let sha512 = find("SHA-512");
    assert_eq!(id(sha512), Algorithm::Sha512.id());
    assert_eq!(
        size(sha512, "digest"),
        signed_manifest_core::release::DIGEST_LEN
    );
    assert_eq!(
        size(sha512, "key_identifier"),
        signed_manifest_core::keys::KEY_ID_LEN
    );
    assert_eq!(id(find("ML-DSA-87")), Algorithm::MlDsa87.id());
}

/// The kill-switch: the host signer and this test crate link the contract;
/// the kernel links it only behind `signed-install` (rung 2b.3), which no
/// default build turns on, and never with signing. Signing is behind a
/// feature that is off by default.
#[test]
fn nothing_else_depends_on_the_contract() {
    let lock = std::fs::read_to_string(repo_root().join("Cargo.lock")).unwrap();
    let dependents = |target: &str| -> Vec<String> {
        lock.split("[[package]]")
            .skip(1)
            .filter(|block| {
                block
                    .split_once("dependencies = [")
                    .is_some_and(|(_, deps)| {
                        deps.split('"')
                            .skip(1)
                            .step_by(2)
                            .any(|d| d.split(' ').next() == Some(target))
                    })
            })
            .map(|block| {
                let name = block
                    .lines()
                    .find_map(|l| l.strip_prefix("name = \""))
                    .unwrap();
                name.trim_end_matches('"').to_owned()
            })
            .collect()
    };
    // The host signer, this test crate and xtask (which signs test media
    // and checks every signed image it builds) are in no image. The kernel
    // is the one image crate, and only with its feature.
    assert_eq!(
        dependents("signed-manifest-core"),
        [
            "neo-sign",
            "neoplutarch-kernel",
            "signed-manifest-tests",
            "xtask"
        ]
    );
    let kernel = std::fs::read_to_string(repo_root().join("kernel/Cargo.toml")).unwrap();
    let lines_with = |needle: &str| -> Vec<&str> {
        kernel
            .lines()
            .filter(|l| !l.trim_start().starts_with('#') && l.contains(needle))
            .collect()
    };
    // Optional, verify only (no `sign`), turned on by exactly one feature.
    assert_eq!(
        lines_with("signed-manifest-core"),
        [
            r#"signed-manifest-core = { path = "../userland/signed-manifest-core", optional = true }"#,
            r#"signed-install = ["installer", "inference-stack", "inference-stack-wide-guard", "dep:signed-manifest-core"]"#,
        ]
    );
    // Nothing a default build has turns that feature on.
    let default = kernel
        .lines()
        .find(|l| l.starts_with("default = ["))
        .expect("the kernel's default features");
    let mut reached: Vec<&str> = default.split('"').skip(1).step_by(2).collect();
    let mut next = 0;
    while next < reached.len() {
        let prefix = format!("{} = [", reached[next]);
        if let Some(line) = kernel.lines().find(|l| l.starts_with(&prefix)) {
            for feature in line.split('"').skip(1).step_by(2) {
                if !reached.contains(&feature) {
                    reached.push(feature);
                }
            }
        }
        next += 1;
    }
    assert!(
        !reached.contains(&"signed-install") && !reached.contains(&"dep:signed-manifest-core"),
        "a default kernel build must not link the verifier: {reached:?}"
    );

    let manifest =
        std::fs::read_to_string(repo_root().join("userland/signed-manifest-core/Cargo.toml"))
            .unwrap();
    assert!(manifest.contains("\ndefault = []\n"));
    // `sign` turns on no dependency. (It turned on `zeroize` while the
    // signer drew a seed into a buffer of its own; rung 2b.0 draws it
    // straight into the `Secret`, so there is no buffer to wipe.)
    assert!(manifest.contains("\nsign = []\n"));
    assert!(!manifest.lines().any(|l| l.starts_with("zeroize = ")));
}
