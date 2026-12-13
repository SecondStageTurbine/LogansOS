<!-- SPDX-License-Identifier: CC-BY-4.0 -->
<!-- PR body draft, Seat P, 2026-12-13. Not a PR: the body to use when the PM says to open it. -->
# neo-test: one attempt loop, and a pass that needed a retry says so

Step one of `Plans/NOTE-2026-12-13-neo-test-retry-policy.md`: **visibility only. What is retried does not change.**

## Why

neo-test retries every failed attempt up to four times, whatever failed, and a pass on a later attempt was recorded
as a plain `pass`. In one week of CI, 72 scenario passes in 68 of 907 QEMU jobs came only after a failed attempt,
and 68 of the 83 failed attempts behind them were the scenario's own verdict (the guest's FAIL, or a host-side
assertion or budget). Nothing a reviewer looks at showed it.

## What changes

- **One attempt loop** (`tools/xtask/src/neo_test_retry.rs`) in place of five copies. Every failure is still retried
  up to `NEO_TEST_ATTEMPTS`. The Arthur-memory and OT-90 loops, which printed nothing on a retried pass and no
  serial tail, now print what the others do. The final failed attempt's serial tail is printed in every loop.
- **Each failed attempt has a class**, from facts recorded where they arise (how QEMU ended, a timeout, a host
  launch or attach error, a build failure) and the BEGIN and FAIL frames in that attempt's serial log: `build`,
  `host-attach`, `qemu-abnormal-exit`, `timeout-before-begin`, `timeout-after-begin`, `guest-fail-status`,
  `guest-fail-frame`, `host-assertion`. The class only labels.
- **Timing table:** two new columns, `attempts` and `first_failure`; a pass on a later attempt is `pass-retried`.
  Both summaries count them, the log has a line per retried pass, and the job summary has a table of them.
- **Batch report** (`.github/workflows/ci.yml`): a heading "Passed only after a retry (n)" with each scenario's
  shard, attempts and first failure. A retried pass keeps the batch green.
- **Serial logs:** each QEMU job keeps every attempt's serial log of each `pass-retried` scenario
  (`neo-test-retried-serial-logs-shard-N`, seven days), even when the job is green. Until now a failed attempt's
  log was lost whenever the retry passed, which is why `ot90_quiesce`'s hangs could not be classified.

## The rule this prepares (not switched on here)

`RETRY_ONLY_INFRASTRUCTURE` is `false`. With it on, a scenario's own verdict and a build failure are final, only
`host-attach`, `qemu-abnormal-exit` and `timeout-before-begin` are retried, and a timeout after BEGIN is left to
`--rerun-timeouts`. The tests already run the loop both ways. Turning it on is a later PR, after the scenarios that
pass only on retries have been fixed (the PM's order: visibility, fixes, rule).

## Weakened

- `tools/xtask/src/main.rs`: the two tests that pin the timing table's bytes expect the two new columns and the new
  summary wording. Nothing they checked is dropped.
- `.github/workflows/ci.yml`: the two new steps that collect and upload a retried pass's serial logs are
  `continue-on-error`, like the existing upload on failure: storage trouble is infrastructure, never a test verdict.
  No existing step changes.

## Evidence

- Findings and proposal: `Plans/NOTE-2026-12-13-neo-test-retry-policy.md`.
- Review: relay 990 (`Plans/RETURN-2026-12-13-neo-test-retry-visibility-atlas.md`): no scenario verdict is labelled
  infrastructure; three fixes asked for and made (a refused monitor connection is a host attach error; a build
  failure after a passed boot is `build`; the Arthur-memory loop's final error wording is as it was). Narrow
  re-check: FILL IN.
- Tests: the classifier's cases; the loop with the rule off (today's behaviour and wording) and on; the table
  bytes; one test drives the real monitor connect against a closed port; two take the workflow's own shell (the
  Report step and the collect step) and run it on fixture tables.
- One real run without QEMU (this session's container has none): a build failure was classed `build`, retried as
  before, and shown in the table. The QEMU-side classes are first exercised for real by this PR's CI run.
- Head, PR run and close-gate after the final rebase: FILL IN AT OPEN.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AF7X2ND4npNFRxA5WQ4hes
