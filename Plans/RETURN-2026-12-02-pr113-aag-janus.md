<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 417 / relay 409 — #113 C3c-2a cross-family review

**Seat:** Janus (Codex family). **Date:** 2026-12-02.
**Reviewed head:** `f14abc97b88e5f4d9b1604cebc96ab26994d7bc7`, on
`claude/ot61-c3c2a-helper-threads`, against base `3dcce847`.
**Return branch:** `codex/pr113-aag-janus` (branched at the reviewed head).
**Dispatch:** `Plans/DISPATCH-2026-12-02-relay-417-pr113-c3c2a-aag.md` from `origin/main`.
This includes the previously unreturned relay-409 design read, especially THINK §§3–5 and §8.

**Verdict: FAIL of the complete dispatch checklist.** The strict timeout/wake classification has a
reproduced counterexample. The CP table also claims a process-exit discriminator that C3c-2a deliberately
defers, and the PR body still states the superseded check-20 assertion. I found no shutdown dependency cycle
in this embedding and no missing join of a C++ helper. Distinguish those findings from the coverage and
disclosure failures below.

All source locations below are at the reviewed head. For upstream locations, **SM** means
`third_party/ot61-mozjs/vendor/mozjs-138c9470/mozjs-sys/mozjs`, and **MOZ** means
`third_party/ot61-mozjs/vendor/mozjs-138c9470/mozjs`. Frozen modified files are named explicitly.

## 1. CP table — FAIL overall; individual results below

| Class | Result | Guard and discriminator actually present |
|---|---|---|
| CP-14 | PASS | `userland/neo-crt/src/seqcond.rs:87` takes the sequence lock before releasing the caller's mutex; `:106` bumps and notifies under that lock. The pool publishes `nextTask` under its state lock before signalling (`SM/js/src/vm/InternalThreadPool.cpp:211`, `:300`) and checks that predicate before waiting (`:311`). Check 22 (`userland/mozjs-smoke/src/smoke.rs:412`) plus the scenario timeout detects a lost shutdown wake. The stronger existing host discriminator and its failing-order control are `tools/neo-crt-logic-tests/src/lib.rs:202` and `:211`. Check 21 is an aggregate witness, not proof that every task signal arrived. |
| CP-58 | FAIL | `userland/neo-crt/src/thread_record.rs:73` splits correctly **if** its input is correct, but `seqcond.rs:47` discards the native timeout result and `:90` tests sequence movement before reconsidering the deadline. Item 2 gives a reproduced expired wait counted as a wake. The host split test at `tools/neo-crt-logic-tests/src/lib.rs:283` only supplies booleans; it cannot find this producer-side error. Also, the THINK's claim that pool idle waits use `pthread_cond_timedwait` is false: `SM/js/src/vm/InternalThreadPool.cpp:316` uses untimed `wait`, mapped to `pthread_cond_wait` at `SM/mozglue/misc/ConditionVariable_posix.cpp:91`. |
| CP-84 | PASS for the existing guard/tests | `SM/mfbt/ThreadLocal.h:145`, `:246` select pthread keys; neo-crt uses thread-local `SLOTS` (`userland/neo-crt/src/pthread.rs:744`), generation checks (`:775`, `:781`, `:802`), and invokes destructors without holding `KEYS` (`:846`). The lower layer installs the initial TCB before spawning and the child's TCB before user code (`userland/neoplutarch-std-overlay/std/thread_neoplutarch.rs:55`, `:87`; `userland/neoplutarch-std-overlay/std/neoplutarch_rt/tls.rs:148`). The named C3b key tests exist: `userland/cxx-runtime-smoke/c/pthread_checks.c:177` checks worker values, destructors and main-thread isolation; xtask requires the corresponding check-23 line at `tools/xtask/src/main.rs:21362`. Check 25 (`smoke.rs:381`) is useful end-to-end data validation, but alone does not specifically prove TLS isolation. |
| CP-85 | FAIL as a claimed C3c-2a discriminator; explicitly deferred scope | The guard exists at `kernel/src/arch/x86_64/syscall.rs:1667` and `kernel/src/sched/process.rs:5610`. However, THINK §5 names §4.3's OOM/crash-with-live-helpers tests. Those scenarios are absent from this head. The normal smoke joins everyone at `smoke.rs:412` before `:432` exits. Concrete coverage counterexample: remove the group-exit hook, then run the successful normal smoke; it still has only the main thread at process exit and passes. `any_user_process()` and frame equality (`kernel/src/test_harness.rs:3536`, `:3552`) do not exercise this failure in that input. The PR body openly assigns live-thread OOM/crash to C3c-2b; this is not an undisclosed scope cut, but #113 cannot close that row. Existing `std_threads` / `threads_exit_group` tests remain the substrate evidence. |
| CP-106 | PASS | Both `userland/neo-crt/c/stdout.c:27` and `userland/neo-crt/c/stderr.c:27` use `.lock = 0`; owner-sensitive locking is `userland/neo-crt/src/lib.rs:345`. Existing `cxx_runtime_smoke` checks 16/17 test lock exclusion and concurrent long writes; both remain required at `tools/xtask/src/main.rs:21358`. A normal helper need not print, so smoke check 25 would not substitute for those tests. |
| CP-107 | PASS | `seqcond.rs:106` and `:114` notify before dropping the sequence lock. The host tests at `tools/neo-crt-logic-tests/src/lib.rs:202`, `:211` directly discriminate the old order. Check 22 also fails to finish if a shutdown notification is lost. Each internal-pool helper has its own wakeup condvar (`SM/js/src/vm/InternalThreadPool.cpp:58`), so the multi-waiter host test is stronger than this pool's use alone. |
| CP-111 | PASS for the dependency question in this smoke | The blocking drop under `ENGINE_STATE` is real (`MOZ/mozjs/src/rust.rs:236`); it is not deferred. The audited helper path cannot acquire that private Rust mutex, and the helper-state mutex is released across each join (`SM/js/src/vm/InternalThreadPool.cpp:184`). Item 5 describes the scope of this conclusion. Check 22/scenario timeout observes a join deadlock, although it is not an exhaustive lock-order test. |

