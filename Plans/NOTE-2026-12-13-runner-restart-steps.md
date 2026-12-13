<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: restarting the relay runner on the box

**For:** J.c. **From:** Seat P, 2026-12-13.
**Applies to:** `scripts/relay-runner.sh` after #210 (clean-up and free-space floor) and after the runner-status PR
(markers on `runner/status`). Each of those changes the runner, and a running runner does not pick up a new file.

## What cannot be done without access to the box

Said plainly, because you have told the PM you have no access to it:

- **Nobody else can restart it.** The runner is a process on that machine. No seat, the PM included, has a route to
  it: the cloud sessions cannot reach it, and the runner takes no commands from the repository. It only reads
  `Plans/RELAY-QUEUE.md`.
- **Until someone restarts it there, it keeps running the old script.** After #210 lands, the box still does not
  clean up after relays and still has no free-space floor. After the runner-status PR lands, the box still writes
  no markers, still counts a try at the start of a run, and still treats any hex string in a reply as "done".
- **Nothing in the repository can show that the old script is the one running**, except by absence: no
  `runner/status` branch appears (see "How to tell from the repository that it worked").
- **The disk on the box is not protected meanwhile.** It was at 854 MiB free of 227 GiB on 2026-12-07 and was
  cleared by hand to 47 GiB. With the old runner nothing stops it filling again.
- I do not know how the runner was started on the box (one process, or one per engine with `ONLY=`), or where its
  copy of the script lives. The steps below ask you to look first.

What still works with no access to the box, from any checkout:

- `scripts/overdue-relays.sh` (after its PR lands): relays that were queued long ago and have not come back.
- `scripts/relay-queue-lint.sh` and `scripts/unbanked-returns.sh`: what the queue says against what is on `main`,
  and RETURN files that were pushed and not banked.

These tell you a relay is late. They cannot tell you why while the old runner is running.

## The steps, on the box, in Git Bash

Do them in this order. Step 1 matters: stopping the runner while a relay is running leaves that relay unfinished.

1. **See what is running and how it was started.**

   ```
   ps -ef | grep relay-runner.sh | grep -v grep
   ```

   Note how many lines there are. Each line is one runner. If you started them with `ONLY=codex`, `ONLY=deepseek`
   and so on, you will start the same ones again in step 5.

2. **Wait until no relay is running.** The workers folder is `/e/AI Automation/workers` unless you set `WORKERS`.

   ```
   ls "/e/AI Automation/workers/.relay-runner"/lock-* 2>/dev/null
   ```

   When this prints nothing, no relay is running. If it keeps printing the same lock for hours, a relay is stuck;
   stop anyway and tell the PM which coder's lock it was.

3. **Stop every runner.**

   ```
   pkill -f relay-runner.sh
   ```

   Run the `ps` line from step 1 again. It should print nothing.

4. **Take the new script from `main`.** Run this in the folder where your `relay-runner.sh` is (the folder you
   start it from).

   ```
   git -C "/e/AI Automation/workers/relay-runner-repo" fetch -q origin main
   git -C "/e/AI Automation/workers/relay-runner-repo" show origin/main:scripts/relay-runner.sh > relay-runner.sh
   ```

   Check that it is the new one: `grep -c clean_after_relay relay-runner.sh` prints a number above 0 once #210 has
   landed, and `grep -c status_cycle relay-runner.sh` prints a number above 0 once the runner-status PR has landed.

5. **Start it as you did before.** For one runner:

   ```
   nohup bash relay-runner.sh >/dev/null 2>&1 &
   ```

   For one runner per engine, the same line once per engine with `ONLY=` in front, for example
   `ONLY=codex nohup bash relay-runner.sh >/dev/null 2>&1 &`.

6. **Look at its log after two or three minutes.**

   ```
   tail -n 20 "/e/AI Automation/workers/.relay-runner/log"
   ```

   Lines to expect, and what each means:

   | Line contains | Meaning |
   |---|---|
   | `free space N GiB before clean-up, M GiB after` | #210's clean-up is running. |
   | `left alone, nothing cleaned:` | A coder's folder has work that is only on the box. Nothing was deleted. Not an error. |
   | `free space N GiB is under the floor` | Under 5 GiB free. No relay starts until space is freed. |
   | `a dry-run push to runner/status failed` | The runner cannot push from its own clone. Relays still run; markers are kept on the box and not published. Tell the PM. |
   | `there is no timeout program here` | Git Bash on the box has no `timeout`. Relays still run; no status is published. Tell the PM. |

## How to tell from the repository that it worked

This is the part you, or the PM, can check without the box, once the runner-status PR has landed and the runner
has been restarted:

```
git fetch origin '+refs/heads/runner/status:refs/remotes/origin/runner/status'
git log -3 --format='%cd %s' origin/runner/status
git show origin/runner/status:runners/all        # or runners/codex, runners/deepseek, runners/qwen
```

- The branch `runner/status` exists within a few minutes of the restart, and `runners/<engine>` holds a time from
  the last hour or so. That is the new runner, running and able to push.
- If the fetch says there is no such branch a few minutes after the restart, either the old script is still the
  one running, or the new one cannot push (step 6's log lines say which; that needs the box).
- `scripts/overdue-relays.sh` then ends each overdue relay's line with what the runner reported, and says "runner
  status unknown" when a runner has not been heard from for two hours.

For #210 alone (before the runner-status PR), there is no sign in the repository at all. Only the box's log shows
that the clean-up is running.

## If something looks wrong after the restart

- **To go back to the old behaviour without changing the file**, stop the runner (steps 2 and 3) and start it with
  the switches off:

  ```
  CLEAN_AFTER_RELAY=0 MIN_FREE_GB=0 RUNNER_STATUS=0 nohup bash relay-runner.sh >/dev/null 2>&1 &
  ```

  `CLEAN_AFTER_RELAY=0` turns off the clean-up, `MIN_FREE_GB=0` the free-space floor, and `RUNNER_STATUS=0` the
  markers. Two changes in the runner-status PR have no switch: a try is counted when a run finishes, not when it
  starts, and "done" means the RETURN is on origin.
- **The runner never deletes a worker folder, and never forces a removal.** It removes build output with `cargo
  clean` and a throwaway checkout with `git worktree remove`, and only from a tree with nothing uncommitted, no
  stash and no commit that is missing from the remotes.
