<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 432: Jarvis, a narrow re-check of #121 item 2 (Reduce Motion reaches the editor)

**MODEL** GPT-6.1-Sol, **EFFORT** medium. Why: it re-checks the reviewer's own item-2 FAIL from relay 427.

- **Head:** `4b29d47f` on `claude/e2-editor-app` (the fix is that one commit, 5 files, +216/-9). Your earlier RETURN:
  `Plans/RETURN-2026-12-03-pr121-recheck-jarvis.md` on `main`. Read the code at the head SHA:
  `git fetch origin && git show 4b29d47f` and `git show 4b29d47f:<path>`.
- Items 1, 3, 4 and 5 of relay 427 passed; don't re-check them unless the fix touches them.

Pass or fail with the enforcing `file:line`, and a concrete input for any fail:
1. [ ] **The running editor receives Reduce Motion.** The WM sends the setting's state to the editor at launch (after
   the lend) and again when it changes (`desktop_session.rs`: `reduce_motion_now`, `sync_editor_motion`,
   `first_editor_motion`, the per-pass sync), and the editor applies it (`editor_app.rs`). With Reduce Motion on, the
   caret holds steady; turning it off restores the 530/530 ms blink.
2. [ ] **The note's bytes.** `MOTION_REDUCED` `'M'` / `MOTION_FULL` `'m'` in `atrium_launch.rs` match the host KAT
   `editor_motion_note_bytes` (`tools/atrium-logic-tests/src/lib.rs`), and an unknown byte is refused, not read as
   either state.
3. [ ] **The launch-note retry is bounded.** The first send after the lend is retried only within `DISCARD_NS` (the
   lend's bound); no WM call parks, and a send that never lands doesn't stall the WM's pass.
4. [ ] **The scenarios prove it.** The refusals scenario runs with Reduce Motion on (reduce=1 seen 4 times, no
   `caret on=0`, a 2 s idle leg) and the boot scenario with it off (reduce=0 seen 3 times); a regression that drops the
   note would fail one of them.
5. [ ] **Nothing weakened** beyond the PR body's stated items.

**RETURN:** `Plans/RETURN-2026-12-03-pr121-item2-recheck-jarvis.md` on `codex/pr121-item2-recheck-jarvis`. Commit it
and push it.