Additional applicable bank classes omitted as explicit rows: **CP-3x** (a wake-count readiness test must
observe actual parking, `docs/concurrency-pitfalls.md:2348`), **CP-13** (a multi-word snapshot is not made
atomic by atomic fields), **CP-83** (FS.base preservation), **CP-90** (concurrent memory-account charges),
and **CP-112** (publish before allowing the child to run). The broad "kernel cross-CPU" row partly covers
83/90. For 112 the new instrumentation is ordered correctly: `pthread.rs:175` counts creation before
`:184` releases the child's ready gate, and `:165` sets `OURS` before calling the C entry point. For 13,
`thread_record.rs:84` is a sequence of independent loads, not a transaction; the post-join check is safe
because all counted writers have finished. For 3x, `settled()` (`smoke.rs:187`) is a 50-ms quiet-period
heuristic, not proof that every helper has entered its wait. A helper can be descheduled for all five
reads and start later. Do not describe that heuristic as a scheduling barrier.

## 2. Condvar deadline and pre-block signal — FAIL / PASS respectively

**FAIL: the stipulated "deadline passed, never a wake" rule.** Concrete interleaving in
`userland/neo-crt/src/seqcond.rs:90`:

1. A records sequence 0, releases the caller mutex, and enters a 100-ms timed wait.
2. B obtains the internal sequence mutex while A sleeps and holds it past A's deadline.
3. A's underlying timed wait expires; A cannot reacquire that mutex yet.
4. B increments the sequence and notifies under the mutex, then unlocks (the same critical-section
   operations as `SeqCond::signal`, `:106`).
5. The native wait returns a timeout result, which the `Cv` adapter discards (`:47`). A sees sequence 1,
   skips the loop body/deadline check and returns `Ok(false)` at `:102`.
6. `pthread.rs:609` supplies that false to `cond_returned`, which increments **wakes**, not **timeouts**.

A host reproducer mounted the exact `seqcond.rs` and `thread_record.rs`, wrapping a real std condvar only
to observe its discarded result. Output:

```text
native timed_out=true, SeqCond timed_out=false, wakes=1, timeouts=0
```

This establishes the dispatch's strict classification failure, not a claim that every timeout/signal
race returning success violates POSIX. The implementation needs an explicit race policy and a test at
the condvar-to-record seam. Preserve the underlying timeout information if that is the intended cause
classification. A simple new clock check alone would also misclassify a timely signal whose waiter was
scheduled late. This bug predates this diff; the new counters inherit it and the PR newly claims the
stronger discriminator.

