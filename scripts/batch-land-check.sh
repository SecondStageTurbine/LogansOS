#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# batch-land-check.sh — the check before a batch lands (OT-58, CLAUDE.md "The
# tiered gate", Landing). Give it the batch's run. It reads what that run
# gated from the run's own record (scripts/batch-run-record.sh) and lands the
# batch only if all of this holds:
#
#   1. the run is green;
#   2. every run it is stacked on is green, on the attempt this run recorded.
#      A stacked batch was gated on the commit `main` WOULD be if the batches
#      ahead of it passed and landed. If one of their runs is red, cancelled,
#      missing or was run again, that never happened as recorded: this run is
#      VOID and is re-fired on the new stack, even if a retry of the batch
#      ahead later lands the very same commit;
#   3. the members still assemble, on the commit the run was to land on, to
#      the tree the run tested;
#   4. `main` is that commit. For a stacked run: exactly that commit. For a
#      run that was not stacked: that commit, or past it by `Plans/`, `docs/`
#      and `*.md` only (the serial rule; it is not offered to a stacked run).
#
# Usage:
#   REPO=owner/name scripts/batch-land-check.sh RUN_ID
#
# Reads `origin/main` (fetch first; set MAIN_REF to compare another ref).
# Fetches the members' heads from `origin` if they are not here. Needs `gh`.
# Checks out a detached HEAD at the commit to land.
#
# Output (stdout): commit=<the commit to push to main>, tree=<its tree>
#
# Exit codes:
#   0  land it
#   1  the members do not assemble to the run's tree on its "lands on" commit
#   2  usage error
#   3  VOID: re-fire the batch on the current stack; never land this run
#   4  not yet: the batches ahead of this one have not all landed
#   5  this run is not green (red, cancelled, still running)
#   6  no such run, or it has no batch record
#   7  the run's own records disagree (scripts/batch-run-record.sh)
#   8  the checkout is stale: it is not at main's tip, or its origin/main is
#      not GitHub's main. Nothing was checked. (A landing folder left on an
#      old commit runs old batch scripts against an old main, and then fails
#      to assemble a batch that merges cleanly; 2026-12-13.) The message says
#      what to run. With MAIN_REF set, only the first half applies: the
#      checkout must be at MAIN_REF.

set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "usage: REPO=owner/name scripts/batch-land-check.sh RUN_ID" >&2
  exit 2
fi
: "${REPO:?REPO is required}"
here="$(dirname "${BASH_SOURCE[0]}")"
run="$1"
main_ref="${MAIN_REF:-origin/main}"

field() { sed -n "s/^$1=//p" <<<"$2"; }

# 0. The checkout this runs in. It must be at main's tip, so that the batch
# scripts it runs are main's, and its main must be GitHub's main, so that
# "has main moved?" is asked of the real main. Say which commit it runs from
# either way.
if ! main_tip="$(git rev-parse --verify --quiet "${main_ref}^{commit}")"; then
  echo "batch-land-check: no such ref: ${main_ref} (fetch first)" >&2
  exit 8
fi
head_commit="$(git rev-parse --verify --quiet 'HEAD^{commit}' || true)"
echo "batch-land-check: running from $(git rev-parse --short "${head_commit:-HEAD}" 2>/dev/null || echo '?') ($(git symbolic-ref --quiet --short HEAD || echo 'detached')); ${main_ref} is $(git rev-parse --short "$main_tip")" >&2
if [[ -z "${MAIN_REF:-}" ]]; then
  if ! remote_tip="$(gh api "repos/${REPO}/git/ref/heads/main" --jq .object.sha 2>/dev/null)" \
      || ! grep -qx '[0-9a-f]\{40\}' <<<"$remote_tip"; then
    echo "batch-land-check: STALE CHECK FAILED. Could not read main's tip from GitHub, so this checkout's ${main_ref} can't be shown to be current. Nothing was checked. Check that gh can reach the repository (gh api repos/${REPO}/git/ref/heads/main) and run this again." >&2
    exit 8
  fi
  if [[ "$remote_tip" != "$main_tip" ]]; then
    echo "batch-land-check: STALE. This checkout's ${main_ref} is $(git rev-parse --short "$main_tip"), but main on GitHub is ${remote_tip:0:9}. Nothing was checked. Run: git fetch origin main && git checkout --detach origin/main" >&2
    exit 8
  fi
