<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 449: Dexter, #134 (OT-127 I5a), the review of the latency baseline (2026-12-04)

**MODEL** DeepSeek. This is a light review: a measurement feature, host KATs and one scenario.

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail.

- **Head:** `662ccfdb` on `claude/ot127-i5a-latency`. Full tier green on all 4 shards: run 47280795569.
- **What it does:** the window manager stamps a Home keystroke when it receives it, and measures to the moment the
  present's fence completes. It logs p50 and p99. The scenario's budget is p99 ≤ 1 s, a guard against a tenfold
  regression, not a frame-time target. Measured under TCG on the runner: p50 134 ms, p99 136 ms over 13 keys.
- **Context:** `docs/THINK-2026-12-04-interface-gap-and-ladder.md`, rung I5.

**Items:**
- [ ] **The measurement is honest.**
  - Both stamps come from one monotonic clock.
  - The start is the WM's receipt of that key; the end is the completion of the present that drew that key's
    change, not an earlier or unrelated present. Say how the code pairs a key with its present.
  - A key whose frame is skipped or merged with another can't produce a falsely short sample.
- [ ] **The statistics** (`userland/neo-atrium/src/latency.rs`): p50 and p99 are computed correctly for small sample
  counts (13 samples: say which sample p99 is), with no overflow, and the host KATs cover empty, one-sample and
  unsorted input.
- [ ] **The scenario can fail.** With the feature on, a run with p99 over the budget fails, and a run with too few
  samples fails rather than passing on no data. Give the failing input for each.
- [ ] **Kill-switch.** With the feature off, the WM's code path is unchanged: no stamps and no logging. Give the
  `file:line` of each gate. The kernel changes are only the Cargo feature and the harness lines for the scenario.
- [ ] **xtask.** The scenario is registered, needs its PASS line and its measured line, and changes no other
  scenario's verdict.
- [ ] **Nothing weakened**, and the PR body's numbers match what the code prints.

**RETURN:** `Plans/RETURN-2026-12-04-pr134-i5a-review-dexter.md` on `codex/pr134-i5a-review-dexter`
(`git fetch origin && git checkout -B codex/pr134-i5a-review-dexter origin/main`).