**PASS: a signal in the unlock-to-block window is retained.** A holds the sequence mutex across the
caller's unlock and hands it atomically to the underlying wait (`seqcond.rs:87`). B cannot change the
sequence in a gap that A misses. A signal before A even begins a condvar wait is not queued by POSIX
condvars; for the pool, `nextTask` / `terminating` are the persistent predicates under the helper-state
mutex (`InternalThreadPool.cpp:300`, `:313`). An early task or shutdown signal therefore does not strand
that helper.

## 3. Checks 21 and 26 — PASS for the current pool path, with bounded claims

The task-wake inference is supported by source, rather than by the counter name alone:

- The pool's per-helper `wakeup` is notified only by task assignment and shutdown
  (`SM/js/src/vm/InternalThreadPool.cpp:180`, `:300`, `:306`). The idle wait is untimed (`:316`).
- A spurious native return with unchanged sequence loops inside `seqcond.rs:90`; it is not recorded.
- The pthread creation ready gate (`pthread.rs:153`) and mutex lock hand-off (`:458`, `:508`) use Rust
  std condvars directly, bypassing the counted C `cond_wait` at `:597`. The SpiderMonkey trampoline
  startup handshake is a mutex (`SM/js/src/threading/Thread.h:219`), not a counted condvar wait.
- `GlobalHelperThreadState::notifyAll` broadcasts **consumerWakeup**, a distinct condvar
  (`SM/js/src/vm/HelperThreads.cpp:285`), after running a task (`:623`). There is no startup broadcast
  to all of the idle pool's `wakeup` condvars. A helper waiting inside an already-running task can
  contribute another wake; that still entails helper work.
- The current main-thread-fallback path would produce no pool wakes. A dispatched GC task cannot be
  stolen back to main once dispatched to the pool (`SM/js/src/gc/GCParallelTask.cpp:110`).

Check 21 (`smoke.rs:389`) is consequently a witness of helper work in this workload, not an exact count
of tasks, a witness for every helper, or proof that a particular compaction task ran off-main. Counting
happens before reacquiring the caller mutex (`pthread.rs:609`), so a wake by itself is not a task
completion event; the synchronous GC/task-join paths provide the accompanying completion discipline.
The timed-wait problem in item 2 does not turn the pool's untimed idle wait into a periodic rescuer.

For check 26, both parameters really are set to zero (`smoke.rs:307`), SMALL creates only 100 objects
(`:133`), the result and zero **delta** in wakes are asserted (`:320`), and both settings are restored
(`:322`). In this fresh-runtime workload no explicit GC or helper operation is requested by SMALL.
The successful target gate confirms the control held for that run. Disabling marking and compaction
alone is not a general disable-all-background-work switch; the small workload and quiet initial state
matter. The `settled()` heuristic cannot guarantee quiescence under arbitrary scheduling, and 26
would not reject a non-task wake already included in its baseline. That does not introduce a current
startup false positive: the source paths above exclude such a startup wake. A task-entry/completion
counter would be a more direct future discriminator.

## 4. Exit/join and record ordering — PASS

`MOZ/mozjs/src/rust.rs:247` calls `JS_ShutDown`; `SM/js/src/vm/Initialization.cpp:263` destroys helper
state; `SM/js/src/vm/HelperThreads.cpp:247` waits for outstanding tasks then shuts down the pool.
`SM/js/src/vm/InternalThreadPool.cpp:176` sets termination, notifies every helper and joins each one,
releasing the helper-state lock across joins. `:313` exits the loop when terminating; profiler cleanup
then returns through `ThreadMain` (`:247`). `SM/js/src/threading/posix/PosixThread.cpp:66` calls the real
`pthread_join` and release-asserts success.

`userland/neo-crt/src/pthread.rs:166` runs the entry point and key destructors before `THREADS.exited()`;
`:210` completes `JoinHandle::join()` before incrementing joined. Creation is counted before the child
is released. The counts use SeqCst (`thread_record.rs:59`); no counted helper can remain executing its
C++ work after every successful join. The target std PAL actually joins via the kernel
(`userland/neoplutarch-std-overlay/std/thread_neoplutarch.rs:70`), and the kernel waits for the done
word (`kernel/src/sched/process.rs:5328`). Check 22 requires created, exited and joined all equal the
recorded pool size (`smoke.rs:422`). Counting exited alone would be too early; requiring joined closes
that user-code lifetime gap.