fi
if [[ "$head_commit" != "$main_tip" ]]; then
  echo "batch-land-check: STALE. This checkout is at $(git rev-parse --short "${head_commit:-HEAD}" 2>/dev/null || echo '?'), not at ${main_ref} ($(git rev-parse --short "$main_tip")), so the batch scripts it runs are not main's. Nothing was checked. Run: git checkout --detach ${main_ref}" >&2
  exit 8
fi
# Untracked files count: a script nobody committed is not main's either. A
# git status that fails is not read as "no change".
if ! scripts_changed="$(git status --porcelain --untracked-files=all -- scripts/ 2>/dev/null)" \
    || [[ -n "$scripts_changed" ]]; then
  echo "batch-land-check: STALE. scripts/ has uncommitted or untracked files in this checkout, so the batch scripts it runs are not main's. Nothing was checked. See them with: git status -- scripts/ ; put them aside with: git stash push --include-untracked -- scripts/" >&2
  exit 8
fi

status=0
rec="$("$here/batch-run-record.sh" "$run")" || status=$?
if [[ $status -ne 0 ]]; then
  exit "$status"
fi
base="$(field base "$rec")"
stack="$(field stack "$rec")"
stack_runs="$(field stack_runs "$rec")"
lands_on="$(field lands_on "$rec")"
landing="$(field landing "$rec")"
want_tree="$(field tree "$rec")"

# 1. This run.
if [[ "$(field status "$rec")" != completed || "$(field conclusion "$rec")" != success ]]; then
  echo "batch-land-check: run ${run} is not green ($(field status "$rec"), $(field conclusion "$rec")): no merge evidence" >&2
  exit 5
fi

