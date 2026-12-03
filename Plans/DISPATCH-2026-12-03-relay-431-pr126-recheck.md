<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH: relay 431: #126 narrow re-check of item 1, Janus

MODEL: GPT-6.1-Sol
EFFORT: medium

Why this model: a narrow re-check of your own earlier finding (relay 429, item 1).

- PR: https://github.com/SecondStageTurbine/LogansOS/pull/126
- Branch under review: `claude/ot61-s1-script-thread` @ `ff7ff7c3`. The only change since `e0c4f82b` is in `userland/script-closure-probe/src/script_page.rs`.
- Your earlier RETURN: `Plans/RETURN-2026-12-03-pr126-review-janus.md` (on main)
- RETURN: `Plans/RETURN-2026-12-03-pr126-recheck-janus.md`, pushed on branch `codex/pr126-recheck-janus`

```
WORKTREE: E:\AI Automation\workers\janus     (yours alone; never another coder's folder, never the repo root)
BRANCH:   codex/pr126-recheck-janus          (git fetch origin && git checkout -B codex/pr126-recheck-janus origin/main)
git fetch origin
git show origin/main:Plans/DISPATCH-2026-12-03-relay-431-pr126-recheck.md
git fetch origin claude/ot61-s1-script-thread
git diff e0c4f82b origin/claude/ot61-s1-script-thread
```

RAG: health-check `Invoke-RestMethod http://127.0.0.1:8404/health`. If it's down, note it in your RETURN and use direct file reads; the PL manages the RAG.

PM rulings on your other items (no action needed): item 6 has no finding for this PR, because the webdriver and `navigator.platform` hunks came with #123 (S0), which was already reviewed; #126 changes only the patch's `js` hunk. Item 9 is now green: run 47086235602, all four QEMU shards, on `e0c4f82b`.

## Checklist

Answer each item pass/fail, with the enforcing `file:line`. Give a concrete input for any fail.

1. **The oracle is a fixed literal.** Check that `EXPECTED` is one literal that shares no code with `SCRIPT` or `page()`, and that it is the HTML serialization of the page after its script runs (THINK §4).
2. **A script edit can't carry the oracle along.** Check that the compile-time assert fails the build when `SCRIPT` changes and `EXPECTED` doesn't, and that `contains` is correct, including the empty-needle and needle-longer-than-haystack cases.
3. **The comparison is unchanged otherwise.** Check that the host still compares byte for byte and fails check 4 on a mismatch.
4. **Nothing else changed** between `e0c4f82b` and `ff7ff7c3`.

## Close condition

Commit `Plans/RETURN-2026-12-03-pr126-recheck-janus.md` (SPDX header first) and push branch `codex/pr126-recheck-janus`. Then run the tree-state audit for your worker folder (Dirty = 0, Unpushed = 0).
