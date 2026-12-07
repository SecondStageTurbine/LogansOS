<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 769 — C0 probe third re-check (Janus)

**1b CLOSED. 6 CLOSED. 7 CLOSED. The C0 probe is cleared at `4384c334f`.**

Reviewed `claude/ot128-c0-perf-probe`, exactly `2b47a52d4..4384c334f`:
one commit, whose parent is the previously reviewed head; no rebase. All source
line numbers below refer to `4384c334f`.

Ran the requested fetch and dispatch read. The dispatch still describes relay-636
M1 work; `Plans/RELAY-QUEUE.md:605` at `ad0b105d0` explicitly makes relay 769's
queue line the task and supplies this branch and RETURN. This is that narrow,
docs-only re-check. RAG health refused connection; used direct reads of known
files and exact-symbol searches.

## 1b — CLOSED: recorded start snapshot and sparse targets

`kernel/src/ai/perf_probe.rs:441` bounds the reported count; `:454` makes one
ascending pass, accepting the caller or a ready CPU at `:462`, without waiting.
`:474` stores the actual IDs and `:477` the count before every DONE Release
(`:499`, `:533`, `:557`). `summary()` loads DONE Acquire before the relaxed
count/list reads (`:111`). The start line at `:479` prints `reported=`,
`admitted_at_start=` and `admitted_cpus=`. Subsequent identify/bandwidth and
representative selection retain the actual IDs (`:496`, `:540`, `:554`, `:629`).

`kernel/src/test_harness.rs:28333` takes that summary; `:28340` uses its admitted
slice, and `:28356` checks length, reported-ID bound, ascending uniqueness and
caller membership. It never recounts readiness bits. `:28403` picks the caller,
then at most three other admitted CPUs, excluding CPU 0 as a remote target
because CPU 0 does not poll. `:28441` holds `targets[held]`, the CPU ID, not the
unit index; this matches `par_matmul.rs:1257` and `:1265`. The steal, other-unit,
witness and Busy/no-output checks remain (`test_harness.rs:28467`, `:28477`,
`:28484`, `:28505`).

The prior late-AP schedule now succeeds: CPU 1 increments APS_READY and pauses
before setting its readiness bit; the BSP records `[0,2,3]`; CPU 1 then sets its
bit and polls while the probe runs. The scenario still checks `[0,2,3]`, not four
ready CPUs. Its legs use `[0,2,3]` and hold CPU 3 (unit position 2), so the sparse
set neither submits missing CPU 1 nor accidentally holds CPU 2.

`kernel/Cargo.toml:1960` makes `neo-test-perf-probe-sparse` imply the test probe;
`perf_probe.rs:458` omits CPU 1 only from the snapshot, without stopping its poll
path. This creates the same observable mismatch as the late-AP schedule and the
sparse-ID leg case. Against the previous harness, the stored count is three but
the readiness recount is four, necessarily failing `probe_cpu_count` once CPU 1
has published its bit. The NOTE records the new PASS and old-harness FAIL at
`docs/NOTE-2026-12-07-ot128-c0-probe.md:26`. These are author-run QEMU results,
not executions repeated here. This models a missing snapshot ID, not an actual
FPU-rejected AP; direct rejected-target refusal remains a code-read finding.

The NOTE at `:10` explicitly says filter, not census, not monotonic, and explains
APS_READY preceding publication, timeout, quiesce/resume and shutdown. Submission
still independently validates current readiness (`par_matmul.rs:616`); the
snapshot is not a promise that a later submission cannot be refused. That retained
safety check is distinct from the removed scenario recount.

## 6 — CLOSED: evidence claims now match their scope

No remaining pitfall row claims the three missing discriminators. In the NOTE:

| Row | Evidence assessment |
|---|---|
| CP-11/12/26, `:276` | Explicitly withdraws stale-result/reuse detection: words have no generation/run/kernel tag. Ordering/reuse and panic wiring are code reads. The named passing barrier KAT proves the policy only; no scenario triggers F1. |
| CP-19/20, `:277` | Names passing held-slot scenarios for never-claimed stealing. Claimed-stall policy is the KAT, panic witness is code read. Boot no-steal is an observed result explicitly not asserted by the scenario; unchanged poll hooks are structural evidence. |
| CP-22/28, `:278` | Structural comparison of unchanged scheduler and separately attributed feature-off build comparisons, not a new seam execution claim. |
| CP-25, `:279` | Code read, no discriminator; fixed work count is the bound, printed cycles are only completed-work observations. |
| CP-29, `:280` | Allocation/lock/mapping exclusion is the inspected worker call boundary. Explicitly does not claim a scenario detects an allocation that completes. |
| CP-71, `:281` | Same code-read call boundary; serial begin-before-result is an observation, not an adversarial IF/lock test. |
| CP-79, `:282` | Executor-local guards are code read. QEMU refusal is explicitly not a stolen-VNNI discriminator; no leg steals VNNI. |
| CP-80, `:283` | Named grace scenario PASS and spin-control FAIL with decision cycles/spins; the retained assertions discriminate the old spin wiring. |
| CP-108, `:284` | Separates existing bring-up rejection scenario, code-only rejected-target refusal, and sparse-snapshot PASS/old-harness FAIL. It does not claim the sparse run submitted a rejected CPU or newly reran `xsave_ap_policy`. |

The existing rejection scenario really checks the rejected AP and unchanged
published policy (`kernel/src/test_harness.rs:7916`, `:7932`, `:7952`). Its row
names that coverage without reporting a fresh execution result. The new measured
result in that row belongs to the sparse variant. No unsupported evidence claim
remains that keeps item 6 open.

## 7 — CLOSED: previous closures retained

The entire `kernel/src/ai/par_matmul.rs` is byte-identical across this delta,
including `run_job` (`:1066`), `ap_poll` (`:1256`), targeted validation/publication,
time grace, witness, ownership and drain-or-fail-stop. Scheduler, main and ai/mod
are likewise unchanged. Thus the worker bounds, local guard, timestamp ordering,
rate gating, no-live-executor return and product refusal findings have not reopened.

All executable changes are confined to the probe module (gated by
`kernel/src/ai/mod.rs:77`) or test-only functions (`test_harness.rs:28330`,
`:28397`). The new Cargo feature only implies the existing test probe; no default
or product feature changed. The remaining changes are host format checking and
documentation. Feature-off production behavior is unchanged by source/cfg
comparison. The NOTE's `product,real-lm` identical-build result (`:278`) is author
evidence; this review does not claim a new independent ELF comparison.

## Validation

- `cargo test -p xtask perf_probe -- --nocapture`: 17 passed, including rejection
  of the old census key.
- `cargo test -p ai-ops-tests ot34_barrier_action_is_fail_stop_never_frees_under_live_executor -- --nocapture`: 1 passed.
- From `kernel/`, `cargo check --features neo-test-perf-probe-sparse,neo-test-perf-probe-grace-time -Zjson-target-spec`: passed with warnings.
- `git diff --check 2b47a52d4..4384c334f`: passed; RETURN whitespace checked.

No QEMU executable is installed here, so the sparse scenario, previous-harness
mutation and grace control were assessed by source and author-reported results,
not independently rerun. No hardware measurement, close-gate run or disk reclaim.
