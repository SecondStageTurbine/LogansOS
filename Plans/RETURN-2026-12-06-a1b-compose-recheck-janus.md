<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 643 RETURN: a1b compose re-check (Janus)

Target: `claude/a1b-compose-plan`, `659531cc7..85f9810fe` (one commit).

## Result

**OPEN** — The plan and its KAT now enforce screen clipping. The commit contains no production call site of `Windows::plan`, so whether production callers pass the real screen cannot be checked from this revision.

- `userland/neo-atrium/src/windows.rs:545-548`: `plan` receives `screen`, intersects `r` with it before checking emptiness or constructing entries. Every subsequent intersection is with that clipped `r`, so no produced entry can extend outside the screen.
- `userland/neo-atrium/src/windows_tests.rs:806-834`: `the_plan_stays_on_the_screen` pins `(799,599,2,2)` on an 800x600 screen to exactly `(Base,(799,599,1,1))`, checks hand-computed entries for a row extending past the right edge, and checks empty results for empty and wholly off-screen rectangles.
- Verified: `cargo test -p neo-atrium --features windows --lib the_plan_stays_on_the_screen` passes at `85f9810fe`.
- Verified M9: removing `let r = r.intersect(&screen);` makes the same test fail at line 809; the actual entry is `(Base,(799,599,2,2))` instead of the expected clipped `(Base,(799,599,1,1))`.
- Caller check: searching all `userland/neo-atrium/src` in `85f9810fe` finds no production call site of `Windows::plan`; occurrences are the definition and test calls. Therefore real-screen arguments from callers remain unverified at this commit.
