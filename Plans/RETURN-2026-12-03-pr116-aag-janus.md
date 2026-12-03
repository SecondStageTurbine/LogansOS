<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 425 — #116 C3c-2b cross-family review — Janus

**Verdict: FAIL. Items 1, 2, 5, 6 and 7 pass; items 3, 4 and 8 fail.**
The live-helper workloads are present and the inherited teardown path handles
their waits. The new scenarios do not establish remote-CPU retirement, do not
necessarily exercise the group-exit hook, and accept an OOM outcome without
establishing that the memory budget caused it.

Dispatch: `Plans/DISPATCH-2026-12-03-relay-425-pr116-c3c2b-review.md`, fetched
from `origin/main` at `14004ac91`. Reviewed head:
`489d3ff4139b19134a14a705d151d9b5947a3ee0`, branch
`claude/ot61-c3c2b-oom-crash`. RETURN branch: `codex/pr116-aag-janus`.
All source line numbers below refer to that reviewed head. I read its full
eight-file, +286/−13 diff, the named THINK, both earlier RETURNs, the relevant
pitfall-bank entries, and the kernel/runtime paths below. Pinned source and
host tests used a detached checkout at `/tmp/janus-pr116-relay425`; the RETURN
was written in `/home/logans/workers/janus` on the requested branch.

1. **PASS — helpers exist at death, before shutdown.**

   Both entry points select their respective modes
   (`userland/mozjs-smoke/src/bin/mozjs-smoke-oom.rs:14`,
   `userland/mozjs-smoke/src/bin/mozjs-smoke-crash.rs:14`). In shared
   `userland/mozjs-smoke/src/smoke.rs:367`, they diverge into
   `end_with_helpers_alive` while the runtime and engine remain in scope.
   Check 20 requires at least two creations (`:350`); check 28 additionally
   requires `created >= 2`, `exited == 0`, and `wakes >= 1`, after a real
   fragmented-heap shrinking GC (`:231`, `:240`). Thus this is stronger than
   a historical creation count alone.

   For the source-level lifetime argument, let `SM` denote
   `third_party/ot61-mozjs/vendor/mozjs-138c9470/mozjs-sys/mozjs`.
   `SM/js/src/vm/InternalThreadPool.cpp:313` keeps each helper in its loop
   until `terminating`; shutdown sets that flag at `:178`. Neither death
   branch calls shutdown: OOM evaluates HOG and exits (`smoke.rs:254`, `:262`),
   and crash executes `ud2` (`:269`). The engine drop is later at `:483`,
   unreachable in these modes. A helper can be idle in an untimed wait at
   death; this proves a live pool, not that a GC task is executing then.

2. **PASS — kernel retire-all, including untimed waiters and remote CPUs.**

   Normal process exit enters
   `kernel/src/arch/x86_64/syscall.rs:1667` →
   `kernel/src/sched/process.rs:5610` (`exit_group_current`), which checks
   the live-thread count and enters the shared retire tail at `:5629`.
   A ring-3 #UD takes `kernel/src/arch/x86_64/idt.rs:890` →
   `contain_user_fault` (`:700`) →
   `process.rs:5490`, reaching the same tail at `:5520`.

   `process.rs:5540` records the exit code, publishes `fault_killing` and
   `RETIRING` (`:5552`), then purges futex/join entries (`:5569`). Its loop
   at `:5575` extracts Ready siblings from every initialized CPU
   (`kernel/src/sched/scheduler.rs:2870`) and token-parked siblings from
   every CPU (`:2526`). `kernel/src/sched/futex.rs:498` purges both finite
   and infinite wait entries. The actual parked thread is then zombified;
   it does not have to receive a condvar signal or return through pthreads.

   The pool's `InternalThreadPool.cpp:316` wait reaches
   `userland/neo-crt/src/pthread.rs:618`, an untimed wait. It cannot escape
   the drain by parking late: `futex.rs:161` holds the queue lock while
   testing the process's retiring flag at `:166`, ordered against purge.
   A racing waiter is either already purgeable or refused; no periodic
   timeout is needed. CP-30 is also guarded: the futex syscall releases
   its owned pmap before blocking (`syscall.rs:8515`, `:8538`), and
   `futex.rs:166` consumes the optional process reference before the park.

   Running remote siblings receive the IPI at `process.rs:5589` through
   `kick_cpus_running` (`:5841`). The IPI EOIs before the CPL-3 retire check
   (`idt.rs:1170`, `:1177`); syscall entry/return also check
   (`syscall.rs:1113`, `:1576`), with interrupts disabled before the return
   check. A BSP user thread also encounters `timer.rs:409`.
   The caller exits at `process.rs:5597`; the reaper drains other owning
   wait queues (`:5037`) and only the last thread reap runs process teardown
   (`:5050`, `:5071`, registry removal at `:4988`). No implementation defect
   was found in these inherited paths. Their presence does not establish
   that the new scenarios exercise all of them.

