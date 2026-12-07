// SPDX-License-Identifier: MPL-2.0
//! The build-time cryptography inventory, first version (OT-129 §7a item 2).
//!
//! `userland/pq-core/crypto-inventory.json` lists every algorithm pq-core
//! adds and every crate in its dependency closure. These tests compare that
//! list with what Cargo resolved, in both directions: a crate or version the
//! list doesn't name fails, and so does a list entry the closure no longer
//! has.

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

use pq_core::{mldsa87, mlkem768, suite};
use serde_json::Value;

use crate::common::repo_root;

type Crates = BTreeSet<(String, String)>;

fn inventory() -> Value {
    let path = repo_root().join("userland/pq-core/crypto-inventory.json");
    serde_json::from_slice(&std::fs::read(path).expect("inventory")).expect("inventory is JSON")
}

fn listed(inv: &Value, section: &str) -> Crates {
    inv[section]
        .as_array()
        .expect("section")
        .iter()
        .map(|e| {
            (
                e["name"].as_str().unwrap().to_owned(),
                e["version"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// Every package in a `Cargo.lock`, with its dependency strings.
fn parse_lock(text: &str) -> BTreeMap<String, BTreeMap<String, Vec<String>>> {
    let mut packages: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    for block in text.split("[[package]]").skip(1) {
        let value = |key: &str| {
            block
                .lines()
                .find_map(|l| l.strip_prefix(&format!("{key} = \"")))
                .map(|l| l.trim_end_matches('"').to_owned())
        };
        let name = value("name").expect("name");
        let version = value("version").expect("version");
        let deps = match block.split_once("dependencies = [") {
            Some((_, rest)) => rest
                .split_once(']')
                .expect("closing bracket")
                .0
                .split('"')
                .skip(1)
                .step_by(2)
                .map(str::to_owned)
                .collect(),
            None => Vec::new(),
        };
        packages.entry(name).or_default().insert(version, deps);
    }
    packages
}

/// The crates reachable from `root` in a lockfile, `root` excluded. This
/// includes optional and platform-specific dependencies that are not built.
fn lock_closure(lock: &str, root: &str) -> Crates {
    let packages = parse_lock(lock);
    let only_version = |name: &str| {
        let versions = packages
            .get(name)
            .unwrap_or_else(|| panic!("{name} not in lockfile"));
        assert_eq!(versions.len(), 1, "{name}: ambiguous version");
        versions.keys().next().unwrap().clone()
    };
    let mut seen = Crates::new();
    let mut todo = vec![(root.to_owned(), only_version(root))];
    while let Some((name, version)) = todo.pop() {
        if !seen.insert((name.clone(), version.clone())) {
            continue;
        }
        for dep in &packages[&name][&version] {
            let mut parts = dep.split(' ');
            let dep_name = parts.next().unwrap();
            let dep_version = parts
                .next()
                .map_or_else(|| only_version(dep_name), str::to_owned);
            todo.push((dep_name.to_owned(), dep_version));
        }
    }
    seen.retain(|(name, _)| name != root);
    seen
}

/// What differs between a closure and a list, as readable lines.
fn differences(closure: &Crates, list: &Crates) -> Vec<String> {
    let mut out = Vec::new();
    for (name, version) in closure.difference(list) {
        out.push(format!(
            "in the closure, not in the inventory: {name} {version}"
        ));
    }
    for (name, version) in list.difference(closure) {
        out.push(format!(
            "in the inventory, not in the closure: {name} {version}"
        ));
    }
    out
}

/// The crates Cargo actually links into pq-core with `pq` on, for this host.
fn linked_closure() -> Crates {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let output = Command::new(cargo)
        .current_dir(repo_root())
        .args(["tree", "-p", "pq-core", "--features", "pq", "-e", "normal"])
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
            (name != "pq-core").then(|| (name.to_owned(), version.to_owned()))
        })
        .collect()
}

#[test]
fn the_linked_closure_is_exactly_the_inventory() {
    let diff = differences(&linked_closure(), &listed(&inventory(), "linked"));
    assert!(diff.is_empty(), "{diff:#?}");
}

#[test]
fn the_lockfile_closure_is_exactly_the_inventory() {
    let inv = inventory();
    let mut list = listed(&inv, "linked");
    let lock_only = listed(&inv, "lockfile_only");
    assert!(
        list.is_disjoint(&lock_only),
        "a crate is listed as both linked and not"
    );
    list.extend(lock_only);
    let lock = std::fs::read_to_string(repo_root().join("Cargo.lock")).unwrap();
    let diff = differences(&lock_closure(&lock, "pq-core"), &list);
    assert!(diff.is_empty(), "{diff:#?}");
}

/// The negative fixture: a closure that gains a crate, or moves a version,
/// is reported.
#[test]
fn an_undeclared_crate_or_version_is_reported() {
    const LOCK: &str = r#"
[[package]]
name = "root"
version = "0.0.1"
dependencies = [
 "known",
 "twice 2.0.0",
]

[[package]]
name = "known"
version = "1.0.0"
dependencies = [
 "sneaky-cipher",
]

[[package]]
name = "sneaky-cipher"
version = "0.1.0"

[[package]]
name = "twice"
version = "1.0.0"

[[package]]
name = "twice"
version = "2.0.0"

[[package]]
name = "unrelated"
version = "9.9.9"
"#;
    let closure = lock_closure(LOCK, "root");
    let crates = |items: &[(&str, &str)]| -> Crates {
        items
            .iter()
            .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
            .collect()
    };
    assert_eq!(
        closure,
        crates(&[
            ("known", "1.0.0"),
            ("sneaky-cipher", "0.1.0"),
            ("twice", "2.0.0")
        ])
    );
    let list = crates(&[("known", "1.0.0"), ("twice", "1.0.0"), ("gone", "3.0.0")]);
    assert_eq!(
        differences(&closure, &list),
        [
            "in the closure, not in the inventory: sneaky-cipher 0.1.0",
            "in the closure, not in the inventory: twice 2.0.0",
            "in the inventory, not in the closure: gone 3.0.0",
            "in the inventory, not in the closure: twice 1.0.0",
        ]
    );
}

/// Every algorithm a linked crate provides is named in the algorithm list,
/// and the offered algorithms carry the sizes and identifiers the code has.
#[test]
fn algorithms_are_named_and_sized() {
    let inv = inventory();
    let algorithms = inv["algorithms"].as_array().unwrap();
    let named: BTreeSet<&str> = algorithms
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        named.len(),
        algorithms.len(),
        "an algorithm is listed twice"
    );
    let mut provided = BTreeSet::new();
    for entry in inv["linked"].as_array().unwrap() {
        for algorithm in entry["provides"].as_array().unwrap() {
            let algorithm = algorithm.as_str().unwrap();
            assert!(
                named.contains(algorithm),
                "{}: provides unnamed {algorithm}",
                entry["name"]
            );
            provided.insert(algorithm);
        }
    }
    assert_eq!(
        provided, named,
        "an algorithm is named that no linked crate provides"
    );

    let find = |name: &str| algorithms.iter().find(|a| a["name"] == name).unwrap();
    let size = |a: &Value, key: &str| a["sizes"][key].as_u64().unwrap() as usize;
    let id = |a: &Value| {
        u16::from_str_radix(a["suite_id"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap()
    };
    let offered: Vec<&str> = algorithms
        .iter()
        .filter(|a| a["status"] == "offered")
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(offered, ["ML-KEM-768", "ML-DSA-87"]);

    let kem = find("ML-KEM-768");
    assert_eq!(size(kem, "private_seed"), mlkem768::SEED_LEN);
    assert_eq!(
        size(kem, "encapsulation_key"),
        mlkem768::ENCAPSULATION_KEY_LEN
    );
    assert_eq!(size(kem, "ciphertext"), mlkem768::CIPHERTEXT_LEN);
    assert_eq!(size(kem, "shared_secret"), mlkem768::SHARED_SECRET_LEN);
    assert_eq!(id(kem), suite::Algorithm::MlKem768.id());

    let dsa = find("ML-DSA-87");
    assert_eq!(size(dsa, "private_seed"), mldsa87::SEED_LEN);
    assert_eq!(size(dsa, "verifying_key"), mldsa87::VERIFYING_KEY_LEN);
    assert_eq!(size(dsa, "signature"), mldsa87::SIGNATURE_LEN);
    assert_eq!(
        size(dsa, "signing_randomness"),
        mldsa87::SIGNING_RANDOMNESS_LEN
    );
    assert_eq!(size(dsa, "max_context"), mldsa87::MAX_CONTEXT_LEN);
    assert_eq!(id(dsa), suite::Algorithm::MlDsa87.id());
}

/// The kill-switch: `pq` is off by default, no image build turns it on, and
/// with it off pq-core links nothing.
#[test]
fn pq_is_off_by_default_and_nothing_else_enables_it() {
    let root = repo_root();
    let manifest = std::fs::read_to_string(root.join("userland/pq-core/Cargo.toml")).unwrap();
    assert!(manifest.contains("\ndefault = []\n"));
    for line in manifest.lines().filter(|l| l.contains("version = ")) {
        if line.starts_with("version") {
            continue;
        }
        assert!(
            line.contains("optional = true"),
            "a dependency that `pq` does not gate: {line}"
        );
    }

    let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap();
    let dependents: Vec<String> = parse_lock(&lock)
        .into_iter()
        .filter(|(_, versions)| {
            versions
                .values()
                .any(|deps| deps.iter().any(|d| d.split(' ').next() == Some("pq-core")))
        })
        .map(|(name, _)| name)
        .collect();
    // Rung 1.2: libneo may depend on pq-core, for the hybrid TLS group. The
    // two test crates are host-only. libneo is in every image, so its
    // dependency is checked below: optional, behind one feature that is off
    // by default and that no manifest turns on.
    assert_eq!(
        dependents,
        ["libneo", "pq-logic-tests", "tls-hybrid-tests"],
        "a crate other than libneo and the tests depends on pq-core"
    );

    let libneo = std::fs::read_to_string(root.join("userland/libneo/Cargo.toml")).unwrap();
    let dependency = libneo
        .lines()
        .find(|l| l.starts_with("pq-core = "))
        .expect("libneo's pq-core dependency");
    assert!(
        dependency.contains("optional = true"),
        "libneo links pq-core unconditionally: {dependency}"
    );
    assert!(libneo.contains("\n[features]\ndefault = []\n"));
    let enabling: Vec<&str> = libneo
        .lines()
        .filter(|l| !l.starts_with('#') && l.contains("pq-core") && *l != dependency)
        .collect();
    assert_eq!(
        enabling,
        [
            "tls-hybrid = [\"dep:pq-core\", \"pq-core/pq\", \"dep:x25519-dalek\", \"dep:subtle\", \"dep:zeroize\"]"
        ],
        "only `tls-hybrid` may turn pq-core on in libneo"
    );
    assert_eq!(
        manifests_enabling_libneo_tls_hybrid(&root),
        Vec::<String>::new(),
        "a manifest turns on libneo's `tls-hybrid`: that puts post-quantum secrets in an image"
    );
}

/// Every manifest under the source trees with a line that names both libneo
/// and `tls-hybrid`. A crate turns the feature on with such a line, whether
/// in its dependency entry or in one of its own features (`libneo/tls-hybrid`).
fn manifests_enabling_libneo_tls_hybrid(root: &std::path::Path) -> Vec<String> {
    fn walk(dir: &std::path::Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let name = entry.file_name();
            if path.is_dir() {
                if name != "target" && name != ".git" && name != "third_party" {
                    walk(&path, found);
                }
            } else if name == "Cargo.toml" && !path.ends_with("libneo/Cargo.toml") {
                let text = std::fs::read_to_string(&path).unwrap();
                if text
                    .lines()
                    .any(|l| !l.trim_start().starts_with('#') && enables_libneo_tls_hybrid(l))
                {
                    found.push(path.display().to_string());
                }
            }
        }
    }
    let mut found = Vec::new();
    for tree in ["userland", "kernel", "tools"] {
        walk(&root.join(tree), &mut found);
    }
    found.sort();
    found
}

fn enables_libneo_tls_hybrid(line: &str) -> bool {
    line.contains("libneo") && line.contains("tls-hybrid")
}

/// The scan above sees both ways a manifest can turn the feature on.
#[test]
fn a_manifest_that_enables_the_hybrid_feature_is_seen() {
    assert!(enables_libneo_tls_hybrid(
        "libneo = { path = \"../libneo\", features = [\"tls-hybrid\"] }"
    ));
    assert!(enables_libneo_tls_hybrid("pq = [\"libneo/tls-hybrid\"]"));
    assert!(!enables_libneo_tls_hybrid(
        "libneo = { path = \"../libneo\", features = [\"tls12\"] }"
    ));
    assert!(!enables_libneo_tls_hybrid("tls-hybrid = []"));
}

/// The workspace crates that exist for the post-quantum work. Everything
/// else is "the other crates" below.
const PQ_CRATES: [&str; 3] = ["pq-core", "pq-logic-tests", "tls-hybrid-tests"];

/// The features Cargo resolves for every package, as `name vX.Y.Z|a,b,c`
/// lines, when the workspace is built without the crates in `exclude`.
fn resolved_features(exclude: &[&str]) -> BTreeSet<String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let mut command = Command::new(cargo);
    command
        .current_dir(repo_root())
        .args(["tree", "--workspace", "--prefix", "none", "-f", "{p}|{f}"])
        // Not `--offline`: resolving the whole workspace reads the manifest
        // of every package in the lockfile, and a build that excludes the
        // kernel has not fetched them all. `--locked` keeps the answer
        // fixed; the crates come from the same registry the build uses.
        .arg("--locked");
    for name in exclude {
        command.args(["--exclude", name]);
    }
    let output = command.output().expect("run cargo tree");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| line.replace(" (*)", "").replace(" (proc-macro)", ""))
        .collect()
}

/// What changes for a crate both sides share: `(package, features without
/// the post-quantum crates, features with them)`.
fn feature_changes(without: &BTreeSet<String>, with: &BTreeSet<String>) -> Vec<String> {
    without
        .difference(with)
        .map(|line| {
            let package = line.split('|').next().unwrap();
            let now: Vec<&str> = with
                .iter()
                .filter(|l| l.split('|').next() == Some(package))
                .map(|l| l.split('|').nth(1).unwrap_or(""))
                .collect();
            format!("{line} -> {}", now.join(" / "))
        })
        .collect()
}

/// The kill-switch, as a regression test (relay 523): in a workspace-wide
/// build Cargo unifies features, so a post-quantum crate can change how a
/// crate it shares with the rest of the tree is built. This fails on any
/// such change that is not listed here with its reason.
///
/// It compares the features resolved for every package with and without the
/// post-quantum crates. A product build is one crate at a time and never
/// includes them, so it gets the "without" side exactly.
#[test]
fn the_pq_crates_change_no_other_crates_features() {
    let without = resolved_features(&PQ_CRATES);
    let with = resolved_features(&[]);
    assert!(
        without.len() > 100,
        "cargo tree listed only {} packages",
        without.len()
    );
    // Sanity: the post-quantum side really is in the second listing only.
    assert!(with.iter().any(|l| l.starts_with("ml-dsa ")));
    assert!(!without.iter().any(|l| l.starts_with("ml-dsa ")));

    let allowed = [
        // fips203, the test-only comparator, turns on subtle's const-generic
        // array impls. Additive, and host tests only.
        "subtle v2.6.1|i128 -> const-generics,i128",
        // hybrid-array (the backends' array type) needs typenum's const-generic
        // conversions. Additive: more trait impls, no changed behaviour.
        "typenum v1.20.1| -> const-generics",
    ];
    assert_eq!(
        feature_changes(&without, &with),
        allowed,
        "a post-quantum crate changed another crate's features in a workspace-wide build"
    );
}

/// The check above reports what it should: a feature added to a shared
/// crate, and nothing for packages only one side has.
#[test]
fn a_changed_feature_is_reported() {
    let set =
        |lines: &[&str]| -> BTreeSet<String> { lines.iter().map(|l| (*l).to_owned()).collect() };
    let without = set(&["sha2 v0.10.9|", "serde v1.0.0|std", "kernel v0.0.1|"]);
    let same = set(&[
        "sha2 v0.10.9|",
        "serde v1.0.0|std",
        "kernel v0.0.1|",
        "ml-kem v0.3.4|alloc",
    ]);
    assert!(feature_changes(&without, &same).is_empty());
    let leaked = set(&[
        "sha2 v0.10.9|std",
        "serde v1.0.0|std",
        "kernel v0.0.1|",
        "ml-kem v0.3.4|",
    ]);
    assert_eq!(feature_changes(&without, &leaked), ["sha2 v0.10.9| -> std"]);
}
