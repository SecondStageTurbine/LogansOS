<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: making a relay the runner gave up on visible from the repo

**Status:** proposal, no code. Seat P, 2026-12-13, for the PM.
**Read against:** `scripts/relay-runner.sh` at #210's head (`7d14df2e8`).

## The gap

Five relays (800, 801, 803, 806, 812; four of them DeepSeek) never returned, and nothing in the repo said so.

What the runner does today, by line of the loop:

- It counts a try when a relay **starts** (`tries-<id>`), not when it fails.
- A relay is done only if the CLI exited 0 **and** its last reply holds a hex string of 7 to 40 characters.
- When `tries-<id>` reaches `MAX_TRIES` (3), the loop skips the relay with a bare `continue`. The comment says "the log says why". That log is `$WORKERS/.relay-runner/log`, on the box.
- A relay killed part way (a reboot, a stopped runner) leaves a lock that is cleared after 240 minutes, and its try is already spent.

So a give-up is a state that exists only in files on one machine. The runner cannot push to `main`, and should not.

The overdue check (`scripts/overdue-relays.sh`, relay 836) closes half of this from the outside: it says a relay is late. It cannot say why, or tell "gave up" from "still running" or "the runner is not running at all".

## Proposal: a status branch the runner writes and the PM's sweep reads

The runner pushes small marker files to one dedicated branch, `runner/status`. It is an orphan branch: it shares no history with `main`, holds no code, and is never merged.

### What is on the branch

One file per relay, `relays/<id>`, holding one line of tab-separated fields:

```
<id>	<state>	<tries>	<class>	<utc time>
```

- `state` is one of `gave-up`, `done`, `running`.
- `tries` is the count from `tries-<id>`.
- `class` is the last error class, from a fixed list (below). It is `-` for `done` and `running`.
- `utc time` is when the runner wrote the line, to the minute.

One file per engine for liveness, `runners/<engine>` (`codex`, `deepseek`, `qwen`, or `all`), holding the time of that runner's last completed cycle.

One file per relay means two relays never edit the same file, so two runners (one per engine) do not produce content conflicts, only push races (see "What could go wrong").

### The error classes

A fixed vocabulary, chosen by the runner from what it already knows. Nothing is copied from a CLI's output.

| Class | When |
|---|---|
| `exit-nonzero` | the CLI exited with a status other than 0 |
| `no-commit-in-reply` | it exited 0 but the last reply named no commit (today's "reports a block") |
| `empty-reply` | it exited 0 and the last-reply file is empty or missing |
| `interrupted` | the relay's lock went stale: the run was killed, or the box restarted |
| `no-folder` | the coder has no folder under the workers folder |
| `usage-limit` | optional, and only if the engine's CLI has a stable exit status for it; never by matching text |
| `unknown` | anything else |

`usage-limit` matters because four of the five lost relays were DeepSeek, which runs against a weekly allowance. I do not know that `dsh` reports that distinctly. If it does not, those relays are `exit-nonzero`, and the pattern "several DeepSeek relays, same class, same day" is still readable from the branch.

### Nothing about the machine

The marker must not carry paths, a host name, a user name, an address, or any text a model or a CLI produced.

- The line is built only from the relay id, a counter, a word from the fixed list, and a time.
- Commits use a fixed author and committer (`relay-runner <runner@invalid>`) and a fixed message (`relay <id>: <state>`), set on the command line so the box's own git identity is not used.
- A host test asserts each written line matches one regular expression, and that the commit's author, committer and message are the fixed ones.

## What the runner would need

1. **Push rights from its own clone.** `$REPO` is a plain clone it only fetches today. The coders' CLIs push RETURN branches from the same box, so a git credential for the repository already exists there; the runner's clone has to be able to use it. This is the one thing to confirm on the box before any code: `git -C "$REPO" push --dry-run origin HEAD:refs/heads/runner/status`.
2. **A second checkout for the branch**, under `$WORKERS/.relay-runner/status`, so `$REPO` stays on `main`'s content and the status work never touches a coder's folder.
3. **A queue of unpushed markers.** Writing the marker and pushing it are separate steps: the marker is written locally at once, and each cycle pushes whatever is unpushed. A failed push is logged and retried next cycle. It never delays or fails a relay.
4. **One line in the loop where the give-up is decided.** Today that is the `continue` after `[ "$tries" -ge "${MAX_TRIES:-3}" ]`. The class of the last failure has to be recorded when the relay exits (`relay-<id>.class`), since at give-up time the run is long over.
5. **No CI.** `ci.yml` runs on `pull_request`, on pushes to `main`, and on dispatch; a push to `runner/status` starts nothing. This should be checked again when it is built, and the branch must never get a PR.

## What the PM's side would do

- The sweep fetches `runner/status` and reads `relays/` and `runners/`.
- `scripts/overdue-relays.sh` gains a column: for each overdue relay, the state and class from the branch if there is one. A relay that is overdue with no marker and a stale `runners/<engine>` time reads as "the runner is not running", which today looks the same as everything else.
- The lint can check the other direction: a `gave-up` marker for a relay whose queue line has no WITHDRAWN note and no re-queue.

## What could go wrong

1. **The push fails** (no credential, no network, GitHub down). Then nothing is worse than today, and the overdue check still fires. The risk is believing the branch: "no marker" must never be read as "no give-up". The sweep should treat a stale `runners/<engine>` time as "status unknown".
2. **Two runners push at once.** One push is rejected as not fast-forward. The fix is fetch, replay the one-file commit, push again, a bounded number of times; never a forced push. Per-relay files keep the replay trivial.
3. **A marker leaks something.** The fixed vocabulary and the test above are the guard. The tempting mistake is adding "the last line of the error" for convenience; that is where a path or an account name would get in.
4. **The class is wrong or too coarse.** `exit-nonzero` will cover most failures. That is still more than today, and a wrong guess at a finer class would be worse than a coarse true one.
5. **The marker is forged or stale.** Anyone who can push a RETURN branch can push to `runner/status`. It is information for the sweep, not evidence for a merge, and the queue on `main` stays the authority. Relay numbers are not reused, so a re-queued relay gets a new number and the old marker simply stays.
6. **The branch grows.** One small commit per state change is a few per relay. The liveness file is the one that could spam: write it at most once an hour, and only when it changes by that much.
7. **A try is spent before anything ran.** Because tries are counted at start, a box that restarts three times gives up on a relay that never produced an error. `interrupted` makes that visible. Whether an interrupted run should cost a try is a separate change to the runner, worth making.
8. **"Done" that is not.** The runner marks a relay done on any hex string in the reply (its own comment calls this out). A `done` marker makes the claim visible without the runner judging it: the sweep already has `scripts/unbanked-returns.sh` and the queue to see whether a RETURN actually arrived. I would not put the claimed SHA in the marker: it is text from a model's reply.

## Suggested order

1. Confirm the push from the runner's clone works on the box (one command, above).
2. `gave-up` markers only, with the class recorded at relay exit and the host test for the line and the commit.
3. The liveness file.
4. `done` and `running` markers.
5. The reader: the extra column in `scripts/overdue-relays.sh`.

Each step is small, and after step 2 the specific failure of last week (five give-ups, no signal) cannot recur silently.

## Not proposed

- The runner pushing to `main`, or opening issues or PR comments: both need wider rights than a status branch, and both put machine-written text where people read.
- Sending the runner's log anywhere: it holds paths and CLI output.
- A change to `MAX_TRIES` or to retry timing. Visibility first; the numbers can be judged once the classes are on the branch.
