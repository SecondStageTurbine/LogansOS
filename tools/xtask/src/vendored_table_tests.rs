// SPDX-License-Identifier: MPL-2.0
//! `third_party/ot61-browser/VENDORED.md`'s crate table must be exactly what
//! `gen-vendored-table.py` prints. The script failed on main for a while
//! (`KeyError: 'servo-script-bindings-0.8.0'`: S1's patched crates had no
//! entry in its `PATCHED_CRATE_SHA256`) and nothing ran it, so nothing
//! noticed. Running its `--check` here puts it in the host job and in every
//! seat's close-gate: a crash or a stale table fails the test.

use std::path::Path;
use std::process::Command;

#[test]
fn ot61_browser_vendored_table_is_the_generators() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../third_party/ot61-browser/gen-vendored-table.py");
    // python3 missing is a failure, not a skip: a check that quietly doesn't
    // run is what this test exists to end.
    let out = Command::new("python3")
        .arg("-I")
        .arg(&script)
        .arg("--check")
        .output()
        .expect("python3 must be on PATH to check VENDORED.md's crate table");
    assert!(
        out.status.success(),
        "gen-vendored-table.py --check failed ({}):\n{}{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
