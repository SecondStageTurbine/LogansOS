#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# landing-board.sh — where every open PR stands for landing, on one screen.
#
# For each open PR it prints the head SHA, whether a full-tier CI run is
# green on exactly that SHA, and which relays in Plans/RELAY-QUEUE.md name
# that SHA (alone or as the end of a range), split into those with a
# RETURNED note and those without. It answers "is this head gated, and has
# the review of this head come back?" without opening each PR.
#
# It reads GitHub through `gh api` REST only (no GraphQL, no `gh pr`), and
# the queue from a git ref that is already here. It changes nothing.
#
# Usage:
#   REPO=owner/name scripts/landing-board.sh [--ref REF] [--queue FILE] [--pr N]...
#
#   --ref REF     the ref whose Plans/RELAY-QUEUE.md is read (default: origin/main)
#   --queue FILE  read this file as the queue instead
#   --pr N        only this PR (may be repeated); it must be open
#
# Output (stdout), one line per open PR, lowest number first, tab-separated:
#   #<pr>  <head, 9 characters>  <full tier>  returned: <relays>  open: <relays>  <branch>
#
# <full tier> is the state of CI on that exact head:
#   green <run>     a completed, successful CI run with all eight
#                   `QEMU Integration Tests (shard i/8)` jobs passed
#   running <run>   no such run yet, and a CI run on the head is not finished
#   quick <run>     the newest successful CI run passed only the quick tier
#                   (`QEMU smoke (quick tier)`): not full-tier evidence
#   red <run>       the newest CI run on the head finished and did not pass
#   none            no CI run on the head
# A green PR run is the member's own evidence; whether the PR may share a
# batch, and its landing run, are scripts/batch-plan.sh's to say.
#
# <relays> are relay numbers, or `-`. A relay names the head when its queue
# line holds a hex string of 7 or more characters that the head SHA starts
# with (so `a1b2c3d..e4f5a6b` names the head e4f5a6b...). Only a commit
# reference counts: a hex string that is part of a branch name or a path
# (next to `/`, `-`, `_` or a file's dot), or that is the PR's own branch
# name, names no commit and is not matched. A relay is
# "returned" when its line has a RETURNED note (`**RETURNED` or
# `RETURNED <yyyy-mm-dd>`), and "open" otherwise.
#
# Exit codes:
#   0  the board was printed
#   2  usage error, or GitHub, the ref or the queue can't be read

set -euo pipefail

