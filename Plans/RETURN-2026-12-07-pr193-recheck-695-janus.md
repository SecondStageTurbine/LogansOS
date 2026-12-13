<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 695, #193 narrow re-check

Reviewed Seat P's #193 fix at `35f6cb02a8ad68916ffffd52233fc17dc8a04321`, rebased on `8182e773e3fbed8792e3ec47b6ed0b0ec3418294`.

1. **PASS — all records across all attempts must agree.** `scripts/batch-run-record.sh:73-84` queries every attempt through the run's current attempt and every `Nightly Skip Check` plan job in each, then collects all `batch-record` notices. `:85-95` deduplicates identical records, returns no record with exit 6 (`:86-88`), and rejects multiple distinct records with exit 7 while naming them (`:90-93`). Thus conflicting attempts, multiple notices on one job, and multiple plan jobs in one attempt are rejected.

2. **PASS — the failed-jobs re-run regression still passes.** `tools/xtask/src/batch_scripts_tests.rs:538-553` gives attempt 1 a record and attempt 2's copied plan job no notice; the run still lands using the earlier record. The same test asserts that no record on either attempt returns `NO_RECORD` / exit 6 (`:555-559`). It also exercises disagreements across attempts, notices, and jobs (`:561-593`). Ran `cargo test -p xtask a_run_with_only_its_failed_jobs_re_run_keeps_its_record` at the requested head: passed (1 test).

3. **PASS — the `batch-land-check.sh` change weakens nothing.** The only change there adds “or has records that disagree” to the existing VOID diagnostic at `scripts/batch-land-check.sh:87`; the branch still treats every nonzero record lookup as void and exits 3 at `:85-89`. Existing green, attempt, stack-chain, and landing checks remain in place after that branch (`:90-100` and below).

4. **PASS — the two rebased commits are unchanged.** `git range-diff e8a39b96b^..df61853d4 8182e773e..35f6cb02a^` reports both mappings as `=`: `e8a39b96b = b6139b686` and `df61853d4 = 2ace3b03a`.

5. **PASS — the Test-weakening guard's two flagged lines are explained.** The current #193 PR body has a `Weakened:` heading. Its `batch-run-record.sh` bullet identifies the two `gh api ... || true` lines and explains they pre-existed on main (with the second adding the record-version filter), and that failed/empty lookups remain refused as exit 6. The body also explains the `batch-assemble.sh` hook bypass.
