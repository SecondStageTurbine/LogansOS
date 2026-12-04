<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 450: Jarvis, #133 (OT-127 I0), the review of the Workfield (2026-12-04)

**MODEL** GPT-6-Luna, **EFFORT** high.
Why: it is contained userland window-manager code, with no SMP core and no new syscall.

You are Seat M's standing reviewer, and you wrote one of the two July visions this builds
(`docs/THINK-2026-07-08-gui-vision-jarvis.md`). So one item below asks about fidelity to the ratified synthesis.
Review what the code does, not what you would have designed.

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail.

- **Head:** `e55d29de` on `claude/ot127-i0-workfield`. Full tier green on all 4 shards: run 47288286692.
- **Design:** `docs/THINK-2026-12-04-interface-gap-and-ladder.md` (rung I0, and §6 with J.c.'s choices: Q1 A, a
  Workfield is ordinary windows tethered to the intent by lines of light). J.c.'s amendment also applies: the
  windowed desktop stays first-class, and the intent layer goes on top.
- **Screenshot:** `docs/screenshots/desktop-i0-workfield.png` on the branch.

**Items:**
- [ ] **The Workfield model** (`userland/neo-atrium/src/workfield.rs`):
  - a Workfield is one turn's intent plus the surfaces it opened;
  - turns are numbered by the WM, and a surface belongs to at most one Workfield;
  - a window the owner opened directly belongs to none, and behaves exactly as before;
  - closing a surface, or the client dying, leaves no dangling member. Give the input for each edge case the tests
    cover, and name any that isn't covered.
- [ ] **The scene** (`userland/neo-atrium/src/scene.rs`): the heading, tethers and trail are drawn from the model
  only. Nothing is drawn for a Workfield with no surfaces left. The tethers follow a moved or resized window.
- [ ] **The title-band fix** (commit `26458332`): the title shows the front client and its trust state, not always
  "Arthur · owned". It is the last step of a switch, so the serial order of
  `DESKTOP apps front client=` matches `main` (the earlier red in `desktop_apps_arthur_yield_hang_boot`).
- [ ] **The seam with Seat L** (THINK §4): this PR reads no grant record, action log or undo record yet, and makes no
  capability decision. The trail's "nothing to undo: read-only" comes from what the turn did, not from a guess.
- [ ] **The scenario** (`desktop_workfield_boot`): it can fail. A run where the Workfield isn't drawn, or the tether
  or trail is missing, fails the framebuffer check. Give the failing input.
- [ ] **Kill-switch:** with the feature off, the desktop is bit-for-bit what it was. Give the `file:line` of each
  gate. The kernel changes are only the Cargo feature and the harness lines.
- [ ] **Fidelity:** does it match the ratified synthesis's Workfield (one intent and everything it touched) and
  J.c.'s Q1 choice? Name any departure. A departure is a note for the PM, not a fail, unless it contradicts §6.
- [ ] **Nothing weakened;** the PR body's claims match the code.

**RETURN:** `Plans/RETURN-2026-12-04-pr133-i0-review-jarvis.md` on `codex/pr133-i0-review-jarvis`
(`git fetch origin && git checkout -B codex/pr133-i0-review-jarvis origin/main`).
