<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# B-15: the WM's stack headroom

**The problem.** The WM (neo-init's `desktop_session::run`) runs on the main thread's fixed 64 KiB user stack
(`USER_STACK_SIZE`, `kernel/src/sched/process.rs`; every page mapped and zeroed at spawn). In the debug build the
gate runs, its deepest chain is already close to that:

| Frame (debug build, `arthur-actions-test` set) | Bytes |
|---|---|
| `desktop_session::run` | 23 000 |
| `Scene::new` | 11 720 (at startup only) |
| `Scene::pointer_tick` | 10 024 |
| `arthur_session_turns` | 8 360 |
| `lock::service` → paint → font parse (`ttf_parser::Face::parse_tables` and below) | the rest |

#138 round 6 hit it. A 1.1 KiB growth of `arthur_session_turns` overflowed into the guard page during the lock
screen's font parse (a ring-3 #PF at `0x7ffffffeefc8`). There was no warning before the fault, and the debug build
fails before the release build does.

## 1. Measure first: a headroom witness

- At startup, neo-init's WM fills its unused stack below the current `rsp` with a pattern, down to the guard page.
- At the boot test's end (`LOCK boot test done`, and the other desktop tests' end lines), it scans up from the bottom
  for the first byte the pattern no longer holds and logs `WM stack high_water=<bytes> of=<size>`.
- xtask's desktop scenarios assert `size - high_water >= HEADROOM` (16 KiB to start). A change that eats the margin
  fails the gate on the scenario that reached the depth, with the number, instead of crashing later in another one.
- The witness is test-only (`wm-stack-witness`, on in the boot-test feature sets). Image A doesn't carry it.

## 2. Then the fix: the WM on its own, larger stack

`desktop_session::run` runs on a thread of neo-init's own, with a 256 KiB stack and a guard page
(`libneo::nthread::spawn`, `SYS_THREAD_CREATE`). The main thread joins it and returns its code. That gives:

- no kernel change, and every other process keeps 64 KiB;
- the guard page keeps an overflow contained to neo-init, as now;
- a kill-switch: feature `wm-stack-thread` (image A on). Off, the WM runs on the main thread exactly as today.

**To check before building:** anything in the WM that assumes it runs on the main thread. The candidates are
`sys_exit` from the lock test's end, which must end the process, not just the thread, and focus or input calls that
the kernel ties to a thread.

**Alternatives considered:**
- Raising `USER_STACK_SIZE` for every process: four times the stack frames for every process, for one process's need.
- A per-process size from the ELF's `PT_GNU_STACK` (`-z stack-size=`): a kernel and loader change, and a new ABI.
  Worth it later if more processes need it; not for one.
- Shrinking frames only (moving `run`'s and `pointer_tick`'s big locals to the heap): worth doing anyway, but it
  doesn't stop the next growth. The witness does.

## 3. Order of work

1. The witness, and the headroom it measures today, recorded in the PR.
2. The thread, behind its feature; the witness then shows the new margin.
3. Opportunistic: move `run`'s largest locals to the heap.

No SMP or concurrency-core change: one more thread in neo-init, which the main thread only joins.
