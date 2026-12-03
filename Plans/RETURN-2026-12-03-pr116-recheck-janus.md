<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 426 — #116 narrow re-check — Janus

**Verdict: PASS on all five source-review items.** Relay 425's F1, F2 and
OOM-provenance gaps are closed in the reviewed code. Runtime acceptance is
still pending the full-tier run; this RETURN does not claim executed kernel
mutation controls or a green QEMU gate.

Dispatch: `Plans/DISPATCH-2026-12-03-relay-426-pr116-recheck.md`, read from
`origin/main` at `1dd08c11a`. Reviewed and branched directly from
`97f5d014f6f0e006beee046eaa4cf8e30a38d066` on
`claude/ot61-c3c2b-oom-crash`. RETURN branch:
`codex/pr116-recheck-janus`. References below are at that exact reviewed head.
I read the corrective diff from `7b420851`, the prior RETURN on `origin/main`,
Seat D's [fix account](https://github.com/SecondStageTurbine/LogansOS/pull/116#issuecomment-7369174216),
and the relevant placement, exit, retire, futex, validator and THINK paths.

1. **PASS — F1: remote live thread and mandatory kick.**
   `kernel/src/sched/process.rs:5084` routes all new threads in these three
   scenario kernels through `death_test::place_remote`. `:5130` chooses an
   initialized CPU other than the creator's, preferring APs; `:5154` places
   the thread, `:5157` counts success and `:5158` logs PID, TID, target and
   creator. The underlying `kernel/src/sched/scheduler.rs:2568` stamps CPU
   ownership and enqueues under the target scheduler lock, preserving its
   live-count reservation, then sends the startup IPI at `:2612`.

   `userland/mozjs-smoke/src/smoke.rs:257` starts the additional spinner;
   its Release store and the parent's Acquire loop (`:263`) establish that
   it entered the nonreturning ring-3 spin loop before death. That loop
   makes no syscall. The ordinary QEMU scenario adds no LAPIC-timer
   feature (`tools/xtask/src/main.rs:8596`); the PIC tick is BSP-only
   (`kernel/src/arch/x86_64/timer.rs:354`). Thus the remote AP spinner
   needs an interrupt to reach retirement. The retire tail calls
   `kick_cpus_running` at `process.rs:5671`; `:5935` sends the IPI and
   `:5942` records/logs it. The IPI handler EOIs then checks retirement
   on ring-3 interruption (`kernel/src/arch/x86_64/idt.rs:1170`, `:1177`).
   The harness requires at least three remote placements and a nonzero
   kick mask (`kernel/src/test_harness.rs:3659`, `:3662`). Its process-gone
   wait at `:3623` cannot finish with the spinner still alive. Removing
   the retire kick therefore strands the spinner in the intended QEMU
   execution (and also removes the required kick witness). This is a
   source-level mutation argument, not an executed removed-IPI run.
   With fewer than two initialized CPUs the fallback cannot silently pass:
   the placement-count guard rejects it.

2. **PASS — F2: required live-pool group exit, code 7 exactly.**
   Check 28 still requires created >= 2, exited == 0 and wakes >= 1
   (`userland/mozjs-smoke/src/smoke.rs:244`). After starting the spinner,
   the Exit arm calls `std::process::exit(7)` at `:292`; the PAL sends
   `SYS_EXIT` (`userland/neo-std-pal/src/lib.rs:109`). The harness selects
   that binary at `kernel/src/test_harness.rs:3643` and accepts exactly
   `(OOM=false, EXIT=true, code=7)` at `:3684`. It cannot substitute a
   fault-kill outcome. Removing `kernel/src/arch/x86_64/syscall.rs:1667`
   bypasses the group retire, leaves the helpers/spinner alive, and
   strands the `any_user_process()` wait at `test_harness.rs:3623`.
   This removed-hook consequence was traced in source, not run in QEMU.

