#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Relay runner (J.c.'s PC, Git Bash): polls Plans/RELAY-QUEUE.md on origin/main and
# runs each new relay in that coder's worker folder: Windows Codex CLI, or DeepSeek
# headless (`dsh`) when the model is DeepSeek, or OpenCode with the local Qwen
# (`opencode run -m strata/...`) when the model is Qwen.
# The coder pushes its own RETURN branch; the PM reads it from GitHub. Nothing here
# pushes to main. Start once:  nohup bash relay-runner.sh >/dev/null 2>&1 &
#
# Each relay runs in the background, so different reviewers work at the same time (one
# reviewer per worker seat, J.c. 2026-12-04). The per-coder lock keeps one coder to one
# relay at a time; a coder's next relay waits for a later cycle. MAX_PARALLEL caps how many
# run at once across all coders.
#
# After each relay it cleans that coder's folder, and it starts nothing when the disk is
# nearly full: see "Disk" below.
#
# A running copy does not pick up a new version of this file. To restart it (Git Bash):
#   1. wait until no relay is running:   ls "$WORKERS/.relay-runner"/lock-* 2>/dev/null   (prints nothing)
#   2. stop every copy:                  pkill -f relay-runner.sh
#   3. take the new file:                git -C "$WORKERS/relay-runner-repo" fetch -q origin main &&
#                                        git -C "$WORKERS/relay-runner-repo" show origin/main:scripts/relay-runner.sh > relay-runner.sh
#   4. start it as before, once per engine if you run one per engine (ONLY=codex, ONLY=deepseek, ...):
#                                        nohup bash relay-runner.sh >/dev/null 2>&1 &
# Stopping while a relay runs leaves its lock behind (cleared after LOCK_STALE_MIN minutes) and
# its relay unfinished, which is why step 1 comes first.
set -u
WORKERS="${WORKERS:-/e/AI Automation/workers}"
REPO="${REPO:-$WORKERS/relay-runner-repo}"          # a plain clone used only to read the queue
STATE="$WORKERS/.relay-runner"; mkdir -p "$STATE"; touch "$STATE/done"
LOG="$STATE/log"; INTERVAL="${INTERVAL:-120}"; MAX_PARALLEL="${MAX_PARALLEL:-8}"
# ONLY=codex|deepseek|qwen runs one engine's relays, so one runner per engine can run side by
# side (unset = all engines). A per-coder lock keeps two runs out of one worker folder.
ONLY="${ONLY:-}"
engine() { case "$1" in Qwen*|qwen*|strata/*) echo qwen ;; DeepSeek*|deepseek*) echo deepseek ;; *) echo codex ;; esac; }

# Model names as the PM writes them -> Codex model slugs (checked against the PL's
# ~/.codex/models_cache.json, 2026-10-30). Unlisted names: lowercased, spaces to dashes.
slug() {
  case "$1" in
    GPT-6.1-Sol) echo "gpt-6.1-sol" ;; GPT-6-Luna) echo "gpt-6-luna" ;;
    GPT-5.6-Luna) echo "gpt-5.6-luna" ;; GPT-6-Astra) echo "gpt-6-astra" ;;
    "Daybreak Blue") echo "gpt-daybreak-blue-latest" ;;
    *) echo "$1" | tr '[:upper:]' '[:lower:]' | tr ' ' '-' ;;
  esac
}

log() { echo "$(date -u +%FT%TZ) [${ONLY:-all}] $*" >> "$LOG"; }

# ── Disk: clean up after each relay, and stop before the disk is full ─────────
# The review box ran down to under 1 GiB free (2026-12-07): no review removed its
# throwaway checkouts or build output, and nothing here cleaned. After each relay,
# still inside that coder's lock, the runner now reclaims what is safe to reclaim in
# that coder's folder, and it starts no relay while free space is under MIN_FREE_GB.
#
# What it will never do: delete a worker folder, touch another coder's folder, or
# touch anything outside the workers folder, with one exception: a throwaway checkout
# that this coder's folder registered with `git worktree add`, wherever it sits.
# Registration is what makes it that coder's. Relay 798 measured the box: 29 such
# review checkouts under the system temp directory, and three build directories, held
# 46 of its 47 reclaimable GiB. A directory nobody registered is never touched. It removes build output with `cargo
# clean` and a checkout with `git worktree remove` (never by deleting files itself,
# never forced), and only from a tree with nothing uncommitted and no commit that is
# missing from the remotes: such a tree holds no work that is not also on GitHub.
# Anything else is left exactly as it is and logged.
#
# Two limits, accepted as they stand (Atlas, relay 819):
#   - `cargo` is whatever PATH finds first. The clean passes its own target directory
#     and clears the two target variables, but a wrapper named `cargo` earlier in PATH
#     could still send the clean somewhere else.
#   - The ignored directories a checkout may hold (`target/`, `.ci-artifacts/`,
#     `__pycache__/`) are allowed by name. A directory with one of those names is
#     treated as generated output whatever is in it.
#
# CLEAN_AFTER_RELAY=0 turns the clean-up off, the pruning of old relay output included;
# MIN_FREE_GB=0 turns the floor off. With both, the runner does exactly what it did
# before any of this.
MIN_FREE_GB="${MIN_FREE_GB:-5}"
CLEAN_AFTER_RELAY="${CLEAN_AFTER_RELAY:-1}"
OUT_KEEP_DAYS="${OUT_KEEP_DAYS:-14}"

# free_gb DIR: whole GiB free on DIR's filesystem ("" if df can't say).
free_gb() { df -Pk "$1" 2>/dev/null | awk 'NR == 2 && $4 ~ /^[0-9]+$/ { print int($4 / 1048576) }'; }

# tree_state DIR [REVS] [checkout]: "clean", or why DIR must be left alone. Clean means
# all of:
#   - nothing uncommitted (untracked files count);
#   - no stash entry: a stash is work that is on no branch and no remote;
#   - no commit, on REVS, that no remote-tracking ref has. REVS is `HEAD --branches`
#     for a coder's folder (every local branch) and `HEAD` for a linked checkout:
#     removing a checkout deletes no branch and no commit, so only what it has checked
#     out could be left unreachable;
#   - with `checkout` (the tree is about to be removed whole): no ignored file either,
#     other than generated output by name: `target/`, `.ci-artifacts/` and
#     `__pycache__/`. A key or a note that .gitignore hides would go with the checkout.
#     (`cargo clean` in a coder's folder deletes only its `target/`, so ignored files
#     there are not at risk and are not checked.)
# A git command that fails is never read as "nothing found": the tree is not clean.
tree_state() {
  local status stash ahead dirty ignored revs="${2:-HEAD --branches}" why=""
  git -C "$1" rev-parse --git-dir >/dev/null 2>&1 || { echo "not a git checkout"; return; }
  status=$(git -C "$1" status --porcelain --ignored=matching 2>/dev/null) || { echo "git status failed"; return; }
  stash=$(git -C "$1" stash list 2>/dev/null) || { echo "git stash list failed"; return; }
  # shellcheck disable=SC2086  # REVS is a list of revision arguments
  ahead=$(git -C "$1" log --oneline $revs --not --remotes 2>/dev/null) || { echo "git log failed"; return; }
  dirty=$(printf '%s\n' "$status" | grep -c -v -e '^!! ' -e '^$')
  ignored=$(printf '%s\n' "$status" | sed -n 's/^!! //p' |
    grep -v -x -e 'target/' -e '\.ci-artifacts/' -e '\(.*/\)\{0,1\}__pycache__/')
  [ "$dirty" -eq 0 ] || why="$dirty uncommitted path(s)"
  [ -z "$stash" ] || why="${why:+$why, }$(printf '%s\n' "$stash" | grep -c .) stash entry(ies)"
  [ -z "$ahead" ] || why="${why:+$why, }$(printf '%s\n' "$ahead" | grep -c .) commit(s) not on any remote"
  if [ "${3:-}" = checkout ] && [ -n "$ignored" ]; then
    why="${why:+$why, }ignored file(s) that are not build output: $(printf '%s\n' "$ignored" | head -n 3 | tr '\n' ' ')"
  fi
  echo "${why:-clean}"
}

