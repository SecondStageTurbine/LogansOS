<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: grants panel scrim re-check

Reviewed `claude/ot127-i1a-grants-rt` from `d90ecdd35` through `fd6cff5e1`.

## Results

1. **Text contrast — PASS.** Ran
   `cargo test -p neo-atrium --features grants-panel grants_panel_tests::every_text_pixel_background_meets_4_5_to_1`
   at `fd6cff5e1`; it passed. The KAT checks every line's entire ink box against
   the underlying ground for white, black, and busy rooms; seven views
   (unselected, lend/grant/cut selected, empty, past the fold, and locked); and
   Glass plus Reduce Transparency. Its minimum is 4.5:1 (`userland/neo-atrium/src/grants_panel_tests.rs:668-718`).
   The text list is also the list `paint` draws (`userland/neo-atrium/src/grants_panel.rs:732-734, 691-703`).
   At the selected settings, the recorded worst cases are Glass primary 7.27:1
   and secondary 4.54:1, and Reduce Transparency primary 11.62:1 and secondary
   7.26:1. The supplied 187 scrim comparison is 4.47:1, below threshold.

2. **Scrim scope — PASS.** The new scrim blend is used as the blur source at
   `userland/neo-atrium/src/grants_panel.rs:613-620`; the resulting glass pixel
   is composited only when panel coverage is nonzero (`:623-650`). The changed
   diff from `d90ecdd35` to `fd6cff5e1` is limited to those scrim/contrast
   constants and the blur-source closure. Thus the scrim changes glass pixels
   inside the panel footprint; it does not alter output outside that footprint.
   The existing outside-frame KAT also passes (`userland/neo-atrium/src/grants_panel_tests.rs:319-339`).

3. **Reduce Transparency — PASS.** This mode remains opaque and bypasses blur
   (`userland/neo-atrium/src/grants_panel.rs:610-639`), so the scrim does not
   affect it. Its room-independence and text-contrast KATs are in
   `userland/neo-atrium/src/grants_panel_tests.rs:576-635, 674-718`.
   All 26 grants-panel tests passed with
   `cargo test -p neo-atrium --features grants-panel grants_panel_tests::` at
   `fd6cff5e1`.

4. **Picture — RECORDED.** The bright-room before/after comparison is
   `docs/design/interface-2026-12-04/i1a-grants-glass-over-bright-room.png`
   (introduced by `fd6cff5e1`). Its commit description records the three
   variants and says it was rendered from host paint with each version's
   constants, with one lend selected.

## Dispatch note

The requested `git show origin/main:Plans/DISPATCH-2026-12-06-relay-615-i1b-picker-glass.md`
currently describes the picker task and names `codex/i1b-picker-glass-jarvis`
and a different RETURN path. This grants re-check and RETURN path follow the
explicit task details supplied with this request.
