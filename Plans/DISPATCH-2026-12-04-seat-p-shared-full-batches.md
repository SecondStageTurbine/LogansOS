<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH: Seat P — let non-SMP `full-alone` PRs share a batch (OT-58) (2026-12-04)

**J.c. (2026-12-04):** yes to sharing landing runs. Up to four PRs share one full-tier batch when none touches the
SMP/concurrency core. SMP-core PRs stay alone.

**Why:** every `full-alone` PR needs a batch-of-one run on the assembled tree before it lands, about two hours of
machine time each, one after another, because each landing moves the base. About a dozen are queued. The batch run
already tests the composed tree on all 4 shards, and the bisect legs find the owner of a red, so sharing loses no
evidence for PRs whose risk is not cross-CPU.

**Branch:** `claude/ot58-shared-full-batches`, from `origin/main`.

## Read first (`git fetch origin && git show origin/main:<path>`)
- `CLAUDE.md`: the OT-58 section ("Full tier: one run over a batch", "AAG", "QEMU stagger"), and the escaped-defect
  contract.
- `docs/THINK-2026-11-01-ot58-tiered-gate.md`: §"full-alone" classes, the batch rules and the bisect legs.
- `tools/xtask/src/main.rs`: `gate-plan` and its path classes and tests.
- `scripts/batch-plan.sh`, `scripts/batch-assemble.sh`, and the plan and batch-report jobs in
  `.github/workflows/ci.yml`.

## Build
1. **`gate-plan` reports why a PR is `full-alone`, in a form the batch plan can use.** Add a third tier value,
   `full-shared`, for a PR that needs the full tier but touches nothing in the SMP/concurrency-core class. Keep
   `full-alone` for anything that touches that class, and for every failure (no diff, no merge base, a parse
   failure). The classification fails safe: a path the code can't classify is `full-alone`.
   - Decide, and state in the PR, whether a change to the workflows, to `scripts/` or to `gate-plan` itself is
     `full-shared` or stays `full-alone`. The PM's view: a change to the gate's own machinery stays `full-alone`,
     because a shared batch would be testing the members with a changed gate.
2. **A PR's own run is unchanged:** `full-shared` runs the 4 shards on the PR, exactly as `full-alone` does today.
3. **`batch-plan.sh`:** a batch may hold up to four members in any mix of `quick` and `full-shared`. A
   `full-alone` member is still only a batch of one. Each member's evidence rule is unchanged (4 green shards on
   its exact head for `full-shared`).
4. **Bisect legs** work for a mixed batch as they do today. Check the prefix logic and the report with a
   `full-shared` member in each position.
5. **`CLAUDE.md` and the THINK:** replace the "approved, not yet built" note with the rule as built. Keep the AAG
   rule: one AAG over the composed diff when two or more members touch the kernel.

## What it must not do
- It must not move any SMP-core path out of `full-alone`. List the SMP-core class's paths in the PR body and show
  the list is the same before and after.
- It must not change what a full tier runs, or weaken any check. No scenario moves tier.

## Gate
- Host tests for `gate-plan`: for each path class, a fixture diff and its tier; a mixed diff (one SMP path among
  shared ones) is `full-alone`; an unclassifiable path is `full-alone`.
- A dry run of `batch-plan.sh` logic over fixtures: two `full-shared` members pass the plan; a `full-alone` member
  with another fails it; five members fail it.
- This PR changes the gate's machinery, so it is `full-alone` itself: the full tier on its own PR run.
- `scripts/worker-close-gate.sh`.

## Review
Report the head and the run URL. The PM routes one cross-family code review; the reviewer checks that the SMP-core
class didn't shrink.

**Kill-switch:** not a policy or substrate build. The fallback is a batch of one, which keeps working.
**Disk reclaim:** you work in a cloud session, so there's nothing to reclaim on J.c.'s disk.
