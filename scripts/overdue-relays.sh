#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# overdue-relays.sh — the relays that were queued long ago and never came
# back, and what the runner says happened to each.
#
# It is check 6 of scripts/relay-queue-lint.sh, which the lint leaves off
# unless asked (a lint must not go red just because time passed), run here
# and printed on its own: a RELAY line that has been in
# Plans/RELAY-QUEUE.md for more than --stale-hours (default 12) with no
# RETURNED and no WITHDRAWN note.
#
# To each line it adds what the runner pushed to its status branch
# (scripts/relay-runner.sh, "Status"): the relay's marker, if there is one,
# and whether the runner for that relay's engine has been heard from in the
# last two hours. If it has not, the line says "runner status unknown": no
# marker then means nothing, because the runner may be down or unable to
# push. It never reads "no marker" as "not given up".
#
# Read-only, no network. Fetch first, the status branch included:
#   git fetch origin main '+refs/heads/runner/status:refs/remotes/origin/runner/status'
#
# Usage:
#   scripts/overdue-relays.sh [--ref REF] [--from ID] [--stale-hours N] [--now EPOCH]
#                             [--status-ref REF]
#
#   --status-ref REF  the runner's status branch (default: origin/runner/status)
#   the other options are relay-queue-lint.sh's
#
# Output (stdout): a heading, then one line per overdue relay in queue order:
#   relay <id>: overdue, queued <h> hours ago (<coder>, <model>, commit <c>) with
#   no RETURNED or WITHDRAWN note; runner: <what the status branch says>
# Nothing when there are none.
#
# Exit codes: 0 none overdue; 1 at least one; 2 usage error or unreadable ref.

set -euo pipefail
here="$(dirname "${BASH_SOURCE[0]}")"
status_ref="origin/runner/status"
now="$(date +%s)"
args=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --status-ref)
      [[ $# -ge 2 && -n "$2" ]] || { echo "usage: scripts/overdue-relays.sh [--status-ref REF] [relay-queue-lint options]" >&2; exit 2; }
      status_ref="$2"; shift 2 ;;
    --now) [[ $# -ge 2 ]] && now="$2"; args+=("$1"); shift; if [[ $# -gt 0 ]]; then args+=("$1"); shift; fi ;;
    *) args+=("$1"); shift ;;
  esac
done

status=0
out="$("$here/relay-queue-lint.sh" --overdue "${args[@]}" 2>/dev/null)" || status=$?
if [[ $status -ge 2 ]]; then
  "$here/relay-queue-lint.sh" --overdue "${args[@]}" >/dev/null || exit $?
fi
[[ -n "$out" ]] || exit 0

have_status=0
if git rev-parse --verify --quiet "${status_ref}^{commit}" >/dev/null; then have_status=1; fi
# The same mapping the runner uses for its ONLY switch.
engine() { case "$1" in Qwen* | qwen* | strata/*) echo qwen ;; DeepSeek* | deepseek*) echo deepseek ;; *) echo codex ;; esac; }
# heard ENGINE: when that engine's runner (or a runner for all engines) last
# wrote its liveness file, as seconds; nothing if never or unreadable.
heard() {
  local f t best=""
  for f in "runners/$1" runners/all; do
    t="$(git show "${status_ref}:${f}" 2>/dev/null | head -n 1)" || continue
    grep -qx '20[0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]Z' <<<"$t" || continue
    t="$(date -u -d "$t" +%s 2>/dev/null)" || continue
    if [[ -z "$best" || "$t" -gt "$best" ]]; then best="$t"; fi
  done
  echo "$best"
}

echo "overdue relays:"
while IFS= read -r line; do
  id="${line#relay }"; id="${id%%:*}"
  model="$(sed -n 's/^[^(]*([^,]*, \([^,]*\), commit .*/\1/p' <<<"$line")"
  eng="$(engine "$model")"
  if [[ $have_status -eq 0 ]]; then
    echo "${line}; runner status unknown (no ${status_ref} here: fetch it)"
    continue
  fi
  said="no marker"
  marker="$(git show "${status_ref}:relays/${id}" 2>/dev/null | head -n 1)" || marker=""
  if grep -Eqx "${id}	(gave-up|done|running)	[0-9]+	[a-z-]+	20[0-9T:Z-]+" <<<"$marker"; then
    IFS=$'\t' read -r _ state tries class when <<<"$marker"
    said="${state}"
    [[ "$class" == "-" ]] || said="${said}, ${class}"
    said="${said}, after ${tries} tries (${when})"
  fi
  last="$(heard "$eng")"
  if [[ -z "$last" ]]; then
    echo "${line}; runner: ${said}; runner status unknown (the ${eng} runner has never been heard from)"
  elif [[ $((now - last)) -gt 7200 ]]; then
    echo "${line}; runner: ${said}; runner status unknown (the ${eng} runner was last heard from $(((now - last) / 3600)) hours ago)"
  else
    echo "${line}; runner: ${said}"
  fi
done <<<"$out"
exit 1
