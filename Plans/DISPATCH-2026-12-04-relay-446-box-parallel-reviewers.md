<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — relay 446 (Chad): set the relay box up for parallel reviewers

MODEL: GPT-6-Luna. EFFORT: high. This is a small, careful systems task on the machine you are running on: a few
shell steps, each checked before the next.

**J.c. (2026-12-04):** *"1 reviewer per 1 worker"*, and: *"just have one of the codex that's already on the machine
do it."* You are that Codex seat. This relay is not a code review. It changes how the relay runner on this machine
is started, and adds two reviewer folders. Do exactly the steps below, in order. If any check fails, stop, undo
what the step says to undo, and report. Do not improvise other fixes.

## What changes, and why
The relay runner used to run one relay at a time, per engine, polling every 10 to 20 minutes. `main` now has a
runner that runs different reviewers at the same time (`scripts/relay-runner.sh`, PR #135). The machine needs
three things:
- the new script;
- one runner process for all engines, not one per engine;
- worker folders for two new reviewers, `depak` (DeepSeek) and `atlas` (Codex).

## Rules
- Touch only these: the `workers` folder that holds your own worker folder, and the `relay-box` folder beside it
  in the same home directory.
- Do not read, print, copy or commit any credential, token, key or login file.
- Do not put the machine's user name, host name, home path or any network address in anything you commit. Write
  `~` for the home directory in your RETURN.
- Do not change cron, install anything, or use sudo.
- Do not stop any process other than the two runner processes named in step 6.

## Steps
1. **Find the folders.** Let `W` be the parent folder of your worker folder (`cd .. && pwd`). Let `BOX` be
   `$HOME/relay-box`. Check that `$W/relay-runner-repo/.git`, `$BOX/ensure.sh` and `$W/.relay-runner/done` all
   exist. If any is missing, stop and report which.

2. **Check the new script is on `main`.**
   ```
   git -C "$W/relay-runner-repo" fetch -q origin main
   git -C "$W/relay-runner-repo" show origin/main:scripts/relay-runner.sh | grep -c MAX_PARALLEL
   ```
   The count must be at least 1. If it is 0, the new runner hasn't landed: stop, change nothing, and say so in your
   reply **without** a commit SHA, so this relay is tried again later.

3. **Add the two reviewer folders.** For each of `depak` and `atlas`: if `$W/<name>/.git` does not exist, clone it
   from the same URL your own folder uses, and set its identity the way the other folders have theirs:
   ```
   url=$(git remote get-url origin)            # run in your own worker folder
   git clone -q "$url" "$W/<name>"
   git -C "$W/<name>" config user.name "<name>"
   git -C "$W/<name>" config user.email "<name>@relay.local"
   ```
   Check: `git -C "$W/<name>" log -1 --format=%h` prints a commit. If a clone fails, remove the partial folder, stop
   and report.

4. **Move the runner's clone to `main`.** Do this before touching the watchdog, so that whatever starts next runs the
   new script:
   ```
   git -C "$W/relay-runner-repo" checkout -q --detach origin/main
   grep -c MAX_PARALLEL "$W/relay-runner-repo/scripts/relay-runner.sh"     # must be at least 1
   ```
   The runners already running keep the old script they loaded; that's fine. If the count is 0, stop and report.

5. **Rewrite the watchdog.** Back it up first: `cp "$BOX/ensure.sh" "$BOX/ensure.sh.bak-relay446"`. Then write a new
   `$BOX/ensure.sh` with exactly this content, except line 2, which you copy unchanged from the old file (its
   `export PATH=...` line):
   ```
   #!/usr/bin/env bash
   <line 2 of the old file: the export PATH=... line, unchanged>
   BOX="$HOME/relay-box"; W="$HOME/workers"
   pid=$(cat "$BOX/all.pid" 2>/dev/null || true)
   if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then exit 0; fi
   RUNNER_TRACKING_ID= ONLY= WORKERS="$W" REPO="$W/relay-runner-repo" INTERVAL=${INTERVAL:-120} \
     nohup bash "$W/relay-runner-repo/scripts/relay-runner.sh" >> "$BOX/all.out" 2>&1 &
   echo $! > "$BOX/all.pid"
   echo "$(date -u +%FT%TZ) started all pid $!" >> "$BOX/watchdog.log"
   ```
   If the `W` you found in step 1 is not `$HOME/workers`, write the real path into the `W=` line. Then check:
   - `bash -n "$BOX/ensure.sh"` passes;
   - the file is executable (`chmod +x`).

   If the check fails, restore the backup, stop and report.

6. **Stop the two old runners.**
   ```
   for e in codex deepseek; do
     p=$(cat "$BOX/$e.pid" 2>/dev/null || true)
     [ -n "$p" ] && kill "$p" 2>/dev/null
     rm -f "$BOX/$e.pid"
   done
   ```
   Kill only those two process IDs. You are running under one of them: that's expected. Your own run continues, and
   so does any other relay already in progress. **Do not start the new runner yourself.** Cron runs `ensure.sh`
   every 5 minutes and will start it (it may already have, after step 5: that's fine, the per-reviewer locks keep
   the two layouts from running the same relay).

7. **Confirm it came up.** Wait up to 7 minutes (`sleep 60` in a loop), until `$BOX/all.pid` exists and
   `kill -0 "$(cat "$BOX/all.pid")"` succeeds. Then read the last 15 lines of `$W/.relay-runner/log`. If it hasn't
   come up after 7 minutes, do these in order:
   1. restore `ensure.sh` from the backup;
   2. remove `$BOX/all.pid`;
   3. report what `$BOX/all.out` says (last 20 lines, with any path under the home directory shortened to `~`).

   Cron then restarts the old layout from the restored file.

## RETURN
Write `Plans/RETURN-2026-12-04-relay-446-box-setup-chad.md` on branch `codex/relay-446-box-setup-chad`
(`git fetch origin && git checkout -B codex/relay-446-box-setup-chad origin/main`), first line
`<!-- SPDX-License-Identifier: CC-BY-4.0 -->`. For each step, say whether it passed, and what you observed:
- the two folders' head commits;
- the `MAX_PARALLEL` counts;
- whether the new runner is alive;
- the last log lines.

Follow the rules above on what must not appear. Commit, push, and reply with the RETURN commit SHA.
