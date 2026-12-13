#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# batch-plan.sh — the OT-58 batch plan (docs/THINK-2026-11-01-ot58-tiered-gate.md,
# section 2.4), run by CI's plan job for a `batch` dispatch. For each member PR,
# in order:
#   1. resolve its head SHA, once;
#   2. ask `gate-plan` for its tier on its own: `quick`; `full-shared`, which
#      may share a batch with `quick` and other `full-shared` members; or
#      `full-alone`, which may only be a batch of one (a failed plan, or a tier
#      this script doesn't know, is full-alone);
#   3. require it green ON THAT SHA, in the evidence its tier calls for: a
#      completed, successful `CI` run whose `QEMU smoke (quick tier)` job
#      succeeded (quick), or whose eight `QEMU Integration Tests (shard i/8)`
#      jobs all succeeded (full-shared and full-alone: its own run was the full
#      tier). A run
#      created before the suite went from 4 shards to 8 on `main` (RESHARD_AT
#      below) counts with its complete set of four `(shard i/4)` jobs: it ran
#      the same scenarios. A four-shard run created at or after that time, or
#      one whose creation time can't be read, does not count.
#      Never a mix, and never part of either set. Skipped,
#      neutral, cancelled or missing are not green. A smoke run never stands in
#      for a full-tier PR (Dexter #47 item 2.1).
# then assemble the batch tree and print the plan.
#
# A batch holds at most MAX_MEMBERS (4) members, whatever their tiers. Both
# limits count the whole batch, so a bisect leg (PREFIX) of a batch that could
# not be planned is refused too. In a stack, each batch ahead is held to the
# same two limits as its own landing.
#
# A stacked batch (STACK): the batches ahead of this one in the landing queue
# have not landed yet, but what `main` will be once they have is known, because
# a landing is `batch-assemble.sh` and that is deterministic. The plan resolves
# each of them like a member (head, tier, green on that head), builds that
# commit with `batch-stack.sh`, and gates this batch on it. The run is merge
# evidence only if `main` is that commit when this batch lands
# (`batch-land-check.sh`); if a batch ahead is bounced or changes, it is void
# and is re-fired.
#
# A stacked batch also names the run that gates each batch ahead (STACK_RUNS).
# The plan reads each of those runs' own records (`batch-run-record.sh`) and
# requires that it gated exactly that batch, on exactly the commit this plan
# puts under it, on the runs before it in this stack, and that it has not
# already failed. It then writes this batch's record, with that chain of runs
# and their attempts. At landing, `batch-land-check.sh` reads the chain back
# and refuses this run if any run in it is red, cancelled, missing or was run
# again: a red run voids every run stacked on it.
#
# A stacked run is started by the workflow and plan that are on `main` now,
# not the ones `main` will have after the stack. So two things are refused:
#   - a stack member that changes the workflow or the batch scripts
#     (`.github/`, `scripts/batch-*.sh`): nothing is stacked on it; it lands
#     first, and the batches behind it are planned by what it lands;
#   - a batch whose members get another tier from the stack's own `gate-plan`
#     than from main's: the stack changes how they are judged.
#
# Environment:
#   BATCH      space-separated PR numbers, in landing order (required)
#   BASE_SHA   the batch base; default: origin/main
#   STACK      the batches ahead of this one, in landing order: PR numbers,
#              space-separated; a shared batch's PRs joined with `+` (`7+9`)
#   STACK_RUNS the run ID that gates each STACK entry, in the same order
#              (required with STACK, except for a bisect leg)
#   PREFIX     run only the first N members, the stack's first (a bisect leg;
#              0 = the base alone)
#   GH_TOKEN   for the GitHub API (`gh api`)
#   REPO       owner/name
#
# Output (stdout, `key=value`, for $GITHUB_OUTPUT):
#   base=      the base, on main
#   members=   PR:SHA pairs every job merges onto the base, in order: the
#              stack's, then this batch's
#   tree=      the tree that gives, which is the tree main has after this batch
#   stack=     the stack's PR:SHA pairs, a shared batch's joined with `+`
#   lands_on=  the commit main must be when this batch lands: the base, or
#              the stack's commit
#   landing=   this batch's own PR:SHA pairs
#   stack_runs= the chain: each STACK_RUNS entry as `run.attempt`
#   record=    all of the above on one line, for the run's `batch-record`
#              notice (empty for a bisect leg)
# Human-readable detail goes to stderr, and so does every
# `::error::` line: CI writes stdout to a file and stops on the failed exit
# before printing it, so an error on stdout would vanish from the log.