# own_target_only DIR: `cargo clean` there can only delete DIR/target. False if the
# folder's cargo config names a target directory, or DIR/target is a link to somewhere
# else. (The clean itself also runs with the target-directory variables unset and
# `--target-dir DIR/target`, which overrides every config file.)
own_target_only() {
  local f
  [ ! -L "$1/target" ] || return 1
  for f in "$1/.cargo/config.toml" "$1/.cargo/config"; do
    [ -f "$f" ] || continue
    if grep -Eq '^[[:space:]]*target-dir[[:space:]]*=' "$f"; then return 1; fi
  done
  return 0
}

# inside ROOT PATH: PATH is inside ROOT (and is not ROOT itself), symlinks resolved.
inside() {
  local real root
  [ -n "$1" ] || return 1
  real=$(cd "$2" 2>/dev/null && pwd -P) || return 1
  root=$(cd "$1" 2>/dev/null && pwd -P) || return 1
  [ "$root" != / ] || return 1
  case "$real" in "$root"/?*) return 0 ;; *) return 1 ;; esac
}
# under_workers PATH: PATH is inside the workers folder.
under_workers() { inside "$WORKERS" "$1"; }
# in_other_clone CODER PATH: PATH is inside the workers folder, in the folder of a clone
# that is not CODER's (another coder's folder).
in_other_clone() {
  local real root child
  under_workers "$2" || return 1
  real=$(cd "$2" && pwd -P); root=$(cd "$WORKERS" && pwd -P)
  child=${real#"$root"/}; child=${child%%/*}
  [ "$child" != "$1" ] && [ -d "$root/$child/.git" ]
}

# clean_after_relay CODER ID: see the block comment above. Called with CODER's lock held.
clean_after_relay() {
  local coder="$1" id="$2" dir state before after wt first=1 wtstate top
  [ "$CLEAN_AFTER_RELAY" = 1 ] || return 0
  case "$coder" in ""|*[!A-Za-z0-9_-]*) log "relay $id: clean-up skipped, odd coder name"; return 0 ;; esac
  dir="$WORKERS/$coder"
  # The folder must be a real directory directly under the workers folder, under its
  # own name: a link named for one coder that points at another coder's clone is not.
  if [ -L "$dir" ] || [ ! -d "$dir" ] ||
     [ "$(cd "$dir" 2>/dev/null && pwd -P)" != "$(cd "$WORKERS" 2>/dev/null && pwd -P)/$coder" ]; then
    log "relay $id: clean-up skipped, $dir is not a real folder of that name in the workers folder"; return 0
  fi
  top=$(git -C "$dir" rev-parse --show-toplevel 2>/dev/null) || top=""
  if [ -z "$top" ] || [ "$(cd "$top" && pwd -P)" != "$(cd "$dir" && pwd -P)" ] || [ ! -d "$dir/.git" ]; then
    log "relay $id: clean-up skipped, $dir is not a clone of its own"; return 0
  fi
  before=$(free_gb "$WORKERS")

  # (2) Checkouts this folder registered (`git worktree add`), other than the folder
  # itself, wherever they sit: remove each one that is clean. Only this folder's own
  # registrations are listed, so another coder's are not seen. A linked checkout has a
  # .git FILE; a folder with a .git DIRECTORY is somebody's clone and is never removed.
  while IFS= read -r wt; do
    if [ "$first" = 1 ]; then first=0; continue; fi      # the first entry is the folder itself
    [ -d "$wt" ] || continue                             # already gone: `worktree prune` below
    if in_other_clone "$coder" "$wt"; then log "relay $id: checkout $wt is inside another coder's folder, left alone"; continue; fi
    if [ ! -f "$wt/.git" ]; then log "relay $id: $wt is not a linked checkout, left alone"; continue; fi
    wtstate=$(tree_state "$wt" HEAD checkout)
    if [ "$wtstate" != clean ]; then log "relay $id: checkout $wt left alone: $wtstate"; continue; fi
    if git -C "$dir" worktree remove "$wt" >/dev/null 2>&1; then log "relay $id: removed checkout $wt"
    else log "relay $id: git would not remove checkout $wt, left alone"; fi
  done < <(git -C "$dir" worktree list --porcelain 2>/dev/null | sed -n 's/^worktree //p')

  # (1) The folder's own build output.
  state=$(tree_state "$dir")
  if [ "$state" = clean ] && ! own_target_only "$dir"; then
    log "relay $id: $dir left alone: its build output is configured or linked outside the folder"
  elif [ "$state" = clean ]; then
    if ( cd "$dir" && env -u CARGO_TARGET_DIR -u CARGO_BUILD_TARGET_DIR cargo clean --target-dir "$dir/target" ) >/dev/null 2>&1
    then log "relay $id: cargo clean in $dir"
    else log "relay $id: cargo clean failed in $dir"; fi
    git -C "$dir" worktree prune 2>/dev/null
  else
    log "relay $id: $dir left alone, nothing cleaned: $state"
  fi
  after=$(free_gb "$WORKERS")
  log "relay $id: free space ${before:-?} GiB before clean-up, ${after:-?} GiB after"
}

