<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 417: Janus, the cross-family review of C3c-2a (#113, SpiderMonkey's helper threads)

**MODEL** GPT-6.1-Sol, **EFFORT** high.
Why: SpiderMonkey's helper pool runs on neo-crt's pthreads and condvar, and its threads exit and join under
`JS_ShutDown`. That is cross-thread code, and CLAUDE.md requires a different-family lens on it before merge. The
author and the earlier panel are Claude-family.

This relay also covers **relay 409**, the design read of the C3c-2 THINK that never ran (the seat name was
capitalised, so the relay box never found its folder).

- **Head:** `f14abc97` on `claude/ot61-c3c2a-helper-threads`, rebased onto `main` `3dcce847`. Full gate green:
  run 46933095400, all four shards.
- **Design:** `docs/THINK-2026-11-12-ot61-c3c2-helper-threads.md`, especially §3–§5 and §8. The PR body lists what
  changed against the THINK (§4.1's control is now check 26, with parallel marking disabled; §4.2's check 24 compares
  heap bytes).
- **Code to read:**
  - `third_party/ot61-mozjs/`: patches 0003 and 0006, and `generated/patched/.../Runtime.cpp`;
  - `userland/neo-crt/`: pthreads, `seqcond`, TLS keys, and the new `src/thread_record.rs`;
  - `userland/mozjs-smoke/src/smoke.rs` (checks 20–27), and the `mozjs` bindings' `JSEngine::drop`.

Answer each item pass or fail, with the enforcing `file:line` (or upstream file and line). For any fail, give a
concrete interleaving or input.

1. **The CP table (THINK §5):** for each of CP-14, 58, 84, 85, 106, 107 and 111, the named guard exists in our code,
   and the named check catches the failure. Name any CP class in `docs/concurrency-pitfalls.md` the table leaves out
   that this code can hit.
2. **The pool on neo-crt's condvar:** a wait whose deadline passes is counted as a timeout, never as a wake (CP-58).
   A signal sent before the waiter blocks isn't lost.
3. **Checks 21 and 26:**
   - "Helpers woken ≥ 1" proves a task ran off the main thread. Look for wakes made for other reasons: spurious wakes,
     the notify-all at startup, lock hand-off.
   - Check 26's configuration (parallel marking disabled, compaction off, a small allocation) really gives 0 wakes.
4. **Exit and join under `JS_ShutDown` (check 22):** every helper exits and is joined, and `thread_record`'s counts
   can't show "all joined" while a helper is still running.
5. **CP-111:** `JSEngine::drop` calls `JS_ShutDown` while it holds `ENGINE_STATE`. No path a helper thread runs can
   take `ENGINE_STATE`, or any other lock the dropping thread holds.
6. **The kill-switch:** `mozjs-smoke-single` calls `neo_js_disable_extra_threads` before the engine starts, makes no
   thread, and gives C3c-1's results.
7. **§8, the falsification tests:** each one is observable with the checks as written.
8. **Was anything weakened?** (CLAUDE.md, 2026-12-02): does this PR weaken any test, budget, timeout or guard,
   including any C3c-1 check? Weakening the PR body states and explains is a pass; silent weakening is a fail.
9. **The prior-art section** the build needed (the THINK's CP table and trap bank) is present, and its claims hold.

**RETURN:** `Plans/RETURN-2026-12-02-pr113-aag-janus.md` on `codex/pr113-aag-janus`. Commit it and push it.