usage() {
  echo "usage: REPO=owner/name scripts/landing-board.sh [--ref REF] [--queue FILE] [--pr N]..." >&2
  exit 2
}
ref="origin/main"
queue=""
only=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --ref) [[ $# -ge 2 ]] || usage; ref="$2"; shift 2 ;;
    --queue) [[ $# -ge 2 ]] || usage; queue="$2"; shift 2 ;;
    --pr) [[ $# -ge 2 ]] && grep -qx '[0-9]\+' <<<"$2" || usage; only+=("$2"); shift 2 ;;
    *) usage ;;
  esac
done
: "${REPO:?REPO is required (owner/name)}"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
if [[ -n "$queue" ]]; then
  if [[ ! -r "$queue" ]]; then
    echo "landing-board: can't read ${queue}" >&2
    exit 2
  fi
  cp "$queue" "$tmp/queue"
elif ! git show "${ref}:Plans/RELAY-QUEUE.md" >"$tmp/queue" 2>/dev/null; then
  echo "landing-board: ${ref} has no Plans/RELAY-QUEUE.md" >&2
  exit 2
fi

# Every relay line's hex strings, one `id<TAB>returned|open<TAB>hex` per line.
awk '
  !/^(WITHDRAWN[^|]* )?(RELAY|NOTE) [0-9]+ \|/ { next }
  {
    head = $0; sub(/ \|.*/, "", head); id = head; sub(/.* /, "", id)
    state = ($0 ~ /\*\*RETURNED|RETURNED 20[0-9][0-9]-[0-9][0-9]-[0-9][0-9]/) ? "returned" : "open"
    rest = $0
    while (match(rest, /[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]+/)) {
      hex = substr(rest, RSTART, RLENGTH)
      before = (RSTART > 1) ? substr(rest, RSTART - 1, 1) : ""
      after = substr(rest, RSTART + RLENGTH, 1)
      before2 = (RSTART > 2) ? substr(rest, RSTART - 2, 2) : before
      after2 = substr(rest, RSTART + RLENGTH, 2)
      after3 = substr(rest, RSTART + RLENGTH + 1, 1)
      rest = substr(rest, RSTART + RLENGTH)
      # A commit reference only: a whole token, not the tail of a word or a
      # longer number, and not a piece of a branch name or a path
      # (`seat/deadbeef`, `fix-deadbeef-x`, `deadbeef.md`).
      if (before ~ /[A-Za-z0-9_\/-]/ || after ~ /[A-Za-z0-9_\/-]/) continue
      # A dot beside it is the `..` of a range or the end of a sentence,
      # never the dot of a file name.
      if (before == "." && before2 != "..") continue
      if (after == "." && after2 != ".." && after3 ~ /[A-Za-z0-9_]/) continue
      if (length(hex) <= 40) print id "\t" state "\t" hex
    }
  }' "$tmp/queue" >"$tmp/relay-shas"

# relays_on STATE HEAD_SHA BRANCH: the relays in that state that name the
# head. A hex string that is the PR's own branch name (or its last part)
# names the branch, not a commit, even if the head happens to start with it.
relays_on() {
  awk -F'\t' -v state="$1" -v head="$2" -v branch="$3" '
    BEGIN { leaf = branch; sub(/.*\//, "", leaf) }
    $3 == branch || $3 == leaf { next }
    $2 == state && index(head, $3) == 1 && !seen[$1]++ { out = out (out == "" ? "" : ",") $1 }
    END { print (out == "" ? "-" : out) }' "$tmp/relay-shas"
}

# full_tier HEAD_SHA: the state of CI on that head (see the header).
full_tier() {
  local sha="$1" runs id status conclusion passed verdict=""
  if ! runs="$(gh api "repos/${REPO}/actions/runs?head_sha=${sha}&per_page=100" \
      --jq '.workflow_runs[] | select(.name == "CI") | [(.id | tostring), .status, (.conclusion // "none")] | @tsv')"; then
    echo "landing-board: can't list the runs on ${sha}" >&2
    return 1
  fi
  [[ -n "$runs" ]] || { echo none; return 0; }
  # GitHub lists runs newest first. A green full tier anywhere wins; failing
  # that, the first run that is still going; failing that, the newest run.
  while IFS=$'\t' read -r id status conclusion; do
    if [[ "$status" != completed ]]; then
      [[ "$verdict" == running* ]] || verdict="running ${id}"
      continue
    fi
    if [[ "$conclusion" != success ]]; then
      [[ -n "$verdict" ]] || verdict="red ${id}"
      continue
    fi
    if ! passed="$(gh api "repos/${REPO}/actions/runs/${id}/jobs?per_page=100" \
        --jq '.jobs[] | select(.conclusion == "success") | .name')"; then
      echo "landing-board: can't list the jobs of run ${id}" >&2
      return 1
    fi
    if [[ "$(grep -cx 'QEMU Integration Tests (shard [1-8]/8)' <<<"$(sort -u <<<"$passed")" || true)" -eq 8 ]]; then
      echo "green ${id}"
      return 0
    fi
    [[ -n "$verdict" ]] || verdict="quick ${id}"
  done <<<"$runs"
  echo "$verdict"
}

# Open PRs, a page at a time (`--paginate` can stop after the first page).
: >"$tmp/pulls"
page=1
while :; do
  if ! got="$(gh api "repos/${REPO}/pulls?state=open&per_page=100&page=${page}" \
      --jq '.[] | [(.number | tostring), .head.sha, .head.ref] | @tsv')"; then
    echo "landing-board: can't list the open PRs of ${REPO}" >&2
    exit 2
  fi
  [[ -n "$got" ]] || break
  printf '%s\n' "$got" >>"$tmp/pulls"
  [[ "$(wc -l <<<"$got")" -eq 100 ]] || break
  page=$((page + 1))
done

for pr in "${only[@]}"; do
  if ! grep -q "^${pr}"$'\t' "$tmp/pulls"; then
    echo "landing-board: #${pr} is not an open PR" >&2
    exit 2
  fi
done

# Build the whole board before printing any of it: a board that stops part
# way through would read as "the other PRs are not open".
sort -n "$tmp/pulls" >"$tmp/sorted"
: >"$tmp/board"
while IFS=$'\t' read -r pr sha branch; do
  if [[ ${#only[@]} -gt 0 ]] && ! printf '%s\n' "${only[@]}" | grep -qx "$pr"; then
    continue
  fi
  if ! grep -qx '[0-9a-f]\{40\}' <<<"$sha"; then
    echo "landing-board: #${pr} has no usable head SHA" >&2
    exit 2
  fi
  tier="$(full_tier "$sha")" || exit 2
  printf '#%s\t%s\t%s\treturned: %s\topen: %s\t%s\n' \
    "$pr" "${sha:0:9}" "$tier" "$(relays_on returned "$sha" "$branch")" "$(relays_on open "$sha" "$branch")" "$branch" >>"$tmp/board"
done <"$tmp/sorted"
cat "$tmp/board"
