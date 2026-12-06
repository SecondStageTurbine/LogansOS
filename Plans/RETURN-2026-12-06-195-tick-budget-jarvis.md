<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: #195 tick preemption budget — Jarvis

Review target: `claude/tick-preempt-budget`, `fd939edec..e6cf7c86a` (2 commits).

Result: PASS.

1. Arithmetic: PASS. `kernel/src/arch/x86_64/syscall.rs:8595-8611` defines `CLOCK_MONOTONIC` as the 100 Hz `TICKS` counter multiplied by 10,000,000 ns, and `kernel/src/arch/x86_64/timer.rs:46-47` defines that counter as 100 Hz. The documented two other slices plus one read-quantization tick therefore give 30 ms steady state; one additional tick of slack gives the 40 ms `MAX_GAP_NS` at `userland/neo-init/src/main.rs:2696-2710`. The worker compares against that limit at `userland/neo-init/src/main.rs:2764`.

2. Starved rotation: PASS. The changed documentation at `userland/neo-init/src/main.rs:2705-2709` states that a fourth runnable thread produces a 50 ms read and still fails the 40 ms limit. The PR evidence reports the four-spinner negative control failed 5/5 at 50 ms. The normal test still creates exactly two spinner workers and one compute worker at `userland/neo-init/src/main.rs:2737-2746`, so the negative control remains a meaningful starvation check rather than changing the scenario to accommodate it.

3. Weakened reason: PASS. The change explicitly records that 30 ms sat on the steady-state boundary and that a late tick caused 40 ms false failures, while retaining the residual that a two-tick host stall can exceed the limit (`userland/neo-init/src/main.rs:2705-2710`). This matches the supplied evidence: blocking `kmain` and removing `TICKDIAG` did not change the result, while a fine TSC clock stayed over 30 ms 20/20 under load. The supplied results also show idle 3/3 at 30 ms and loaded 19/20 with retries.

4. Scope: PASS. The two commits change only `userland/neo-init/src/main.rs`, `kernel/src/test_harness.rs`, and `tools/xtask/src/main.rs`; they change the single `MAX_GAP_NS` budget, add `limit_us` to `TICKPRE`, and synchronize the kernel pass string/comments at `kernel/src/test_harness.rs:4146-4154` and `tools/xtask/src/main.rs:3846-3853`. No other test or budget is changed.

No findings.