3. **FAIL — sound sequential cleanup guards, incomplete discriminators.**

   The wait at `kernel/src/test_harness.rs:3608`, account equality and
   underflow check at `:3621`, and second spawn/exit-zero check at `:3640`
   are real guards. If a helper is actually left alive, threaded last-reap
   accounting retains its process (`process.rs:5050`, `:5071`), so
   `any_user_process()` (`:4891`) remains true and the first wait times out.
   That helper also retains its pmap/accounted frames. An early registry
   removal with a retained pmap would instead reach the account mismatch.
   A second successful engine run checks continued service after cleanup.
   These guards are sequential: a stranded helper prevents reaching the
   frame assertion and second process; the three are not independent proofs
   of retiring a remote thread.

   **F1 — no remote helper is arranged or observed.** The ordinary create
   path is `process.rs:5083` → `scheduler::try_push_ready`, which selects
   the **current CPU's** scheduler (`scheduler.rs:652`, `:662`). Futex wakes
   requeue onto the token's original CPU (`:2430`, `:2440`). Neither new
   workload places a helper on an AP, uses the test-only placed-create path,
   nor checks CPU IDs. Concrete control: remove `kick_cpus_running` at
   `process.rs:5589`, start the process on CPU 0, and run its helpers through
   their ordinary create/futex paths on CPU 0. Both new scenarios can still
   pass every cleanup guard. `NEO_SMP=4` supplies CPUs, not remote ownership.
   This is a source-level control, not a claimed executed kernel mutation.

   **F2 — relay 417's removed-group-exit control can still pass.** Remove
   `syscall.rs:1667`. Choose the explicitly accepted OOM outcome 132
   (`test_harness.rs:3637`); the crash workload also uses 132. Both first
   processes now use fault-kill, which bypasses the removed hook and still
   drains the helpers. Both second processes are single-threaded and exit
   normally. The pair can therefore pass unchanged. An OOM ending 0 or 134
   would catch the removed hook, but neither is required. Existing
   `std_threads`/`threads_exit_group` substrate tests are separate evidence.

   Require a death with a proven remote live thread and a required live-pool
   `SYS_EXIT` leg. Verify the corresponding removed-IPI and removed-hook
   controls fail those scenarios. Do not rely on the OOM implementation
   happening to select a particular accepted exit this time.

