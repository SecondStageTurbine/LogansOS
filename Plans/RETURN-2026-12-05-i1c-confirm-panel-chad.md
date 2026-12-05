<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-127 I1c confirm panel

Reviewed `claude/ot127-i1c-confirm-panel` at `bf2442b8c`.

## Checklist

- **Safe default — FAIL.** `userland/neo-atrium/src/confirm_panel.rs:159-162`: `BackTab` from the opening `Cancel` focus returns `Focus(Confirm)`, so `Shift+Tab`, `Enter` confirms without the stated Tab-to-Confirm action. The same mapping handles Tab and BackTab; distinguish the reverse direction or otherwise keep Confirm unreachable by BackTab from initial focus.
- **Truthful display — FAIL.** `userland/neo-atrium/src/confirm_panel.rs:172-179` takes only the first three fields with `said: Some(_)`; later mismatches and their reasons are omitted. Concrete input: four mismatched fields; the fourth is absent from `mismatches()` and the painted panel. Also `act_line`/`said_line` are each painted once at fixed baselines and clipped to the panel (`:166-169`, `:181-192`, `:378-399`). Concrete input: an `Amount` value of 2,000 `X` characters; the display clips its tail and does not wrap or mark truncation, so the value can appear incomplete and conceal the actual amount.
- **No standing approval — PASS.** `Button`, `Outcome`, and the fixed button/hint strings have no persistent or “always” approval state (`userland/neo-atrium/src/confirm_panel.rs:64-66`, `:125-138`).
- **Bounds — FAIL.** Geometry arithmetic is unchecked (`userland/neo-atrium/src/confirm_panel.rs:250-260`, `:263-270`). Concrete inputs: `Geometry::new(Rect::new(usize::MAX - 100, 0, 824, 424))` overflows the centered x coordinate; `geometry.said_row(usize::MAX)` overflows the row offset. The single-line text rendering also fails the required long-field containment case above.
- **Repaint — FAIL (not demonstrated for focus change).** The KAT compares clipped paints with a full paint only for one fixed `View` (`userland/neo-atrium/src/confirm_panel_tests.rs:225-238`). It never paints Cancel focus followed by Confirm focus and compares the resulting damage repaint against a full paint, as required.
- **Kill-switch — FAIL in test builds.** `userland/neo-atrium/src/lib.rs:217-218` compiles `confirm_panel` under `cfg(test)` even when `confirm-glass` is disabled; its KAT module is likewise unconditional under tests (`:220-221`). Thus disabling the feature does not compile the panel out of test builds.
- **KAT geometry — PASS.** The 1080p panel, button, and mismatch-row coordinates are derived from the constants in the test header (`userland/neo-atrium/src/confirm_panel_tests.rs:2-7`) and asserted directly (`:89-99`).
