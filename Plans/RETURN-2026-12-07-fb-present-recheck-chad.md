<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 697: FB present narrow re-check

Reviewed `claude/fb-present-irq-window` at `ce2608647`, the single-commit range `6c21b57f1..ce2608647`, rebased onto `5ab0b8b82`.

## Findings

1. **Span bounds for arbitrary geometry — FAIL.** `present_logic::span` clips `dst_y`, `dst_x`, and pixel count, but computes `dst_y * pitch_bytes + dst_x * 4` unchecked and does not validate that the geometry's pitch and total framebuffer extent are representable (`kernel/src/drivers/fb/present_logic.rs:45-52`). For example, with `Geometry { width: 1, height: 2, pitch_bytes: usize::MAX - 1 }`, `span(g, 0, 1, 4)` returns `Some((usize::MAX - 1, 1))`; a four-byte row copy from that offset cannot be represented within a `usize`-sized buffer. Thus `span` can return an offset whose copy end is past the buffer, and some geometries can overflow the offset arithmetic. The kernel relies on the returned span directly (`kernel/src/drivers/fb/mod.rs:539-554`).

2. **Addressing and old-loop KATs — PASS (re-check of relay-692 item 2).** The kernel's normal byte-copy path gets its `at` only from `present_logic::span`; no second offset formula remains in that path (`kernel/src/drivers/fb/mod.rs:536-555`). The legacy kill-switch retains its own old per-pixel computation (`:513-534`), as intended. The 1366-wide, 5632-byte-pitch panel has hand-laid offset assertions (`tools/boot-identity-logic-tests/src/lib.rs:46-89`) and an old-loop-against-new-copy sweep (`:124-145` onward). The hand-laid `span(PANEL, 0, 2, 4) == Some((11_264, 1))` catches a `(dst_y + 1) * pitch` row drift and a `dst_y * width * 4` pitch substitution; the byte-placement KAT also checks untouched pixels and pitch padding (`:91-105`).

3. **Long-line cap and scenario — PASS.** `long_line` classifies the first eight, the ninth cap message, then counted-only blits; the KAT checks 20 entries and `u64::MAX` (`tools/boot-identity-logic-tests/src/lib.rs:34-43`). `note_blit` increments the count for every long blit and emits a long line only for `Line`, one cap record for `Capped`, with later `Counted` entries silent except when a new max line is emitted (`kernel/src/atrium/buffer.rs:823-855`). Therefore there are at most nine `atrium present long`-prefixed lines per boot (eight blit lines plus the cap line). The `login_arthur_permission` scenario's `absent("atrium present long")` checks remain on both boots (`tools/xtask/src/login_scenarios.rs:1716-1723, 2099-2104`), so any long blit still fails the scenario.

4. **Rebase preserved passed items — PASS (re-check of relay-692 item 4).** `git range-diff 5580c0675^..5580c0675 0a628f0b5^..0a628f0b5` reports `5580c0675 = 0a628f0b5`; `git range-diff 00717fd05^..00717fd05 6c21b57f1^..6c21b57f1` reports `00717fd05 = 6c21b57f1`. Both are exact matches, with no changed context in those commits.

## Dispatch note

The fetched `Plans/DISPATCH-2026-12-06-relay-615-i1b-picker-glass.md` names `codex/i1b-picker-glass-jarvis` and `Plans/RETURN-2026-12-06-i1b-picker-glass-jarvis.md`, which do not match this relay's requested FB branch and RETURN. This report follows the explicit relay-697 destinations: `codex/fb-present-recheck-chad` and this file.