# low_on_space: true (and one log line) when free space is under the floor. The loop
# then starts nothing this cycle, so no relay spends one of its tries on a full disk.
low_on_space() {
  local free
  [ "$MIN_FREE_GB" -gt 0 ] 2>/dev/null || return 1
  free=$(free_gb "$WORKERS")
  if [ -z "$free" ]; then
    # df can't say. Don't stop every relay on that, but say so each cycle: the floor
    # is not protecting the disk while this line appears.
    log "free space can't be read for $WORKERS: the $MIN_FREE_GB GiB floor is NOT being applied"
    return 1
  fi
  [ "$free" -lt "$MIN_FREE_GB" ] || return 1
  log "free space $free GiB is under the floor of $MIN_FREE_GB GiB: no relay started this cycle"
  return 0
}

# prune_outputs: delete relay-<id>.out files older than OUT_KEEP_DAYS, for finished
# relays only (ids in `done`). A relay that has not finished keeps its output. Part of
# the clean-up: CLEAN_AFTER_RELAY=0 turns it off too.
prune_outputs() {
  local f id
  [ "$CLEAN_AFTER_RELAY" = 1 ] || return 0
  find "$STATE" -maxdepth 1 -name 'relay-*.out' -type f -mtime +"$OUT_KEEP_DAYS" 2>/dev/null |
  while IFS= read -r f; do
    id=${f##*/relay-}; id=${id%.out}
    if grep -qx "$id" "$STATE/done"; then rm -f "$f"; fi
  done
  return 0
}

# ── Status: what happened to each relay, readable from the repository ─────────
# Five relays (800, 801, 803, 806, 812) were given up on and nothing outside this
# box said so. The runner now writes a one-line marker per relay and pushes it to an
# orphan branch, `runner/status`, which the PM's sweep reads
# (Plans/NOTE-2026-12-13-runner-give-up-visibility.md). It cannot push to main.
#
#   relays/<id>        <id> TAB <state> TAB <tries> TAB <class> TAB <utc time>
#   runners/<engine>   the time of that runner's last cycle, written at most hourly
#
# <state> is gave-up, done or running. <class> is `-`, or one word from this list:
#   exit-nonzero          the CLI exited with a status other than 0
#   empty-reply           it exited 0 with no last reply
#   no-commit-in-reply    it exited 0 and the reply named no commit
#   return-not-on-origin  it exited 0 and named a commit, but the RETURN file is
#                         not on the RETURN branch on origin
#   interrupted           the runner was stopped, or the box restarted, mid-relay
#   no-folder             the coder has no folder in the workers folder
#   unverified-done       done by the old rule: the queue line does not name both a
#                         RETURN file and its branch, so the RETURN was not checked
#   unknown               anything else
#
# A marker is built only from the relay number, a counter, one of those words and a
# time. Nothing a CLI or a model printed is ever copied into it, and its commit has a
# fixed author, committer and message, so nothing about this machine is in it.
#
# A marker is written to a local queue at once and pushed once per cycle. A push
# that fails is logged and tried again next cycle; it never delays or fails a
# relay. At start the runner tries one dry-run push: if that fails it logs once and
# pushes nothing in this run (markers stay queued). All of it runs in the
# background, bounded by STATUS_TIMEOUT, so it never delays a relay. RUNNER_STATUS=0
# writes no markers at all.
RUNNER_STATUS="${RUNNER_STATUS:-1}"
# The one branch this runner ever writes. It is not taken from the environment:
# STATUS_BRANCH=main would have pushed status commits to main.
STATUS_BRANCH="runner/status"; readonly STATUS_BRANCH
STATUS_DIR="$STATE/status"; STATUS_QUEUE="$STATE/status-queue"
# No git call to origin for status work may run longer than this many seconds.
# A positive whole number of seconds, 300 at most; anything else (0 would mean "no
# limit" to the timeout program) is the default.
STATUS_TIMEOUT="${STATUS_TIMEOUT:-30}"
case "$STATUS_TIMEOUT" in ""|*[!0-9]*|0*) STATUS_TIMEOUT=30 ;; esac
[ "${#STATUS_TIMEOUT}" -le 3 ] && [ "$STATUS_TIMEOUT" -le 300 ] || STATUS_TIMEOUT=30
# The bound needs the `timeout` program. Without it nothing here could stop a call to
# origin that hangs, so status work is not done at all (status_probe says so, once).
have_timeout() { command -v timeout >/dev/null 2>&1; }
# The name this runner's liveness file gets: one of four fixed words, never ONLY's text.
case "$ONLY" in codex|deepseek|qwen) STATUS_ENGINE="$ONLY" ;; "") STATUS_ENGINE=all ;; *) STATUS_ENGINE="" ;; esac
MAX_INTERRUPTS="${MAX_INTERRUPTS:-10}"
STATUS_LINE='^[0-9]+	(gave-up|done|running)	[0-9]+	(-|exit-nonzero|empty-reply|no-commit-in-reply|return-not-on-origin|interrupted|no-folder|unverified-done|unknown)	20[0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]Z$'
# Every git call in the status checkout: a fixed identity, set in the environment as
# well as the configuration (GIT_AUTHOR_NAME and the like in the runner's own
# environment would otherwise win), and no signing.
status_git() {
  env GIT_AUTHOR_NAME=relay-runner GIT_AUTHOR_EMAIL=runner@invalid \
      GIT_COMMITTER_NAME=relay-runner GIT_COMMITTER_EMAIL=runner@invalid \
    git -c user.name=relay-runner -c user.email=runner@invalid -c commit.gpgsign=false -C "$STATUS_DIR" "$@"
}
# The same, for a call that talks to origin: it is stopped after STATUS_TIMEOUT seconds.
# Never called without the timeout program: it refuses instead of running unbounded.
status_net() {
  have_timeout || return 1
  env GIT_AUTHOR_NAME=relay-runner GIT_AUTHOR_EMAIL=runner@invalid \
      GIT_COMMITTER_NAME=relay-runner GIT_COMMITTER_EMAIL=runner@invalid \
    timeout "$STATUS_TIMEOUT" git -c user.name=relay-runner -c user.email=runner@invalid -c commit.gpgsign=false -C "$STATUS_DIR" "$@"
}