This does not claim every kernel stack has already been reaped at check 22: the kernel publishes
thread-done before its final scheduler exit (`process.rs:5213`, `:5237`), and collection allows an
unreaped record (`:5294`). Check 23's process drain and exact frame accounting cover reclamation
(`kernel/src/test_harness.rs:3536`, `:3552`).

## 5. CP-111 lock dependency — PASS for this embedding

`ENGINE_STATE` is private to `MOZ/mozjs/src/rust.rs:167`; its only lock sites are init (`:204`) and
engine drop (`:238`). Engine handles merely decrement an atomic on drop (`:195`). This smoke installs
no helper/profiler callback that enters those Rust functions. The profiler callback slots start null
(`SM/js/src/vm/HelperThreads.cpp:212`), and the optional callback calls in
`SM/js/src/vm/InternalThreadPool.cpp:255` and `:270` therefore cannot reenter the engine here.

The smoke drops roots and runtime at the inner scope boundary (`smoke.rs:408`) before dropping the
engine (`:412`). It holds no stdout, heap or pthread-key guard across that drop. Helper shutdown
releases the C++ helper-state mutex for each join (`InternalThreadPool.cpp:185`); key destructors are
called outside `KEYS` (`pthread.rs:846`). Thus no helper needs a lock this dropping thread retains.
The join-under-`ENGINE_STATE` remains a fact, not a general exemption from CP-111's prefer-deferral
rule. Adding callbacks or another embedding requires checking this conclusion again; "C++ cannot
call Rust" would not be a valid general argument.

## 6. Kill-switch — PASS

`userland/mozjs-smoke/src/bin/mozjs-smoke-single.rs:15` selects Single. Before `JSEngine::init` at
`smoke.rs:247`, Single calls the exported switch (`:241`). Patch 0006's target-only wrapper sets
`gCanUseExtraThreads` false in
`third_party/ot61-mozjs/generated/patched/mozjs-sys/mozjs/js/src/vm/Runtime.cpp:70`, `:76`.
Runtime initialization gates pool creation on that flag (`:185`). Checks 20/21/22 require zero
created/woken/exited/joined (`smoke.rs:291`, `:402`, `:424`), including after runtime destruction.

C3c-1's CHECKS, ALLOCATE and SURVIVORS constants are byte-identical to base `3dcce847`; the alignment,
realm, eval/type, allocation and post-GC assertions remain (`smoke.rs:230`, `:265`, `:331`). xtask
requires their serial success lines for both binaries (`tools/xtask/src/main.rs:21323`); both use the
same exit-zero and frame-return kernel guard. "Gives C3c-1's results" is supported; literal full output
identity is not claimed, since the tag and extra checks differ intentionally.

## 7. THINK §8 falsification observability — PASS, within the specified windows

| Falsification input/observation | Enforcing check |
|---|---|
| Wake count changes during the no-work measurement (`w0=0`, `w1=1`) | `smoke.rs:320` fails 26 even if SMALL returns 100. Baseline startup wakes outside this window are not tested by this control; item 3 audits that path separately. |
| Shrink leaves exactly the normal-GC byte count, survivors intact | `smoke.rs:379` fails 24 on `bytes_b == bytes_a`, independently of 25. Check 27 (`:355`) also fails if compaction is configured off; there is no skip. |
| Shutdown returns with one helper not exited or joined | `smoke.rs:422` fails 22 on either unequal count. If shutdown never returns, the enclosing scenario timeout fails instead. Returning from runtime destruction must precede the snapshot. |

These are source-level falsification checks; I did not claim to have run those three engine mutations.
The nine passing host tests do not establish the timeout classification, as the separate reproducer shows.

## 8. Any weakening — FAIL of the literal PR-body disclosure condition

The review compared the full 16-file diff and the current API PR body, not only the head commit.

