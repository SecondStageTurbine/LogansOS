<!-- SPDX-License-Identifier: CC-BY-4.0 -->
<!-- PR body draft, Seat P, 2026-12-13. Not a PR: the body to use when the PM says to open it. -->
# batch-land-check: refuse to run from a stale landing folder

On its own (it changes `scripts/batch-land-check.sh`, so it is full-alone and no batch can be stacked on it).

## Why

The PM's landing folder was an old checkout: it ran old batch scripts against an old main and failed to assemble a
batch that merges cleanly.

## What changes

Before it reads anything, `scripts/batch-land-check.sh` says which commit it runs from and **exits 8** unless:

1. the folder is at main's tip;
2. the folder's `origin/main` is GitHub's main, asked through `gh api` (if that cannot be read the check refuses;
   it does not assume);
3. `scripts/` has no uncommitted change, untracked files included, and a `git status` that fails is not read as
   "no change".

Each refusal gives the command to run. With `MAIN_REF` set, the folder must be at that ref and GitHub is not asked.
The check leaves the folder at the commit to land, so the next check needs
`git fetch origin main && git checkout --detach origin/main` first. CLAUDE.md's stacked-batches section gains exit 8.

## Weakened

Nothing. The existing tests' helper now checks out main's tip first, which the new rule requires; no assertion is
loosened.

## Evidence

- Reviewed in relays 836 (item 5) and 848. Relay 848's point, a test that fails without the sub-fix: with a stand-in
  git that fails for `status`, the check refuses the folder and assembles nothing; the old form lands the batch.
- A test for each refusal.
- Head, PR run and close-gate after the rebase onto main: FILL IN AT OPEN.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AF7X2ND4npNFRxA5WQ4hes

