<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 977: boot-thread wait design note

Reviewed `claude/b17-boot-wait-design` at `f4ef9755b` exactly, against `origin/main` at `5350dd4e6`; the note itself says it was written against `469e4f42e`. I made no changes to the branch under review.

## 1. Inventory — **Fail as written**

Section 2 reports 610 scenarios, 104 with `wait-multiplex`, and 506 without. The `TEST_SCENARIOS` table starts at `tools/xtask/src/main.rs:3872`; counting its rows and recursively following each row's kernel feature in `kernel/Cargo.toml` gives 611 rows, 105 with `wait-multiplex`, and 506 without, at both the reviewed note's base and current `origin/main`. The note needs to explain which row it excludes. The `neo-test` feature is at `kernel/Cargo.toml:530`.

The two `kernel/src/main.rs` waits are at `339–344` (`std-real-smoke`) and `513–524` (the first-program wait). I found 18 lexical harness waits using `process::any_user_process()` and `yield_now()`; the last four are at `kernel/src/test_harness.rs:15006–15009`, `15053–15056`, `15092–15095`, and `15143–15146`. The other `yield_now()` occurrences around `10748–10813` are in the `swapgs_irq_ring3_sender` test thread, not boot-thread waits.

The 18 loop sites are present, but the scenario mapping is incomplete: `spawn_std_real_module_with` at `kernel/src/test_harness.rs:15081–15098` is used by `std_entropy`, `std_sealed`, and `std_sealed_ambient` as well as `std_real_smoke` (`2955–3027`); `ring3_fault_probe_run` at `15135–15149` is used by every `ring3_fault_*` scenario enabled at `4051–4059`, not only `ring3_fault_mf`. Those scenarios need to be included in the affected scenario inventory and local-run list.

## 2. Per-kernel effects and verdict sensitivity — **Partial / Fail**

Section 3 accounts for CPU 0's changed rotation, the reap cadence, the USB/touchpad/boot-input nap callers, and the eight-slot table with its counted full-table yield fallback. These match `kernel/src/sched/tick_sleep.rs:22–23`, `35–37`, and `57–72`; `kernel/Cargo.toml:2406–2411` documents the affected nap callers. The stated *hard* reap bound of at most one tick is not established: `tick_sleep.rs:116–169` makes a sleeper ready when its deadline expires, but does not bound when the scheduler will run it and reap.

Verdicts the static argument should cover explicitly:

- `servo_host_smoke`: the loop samples whether the smoke process is alive when the OOM twin's exit is observed (`kernel/src/test_harness.rs:3102–3112`), and fails if that sample is false (`3130–3132`). Changing CPU 0's runnable set and the sampling cadence can change this concurrency verdict; Section 4 does not analyze it.
- `stylo_smoke`, `swgl_grant_smoke`, and `browser_io_smoke`: each samples `frames_peak` while waiting, then requires that a peak was observed (`test_harness.rs:3170–3196`, `3548–3582`, `3639–3667`). Section 4 discusses final frame/leak audits but not these sampling verdicts.
- `tick_preempt_ring3` has a 40 ms gap verdict (`test_harness.rs:4211–4228`); Section 4 names it, but the added one-tick wake means its unchanged window/runnable-set assertion still needs the proposed dynamic comparison.

The note's other two examples do not appear to be affected by this wait change: `phase2_perf_proxy_baseline` resets and reads its exact counters around a kernel-local loop, not a user-process wait (`test_harness.rs:8710–8725`, `8759–8780`); the idle-tick readers `desktop_idle_parks` and `desktop_idle_spins` are desktop scenarios (`test_harness.rs:705–709`), and `desktop` includes `wait-multiplex` (`kernel/Cargo.toml:272–275`).

## 3. What test kernels compile — **Pass with a coverage limitation**

Adding `tick-sleep` to `neo-test` changes every test kernel's feature closure (`kernel/Cargo.toml:530`), compiling the timed-sleep table and its timer path even when a scenario did not previously depend on it. I found no scenario whose purpose is to prove behavior with the `tick-sleep` feature absent. The existing tick-sleep controls instead compile the feature and force its runtime park path to fail (`kernel/Cargo.toml:2448–2456`; `kernel/src/sched/tick_sleep.rs:109–114`). This does not weaken an existing feature-off scenario, but the feature-off fallback itself will no longer be exercised by generic `neo-test` kernels.

## 4. Dynamic proof and kill switch — **Fail as written**

Section 4's per-scenario comparison against main at the same base, including named control failures and timing deltas, is an appropriate dynamic proof of verdict equivalence if every affected scenario is included. No QEMU run, build, or test was run for this design review.

The proposed `neo-test-boot-wait-spin` only restores the helper's yield branch. Since `neo-test` also gains `tick-sleep`, the control still compiles changed code and changes other timed-nap users. It cannot reproduce main's full test-kernel results or bytes by itself. For example, an `ipc_heap_kill_smoke` kernel (`neo-test-ipc-smoke`) gains the feature through `neo-test` (`kernel/Cargo.toml:530`, `536`); the proposed kill switch does not remove it. Section 3's product and kernel-only identity checks do not test a named wait-spin control kernel. The “bit-for-bit” claim and the requested same-main result therefore need a control that restores the old feature closure as well as the old wait behavior, plus an identity comparison for a named test kernel.

## 5. Product and desktop kernels — **Pass as a scoped design claim; desktop hash not specified**

The `product` feature list does not include `neo-test` (`kernel/Cargo.toml:168–178`), and `desktop` includes `wait-multiplex` (`272–275`), so the proposed test-only feature addition leaves their feature sets and current wait choice alone. The gate proposes a product identity check in Section 5 of the note. It does not name a desktop-kernel identity check, so byte identity for desktop builds is not independently evidenced by that gate. The helper/use sites must retain the stated `neo-test` scope for this claim to hold.

## 6. Gate — **Partial / Fail on local coverage**

Section 5 names `full-alone`, a full-tier run across eight shards, the local QEMU set, and a high-effort cross-family SMP/scheduler reviewer; the reviewer routing is appropriate. The local set says “20 loop owners’ scenarios,” but its scenario mapping omits the shared-helper users listed in item 1. Add `std_entropy`, `std_sealed`, `std_sealed_ambient`, and all enabled `ring3_fault_*` variants (or explicitly document which are excluded and why). The dynamic main comparison and corrected kill-switch comparison from item 4 should be part of the gate evidence.

Semantic code search was unavailable, so I used direct reads of the source files named above. No QEMU, build, or tests were run; this is a docs-only review.

Cleanup: no throwaway checkout/worktree or build output was created, so nothing was removed.