4. **FAIL — genuine allocation workload and fault, insufficient OOM provenance.**

   HOG really retains successively allocated dense arrays
   (`smoke.rs:153`), rather than deliberately calling abort. The process
   budget is 65,536 frames (`test_harness.rs:3586`, `:3605`). The allocation
   chain is real: neo-crt `malloc`/`raw_alloc`
   (`userland/neo-crt/src/lib.rs:104`, `:138`) → the global `SyscallHeap`
   (`smoke.rs:51`; `userland/neo-std-pal/src/lib.rs:262`) →
   `SYS_MAP_REGION` (`syscall.rs:8275`) → charged frame allocation
   (`kernel/src/mm/pmap.rs:833`, quota refusal at `:492`). The binding raises
   the engine's GC maximum to `u32::MAX`
   (`third_party/ot61-mozjs/vendor/mozjs-138c9470/mozjs/src/rust.rs:364`).

   However, nothing requires observing that quota refusal. The OOM marker
   prints **before** HOG (`smoke.rs:253`); `eval` conflates every evaluation
   error and every non-int32 result as `None` (`:181`), which check 30 calls
   OOM (`:256`). For exit 132 or 134, even check 30 need not run. The kernel
   accepts those codes without an OOM witness (`test_harness.rs:3634`), and
   xtask requires only the pre-allocation marker (`tools/xtask/src/main.rs:21398`).

   **Concrete fault control, checked on the host:** after checks 20/28 and
   the pre-allocation marker, fault with #UD before doing any HOG allocation.
   Fault-kill cleans up normally, the second process passes, and the kernel's
   exact outcome match accepts 132. A temporary test invoking the real
   `require_observed_pass` with that serial trace returned **Ok**. It included
   no quota-refusal evidence, OOM error, or check-30 success. This was a
   synthetic validator fixture, not an executed target fault injection.
   Likewise an ordinary JS exception maps to the same `None` as OOM.
   This finding concerns what the scenario establishes; it is not evidence
   that an ordinary HOG execution cannot exhaust its budget.

   The crash itself passes this item: `smoke.rs:269` executes a real ring-3
   `ud2`, generating #UD and exit 128+SIGILL = 132. It reproduces the target
   instruction used by `MOZ_REALLY_CRASH`
   (`third_party/ot61-mozjs/generated/patched/mozjs-sys/mozjs/mfbt/Assertions.h:260`),
   rather than invoking the engine's macro through an exported hook.
   Require budget-refusal provenance and distinguish an OOM error from a
   generic eval failure; an unrelated fault/abort must not satisfy that leg.

5. **PASS — CP-58 late accounting is preserved in check 28.**

   `smoke.rs:235` prints `late` separately; `:243` tests only `c.wakes`.
   `userland/neo-crt/src/seqcond.rs:115` retains the native timeout result,
   and `:121` selects `SignalledAfterTimeout` for a changed sequence after
   that timeout. `pthread.rs:609` records this category; its caller still
   receives success at `:614`. `thread_record.rs:112` has exclusive match
   arms for wakes, timeouts and late signals. A late count cannot satisfy
   check 28. The real seam tests for late signal, timely signal/delayed
   waiter, and no signal all passed in the 12-test host suite.

6. **PASS — separate features and unchanged existing scenario behavior.**

   `kernel/Cargo.toml:517` defines the two independent opt-in features;
   neither is in defaults (`:81`). The new harness block is cfg-gated at
   `test_harness.rs:3580`. The standalone smoke remains excluded from the
   root workspace (`Cargo.toml:114`). Default staging remains empty and
   scenario-specific (`tools/xtask/src/main.rs:8707`, `:8713`); existing pool
   and single scenarios still stage their original binary only (`:8723`).
   Pool and Single cannot enter the new divergent branch (`smoke.rs:367`).
   Their existing check predicates and xtask required-line list
   (`main.rs:21331`) are preserved. The explicit Single switch still runs
   before engine initialization (`smoke.rs:306`).

   There is a build-work change: selecting any mozjs scenario now compiles
   all four binaries (`main.rs:9908`), and `ot61-closure-build --mozjs` also
   builds all four (`:10332`). This does not stage the death binaries in
   the default, Pool or Single image. Image byte identity was not measured.

