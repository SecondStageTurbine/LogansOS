<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: C3c-2, SpiderMonkey's helper threads, a compacting GC and OOM containment

**Seat:** D. **Date:** 2026-11-12. **Status:** design for review, no code yet. **Ladder:**
`Plans/DISPATCH-2026-10-30-seat-d-browser.md` rung 3 (C3). **Builds on:** C3c-1 (#107, `63b3e02a`), C3b (neo-crt
pthreads, #67) and `docs/THINK-2026-10-31-ot61-c3c-spidermonkey.md` §3.2, which names this step.

> **Status update (2026-11-18 audit):** merged as #112. **§6 is decided (PM, 2026-11-12):** D1 (a), SpiderMonkey's internal pool on neo-crt pthreads; D2 (b), export `js::DisableExtraThreads` and add `mozjs_smoke_single`. The §4.1 control reads parallel marking **disabled**. C3c-2a is #113 and C3c-2b is #116. The design read (relay 409) never returned and is re-queued at resume.

## 1. What this rung has to answer

ADR-078 §3's C3 row asks for four things. C3c-1 proved the first:

| C3 row | C3c-1 (#107) | C3c-2 (this THINK) |
|---|---|---|
| One realm evaluates JS | Done: eval, a closure, irregexp, `normalize`, `Date`, each against a hand-written value | Kept as is |
| GC compacts | Not shown: `JS_GC` is a normal, non-shrinking GC | A shrinking GC moves objects; survivors intact; chunks given back (§4.2) |
| Helper threads join | Off: patch 0003 sets `gCanUseExtraThreads = false` | The helper pool starts, runs tasks and joins at `JS_ShutDown` (§4.1) |
| OOM/crash kills only the content process | Not shown | An over-budget allocation and a forced crash, each with helper threads alive, end only the smoke process; every frame comes back (§4.3) |

This is **SMP-touching userland**: real threads on several CPUs (the gate runs `NEO_SMP=4`), inside one process,
through neo-crt's pthreads. So it carries a CP table (§5) and needs a **cross-family AAG lens** before it merges.

## 2. Prior art (standing rule, 2026-10-27)

No new third-party code. Everything here is SpiderMonkey's own (vendored in #87, MPL-2.0) running on neo-crt (#67,
#88). The survey for the engine itself is THINK #10's (`docs/THINK-2026-10-31-ot61-c3c-spidermonkey.md` §2).
What this rung borrows is **pattern only**:

- **SpiderMonkey's POSIX threading backend** (`js/src/threading/posix/`, `mozglue/misc/*_posix.cpp`), the backend
  Firefox runs on Linux. It's already compiled into C3c-1; only the switch is off.
- **`InternalThreadPool`** (`js/src/vm/InternalThreadPool.cpp`): `max(cpus, 2)` threads (`HelperThreads.cpp:97-101`;
  the CPU count clamped to 8, `:88-94`), each with a stack of 2 MiB less two pages (`InternalThreadPool.cpp:23`).
  It starts in `JSRuntime::init` (`vm/Runtime.cpp:176`) and is joined in `JS_ShutDown`.
- **The embedder-pool alternative**, `JS::SetHelperThreadTaskCallback` (`js/public/HelperThreadAPI.h:27`): the
  embedder runs `HelperThreadTask`s on its own threads. Not in our frozen bindings today (§6, decision D1).

## 3. What changes

1. **Patch 0003's `Runtime.cpp` hunk** drops `__neoplutarch__` from the `gCanUseExtraThreads = false` branch, so our
   target takes upstream's POSIX default (`true`). The patch gets smaller, not larger. The `wasm::EnsureEager...`
   hunk beside it stays: wasm stays off.
2. **The generator re-runs** (the frozen `generated/patched/` tree changes in that one file). The drift check proves
   no other frozen output moved.
3. **The smoke** (`userland/mozjs-smoke`) gains the checks in §4 and ends by dropping its runtime and engine, so
   `JS_ShutDown` runs and joins the pool before `exit(0)`. C3c-1's smoke exits without shutting the engine down,
   which C3c's trap T12 said it did: that gap gets closed here.
4. **neo-crt** gains a test-visible thread record (§4.1): threads created, threads exited and joins completed, and
   per-thread condvar wakes. Plain counters, no new lock.
5. **The scenario** `mozjs_smoke` stays the gate; two crash variants (§4.3) are new scenarios beside it.

## 4. The checks

### 4.1 Helper threads start, work and join

| Check | Reads | Passes when |
|---|---|---|
| 20 | neo-crt's created count after `JS_NewContext`, and `JS_GetGCParameter(JSGC_HELPER_THREAD_COUNT)` | At least 2 threads made (`max(cpus, 2)`, `HelperThreads.cpp:97-101`), and the GC's count between 1 and that. *(Corrected after the first gate run, #113: `JSGC_HELPER_THREAD_COUNT` is the GC's share of the pool for parallel work, `cpus × JSGC_HELPER_THREAD_RATIO` clamped, not the pool's size, so the first draft's "both equal" failed with 1 and 2. That run also showed std's `available_parallelism` returning `NotFound` on our target, so neo-crt's `sysconf` reports 1 CPU and SpiderMonkey sizes for one even at `NEO_SMP=4`; the smoke prints both.)* |
| 21 | neo-crt's per-thread condvar wakes, summed over the helper threads, before shutdown | ≥ 1 after the compacting GC of §4.2. The pool only wakes a helper to run a task or to exit, and exit hasn't happened yet, so a wake means a task ran off the main thread |
| 22 | neo-crt's joined and exited counts after `JS_ShutDown` returns | Both equal check 20's count; no helper thread is left |
| 23 | The process's exit code and the kernel's frame count | 0, and every frame back (as C3c-1) |

Check 21 is the one that tells "the pool started" apart from "the pool did work". A version where helper threads
start but every task still runs on the main thread passes 20 and 22 and fails 21.

**Check 26, the control for check 21** (an assertion in the scenario, not a printout). Parallel marking is
**disabled** (`JSGC_PARALLEL_MARKING_ENABLED` = 0) and compaction is off (`JSGC_COMPACTING_ENABLED` = 0). The smoke
then makes a hundred small objects, too few to start a GC, so no helper has a task. The scenario requires the
helper-wake count to stay where it was: **0 new wakes**. Both counts are read once the thread record has stopped
moving (no change over five reads 10 ms apart), so a helper still starting or settling can't land in the window.
If check 26 fails, the wake count is measuring something other than tasks, and check 21 is redesigned before it's
trusted (that's the falsification test for this discriminator). Both settings are restored afterwards. *(Corrected
on review: the first draft said parallel marking "enabled", which would produce wakes.)*

### 4.2 The GC compacts

1. Allocate about 8 MiB of objects and strings and keep every 16th (C3c-1's pattern, larger). Nearly every arena
   then holds a few survivors, so a normal GC frees few arenas: only compaction can pack them.
2. Drop the rest, then a normal full GC (`PrepareForFullGC` + `NonIncrementalGC(cx, GCOptions::Normal, ...)`), then
   a shrinking one (`GCOptions::Shrink`).
3. **Check 27:** `JSGC_COMPACTING_ENABLED` reads 1 (SpiderMonkey's default). The check fails, not skips, if it's off.
4. **Check 24:** `JSGC_BYTES` (the heap in use) after the shrinking GC is below its value after the normal GC, and
   `JSGC_UNUSED_CHUNKS` is 0 (Shrink releases empty chunks). The chunk totals are printed too. *(The first draft
   compared `JSGC_TOTAL_CHUNKS`. Heap bytes are the direct measure: with survivors in nearly every arena, only a GC
   that moved them can free arenas, while chunk counts can also fall from empty-chunk expiry alone.)*
5. **Check 25:** every survivor still has its index and string. Compaction moves objects and rewrites every pointer
   to them, so a wrong pointer update shows up as a wrong value, not a crash later.

Compaction is also the helper threads' main customer here: relocation and pointer updating run as parallel GC
tasks, so §4.2 is what gives check 21 something to count.

### 4.3 OOM, crash and exit kill only the content process

Each runs with the helper pool started (check 20 first) and put to work (a shrinking GC of a fragmented heap; check
28 requires the helpers created, none exited, and at least one woken), so a death has live, recently woken threads
to retire.

**Threads on other CPUs (#116's review, F1).** An ordinary thread create runs on its creator's CPU, and a futex wake
requeues a waiter on its own CPU, so without help every helper would sit on the CPU the process dies on. These
three scenarios' kernels (and only theirs: `process::death_test`, cfg'd on their features) place each new thread
round-robin on an AP other than its creator's CPU, and log it (`[ place ] pid=… tid=… on cpu …`). The smoke then
starts one more thread that spins in ring 3 and makes no syscall. At death, the helpers are **remote and parked**,
and the spinner is **remote and running**. APs get no timer tick, so only the death's reschedule IPI
(`kick_cpus_running`) ends the spinner. The kernel logs each IPI (`[ retire ] pid=… dies on cpu …: IPI to cpu …`)
and requires one (`no_remote_running_sibling` otherwise). It also requires at least three threads placed off their
creator's CPU. Needs `NEO_SMP>=2`; the gate runs 4.

| Variant | How | Passes when |
|---|---|---|
| `mozjs_smoke_oom` | The smoke allocates dense 512 KiB arrays in a loop past its 256 MiB spawn budget | The budget refused a frame charge (`Pmap::alloc_user_frame`'s refusals, counted; `oom_without_quota_refusal` otherwise), **and** one of three ends: SpiderMonkey's out-of-memory error, proven by `JS_IsThrowingOutOfMemory` after the failed eval, then exit 0 (check 30); an allocation SpiderMonkey can't fail softly hits `MOZ_CRASH` (132); a Rust allocation aborts (134). A fault before any allocation, or an ordinary exception, no longer passes (#116's review, item 4) |
| `mozjs_smoke_crash` | What `MOZ_CRASH` compiles to on our target, with the helpers alive: `MOZ_REALLY_CRASH` is `__builtin_trap()` for `__neoplutarch__` (patched `mfbt/Assertions.h`, as for WASI), so a ring-3 `ud2` | Exit 132 (#UD, SIGILL: OT-83's fault-kill). *(The first draft said 134, neo-crt's `abort`; `MOZ_CRASH` doesn't reach `abort` on our target.)* |
| `mozjs_smoke_exit` | `SYS_EXIT(7)` with the helpers and the spinner alive (#116's review, F2): the **group exit**, the path a fault kill bypasses | Exit 7, exactly |


After the first process is gone, the kernel spawns **a second SpiderMonkey process**, `mozjs-smoke-single` (helpers
off), which must run every C3c-1 check to exit 0 with its frames back: the kernel, the scheduler, the spawn path and
the memory accounts survived.

The kernel-side check is the C2.2 budget check C3c-1 already makes (`used == baseline`, no underflows), plus
`any_user_process()` false afterwards: no helper thread survives its process (CP-85 for the exit leg; CP-86 and CP-30 for
all three).

## 5. Concurrency: the CP table (pitfall bank consulted, CP-1…CP-112)

| Class | C3c-2 | Guard / discriminator |
|---|---|---|
| CP-85, a process exit that retires only the calling thread | **Delivered by C3c-2b (#116), not C3c-2a.** C3c-2a's smoke joins every helper (check 22) before `exit(0)`, so it exits with one thread and **does not exercise this guard**: with the group-exit hook removed, C3c-2a still passes (#113's review, item 1) | The guard: with `browser-runtime`, `SYS_EXIT` from a process with more than one live thread retires them all (`kernel/src/arch/x86_64/syscall.rs:1667` → `process.rs` `exit_group_current`). **Evidence, narrowed (#116's review, items 3 and 8): only `mozjs_smoke_exit`** discriminates it. It calls `SYS_EXIT(7)` with the helpers and a ring-3 spinner alive on other CPUs; with the hook removed, `SYS_EXIT` retires only the caller, the others keep the process alive, and the scenario times out. `mozjs_smoke_crash` and an OOM that ends in 132 die by the fault kill, which doesn't go through this hook, so they are evidence for the shared retire tail (CP-86, CP-30), not for CP-85 |
| CP-107, a sequence condvar that wakes after dropping its lock | **Touched.** SpiderMonkey's `ConditionVariable` is neo-crt's `seqcond` (C3b), now with several real waiters | C3b's guard (wake under the sequence lock). Discriminator: check 22, a join that never completes hangs the scenario into its timeout |
| CP-14, a lost wakeup | **Touched.** The pool parks idle helpers on a condvar and wakes them per task | Same as CP-107; check 21 also fails if wakes go missing and tasks fall back to the main thread |
| CP-58, a periodic rescuer hides a missing wake | **Touched, but not by the pool's idle wait.** *Corrected (#113's review):* the pool's idle helpers wait **untimed** (`InternalThreadPool.cpp:316` → `pthread_cond_wait`, `ConditionVariable_posix.cpp:91`), not `pthread_cond_timedwait`, so there is no periodic rescuer in the idle path. Timed waits elsewhere in the engine are still counted apart | Check 21 counts **wakes**, never timeouts. **The race policy** (`userland/neo-crt/src/seqcond.rs`, `thread_record.rs` `CondReturn`): a timed wait whose underlying wait timed out, then saw a late signal move the sequence, returns success to its caller (a `notify_one` meant for it isn't lost) but is counted as **`late`, not a wake**. The cause is the underlying wait's own result, not a clock read, so a timely signal to a waiter scheduled late stays a wake. *Fixed in #113:* before, `seqcond.rs` discarded the underlying timeout result and the review's interleaving counted one wake (`native timed_out=true … wakes=1`). Discriminator: the host seam tests `a_signal_after_the_timeout_is_late_not_a_wake` (fails with the old code), `a_timely_signal_to_a_late_waiter_is_a_wake` and `no_signal_is_a_timeout` (`tools/neo-crt-logic-tests`), which run the real `SeqCond<std Condvar>` into the real `ThreadRecord` |
| CP-84, a single-thread fallback for per-thread state | **Touched.** `MOZ_THREAD_LOCAL` uses pthread keys, now on several threads | C3b items 23 and 29. Discriminator: check 25 runs on data the helpers touched |
| CP-106, a C library's "unlocked until threads exist" streams | **Touched** if a helper prints (assertion text) | C3a's guard: neo-crt's streams always lock |
| CP-111, a last reference dropped under a global lock, when its `Drop` waits | **Touched.** `mozjs`'s `JSEngine::drop` calls `JS_ShutDown()` (which joins the pool) while holding `ENGINE_STATE` (`mozjs/src/rust.rs:236-247`) | No helper thread takes `ENGINE_STATE` (it's Rust-side; helpers are C++), so the join can't wait on it. Stated, not proven; the cross-family lens checks it |
| CP-3x, a wake-count test that barriers on "about to wait", not on parked | **Touched.** Check 26's control and check 21 read wake counts after `settled()` | **`settled()` (`smoke.rs:187`) is a 50 ms quiet-period heuristic, not a scheduling barrier**: it waits until five reads of the counts agree, which doesn't prove every helper has parked (one can be descheduled across all five reads and start later). Checks 21 and 26 don't rely on it for correctness: 21 needs one wake, and 26 a zero *delta* over a window with no work requested. A task-entry counter would be a more direct discriminator later (review, item 3) |
| CP-13, a multi-word snapshot read as if atomic | **Touched.** `ThreadRecord::counts()` reads six independent counters | Not a transaction: each load is `SeqCst`, but the set isn't one snapshot. Check 22 reads it only after every counted writer has joined, so nothing moves under it there; checks 21 and 26 compare single fields |
| CP-83, FS.base preserved per thread | **Exercised.** Helper threads each have their own TLS block | The kernel writes `IA32_FS_BASE` from the thread on every switch-in (existing guard, `threads_tls` checks 2, 3, 7, 8). Not changed by C3c-2 |
| CP-90, two CPUs charging one memory account | **Possible, not shown.** The helpers now run on other CPUs (§4.3's placement), so the main thread and a helper can charge the process's account at once, but no check observes that two charges overlapped | The existing CAS-per-level charge (`mem-quota`); every scenario's frames-back equality covers the release side. *Corrected (#116's review, item 8):* the earlier row said helpers allocate concurrently across CPUs; nothing in this rung proves it. Not changed by C3c-2 |
| CP-112, state a child must see from its first instruction, published after it can run | **Touched** by the new record | `pthread.rs:175` counts `created` before `:184` releases the child's ready gate, and `:165` sets `OURS` before the C entry point runs, so a helper's first wait is already counted as ours (review, item 1) |
| CP-11, a wrong atomic ordering | Upstream's own code; unchanged by us | Not re-proven here; it's Firefox's tested Linux path |
| CP-86, a process retire that never reaches a sibling running on another CPU | **Exercised by all three death scenarios** (#116's review, F1) | The guard: `kick_cpus_running` (`process.rs`) sends the reschedule IPI to every CPU running a thread of the dying process, and its ring-3 return retires it. **Discriminator:** the ring-3 spinner placed on an AP makes no syscall and APs get no timer tick, so with the IPI removed it never ends and the scenario times out; the kernel also requires the IPI to have been sent (`no_remote_running_sibling`). The late-park and in-kernel legs of CP-86 are **not** re-exercised here; their evidence stays `threads_exit_group`'s placed-thread roles (bank, CP-86 discriminator, roles 3–6) |
| CP-30, a force-retired thread's kernel stack freed as raw memory, leaking an owned `Arc` | **Exercised.** The helpers are parked in an untimed futex wait when the process dies, and are zombified raw | The guard: the futex syscall drops its owned `Arc<Pmap>`/`Arc<Process>` before it parks (`syscall.rs` futex wait, `futex.rs` park). **Discriminator:** a leaked `Arc` strands the process and its `Pmap`, so `any_user_process()` stays true (the scenario times out) or the frames-back equality fails. Bounded to the futex-wait park; other blocking syscalls a helper never reaches here aren't covered |
| CP-70, a ring-3 exception that halts the machine instead of killing the process | **Exercised** by `mozjs_smoke_crash` (and an OOM that ends in 132) | The guard: `ud2` in ring 3 takes `idt.rs`'s #UD handler to `contain_user_fault`, a fault kill with exit 132. **Discriminator:** a halt would end the run before the kernel's PASS line, and the second SpiderMonkey process must still run to exit 0 |
| Kernel cross-CPU (scheduler, futex, reap) | **Exercised**: the helpers and the spinner run on APs other than their creator's CPU (§4.3), on a four-CPU gate | The existing kernel guards; any regression shows in the four-shard gate. *Corrected (#116's review, item 8):* the earlier row said "four CPUs of helper threads", which ordinary placement didn't give; the test-only placement does, and its `[ place ]` lines show where each thread ran |

The kernel's behaviour isn't modified: C3c-2b adds only test-only code, compiled into its three scenarios' kernels
(`process::death_test`: the placement, the IPI log, the refused-charge count). The SMP-core rule (a cross-family lens
for kernel concurrency) still applies, because the test placement drives the cross-CPU retire paths. **The seams that are new** (SpiderMonkey's pool on neo-crt's pthreads and futex condvar, thread exit under
`JS_ShutDown`, process exit with helpers alive) **still get a cross-family lens** before merge, as the C3c THINK
said.

## 6. Decisions for J.c. / the PM

- **D1: the pool.** (a) SpiderMonkey's `InternalThreadPool` on neo-crt pthreads (what Firefox runs, and what this
  THINK assumes), or (b) `SetHelperThreadTaskCallback` with the smoke's own `std::thread` pool. (b) makes check 21
  exact (the smoke counts tasks) but needs a bindings change and isn't what Servo will run. **Recommendation: (a).**
- **D2: the kill-switch.** The rung stays opt-in as a whole (`mozjs` is outside the root workspace; default builds are
  bit-identical). For "helper threads off ≡ C3c-1": (a) keep it build-time only (the old patch hunk, restorable),
  or (b) a one-line patch exporting `js::DisableExtraThreads()` as a C symbol, so the smoke can run both modes in one
  build. **Recommendation: (b)**, a scenario `mozjs_smoke_single` that calls it before `JS_NewContext` and must
  match C3c-1's output with check 20 reading 0 threads created.

## 7. The build, in parts

- **C3c-2a:** patch 0003's hunk, the generator re-run, the neo-crt thread record (host-tested), smoke checks 20-25,
  the clean shutdown. Gate: the generator workflow, the closure build and the four shards with `mozjs_smoke`.
- **C3c-2b:** the OOM and crash variants (§4.3) and, if D2(b), `mozjs_smoke_single`.
- **Before merge:** the cross-family AAG lens on §5's touched rows.

## 8. What would prove this design wrong

- Check 21's control (§4.1) showing wakes with no work to do: the wake count isn't a task count.
- A shrinking GC on our target that leaves the heap's bytes where the normal GC left them (check 24), while
  survivors are intact: compaction isn't happening.
- `JS_ShutDown` returning with helper threads still counted live (check 22): the join isn't what we think it is.
