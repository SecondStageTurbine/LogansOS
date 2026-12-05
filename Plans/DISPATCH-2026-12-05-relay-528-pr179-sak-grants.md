<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 528: #179, Super+G as a secure-attention chord (`sak-grants`) (2026-12-05)

**MODEL** GPT-6-Luna, **EFFORT** high. Why: a contained kernel input change (one table entry and one match arm), no
SMP core, no new syscall.

Read the code at the stated head, from the repo. Pass or fail per item with `file:line`; a concrete input for any
fail. Push the RETURN to its branch (`git fetch origin && git checkout -B codex/pr179-sak-grants-janus origin/main`).

- **PR / head:** #179, `818baa02` on `claude/ot127-sak-grants` (one commit; full-alone).
- **What it adds:** kernel feature `sak-grants` (implies `sak-lock`): `KEY_G` 0x0a in the secure-attention set, latch
  bit 0x20, libneo `SAK_GRANTS`. The latch is written by `fetch_or(AcqRel)` from the i8042 handler or the HID report
  path and read by `swap(0, AcqRel)` in the WM; neither is changed. Existing set: Tab, Space, Escape, and L under
  `sak-lock`. Code: `kernel/src/atrium/sak_logic.rs`. The PR body has the CP table and the I-14 note.

## Checklist
- [ ] **Kill-switch:** with `sak-grants` off, the set is exactly today's, no latch bit but today's can be set over all
  256 keycodes, and Super+G reaches the client whole. The test proves it and fails under mutation.
- [ ] **Decode:** left or right Super with G latches 0x20 once and delivers nothing to the client; G, Shift+G and
  G-then-Super stay the client's; key repeat and release don't latch twice or leak a G to the client.
- [ ] **Bit 0x20** collides with no existing bit, on the kernel and libneo sides.
- [ ] **Interrupt path:** no new lock, allocation or wait; the change is only the table entry and the match arm.
- [ ] **Both keyboard paths** (i8042 and USB HID boot reports) take the same decode.
- [ ] The CP table (CP-51 guarded; CP-11/13/14/37 not applicable) holds for this diff.
- [ ] Nothing weakened.
**RETURN:** `Plans/RETURN-2026-12-05-pr179-sak-grants-janus.md` on `codex/pr179-sak-grants-janus`.
