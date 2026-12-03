<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 426: Janus, a narrow re-check of #116 (C3c-2b)

**MODEL** GPT-6.1-Sol, **EFFORT** medium. Why: it re-checks the reviewer's own items 3, 4 and 8 from relay 425.

- **Head:** `97f5d014` on `claude/ot61-c3c2b-oom-crash` (was `489d3ff4`; mapping `3ba9b449` → `d614f1d4`,
  `489d3ff4` → `7b420851`). Full-tier run: 47045496897. Your RETURN: `Plans/RETURN-2026-12-03-pr116-aag-janus.md` on
  `main`. Seat D's account of the fix: PR #116's comment 7369174216.

Pass or fail with the enforcing `file:line`, and a concrete interleaving or input for any fail:
1. [ ] **F1, a remote thread at death.** The death scenarios' test-only placement puts each new thread on an AP other
   than its creator's, and logs it; a ring-3 spinner with no syscalls is running remotely at death; the kernel requires
   at least one kick IPI and three remote placements. Removing `kick_cpus_running` makes a scenario fail (the spinner
   never ends). The placement code is behind the test features only, and default kernels are unchanged.
2. [ ] **F2, the group-exit hook.** `mozjs_smoke_exit` calls `SYS_EXIT(7)` with the pool and the spinner alive and
   requires exit 7 exactly; removing the hook at `syscall.rs:1667` makes it fail.
3. [ ] **OOM provenance.** The OOM leg passes only if the kernel counted at least one refused charge, and check 30
   needs `JS_IsThrowingOutOfMemory` after the failed eval. Your synthetic #UD-before-allocation trace now fails.
4. [ ] **THINK §5:** CP-85 is narrowed to the exit leg; the CP-90 and kernel cross-CPU rows say only what is shown;
   CP-30, CP-70 and CP-86 have rows with correct, bounded verdicts.
5. [ ] **Nothing weakened**, and the test-only kernel code can't run in a product or default kernel.

**RETURN:** `Plans/RETURN-2026-12-03-pr116-recheck-janus.md` on `codex/pr116-recheck-janus`. Commit it and push it.
