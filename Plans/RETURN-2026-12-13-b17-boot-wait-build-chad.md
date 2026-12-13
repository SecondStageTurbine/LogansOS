<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 1014 — B-17 boot-wait build — Chad

**FAIL: scheduler-token exhaustion can panic the new waiter; the note's local-loop inventory is incomplete; no B-17 pitfall table was found.** The relay-985 exit-order condition closes. Dynamic run evidence remains open, as distinguished below from code findings.

Reviewed exactly `79404d038..6cabfb5da` on `claude/b17-boot-wait` (one commit, head `6cabfb5dabcd08adff4f6d3d15c1f791b9b947c7`), stacked on PR #249's named head. The fetched branch still names that commit. Also read the design note at its latest fetched revision, `a30d089dd`, including the relay-985 synchronization clarification. The note is on `claude/b17-boot-wait-design`; it is absent from the build commit. Source line references below refer to `6cabfb5da`; note references refer to `a30d089dd`.

## 1. Exit-record ordering — PASS for the actual reader

`kernel/src/sched/process.rs:4363` disables interrupts and `:4367` takes `PROCESSES`. The winning exit-state CAS, exit-code store, and `exit_order::record(pid)` are all inside that same guard (`:4380`, `:4390`, `:4394`). The sequence allocation is inside `record` (`:4318`), rather than before the lock. Thus if exit A holds `PROCESSES`, exit B cannot allocate or record until A has completed both its exit-code and sequence stores. Reversing the lock acquisition reverses both orders together. Losing claims allocate nothing.

The only sequence reads are after the harness's `any_user_process()` loop has finished (`kernel/src/test_harness.rs:3104`, `:3121`). That emptiness check takes the same `PROCESSES` lock (`kernel/src/sched/process.rs:5079`); natural deregistration follows the exit recording and reap (`:5176`, `:5259`). All relevant writers therefore finish before these reads. Slots are atomic, append-only, never reused; the sequence store is Release and its load Acquire (`:4322`, `:4333`). Two processes fit the 32-slot table. No racing read was found at the actual call sites.

API limitation, not a failure of those call sites: `seq()` is not a generally safe concurrent publication query. The writer publishes the PID before the sequence (`:4321`), so an earlier caller could see `Some(0)` before `:4322`. Keep the after-completion precondition, or publish/check the sequence first if this API gains earlier readers.

## 2. Parking, reap latency, and lost wakes — FAIL on token capacity; normal wake protocol passes

Every scenario feature closure checked gains `tick-sleep` through `neo-test` (`kernel/Cargo.toml:532`). All 18 harness loops and both main loops now use the helper. It chooses multiplex sleep, otherwise tick sleep, otherwise yield (`kernel/src/sched/mod.rs:55`). Test controls and capacity fallbacks are exceptions to actually parking.

For a successful ordinary one-tick park, the proposed bound is the scheduling bound to the next reap opportunity: at most one deadline tick, then the other runnable threads' turns, plus preemption-disabled/deferred delay D. Deadline expiry precedes the timer's preemption call (`kernel/src/arch/x86_64/timer.rs:390`, `:394`, `:415`); token wake appends the waiter to its CPU's ready ring (`kernel/src/sched/scheduler.rs:2805`, `:2819`), ordinary rotation takes its front (`:912`), and preemption/defer checks are at `:1482`. Reap follows the helper (`kernel/src/main.rs:531`). This assumes continuing ticks and finite D, and does not independently bound arbitrary teardown work.

There is a deliberate inherited exception: `tick_preempt_ring3` sleeps **1000 ticks**, not one (`kernel/src/main.rs:518`). With R=1 and D=0, let the last user exit just after that park: reap can wait almost 1000 ticks, exceeding `1 + (R-1) + D`. This is PR #249's measurement isolation, preserved as requested by item 5; state the one-tick bound for the general helper, not this scenario.

No exit-event wake is needed. If a child exits between `any_user_process()` and sleep, the timer still wakes the waiter and it reaps. For tick sleep, the deadline recheck and installation hold `TABLE` with interrupts disabled (`kernel/src/sched/tick_sleep.rs:91`), and the scheduler releases the guards on the new stack (`kernel/src/sched/scheduler.rs:2547`, `:2567`). Expiry takes tokens under `TABLE`, drops it, then wakes (`kernel/src/sched/tick_sleep.rs:140`, `:167`). For multiplex sleep, a tick before park sets `fired` (`kernel/src/sched/wait_any.rs:385`); park checks it (`:225`) or installs the token under the guard (`:240`). These paths close the check/park lost-wake windows.

