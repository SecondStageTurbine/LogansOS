<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 630: confirm and grants every-text-pixel re-check (Jarvis)

Re-checked the one-commit updates:

- Confirm: `claude/ot127-i1c-confirm-rt` `3a91cfc83..590406df3` (`590406df3d675969aa1250990e88d59b20e13e47`).
- Grants: `claude/ot127-i1a-grants-rt` `db1e0e582..d90ecdd35` (`d90ecdd35e61675ad1d64b36a8dd9a4916e76a75`).

## Confirm panel

1. **PASS — the contrast minimum covers all line boxes and tested views.** `lines()` is the exact list consumed by `paint()`, while `paint_ground()` stops before text (`userland/neo-atrium/src/confirm_panel.rs:418-427,519-558,561-655`). `Line::ink_box()` uses measured advance plus two pixels and vertical allowance above the baseline and for descenders (`:572-585`). The KAT tests all pixels in each line box for mismatch, not-named, page-origin, and hidden-row forms; both focused buttons; Glass and Reduce Transparency; and white, black, and busy rooms (`userland/neo-atrium/src/confirm_panel_tests.rs:566-614`). The separate committed containment KAT compares full paint to ground for a representative view (`:620-643`). I independently extended that pixel containment assertion across every view/material/room combination in the contrast KAT in an isolated worktree; it passed. The contrast KAT requires every box pixel to reach 4.5:1.
2. **PASS — retune clears the tested worst case.** `DEEPEN_C` is 132 and `FOCUS_C` is 150 (`confirm_panel.rs:52-60`); the every-pixel KAT passes at 4.5:1 or higher throughout its matrix.
3. **PASS — refactor preserves the old render apart from the retune.** The extracted ground loop and moved text calls preserve their prior order and inputs. With the two constants temporarily restored to 120 and 170 in an isolated worktree, the rendered confirm preview was byte-identical to the pre-refactor `3a91cfc83` preview (`cmp`).
4. **PASS — RT behavior and repaint.** `reduce_transparency_panel_ignores_the_room`, `reduce_transparency_text_contrast`, and `reduce_transparency_damage_repaint_equals_a_full_paint` pass. The full confirm-panel suite passed: 23 passed, 0 failed, 1 ignored.
5. **PASS — picture recorded.** Ran the ignored `confirm_preview` renderer with `NEO_ATRIUM_CONFIRM_PREVIEW=/tmp/confirm-preview-recheck.ppm`. Its 1920×1080 RGB pixels match `docs/design/interface-2026-12-04/i1c-confirm-panel-host.png` exactly.

## Grants panel

1. **PASS — the contrast minimum covers all line boxes and tested views.** `lines()` is the exact list consumed by `paint()`, and `paint_ground()` draws the room, panel, selected-row light, marks, and hairlines without text (`userland/neo-atrium/src/grants_panel.rs:542-555,654-698,700-804`). The KAT scans every pixel in every line box across unselected/selected/cut/empty/folded/locked views, both materials, and white, black, and busy rooms (`userland/neo-atrium/src/grants_panel_tests.rs:674-731`). The committed containment KAT compares full paint to ground for a representative populated view (`:736-755`). I independently extended that assertion across every view/material/room combination in the contrast KAT in an isolated worktree; it passed. The contrast KAT requires every box pixel to reach 4.5:1 or higher.
2. **PASS — retune clears the tested worst case.** `DEEPEN_C` is 220 and `ROW_LIT_C` is 70 (`grants_panel.rs:63-67`); the every-pixel KAT passes at 4.5:1 or higher throughout its matrix.
3. **PASS — refactor preserves the old render apart from the retune.** The extracted ground loop and moved text calls preserve their prior order and inputs. With the constants temporarily restored to 120 and 92 in an isolated worktree, the grants preview was byte-identical to the pre-refactor `db1e0e582` preview (`cmp`).
4. **PASS — RT behavior and repaint.** `reduce_transparency_panel_ignores_the_room`, `reduce_transparency_text_contrast`, and `reduce_transparency_damage_repaint_equals_a_full_paint` pass. The full grants-panel suite passed: 25 passed, 0 failed, 1 ignored.
5. **PASS — picture recorded.** Ran the ignored `grants_preview` renderer with `NEO_ATRIUM_GRANTS_PREVIEW=/tmp/grants-preview-recheck.ppm`. Its 1920×1080 RGB pixels match `docs/design/interface-2026-12-04/i1a-grants-panel-host.png` exactly.

The image comparison decodes the committed PNGs and compares RGB pixels with the renderer's PPM output. The isolated coverage assertions and temporary color restorations were not committed; this RETURN is docs-only.
