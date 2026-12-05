<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 531: OT-127 I1c host part, the confirm panel (2026-12-05)

**MODEL** GPT-6-Luna, **EFFORT** high. Why: contained userland UI code in one crate; it's the panel the owner uses
to approve or refuse an act of Arthur's, so read it as security-relevant.

Read the code at the stated head, from the repo. Pass or fail per item with `file:line`; a concrete input for any
fail. Push the RETURN to its branch (`git fetch origin && git checkout -B codex/i1c-confirm-panel-chad origin/main`).

- **Branch / head:** `claude/ot127-i1c-confirm-panel` @ `9ff43b8f` (a PR will follow; same head). It now draws from Seat L's `arthur_view_core::confirm::ConfirmView` (on main, #154); field names give the reason nouns; a field the owner didn't give is a mismatch; six fixed source lines. Also check those six lines and "Not in what you said" say what `arthur-view-core` means.
- **What it adds:** `neo-atrium` feature `confirm-glass` (`src/confirm_panel.rs`), following the I1 design §3: the act
  as a field table; for mismatches, each mismatched field side by side, outlined, with one reason line per field; a
  fixed reason line when the source is a web page, file, message or Arthur's memory; Cancel on the right and focused;
  Enter cancels until Tab moves focus to Confirm; Esc always cancels; no "always" option; `done_line` for an act done
  on the owner's word. 14 KATs. Picture: `docs/design/interface-2026-12-04/i1c-confirm-panel-host.png`.

## Checklist
- [ ] **Safe default:** with no input, or Enter, the result is Cancel; only an explicit Tab-to-Confirm then Enter (or a
  click on Confirm) confirms. Name any key sequence that confirms without the owner choosing Confirm.
- [ ] **Truthful display:** every field of the act is shown; a mismatched field always shows both values and its
  reason; a long value can't push the mismatch or the buttons off the panel or be truncated into looking like a match.
- [ ] **No "always"** or other standing approval exists in the panel's states or output.
- [ ] **Bounds:** long fields, many fields, small and large windows can't overflow arithmetic, index out of bounds or
  draw outside the panel.
- [ ] **Repaint:** damage repaint equals full paint, including after a focus change.
- [ ] **Kill-switch:** with `confirm-glass` off, nothing is compiled in.
- [ ] KAT geometry is hand-derived; nothing weakened.
**RETURN:** `Plans/RETURN-2026-12-05-i1c-confirm-panel-chad.md` on `codex/i1c-confirm-panel-chad`.
