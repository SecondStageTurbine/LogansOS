<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 635 — Atlas return

Result: PASS

- PASS — `userland/neo-atrium/src/workfield_tests.rs:377-383`: the measured heading and trail are taken from the same `Geometry` used by the Workfield renderer; the test covers both Glass and Reduce Transparency at `:378`.
- PASS — `userland/neo-atrium/src/workfield_tests.rs:383-397`: every pixel in both regions is checked against both `LABEL_PRIMARY` and `LABEL_SECONDARY`; a concrete no-draw mutation (`shown = base.clone()`) fails the `inked > 500` assertion at `:397`.
- PASS — `userland/neo-atrium/src/workfield_tests.rs:399-410`: changed pixels outside the Workfield regions fail, while the two member frames are explicitly excepted.
- PASS — `120c9e284` changes only `userland/neo-atrium/src/workfield_tests.rs`; no production code changes.
- PASS — the commit message names the gap over another client window under the heading or trail, including the near-1:1 white-text failure over a light window.

Verification: `cargo test --manifest-path /tmp/atlas-workfield-review.JCfuxQ/Cargo.toml -p neo-atrium --features workfield every_word_ground_meets_4_5_to_1_on_the_desktop` passed on `120c9e284`.
