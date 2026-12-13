<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 836 — Seat P tooling review

Reviewed exact ranges `7d14df2e8..f08bbb380` on `backup/relay-lint-overdue` and `3ff30fcaf..9cf142a0f` on `backup/land-check-fresh`; the branch tips matched the named commits.

1. **Overdue age and limit — FAIL.** The blame source and line-reset behavior are present (`scripts/relay-queue-lint.sh:149-156`), but the implementation floors elapsed time before comparing it (`:220-224`). A line 12 hours and 1 second old with `--stale-hours 12` produces `int(12.000...) == 12` and is omitted, although it is more than 12 hours old. The authored test covers whole-hour boundaries and an edited line (`tools/xtask/src/relay_queue_lint_tests.rs:265-329`), but not this boundary.

2. **RETURNED/WITHDRAWN and NOTE handling — PASS.** RETURNED markers use both dated and undated accepted forms (`scripts/relay-queue-lint.sh:213`); bold WITHDRAWN notes and withdrawn queue lines are excluded (`:220-222`); NOTE lines are not counted or checked as relays (`:174`, `:181-184`). The fixed-clock test exercises returned, both withdrawn forms, and NOTE cases (`tools/xtask/src/relay_queue_lint_tests.rs:275-285`).

3. **Local/read-only behavior and `--queue` — FAIL.** Ref lookup, tree reading, and blame use local Git refs without fetch, curl, gh, or push (`scripts/relay-queue-lint.sh:109-116`, `:152-159`), and the existing read-only test checks the script for those operations (`tools/xtask/src/relay_queue_lint_tests.rs:203-238`). However, when `--queue FILE` is supplied the history check is silently skipped (`scripts/relay-queue-lint.sh:149-152`); the command only emits the generic `no findings` message (`:246-253`) and never says that check 6 was skipped. The authored test asserts no finding but does not assert a skip notice (`tools/xtask/src/relay_queue_lint_tests.rs:331-333`).

4. **Fixed-clock output tests — PASS.** `--now` is validated and used as the clock (`scripts/relay-queue-lint.sh:79`, `:105-107`, `:163-164`); the test pins queue ages, threshold behavior, `--from`, disabled mode, wrapper output, and the no-overdue case to fixed epochs (`tools/xtask/src/relay_queue_lint_tests.rs:265-375`).

5. **Stale-folder refusals and repair commands — FAIL.** The correct-folder path is exercised and lands successfully; stale HEAD, GitHub-main mismatch, unreadable GitHub, `MAIN_REF`, and dirty-script paths are reachable in the authored test (`tools/xtask/src/batch_scripts_tests.rs:1103-1159`). The stale HEAD and GitHub-mismatch refusals name repair commands (`scripts/batch-land-check.sh:77-83`), but the unreadable-GitHub refusal does not (`:71-74`), and the dirty-`scripts/` refusal does not (`:85-87`). In addition, `git status --porcelain --untracked-files=no` ignores untracked files under `scripts/` (`:85`), so it does not enforce “no uncommitted change” literally. The correct-folder landing itself passed in the test (`tools/xtask/src/batch_scripts_tests.rs:1115-1124`).

6. **Landing decision unchanged — PASS.** After the new exit-8 preflight, the prior record, stack, member, tree, and landing decision logic remains in place unchanged (`scripts/batch-land-check.sh:90-169`); the diff adds only the preflight and documentation before that logic.

7. **Refusal-test coverage — PASS.** The stale-folder test has assertions for correct operation, stale HEAD, remote-main mismatch, unreadable GitHub, `MAIN_REF` mismatch, and dirty scripts (`tools/xtask/src/batch_scripts_tests.rs:1115-1159`). The overdue test has fixed-clock coverage for the new lint behavior (`tools/xtask/src/relay_queue_lint_tests.rs:265-375`).

Ran: `cargo test -p xtask relay_queue_lint_tests -- --nocapture` — 5 passed; `cargo test -p xtask batch_scripts_tests -- --nocapture` — 15 passed. Also ran each newly added test individually; both passed. Did not run QEMU or a full workspace build. No semantic-index query was needed; the changed files and tests were directly identified from the named ranges.

Cleanup: removed the two throwaway review worktrees after testing; no other files or worktrees were created by this review.
