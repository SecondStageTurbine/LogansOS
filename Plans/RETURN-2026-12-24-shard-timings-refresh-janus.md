# Relay 1032 — PR #261 shard timing refresh

Reviewed commit `9bf65511ae34524674ed80abc7ddae41d9fe23cc` (`claude/shard-timings-refresh`) against the requested `origin/main` baseline. Scope stayed in test tooling and timing data.

1. **PASS, with log-access limit** — `scripts/refresh-shard-timings.py:69-84` accepts only `result == "pass"` and `attempts` absent/0/1; failed, `pass-retried`, and `rerun-pass` rows are skipped. `:88-124` requires a completed successful run, a complete consistent shard set, successful shard jobs, and timing rows. The timing format in `tools/xtask/src/main.rs:14623-14635` carries result and attempts. No wrongly counted or skipped job log was found; Actions log downloads returned 403 without authenticated `gh` access. The source format fixture at `tools/xtask/src/main.rs:33135` includes a `pass-retried` row, which this filter excludes.

2. **PASS** — `scripts/refresh-shard-timings.py:131-159` renders sorted scenario names and computes median, maximum, and count from the collected measurements; `:134-136` filters to the checkout suite. `:185-186` returns 1 when `--check` finds different table text. I independently compared the table’s 601 unique sorted names with `cargo xtask shard-coverage 1`: exact match.

3. **OPEN (not independently verified)** — the ten named run records are completed/success, and each has eight successful QEMU shard jobs (verified through the public Actions run/job metadata). I could not inspect their job logs or recompute ten table rows’ median, maximum, and run count because GitHub returned 403 for log downloads without an authenticated `gh` token. The table is internally sorted and has 601 rows; this does not substitute for the requested row-by-row log spot-check.

4. **PASS for suite/partition; no behavior change found** — `cargo xtask shard-coverage 8` on `9bf65511a` passed: 601 scenarios, each exactly once across eight shards. Comparing source to the requested baseline, the only source diff is the expected `install_stop_finish` test value at `tools/xtask/src/main.rs:34683-34684`; no scenario implementation or assertion behavior changed. The table scenario set exactly matches the suite, so the table changes only timing values and shard inputs.

5. **PASS** — `tools/xtask/data/shard-timings.tsv:227` gives `install_stop_finish` median 805.7 seconds and max 985.7; `tools/xtask/src/main.rs:34683-34684` pins its derived shard weight to 806. This is an exact data-derived expected value, not a loosened bound.

6. **FAIL as literally stated** — the script reads the repository name from `REPO` at `scripts/refresh-shard-timings.py:168-170` and uses `gh api` at `:46-50`, requiring the existing `gh` authentication token rather than a new secret. However, the “writes nothing outside the table” claim is false when its documented `--logs DIR` option is used: `:173-174` creates that directory and `:115-122` writes cached job logs there. For example, `REPO=SecondStageTurbine/LogansOS scripts/refresh-shard-timings.py --logs ./review-logs 51383508394` writes `review-logs/51383508394-shard1.log` and other shard logs outside the timing table. Without `--logs`, the final write target is only `TABLE` (`:187`).

7. **Assessment** — applying the 90% threshold on main only would not hide the coverage gap permanently if the main push check always runs and is observed: it would still fail after merge. It does remove the PR-time guard, so a PR can merge an unmeasured scenario and only then expose the failure on main; that is a post-merge detection tradeoff.

**Review result:** not fully clear to land from this review: item 3 remains unverified and item 6 fails the literal no-outside-writes check. The implementation evidence for the other checks is as stated above.

**Ran:** `cargo xtask shard-coverage 8` on the reviewed commit (passed). Also checked suite/table name equality and public run/job metadata. Did not run `scripts/refresh-shard-timings.py --check` or the requested log spot-check because authenticated Actions log access and `gh` are unavailable here. No kernel or userland code was reviewed or tested.

Semantic code search was unavailable; direct source reads were used.

Removed the temporary detached review worktree and its build output, then pruned worktree metadata; no other temporary checkout was created.
