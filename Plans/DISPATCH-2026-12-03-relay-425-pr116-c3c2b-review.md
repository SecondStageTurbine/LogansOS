<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 425: Janus, the cross-family review of C3c-2b (#116, OOM and crash with helper threads alive)

**MODEL** GPT-6.1-Sol, **EFFORT** high. Why: it tests what the kernel does when a process dies with SpiderMonkey's
helper threads still running (forced termination across threads), so CLAUDE.md requires a different-family lens.
You reviewed C3c-2a (#113, landed `4acfca08`), so this is the second half of the same design.

- **Head:** `489d3ff4` on `claude/ot61-c3c2b-oom-crash`, rebased onto `main` with `--onto` (`54b26c22` →
  `3ba9b449`, plus `489d3ff4`, which carries your relay-417 findings forward). Full-tier run: 47038334541.
- **Design:** `docs/THINK-2026-11-12-ot61-c3c2-helper-threads.md`, §4.3 (the OOM and crash variants), §5 (CP-85 is now
  this PR's evidence) and §8. Your earlier RETURNs: `Plans/RETURN-2026-12-02-pr113-aag-janus.md` and
  `Plans/RETURN-2026-12-03-review-bundle-janus.md` (Part 1) on `main`.
- **Diff:** 8 files, +286/−13: `kernel/src/test_harness.rs`, `kernel/Cargo.toml`, `tools/xtask/src/main.rs`, the
  two new binaries `userland/mozjs-smoke/src/bin/mozjs-smoke-{oom,crash}.rs`, `smoke.rs`, and the THINK.

Answer each item pass or fail with the enforcing `file:line`, and a concrete interleaving or input for any fail.

1. [ ] **The helpers are really alive when the process dies.** In both `mozjs-smoke-oom` and `mozjs-smoke-crash`,
   the death happens after the pool has started and before `JS_ShutDown`, and something proves a helper thread
   exists at that moment (not just that one was created earlier).
2. [ ] **CP-85, the kernel side.** When the process dies with live threads, the kernel retires every thread, including
   ones running on other CPUs or blocked in a condvar wait: name the path (exit-group, the retire-all, any IPI or
   wake it needs) and whether a helper blocked in an untimed `pthread_cond_wait` can delay or escape it.
3. [ ] **The checks are real discriminators.** `any_user_process()` false, every frame back, and a second process
   that exits 0: show each would fail if the retire-all skipped a thread on another CPU. Your relay-417 coverage
   counterexample (remove the group-exit hook) must now fail one of these scenarios.
4. [ ] **The OOM is a real OOM.** It comes from SpiderMonkey hitting the process's memory limit, not from a
   deliberate `abort` dressed as one, and the crash is a real fault; say what each one actually triggers.
5. [ ] **CP-58 carried forward:** check 28 counts `late` separately and "woken" means signalled wakes only, as fixed
   in `d4f48b01`.
6. [ ] **The kill-switch:** the two new scenarios are behind their own features and change nothing in the default
   image or in C3c-1 and C3c-2a's scenarios.
7. [ ] **Was anything weakened?** (CLAUDE.md, 2026-12-02): any test, budget, timeout or guard loosened, stated or
   not, including the 13 deleted lines.
8. [ ] **The CP table and prior art:** THINK §5's rows that this PR claims hold, and nothing in
   `docs/concurrency-pitfalls.md` that this code can hit is missing.

**RETURN:** `Plans/RETURN-2026-12-03-pr116-aag-janus.md` on `codex/pr116-aag-janus`. Commit it and push it.
