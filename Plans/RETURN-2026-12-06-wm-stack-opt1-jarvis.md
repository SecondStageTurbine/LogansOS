<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 679 — WM stack opt-level 1 review

Review target: `claude/neo-init-dev-opt1`, `c5026f0d5..bb98866c6` (2 commits).

## Findings

1. **PASS — watermark is bounded and the scan measures the deepest overwrite.** `userland/neo-init/src/stack_watermark.rs:15-19, 26-34` uses the kernel's fixed stack top and 64 KiB size, starts at the bottom of the mapped stack window, and ends at the captured `_start` SP less 1 KiB. The volatile fill therefore stays within this thread's stack mapping, below the live stack with the stated slack, and does not reach the guard page or adjacent memory. `stack_watermark.rs:37-45` scans upward from the bottom to the first word no longer matching the marker; that is the lowest overwritten address and `STACK_TOP - at` reports its depth from the stack top. The 1 KiB slack is the safety assumption for `_start`'s live frame.

2. **PASS — threshold and checkpoint are meaningful for this scenario.** `tools/xtask/src/login_scenarios.rs:2172-2176, 2178-2202` permits at most 48 KiB of the 64 KiB stack, leaving 16 KiB before the guard, and fails on a missing or over-limit measurement. `userland/neo-init/src/desktop_session/lock.rs:593-599` emits the value at the terminal-lock boot test's completion marker; `login_scenarios.rs:2166-2168` applies the check only to `login_terminal_lock`. The supplied falsification measurements distinguish the failing unoptimized build (62,784 bytes) from opt-level 1 (33,696 bytes).

3. **PASS — profile change is scoped to neo-init's dev profile.** `Cargo.toml:246-247` adds only `[profile.dev.package.neo-init] opt-level = 1`; it does not alter other package overrides, the kernel stack size, or release settings.

4. **PASS — no unrelated changes in the reviewed range.** The diff changes only the dev profile, neo-init's test feature/startup/logging and watermark module, and xtask's feature wiring and scenario assertion. The watermark feature is enabled by the `lock-terminal-test` xtask mapping (`tools/xtask/src/main.rs:9991-9994`).

No tests were run as part of this light review.

## Dispatch note

The fetched `origin/main:Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md` contains Relay 570's Arthur-store task and names a different branch and RETURN path. This review follows the explicit Relay 679 WM scope and destination supplied with the request.
