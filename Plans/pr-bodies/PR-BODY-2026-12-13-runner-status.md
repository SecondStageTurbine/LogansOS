<!-- SPDX-License-Identifier: CC-BY-4.0 -->
<!-- PR body draft, Seat P, 2026-12-13. Not a PR: the body to use when the PM says to open it. -->
# relay-runner: say what happened to each relay, on a status branch

Stacked on the overdue-relay PR, which is stacked on #210. Rebase once those have landed.

## Why

Five relays were given up on and nothing outside the box said so: the loop skipped a relay whose tries were spent
with a bare `continue`. Two more faults in the same loop made that worse: a runner stopped mid-relay spent a try
without the relay ever failing, and a reply that named a commit and pushed nothing counted as done.

## What changes

- **Status markers.** The runner writes one line per relay (its number; gave-up, done, running or pending; the try
  count; an error class from a fixed list; a time) to an orphan branch, `runner/status`, one file per relay, with a
  liveness file per engine written at most hourly. A marker is built only from those fields and refused if it is
  not of the fixed shape: nothing a CLI or a model printed is copied. The commit has a fixed author, committer and
  message. The only ref ever pushed to is `refs/heads/runner/status`; the branch name is a constant.
- **Never in the way.** A marker is queued locally at once and pushed in the background, once per cycle. A failed
  push is logged and retried and never delays a relay. If another runner pushed first it fetches and replays, three
  times at most, never forced. At start the runner tries one dry-run push to the status branch; if that fails it
  logs once and pushes nothing in that run. `RUNNER_STATUS=0` writes none.
- **An interrupted run costs no try.** A try is counted when a run finishes without a RETURN. A relay interrupted
  ten times in a row is given up on with the class `interrupted`.
- **Done means the RETURN is on origin.** The RETURN file the queue line names must be a file on the branch it
  names, on origin, whatever the CLI printed. When origin cannot be asked the outcome is `pending`: no try is
  counted, the relay is not started again, and it is settled without running it once origin answers.
- **Locks.** A lock holds the process id of its run; a stale lock is cleared only if that run is gone.
- **`STATUS_TIMEOUT`** is a positive whole number of seconds, 300 at most, else 30. Without the `timeout` program no
  call to origin is made at all.
- **`scripts/overdue-relays.sh`** adds the runner's marker to each overdue relay's line, and says "runner status
  unknown" when the runner has not written its liveness file in two hours or the status branch is not here. No
  marker is never read as "not given up".

Design: `Plans/NOTE-2026-12-13-runner-give-up-visibility.md`. Restart steps for the box:
`Plans/NOTE-2026-12-13-runner-restart-steps.md` (both on their own branches; J.c. runs the box).

## Weakened

Nothing. Three existing tests changed because the rule they pin changed on purpose (when a try is counted, what
done means); each now asserts the new rule, and fails against the script as it was.

## Evidence

- Reviewed in relays 854 (four fails, fixed in `b79caa4be`) and 863 (item 2, fixed in `2171fe217`); cleared at
  `2171fe217`.
- Each commit passes the xtask tests on its own; the fixes' tests fail against the script before the fix.
- Head, PR run and close-gate after the rebase onto main: FILL IN AT OPEN.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AF7X2ND4npNFRxA5WQ4hes

