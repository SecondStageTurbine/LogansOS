<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 971 — PR #249 — Janus narrow re-check

**#249 is clear by source for this relay's checklist.** The three requested guarantees and the five earlier schedules are CLOSED at the named head. The floor is an acceptable, explicitly limited progress check for this preemption scenario, alongside C's unchanged gap check. Binary equality and guest results below are seat-reported, not independently reproduced.

Reviewed exactly `9fb048cec..79404d038`, one commit, full head `79404d038cdf3874a24a2048c67b1841e28ff967`, on `claude/tick-preempt-hermetic`. Both the fetched branch and the read-only PR API named that head. Source references are to that head. This RETURN alone is based on `origin/main` at `a2c9218a63c0d4c5611afad5bd79470bffebce61`.

## 1. Closer — CLOSED

- `userland/neo-worker/src/tick_preempt.rs:42` claims before the first clock read, checks success, and returns 5 on failure. Its close at `:67` checks success and returns 6 without sending a result on failure. The syscall obtains the actual caller PID for both operations (`kernel/src/arch/x86_64/syscall.rs:577`).
- `kernel/src/sched/scheduler.rs:1651` permits one successful claim using compare-exchange. After an open has started, the caller must be a member. A pre-open claim is checked against the supplied membership by `start` at `:1636`. The claim cannot subsequently be transferred.
- `end(caller)` at `kernel/src/sched/scheduler.rs:1662` refuses any caller other than the claimed closer with EPERM and increments `CLOSE_REFUSED` before touching ACTIVE. The successful closer clears ACTIVE once and increments ENDS.
- `kernel/src/test_harness.rs:4248` reports `tick_preempt_ring3_no_phase` unless exactly one open and one close occurred and the member slots are nonzero. At `:4253`, a refused close or a nonmember closer reports `tick_preempt_ring3_window_closed_by_other`.

The old schedule—C claims, A/B/C receive 150 fair ticks, then A closes—cannot freeze a passing prefix. A gets EPERM, the window stays active, and the refusal poisons the verdict even if C later closes normally. If A claims first instead, C's checked claim fails and it sends no successful result. No close produces `no_phase` when the harness regains control. As before, a process that never finishes can require the external timeout; this change adds no internal close watchdog.

## 2. Every tick and early-hook safety — CLOSED

`kernel/src/sched/scheduler.rs:1469` invokes accounting before the preemption-disable return at `:1482` and deferred-preemption return at `:1485`. Only the existing scheduler-tick observability call precedes it in `on_tick`; the claim is about this scheduler handler, not the entire timer ISR. The sole call site is `kernel/src/arch/x86_64/timer.rs:415`; the timer increments its delivered counter at `:353`.

Open records that counter at `kernel/src/sched/scheduler.rs:1645`; close records it at `:1670`; summary computes their difference at `:1747`. The harness reports `tick_preempt_ring3_tick_count_mismatch` for an absolute difference greater than two (`kernel/src/test_harness.rs:4263`, `EDGE_SLACK` at `kernel/src/sched/scheduler.rs:1602`). This is a combined allowance of one tick per edge, not separate measurement of the two edge errors. Differences of two pass; three fail. It does not count hardware expirations that were never delivered.

The retained-guard schedule now logs all 100 delivered ticks against C before returning for the guard. Follow those ticks with 400 ticks of C,A,C,A,B: accounting sees all 500, not 400. The first segment is `[0,0,100]` and fails `thread_starved`; B's total is also only 80/500. Deferred returns likewise cannot bypass the new hook. Earlier timer work that never reaches `on_tick` is not magically counted by moving this hook; a completed window with a material deficit is caught by the independent delivered-count check.

**The added hook is safe in all the existing handler contexts**, including interrupted ring-0 code retaining a preemption-disable guard, ring-3 code, idle/kernel threads and concurrent remote scheduler activity:

- The timer entry establishes kernel GS for ring 3 and preserves it for ring 0 (`kernel/src/arch/x86_64/timer.rs:81`); the CPU-ID read is `gs:[24]` (`kernel/src/arch/x86_64/per_cpu.rs:155`). The hook runs only on CPU 0.
- `on_bsp_tick` (`kernel/src/sched/scheduler.rs:1683`) reads ACTIVE with Acquire, then the fixed membership/marker atomics, the permanent per-CPU current-PID atomic, and the ready-length atomic mirror. It updates only static atomic counters and a bounds-checked atomic log slot. There is no allocation, print, queue traversal, thread-pointer dereference, scheduler-lock acquisition, or `current_pid()` call in the hook. “Two atomic loads” in its comment means two scheduler mirrors, not the literal total number of loads.
- Membership is published before ACTIVE's Release store. Current PID uses Release/Acquire (`kernel/src/arch/x86_64/per_cpu.rs:195`, `:203`). Rotation publishes at `kernel/src/sched/scheduler.rs:937` with interrupts masked by the enclosing switch path (`:1445`); blocking switch publications at `:2405`, `:2470`, `:2532` and `:2611` likewise occur in IF-off paths. The timer cannot observe the local publication-to-switch interval.
- The ready mirror is permanent atomic storage (`kernel/src/sched/wake_trace.rs:224`, `:238`). It can be stale after remote queue changes or blocking switches; that affects the strength of the observation, not memory safety. No mutable queue storage is accessed. A guard need not be released before reading these scalars.

This establishes that the **added accounting** takes no lock. Existing timer expiry work, defer consumption and rotation are not collectively lock-free.

## 3. Per-segment floor and stated limits — CLOSED

Every active tick receives a member, marker or foreign code in the 2048-entry atomic log (`kernel/src/sched/scheduler.rs:1687`, `:1702`). Counters continue beyond capacity without indexing out of bounds. `tick_preempt_ring3_phase_long` rejects more than 2048 ticks before segment access (`kernel/src/test_harness.rs:4259`); `phase_short` rejects fewer than 100 at `:4256`.

`segment` partitions all n ticks with boundaries `seg*n/5` and `(seg+1)*n/5` (`kernel/src/sched/scheduler.rs:1713`). The five integer lengths differ by at most one, with no omitted remainder. The harness requires `5 * member_ticks >= segment_length` for every member in every segment (`kernel/src/test_harness.rs:4280`). Equality passes. No host time or diagnostic sampling period enters this ratio.

For 500 ticks of fair A/B/C for 300 followed by A/C for 200, the last two segments are each `[50,0,50]`; `tick_preempt_ring3_thread_starved` fails even though B's aggregate 100/500 met the old floor. The `-starve-late` trigger is now 300 counted ticks (`kernel/src/sched/scheduler.rs:898`; feature contract `kernel/Cargo.toml:1615`). The seat reports a 498-tick run, aggregate `[199,100,199]`, segment 3 `[50,1,49]`, and the expected named failure. That reported segment fails the actual predicate too.

The written contract at `userland/neo-init/src/main.rs:2717` and in the PR body explicitly allows shorter starvation and uneven service within each segment that still leaves each member a fifth. **That is acceptable for this scenario's coarse progress oracle**, combined with the unchanged 40 ms C-gap limit (`:2731`, `:2795`); it is not a per-slice fairness guarantee. C,A,C,A,B remains an accepted 40%/40%/20% distribution. These are fixed aligned segments, not sliding windows: uneven service can also concatenate a member's gaps across a segment boundary. Thus the harness comment at `kernel/src/test_harness.rs:4277` is accurate for a whole aligned segment with no service, not for every arbitrarily aligned interval of that duration. This falls within the stated uneven-within-segment limitation and is not a new open guarantee for this narrow relay.

## Five earlier schedules — all remain CLOSED

| Earlier schedule | Re-check and enforcing source |
|---|---|
| (a) Three runnable users, then two, then three reopens the window | No sample can open or close it. `start` is once-only (`kernel/src/sched/scheduler.rs:1633`); a repeated valid-size start increments STARTS and fails `no_phase` (`kernel/src/test_harness.rs:4248`). |
| (b) Fair startup while neo-init is still runnable | Marker ticks remain separate from foreign ticks; five marker and five over-three ticks are independently allowed (`kernel/src/sched/scheduler.rs:1589`, `:1692`; `kernel/src/test_harness.rs:4268`). Marker-linger must be nonvacuous (`:4290`). The seat's over-three=4 observation passes. |
| (c) A member blocks partway and sample-driven closure hides the tail | Only the claimed closer ends the window (`kernel/src/sched/scheduler.rs:1662`); both the earlier 200-tick cutoff and the new 300-tick cutoff leave deficient segments (`kernel/src/test_harness.rs:4283`). |
| (d) Busy scheduler locks at diagnostic boundaries skip samples | Accounting has no dependency on `tick_diag_dump`; it runs on each entry before policy returns (`kernel/src/sched/scheduler.rs:1469`, `:1683`). |
| (e) Accounting adds unsafe scheduler access or a lock in interrupt context | Static atomics and a bounded log only (`kernel/src/sched/scheduler.rs:1683`); context/publication checks are detailed above. |