- **Check 20 was loosened:** the first implementation required equality between the GC's helper count
  and created threads; `f14abc97` instead accepts `created >= 2 && 1 <= helpers <= created`
  (`smoke.rs:288`, matching required-line update at `tools/xtask/src/main.rs:21318`). Concrete changed
  input: `created=2, helpers=1` failed the old predicate and passes now. The correction is justified:
  pool sizing is `max(cpus,2)` (`SM/js/src/vm/HelperThreads.cpp:97`), whereas GC helpers come from a
  clamped ratio (`SM/js/src/gc/GC.cpp:1549`). However, the **PR body still says**
  "`JSGC_HELPER_THREAD_COUNT` == `pthread_create` count, ≥ 2" and does not explain this relaxation.
  The explanation exists in THINK `docs/THINK-2026-11-12-ot61-c3c2-helper-threads.md:58`, the commit,
  and [the author's PR comment](https://github.com/SecondStageTurbine/LogansOS/pull/113#issuecomment-6839554305).
  It is therefore not hidden from all records, but it does not satisfy the dispatch's specific
  **PR-body** condition. Update that row and put the existing rationale in the body; no reason to
  restore the incorrect equality.
- **The helper-off guard in patch 0003 was removed:** explicitly described and justified in the PR
  body; the pre-init switch and Single scenario preserve its disabled mode. PASS for disclosure.
- **Control uses marking disabled, and check 24 uses heap bytes rather than total chunks:** both
  changes from the THINK draft are explicitly stated and explained in the PR body. PASS for disclosure.
  The byte predicate stays strict and additionally requires zero unused chunks (`smoke.rs:379`).
- **C3c-1:** no oracle, check, or required success line was weakened or deleted. The old main body
  moved into shared `smoke.rs`; the constants were checked byte-for-byte. Exit failure remains fatal.
- **Budgets/timeouts:** the process stays at 256 MiB (`kernel/src/test_harness.rs:3510`); the original
  scenario stays at 1024M QEMU RAM (`tools/xtask/src/main.rs:17042`). No existing timeout was increased,
  test ignored, or guard made non-blocking in the diff. Both scenarios require all added checks.

## 9. Required prior-art section and claims — FAIL on claims; sections present

C3c-2 THINK §2 (`:24`) identifies the already-vendored POSIX backend and internal pool; §5 (`:104`)
contains its consulted CP table. The inherited trap bank exists in
`docs/THINK-2026-10-31-ot61-c3c-spidermonkey.md:154`; T12 (`:171`) names explicit shutdown and is now
implemented by `smoke.rs:412`. There is no new dependency needing a fresh license/freshness survey.
The CPU clamp, minimum pool size and helper stack size claims match
`SM/js/src/vm/HelperThreads.cpp:88`, `:97` and `SM/js/src/vm/InternalThreadPool.cpp:23`.

The section's presence is a pass. Its CP-58 claim does not hold (item 2), and its CP-85 discriminator is
not delivered in this head (item 1). Those prevent an unqualified pass for "its claims hold". Record
C3c-2b as pending evidence rather than crediting its tests to C3c-2a. This review does not upgrade
inherited trap-bank proposals into executed tests: for example the older T1/T2/T4 smoke claims
(`Date.now`, cross-boot `Math.random`, unbounded recursion) are absent from both the baseline smoke
and this head. Those are pre-existing documentation/coverage gaps, not tests removed by #113.

## Verification and handoff

- Ran `cargo test -p neo-crt-logic-tests --target x86_64-unknown-linux-gnu`: **9 passed**, no failures.
- Ran the separate real-condvar deadline/late-signal reproducer against the exact target source modules:
  **native timeout became one recorded wake**, as detailed in item 2.
- Independently applied patches 0001–0006 to the touched vendored files in a temporary directory:
  **all 30 frozen patched files byte-identical**, and the one frozen deletion matched. This includes
  both Runtime.cpp changes. No generated output was edited.
- Compared C3c-1 CHECKS, ALLOCATE and SURVIVORS against base `3dcce847`: **byte-identical**.
- Independently queried GitHub's run and jobs APIs: [run 46933095400](https://github.com/SecondStageTurbine/LogansOS/actions/runs/46933095400)
  is completed/success at the exact full reviewed SHA, with **all four QEMU shards successful**.
  This is verification of the existing run, not a newly executed target gate or retained serial-value evidence.
- RAG health at `127.0.0.1:8404` was connection-refused; continued with direct source reads.
- Only this RETURN is committed. No implementation, test, timeout, or PR body was changed.

Follow-up: settle and test the condvar timeout/signal classification; correct the THINK's untimed-pool
claim and evidence attribution; update the PR body's check-20 row. Live-helper OOM/crash validation
remains C3c-2b as already declared. The source audit supports current helper dispatch and shutdown,
but the failures above must be resolved or explicitly scoped before treating this checklist as all-pass.
