<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Standing dispatch for review relays

This file is the dispatch for every review relay whose line in `Plans/RELAY-QUEUE.md` names it. The relay's own
task, branch, range, checklist and RETURN path are in **that queue line**; this file only carries the rules that
are the same for every relay. It replaces the practice of pointing a relay at an older, unrelated dispatch file.

Read it with `git fetch origin && git show origin/main:Plans/DISPATCH-standing-review-relay.md`, then read your
line with `git show origin/main:Plans/RELAY-QUEUE.md | grep '^RELAY <number> '`.

## What every review relay does

1. **Fetch first.** `git fetch origin`, then read the branch and range the queue line names at the exact commits
   it gives. If the branch tip has moved past the commit named, review the named commit unless the line says to
   read to the tip, and say in the RETURN which you read.
2. **Answer the line's checklist item by item.** Pass or fail (or closed or open) for each, with the enforcing
   `file:line`, and a concrete input, sequence or interleaving for any fail. Say what you checked for each pass.
   An uncertain point is a note, not a fail.
3. **Say what you ran and what you did not.** If you could not run QEMU, a build or a test, say so; a result you
   read from the seat's report is the seat's, not yours.
4. **The prior-art item.** Where the change is a driver, concurrency or SMP code, or a feature new to the tree,
   check that the required section (trap bank, pitfall table, or prior-art survey with licences and dates) is
   present and that its claims hold. A missing section is a fail of that item.
   **Nothing about the machine goes in a RETURN.** This repository is public. Write paths relative to the repository
   root or to your worker folder; never an absolute path from the machine, a user or account name, a machine name,
   or a network address. Check the file for these before you commit it.
5. **Write the RETURN to the path the line names, on the branch the line names**, starting from `origin/main`,
   with only that file changed, and push it. Docs only: no close-gate run, no disk reclaim, no change to the
   branch under review.
6. **Clean up before you finish (J.c., 2026-12-07).** The review box filled its disk with leftovers from reviews.
   After the RETURN is pushed, and before you report done: remove every throwaway checkout or worktree you made for
   this relay (`git worktree remove <path>`, then `git worktree prune`), delete any build output you created outside
   your worker folder, and run `cargo clean` in your worker folder if you built there. Check first that nothing you
   are removing holds uncommitted or unpushed work. Leave your worker folder itself, and anything you did not
   create, alone. Say in the RETURN's last line what you removed. If the disk is too full to work, say so in the
   RETURN and stop; do not delete anything else to make room.
   Make any throwaway checkout with `git worktree add` from your own worker folder, never as a separate clone or a
   copied tree, so that it is registered to your folder and the runner's automatic cleanup can find it.
7. **Semantic code search** is at `http://127.0.0.1:8404/health`. If it is down, note it in one line and use
   direct file reads; it is never a blocker.

## What a relay line contains

`RELAY <n> | <reviewer> | <model> | <effort> | <dispatch path> | <task>`, where the task names the branch, the
range, the numbered checks, and ends with the RETURN file and the RETURN branch. When the review comes back the
PM appends `**RETURNED <date>:** <result>` to the same line.