3. **PASS — OOM provenance and the former synthetic #UD control.**
   `kernel/src/mm/pmap.rs:492` increments the test counter only when
   `l.charge(1)` refuses a charge. The OOM scenario checks it before
   accepting any of 0/132/134 (`kernel/src/test_harness.rs:3666`, `:3672`),
   before the second process is spawned. These are fresh scenario boots;
   the witness is not inherited from the second process. The successful
   eval-error path additionally calls `JS_IsThrowingOutOfMemory` after
   eval (`userland/mozjs-smoke/src/smoke.rs:279`) and check 30 requires
   both `r.is_none()` and `oom` at `:285`; an ordinary JS exception fails
   that check and exits 30, which the kernel rejects.

   I compiled the **exact harness guard/outcome block**, extracted from
   `let placed` through the outcome match, as a temporary host program
   with supplied atomic counts and a panic stand-in for `fail_with`.
   The prior control input (OOM=true, exit=132, three placements, a kick,
   zero refused charges) now rejects with `oom_without_quota_refusal`.
   Missing placement, missing kick and wrong exit inputs also reject;
   exit 7 and all three quota-witnessed OOM outcomes accept (eight cases).
   This checks the real decision block, not target allocation or teardown.
   For the fatal 132/134 ends the claim remains a refused budget charge
   plus an accepted fatal outcome; it does not prove the precise failing
   allocator call caused the trap/abort. That is the dispatch's bounded
   provenance requirement.

4. **PASS — THINK §5 has the corrected, bounded claims.**
   `docs/THINK-2026-11-12-ot61-c3c2-helper-threads.md:127` credits only
   the exit leg with discriminating CP-85. `:137` explicitly says CP-90
   overlap is possible, not shown. `:140` limits CP-86's new evidence to
   the remote spinner, retaining the earlier tests for late-park and
   in-kernel cases. `:141` bounds CP-30 to the helpers' futex-wait seam;
   the inherited syscall drops its pmap before waiting
   (`kernel/src/arch/x86_64/syscall.rs:8515`, `:8538`), and
   `kernel/src/sched/futex.rs:166` consumes the process reference before
   parking. `:142` correctly identifies CP-70's #UD containment plus
   second-process discriminator. The cross-CPU row at `:143` now cites
   actual remote placement rather than inferring it from four configured
   CPUs. These are scenario/guard claims, with runtime results pending;
   the created/woken counters alone are not a barrier proving every
   helper is parked at the instant of death.

5. **PASS — nothing weakened; new kernel behavior is test-only.**
   The corrective diff adds checks and the Exit leg without loosening
   the original check-28 predicate, cleanup wait, frame equality,
   underflow guard, second-process exit-zero requirement, 256 MiB process
   budget, existing scenario RAM, or timeout. The OOM outcomes remain
   0/132/134 but now all require a refused charge. The xtask serial
   requirements are strengthened at `tools/xtask/src/main.rs:21430`.
   Default features (`kernel/Cargo.toml:81`) do not include any death
   feature; all three opt-in features imply `neo-test` (`:517`–`:520`).
   The module and alternate create path are cfg-gated on those features
   (`kernel/src/sched/process.rs:5084`, `:5112`), as are the kick
   instrumentation (`:5936`), harness (`kernel/src/test_harness.rs:3591`)
   and OOM counter (`kernel/src/mm/pmap.rs:495`). With those features
   absent, the original create path remains at `process.rs:5101`, and
   quota refusal still returns the same error. Enabling a death feature
   necessarily makes a test kernel; a product/default kernel cannot
   execute this added placement or instrumentation.

Validation and limits:

- `git diff --check 7b420851 97f5d014`: passed.
- The eight extracted decision-block host cases above: passed.
- `cargo test -p xtask --offline observed_debug_success_with_single_pass_frame_is_accepted -- --exact tests::observed_debug_success_with_single_pass_frame_is_accepted`:
  passed (one existing validator sanity test; not target evidence).
- At 2026-12-03 06:10 UTC, GitHub's API reports
  [full-tier run 47045496897](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47045496897)
  at the exact reviewed SHA, **in progress**. Host tests/format/lint,
  build checks, product boot, production RNG boot and decoder fuzz jobs
  were successful; all four QEMU shards were still running when checked.
  Seat D's comment explicitly identifies this as the first compile of
  the new smoke binaries and first QEMU execution of the new code.
  No finished smoke run or executed removed-hook/removed-IPI control is
  claimed here. This worker has no `qemu-system-x86_64` executable.
- The local RAG health endpoint refused connection; direct source reads
  were used. Temporary host artifacts are under `/tmp/janus-relay426-*`;
  only this RETURN is committed.
