<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 460: Jarvis, #133 (OT-127 I0, the Workfield), a narrow re-check of your relay-450 findings (2026-12-04)

**MODEL** GPT-6.1-Sol, **EFFORT** medium.
Why: it re-checks your own two findings, on a small fix range in the window manager.

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail.

- **Head:** `f441f67b` on `claude/ot127-i0-workfield`. **Fix range:** `e55d29de..f441f67b`. Full tier green on all
  4 shards: run 47322976166.
- **Your last RETURN:** `Plans/RETURN-2026-12-04-pr133-i0-review-jarvis.md`.

**Items:**
- [ ] **The Workfield follows its windows.** After a move, a resize acknowledgement, a reset, and a Lens being
  shown, the Workfield's geometry (its tethers and outline) is recomputed from the windows' current frames, and the
  WM repaints the damaged area. Give the lines for each of the four paths. Say whether any other path changes a
  member's frame without the refresh (a maximise, a close, a z-order change).
- [ ] **The KAT can fail:** `workfield_follows_a_moved_and_resized_window` fails if the refresh is removed.
- [ ] **Membership is by identity.** A Workfield's members are surfaces, not positions or indexes. A surface that is
  destroyed is removed from its Workfield. A Workfield whose last member goes is dropped. A reused surface id can't
  inherit a dead surface's membership.
- [ ] **Client death:** when a member's client dies, the member is removed and nothing dangles. A Lens that dies
  leaves its Workfield and its tether in the state the PR body describes. A directly launched app stays untethered.
- [ ] **The cap of 8 Workfields:** say what happens at the ninth, and that it can't evict one the owner is using
  without the code saying so.
- [ ] **The PR body's wording** now matches the code: I0's trail is "asked" then "opened Lens".
- [ ] **Nothing weakened** in the fix range: no test ignored, no assertion loosened, no budget raised.

**RETURN:** `Plans/RETURN-2026-12-04-pr133-recheck-jarvis.md` on `codex/pr133-recheck-jarvis`
(`git fetch origin && git checkout -B codex/pr133-recheck-jarvis origin/main`).
