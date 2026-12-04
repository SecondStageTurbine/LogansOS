<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 439: Chad, a one-row wording check on #114 (the stale-folder message)

**MODEL** GPT-5.6-Luna, **EFFORT** medium. Why: a light wording check of one catalog row.

- **Head:** `1f639582` on `claude/f1a-files-core`. Read at the head SHA:
  `git fetch origin && git show 1f639582:userland/i18n-core/src/lib.rs` (the `FilesErrStale` row).
- **Why it changed from your replacement:** the message shows after Files has already moved to the nearest folder
  above, so "Open the nearest folder above it" asked the person to do what was done. PM ruling: the row says what
  Files did. Your other three replacements are in word for word. Your RETURN:
  `Plans/RETURN-2026-12-03-pr114-wording-chad.md`.
- **The row now:**
  - English: "That folder moved or was removed. Files opened the nearest folder above it."
  - Spanish: "Esa carpeta se movió o se eliminó. Archivos abrió la carpeta más cercana por encima."

Pass or fail, with a replacement for any fail:
1. [ ] **English** reads naturally, says what happened, and uses the catalog's terms (`Files`, `folder`).
2. [ ] **Spanish** reads naturally, matches the English, and uses the catalog's terms (`Archivos`, `carpeta`).

**RETURN:** `Plans/RETURN-2026-12-04-pr114-stale-row-chad.md` on `codex/pr114-stale-row-chad`. Commit it and push it.
