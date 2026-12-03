<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 421: a review bundle for Janus (2026-12-03): #113's re-check, then #124

**MODEL** GPT-6.1-Sol, **EFFORT** high. Why: a review bundle runs on one model (CLAUDE.md, 2026-10-27), and its
first item re-checks condvar code on the cross-thread path.

Answer each item pass or fail with the enforcing `file:line`, and a concrete interleaving or input for any fail.

## Part 1: #113 (C3c-2a), a narrow re-check of your relay 417 findings

- **Head:** `3405fcaf` on `claude/ot61-c3c2a-helper-threads` (was `f14abc97`; rebased on `main` `bde74478`). The fix
  is commit `d4f48b01`. Full-tier run: 47023556223. Your RETURN: `Plans/RETURN-2026-12-02-pr113-aag-janus.md` on `main`.
- Seat D's mapping: `f14abc97` → `392890b6`, plus `d4f48b01` (the fix) and `3405fcaf` (rustfmt).

1. [ ] **CP-58.** `SeqCond::wait` now returns `Woken`, `TimedOut` or `SignalledAfterTimeout`, from the native wait's own
   timeout result, not a clock read. Your item-2 interleaving now counts as `late`, never as a wake, and the notify
   still reaches the caller. The seam test `a_signal_after_the_timeout_is_late_not_a_wake` runs the real `SeqCond`
   into the real `ThreadRecord` and fails on the old code.
2. [ ] The new race policy is stated and sound: a timely signal whose waiter ran late is a wake, and no case counts
   twice or not at all.
3. [ ] The THINK says the pool's idle wait is untimed (`InternalThreadPool.cpp:316`).
4. [ ] CP-85 is recorded as C3c-2b's evidence, pending, in the THINK §5 and the PR body, and isn't credited to #113.
5. [ ] §5 has rows for CP-3x, 13, 83, 90 and 112 with correct verdicts, and calls `settled()` a quiet-period
   heuristic, not a barrier.
6. [ ] The PR body's check-20 row states the real predicate, with its reason and a `Weakened:` line.
7. [ ] The fix weakened nothing else: the full diff since `f14abc97` changes no other check, timeout or guard.

## Part 2: #124, gate-plan reads a diff with non-UTF-8 files

- **Head:** `9923e47a` on `claude/gate-plan-non-utf8`, from `main`. One file, `tools/xtask/src/main.rs` (+106/−5).
  Host-only. Before this, any PR with a non-UTF-8 vendored file made `gate-plan` fall back to the full-alone plan.

1. [ ] `git_diff_files` reads the diff as bytes and decodes it lossily, and the paths it returns are still exact
   (git quotes non-ASCII paths; check a path with a space and one with non-ASCII bytes).
2. [ ] A lossy decode can't make the plan skip a scenario it should run: the only text it changes is file content,
   never a `diff --git` line or a path.
3. [ ] Both new host tests fail with the strict decode put back.
4. [ ] Was anything weakened? Any test, budget, timeout or guard loosened, stated or not.

**RETURN:** `Plans/RETURN-2026-12-03-review-bundle-janus.md` on `codex/review-bundle-2026-12-03-janus`. Commit it and
push it.
