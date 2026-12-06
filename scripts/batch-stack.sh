#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# batch-stack.sh — the commit `main` will be after the batches ahead of this
# one have landed (OT-58 stacked batches, CLAUDE.md "The tiered gate").
#
# The landing queue is serial only because each landing moves `main`. But a
# landing is `scripts/batch-assemble.sh`, which gives the same commit on every
# machine. So the commit `main` will be after earlier batches land is known
# before they land, and a later batch can be gated on it while they still run.
# This script builds that commit: each earlier batch assembled in turn, each
# on the result of the one before, exactly as its landing will make it.
#
# Usage:
#   scripts/batch-stack.sh BASE_SHA [ENTRY ...]
#
# BASE_SHA is on `main`. Each ENTRY is one earlier batch, in landing order:
# one head SHA, or the heads of a shared batch joined with `+` (`A+B`).
# With no ENTRY the stack is the base itself.
#
# Every SHA must already be in the local object store. Checks out a detached
# HEAD at the result.
#
# Output (stdout, `key=value`):
#   commit=<the commit main will be when every entry has landed>
#   tree=<its tree>
#
# Exit codes: as scripts/batch-assemble.sh (1: an entry does not merge
# cleanly; 2: usage error or an unknown SHA).

set -euo pipefail

if [[ $# -lt 1 ]]; then
  echo "usage: scripts/batch-stack.sh BASE_SHA [ENTRY ...]" >&2
  exit 2
fi

here="$(dirname "${BASH_SOURCE[0]}")"
cur="$1"
shift
if ! git cat-file -e "${cur}^{commit}" 2>/dev/null; then
  echo "batch-stack: unknown commit ${cur} (fetch it first)" >&2
  exit 2
fi
cur="$(git rev-parse "${cur}^{commit}")"

n=0
for entry in "$@"; do
  n=$((n + 1))
  IFS='+' read -r -a heads <<<"$entry"
  if [[ ${#heads[@]} -eq 0 ]]; then
    echo "batch-stack: entry ${n} is empty" >&2
    exit 2
  fi
  status=0
  out="$("$here/batch-assemble.sh" "$cur" "${heads[@]}")" || status=$?
  if [[ $status -ne 0 ]]; then
    echo "batch-stack: entry ${n} (${entry}) could not be assembled on the stack so far" >&2
    exit "$status"
  fi
  cur="$(sed -n 's/^commit=//p' <<<"$out")"
done

git -c advice.detachedHead=false checkout --quiet --detach "$cur"
echo "commit=${cur}"
echo "tree=$(git rev-parse "${cur}^{tree}")"
