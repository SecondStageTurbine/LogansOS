<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 988 — pipe_park_kill stale-token wait

Reviewed the exact one-commit range `b989a75db..cabd0527f` on
`origin/claude/pipe-park-kill-stale`; the branch tip was `cabd0527f`.

1. **PASS — diagnosis holds on main.** On the base, `parked_for_test` counts
   every occupied reader-list slot, including a killed thread's stale token
   (`kernel/src/ipc/pipe.rs:340-350`). The full-list leg kills all `PARK_MAX`
   victims and then waits on that count (`kernel/src/test_harness_pipe.rs:974-1005`).
   The pipe only purges tokens whose scheduler token is no longer parked when a
   new park finds the list full (`kernel/src/ipc/pipe.rs:302-317`). Therefore
   the count can already be `PARK_MAX` before a live reader runs; the extra
   reader can be the one that purges stale entries, parks in the freed slot,
   and is reported stranded.

2. **PASS — the replacement wait requires live readers.** The test snapshots
   the victim tokens (`kernel/src/test_harness_pipe.rs:996-1000`) and waits for
   `PARK_MAX` occupied entries with none equal to a snapshot victim
   (`kernel/src/test_harness_pipe.rs:1015-1022`). The first live reader that
   encounters the full list purges all stale victims, after which the live
   readers fill the list. CPU and slot may repeat between a victim and a live
   reader. Generation increments on each reuse (`kernel/src/sched/scheduler.rs:1359-1373`),
   and the thread ID is allocated from a monotonic global counter
   (`kernel/src/sched/thread.rs:212-216`), so the full tuple cannot repeat in
   ordinary execution; only the documented theoretical `u64` generation/TID
   wrap could make that identity repeat.

3. **PASS — test-only and no pipe behavior change.** The new accessor is gated
   by `#[cfg(feature = "neo-test")]` (`kernel/src/ipc/pipe.rs:340-350`), and
   the scenario feature is a test feature (`kernel/Cargo.toml:528-532,
   1510-1511`). The diff changes only `kernel/src/ipc/pipe.rs` and
   `kernel/src/test_harness_pipe.rs`; the pipe's `park` implementation is
   unchanged (`kernel/src/ipc/pipe.rs:290-330`). Thus no product-kernel text
   is added by the accessor.

4. **PASS — scenario strength and control remain intact.** The existing
   victim-kill, stale-reader, writer-kill, full-list, extra-reader `EAGAIN`,
   live-reader result, ARC, zombie, and final pass checks remain
   (`kernel/src/test_harness_pipe.rs:935-1050`). The scenario control remains
   declared and documented to fail with `pipe_park_kill_arc_leaked`
   (`kernel/Cargo.toml:1510-1511`; `tools/xtask/src/main.rs:7850-7861`). The
   added `old_wait_satisfied_by_stale_tokens` line is explicitly logging only
   (`kernel/src/test_harness_pipe.rs:1005-1014`); it is not consumed as a
   verdict. The xtask's required pass sequence still excludes that log and
   requires the final pass line (`tools/xtask/src/main.rs:23970-23984`).

**Checks run:** `git diff --check b989a75db..cabd0527f` passed. The focused
`cargo neo-test pipe_park_kill --no-meta` build completed successfully, but QEMU
did not run: all four attempts stopped before image setup because the required
Limine directory is unavailable in this worker (`FAIL-build`). I did not claim a local scenario or
control result; the seat's reported 3-pass run and failing control remain the
seat's result.

Prior-art: not applicable to this test-only witness/harness change; no
production driver, scheduler, SMP algorithm, or product-kernel behavior was
introduced.

Cleanup: after push, ran `cargo clean` in this worker folder; no throwaway
worktrees were created.