# status_mark ID STATE TRIES CLASS: queue a marker. Refuses a line that is not of the
# fixed shape, so a caller's mistake can not put other text on the branch.
status_mark() {
  local line
  [ "$RUNNER_STATUS" = 1 ] || return 0
  line="$1	$2	$3	$4	$(date -u +%Y-%m-%dT%H:%MZ)"
  if ! printf '%s\n' "$line" | grep -Eqx "$STATUS_LINE"; then
    log "status: refused a marker that is not of the fixed shape (relay $1)"; return 0
  fi
  mkdir -p "$STATUS_QUEUE"
  printf '%s\n' "$line" > "$STATUS_QUEUE/.$1.tmp" && mv "$STATUS_QUEUE/.$1.tmp" "$STATUS_QUEUE/$1"
}

# status_checkout: bring STATUS_DIR to origin's status branch, or to an empty orphan
# branch if origin has none yet. Returns 1 if origin can not be read.
status_checkout() {
  local url
  # Always the runner's clone's own push address, as it is now.
  url=$(git -C "$REPO" remote get-url --push origin 2>/dev/null) || return 1
  if [ ! -d "$STATUS_DIR/.git" ]; then
    git init -q "$STATUS_DIR" 2>/dev/null || return 1
    status_git remote add origin "$url" 2>/dev/null || return 1
  else
    status_git remote set-url origin "$url" 2>/dev/null || return 1
  fi
  if status_net fetch -q origin "+refs/heads/$STATUS_BRANCH:refs/remotes/origin/status" 2>/dev/null; then
    status_git checkout -q -B status refs/remotes/origin/status 2>/dev/null || return 1
  elif status_net ls-remote -q origin >/dev/null 2>&1; then
    # origin answers and has no status branch: start one with no history.
    if status_git rev-parse -q --verify refs/heads/status >/dev/null 2>&1; then
      status_git checkout -q status 2>/dev/null || return 1    # this runner's own, not pushed yet
    else
      status_git checkout -q --orphan status 2>/dev/null || return 1
      status_git read-tree --empty 2>/dev/null
    fi
    return 0
  else
    return 1
  fi
}

