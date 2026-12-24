#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# relay-queue-lint.sh — check Plans/RELAY-QUEUE.md against what is on main.
#
# The PM appends one line per relay; reviewers have been sent to a dispatch
# file that is not there, and a RETURN has sat on main unnoticed because its
# line was never marked. This reads the queue and reports:
#
#   1. a relay line whose dispatch path is not on main (or that has none);
#   2. a relay whose RETURN file is on main but whose line has no RETURNED note;
#   3. a relay number used on more than one RELAY line (a WITHDRAWN one
#      counts; a NOTE line with a relay's number does not);
#   4. a RETURNED note whose RETURN file is not on main.
#   5. for relays numbered 786 or higher: a dispatch path that is neither
#      the standing file (Plans/DISPATCH-standing-review-relay.md) nor a
#      dispatch file whose text mentions the relay's number. Relay lines
#      used to be pointed at an older, unrelated dispatch file; the standing
#      file replaced that practice at relay 786, and older relays are not
#      checked. "Mentions" is the number as a whole number anywhere in the
#      file, so a number inside a longer one (a date, a SHA) does not count.
#
# A relay line is one that starts `RELAY <id> |`, `NOTE <id> |` or
# `WITHDRAWN ... RELAY <id> |`. Its dispatch path is the first `|` field that
# is a bare `.md` path. Its RETURN file is the path its text names as
# RETURN `<path>.md` (the word RETURN, then the path in backticks); a RETURN
# path the line only cites elsewhere, such as an earlier relay's, is not its
# own. A RETURNED note is the bold marker and a date, `**RETURNED <yyyy-mm-dd>`,
# or the undated form eleven older lines use, `**RETURNED:**`. The word, or
# the bare marker, in a relay's task text is not one (relay 804's line
# describes this lint and holds both). A line with a RETURNED note
# that names no RETURN file can't be checked for 4 and is not reported.
#
# Read-only, no network: it reads the queue and the list of files from a git
# ref that is already here. Fetch first if you want it current.
#
# Usage:
#   scripts/relay-queue-lint.sh [--ref REF] [--from ID] [--queue FILE]
#
#   --ref REF     the ref that stands for main (default: origin/main)
#   --from ID     only report relays numbered ID or higher. Lines older than
#                 the RETURNED-note convention (before about 414) have banked
#                 RETURNs and no note; duplicates are reported for every id.
#   --queue FILE  read this file as the queue instead of REF's
#                 Plans/RELAY-QUEUE.md (files are still looked up in REF)
#
# Output (stdout): one line per finding, `relay <id>: <reason>`, in queue
# order, then a count on stderr.
#
# Exit codes:
#   0  no finding
#   1  at least one finding
#   2  usage error, or the ref or the queue can't be read

set -euo pipefail

ref="origin/main"
from=0
queue=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --ref) ref="${2:?--ref needs a ref}"; shift 2 ;;
    --from) from="${2:?--from needs a relay number}"; shift 2 ;;
    --queue) queue="${2:?--queue needs a file}"; shift 2 ;;
    *) echo "usage: scripts/relay-queue-lint.sh [--ref REF] [--from ID] [--queue FILE]" >&2; exit 2 ;;
  esac
done
if ! grep -qx '[0-9]\+' <<<"$from"; then
  echo "relay-queue-lint: --from takes a relay number" >&2
  exit 2
fi
if ! git rev-parse --verify --quiet "${ref}^{commit}" >/dev/null; then
  echo "relay-queue-lint: no such ref: ${ref}" >&2
  exit 2
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
git ls-tree -r --name-only "$ref" >"$tmp/files"
if [[ -n "$queue" ]]; then
  if [[ ! -r "$queue" ]]; then
    echo "relay-queue-lint: can't read ${queue}" >&2
    exit 2
  fi
  cp "$queue" "$tmp/queue"
elif ! git show "${ref}:Plans/RELAY-QUEUE.md" >"$tmp/queue" 2>/dev/null; then
  echo "relay-queue-lint: ${ref} has no Plans/RELAY-QUEUE.md" >&2
  exit 2
fi

# 5. Which dispatch files mention which relay numbers, for relays from
# STANDING_FROM on. awk can't read a file out of a ref, so list here the
# `id<TAB>path` pairs whose dispatch file (on main) does not mention the id.
STANDING="Plans/DISPATCH-standing-review-relay.md"
STANDING_FROM=786
: >"$tmp/unrelated"
while IFS=$'\t' read -r id path; do
  [[ "$path" == "$STANDING" ]] && continue
  grep -Fxq "$path" "$tmp/files" || continue # not on main: check 1 reports it
  if ! git show "${ref}:${path}" 2>/dev/null | grep -Eq "(^|[^0-9])${id}([^0-9]|\$)"; then
    printf '%s\t%s\n' "$id" "$path" >>"$tmp/unrelated"
  fi
