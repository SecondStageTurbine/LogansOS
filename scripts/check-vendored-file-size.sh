#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# OT-61 S0: no file under third_party/ may be larger than a limit (default
# 50 MiB). GitHub warns on a pushed file over 50 MiB and refuses one over
# 100 MiB, so a vendored file past the limit fails here, before a push of a
# bigger one is refused. Prints the ten largest files either way.
#
# Usage: scripts/check-vendored-file-size.sh [limit-MiB]
set -euo pipefail

limit_mib="${1:-50}"
limit=$((limit_mib * 1024 * 1024))
root="$(cd "$(dirname "$0")/.." && pwd)"

echo "The ten largest files under third_party/:"
# awk, not head, takes the first ten: head closing the pipe early would make
# sort fail with SIGPIPE under pipefail.
find "$root/third_party" -type f -printf '%s %P\n' | sort -rn |
  awk 'NR <= 10 { printf "  %6.1f MiB  third_party/%s\n", $1 / 1048576, $2 }'

over=$(find "$root/third_party" -type f -size +"${limit}"c -printf 'third_party/%P\n')
if [ -n "$over" ]; then
  echo "ERROR: files over ${limit_mib} MiB:"
  echo "$over" | sed 's/^/  /'
  exit 1
fi
echo "OK: no file under third_party/ is over ${limit_mib} MiB"
