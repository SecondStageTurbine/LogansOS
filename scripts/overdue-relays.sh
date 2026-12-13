#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# overdue-relays.sh — the relays that were queued long ago and never came
# back. A relay the runner gave up on (three tries) says so only in the
# runner's own log on the box; this reads it off the queue instead.
#
# It is check 6 of scripts/relay-queue-lint.sh, which the lint leaves off
# unless asked (a lint must not go red just because time passed), run here
# and printed on its own: a RELAY
# line that has been in Plans/RELAY-QUEUE.md for more than --stale-hours
# (default 12) with no RETURNED and no WITHDRAWN note. Read-only, no
# network: fetch first.
#
# Usage:
#   scripts/overdue-relays.sh [--ref REF] [--from ID] [--stale-hours N] [--now EPOCH]
#
# Output (stdout): a heading, then one line per overdue relay, oldest first
# in queue order. Nothing when there are none.
#
# Exit codes: 0 none overdue; 1 at least one; 2 usage error or unreadable ref.

set -euo pipefail
here="$(dirname "${BASH_SOURCE[0]}")"
status=0
out="$("$here/relay-queue-lint.sh" --overdue "$@" 2>/dev/null)" || status=$?
if [[ $status -ge 2 ]]; then
  "$here/relay-queue-lint.sh" --overdue "$@" >/dev/null || exit $?
fi
if [[ -n "$out" ]]; then
  echo "overdue relays:"
  printf '%s\n' "$out"
  exit 1
fi
exit 0
