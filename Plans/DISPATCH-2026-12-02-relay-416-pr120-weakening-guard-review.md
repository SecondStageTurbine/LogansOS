<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 416: Chad, a code review of the test-weakening guard (#120, step S16)

**MODEL** GPT-6-Luna, **EFFORT** high.
Why: it's contained code, one Python script and one small workflow, with no kernel change, no SMP core and no new
syscall.

- **Head:** `17285f37` on `claude/s16-test-weakening-guard`, on `main` `66ddadb5`.
- **The PR body** states what the guard flags, what is only a notice, and how it scored against the last 15 landings.
  The plan step is S16 of `Plans/PLAN-2026-12-02-robustness-survey.md`.

Answer each item pass or fail with the enforcing `file:line`. Give a concrete input (a diff and a PR body) for any
fail.

1. **Diff parsing** (`scripts/check-test-weakening.py`, `parse_diff`):
   - [ ] File paths are read only from the header, so a removed line that starts with `--` or an added line that starts
     with `++` is never taken for a file name.
   - [ ] A deleted file (`+++ /dev/null`) and a new file (`--- /dev/null`) are both attributed to the right path.
   - [ ] A binary or non-UTF-8 diff doesn't crash the script.
2. **What is flagged** (`findings`):
   - [ ] Each kind in `ADDED` fires only in the languages listed for it, and never on a comment line.
   - [ ] `asserts-removed` and `tests-removed` count per file, so moving an assert within a file is clean.
   - [ ] `limit-raised` fires only when the same line comes back with a bigger number, and never when it is lowered.
   - [ ] Name one realistic weakening the script misses (for example a test renamed so it no longer runs, or an assert
     changed to something always true). A miss is a note, not a fail, unless the PR body claims to catch it.
3. **The body check** (`named_in_body`, `unexplained`):
   - [ ] A file named only outside the `Weakened:` section doesn't pass.
   - [ ] The section ends at the next heading, in both `## Weakened:` and `**Weakened:**` forms.
   - [ ] Notice kinds never fail the check, and every other kind does unless its file is named.
4. **The workflow** (`.github/workflows/test-weakening.yml`):
   - [ ] It's blocking (no `continue-on-error`) and runs the self-test before the check.
   - [ ] The PR body reaches the script through an environment variable, never interpolated into the shell script,
     so a body containing `$(...)` or quotes can't run anything.
   - [ ] `fetch-depth: 0` is enough for `BASE...HEAD` to resolve, and an `edited` event re-runs it.
5. **The self-test** (`self_test`): every pattern has a case that fires, and every pass case is clean.
6. **Was anything weakened?** (CLAUDE.md, 2026-12-02): does this PR weaken any test, budget, timeout or guard? Its
   only skips are its own two files (`SKIP_FILES`); check that this can't hide weakening anywhere else.
7. **The prior-art section** the build needed is present in the PR body, or the PR says why none applies.

**RETURN:** `Plans/RETURN-2026-12-02-pr120-review-chad.md` on `codex/pr120-review-chad`. Commit it and push it.
