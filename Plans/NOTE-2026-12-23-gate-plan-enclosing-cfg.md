<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: the quick tier should run the scenarios a changed `#[cfg]` item feeds

Seat P, 2026-12-23. A proposal, accepted in principle by the PM; **nothing is built**. For a later window.

## The gap

`cargo xtask gate-plan` and `cargo neo-test --tier quick` pick a PR's "changed scenarios" from the diff's **added
lines**: a scenario runs if an added line holds its name in quotes, its kernel feature, or its user feature
(`quick_tier_scenarios` and `line_names_scenario` in `tools/xtask/src/main.rs`).

PR #253 changed the `mem_quota` scenario's legs in `userland/neo-init/src/main.rs`. Both hunks sit inside

```rust
#[cfg(feature = "mem-quota-test")]
mod mem_quota_tests {
```

but no added line names `mem-quota-test`, so the quick tier ran the smoke list without `mem_quota`. The PR's own
quick run could not have caught a break in the scenario it was changing.

The same holds for any file that carries many scenarios' legs behind `#[cfg(feature = ..)]`: neo-init, neo-worker,
neo-shell, and the kernel's non-harness test code.

## Proposal

For each changed hunk in a `.rs` file, also take **the `#[cfg]` features of the items that enclose it**, and treat
each as if an added line had named it.

1. From the diff, take each hunk's line range in the **new** file (for a pure deletion, the line it was removed at).
2. Read the new file and find the items enclosing those lines: `fn`, `mod`, `impl`, `trait`, `const`/`static`
   with a block, a `match` arm or statement with its own attribute, and an `if cfg!(..) { .. }` block.
3. Collect the feature names in their `#[cfg(..)]` and `cfg!(..)` predicates, at every nesting level. Every name is
   collected, under `any`, `all` or `not` alike: a change inside `not(feature = "x")` code can change scenario `x`'s
   build too.
4. Pass those names to the existing matching (`line_names_scenario`: a scenario's `feature` or `user_feature`), and
   then to the existing cost rule (`changed_scenario_quick_ok`): within the budget it joins the quick tier,
   otherwise it is listed as left to the full tier, as today.

The reader exists already in the syscall-closure check (`tools/xtask/src/syscall_closure.rs`: the lexer, `attr_at`,
item extents, `eval_pred`), which arrives with the closure PR. This change should follow that PR and reuse it.

## What it does and does not do

- **It only adds scenarios to a quick run.** It never removes one, and it never changes a PR's tier
  (`quick` / `full-shared` / `full-alone`).
- **It does not cover a change to shared code with no `#[cfg]` around it** (a helper every leg calls). Mapping that
  needs reachability per scenario build; the closure check has it, but a helper in neo-init reaches most scenarios,
  so the answer is usually "all of them", which is the full tier's job. Not proposed here.
- **It does not cover a feature that is only switched on by another feature** unless the scenario names the outer
  one. If that turns out to matter, the closure check's feature resolution can be applied in a second step.
- **Cost.** A hunk inside a widely used feature can add many scenarios. The existing 12-minute budget check on the
  smoke job is the guard; the build should also cap how many scenarios this rule adds (a named constant, with the
  overflow listed as left to the full tier) so one PR cannot push the quick tier past its budget.

## How it would be built and gated

- **Kill-switch:** a constant beside `SCENARIO_ONLY_EXCEPTION` (`ENCLOSING_CFG_SCENARIOS`). Off, the plan's output
  is byte-for-byte today's; a test asserts that on fixture diffs.
- **Known answer:** #253's diff (base `af197a3bd`, head `2161f1950`) as a fixture: today the changed set is empty,
  with the rule it is `mem_quota`. A second fixture for a hunk inside an `if cfg!(feature = ..)` block, one for a
  nested `mod` inside a cfg'd `mod`, and one for a hunk in code with no `#[cfg]` (nothing added).
- **Tier:** the change is in `tools/xtask/`, so its PR is `full-alone`.
- **Weakening:** none expected; it adds runs.

## Open question for the PM

Whether a scenario added by this rule that is over the quick budget should make the PR's quick run **say so
loudly** (a job-summary line: "this PR changes `<scenario>`, which only the full tier runs"). Today it is one line
in the plan output. I recommend the summary line: it is the case where a seat most needs to know its PR run did not
test what it changed.