set -euo pipefail

: "${BATCH:?BATCH is required}"
: "${REPO:?REPO is required}"

git fetch --quiet --no-tags origin main
base="${BASE_SHA:-$(git rev-parse origin/main)}"
git fetch --quiet --no-tags origin "$base"
base="$(git rev-parse "${base}^{commit}")"
# The base is `main`, now or earlier: never a feature branch or a typo.
if ! git merge-base --is-ancestor "$base" origin/main; then
  echo "::error::base ${base} is not on main" >&2
  exit 1
fi

# Every PR the jobs merge, the stack's first, with the size of the batch each
# belongs to (its own landing), and that batch's number (0 = this batch).
MAX_MEMBERS=4
prs=()
batch_size=()
batch_no=()
read -r -a stack_groups <<<"${STACK:-}"
n=0
for group in "${stack_groups[@]}"; do
  n=$((n + 1))
  if ! grep -qx '[0-9]\+\(+[0-9]\+\)*' <<<"$group"; then
    echo "::error::stack entry '${group}' is not a PR number, or PR numbers joined with +" >&2
    exit 1
  fi
  IFS='+' read -r -a group_prs <<<"$group"
  if [[ ${#group_prs[@]} -gt $MAX_MEMBERS ]]; then
    echo "::error::a batch holds at most ${MAX_MEMBERS} members; stack entry '${group}' has ${#group_prs[@]}" >&2
    exit 1
  fi
  for pr in "${group_prs[@]}"; do
    prs+=("$pr")
    batch_size+=("${#group_prs[@]}")
    batch_no+=("$n")
  done
done
read -r -a own <<<"$BATCH"
if [[ ${#own[@]} -gt $MAX_MEMBERS ]]; then
  echo "::error::a batch holds at most ${MAX_MEMBERS} members; this one has ${#own[@]}" >&2
  exit 1
fi
for pr in "${own[@]}"; do
  prs+=("$pr")
  batch_size+=("${#own[@]}")
  batch_no+=(0)
done
dup="$(printf '%s\n' "${prs[@]}" | sort | uniq -d | tr '\n' ' ')"
if [[ -n "$dup" ]]; then
  echo "::error::PR(s) named twice across the stack and the batch: ${dup}" >&2
  exit 1
fi
if [[ -n "${PREFIX:-}" ]]; then
  prs=("${prs[@]:0:${PREFIX}}")
fi
echo "batch-plan: base ${base}; stack: ${STACK:-(none)}; members: ${prs[*]:-(none: the base alone)}" >&2

# What a stack member may not change (see the header).
controller=(.github scripts/batch-plan.sh scripts/batch-assemble.sh scripts/batch-stack.sh scripts/batch-land-check.sh scripts/batch-run-record.sh)

# count_jobs REGEX: how many distinct whole lines of stdin match.
count_jobs() { awk -v re="^${1}\$" '$0 ~ re && !seen[$0]++ { n++ } END { print n + 0 }'; }

# tier_of HEAD_SHA: quick, full-shared or full-alone (a failed plan, or a tier
# this script doesn't know, is full-alone).
tier_of() {
  local plan tier=""
  if plan="$(cargo run -q -p xtask -- gate-plan --base "$base" --head "$1" 2>/dev/null)"; then
    tier="$(sed -n 's/^tier=//p' <<<"$plan" | tail -n 1)"
  fi
  [[ "$tier" == quick || "$tier" == full-shared ]] || tier=full-alone
  echo "$tier"
}

# When the 8-shard suite reached `main` (#182, c74f24446: its push run was
# created at this time). A PR run created from then on runs 8 shards.
RESHARD_AT="2026-12-06T03:14:09Z"

members=()
heads=()
tiers=()
for i in "${!prs[@]}"; do
  pr="${prs[$i]}"
  sha="$(gh api "repos/${REPO}/pulls/${pr}" --jq .head.sha)"
  git fetch --quiet --no-tags origin "+refs/pull/${pr}/head:refs/batch/pr-${pr}"

  # 2. The tier gate-plan gives this PR on its own.
  tier="$(tier_of "$sha")"
  if [[ ${batch_no[$i]} -ne 0 ]]; then
    changed="$(git diff --name-only "$(git merge-base "$base" "$sha")" "$sha" -- "${controller[@]}" | tr '\n' ' ')"
    if [[ -n "$changed" ]]; then
      echo "::error::PR #${pr} changes the gate's own workflow or batch scripts (${changed% }): nothing can be stacked on it. Land it first." >&2
      exit 1
    fi
  fi
  if [[ "$tier" == full-alone && ${batch_size[$i]} -gt 1 ]]; then
    echo "::error::PR #${pr} is ${tier} by gate-plan: it can only be gated alone (a batch of one)" >&2
    exit 1
  fi

  # 3. Green on this exact SHA, in the evidence the tier calls for.
  # `want` matches a whole job name; `need` is how many distinct ones.
  if [[ "$tier" == quick ]]; then
    want='QEMU smoke [(]quick tier[)]'
    need=1
    want_old=""
    need_old=0
    what="a passing 'QEMU smoke (quick tier)' job"
  else
    # All 8 shards of today's suite, or all 4 of the suite as it was sharded
    # in a run created before RESHARD_AT (drop the second set once no open PR
    # has such a run).
    want='QEMU Integration Tests [(]shard [1-8]/8[)]'
    need=8
    want_old='QEMU Integration Tests [(]shard [1-4]/4[)]'
    need_old=4
    what="8 passing 'QEMU Integration Tests' shards"
  fi
  green_run=""
  for run in $(gh api --paginate "repos/${REPO}/actions/runs?head_sha=${sha}&per_page=100" \
      --jq '.workflow_runs[] | select(.name == "CI" and .status == "completed" and .conclusion == "success") | .id'); do
    passed="$(gh api --paginate "repos/${REPO}/actions/runs/${run}/jobs?per_page=100" \
      --jq '.jobs[] | select(.conclusion == "success") | .name')"
    if [[ "$(count_jobs "$want" <<<"$passed")" -eq "$need" ]]; then
      green_run="$run"
      break
    fi
    if [[ -n "$want_old" ]] && [[ "$(count_jobs "$want_old" <<<"$passed")" -eq "$need_old" ]]; then
      # The old set counts only for a run created before the reshard. The
      # time is GitHub's, in UTC (`2026-12-06T03:14:09Z`), so the strings
      # compare as times; anything else is not a time we can read.
      created="$(gh api "repos/${REPO}/actions/runs/${run}" --jq .created_at 2>/dev/null || true)"
      if grep -qx '[0-9]\{4\}-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9]Z' <<<"$created" \
         && [[ "$created" < "$RESHARD_AT" ]]; then
        green_run="$run"
        break
      fi
      echo "batch-plan: run ${run} has the four-shard set but was not created before ${RESHARD_AT} (created: ${created:-unreadable}); not counted" >&2
    fi
  done
  if [[ -z "$green_run" ]]; then
    echo "::error::PR #${pr} (${tier}) is not green on its head ${sha}: no successful CI run with ${what}" >&2
    exit 1
  fi
  echo "batch-plan: PR #${pr} @ ${sha}: ${tier}, green in run ${green_run}" >&2

  members+=("${pr}:${sha}")
  heads+=("$sha")
  tiers+=("$tier")
done

here="$(dirname "${BASH_SOURCE[0]}")"
if [[ ${#heads[@]} -eq 0 ]]; then
  tree="$(git rev-parse "${base}^{tree}")"
else
  tree="$("$here/batch-assemble.sh" "$base" "${heads[@]}" | sed -n 's/^tree=//p')"
fi
echo "batch-plan: tree ${tree}" >&2

# The stack's commit: each batch ahead assembled as its own landing. Not for a
# bisect leg, which cuts the list anywhere and is never merge evidence.
stack=""
stack_runs=""
lands_on="$base"
landing=()
if [[ -z "${PREFIX:-}" ]]; then
  entries=()
  stack_pairs=()
  for i in "${!prs[@]}"; do
    n="${batch_no[$i]}"
    if [[ "$n" -eq 0 ]]; then
      landing+=("${members[$i]}")
    elif [[ -n "${entries[$n]:-}" ]]; then
      entries[n]+="+${heads[$i]}"
      stack_pairs[n]+="+${members[$i]}"
    else
      entries[n]="${heads[$i]}"
      stack_pairs[n]="${members[$i]}"
    fi
  done
  if [[ ${#entries[@]} -gt 0 ]]; then
    lands_on="$("$here/batch-stack.sh" "$base" "${entries[@]}" | sed -n 's/^commit=//p')"
    stack="${stack_pairs[*]}"
    # The jobs merge every head onto the base in one pass; the landings merge
    # them batch by batch. Both must give one tree, or the run tests a tree
    # main will not have.
    own_heads=()
    for pair in "${landing[@]}"; do own_heads+=("${pair##*:}"); done
    staged="$("$here/batch-assemble.sh" "$lands_on" "${own_heads[@]}" | sed -n 's/^tree=//p')"
    if [[ "$staged" != "$tree" ]]; then
      echo "::error::landing batch by batch gives tree ${staged}, not the plan's ${tree}" >&2
      exit 1
    fi
    # The tier each of this batch's members gets from the stack's gate-plan.
    git -c advice.detachedHead=false checkout --quiet --detach "$lands_on"
    for i in "${!prs[@]}"; do
      [[ ${batch_no[$i]} -eq 0 ]] || continue
      staged_tier="$(tier_of "${heads[$i]}")"
      if [[ "$staged_tier" != "${tiers[$i]}" ]]; then
        echo "::error::PR #${prs[$i]} is ${tiers[$i]} by main's gate-plan but ${staged_tier} by the stack's: the stack changes how it is judged. Land the stack first." >&2
        exit 1
      fi
    done
    # The runs that gate the batches ahead, each checked against its own
    # record: the batch it gated, the commit under it, the runs before it.
    read -r -a ahead_runs <<<"${STACK_RUNS:-}"
    if [[ ${#ahead_runs[@]} -ne ${#entries[@]} ]]; then
      echo "::error::the stack has ${#entries[@]} batch(es) but stack_runs names ${#ahead_runs[@]} run(s): give the run that gates each, in order" >&2
      exit 1
    fi
    field() { sed -n "s/^$1=//p" <<<"$2"; }
    under="$base"
    k=0
    for n in "${!entries[@]}"; do
      ahead="${ahead_runs[$k]}"
      k=$((k + 1))
      # That run's plan job may still be writing its record.
      arec=""
      for _ in $(seq 1 "${BATCH_RECORD_TRIES:-10}"); do
        if arec="$("$here/batch-run-record.sh" "$ahead" 2>/dev/null)"; then break; fi
        arec=""
        sleep "${BATCH_RECORD_WAIT:-30}"
      done
      if [[ -z "$arec" ]]; then
        echo "::error::run ${ahead} is not a batch run on main with a record (for the batch ahead: ${stack_pairs[$n]})" >&2
        exit 1
      fi
      if [[ "$(field landing "$arec")" != "${stack_pairs[$n]//+/ }" || "$(field lands_on "$arec")" != "$under" \
            || "$(field stack_runs "$arec")" != "$stack_runs" ]]; then
        echo "::error::run ${ahead} did not gate the batch ${stack_pairs[$n]} on ${under} and on the runs before it in this stack" >&2
        exit 1
      fi
      if [[ "$(field status "$arec")" == completed && "$(field conclusion "$arec")" != success ]]; then
        echo "::error::run ${ahead} (the batch ahead: ${stack_pairs[$n]}) is $(field conclusion "$arec"): nothing is stacked on a run that is not green" >&2
        exit 1
      fi
      stack_runs="${stack_runs:+$stack_runs }${ahead}.$(field attempt "$arec")"
      under="$("$here/batch-stack.sh" "$under" "${entries[$n]}" | sed -n 's/^commit=//p')"
    done
    echo "batch-plan: stacked on ${lands_on} (${stack}); runs ${stack_runs}" >&2
  fi
fi

echo "base=${base}"
echo "members=${members[*]:-}"
echo "tree=${tree}"
echo "stack=${stack}"
echo "lands_on=${lands_on}"
echo "landing=${landing[*]:-}"
echo "stack_runs=${stack_runs}"
if [[ -z "${PREFIX:-}" ]]; then
  echo "record=v1|base=${base}|stack=${stack}|stack_runs=${stack_runs}|lands_on=${lands_on}|landing=${landing[*]:-}|tree=${tree}"
else
  echo "record="
fi
