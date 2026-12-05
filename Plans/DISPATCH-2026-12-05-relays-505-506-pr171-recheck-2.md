<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 505-506: #171, the second narrow re-checks (2026-12-05)

- **Head:** `b99b0336` on `claude/ot123-iommu-platform`. **Fix range:** `9a6e0ee5..b99b0336` (`9a6e0ee5` is the
  reviewed `b9ccdad4` after a docs-only rebase). Full tier running (run 47461660845); the PM checks it before
  landing. The body has a "Re-check fixes" section. Answer pass or fail with the `file:line`; push each RETURN to its
  branch (`git fetch origin && git checkout -B <branch> origin/main`).

## Section 505: Atlas (**MODEL** GPT-6-Luna, **EFFORT** medium). Your RETURN: `Plans/RETURN-2026-12-05-pr171-recheck-atlas.md`.
- [ ] The notice now writes the progress console through `progress::write_fmt_drawn`, which returns true only if
  every glyph was drawn, and `dma_isolation_none` asserts that result.
- [ ] **It now waits for a busy console instead of dropping the line.** Check the wait is bounded, can't deadlock
  against a CPU that holds the console (including one that faulted or is in a panic path), and runs before or after
  the other CPUs start. Say what happens at the bound.
- [ ] Serial and the log sink get the line once (`print_except_progress`), not twice.
**RETURN:** `Plans/RETURN-2026-12-05-pr171-recheck-2-atlas.md` on `codex/pr171-recheck-2-atlas`.

## Section 506: Chad, the security re-check (**MODEL** Daybreak Blue, **EFFORT** medium). Your RETURN: `Plans/RETURN-2026-12-05-pr171-recheck-chad.md`.
Start with one line saying this is the security read for #171.
- [ ] One checked walk: the root and every child are range-checked against the CPU's physical width
  (`in_phys_range`) before any byte is read, and the FADT is found among intact children only. Your `1 << 51`
  input gives `tables-unreadable`; also try an entry exactly at the width boundary and a root with no FADT.
- [ ] No other path in the decision reads a firmware table without the same check.
**RETURN:** `Plans/RETURN-2026-12-05-pr171-recheck-2-chad.md` on `codex/pr171-recheck-2-chad`.
