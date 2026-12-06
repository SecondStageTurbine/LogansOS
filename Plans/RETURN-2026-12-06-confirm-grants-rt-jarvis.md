<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 628: confirm and grants Reduce Transparency (Jarvis)

Reviewed the named Seat M RT commits:

- Confirm: `claude/ot127-i1c-confirm-rt` `c4c9f5705..3a91cfc83` (#184).
- Grants: `claude/ot127-i1a-grants-rt` `68a9b0251..db1e0e582` (#185).

## Confirm panel

1. **RT room independence — PASS.** The KAT compares every pixel in the
   panel's inset interior over white and busy rooms; Glass's discriminator
   differs at a panel point. The test also compares sampled off-panel RT
   pixels against Glass. `userland/neo-atrium/src/confirm_panel_tests.rs:478-507`.
2. **RT text contrast — PASS.** The test checks primary and secondary text on
   the panel, plus primary text on focused and unfocused button grounds, at
   4.5:1 or higher. `userland/neo-atrium/src/confirm_panel_tests.rs:510-540`.
3. **Glass text contrast — FAIL / OPEN.** The requested Glass
   every-text-pixel contrast KAT is not present in the reviewed ref. The
   available contrast test constructs `rt_geometry()` and checks only RT
   grounds. `userland/neo-atrium/src/confirm_panel_tests.rs:516-538`.
   Seat M's Glass KAT SHA was not available in the current remote refs.
4. **Damage repaint — PASS.** Full-screen tiled repaint and focus-change
   damage repaint equal the full paint. `userland/neo-atrium/src/confirm_panel_tests.rs:543-557`.
5. **Glass unchanged — PASS.** Rendered `confirm_preview` from base
   `c4c9f5705` and head `3a91cfc83`; output PPMs were byte-identical (`cmp`).
   The default geometry remains Glass. `userland/neo-atrium/src/confirm_panel.rs:340-348`.
6. **RT implementation — PASS.** RT disables blur and uses the opaque
   `RT_PANEL` under the panel; Glass follows the existing blur path.
   `userland/neo-atrium/src/confirm_panel.rs:471-507`.

## Grants panel

1. **RT room independence — PASS.** The KAT compares every pixel in the
   panel's inset interior over white and busy rooms, confirms a Glass
   discriminator, and checks sampled pixels outside the frame against the
   untouched room. `userland/neo-atrium/src/grants_panel_tests.rs:580-614`.
2. **RT text contrast — PASS.** The test checks both text colours against
   panel and selected-row grounds at 4.5:1 or higher.
   `userland/neo-atrium/src/grants_panel_tests.rs:620-634`.
3. **Glass text contrast — FAIL / OPEN.** The requested Glass
   every-text-pixel contrast KAT is not present in the reviewed ref; the
   available test checks the RT geometry only. `userland/neo-atrium/src/grants_panel_tests.rs:620-633`.
   Seat M's Glass KAT SHA was not available in the current remote refs.
4. **Damage repaint — PASS.** Tiled, selection-change, and list-change damage
   repaints equal full paints. `userland/neo-atrium/src/grants_panel_tests.rs:637-666`.
5. **Glass unchanged — PASS.** Rendered `grants_preview` from base
   `68a9b0251` and head `db1e0e582`; output PPMs were byte-identical (`cmp`).
   The default geometry remains Glass. `userland/neo-atrium/src/grants_panel.rs:382-392`.
6. **RT implementation — PASS.** RT disables blur and uses the opaque
   `RT_PANEL` under the panel; Glass follows the existing blur path.
   `userland/neo-atrium/src/grants_panel.rs:605-649`.

## Runs and heads

- `cargo test --manifest-path /tmp/jarvis-confirm-rt/Cargo.toml -p neo-atrium confirm_panel_tests::reduce_transparency` — 3 passed.
- `cargo test --manifest-path /tmp/jarvis-grants-rt/Cargo.toml -p neo-atrium grants_panel_tests::reduce_transparency` — 3 passed.
- Both preview render pairs passed byte-for-byte `cmp`.
- `origin/claude/ot127-i1c-confirm-rt` remained `3a91cfc83d675969aa1250990e88d59b20e13e47`.
- `origin/claude/ot127-i1a-grants-rt` remained `db1e0e582465e06e3c59f30a54a0ad3b9815753b`.

**Verdict:** The RT forms pass their implemented KATs and preserve the Glass
previews. Relay 628 is not fully clear: both requested Glass contrast KATs
remain open until Seat M's named revisions are available and checked.