**F1 — the newly shared tick-sleep path does not handle scheduler-token exhaustion.** The helper's new call is `kernel/src/sched/mod.rs:70`; `kernel/src/sched/tick_sleep.rs:100` uses the infallible scheduler park. That park panics when no scheduler token is free (`kernel/src/sched/scheduler.rs:2521`). The scheduler has 16 token slots per CPU (`:63`), separate from the eight sleep-table slots. The sleep-table-full fallback at `kernel/src/sched/tick_sleep.rs:96` does not detect this condition.

Concrete schedule in a non-multiplex test kernel with `browser-runtime`: a process has its allowed 16 total threads (`kernel/src/sched/process.rs:659`), all on the BSP, ready to make finite, long-deadline futex waits. The boot thread is preempted just before its new sleep and placed behind them. Each user thread parks in turn, using all 16 scheduler tokens; futex's fallible park permits the sixteenth (`kernel/src/sched/futex.rs:196`). The boot thread resumes, observes a free tick-sleep table slot, and panics at the scheduler's `expect`, before any deadline expires. Ordinary thread creation keeps children on the creator's CPU (`kernel/src/sched/process.rs:5289`). The former yield waiter needed no token and survives this schedule.

This is a static counterexample, not a reproduced QEMU failure of a stock scenario. Use a fallible park with a counted yield fallback, or reserve kernel capacity. A capacity discriminator should fill the scheduler-token table while leaving the sleep table free, then exercise the boot waiter. Checking only `tick_sleep::full == 0` misses F1.

## 3. Sampling verdicts — PASS on implementation; run agreement OPEN

The explicit pre-loop samples are present at `kernel/src/test_harness.rs:3192` (`stylo_smoke`), `:3574` (`swgl_grant_smoke`), and `:3669` (`browser_io_smoke`). Each follows successful loading and precedes the first wait/reap. Later samples only increase the peak, and the verdict remains peak greater than the pre-spawn frame count. No new cadence dependency was found in those three checks.

`servo_host_smoke` retains and prints the sampled answer (`:3105`, `:3125`) but decides alive-at-OOM from `oom_seq < smoke_seq` (`:3131`), failing if an order is missing. This implements the reviewed event definition, with the ordering proof in item 1. `neo-test-boot-wait-spin` restores this harness's yield path (`kernel/src/sched/mod.rs:62`).

I could not verify the requested two-run agreement: no B-17 parked/spinning serial logs or run report were found in the supplied/fetched material. Logging both answers does not itself assert equality. Supply both logs, showing sampled=true and OOM sequence before smoke sequence in each successful run; do not infer agreement from a PASS frame alone. This is missing evidence, not an assertion that a run disagreed.

Additional sampling note: the note's four-verdict discussion omits the futex-waiter peak in `servo_closure_smoke` and its AVX variant (`kernel/src/test_harness.rs:3285`, `:3305`). Its six-waiter hold lasts 500 ms (`userland/servo-closure-smoke/src/main.rs:761`, `:780`), providing ordinary cadence headroom, but it should be acknowledged in the sampling analysis and run coverage.

## 4. Product identity and spinning feature — PASS, with identity attributed

The reported `product,real-lm` identity prefix `4bbbb34659f9598b` is **Seat N's figure from the commit message**, not my rebuild. I checked feature closures and the diff: product does not acquire `neo-test`, `tick-sleep`, or `wait-multiplex` from this change and still selects yield in the helper; desktop retains its multiplex sleep (`kernel/Cargo.toml:168`, `:264`; `kernel/src/sched/mod.rs:67`). The helper is forced inline (`:54`). These checks support behavior preservation but do not independently establish binary equality.

The spin feature explicitly implies `neo-test` (`kernel/Cargo.toml:535`), so selecting it creates a test kernel. Its legacy arms preserve multiplex-or-yield for neo-init and yield for other waits (`kernel/src/sched/mod.rs:56`). Tick sleep remains compiled in; this restores wait behavior, not main's test-kernel bytes. The scenario-specific tick-preempt control remains separate.

## 5. PR #249 controls — PASS on preservation; new run evidence OPEN

The scheduler and userland measurement code are unchanged from `79404d038`. Main retains the 1000-tick park and explicit scenario spin-control yield (`kernel/src/main.rs:518`, `:524`). The six control feature definitions are unchanged (`kernel/Cargo.toml:1613`). The enforcing verdicts remain at `kernel/src/test_harness.rs:4302`, `:4314`, `:4321`, and `:4328`.

| Control | Preserved discriminator / expected result |
|---|---|
| spin-waiter | Fourth runnable thread; FAIL `tick_preempt_ring3_runnable_set` |
| slow-preempt | Every-second-tick user preemption (`kernel/src/sched/scheduler.rs:1490`); FAIL `tick_preempt_ring3_starved` |
| starve-spinner | Pass over pid 3 (`kernel/src/sched/scheduler.rs:895`); FAIL `tick_preempt_ring3_thread_starved` |
| starve-late | Same after tick 300; FAIL `tick_preempt_ring3_thread_starved` |
| marker-linger | Brief marker remains within allowance, with non-vacuity check; PASS |
| boot-busy | Work precedes the declared measurement window; PASS |

