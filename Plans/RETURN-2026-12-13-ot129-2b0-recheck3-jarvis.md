<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 826 — Jarvis: narrow re-check of OT-129 rung 2b.0

Reviewed the exact requested range `4396a8ef5..670e2deec` (one commit) on
`claude/ot129-pq-2b-0`; the fetched branch tip is `670e2deec`. The RETURN
branch starts at `origin/main`; this file is its only change.

**Result: items 1–2 CLOSED; items 3–7 remain CLOSED.** I found no TOML
spelling of a Cargo target table, supported `rustflags` value, or declared
binary target that this guard misses.

## Rung 2b.0

### 1. CLOSED — TOML parsing catches the commented target table

`tools/xtask/src/serial_pin_tests.rs:63-81` parses each config into a TOML
table, then checks each entry under `target` for its own `rustflags` pin.
`config_problems` reports parse failures at `:95-108`. The exact relay-809
input (`[target.y] # comment`) is now a test at `:265-271`; it finds the
unpinned `target.y` and returns a guard problem. The same test covers spaced
and quoted headers, nested tables, dotted keys, inline tables, pinned
spellings, arrays and Cargo's one-string `rustflags` form at `:273-304`.
The focused suite passed, including the full real-tree image walk.

### 2. CLOSED — commented binary tables are recognized; invalid TOML is
conservatively included

`manifest_declares_binary` parses TOML and counts a non-empty `bin` array;
an unparseable manifest returns `true` so the crate is considered at
`tools/xtask/src/serial_pin_tests.rs:118-128`. `has_binary` includes that
result at `:131-138`. The exact relay-809 `[[bin]] # comment` case, spaced
`[[ bin ]]`, inline `bin` array, and malformed manifest are tested at
`:307-320`; the real scratch-crate walk is checked at `:330-338`.

The config test verifies malformed TOML is returned as a problem at
`:300-304`. Target declarations represented by TOML tables are traversed
regardless of header syntax; supported array and string `rustflags` values
are checked. I found no remaining spelling or binary declaration bypass.

The parser dependency is test-only: `tools/xtask/Cargo.toml:39-42` declares
`toml` under `[dev-dependencies]`, with only `parse` enabled. `cargo tree
--workspace -e normal` showed no TOML parser in normal dependencies; the
xtask dev-dependency inverse tree contains `toml`. Thus no image or shipped
tool links it. The five lockfile additions are `toml`, `toml_edit`,
`toml_datetime`, `serde_spanned`, and `winnow` (`Cargo.lock:2257, 2613,
2625, 2634, 3077`). Registry package metadata reports MIT OR Apache-2.0 for
the first four and MIT for `winnow`.

## Prior closed items

Items 3–7 remain **CLOSED** from relay 809; the reviewed 2b.0 commit does not
touch their implementation or evidence. References below are to the exact
previously reviewed endpoints recorded in
`Plans/RETURN-2026-12-07-ot129-2b0-2b1-recheck2-jarvis.md`.

- **3 CLOSED — measure harness exit codes:** `tools/pq-probe/measure.sh:26,
  62-66` has `set -euo pipefail`, runs the fixture harness normally, and
  explicitly fails if the tampered release is accepted. Prior relay 809
  exercised the verdict stanza with mock exit-status pairs.
- **4 CLOSED — documented `--manifest-path` limitation:**
  `tools/xtask/src/serial_pin_tests.rs:27-31` says builds launched outside
  an image directory do not read that image's cargo config.
- **5 CLOSED — power-cut model's stated enumeration:**
  `tools/signed-manifest-tests/src/trust.rs:898-989, 1038, 1054` groups
  every block exactly once and checks all group masks, every single missing
  block, every prefix and suffix, plus the reader's whole-body checksum
  control. Its stated model is not every possible block subset.
- **6 CLOSED — store obligations and writer order:**
  `docs/THINK-2026-12-07-ot129-2b1-trust-record.md:164` lists the real
  writer's block order first and states the store obligations; the test
  comment at `tools/signed-manifest-tests/src/trust.rs:927` distinguishes
  the encode-byte cut model from the real device writer.
- **7 CLOSED — rotation refusal, rule-6 negative, nonzero manifest hash:**
  `userland/signed-manifest-core/src/trust.rs:434, 517, 551` enforces these
  invariants; `tools/signed-manifest-tests/src/trust.rs:334, 354, 628, 654`
  tests the negative cases and controls. The prior-art survey remains at
  `docs/THINK-2026-12-07-ot129-2b1-trust-record.md:176`.

## Execution and limits

- Ran `cargo test --locked -p xtask serial_pin_tests -- --nocapture` at
  `670e2deec`: 6 passed, 0 failed, including both new TOML regressions and
  the real-tree guard.
- Checked the dependency graph with `cargo tree --locked --workspace -e
  normal` and `cargo tree --locked -p xtask -e dev -i toml`; checked the
  five registry package licence fields.
- No build beyond the focused test, QEMU run, or close-gate run. Semantic
  search health was unavailable; direct reads were used.

Cleanup: removed the relay-created `.relay826-seat` and `.relay826-return`
worktrees after pushing; the test build output was inside `.relay826-seat`.
