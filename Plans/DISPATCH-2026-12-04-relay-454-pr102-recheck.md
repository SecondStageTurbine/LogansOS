<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 454: Janus, #102 (OT-tick-1), a narrow re-check of your relay-442 finding (2026-12-04)

**MODEL** GPT-6.1-Sol, **EFFORT** medium.
Why: it re-checks your own finding, on a small fix range in scheduler code.

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail.

- **Head:** `6054c744` on `claude/tick-preempt-ring3`, a fast-forward on `f2858a13`. **Fix range:**
  `f2858a13..6054c744`. Full tier green on all 4 shards: run 47292507074.
- **Your last RETURN:** `Plans/RETURN-2026-12-04-pr102-review-janus.md`.
- **The PM's ruling:** running from the tick is accepted for this test-only diagnostic, on one condition: under each
  scheduler try-lock the code only copies into a fixed-size stack value, and nothing prints, formats or allocates
  while any scheduler lock is held. The PM had confirmed your finding and added that the old code printed over
  serial while holding another CPU's scheduler lock.

**Items:**
- [ ] **Copy, release, then print** (`kernel/src/sched/scheduler.rs`, `tick_diag_dump` and `TickDiagSnap`): inside
  the lock's scope there is no call that prints, formats, allocates or can block. The guard is dropped before the
  first print. Give the lines where the lock is taken and where it's released.
- [ ] **Bounded:** at most 16 rows are copied per CPU, and rows beyond that are counted and shown as `omitted=N`. The
  copy is O(ready capacity + parked slots) with no unbounded loop.
- [ ] **Never waits:** a busy lock still reports `locked` and is not retried.
- [ ] **The snapshot is self-consistent:** nothing printed is read after the lock was released. Every value printed
  comes from the copy.
- [ ] **Still test-only:** every addition is behind `neo-test-tick-diag`; with the feature off, the scheduler is
  unchanged.
- [ ] **The pitfall row:** the PR cites CP-115 (a try-lock from an ISR on another CPU's lock: bounded hold, never
  wait). Its text is in the PR's last comment; the PM adds it to `docs/concurrency-pitfalls.md` after #110 lands,
  because #110 and #115 add rows at the same place. Say whether the row's wording matches what the code does.

**RETURN:** `Plans/RETURN-2026-12-04-pr102-recheck-janus.md` on `codex/pr102-recheck-janus`
(`git fetch origin && git checkout -B codex/pr102-recheck-janus origin/main`).
