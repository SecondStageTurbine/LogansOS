<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 427: Jarvis, a narrow re-check of E2 (#121, the editor app)

**MODEL** GPT-6.1-Sol, **EFFORT** medium. Why: it re-checks the reviewer's own two findings from relay 418, plus one
launch-path change made in the same round.

- **Head:** `035a242c` on `claude/e2-editor-app`, rebased on `main` `e11eb3bb`. Full-tier run 47038463427: all four
  shards green. Your RETURN: `Plans/RETURN-2026-12-02-pr121-review-jarvis.md` on `main`. Seat J's account:
  PR #121's comment 7369763097.

Pass or fail with the enforcing `file:line`, and a concrete input for any fail:
1. [ ] **D7 bypass closed.** `Document::type_text` and `Document::paste` are `pub(crate)`; the two `compile_fail`
   doc-tests fail for the right reason (E0624, private method), not for an unrelated error. Every public way to grow
   a document goes through the cap check, and the D7 KATs are kept.
2. [ ] **Caret blink (THINK §4.2).** 530/530 ms on the WM's monotonic clock; input restarts the on-phase; the caret
   holds steady under Reduce Motion; a blink redraws only the caret's row. The host KATs cover the timing.
3. [ ] **The oracle stays deterministic.** A capture must equal either the first frame (caret on) or the first
   logged caret-off frame, and nothing else; QEMU shows the caret going off and on.
4. [ ] **The launch-path change.** The WM now does the editor's read-back, open and name note in `prepare_editor`,
   before `connect`, so the 2 s handshake deadline isn't spent on a 4 MiB file. `HANDSHAKE_NS` is unchanged; no WM
   call parks; and a failure in `prepare_editor` closes every handle it opened (CP-55, CP-57).
5. [ ] **Nothing weakened** beyond the PR body's stated items (the 32 MiB test-kernel heap floor, the 300 s budgets
   for the two new scenarios).

**RETURN:** `Plans/RETURN-2026-12-03-pr121-recheck-jarvis.md` on `codex/pr121-recheck-jarvis`. Commit it and push it.
