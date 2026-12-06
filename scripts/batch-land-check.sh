#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# batch-land-check.sh — the check before a batch lands (OT-58, CLAUDE.md "The
# tiered gate", Landing). A batch run is merge evidence for one tree: the
# commit it was planned to land on, plus its members. This script confirms
# that `main` is that commit now and that the members still assemble to the
# tree the run tested, and prints the commit to push.
#
# It is what makes a stacked batch safe. A stacked batch was gated on the
# commit `main` WILL be once the batches ahead of it land. If one of those was
# bounced, changed or reordered, `main` is some other commit and the run
# tested a tree that will never exist: the run is VOID and is re-fired on the
# new stack. A void run is never landed.
#
# Usage:
#   scripts/batch-land-check.sh LANDS_ON TREE HEAD_SHA [HEAD_SHA ...]
#
#   LANDS_ON   the batch report's "lands on" commit (for a batch that was not
#              stacked, its base)
#   TREE       the batch report's tree
#   HEAD_SHA   the members' heads, in landing order
#
# Reads `origin/main` (fetch first; set MAIN_REF to compare another ref).
# Checks out a detached HEAD at the commit to land.
#
# Output (stdout): commit=<the commit to push to main>, tree=<its tree>
#
# Exit codes:
#   0  land it: main is LANDS_ON (or is past it by Plans/, docs/ and *.md
#      only), and the members assemble to TREE
#   1  the members do not assemble to TREE on LANDS_ON: not the run's batch
#   2  usage error, or an unknown SHA
#   3  VOID: main is not LANDS_ON and never will be; re-fire the batch
#   4  not yet: the batches ahead of this one have not all landed

set -euo pipefail

if [[ $# -lt 3 ]]; then
  echo "usage: scripts/batch-land-check.sh LANDS_ON TREE HEAD_SHA [HEAD_SHA ...]" >&2
  exit 2
fi

here="$(dirname "${BASH_SOURCE[0]}")"
lands_on="$1"
want_tree="$2"
shift 2
main_ref="${MAIN_REF:-origin/main}"

if ! git cat-file -e "${lands_on}^{commit}" 2>/dev/null; then
  echo "batch-land-check: ${lands_on} is not in this repository. If the batches ahead have landed, fetch main; if not, it is not time to land this one (scripts/batch-stack.sh builds the commit)." >&2
  exit 2
fi
for sha in "$main_ref" "$@"; do
  if ! git cat-file -e "${sha}^{commit}" 2>/dev/null; then
    echo "batch-land-check: unknown commit ${sha} (fetch it first)" >&2
    exit 2
  fi
done
lands_on="$(git rev-parse "${lands_on}^{commit}")"
main="$(git rev-parse "${main_ref}^{commit}")"

# Everything outside Plans/, docs/ and *.md: the part of a tree a gate tests.
code_differs() {
  ! git diff --quiet "$1" "$2" -- . ':!Plans' ':!docs' ':!*.md'
}

# 1. The run's own tree, rebuilt.
status=0
out="$("$here/batch-assemble.sh" "$lands_on" "$@")" || status=$?
if [[ $status -ne 0 ]]; then
  exit 1
fi
tree="$(sed -n 's/^tree=//p' <<<"$out")"
commit="$(sed -n 's/^commit=//p' <<<"$out")"
if [[ "$tree" != "$want_tree" ]]; then
  echo "batch-land-check: these members on ${lands_on} give tree ${tree}, not the run's ${want_tree}" >&2
  exit 1
fi

# 2. Is main the commit the run was planned to land on?
if [[ "$main" != "$lands_on" ]]; then
  if git merge-base --is-ancestor "$main" "$lands_on"; then
    echo "batch-land-check: NOT YET. main is ${main}; this batch lands on ${lands_on}, which is main after the batches ahead of it. Land those first." >&2
    exit 4
  fi
  if ! git merge-base --is-ancestor "$lands_on" "$main" || code_differs "$lands_on" "$main"; then
    echo "batch-land-check: VOID. main is ${main}, not ${lands_on}: a batch ahead of this one was bounced, changed or reordered, or other code landed. This run tested a tree that main will never be. Re-fire the batch on the current stack; do not land it." >&2
    exit 3
  fi
  # main moved past LANDS_ON by docs only: assemble on main and check that the
  # result still equals the run's tree outside docs.
  status=0
  out="$("$here/batch-assemble.sh" "$main" "$@")" || status=$?
  if [[ $status -ne 0 ]]; then
    exit 1
  fi
  tree="$(sed -n 's/^tree=//p' <<<"$out")"
  commit="$(sed -n 's/^commit=//p' <<<"$out")"
  if code_differs "$want_tree" "$tree"; then
    echo "batch-land-check: VOID. On main ${main} the members give a tree that differs from the run's outside docs." >&2
    exit 3
  fi
  echo "batch-land-check: main is past ${lands_on} by docs only; assembled on main ${main}" >&2
fi

echo "batch-land-check: land ${commit}" >&2
echo "commit=${commit}"
echo "tree=${tree}"
