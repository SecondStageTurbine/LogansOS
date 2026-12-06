<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 615: OT-127 I1b host side, the file picker drawn as a glass panel (Jarvis, GPT-6-Luna, high)

MODEL: GPT-6-Luna, EFFORT: high. Contained userland drawing code (one neo-atrium module behind a feature), no SMP
core, no new syscall. It draws on the authority path's display, so the checklist includes what the owner can trust.

BRANCH: `codex/i1b-picker-glass-jarvis` (`git fetch origin && git checkout -B codex/i1b-picker-glass-jarvis origin/main`).
RETURN: `Plans/RETURN-2026-12-06-i1b-picker-glass-jarvis.md`, pushed on that branch.

Read with `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relay-615-i1b-picker-glass.md`, then
`git fetch origin claude/ot127-i1b-picker-glass && git diff b22f5714f 76223fac5` (Seat M's branch, head
`76223fac556da1bbd3da12e95b3315cfd1ab0961`, one commit, 7 files: `userland/neo-atrium/src/picker_glass.rs`, its tests,
the `picker-glass` feature, `lib.rs`, `Cargo.lock`, two PNGs). The design is
`docs/THINK-2026-12-04-interface-i1-capabilities.md` §2; the picker state it draws is Seat L's `picker-core`, which
this commit doesn't change. RAG: `http://127.0.0.1:8404/health`; if it's down, note it and read the files.

Answer pass/fail with `file:line`; a concrete input for any fail.

1. **Feature off.** Without `picker-glass`, neo-atrium builds and behaves as on main, and `picker-core` is not a
   dependency.
2. **Words come only from the picker.** Every string drawn comes from `Picker::rows()`, `Mode::title` or a fixed
   string in this module; nothing an app supplies is drawn as panel text.
3. **The suggestion only labels its row.** Arthur's suggestion changes a row's label, never which row is selected or
   what Pick returns; the chip-text control test proves the drawn row is the owner's pick.
4. **Clicks equal keys.** A click on any row produces exactly the Up/Down + Pick key sequence for that row from every
   starting selection, and a click outside the rows picks nothing.
5. **Drawn outside every client.** The panel and halo are drawn by the compositor over the dimmed room, not inside a
   client rect; outside the panel frame the output equals the dimmed room exactly, so no client pixel shows through
   the panel.
6. **Contrast.** Text meets WCAG 4.5:1 over both a white and a black room behind the glass; say how the worst case is
   computed.
7. **Damage.** A damage repaint gives the same pixels as a full paint (including the two KATs ported from the
   2026-12-04 draft).
8. **Bounds.** No out-of-range write for any panel size and row count `picker-core` allows (zero rows, the maximum,
   long names, a frame smaller than the panel).
9. **The tests can fail.** Name a plausible defect in items 2 to 8 that none of the 16 KATs would catch.
10. **Pictures.** The two PNGs record how they were made (generator and command), per the relay-569 finding.

The RETURN is docs-only: no close-gate run and no disk reclaim.
