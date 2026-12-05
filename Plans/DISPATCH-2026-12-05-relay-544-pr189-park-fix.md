<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 544: #189 park fix (narrow review)

MODEL: GPT-6-Luna, EFFORT: high. Contained userland code (the window manager's park loop), no SMP core, no new syscall.

WORKTREE: E:\AI Automation\workers\chad (yours alone)
BRANCH: codex/pr189-park-fix-chad (git fetch origin && git checkout -B codex/pr189-park-fix-chad origin/main)
Read this file with: git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-05-relay-544-pr189-park-fix.md
Read the code with: git fetch origin pull/189/head && git show aa33263d0e9b8748a36a4ebc98e4eb68c3549104

RAG (semantic code search) is available: health-check with Invoke-RestMethod http://127.0.0.1:8404/health. If it's down,
note it in your RETURN and use direct file reads. Query e.g. 'desktop park wait_any owed reply Arthur'.

## Context

#189 is #108 (A3p, the WM's parked loop) rebased onto main after #138 (A0a: image A owes replies to Arthur) landed.
You passed #108 in relay 522. Rebasing exposed one interaction git didn't flag: while a reply to Arthur was owed,
the park still watched his surface with no deadline, so the owed reply waited for an unrelated event. Commit
`aa33263d` fixes it the way the client table already does: while a reply is owed, his surface isn't watched and
the park is bounded to a 10 ms tick. Review only that commit (and the lines it touches).

## Checklist (pass/fail, with file:line; a concrete input for any fail)

1. While a reply to Arthur is owed, the park has a finite deadline on every path into it.
2. When no reply is owed, the park behaves exactly as #108 did (surface watched, no added deadline).
3. The owed reply is sent on the first tick after it becomes owed, without needing another event.
4. Not watching his surface while a reply is owed can't drop or reorder an input event he sent in that window.
5. The change matches the client table's existing pattern (name the lines you compared).
6. The commit carries a test, or a scenario covers it; name which.
7. Prior art: none needed for this change; confirm the commit adds no new feature that would need a survey.

## RETURN

Write `Plans/RETURN-2026-12-05-pr189-park-fix-chad.md` on your branch and push it. It's docs-only, so no close-gate run or disk reclaim.
