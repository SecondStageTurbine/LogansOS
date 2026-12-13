<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 848 — Seat P tooling re-check

Reviewed the named commits, not later tips:

- `backup/relay-lint-overdue` `f08bbb380..07b30f5eb`
- `backup/land-check-fresh` `9cf142a0f..eb9c16c9d`

## A — `backup/relay-lint-overdue`

- **Check 6 off unless asked — CLOSED.** `scripts/relay-queue-lint.sh:86,102,114` defaults `stale_hours` to zero and enables the twelve-hour default only for `--overdue`; the regression test at `tools/xtask/src/relay_queue_lint_tests.rs:290-300` verifies an old relay is clean unless requested.
- **Item 1 seconds boundary — CLOSED.** `scripts/relay-queue-lint.sh:246-250` compares seconds directly. `tools/xtask/src/relay_queue_lint_tests.rs:365-375` checks 12 hours plus one second is overdue and exactly 12 hours is not.
- **Item 3 queue diagnostics and `--overdue` refusal — CLOSED.** `scripts/relay-queue-lint.sh:159-170,278` reports the skipped check and repeats it in the no-findings line; `--overdue` with `--queue` exits 2. The test at `tools/xtask/src/relay_queue_lint_tests.rs:340-364` checks stderr, exit status, and the unasked-for case.

The A diff contains only `scripts/overdue-relays.sh`, `scripts/relay-queue-lint.sh`, and `tools/xtask/src/relay_queue_lint_tests.rs`; no unrelated changes found.

## B — `backup/land-check-fresh`

- **Item 5 — OPEN.** The implementation names commands for both refusals at `scripts/batch-land-check.sh:71-74,87-90`, counts untracked `scripts/` files, and treats a failing `git status` as stale. The regression test at `tools/xtask/src/batch_scripts_tests.rs:1100-1186` fails without the GitHub-command message and without untracked-file detection, but it does not induce a failing `git status`; that sub-fix therefore lacks a test that fails without it. The documentation is updated at `CLAUDE.md:751-755`.

The B diff contains only `CLAUDE.md`, `scripts/batch-land-check.sh`, and `tools/xtask/src/batch_scripts_tests.rs`; no unrelated changes found.

## Tests run

- `cargo test -p xtask relay_queue_lint_tests::an_open_relay_queued_long_ago_is_overdue -- --exact --nocapture` — passed (1 test).
- `cargo test -p xtask batch_scripts_tests::a_stale_landing_folder_is_refused -- --exact --nocapture` — passed (1 test).

No QEMU or full build was run. The initial unqualified test-name attempt matched zero tests; it was corrected and the exact tests above were run. No semantic RAG query was needed; the named files and symbols were directly available.

After pushing this RETURN, I removed the two throwaway review worktrees and pruned worktree metadata.
