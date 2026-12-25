<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: neo-test retries every failure, including a scenario's own FAIL

Seat P, 2026-12-13, for the PM. Findings and a proposal; no code. Line numbers are `tools/xtask/src/main.rs` at
main `fab9980b1`.

## Summary

- Today **every** failed attempt is retried, up to four attempts, whatever failed: a QEMU timeout, a host error, the
  scenario's own FAIL frame, a host-side assertion or budget, even a build error. Nothing looks at the reason.
- A pass on a later attempt is a plain `pass`. One log line says so for three of the five retry loops; the other two
  say nothing. No summary, table or report counts it.
- In the last week's CI logs, **72 scenario passes in 68 of 907 QEMU jobs** came only after a failed attempt, over
  28 scenarios. **56 of the 83 failed attempts behind them were the scenario's own FAIL** (exit status 35) and 12
  more were host-side assertions, one of them a declared time budget. Two were infrastructure.
- Proposal: a scenario's own verdict is final; only infrastructure-shaped failures are retried; every retry is
  counted and printed. Land the visibility first, because the rule alone would turn about 7% of QEMU jobs red.

## 1. What triggers a retry today

`TEST_SCENARIO_ATTEMPTS_DEFAULT` is 4 (line 3847); `NEO_TEST_ATTEMPTS` overrides it (lines 14935-14941).

The main loop is `run_test_scenario_with_retries` (line 14580). Its attempt loop (lines 14712-14757) runs the build,
QEMU, `require_observed_pass`, the bare-metal log-sink check and two host checks as one chain, and its retry arm is
`Err(err) if attempt < attempts` (line 14735): **any** `Err`, with no test of what failed. It prints "retrying ...
after transient QEMU failure candidate" (line 14742) for all of them.

So each of these is retried up to three more times:

| Failure | Where the error comes from | Retried |
|---|---|---|
| QEMU hit the scenario's timeout | line 23228, "QEMU timed out after" | yes |
| Host could not attach to QEMU (serial chardev refused) | line 19554 | yes |
| The guest exited with the FAIL status (35) | `require_observed_pass`, line 23465 | yes |
| The guest printed a FAIL terminal frame | `require_observed_terminal_pass`, line 27450 | yes |
| No BEGIN frame, or not exactly one terminal frame | lines 27430, 27437 | yes |
| A host-side assertion on the serial log, a capture or a budget | the `require_*` checks from line 23473 on | yes |
| The scenario's kernel, userland or image build failed | `build_test_artifacts_for_scenario`, called inside the attempt at line 15618 | yes |

There are four more copies of the loop, each with the same "any error" arm:
`run_aarch64_barrier_scenario_with_retries` (14833), `run_two_boot_scenario_with_retries` (14877),
`run_arthur_memory_scenario_with_retries` (15658), `run_ot90_power_scenario_with_retries` (16327).

On top of that, a batch shard runs with `--keep-going --rerun-timeouts` (`.github/workflows/ci.yml` lines 652-661):
a scenario whose last attempt timed out is run once more at the end of the shard (lines 14484-14500), which is four
more attempts. A scenario that hangs can be given eight.

## 2. Is a scenario-declared FAIL retried?

Yes. The guest's own verdict arrives two ways, and both are ordinary `Err` strings in the chain above: the exit
status (`TEST_EXIT_FAILURE`, 0x11, seen by the host as 35; line 207 and line 23465) and the `NEO_TEST/1` FAIL frame
(line 27450). A host-side oracle that the scenario's author wrote (a required serial line, a pixel comparison, a time
budget) is the same. Seat Q's case, a declared budget, is of this kind, and the log sample has one like it:
`desktop_drag_perf_boot` failed "over the drag budget (frame max 130000 us <= 100000 ...)" on attempt 1 and passed on
attempt 2.

The one place that deliberately does not retry is the meta test, which expects a failure (line 15568).

## 3. How often a pass needed a retry