# status_alive: write this runner's liveness file into the checkout and commit it.
status_alive() {
  [ -n "$STATUS_ENGINE" ] || return 0
  mkdir -p "$STATUS_DIR/runners"
  date -u +%Y-%m-%dT%H:%MZ > "$STATUS_DIR/runners/$STATUS_ENGINE"
  status_git add "runners/$STATUS_ENGINE"
  status_git diff --cached --quiet || status_git commit -q -m "runner $STATUS_ENGINE: alive"
}

# status_probe: can this runner push to the status branch? Once per start: a dry-run
# push of the status checkout to that branch itself (not to some other name a branch
# rule might treat differently). The answer is kept in a file, because the probe runs
# in the background and the loop must not wait for it. If it fails: one log line, and
# nothing is pushed until the runner is started again; markers stay queued.
status_probe() {
  STATUS_PUSH=0
  [ "$RUNNER_STATUS" = 1 ] || return 0
  if ! have_timeout; then
    log "status: there is no timeout program here, so a call to origin could not be stopped; no status work is done in this run, markers are kept in the local queue and relays run as before"
    echo 0 > "$STATE/status-can-push"
    return 0
  fi
  if status_checkout && status_alive &&
     status_net push --dry-run -q origin "status:refs/heads/$STATUS_BRANCH" >/dev/null 2>&1; then
    STATUS_PUSH=1
  else
    log "status: a dry-run push to $STATUS_BRANCH failed, so no marker will be pushed in this run; markers are kept in the local queue and relays run as before"
  fi
  echo "$STATUS_PUSH" > "$STATE/status-can-push"
}

# status_push: push every queued marker, and this runner's liveness at most once an
# hour. Never forced; if another runner pushed first, it fetches and replays, a
# bounded number of times. Every call to origin is bounded by STATUS_TIMEOUT. The only
# ref it ever pushes to is refs/heads/runner/status.
status_push() {
  local try f id line now last pushed queued live="$STATE/status-liveness-${STATUS_ENGINE:-none}"
  [ "$RUNNER_STATUS" = 1 ] || return 0
  [ "$(cat "$STATE/status-can-push" 2>/dev/null)" = 1 ] || return 0
  mkdir -p "$STATUS_QUEUE"
  now=$(date +%s); last=$(cat "$live" 2>/dev/null || echo 0)
  [ -n "$STATUS_ENGINE" ] || last=$now
  if [ -z "$(ls "$STATUS_QUEUE" 2>/dev/null)" ] && [ $((now - last)) -lt 3600 ]; then return 0; fi
  for try in 1 2 3; do
    status_checkout || { log "status: origin could not be read in time; markers stay queued"; return 0; }
    mkdir -p "$STATUS_DIR/relays"
    pushed=""
    for f in "$STATUS_QUEUE"/*; do
      [ -f "$f" ] || continue
      id=${f##*/}; line=$(cat "$f")
      case "$id" in ""|*[!0-9]*) continue ;; esac
      if ! printf '%s\n' "$line" | grep -Eqx "$STATUS_LINE"; then
        mv "$f" "$STATUS_QUEUE/.refused-$id" 2>/dev/null; continue
      fi
      printf '%s\n' "$line" > "$STATUS_DIR/relays/$id"
      status_git add "relays/$id"
      if ! status_git diff --cached --quiet; then
        status_git commit -q -m "relay $id: $(printf '%s' "$line" | cut -f2)" || return 0
      fi
      pushed="$pushed $id"
    done
    if [ $((now - last)) -ge 3600 ]; then status_alive || return 0; fi
    if status_net push -q origin "status:refs/heads/$STATUS_BRANCH" >/dev/null 2>&1; then
      # A queued marker is finished with only if it is still the one that was pushed.
      for id in $pushed; do
        queued="$STATUS_QUEUE/$id"
        if [ "$(cat "$queued" 2>/dev/null)" = "$(cat "$STATUS_DIR/relays/$id")" ]; then
          mv "$queued" "$STATUS_QUEUE/.pushed" 2>/dev/null
        fi
      done
      [ $((now - last)) -ge 3600 ] && echo "$now" > "$live"
      return 0
    fi
  done
  log "status: the push was refused or timed out three times; markers stay queued"
  return 0
}