done < <(awk -v first="$STANDING_FROM" '
  /^(WITHDRAWN[^|]* )?(RELAY|NOTE) [0-9]+ \|/ {
    head = $0; sub(/ \|.*/, "", head); id = head; sub(/.* /, "", id)
    if (id + 0 < first + 0) next
    fields = split($0, f, /[ \t]*\|[ \t]*/)
    for (i = 2; i <= fields && i <= 6; i++)
      if (f[i] ~ /^[A-Za-z0-9_.\/-]+\.md$/) { print id "\t" f[i]; break }
  }' "$tmp/queue")

status=0
awk -v from="$from" -v unrelated_file="$tmp/unrelated" '
  BEGIN {
    while ((getline line < unrelated_file) > 0) {
      split(line, u, "\t"); unrelated[u[1] "\t" u[2]] = 1
    }
  }
  FNR == NR { on_main[$0] = 1; next }
  !/^(WITHDRAWN[^|]* )?(RELAY|NOTE) [0-9]+ \|/ { next }
  {
    head = $0
    sub(/ \|.*/, "", head)          # "... RELAY 123"
    id = head
    sub(/.* /, "", id)
    order[++n] = id
    # A NOTE line is a note about a relay, often one with its own RELAY
    # line, so it does not count toward a duplicated number.
    if (head !~ /^NOTE /) lines[id]++
    if (id + 0 < from + 0) next

    # 1. The dispatch path: the first field that is a bare .md path.
    fields = split($0, f, /[ \t]*\|[ \t]*/)
    dispatch = ""
    for (i = 2; i <= fields && i <= 6; i++) {
      if (f[i] ~ /^[A-Za-z0-9_.\/-]+\.md$/) { dispatch = f[i]; break }
    }
    if (dispatch == "") {
      found[id] = found[id] "relay " id ": no dispatch path on its line\n"
    } else if (!(dispatch in on_main)) {
      found[id] = found[id] "relay " id ": dispatch path is not on main: " dispatch "\n"
    } else if ((id "\t" dispatch) in unrelated) {
      # 5. Not the standing file, and it does not mention this relay.
      found[id] = found[id] "relay " id ": dispatch file is not the standing file and does not mention relay " id ": " dispatch "\n"
    }

    # Its own RETURN files: RETURN `<path>.md`.
    rest = $0
    named = 0; present = 0; missing = ""; have = ""
    while (match(rest, /RETURN[ a-z:]*`[^`|]+\.md`/)) {
      path = substr(rest, RSTART, RLENGTH)
      rest = substr(rest, RSTART + RLENGTH)
      sub(/^[^`]*`/, "", path)
      sub(/`$/, "", path)
      named++
      if (path in on_main) { present++; have = have (have == "" ? "" : ", ") path }
      else missing = missing (missing == "" ? "" : ", ") path
    }
    returned = ($0 ~ /\*\*RETURNED( 20[0-9][0-9]-[0-9][0-9]-[0-9][0-9]|:\*\*)/)
    # 2. Banked, but the line does not say so.
    if (present > 0 && !returned)
      found[id] = found[id] "relay " id ": RETURN file is on main but the line has no RETURNED note: " have "\n"
    # 4. Marked RETURNED, but its RETURN file is not there.
    if (returned && named > 0 && present == 0)
      found[id] = found[id] "relay " id ": RETURNED note, but its RETURN file is not on main: " missing "\n"
  }
  END {
    for (k = 1; k <= n; k++) {
      id = order[k]
      if (done[id]++) continue
      # 3. The number is used on more than one line.
      if (lines[id] > 1)
        found[id] = found[id] "relay " id ": the number is on " lines[id] " lines\n"
      printf "%s", found[id]
    }
  }
' "$tmp/files" "$tmp/queue" >"$tmp/out"

cat "$tmp/out"
count="$(wc -l <"$tmp/out" | tr -d ' ')"
if [[ "$count" -gt 0 ]]; then
  echo "relay-queue-lint: ${count} finding(s) in ${queue:-${ref}:Plans/RELAY-QUEUE.md}" >&2
  status=1
else
  echo "relay-queue-lint: no findings" >&2
fi
exit "$status"
