<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 786 — Seat P tooling review

Reviewed the named commits exactly: `backup/close-gate-feature-clippy`
`da96d3f99..1c2444e9c` and `backup/relay-queue-lint`
`3226abfe5..3a0cc08e9`. Branch-only review; no CI, close-gate, Docker, kernel
clippy, or QEMU run.

## Result

1. **PASS.** `kernel/clippy-feature-configs.txt:21-44` has exactly 24
   configurations. The pre-change inline array in `.github/workflows/ci.yml`
   also had exactly those 24 entries; the apparent 28 count is not the old
   workflow count. The Build Checks reader rejects an empty list at
   `.github/workflows/ci.yml:1611-1615`.

2. **PASS.** CI reads the file with the shared comment/read convention and
   runs the clippy command at `.github/workflows/ci.yml:1617-1629`.
   `scripts/worker-close-gate.sh:117-135` reads the same list and invokes the
   same `cargo clippy -Zjson-target-spec --features ... -- -D warnings
   -A dead_code` command. `--quick` skips only this list and says so at
   `scripts/worker-close-gate.sh:118-120`; the evidence block records that it
   was skipped at `scripts/worker-close-gate.sh:214-220`.

3. **PASS.** The host test at
   `tools/xtask/src/close_gate_tests.rs:89-132` requires both readers to read
   `kernel/clippy-feature-configs.txt`, rejects inline lists, checks the exact
   command, and checks the quick evidence. The manifest and configuration
   validation at `tools/xtask/src/close_gate_tests.rs:52-87` rejects undeclared
   kernel features and duplicate/malformed configurations.

4. **PASS.** The A diff only replaces the duplicated CI array with the shared
   file reader and adds the corresponding close-gate/test coverage; the normal
   close-gate checks remain. `git diff --check` passed for the range. No
   weakening was observed.

5. **PASS.** `scripts/relay-queue-lint.sh:83-123` implements the four stated
   findings: missing main dispatch, present RETURN without `RETURNED`,
   duplicate number, and `RETURNED` with no main RETURN. The exact-output host
   fixture is at `tools/xtask/src/relay_queue_lint_tests.rs:88-133` and passed.
   Running `bash scripts/relay-queue-lint.sh --ref origin/main` produced 182
   findings (exit 1). Three main-tree spot checks matched the output:

   - queue line 38 / relay 214 has
     `Plans/RETURN-2026-10-31-ot61-c2.3b-review-janus.md` on main but no
     `RETURNED` note;
   - queue lines 317-318 contain both `RELAY 479` and `NOTE 479`, and the
     script reported `relay 479: the number is on 2 lines`;
   - queue line 476 marks relay 637 `RETURNED` but
     `Plans/RETURN-2026-12-06-ot61-net-think-recheck-chad.md` is absent from
     main.

6. **PASS.** The script reads only the selected ref with `git rev-parse`,
   `git ls-tree`, and `git show` at `scripts/relay-queue-lint.sh:61-78`; it
   does not fetch, curl, invoke `gh`, or push. The read-only/usage test at
   `tools/xtask/src/relay_queue_lint_tests.rs:136-177` passed and verified a
   clean status after execution.

7. **PASS.** The B host tests pin the complete expected stdout, exit status,
   and finding count at `tools/xtask/src/relay_queue_lint_tests.rs:100-107`,
   plus clean-queue and argument/error behavior at `:68-84` and `:140-177`.
   All three B tests passed.

## Tests run

- `cargo test -p xtask close_gate_tests -- --nocapture` at `1c2444e9c`: **2
  passed**.
- `cargo test -p xtask relay_queue_lint_tests -- --nocapture` at `3a0cc08e9`:
  **3 passed**.
- `git diff --check` for both review ranges: **passed**.
- No CI or close-gate run, as required by the dispatch.