Source: the job logs of every QEMU job in the 195 `CI` runs GitHub lists as completed from 2026-12-06 01:19 to
2026-12-13 11:31 UTC, cancelled runs left out: 907 jobs (579 on pull requests, 328 on batch dispatches), 65,806
scenario results, 647 distinct scenarios. A pass after retry is a scenario with at least one "attempt n/m failed"
line whose row in the same job's timing table says `pass`. Pull-request runs are on PR heads, so this is "passed
only on a retry in CI", not strictly "on main"; 18 of the 72 were on batch dispatches, whose tree is main plus the
batch.

- **72 passes after a failed attempt**, in 68 jobs (7.5% of QEMU jobs) and 53 runs. 61 passed on the second
  attempt, 11 on the third.
- **28 distinct scenarios.** The repeat offenders, as occurrences out of the jobs that ran them:
  `mem_quota` 15 of 113, `tick_preempt_ring3` 10 of 113, `pipe_park_kill` 9 of 113, `ot90_quiesce` 4 of 112,
  `login_arthur_permission` 3, `desktop_pointer_boot` 3, `wait_any_core` 3 of 119, then
  `user_copy_fault`, `accel_model_residency`, `accel_dedup_movement`, `phase3_kthread_detached_worker_smoke` 2 each,
  and 17 scenarios once each (`boot_time`, `desktop_arthur_scope`, `audio_hda_bringup_capture`,
  `desktop_apps_arthur_yield_hang_boot`, `ot90_quiesce_heap_held`, `desktop_drag_cross_control_boot`,
  `arthur_console`, `login_windows_open_with_yield`, `desktop_drag_perf_boot`, `desktop_busy_boot`,
  `login_switch_lock`, `pipe_stdio`, `usb_ehci_hid`, `desktop_resize_boot`, `accel_migration_reservation`,
  `generate_corunner_liveness`, `phase4_https_fetch`).
- **What the 83 failed attempts behind those passes were:**

| Kind | Attempts | Scenario's own verdict? |
|---|---|---|
| Guest exited with the FAIL status (35) | 56 | yes |
| Host-side assertion, capture or budget on a finished run | 12 | yes |
| QEMU timeout | 13 | not known from the log line (boot, hang or slow runner) |
| Host could not attach to QEMU's serial port | 2 | no: infrastructure |

  So 68 of 83 (82%) were the scenario saying FAIL and being run again until it said PASS.
- For scale, in the same sample 8 scenario results were retried and still failed (4 `FAIL`, 2 `FAIL-timeout`, 2
  `FAIL-build`, the last being a build error tried again).

What the logs cannot show: runs older than GitHub's listing, cancelled runs, and whether a timeout was before or
after the scenario's BEGIN frame (the serial log is an artifact, not in the job log).

## 4. Is a pass-after-retry recorded where a reviewer would see it?

No.

- The job log has one line, "PASS after retry attempt n/m" (lines 14729, 14845, 14890), in a log of tens of
  thousands of lines. The Arthur-memory and OT-90 loops print no such line at all (15685-15694, 16332-16348): there
  a retried pass leaves only the earlier "attempt n/m failed" line.
- The timing table's result is `pass` (`ScenarioOutcome::classify`, lines 14313-14324). Its `qemu_runs` column is
  the only trace, and it is not a retry count: a two-boot or multi-boot scenario has more than one run when nothing
  failed.
- The timing summary counts failures only (line 14388). `batch-report` sorts the result words, which have no word
  for this. The job summary and the PR checks show green.
- `scripts/qemu-trial-report.py` does know the phrase, but it is a local trial tool, not part of the gate.

## 5. Proposal: the smallest rule change

**Rule.** A scenario's own verdict is final. Only a failure that is infrastructure-shaped is retried. Every retry
is printed in the summary and counted.

**5.1 Final, never retried.**
- The guest's FAIL: exit status 35, or a FAIL terminal frame.
- Any host-side check on a run that finished (the guest exited through the debug exit): a required line, a capture,
  a budget, the frame-count checks.
- A build failure. It is deterministic; today it is built up to four times.