# 2. Every run it is stacked on, as recorded: green, on the recorded attempt,
# and itself stacked on the runs before it in this chain.
read -r -a chain <<<"$stack_runs"
read -r -a groups <<<"$stack"
if [[ ${#chain[@]} -ne ${#groups[@]} ]]; then
  echo "batch-land-check: VOID. Run ${run} records ${#groups[@]} batch(es) ahead but ${#chain[@]} run(s) for them." >&2
  exit 3
fi
before=""
for i in "${!chain[@]}"; do
  ahead="${chain[$i]%%.*}"
  want_attempt="${chain[$i]##*.}"
  status=0
  arec="$("$here/batch-run-record.sh" "$ahead" 2>/dev/null)" || status=$?
  if [[ $status -ne 0 ]]; then
    echo "batch-land-check: VOID. Run ${ahead}, which gates the batch ahead (${groups[$i]}), is missing, has no record, or has records that disagree. Re-fire run ${run}'s batch on the current stack." >&2
    exit 3
  fi
  a_state="$(field status "$arec"), $(field conclusion "$arec"), attempt $(field attempt "$arec")"
  if [[ "$(field status "$arec")" != completed || "$(field conclusion "$arec")" != success \
        || "$(field attempt "$arec")" != "$want_attempt" ]]; then
    echo "batch-land-check: VOID. Run ${ahead}, which gates the batch ahead (${groups[$i]}), is not green on attempt ${want_attempt} (${a_state}). A red, cancelled or re-run batch voids every run stacked on it. Re-fire run ${run}'s batch on the current stack." >&2
    exit 3
  fi
  if [[ "$(field landing "$arec")" != "${groups[$i]//+/ }" || "$(field stack_runs "$arec")" != "$before" ]]; then
    echo "batch-land-check: VOID. Run ${ahead} did not gate the batch ${groups[$i]} on the runs before it in this stack." >&2
    exit 3
  fi
  before="${before:+$before }${chain[$i]}"
done

# The commits: the base and main, the stack's heads and this batch's.
have() { git cat-file -e "$1^{commit}" 2>/dev/null; }
need() { have "$1" || git fetch --quiet --no-tags origin "$1" 2>/dev/null || true; }
if ! have "$main_ref"; then
  echo "batch-land-check: no ${main_ref} here (fetch main first)" >&2
  exit 2
fi
main="$(git rev-parse "${main_ref}^{commit}")"
entries=()
for group in "${groups[@]}"; do
  entry=""
  for pair in ${group//+/ }; do
    need "${pair##*:}"
    entry="${entry:+$entry+}${pair##*:}"
  done
  entries+=("$entry")
done
heads=()
for pair in $landing; do
  need "${pair##*:}"
  heads+=("${pair##*:}")
done
need "$base"
if [[ ${#heads[@]} -eq 0 ]]; then
  echo "batch-land-check: run ${run} records no members" >&2
  exit 6
fi

# 3. The run's own tree, rebuilt from its record.
status=0
built="$("$here/batch-stack.sh" "$base" "${entries[@]}" | sed -n 's/^commit=//p')" || status=$?
if [[ $status -ne 0 || "$built" != "$lands_on" ]]; then
  echo "batch-land-check: run ${run}'s stack does not assemble to its recorded ${lands_on}" >&2
  exit 1
fi
status=0
out="$("$here/batch-assemble.sh" "$lands_on" "${heads[@]}")" || status=$?
if [[ $status -ne 0 ]]; then
  exit 1
fi
tree="$(sed -n 's/^tree=//p' <<<"$out")"
commit="$(sed -n 's/^commit=//p' <<<"$out")"
if [[ "$tree" != "$want_tree" ]]; then
  echo "batch-land-check: run ${run}'s members on ${lands_on} give tree ${tree}, not its recorded ${want_tree}" >&2
  exit 1
fi

# 4. Is main the commit the run was to land on?
if [[ "$main" != "$lands_on" ]]; then
  if git merge-base --is-ancestor "$main" "$lands_on"; then
    echo "batch-land-check: NOT YET. main is ${main}; run ${run}'s batch lands on ${lands_on}, which is main after the batches ahead of it. Land those first." >&2
    exit 4
  fi
  if [[ ${#groups[@]} -gt 0 ]]; then
    echo "batch-land-check: VOID. main is ${main}, not ${lands_on}. A stacked batch lands on exactly the commit it was gated on; main has something else (a batch ahead changed, or a commit landed in between, docs included). Re-fire run ${run}'s batch on the current stack." >&2
    exit 3
  fi
  # Not stacked: the serial rule. main may be past the base by docs only.
  code_differs() { ! git diff --quiet "$1" "$2" -- . ':!Plans' ':!docs' ':!*.md'; }
  if ! git merge-base --is-ancestor "$lands_on" "$main" || code_differs "$lands_on" "$main"; then
    echo "batch-land-check: VOID. main is ${main}, which is not run ${run}'s base ${lands_on} plus docs only. Re-fire the batch on main." >&2
    exit 3
  fi
  status=0
  out="$("$here/batch-assemble.sh" "$main" "${heads[@]}")" || status=$?
  if [[ $status -ne 0 ]]; then
    exit 1
  fi
  tree="$(sed -n 's/^tree=//p' <<<"$out")"
  commit="$(sed -n 's/^commit=//p' <<<"$out")"
  if code_differs "$want_tree" "$tree"; then
    echo "batch-land-check: VOID. On main ${main} the members give a tree that differs from the run's outside docs." >&2
    exit 3
  fi
  echo "batch-land-check: not stacked, and main is past ${lands_on} by docs only; assembled on main ${main}" >&2
fi

echo "batch-land-check: land ${commit} (run ${run})" >&2
echo "commit=${commit}"
echo "tree=${tree}"