7. **PASS — no existing test, budget, timeout or guard was loosened.**

   I accounted for all 13 deleted lines: four in THINK (the introductory
   sentence, two variant rows, and CP-85 row); five in xtask (the old
   two-line build selection plus standalone-directory, closure-build and
   RAM match arms); four in smoke (the thread-status arm and three Pool
   match arms). The replacements extend selection to the two new binaries
   and retain existing predicates, checks and serial requirements. No
   ignored test or removed assertion appears in this diff.

   Existing mozjs RAM remains 1024M (`main.rs:17072`), the new scenarios use
   that same RAM and a 256 MiB process budget, and neither gains a timeout
   exception: the default remains 180 seconds (`:293`, `:2891`).

   Two design changes deserve explicit disclosure: the old THINK promised
   a crash **while a GC task was running**, whereas the replacement requires
   live, recently woken helpers; and the accepted OOM outcomes now include
   132. THINK `:94`/`:100`/`:101` and the
   [PR body](https://github.com/SecondStageTurbine/LogansOS/pull/116) state
   the resulting behavior. The former fits this dispatch's live-thread
   criterion; the latter creates items 3/4's coverage failures. Neither
   silently removes an existing executable assertion. This item does not
   override those failures.

8. **FAIL — prior-art section present, CP claims incomplete/overstated.**

   THINK §2 (`:24`) correctly identifies already-vendored code and adds no
   dependency requiring a new survey. §5 (`:110`) is present, carries CP-58
   forward correctly, and correctly stops crediting #113's joined-before-exit
   smoke with this rung's live-helper evidence.

   But its CP-85 evidence claim (`:114`) is too broad: item 3's accepted
   `(132,132)` pair does not discriminate a missing `SYS_EXIT` group hook.
   Its generic kernel row (`:127`) also describes four CPUs of helper
   threads, and CP-90 (`:124`) describes concurrent allocation across CPUs;
   ordinary helper placement does not establish either cross-CPU condition.
   The inherited CAS charge guard exists; this PR adds no observation proving
   the claimed two-CPU exercise.

   At least these directly relevant bank classes need explicit treatment:

   - **CP-30** (`docs/concurrency-pitfalls.md:1158`): raw retirement of a
     helper parked in futex/condvar must strand no owned kernel-stack Arc.
     This is central to the new workloads, absent from the table. The
     drop-before-park guard and frames/account discriminator are described
     in item 2; document their bounded coverage.
   - **CP-70** (`concurrency-pitfalls.md:3386`): a ring-3 fault must kill the
     process instead of halting the machine. The new crash directly exercises
     it (`idt.rs:890`, second engine at `test_harness.rs:3640`), but the
     table omits it.
   - **CP-86** (`concurrency-pitfalls.md:3961`): mentioned parenthetically in
     the CP-85 row, but no stated remote-running/late-park discriminator is
     supplied by these scenarios. The bank names the separate
     `threads_exit_group` placed-thread tests (`:4015`). Cite those as
     inherited evidence and state this rung's gap, or add the missing leg.

   The other inherited rows remain bounded as previously reviewed: wake
   classification, sequence-lock notification, TLS/FS-base restoration,
   stream locking, pre-release creation publication, and the post-join
   snapshot are not changed here. CP-111's engine-drop/join does not run in
   the dying first process; the existing normal and second Single paths add
   no new callback that takes `ENGINE_STATE`. Their earlier source argument
   is not a general claim that C++ can never reenter Rust.

Verification and handoff:

- `cargo test -p neo-crt-logic-tests --target x86_64-unknown-linux-gnu`:
  **12 passed, 0 failed, 0 ignored**.
- `cargo test -p xtask --target x86_64-unknown-linux-gnu`:
  **213 passed, 0 failed, 1 pre-existing ignored**.
- Temporary host test
  `relay425_review_probe::oom_validator_accepts_a_fault_without_quota_or_oom_evidence`:
  **1 passed**. It used the kernel's exact outcome match copied from this
  head and the real xtask validator, with checks 20/28, the pre-allocation
  OOM marker, a #UD/132 cleanup trace, second Single PASS, and terminal PASS.
  No HOG completion, quota witness or OOM error was supplied. Removed the
  temporary module and verified the pinned checkout is byte-for-byte clean.
- Independently queried the PR and Actions APIs. The PR head and
  [full-tier run 47038334541](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47038334541)
  both name the exact reviewed SHA. At **2026-12-03 05:08 UTC** the run was
  **in progress**, with all four QEMU shards still running; host and build
  jobs were successful. No completed green QEMU gate or retained target
  OOM exit value is claimed. No new QEMU run was dispatched for this review.
- RAG health at `127.0.0.1:8404` was connection-refused; used pinned direct
  source reads. No implementation, test, PR body or timeout is changed in
  this RETURN commit. The pre-existing untracked Windows-named npm cache
  in the worker checkout is untouched and excluded.

Follow-up: add required remote-thread and live-pool `SYS_EXIT` coverage,
establish quota-caused OOM independently of generic faults/errors, and
correct/complete the CP table. Re-check those discriminators before treating
the eight-item checklist as all-pass.
