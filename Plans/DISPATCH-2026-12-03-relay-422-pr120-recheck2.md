<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 422: Chad, a second narrow re-check of #120 (the test-weakening guard)

**MODEL** GPT-6.1-Sol, **EFFORT** medium. Why: it re-checks the reviewer's own three findings from relay 419, nothing
else.

- **Head:** `bc5ea73f` on `claude/s16-test-weakening-guard` (was `18fd8309`). Your RETURN:
  `Plans/RETURN-2026-12-03-pr120-recheck-chad.md` on `main`.

For each, pass or fail with the enforcing `file:line`, and a concrete diff and body for any fail:
1. [ ] Nested Rust block comments: your `/* outer /* inner */ … */` reproducer is clean, and the depth carries across
   lines.
2. [ ] Comment markers inside literals: your `let url = "https://example.org"; assert!(ok);` removal is counted
   again. Check string, raw string (`r#"…"#`), byte string, escaped quote and char literals (`'"'`), and that a
   lifetime (`'a`) isn't taken for a char literal.
3. [ ] Whole-path naming: `scripts/check.sh.bak` no longer names `scripts/check.sh`, while a path ending a sentence
   (`scripts/check.sh.`) still does.
4. [ ] Nothing weakened: every earlier self-test case is still there and passes, and the guard's results over recent
   landings are unchanged.

**RETURN:** `Plans/RETURN-2026-12-03-pr120-recheck2-chad.md` on `codex/pr120-recheck2-chad`. Commit it and push it.
