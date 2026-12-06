<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 618: I1b picker glass re-check

Reviewed `claude/ot127-i1b-picker-glass` from `76223fac5` through `c30e009c3` (two commits). Narrow re-check of relay 615 FAILs 5, 6 and 10:

5. **CLOSED — PASS.** The layer reading matches THINK §2: while the picker is up, the WM holds the client and composites only its own frames (`docs/THINK-2026-12-04-interface-i1-capabilities.md:55-59`). The module now states that “outside every client rectangle” describes the trusted layer, and `paint()` takes the WM scene with no client surface (`userland/neo-atrium/src/picker_glass.rs:19-32,460-474`). The KAT compares the hostile full-screen-client session painted from that base with the no-client frame, and has a discriminator that would differ if the composed frame were painted (`userland/neo-atrium/src/picker_glass_tests.rs:372-413`).

6. **CLOSED — PASS.** `lines()` is the shared source of text lines for both `paint()` and the KAT (`userland/neo-atrium/src/picker_glass.rs:493-504,534-595`). For each line, the test computes the minimum WCAG ratio between its text color and every ground pixel in its measured ink box, clipped to the panel; it repeats this over white, black and busy rooms and four view shapes, asserting at least 4.5:1 (`userland/neo-atrium/src/picker_glass.rs:518-531`; `userland/neo-atrium/src/picker_glass_tests.rs:416-463`). The minimum is taken across every tested line and every background pixel in those cases.

10. **CLOSED — PASS.** The README records both PNGs, their dimensions and scenarios, the `picker_preview` generator test and command, and the Pillow PPM-to-PNG conversion command (`docs/design/interface-2026-12-04/README.md:13-25`).
