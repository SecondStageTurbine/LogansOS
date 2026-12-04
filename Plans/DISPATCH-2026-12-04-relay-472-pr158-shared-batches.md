<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 472: Janus, #158 (OT-58), full-tier PRs outside the SMP core share a batch (2026-12-04)

**MODEL** GPT-6-Luna, **EFFORT** high.
Why: contained tooling code (the gate's plan logic, one shell script, the workflow), with no kernel change. It
decides what evidence a PR needs before it lands, so read it as carefully as code that ships.

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail.

- **Head:** `ea0f2376` on `claude/ot58-shared-full-batches`. Full tier green on all 4 shards: run 47374832710.
- **Build dispatch:** `Plans/DISPATCH-2026-12-04-seat-p-shared-full-batches.md` on `main`. J.c. approved the change:
  up to four PRs may share one full-tier batch when none touches the SMP/concurrency core.

**Items:**
- [ ] **The SMP-core class did not shrink.** Compare the class's path list before and after (the PR body has both).
  The test `the_smp_core_class_did_not_shrink` pins it against a list that is not derived from the code under
  test. Name any path that left the class.
- [ ] **`full-shared` is only for a diff with no SMP-core path.** A diff with one SMP-core path among others is
  `full-alone`. So is a path the code can't classify, a missing merge base, an unreadable diff and any other
  failure. Give the fixture for each.
- [ ] **The gate's own machinery stays `full-alone`:** the workflows, `scripts/`, and `gate-plan` itself. The PR
  body says the kernel test harness and `tools/xtask/` outside `gate_plan.rs` are `full-shared`: say whether that
  is safe, with a concrete change to the harness that a shared batch would test wrongly, if there is one.
- [ ] **`batch-plan.sh`:** a batch holds up to four members in any mix of `quick` and `full-shared`; a
  `full-alone` member is only a batch of one; five members fail. Each member's evidence is unchanged: a
  `full-shared` member needs 4 green shards on its exact head.
- [ ] **A PR's own run is unchanged:** `full-shared` runs the 4 shards on the PR, as `full-alone` does.
- [ ] **Bisect legs** work with a `full-shared` member in each position, and a bisect leg is still never merge
  evidence.
- [ ] **The tests moved, not weakened:** the tests that left `main.rs` are in `gate_plan.rs` unchanged. Diff them.
- [ ] **`CLAUDE.md` and the THINK** state the rule as built, and keep the AAG rule for a composed diff.
- [ ] **Nothing weakened:** no check, scenario or tier assignment is relaxed for any existing path class.

**RETURN:** `Plans/RETURN-2026-12-04-pr158-shared-batches-review-janus.md` on
`codex/pr158-shared-batches-review-janus`
(`git fetch origin && git checkout -B codex/pr158-shared-batches-review-janus origin/main`).
