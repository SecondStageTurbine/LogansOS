// SPDX-License-Identifier: MPL-2.0
//! The kernel's feature-gated clippy configurations are one list,
//! `kernel/clippy-feature-configs.txt`, read by CI's "Build Checks" job and by
//! `scripts/worker-close-gate.sh`. A commit that broke code under
//! `atrium-compositor-g1` once passed the close-gate, which then built default
//! features only. These tests fail if either reader stops reading the file or
//! grows a list of its own, so the two cannot drift.

use std::collections::BTreeSet;
use std::fs;

use super::workspace_root;

const LIST: &str = "kernel/clippy-feature-configs.txt";
/// How both readers take the list's lines: everything but comments and blanks.
const READ: &str = "grep -Ev '^[[:space:]]*(#|$)'";

fn read(path: &str) -> String {
    fs::read_to_string(workspace_root().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The list's entries, as (name, features).
fn configs() -> Vec<(String, Vec<String>)> {
    read(LIST)
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .map(|l| {
            let (name, features) = l
                .split_once('|')
                .unwrap_or_else(|| panic!("`{l}` is not name|features"));
            (
                name.to_string(),
                features.split(',').map(str::to_owned).collect(),
            )
        })
        .collect()
}

/// The lines of `text` that are themselves a `name|features` entry of the
/// list: a reader that carries one has a list of its own.
fn inline_entries(text: &str) -> Vec<String> {
    let known: BTreeSet<String> = configs()
        .into_iter()
        .map(|(name, features)| format!("{name}|{}", features.join(",")))
        .collect();
    text.lines()
        .map(|l| l.trim().trim_matches('"').to_string())
        .filter(|l| known.contains(l))
        .collect()
}

#[test]
fn the_list_is_well_formed() {
    let configs = configs();
    assert!(configs.len() >= 24, "only {} configurations", configs.len());
    let cargo = read("kernel/Cargo.toml");
    let features = &cargo[cargo.find("\n[features]\n").expect("[features]")..];
    let declared: BTreeSet<&str> = features
        .lines()
        .filter_map(|l| l.split_once(" = [").map(|(name, _)| name.trim()))
        .collect();
    let mut names = BTreeSet::new();
    for (name, list) in &configs {
        assert!(names.insert(name.clone()), "`{name}` is listed twice");
        assert!(
            name.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "`{name}`"
        );
        for feature in list {
            assert!(
                declared.contains(feature.as_str()),
                "`{name}` names `{feature}`, which kernel/Cargo.toml does not declare"
            );
        }
        // Scenarios conflict with each other: at most one per configuration.
        let scenarios = list.iter().filter(|f| f.starts_with("neo-test-")).count();
        assert!(scenarios <= 1, "`{name}` names {scenarios} scenarios");
    }
    // The configuration whose absence from the close-gate let a broken commit
    // through.
    assert!(
        configs
            .iter()
            .any(|(_, list)| list.iter().any(|f| f == "atrium-compositor-g1"))
    );
}

/// The workflow and the close-gate build the same list: each reads the file,
/// the same way, with the same clippy command, and neither has entries inline.
#[test]
fn the_workflow_and_the_close_gate_read_the_same_list() {
    let command =
        "cargo clippy -Zjson-target-spec --features \"${features}\" -- -D warnings -A dead_code";
    let ci = read(".github/workflows/ci.yml");
    let gate = read("scripts/worker-close-gate.sh");
    assert!(
        ci.contains(&format!("mapfile -t configs < <({READ} {LIST})")),
        "ci.yml does not read {LIST}"
    );
    assert!(
        ci.contains(command),
        "ci.yml's feature clippy command changed"
    );
    assert!(
        gate.contains(&format!("FEATURE_CONFIGS={LIST}"))
            && gate.contains(&format!("done < <({READ} \"$FEATURE_CONFIGS\"")),
        "worker-close-gate.sh does not read {LIST}"
    );
    assert!(
        gate.contains(
            "cargo clippy -Zjson-target-spec --features '${entry#*|}' -- -D warnings -A dead_code"
        ),
        "worker-close-gate.sh's feature clippy command changed"
    );
    for (path, text) in [
        (".github/workflows/ci.yml", &ci),
        ("scripts/worker-close-gate.sh", &gate),
    ] {
        let inline = inline_entries(text);
        assert!(
            inline.is_empty(),
            "{path} carries its own entries: {inline:?}"
        );
        assert!(
            !text.contains("configs=("),
            "{path} has an inline configs list"
        );
    }
    // `--quick` is the only way the close-gate skips the list, and it says so.
    assert!(gate.contains("--quick) QUICK=1 ;;"));
    assert!(gate.contains("if [[ \"$QUICK\" -eq 1 ]]; then\n    note \"--quick: SKIPPED"));
}
