#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# batch-run-record.sh — read one batch run's record (OT-58 stacked batches,
# CLAUDE.md "The tiered gate").
#
# A batch run's plan job writes what it gated as a `batch-record` notice on
# the run: the base, the stack and the runs that gate it, the commit the
# batch lands on, its own members and the tree. `batch-plan.sh` reads the
# records of the runs a new batch is stacked on, and `batch-land-check.sh`
# reads them again when a batch lands. So a run's place in a stack is taken
# from the run itself, never from what someone typed.
#
# A record counts only from a `CI` run dispatched on `main` at a commit that
# is on `main`: a dispatch on any other branch runs that branch's workflow,
# which could write any record.
#
# Usage:
#   REPO=owner/name scripts/batch-run-record.sh RUN_ID
#
# Reads `origin/main` (set MAIN_REF to use another ref). Needs `gh`.
#
# Output (stdout, `key=value`):
#   run=, attempt=, status=, conclusion=   the run, as GitHub has it now
#   base=, stack=, stack_runs=, lands_on=, landing=, tree=   its record
#
# Exit codes:
#   0  the run exists, is a batch dispatch on main, and has a record
#   2  usage error
#   6  no such run, or it is not a CI dispatch on main, or it has no record
#      (a bisect leg has none; a run whose plan job has not finished has none
#      yet)
#   7  the run's attempts or plan jobs carry records that disagree

set -euo pipefail

if [[ $# -ne 1 ]] || ! grep -qx '[0-9]\+' <<<"$1"; then
  echo "usage: REPO=owner/name scripts/batch-run-record.sh RUN_ID" >&2
  exit 2
fi
: "${REPO:?REPO is required}"
run="$1"
main_ref="${MAIN_REF:-origin/main}"

if ! meta="$(gh api "repos/${REPO}/actions/runs/${run}" \
    --jq '[.status, (.conclusion // "none"), .event, .head_branch, .head_sha, (.run_attempt | tostring), .path] | @tsv' 2>/dev/null)" \
    || [[ -z "$meta" ]]; then
  echo "batch-run-record: run ${run} is missing" >&2
  exit 6
fi
IFS=$'\t' read -r status conclusion event branch sha attempt path <<<"$meta"
if ! grep -qx '[1-9][0-9]*' <<<"$attempt"; then
  echo "batch-run-record: run ${run}: bad attempt number" >&2
  exit 6
fi
if [[ "$event" != workflow_dispatch || "$branch" != main || "$path" != .github/workflows/ci.yml ]]; then
  echo "batch-run-record: run ${run} is not a CI dispatch on main (${event} on ${branch}, ${path})" >&2
  exit 6
fi
if ! git merge-base --is-ancestor "$sha" "$main_ref" 2>/dev/null; then
  echo "batch-run-record: run ${run} ran the workflow at ${sha}, which is not on main" >&2
  exit 6
fi

# The record is on the plan job of an attempt in which that job ran.
# Re-running only the failed jobs gives the run a new attempt whose plan job
# is a copy of the old one, with a new id and no notices, so read every
# attempt's plan job. (`attempt=` below stays the run's current attempt: a run
# that was run again in any way still voids the runs stacked on its earlier
# one.) Every record found must be the same one: if two attempts, two plan
# jobs or two notices disagree, nothing says which of them the run's jobs
# tested, and the run has no usable record.
records=""
n=1
while [[ "$n" -le "$attempt" ]]; do
  jobs="$(gh api "repos/${REPO}/actions/runs/${run}/attempts/${n}/jobs?per_page=100" \
    --jq '.jobs[] | select(.name == "Nightly Skip Check") | .id' 2>/dev/null || true)"
  for job in $jobs; do
    found="$(gh api "repos/${REPO}/check-runs/${job}/annotations?per_page=100" \
      --jq '.[] | select(.title == "batch-record") | .message' 2>/dev/null | grep '^v1|' || true)"
    if [[ -n "$found" ]]; then records="${records}${found}"$'\n'; fi
  done
  n=$((n + 1))
done
records="$(sort -u <<<"$records" | sed '/^$/d')"
if [[ -z "$records" ]]; then
  echo "batch-run-record: run ${run} has no batch record (not a batch, a bisect leg, or its plan job has not finished)" >&2
  exit 6
fi
if [[ "$(wc -l <<<"$records")" -ne 1 ]]; then
  echo "batch-run-record: run ${run} has conflicting batch records across its attempts and plan jobs; none is used:" >&2
  sed 's/^/  /' <<<"$records" >&2
  exit 7
fi
record="$records"

echo "run=${run}"
echo "attempt=${attempt}"
echo "status=${status}"
echo "conclusion=${conclusion}"
# The record is `v1|key=value|key=value...`; a value never holds `|`.
IFS='|' read -r -a fields <<<"${record#v1|}"
for key in base stack stack_runs lands_on landing tree; do
  val=""
  for f in "${fields[@]}"; do
    if [[ "$f" == "${key}="* ]]; then val="${f#"${key}="}"; fi
  done
  if ! grep -qx '[0-9a-f:+. ]*' <<<"$val"; then
    echo "batch-run-record: run ${run}: bad ${key} in its record" >&2
    exit 6
  fi
  echo "${key}=${val}"
done