The previous stronger universal runnable-identity claim is not established by these mirrors: a foreign ready thread can replace a temporarily blocked member without changing cardinality. The specific prior 300-fair/200-starved replacement schedule now fails the segment floor. Shorter replacements that leave the segment quotas intact remain within this review's stated coarse-observation limits. Neither ready-length freshness nor continuous cohort identity should be inferred from a PASS.

## Scenario isolation, release evidence and pitfall bank

**Scenario isolation — CLOSED by source.** Kernel storage/log/hook and syscall entry remain under `neo-test-tick-preempt-ring3` (`kernel/src/sched/scheduler.rs:1469`, `:1574`; `kernel/src/arch/x86_64/syscall.rs:548`). Harness checks have that same gate (`kernel/src/test_harness.rs:4218`). All controls imply the scenario (`kernel/Cargo.toml:1608`). Userland additions remain in `tick-preempt-test` modules (`userland/neo-init/src/main.rs:2693`; `userland/neo-worker/src/main.rs:141`). The earlier boot-wait branch and mirror getter remain scenario-only (`kernel/src/main.rs:518`; `kernel/src/sched/wake_trace.rs:237`); the shared `user_pids` helper's only added availability is this scenario (`kernel/src/sched/process.rs:5026`).

I compared transitive Cargo feature closures at the range base, reviewed head, seat's main `1b136d1fa`, and fetched main: identical for all three release configurations below, with the scenario disabled. The incremental code diff introduces no release-visible behavior. **The seat continues to report byte-identical release kernels against its named main**, including both requested configurations and the additional LAPIC-only configuration:

| Release configuration | Seat's main / reviewed branch SHA-256 prefix |
|---|---|
| `product,real-lm` | `4bbbb34659f9598b` / `4bbbb34659f9598b` |
| `neo-test-lapic-timer,neo-test-tick-diag` | `4633d71936deef3b` / `4633d71936deef3b` |
| `neo-test-lapic-timer` | `b725452c0ab40da5` / `b725452c0ab40da5` |

I did not rebuild or independently compare binaries. These prefixes are evidence from the seat's current PR report, not a claim of equality to an arbitrary later main build.

**Required pitfall table — PRESENT, applicable discipline PASS.** The current PR body retains CP-115, CP-81 and CP-8/CP-14 rows. CP-115's bounded interrupt-reader rule (`docs/concurrency-pitfalls.md:159`) is satisfied more strongly by the added scalar-only reader. CP-81's parked nap (`docs/concurrency-pitfalls.md:3764`) and CP-14's token-install discipline (`:478`) match the unchanged sleep implementation: install under the table guard at `kernel/src/sched/tick_sleep.rs:100`, wake after releasing the table at `:167`. The existing CP-8 label remains imprecise: its actual topic is shootdown readiness (`docs/concurrency-pitfalls.md:373`). “No lock in the tick path” must retain the added-reader scope explained above.

Validation: fetched and read dispatch/queue and the relay-960 RETURN; read the exact one-commit diff and surrounding timer, switch, syscall, harness, worker, cfg and pitfall code; retrieved the current PR body/head through the read-only API. Ran TOML feature-closure comparisons, discrete tick-log models for fair service, late starvation, retained-guard service and exact one-fifth service, plus the count-mismatch boundary checks. Models matched the outcomes above. `git diff --check 9fb048cec 79404d038` passed. No kernel build, QEMU/control run, binary comparison or close gate was run. Semantic search was unavailable; direct source reads were used. No open checklist item remains; observations about coverage and unexecuted validation are notes, not invented failures.

Cleanup: no throwaway checkout, worktree or build output was created; nothing removed.
