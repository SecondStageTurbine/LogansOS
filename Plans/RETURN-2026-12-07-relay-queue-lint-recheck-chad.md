<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 804 return

Read: `backup/relay-queue-lint` at `5e6879be5`, reviewing `16bd6e94e..5e6879be5`.
`git range-diff 16bd6e94e^..16bd6e94e 5e6879be5^..5e6879be5` maps the earlier
commit to no commit and shows `5e6879be5` as the added NOTE-duplicate fix.

1. **PASS (with a related false-positive in item 2):** the fifth check uses
   `Plans/DISPATCH-standing-review-relay.md` as the exception and checks other
   dispatch files for a whole-number mention using non-digit boundaries. It
   starts at relay 786 and leaves older relays alone (`scripts/relay-queue-lint.sh:89-108`,
   `scripts/relay-queue-lint.sh:140-143`).

2. **FAIL:** the recognition regex is not restricted to an actual RETURNED
   note; `**RETURNED` anywhere in task text matches it
   (`scripts/relay-queue-lint.sh:157`). The relay 804 task text itself contains
   the explanatory literal `**RETURNED`, so the linter treats relay 804 as
   returned even though it has no returned note.

3. **PASS:** duplicate counts exclude NOTE lines while retaining WITHDRAWN
   RELAY lines, and NOTE lines still go through dispatch validation
   (`scripts/relay-queue-lint.sh:118-128`, `scripts/relay-queue-lint.sh:130-143`).

4. **FAIL:** running the requested main smoke test with the reviewed script,
   `git show 5e6879be5:scripts/relay-queue-lint.sh | bash -s -- --ref origin/main --from 414`,
   exited 1 and reported:
   `relay 804: RETURNED note, but its RETURN file is not on main: Plans/RETURN-2026-12-07-relay-queue-lint-recheck-chad.md`.

5. **PASS:** host tests cover the fifth-check boundary cases, including older
   relays, whole-number rejection, and missing dispatches
   (`tools/xtask/src/relay_queue_lint_tests.rs:148-185`); RETURNED forms and
   non-note task text are exercised (`tools/xtask/src/relay_queue_lint_tests.rs:68-88`);
   and NOTE/WITHDRAWN duplicate behavior is exercised
   (`tools/xtask/src/relay_queue_lint_tests.rs:78-82`,
   `tools/xtask/src/relay_queue_lint_tests.rs:101-115`). The suite could not
   run because the temporary checkout filled the review filesystem during
   checkout (`No space left on device`).

+Cleanup: the failed throwaway `/tmp/relay804-review` checkout was removed by
the failed worktree creation; `git worktree prune` was run. No other worktree
or build output was removed.
