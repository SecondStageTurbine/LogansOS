<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: confirm panel scrim re-check

Reviewed `claude/ot127-i1c-confirm-rt` from `590406df3` through `216c7ca1f`.

## Results

1. **Text contrast — PASS.** Ran
   `cargo test -p neo-atrium --features confirm-glass confirm_panel_tests::every_text_pixel_background_meets_4_5_to_1`
   at `216c7ca1f`; it passed. The KAT checks every drawn line's entire ink box against the
   underlying ground, pixel by pixel, over white, black and busy rooms, for each focus,
   each reason and the too-much-to-show state in Glass and Reduce Transparency
   (`userland/neo-atrium/src/confirm_panel_tests.rs:560-614`). The line list checked is
   the one `paint` draws (`userland/neo-atrium/src/confirm_panel.rs:551-563, 592-594`).
   The minimum is 4.5:1. At the reviewed settings (`SCRIM_C = 20`, `DEEPEN_C = 120`,
   `FOCUS_C = 150`), the recorded worst Glass ratios are primary 4.59:1 and secondary
   4.69:1; Reduce Transparency is unchanged.

2. **Scrim scope and global dim — PASS.** `DIM` and `DIM_C` remain unchanged, and
   `dimmed` still defines the screen-wide room dim (`userland/neo-atrium/src/confirm_panel.rs:52-53, 436-437`).
   The scrim is applied only inside the blur input closure; the blurred result is composited
   only over nonzero panel coverage (`:475-485, 489-514`). The panel geometry is the
   footprint used for that blend (`:438-439`). The screen-dim KAT passed and verifies
   pixels outside the panel remain the globally dimmed room (`userland/neo-atrium/src/confirm_panel_tests.rs:503-507`;
   `the_room_behind_is_dimmed` at `:369-389`).

3. **Reduce Transparency — PASS.** This mode still skips blur and uses the opaque
   `RT_PANEL` (`userland/neo-atrium/src/confirm_panel.rs:476-485, 494-502`). Its
   room-independence and per-pixel text contrast KATs passed
   (`userland/neo-atrium/src/confirm_panel_tests.rs:474-508, 560-614`).

4. **Picture — RECORDED.** The re-rendered 1920×1080 host panel picture is
   `docs/design/interface-2026-12-04/i1c-confirm-panel-host.png` (updated in `216c7ca1f`).
   It shows the glass confirm panel over the dimmed room with the denied rows, text,
   buttons and halo.

The full confirm-panel test group passed at `216c7ca1f`: 23 passed, 0 failed, 1 ignored
(host preview), using `cargo test -p neo-atrium --features confirm-glass confirm_panel_tests::`.

## Dispatch note

The requested `git show origin/main:Plans/DISPATCH-2026-12-06-relay-615-i1b-picker-glass.md`
currently describes the picker assignment and names a different branch and RETURN path.
This relay 677 re-check and RETURN path follow the explicit task details supplied with
this request.
