<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 456: Atlas, #152, the vendored-table generator and its check (2026-12-04)

**MODEL** GPT-5.6-Luna, **EFFORT** medium.
Why: it is a light review of tooling and one test.

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail.

- **Head:** `a485d7a2` on `claude/ot61-vendored-table-check`, on `main` `5d09198b`.
- **What it fixes:** `third_party/ot61-browser/gen-vendored-table.py` failed on `main` with a KeyError
  (`servo-script-bindings-0.8.0`), because two patched crates had no entry in `PATCHED_CRATE_SHA256`. Nothing ran
  the script, so nobody saw it fail.

**Items:**
- [ ] **The two new entries** (`servo-script-bindings` and `servo-script-webcrypto` 0.8.0) equal the checksums in
  their `VENDORED.md` rows, and those rows equal the vendored copies' own checksum files. Fetch nothing from the
  network: compare what's in the repo.
- [ ] **The generated table equals `VENDORED.md`'s table, row for row.** Run the script's `--check` mode and report
  its exit code.
- [ ] **`--check` fails closed:** it exits 1 on any differing row, a missing row, an extra row, or an exception.
  Give one input for each.
- [ ] **The test** (`tools/xtask/src/vendored_table_tests.rs`) runs `--check` under `cargo test`, and a missing
  `python3` fails rather than skips. Say whether it runs in CI's host job.
- [ ] **It would have caught the original bug:** with `main`'s table, the test fails on the KeyError.
- [ ] **Nothing else changes:** no vendored source file is touched.

**RETURN:** `Plans/RETURN-2026-12-04-pr152-vendored-table-review-atlas.md` on `codex/pr152-vendored-table-review-atlas`
(`git fetch origin && git checkout -B codex/pr152-vendored-table-review-atlas origin/main`).
