// SPDX-License-Identifier: MPL-2.0
//! No product kernel can reach a test scenario's feature.
//!
//! A `neo-test*` feature selects a QEMU scenario, and `kernel/src/test_harness.rs`
//! (compiled only with `neo-test`, `kernel/src/main.rs`) is where scenario-only
//! grants live: a capability handed to a probe that the product never gives a
//! process (OT-61 S3b's input-system grant is the next one). This test walks the
//! kernel's `[features]` graph from every product root and fails if any
//! `neo-test*` feature is reachable, so such a grant stays out of what ships by a
//! check, not by reading.
//!
//! The roots: the `product` feature; `default` (every build that doesn't opt
//! out); and image A's kernel, which is `default` plus
//! [`crate::PRODUCT_IMAGE_KERNEL_FEATURES`] plus `boot-time`
//! (`build_product_image_kernel`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// `kernel/Cargo.toml`'s `[features]`: each feature and the entries it lists.
fn kernel_features() -> BTreeMap<String, Vec<String>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../kernel/Cargo.toml");
    let text = std::fs::read_to_string(&path).expect("read kernel/Cargo.toml");
    parse_features(&text)
}

/// A small reader for a `[features]` table: `name = [ "a", "b", ... ]`, an
/// array possibly over several lines, with `#` comments. (xtask has no TOML
/// crate; the table is all this needs.)
fn parse_features(text: &str) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    let mut in_features = false;
    let mut current: Option<(String, String)> = None;
    for raw in text.lines() {
        let line = match raw.find('#') {
            // A '#' inside a quoted string would be cut; feature names have none.
            Some(i) => &raw[..i],
            None => raw,
        };
        let trimmed = line.trim();
        if current.is_none() && trimmed.starts_with('[') && !trimmed.contains('=') {
            in_features = trimmed == "[features]";
            continue;
        }
        if !in_features {
            continue;
        }
        if let Some((name, mut body)) = current.take() {
            body.push_str(line);
            if body.contains(']') {
                out.insert(name, quoted(&body));
            } else {
                current = Some((name, body));
            }
            continue;
        }
        if let Some((name, rest)) = trimmed.split_once('=') {
            let name = name.trim().trim_matches('"').to_string();
            let rest = rest.to_string();
            if rest.contains(']') {
                out.insert(name, quoted(&rest));
            } else {
                current = Some((name, rest));
            }
        }
    }
    out
}

/// The double-quoted strings in `s`, in order.
fn quoted(s: &str) -> Vec<String> {
    s.split('"')
        .enumerate()
        .filter(|(i, _)| i % 2 == 1)
        .map(|(_, v)| v.to_string())
        .collect()
}

/// Every feature reachable from `roots` through the table. A `dep:` entry or a
/// `crate/feature` entry is another crate's, not a kernel feature, so the walk
/// doesn't follow it (a kernel feature can't be named that way).
fn closure(features: &BTreeMap<String, Vec<String>>, roots: &[&str]) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut stack: Vec<String> = roots.iter().map(|r| r.to_string()).collect();
    while let Some(f) = stack.pop() {
        if !seen.insert(f.clone()) {
            continue;
        }
        for entry in features.get(&f).into_iter().flatten() {
            if entry.starts_with("dep:") || entry.contains('/') {
                continue;
            }
            stack.push(entry.clone());
        }
    }
    seen
}

fn test_features(set: &BTreeSet<String>) -> Vec<&String> {
    set.iter().filter(|f| f.starts_with("neo-test")).collect()
}

#[test]
fn no_product_root_reaches_a_neo_test_feature() {
    let features = kernel_features();
    // The table must be the real one, or the walk proves nothing.
    assert!(
        features.contains_key("product") && features.contains_key("default"),
        "kernel/Cargo.toml's [features] wasn't read (no `product` or `default`)"
    );
    assert!(
        features.keys().any(|f| f.starts_with("neo-test-")),
        "kernel/Cargo.toml's [features] has no neo-test-* scenario: the reader missed them"
    );

    let mut image: Vec<&str> = vec!["default", "boot-time"];
    image.extend_from_slice(crate::PRODUCT_IMAGE_KERNEL_FEATURES);
    for (root, roots) in [
        ("product", vec!["product"]),
        ("default", vec!["default"]),
        ("image A's kernel", image),
    ] {
        for f in &roots {
            assert!(
                features.contains_key(*f),
                "{root}: `{f}` is not a kernel feature (the product list and Cargo.toml disagree)"
            );
        }
        let reach = closure(&features, &roots);
        let bad = test_features(&reach);
        assert!(
            bad.is_empty(),
            "{root} reaches test scenario features {bad:?}: a scenario-only grant in test_harness.rs would ship"
        );
    }
}

/// Kernel features that are test-only but not `neo-test*`: each forces a
/// failure or turns a guard off, and none may reach a product kernel.
const KERNEL_TEST_ONLY: &[&str] = &[
    // Every CMOS register reads 0xFF: the wall clock falls back to
    // boot-relative time.
    "rtc-epoch-force-invalid",
    // The block I/O gate off (its own `compile_error!` also needs `neo-test`).
    "virtio-blk-io-gate-off",
];

/// Nor does a product root reach a kernel feature that is test-only by name
/// (`-test`, `-control`, a witness, probe or fixture: the userland rule,
/// `product_userland_features_tests::is_test_only`) or by
/// [`KERNEL_TEST_ONLY`].
#[test]
fn no_product_root_reaches_a_test_only_kernel_feature() {
    let features = kernel_features();
    for f in KERNEL_TEST_ONLY {
        assert!(
            features.contains_key(*f),
            "`{f}` is no longer a kernel feature: update KERNEL_TEST_ONLY"
        );
    }
    let mut image: Vec<&str> = vec!["default", "boot-time"];
    image.extend_from_slice(crate::PRODUCT_IMAGE_KERNEL_FEATURES);
    for (root, roots) in [
        ("product", vec!["product"]),
        ("default", vec!["default"]),
        ("image A's kernel", image),
    ] {
        let bad: Vec<String> = closure(&features, &roots)
            .into_iter()
            .filter(|f| {
                crate::product_userland_features_tests::is_test_only(f)
                    || KERNEL_TEST_ONLY.contains(&f.as_str())
            })
            .collect();
        assert!(
            bad.is_empty(),
            "{root} reaches test-only kernel features {bad:?}"
        );
    }
}

/// The walk itself, on a hand-written table: it follows bare names, skips
/// `dep:` and `crate/feature` entries, and finds a test feature two steps away.
#[test]
fn the_walk_finds_a_test_feature_two_steps_away() {
    let table = parse_features(
        "[package]\nname = \"k\"\n\n[features]\n\
         default = [\"a\"]\n\
         a = [\n    \"b\", # a comment\n    \"dep:x\",\n    \"y/z\",\n]\n\
         b = [\"neo-test-leak\"]\n\
         neo-test-leak = []\n\
         clean = [\"dep:x\"]\n\n[dependencies]\nx = \"1\"\n",
    );
    assert_eq!(
        table.get("a"),
        Some(&vec![
            "b".to_string(),
            "dep:x".to_string(),
            "y/z".to_string()
        ])
    );
    let leak = closure(&table, &["default"]);
    assert_eq!(test_features(&leak), vec!["neo-test-leak"]);
    assert!(test_features(&closure(&table, &["clean"])).is_empty());
    // [dependencies] isn't read as features.
    assert!(!table.contains_key("x"));
}