PR #249's public description and base commit message report those outcomes at the base. They are not B-17 rerun evidence. I did not independently run them and found no supplied B-17 rerun logs, so the requested dynamic preservation remains open.

## 6. Affected/local-run coverage — FAIL on inventory; execution evidence OPEN

**F2 — 25 scenarios cannot establish all direct loop users.** Mapping the changed loops to their actual cfg users gives 31 distinct direct-loop scenarios, including the two ignored fault variants, before adding `tick_preempt_ring3`, its controls, or `phase2_perf_proxy_baseline`. Excluding the two ignored rows still leaves 29.

The note's section 2 (`docs/NOTE-2026-12-13-boot-thread-wait.md:48`) omits these actual users by name:

| Omitted users | Enforcing source |
|---|---|
| `servo_closure_smoke_avx` | `kernel/Cargo.toml:567`; `kernel/src/test_harness.rs:3233`, `:3243`, `:3288` |
| `mozjs_smoke`, `mozjs_smoke_single` | `kernel/src/test_harness.rs:3810`, `:3843` |
| `mozjs_smoke_oom`, `mozjs_smoke_crash`, `mozjs_smoke_exit` | `kernel/src/test_harness.rs:3889`, `:3921` |
| `script_page_smoke`, `script_layout_smoke` | `kernel/src/test_harness.rs:4016`, `:4056` |

Concrete coverage counterexample: select `mozjs_smoke_exit` (`tools/xtask/src/main.rs:4093`); its first process and its recovery process both execute the changed local wait at `kernel/src/test_harness.rs:3921`, yet neither that scenario nor the other mozjs variants is named in the note's affected list. Calling three loops `layout_smoke (3)` does not identify these distinct scenario users. Section 5 requires every loop owner's scenarios (`docs/NOTE-2026-12-13-boot-thread-wait.md:165`); expand the explicit inventory and reconcile it with actual run rows.

The complete direct-loop set is: `std_real_smoke`, `std_entropy`, `std_sealed`, `std_sealed_ambient`, `std_threads`; `servo_host_smoke`, `stylo_smoke`, both servo-closure variants; `cxx_runtime_smoke`, `swgl_smoke`, `swgl_atrium_smoke`, `swgl_grant_smoke`, `browser_io_smoke`, `webrender_smoke`, `layout_smoke`; the five mozjs variants above; `script_page_smoke`, `script_layout_smoke`, `script_render_smoke`; all seven `ring3_fault_*` variants.

`ring3_fault_ss` and `ring3_fault_xm` are already ignored at the reviewed base (`tools/xtask/src/main.rs:4216`, `:4237`), with the same flags on fetched main. The change does not newly ignore them. Mark them skipped, not passed. No supplied 25-row result manifest was available to establish which scenarios Seat N ran; I do not claim these omitted names failed or were definitely never run. The run-completeness condition remains unverified.

## 7. Pitfall-bank table — FAIL: required B-17 table absent

**F3.** The named one-commit diff changes only five kernel files and contains no B-17 pitfall table. The separate latest design note ends at `docs/NOTE-2026-12-13-boot-thread-wait.md:171` without one. The existing generic bank entry (`docs/concurrency-pitfalls.md:3764`) and PR #249's table cover the old bounded-daemon sleep use and the single measurement scenario; neither supplies the required mapping for this expansion to every test kernel.

The concrete new schedule the missing analysis must cover is F1: all 16 scheduler tokens occupied while the eight-entry timer table is free. A blanket claim that capacity exhaustion only falls back to yielding is false for that schedule. The B-17 table should distinguish these two capacities, map CP-81 and CP-8/CP-14 to both chosen wait paths, and record the test-only exit-order publication rule. The existing table-lock/scheduler-lock handoff claims themselves agree with the source, as checked in item 2.

## Execution and cleanup

Ran fetch and exact-commit/diff inspection, `git diff --check 79404d038 6cabfb5da`, direct loop/cfg inspection, and an in-memory feature-closure check. Read the public PR #249 description; the public head lookup returned no B-17 PR, and the named commit had no public comments or check runs. Those lookups do not rule out a separate unpublished report.

No kernel build, QEMU scenario, identity rebuild, full-tier comparison, or close-gate was run. QEMU was unavailable. All dynamic outcomes attributed above are Seat N's/base PR's reports, not mine. The semantic-search endpoint was unavailable; direct source reads were used. RETURN only, based on `origin/main`; reviewed code was not changed.

Cleanup: removed the temporary PR-metadata download; no throwaway worktree or build output was created.