# status_cycle: the loop's one call. All status work runs in the background, one at a
# time, so a slow or silent origin can never delay a relay being scheduled.
status_cycle() {
  [ "$RUNNER_STATUS" = 1 ] || return 0
  find "$STATE" -maxdepth 1 -name status.lock -type d -mmin +15 -exec rmdir {} \; 2>/dev/null
  mkdir "$STATE/status.lock" 2>/dev/null || return 0
  (
    [ -e "$STATE/status-can-push" ] || status_probe
    status_push
    rmdir "$STATE/status.lock" 2>/dev/null
  ) </dev/null >/dev/null 2>&1 &
}

# ── Locks ─────────────────────────────────────────────────────────────────────
# A coder's lock is a directory holding the process id of the run that took it.
# lock_hold LOCK: record this run in the lock it has just taken.
lock_hold() { echo "${BASHPID:-$$}" > "$1/pid"; }
# lock_release LOCK: give the lock back, only if it is still this run's.
lock_release() {
  [ "$(cat "$1/pid" 2>/dev/null)" = "${BASHPID:-$$}" ] || return 0
  : > "$1/pid"; mv "$1/pid" "$STATE/.released-pid" 2>/dev/null; rmdir "$1" 2>/dev/null
}
# expire_locks: a lock left by a reboot or a killed run would keep its coder "busy"
# for ever, so a lock older than LOCK_STALE_MIN minutes is cleared: but only if the
# run that holds it is gone. A run that is still alive after that long keeps its
# lock; clearing it would start a second run in the same folder, and count the first
# as interrupted.
expire_locks() {
  local lock pid
  find "$STATE" -maxdepth 1 -name 'lock-*' -type d -mmin +"${LOCK_STALE_MIN:-240}" 2>/dev/null |
  while IFS= read -r lock; do
    pid=$(cat "$lock/pid" 2>/dev/null)
    case "$pid" in ""|*[!0-9]*) pid="" ;; esac
    if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then continue; fi
    [ ! -e "$lock/pid" ] || mv "$lock/pid" "$STATE/.released-pid" 2>/dev/null
    rmdir "$lock" 2>/dev/null
  done
  return 0
}

# ── A relay's own bookkeeping ─────────────────────────────────────────────────
# return_target SECTION: the RETURN file and the branch the queue line names, as
# `path TAB branch`, from the form  RETURN `Plans/RETURN-x.md` on `branch`. Nothing
# if the line does not have that form. The branch is whatever stands between the
# backticks; relay_outcome decides whether it is a branch name.
return_target() {
  printf '%s\n' "$1" | sed -n 's/.*RETURN `\(Plans\/[A-Za-z0-9._-]*\.md\)` on `\([^`	]*\)`.*/\1	\2/p' | head -n 1
}

# origin_git ARGS: a git call from the runner's clone to origin, bounded in time.
# Without the timeout program it does not ask at all (relay_outcome does not call it
# then).
origin_git() {
  have_timeout || return 1
  timeout "$STATUS_TIMEOUT" git -C "$REPO" "$@"
}

