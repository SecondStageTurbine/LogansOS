<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 525: OT-127 I1a host part, the grants side panel (2026-12-05)

**MODEL** GPT-6-Luna, **EFFORT** high. Why: contained userland UI code in one crate, no kernel, no new syscall.

Read the code at the stated head, from the repo. Answer each item pass or fail with `file:line`, and give a concrete
input for any fail. Push the RETURN to its branch
(`git fetch origin && git checkout -B codex/i1a-grants-panel-atlas origin/main`).

- **Branch / head:** `claude/ot127-i1a-grants-panel` @ `4da38c0c` (a PR will follow; same head).
- **What it adds:** `neo-atrium` feature `grants-panel` (`src/grants_panel.rs`): a trusted side panel beside the
  Spine listing what Arthur holds (vault line; LENT NOW and WHENEVER rows as `object · rights · scope` with a context
  line; marks for lend, kept grant, revoked). `revoke_target` names the row Delete asks to revoke; the WM (a later
  rung) passes it to the revoke operation. Nothing in `neo-atrium` grants or revokes. 13 KATs with hand-derived 1080p
  geometry. Picture: `docs/design/interface-2026-12-04/i1a-grants-panel-host.png`.
- **Design:** the I1 design note under `docs/` that the branch cites (§6 for the slot).

## Checklist
- [ ] **Truthful display:** every row is drawn from the holdings list passed in, with no row invented, merged or
  dropped silently; overflow is counted and shown. Name any input where the panel shows something Arthur doesn't hold,
  or hides something he does.
- [ ] **Targets:** a click or key resolves only to a row (never a heading); `revoke_target` always names the selected
  row and can't name a stale or off-screen row after the list changes.
- [ ] **Bounds:** long object names, rights or scopes, many rows and tiny or huge windows can't index out of bounds,
  overflow arithmetic, or draw outside the panel. The "room untouched outside the panel" KAT proves the last.
- [ ] **Repaint:** damage repaint equals full paint (the KAT), including after a selection change and a list change.
- [ ] **Kill-switch:** with `grants-panel` off, no code is compiled in and the crate's other output is unchanged.
- [ ] **KAT geometry** is hand-derived, independent of the drawing code.
- [ ] Nothing weakened.
**RETURN:** `Plans/RETURN-2026-12-05-i1a-grants-panel-atlas.md` on `codex/i1a-grants-panel-atlas`.
