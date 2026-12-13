<!-- SPDX-License-Identifier: CC-BY-4.0 -->
<!-- PR body draft, Seat P, 2026-12-13. Not a PR: the body to use when the PM says to open it. -->
# relay-queue-lint: an open relay queued long ago is overdue (off unless asked for)

Stacked on #210 (the runner clean-up and the relay-queue lint). Rebase onto main once #210 has landed.

## Why

Five relays (800, 801, 803, 806, 812) never returned and nothing said so: the runner gives up after three tries and
only its own log on the box records that.

## What changes

- **A sixth lint check.** A RELAY line that has been in the queue longer than a limit, with no RETURNED and no
  WITHDRAWN note, is reported as overdue with its age, coder, model and the commit that queued it. The queue line
  carries no time, so the age is that of the commit that last changed the line (`git blame`).
- **Off by default** (the PM's decision: the lint must not go red just because time passed). It runs only with
  `--stale-hours N` or `--overdue` (twelve hours unless `--stale-hours` says otherwise).
- **`scripts/overdue-relays.sh`** prints only the overdue relays, under a heading.
- **Relay 836's fails, fixed.** The age is compared in seconds (a line 12 hours and one second old is over a
  12-hour limit). With `--queue FILE` there is no history, so the check cannot be made: the lint says so on stderr
  and in its "no findings" line, and with `--overdue` that is a usage error.

## Weakened

Nothing. The new check is opt-in from its first commit on main's history; no existing check changes.

## Evidence

- Reviewed in relay 836; the fails are fixed in `07b30f5eb`.
- Head, PR run and close-gate after the rebase onto main: FILL IN AT OPEN.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AF7X2ND4npNFRxA5WQ4hes

