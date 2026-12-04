<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 447: Janus, #129 (OT-61 S2), a narrow re-check of check 7 (2026-12-04)

**MODEL** GPT-6.1-Sol, **EFFORT** medium.
Why: it re-checks your own relay-437 finding, on a two-commit fix range.

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail.

- **Head:** `e94fa937` on `claude/ot61-s2-script-layout`, rebased on `main` `348fb843`. Full tier green on all 4
  shards: run 47263840730.
- **Fix range:** `46255486..e94fa937`, two commits: `ae1c3c1b` (the first fix, "after Complete") and `e94fa937`
  (the anchor moved to the script's `console.log` send stamp).
- **Your last RETURN:** `Plans/RETURN-2026-12-04-pr129-review-janus.md`.

**What changed since your review, and the PM's ruling.** Your finding stands: check 7 didn't enforce ordering. The
first fix required a display list after `LoadStatus::Complete`. The full tier then showed that correct Servo never
sends one: in servo-script 0.8.0, the display reflow is released when the page source finishes
(`allow_layout_if_necessary`), about 180 to 190 ms before `Complete`, which comes from the queued `fire_complete` task,
and nothing redraws after it. So the PM ruled: check 7 requires a display list strictly after the script's
`console.log` send stamp. The script logs after its DOM mutation, so that list is the script thread laying out the
mutated DOM. A post-load redraw is a check for S3's rendering-loop rung.

**Items:**
- [ ] **The predicate:** `check7_logic::displayed_after` requires a list stamped strictly after the first console
  message's stamp.
  - Both stamps are taken on the script thread at send.
  - Your original counterexample (a list only before the anchor) now fails check 7.
- [ ] **The pump:** it waits for such a list and for `Complete`, bounded by the same timeout. It doesn't stop on any
  earlier list.
- [ ] **The host tests** (`tools/xtask/src/s2_check7_tests.rs`): before-only fails; after passes; no log stamp fails;
  the same instant fails; no list fails. The before-only case would pass under the old any-list predicate.
- [ ] **The ruling's premise:** from the vendored servo-script source, confirm or refute that a display list is sent
  at page-source completion and `LoadStatus::Complete` later, with no list due after it for this page. If you
  refute it, say what ordering correct Servo guarantees.
- [ ] **The CP table:** CP-58 is now "Leaves", because the 20 ms timer isn't on S2's path. Say whether that's right.
- [ ] **Nothing else weakened:** checks 1-6, 8 and 9 are as you reviewed them.

**RETURN:** `Plans/RETURN-2026-12-04-pr129-check7-recheck-janus.md` on `codex/pr129-check7-recheck-janus`.
