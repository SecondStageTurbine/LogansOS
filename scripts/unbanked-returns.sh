#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
#
# unbanked-returns.sh — RETURN files that reviewers pushed and main does not
# have yet.
#
# A reviewer pushes its RETURN as `Plans/RETURN-*.md` on its own branch; the
# PM banks it by copying it to main. This lists every such file that is on a
# reviewer branch and not on main, so a RETURN can't sit unnoticed.
#
# It reads local remote-tracking refs only: no network, and it changes
# nothing. Fetch first, including the reviewer branches, e.g.
#   git fetch origin main '+refs/heads/codex/*:refs/remotes/origin/codex/*' \
#     '+refs/heads/deepseek/*:refs/remotes/origin/deepseek/*' \
#     '+refs/heads/prometheus/*:refs/remotes/origin/prometheus/*'
#
# Usage:
#   scripts/unbanked-returns.sh [--main REF] [--prefix REFPREFIX]... [--ignore FILE] [--changed]
#
#   --main REF     the ref that stands for main (default: origin/main)
#   --prefix P     a remote-tracking prefix to scan, such as `origin/dexter/`;
#                  repeat it to scan several. Giving any replaces the default
#                  three: origin/codex/, origin/deepseek/, origin/prometheus/.
#   --ignore FILE  known exceptions (default: scripts/unbanked-returns.ignore,
#                  if it exists). One per line, `#` starts a comment:
#                    <branch> <path>   that file on that branch
#                    <path>            that file on any branch
#                  Both may be shell patterns (`origin/codex/old-*`,
#                  `Plans/RETURN-2026-10-*`). The branch is written as it is
#                  printed, with its `origin/`.
#   --changed      also list a RETURN whose path IS on main but whose content
#                  on the branch is different, marked `changed` in a third
#                  column. A reviewer that reuses an earlier RETURN's file
#                  name produces this, and so does a branch that is merely
#                  older than main's copy; it is off by default for that
#                  reason.
#
# Output (stdout): one `<branch> <path>` per line, sorted by branch then
# path; with --changed, `<branch> <path> changed` for the second kind.
#
# Exit codes:
#   0  nothing to bank (no output)
#   1  at least one line was printed
#   2  usage error, or the main ref can't be read

set -euo pipefail

usage() {
  echo "usage: scripts/unbanked-returns.sh [--main REF] [--prefix REFPREFIX]... [--ignore FILE] [--changed]" >&2
  exit 2
}
main_ref="origin/main"
prefixes=()
ignore=""
ignore_given=0
changed=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --main) [[ $# -ge 2 ]] || usage; main_ref="$2"; shift 2 ;;
    --prefix) [[ $# -ge 2 ]] || usage; prefixes+=("$2"); shift 2 ;;
    --ignore) [[ $# -ge 2 ]] || usage; ignore="$2"; ignore_given=1; shift 2 ;;
    --changed) changed=1; shift ;;
    *) usage ;;
  esac
done
[[ ${#prefixes[@]} -gt 0 ]] || prefixes=(origin/codex/ origin/deepseek/ origin/prometheus/)

top="$(git rev-parse --show-toplevel 2>/dev/null)" || { echo "unbanked-returns: not in a git repository" >&2; exit 2; }
if ! git rev-parse --verify --quiet "${main_ref}^{commit}" >/dev/null; then
  echo "unbanked-returns: no such ref: ${main_ref}" >&2
  exit 2
fi
if [[ $ignore_given -eq 0 ]]; then
  ignore="$top/scripts/unbanked-returns.ignore"
  [[ -e "$ignore" ]] || ignore=""
elif [[ ! -r "$ignore" ]]; then
  echo "unbanked-returns: can't read ${ignore}" >&2
  exit 2
fi

# The ignore file's entries: `branch-pattern<TAB>path-pattern`; a line with
# one word is a path on any branch.
ign_branch=()
ign_path=()
if [[ -n "$ignore" ]]; then
  while IFS= read -r line || [[ -n "$line" ]]; do
    line="${line%%#*}"
    read -r first second extra <<<"$line" || true
    [[ -n "${first:-}" ]] || continue
    if [[ -n "${extra:-}" ]]; then
      echo "unbanked-returns: ${ignore}: more than two words on a line: ${line}" >&2
      exit 2
    fi
    if [[ -n "${second:-}" ]]; then
      ign_branch+=("$first"); ign_path+=("$second")
    else
      ign_branch+=("*"); ign_path+=("$first")
    fi
  done <"$ignore"
fi
ignored() { # ignored BRANCH PATH
  local i
  for i in "${!ign_path[@]}"; do
    # shellcheck disable=SC2053  # the right-hand sides are patterns on purpose
    if [[ "$1" == ${ign_branch[$i]} && "$2" == ${ign_path[$i]} ]]; then return 0; fi
  done
  return 1
}

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
# main's RETURN files: `blob<TAB>path`.
returns_of() { # returns_of REF: its Plans/RETURN-*.md, as `blob<TAB>path`
  git ls-tree "$1" Plans/ 2>/dev/null |
    awk -F'\t' '$2 ~ /^Plans\/RETURN-[^\/]*\.md$/ { split($1, m, " "); if (m[2] == "blob") print m[3] "\t" $2 }'
}
returns_of "$main_ref" >"$tmp/main"

: >"$tmp/out"
refs=()
for p in "${prefixes[@]}"; do refs+=("refs/remotes/${p}"); done
main_commit="$(git rev-parse "${main_ref}^{commit}")"
while IFS= read -r branch; do
  [[ -n "$branch" ]] || continue
  # A branch that is already part of main has nothing main lacks.
  if git merge-base --is-ancestor "$branch" "$main_commit" 2>/dev/null; then continue; fi
  # One pass per branch: its RETURN files against main's, as `kind<TAB>path`.
  while IFS=$'\t' read -r kind path; do
    [[ -n "$path" ]] || continue
    ignored "$branch" "$path" && continue
    if [[ "$kind" == new ]]; then
      printf '%s %s\n' "$branch" "$path" >>"$tmp/out"
    else
      printf '%s %s changed\n' "$branch" "$path" >>"$tmp/out"
    fi
  done < <(returns_of "$branch" | awk -F'\t' -v changed="$changed" '
    FNR == NR { on_main[$2] = $1; next }
    !($2 in on_main) { print "new\t" $2; next }
    changed == 1 && on_main[$2] != $1 { print "changed\t" $2 }' "$tmp/main" -)
done < <(git for-each-ref --format='%(refname:short)' "${refs[@]}" | sort -u)

sort "$tmp/out"
[[ ! -s "$tmp/out" ]]
