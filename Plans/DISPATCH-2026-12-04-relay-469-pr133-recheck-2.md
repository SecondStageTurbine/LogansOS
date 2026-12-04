<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 469: Atlas, #133 (OT-127 I0, the Workfield), the second re-check (2026-12-04)

**MODEL** GPT-6-Luna, **EFFORT** high.
Why: contained window-manager code, with no SMP core and no new syscall. Jarvis found these items (relays 450 and
460) and is on a long research relay, so this re-check comes to you. Read his RETURN first; you are checking that
each finding is closed, not reviewing the PR afresh.

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail.

- **Head:** `b57ff064` on `claude/ot127-i0-workfield`. **Fix range:** `53689e25..b57ff064` (the branch was rebased
  first: `f441f67b` became `53689e25`). Full tier green on all 4 shards: run 47373576699.
- **The findings:** `Plans/RETURN-2026-12-04-pr133-recheck-jarvis.md` on `main`, items 3, 4 and 5.

**Items:**
- [ ] **A Lens that dies after it opened** is noticed: the WM polls for its exit, releases its membership, hides
  it and closes its session. Its Workfield and Arthur's tether are left as the PR body says. Give the lines, and
  say how soon after the death the release happens and what bounds it.
- [ ] **Arthur's containment releases his membership** at the point he is reaped, not when the client loop ends.
  Jarvis's input (open `list /`, launch Terminal and keep it, kill Arthur) now leaves no member for a dead client.
- [ ] **The scenario `desktop_workfield_death_boot` can fail:** it starts from the death (it kills the Lens), not
  from the release call. Removing either release makes it fail.
- [ ] **A reused slot inherits nothing.** A member's key carries the slot **and** its generation, the generation
  changes on every reuse, and every comparison (membership, front, tether, frame lookup) uses both. Name any
  comparison that still uses the slot alone.
- [ ] **The cap of eight never evicts the Workfield in front.** Jarvis's input (turns 1 to 8, turn 1 in front, open
  turn 9) keeps turn 1 and drops turn 2. Say what happens when all eight hold the front surface's members in turn
  (it can only be one), and when the front surface is in no Workfield.
- [ ] **The four KATs and the scenario** each fail under the mutation the PR names. Try at least two yourself.
- [ ] **Nothing weakened** in the fix range. `DESKTOP_SCENARIOS` going to 60 is an addition.

**RETURN:** `Plans/RETURN-2026-12-04-pr133-recheck-2-atlas.md` on `codex/pr133-recheck-2-atlas`
(`git fetch origin && git checkout -B codex/pr133-recheck-2-atlas origin/main`).
