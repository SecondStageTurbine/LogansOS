<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 702: FB present narrow re-check

Reviewed `claude/fb-present-irq-window` at `bce8dbc9576685314ce29895afadb057b39851a4`, on top of `07b820df6`. The branch history is `86d78fed5` (step 1), `6b2670753` (oracle), `6289a232b` (Relay 692 fixes), and `bce8dbc95` (this bounds fix).

## Findings

1. **Span bounds for every accepted geometry — PASS.** `Geometry::new` checks `width * 4` and `height * pitch_bytes` with checked multiplication and refuses a pitch below the row width or a buffer shorter than all rows (`kernel/src/drivers/fb/present_logic.rs:38-53`). `span` bounds-checks the row and clipped pixel count, then checks the row offset, x offset, copy size, and end; it refuses arithmetic overflow and any end greater than `geometry.len` (`kernel/src/drivers/fb/present_logic.rs:62-82`). Therefore each returned `(at, px)` starts at a representable in-buffer row/pixel offset and has a checked `at + px * 4 <= len`. The requested `usize::MAX - 1` pitch geometry is refused because `2 * pitch` overflows (`tools/boot-identity-logic-tests/src/lib.rs:152-156`); the accepted-panel span sweep checks returned spans stay within the buffer, including a last-row, last-pixel case (`:172-191`).

2. **Construction and refusal path — PASS.** `Geometry`'s fields are private and its only public constructor is `Geometry::new` (`kernel/src/drivers/fb/present_logic.rs:27-53`), so the kernel cannot create an unchecked struct literal. `PresentTarget::copy_row_px` checks `height * pitch_bytes`, builds geometry through `new`, and returns immediately if either geometry construction or `span` is refused, before touching the framebuffer (`kernel/src/drivers/fb/mod.rs:539-552`). No panic path is introduced by refusal; the copy occurs only after both checks (`:559-562`).

3. **Earlier commits unchanged by rebase — PASS (`=`).** `git range-diff` reports `0a628f0b5` = `86d78fed5` (step 1), `6c21b57f1` = `6b2670753` (oracle), and `ce2608647` = `6289a232b` (Relay 692 fixes). Each pair has identical patch content.

## Dispatch note

The fetched `Plans/DISPATCH-2026-12-06-relay-615-i1b-picker-glass.md` names the unrelated `codex/i1b-picker-glass-jarvis` branch and a different RETURN path. This report follows the explicit Relay 702 destinations: `codex/fb-present-recheck2-chad` and this file.
