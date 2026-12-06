<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 606: OT-133 F3 second re-check (Jarvis)

**Verdict: PASS — relay-594 F3 is CLOSED.**

Reviewed `claude/ot133-wip` at `91a47c7c05b66c3c3581f0ddeec5f4c001fe135f`, the single commit on `6d43acdfd55d408d0633b544a786cabe48ecc7c3`. Read `origin/main:Plans/DISPATCH-2026-12-06-relays-573-575-actionlog-ot133.md`; relay 606 supplies this narrow scope and the updated RETURN branch/path. RETURN branch: `codex/ot133-recheck2-jarvis`. All source references below are at `91a47c7c`. This re-check addresses F3 only.

RAG health at `http://127.0.0.1:8404/health` returned connection refused; used direct source/diff reads.

## F3 — CLOSED / PASS

Both permission controls now pair their sized-G Arthur with a contained WM:

- `arthur-actions-revoke-control`: WM arm starts at `tools/xtask/src/main.rs:9942` and explicitly enables `arthur-contained` at `tools/xtask/src/main.rs:9951`.
- `arthur-action-log-chain-control`: WM arm starts at `tools/xtask/src/main.rs:9953` and explicitly enables `arthur-contained` at `tools/xtask/src/main.rs:9961`.
- Their shared Arthur arm remains at `tools/xtask/src/main.rs:10485`, enabling `arthur-ready-size` at `tools/xtask/src/main.rs:10497`. Arthur's sized-G construction and full-length send check are at `userland/neo-arthur/src/main.rs:643` and `userland/neo-arthur/src/main.rs:652`. Both control WMs now select `arthur_ready` at `userland/neo-init/src/desktop_session.rs:2492`, rather than the feature-off one-byte receive at `userland/neo-init/src/desktop_session.rs:2479`.

The relay-594 input (either permission control with a stat-able 531,000,000-byte model) therefore no longer pairs a nine-byte G sender with the old one-byte receiver. This is source-verified; no VM execution is claimed.

## Regression coverage — PASS

`every_sized_g_arthur_pairs_with_a_contained_wm` at `tools/xtask/src/main.rs:32214` reads the actual WM and Arthur match blocks (`tools/xtask/src/main.rs:32221`) and both crates' feature graphs (`tools/xtask/src/main.rs:32230`). Its feature-table reader is at `tools/xtask/src/main.rs:32160`; its transitive walk has a visited set at `tools/xtask/src/main.rs:32187`.

For each parsed Arthur arm reaching `arthur-ready-size`, the test looks up each corresponding WM name, fails a missing WM arm, and asserts reachability of `arthur-contained` (`tools/xtask/src/main.rs:32235`, `tools/xtask/src/main.rs:32245`). The six current sized-G build names are covered: `desktop-with-model`, `arthur-actions-test`, both permission controls, `arthur-stall-test`, and `arthur-contained-control`. The minimum-six assertion is at `tools/xtask/src/main.rs:32254`. Indirect Arthur coverage follows `arthur-stall-probe` to `arthur-ready-size` (`userland/neo-arthur/Cargo.toml:102`); indirect WM coverage follows `arthur-stall-test` to `arthur-contained` (`userland/neo-init/Cargo.toml:378`).

Verification:

- `git diff --check 6d43acdf..91a47c7c`: passed.
- `cargo test -p xtask every_sized_g_arthur_pairs_with_a_contained_wm`: passed, 1 test.
- Temporarily removed only `arthur-contained` from the revoke-control WM arm: the same test failed (exit 101), naming `arthur-actions-revoke-control` and its feature list.
- Independently removed only `arthur-contained` from the log-chain-control WM arm: the same test failed (exit 101), naming `arthur-action-log-chain-control` and its feature list.
- Restored the source exactly and reran the focused test: passed. No implementation changes retained.

Docs-only RETURN; no close-gate run, disk reclaim, or VM scenario/control run. No remaining F3 failure found in the reviewed build pairings.