# relay_outcome ID RC SECTION: how the run ended: `done <class>`, `failed <class>` or
# `pending -`.
#   done     the RETURN file the queue line names is a file on the branch it names,
#            on origin: not "the reply held something that looks like a commit".
#   failed   it is not there (the branch does not exist on origin, or holds no file
#            at that path), or the line's branch is not a branch name.
#   pending  origin could not be asked. That is not "absent": the RETURN may have
#            been pushed. The relay is not run again and no try is counted; the
#            question is asked again next cycle (settle_pending).
# Only a line that names no file and branch in the known form, or a box with no
# timeout program, uses the old rule (exit 0 and a hex string in the reply), and then
# the class is unverified-done.
relay_outcome() {
  local id="$1" rc="$2" target path branch last="$STATE/relay-$1.last" named=0 seen
  if [ "$rc" -eq 0 ] && grep -qE '\b[0-9a-f]{7,40}\b' "$last" 2>/dev/null; then named=1; fi
  target=$(return_target "$3")
  # With no timeout program origin is not asked (a call that hung could not be
  # stopped), so the RETURN can not be checked: the old rule, marked unverified.
  have_timeout || target=""
  if [ -n "$target" ]; then
    path=${target%%	*}; branch=${target#*	}
    if git check-ref-format --branch "$branch" >/dev/null 2>&1; then
      seen=0
      origin_git ls-remote --exit-code -q origin "refs/heads/$branch" >/dev/null 2>&1 || seen=$?
      if [ "$seen" -eq 0 ]; then
        origin_git fetch -q origin "+refs/heads/$branch:refs/relay-check/$id" 2>/dev/null || { echo "pending -"; return; }
        # A file, not just any object: a directory of that name is not a RETURN.
        if [ "$(git -C "$REPO" cat-file -t "refs/relay-check/$id:$path" 2>/dev/null)" = blob ]; then
          echo "done -"; return
        fi
      elif [ "$seen" -ne 2 ]; then
        echo "pending -"; return                   # 2 is "no such branch"; anything else is "could not ask"
      fi
    fi
  elif [ "$named" = 1 ]; then
    echo "done unverified-done"; return
  fi
  if [ "$rc" -ne 0 ]; then echo "failed exit-nonzero"
  elif [ ! -s "$last" ]; then echo "failed empty-reply"
  elif [ "$named" = 0 ]; then echo "failed no-commit-in-reply"
  else echo "failed return-not-on-origin"; fi
}

# begin_relay ID: a run starts. If the last run of this relay never finished (the
# runner was stopped or the box restarted mid-relay), count an interruption: it does
# not cost a try.
begin_relay() {
  local n
  if [ -e "$STATE/started-$1" ]; then
    n=$(( $(cat "$STATE/interrupts-$1" 2>/dev/null || echo 0) + 1 ))
    echo "$n" > "$STATE/interrupts-$1"
    echo interrupted > "$STATE/relay-$1.class"
    log "relay $1: its last run was interrupted ($n so far); that did not cost a try"
  fi
  : > "$STATE/started-$1"
  status_mark "$1" running "$(cat "$STATE/tries-$1" 2>/dev/null || echo 0)" -
}

# end_relay ID OUTCOME CLASS [RC]: the run finished. A try is counted here, when a run
# finishes without a RETURN, not when it starts.
end_relay() {
  local tries
  tries=$(cat "$STATE/tries-$1" 2>/dev/null || echo 0)
  rm -f "$STATE/started-$1"
  if [ "$2" = pending ]; then
    # Origin could not be asked whether the RETURN is there. Keep the exit status and
    # ask again next cycle: no try is counted and the relay is not run again.
    [ -e "$STATE/recheck-$1" ] || log "relay $1: origin could not be asked whether its RETURN is there; asking again next cycle, without running it again"
    echo "${4:-0}" > "$STATE/recheck-$1"
  elif [ "$2" = done ]; then
    echo "$1" >> "$STATE/done"
    status_mark "$1" done "$tries" "$3"
  else
    tries=$((tries + 1)); echo "$tries" > "$STATE/tries-$1"
    echo "$3" > "$STATE/relay-$1.class"
    [ "$tries" -ge "${MAX_TRIES:-3}" ] && log "relay $1: that was its last try ($tries of ${MAX_TRIES:-3}): $3"
  fi
  return 0
}

# given_up ID: true when the runner will not run this relay again: its tries are
# spent, or it was interrupted too often. The first time, it says so on the status
# branch and in the log.
given_up() {
  local tries ints class
  tries=$(cat "$STATE/tries-$1" 2>/dev/null || echo 0)
  ints=$(cat "$STATE/interrupts-$1" 2>/dev/null || echo 0)
  if [ "$tries" -ge "${MAX_TRIES:-3}" ]; then class=$(cat "$STATE/relay-$1.class" 2>/dev/null || echo unknown)
  elif [ "$ints" -ge "$MAX_INTERRUPTS" ] && [ -e "$STATE/started-$1" ]; then class=interrupted
  else return 1; fi
  if [ ! -e "$STATE/gaveup-$1" ]; then
    : > "$STATE/gaveup-$1"
    log "relay $1: given up after $tries tries and $ints interruptions: $class"
    status_mark "$1" gave-up "$tries" "$class"
  fi
  return 0
}

# settle_pending ID SECTION: true while a finished run's RETURN still could not be
# looked for on origin, so the relay must not be started. Once origin answers, the
# run is settled as done or failed exactly as it would have been.
settle_pending() {
  local rc outcome
  [ -e "$STATE/recheck-$1" ] || return 1
  rc=$(cat "$STATE/recheck-$1" 2>/dev/null); case "$rc" in ""|*[!0-9]*) rc=1 ;; esac
  outcome=$(relay_outcome "$1" "$rc" "$2")
  [ "${outcome% *}" = pending ] && return 0
  mv "$STATE/recheck-$1" "$STATE/.settled" 2>/dev/null
  log "relay $1: ${outcome% *} (${outcome#* }), settled once origin answered"
  end_relay "$1" "${outcome% *}" "${outcome#* }" "$rc"
  return 0
}