**5.2 Retried (at most the current number of attempts).**
- The host could not start or attach to QEMU (spawn error, serial or monitor port refused).
- QEMU ended in a way that is not a guest verdict: killed by a signal, or an exit status that is neither debug-exit
  code.
- A timeout **before** the scenario's BEGIN frame: the boot never reached the scenario.

**5.3 A timeout after BEGIN** is the one hard case: a slow runner and a real hang look the same, and the comment at
lines 3718-3730 records a real hang (`arthur_reversibility`) that retries were spending four budgets on. Proposed:
not retried in the attempt loop; the existing `--rerun-timeouts` re-run stays as the single second chance, and it
already reports itself (`rerun-pass`) and tells the owner to raise the timeout. A run without `--keep-going` gets
no second chance for it. This is the part to decide; the alternative is one counted retry everywhere.

**5.4 Visibility.**
- The timing table gains an `attempts` column and the result word for a retried pass is `pass-retried`, so the TSV,
  the job summary and `batch-report` all carry it. `batch-report` lists retried passes under their own heading with
  the reason of each failed attempt, and still calls the batch green: an infrastructure retry is not a failure.
- The end-of-run summary line counts them: "n scenario(s) passed only after a retry".
- One retry loop instead of five copies, so no path can pass on a retry silently. The classification is made where
  the error arises (a small enum beside the message), not by matching text.

**5.5 Order.** The rule in 5.1 would have turned 68 of this week's 907 QEMU jobs red, most of them on three
scenarios. Proposed order:
1. Visibility only (5.4), no rule change: one PR, and from then on every batch shows its retried passes.
2. The owners of the repeat offenders fix or re-budget them, starting with `mem_quota`, `tick_preempt_ring3` and
   `pipe_park_kill` (34 of the 72 occurrences between them).
3. The rule (5.1 to 5.3), with tests that a FAIL frame, a FAIL exit status, a host oracle failure and a build
   failure each stop at one attempt, and that a chardev refusal and a pre-BEGIN timeout are retried and counted.

If the rule should come first instead, the cost is known: those jobs go red until step 2 is done.

**What it serves.** CLAUDE.md, "Hermeticity is a gate invariant" (line 527): "A green gate must mean 'the code is
correct,' never 'the runner cooperated.'" A retry of the scenario's own FAIL makes green mean "it passed at least
once in four", which is the runner cooperating. It is also the test-weakening rule seen from the harness side: a
budget that fails one run in eight is a marginal result the gate exists to show.

## 5a. A host error in front of a host assertion: the rule and its limit

Added with the visibility change (relays 1004 and 1012; PM ruling 2026-12-13).

- **The rule.** The guest's own verdict (its FAIL status, or a FAIL frame) outranks everything. After it, a recorded
  host error outranks a failed host assertion and the timeouts, because a failed attach can cause both: keys that
  were never sent leave the guest waiting, or leave the output the host checks for unwritten.
- **Its limit.** An attempt that has both a host error and a failed host assertion (or a timeout) is classed
  `host-attach`, and under the proposed rule it is retried. The two may be unrelated, so this can retry a failure the
  scenario owns. The classifier does not keep enough facts to tell the two cases apart.
- **What exposes it.** The retry either passes, and is then listed as `pass-retried` with its first failure, or fails
  again without the host error and is then final. The first-failure text of such an attempt names both facts:
  `[host error: <message>; without it: host-assertion] <the failed check>`.
- **This rule is revisited before the switch (`RETRY_ONLY_INFRASTRUCTURE`) is ever turned on.** While it is off,
  every failed attempt is retried as before, so nothing about today's retries depends on it.

## 6. Not looked at

- Whether each of the 28 scenarios' failures is a real defect, a too-tight budget or a harness race. The exit-35
  cases need their serial logs (artifacts), per scenario.
- `--rerun-timeouts` re-run passes (`rerun-pass` rows) were not counted here; they are already reported.
- The self-hosted runners: every job in the sample ran where `QEMU_RUNNER_LABELS` put it that week.
