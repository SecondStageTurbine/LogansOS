# RETURN 985 — boot-thread wait note revision 2

Reviewed `docs/NOTE-2026-12-13-boot-thread-wait.md` at the named commit `469194a01` (range `f4ef9755b..469194a01`) on `claude/b17-boot-wait-design`. Compared claims with `origin/main`.

## 1. Counts and shared-loop users — closed

Section 2 gives 611 rows, 105 with `wait-multiplex`, and 506 without. Its recount strips comments before recognizing scenario fields, so it includes `setup_menu_lang`; the row is in `tools/xtask/src/main.rs`'s `TEST_SCENARIOS` table (table begins at `tools/xtask/src/main.rs:3872`). The arithmetic agrees (105 + 506 = 611).

Section 2 includes all four users of the std module wait (`std_real_smoke`, `std_entropy`, `std_sealed`, `std_sealed_ambient`) and all seven `ring3_fault_*` users, both in the affected-loop description and the local QEMU list in section 5. Main confirms the shared std wait at `kernel/src/main.rs:325-342`; the ring-3 shared helper is `kernel/src/test_harness.rs:15123-15149`, with the seven feature-gated variants at `15101-15121`.

## 2. Reap bound — closed

Section 3 correctly describes the sleeper becoming Ready at its deadline and then waiting for its CPU 0 turn. The bound `1 + (R − 1) + D` counts one deadline tick, at most `R − 1` other runnable-thread slices, and preemption-disabled/deferred ticks `D`; only the initial one-tick deadline delay is new versus the spinning waiter. Main's waiter currently checks/reaps at `kernel/src/main.rs:513-524`.

## 3. Verdicts sampled while waiting — one caveat

Section 4 names the four affected verdicts. The `stylo_smoke`, `swgl_grant_smoke`, and `browser_io_smoke` loops take their first frame sample at the top of the loop before their first yield, at `kernel/src/test_harness.rs:3170-3174`, `3548-3553`, and `3639-3644`. The spawned user process has already been loaded before these loops (`3167`, `3538-3540`, `3626-3637`), so slower later sampling cannot erase the already-observed peak. The note's proposed explicit pre-loop sample would make that invariant direct in the implementation.

For `servo_host_smoke`, main currently records the verdict by checking `process::get(smoke)` after observing the OOM twin's exit (`kernel/src/test_harness.rs:3103-3113`), which can change with delayed sampling. Section 4 correctly proposes comparing per-exit sequence numbers and says to check the event-based verdict first against main's spinning waiter.

The sequence number can itself be raced if it is merely allocated with a counter increment separate from publishing the exit record: on concurrent exits, one process can obtain a lower number and be delayed before recording while another records first. The build must serialize number allocation with the exit-record event (for example, allocate while holding the same exit-record lock, or publish an atomic order whose linearization point is the record itself). Main has no such sequence-number implementation yet, so this is a condition on the proposed build, not a claim that the note's described design is already implemented.

**Build readiness: not yet ready.** The scenario counts, loop coverage, bound, and three frame verdicts close. Before the build, the event sequence must be specified and implemented at a synchronization point that makes it race-free, then checked against the spinning waiter as the note requires.

## Execution and cleanup

Docs-only review; no build, QEMU run, or tests were run. The semantic-search endpoint was unavailable, so I used direct source reads. No throwaway worktree or build output was created; nothing was removed.