# no_folder ID DIR: true when the coder has no folder, so the relay can not run. It is
# said once, on the status branch and in the log. The relay is looked at again every
# cycle and runs as soon as the folder is there; this notice has its own flag, so a
# later give-up on the same relay is still reported.
no_folder() {
  [ ! -d "$2" ] || return 1
  if [ ! -e "$STATE/nofolder-$1" ]; then
    : > "$STATE/nofolder-$1"
    log "relay $1: no folder for its coder in the workers folder"
    status_mark "$1" gave-up "$(cat "$STATE/tries-$1" 2>/dev/null || echo 0)" no-folder
  fi
  return 0
}

# Sourced with RELAY_RUNNER_LIB=1 (the host tests): the functions only, no loop.
if [ "${RELAY_RUNNER_LIB:-}" = 1 ]; then return 0 2>/dev/null || exit 0; fi

[ -d "$REPO/.git" ] || git clone -q https://github.com/SecondStageTurbine/LogansOS.git "$REPO"
[ ! -e "$STATE/status-can-push" ] || mv "$STATE/status-can-push" "$STATE/.probe-again"   # probe again on every start

while true; do
  expire_locks
  prune_outputs
  if low_on_space; then
    status_cycle; sleep "$INTERVAL"; continue
  fi
  if git -C "$REPO" fetch -q origin main 2>>"$LOG"; then
    # Queue lines: RELAY <id> | <coder> | <model> | <effort> | <dispatch path> | <section>
    git -C "$REPO" show origin/main:Plans/RELAY-QUEUE.md 2>/dev/null | grep '^RELAY ' |
    while IFS='|' read -r head coder model effort dispatch section; do
      id=$(echo "$head" | awk '{print $2}'); coder=$(echo $coder); model=$(echo $model)
      effort=$(echo $effort); dispatch=$(echo $dispatch); section=$(echo $section)
      grep -qx "$id" "$STATE/done" && continue
      [ -n "$ONLY" ] && [ "$(engine "$model")" != "$ONLY" ] && continue
      settle_pending "$id" "$section" && continue
      given_up "$id" && continue                       # the status branch and the log say why; the PM re-queues it
      dir="$WORKERS/$coder"
      no_folder "$id" "$dir" && continue
      running=$(find "$STATE" -maxdepth 1 -name 'lock-*' -type d | wc -l)
      [ "$running" -ge "$MAX_PARALLEL" ] && { log "relay $id: $running running (max $MAX_PARALLEL), next cycle"; continue; }
      lock="$STATE/lock-$coder"
      mkdir "$lock" 2>/dev/null || { log "relay $id: $coder busy, next cycle"; continue; }
      (
      lock_hold "$lock"
      prompt="You are $coder. Relay #$id. Run: git fetch origin && git show origin/main:$dispatch . Do $section of that dispatch exactly as written: check out the branch it names, write the RETURN file it names, commit and push it. Reply with the RETURN commit SHA."
      begin_relay "$id"
      log "relay $id: start ($coder, $model/$effort)"
      case "$model" in
        Qwen*|qwen*|strata/*)
          # OpenCode against the local Qwen server (provider "strata"). One server slot, so runs serialize.
          qm="$model"; case "$qm" in strata/*) ;; *) qm="strata/qwen3.8-flash-next-iq3_s" ;; esac
          ( cd "$dir" && opencode run -m "$qm" "$prompt" < /dev/null ) > "$STATE/relay-$id.out" 2>&1
          rc=$?
          tail -20 "$STATE/relay-$id.out" > "$STATE/relay-$id.last" ;;
        DeepSeek*|deepseek*)
          # dsh's headless profile fixes the model and effort (deepseek-flash, high).
          ( cd "$dir" && printf '%s' "$prompt" | dsh headless --json - ) > "$STATE/relay-$id.out" 2>&1
          rc=$?
          grep '"type":"final"' "$STATE/relay-$id.out" | tail -1 > "$STATE/relay-$id.last" ;;
        *)
          # </dev/null: codex exec reads stdin, which here is the queue itself.
          # approval_policy=never in the workspace sandbox (--approve-for-me needs Daybreak,
          # which is unavailable for most models). The PL config sets daybreak = true, which
          # non-Daybreak models reject, so turn it off for them. danger-full-access: the
          # workspace sandbox makes .git read-only and hides the GitHub login (PL approved).
          db=false; case "$(slug "$model")" in *daybreak*) db=true ;; esac
          ( cd "$dir" && codex exec -m "$(slug "$model")" -c daybreak=$db -c model_reasoning_effort="$effort" \
              -s danger-full-access -c approval_policy="never" \
              -o "$STATE/relay-$id.last" "$prompt" < /dev/null ) >> "$STATE/relay-$id.out" 2>&1
          rc=$? ;;
      esac
      log "relay $id: exit $rc"
      clean_after_relay "$coder" "$id"                   # still inside this coder's lock
      lock_release "$lock"
      # Done only if the RETURN the queue line names is on origin (relay_outcome).
      outcome=$(relay_outcome "$id" "$rc" "$section")
      log "relay $id: ${outcome% *} (${outcome#* })"
      end_relay "$id" "${outcome% *}" "${outcome#* }" "$rc"
      ) < /dev/null &
    done
  else
    log "fetch failed"
  fi
  status_cycle
  sleep "$INTERVAL"
done
