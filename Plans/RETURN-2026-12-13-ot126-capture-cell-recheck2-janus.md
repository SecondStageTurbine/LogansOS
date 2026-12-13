<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 901 — OT-126 capture cell narrow re-check

Reviewed `claude/ot126-cell-r3b` at `00f57e2a64b52421e91c749a15d704b6d85c1a67`, exactly the one-commit range `09305306f..00f57e2a6`. I read the current PR #231 body at that head. The RETURN branch starts from `origin/main`; only this RETURN file is changed here.

4. **CLOSED — capture controls are isolated.** The predicates require the intended injected outcome and the other checks: ledger (the lost-period control requires exactly 480 missing frames), no leftover open/running/indicator state and zeroed ring/no quarantined pages, canary, ordering, exact capture restart/overrun counts, and untouched playback (`kernel/src/test_harness.rs:5216-5226,5240-5298`). In particular, capture-lap requires 1 restart/1 overrun; lose requires 0/0; phantom requires 0 restarts/1 overrun; overbound requires 5 restarts/6 overruns; canary and ordering require 0/0.

   **Sequence A:** enable the canary fault and inject one capture lap loss. The canary control sees the intended canary residue, but also `cap_restarts=1` and `cap.overruns=1`; its zero-restart/zero-overrun requirements fail, so the control verdict is FAIL (`kernel/src/test_harness.rs:5281-5289`).

   **Sequence B:** enable the phantom-overrun fault and also leave the canary in a staged period. The leg returns 42 for the phantom count, but `canary_ok` is false; the phantom control's required clean canary check fails, so the control verdict is FAIL (`kernel/src/test_harness.rs:5261-5269`). These are source-derived combinations, not QEMU runs.

2. **CLOSED — cleanup takes precedence over the leg verdict.** `leg` checks capture STOP and close and playback STOP/close before returning `r`; if any cleanup operation fails it returns 34, so intended leg results 42/43 cannot hide cleanup failures (`userland/neo-init/src/main.rs:12606-12617`).

3. **CLOSED — `laps1` is exact.** It requires exit 23, one stream, one teardown, one restart, one lost lap, and one refused START (`kernel/src/test_harness.rs:4967-4976`). The adjacent `accounted` predicate also requires no open stream, no readback mismatch, and no quarantined pages (`kernel/src/test_harness.rs:4953-4957`).

5. **CLOSED — comment and PR-body correction match the code.** The module comment names `hda-mic-strip` (`kernel/src/drivers/audio/indicator.rs:14-20`). The thread calls `indicator::sync()` outside the driver lock (`kernel/src/drivers/audio/hda.rs:1345-1354`); `sync` uses the framebuffer `mic_sync` path, whose callback reads the atomic indicator state (`kernel/src/drivers/audio/indicator.rs:127-132,68-72`). The PR body says the thread takes only the framebuffer lock, not the lamp or driver lock, consistent with that path.

6. **CLOSED — scope and prior closures hold.** The reviewed commit changes only `kernel/src/drivers/audio/indicator.rs`, `kernel/src/test_harness.rs`, and `userland/neo-init/src/main.rs`. It tightens the controls/cleanup and updates comments; it does not alter the previously reviewed START lap-clock or indicator-thread implementation. The PR body retains the strict zero-loss QEMU condition and the per-leg counter/bound checks, and discloses the lock-span and codec-identity observations. No unrelated change found. I did not run a build, QEMU, or tests; the reported results in the PR body remain the seat's results.

Cleanup: no throwaway checkout/worktree or build output was created, so nothing was removed.
