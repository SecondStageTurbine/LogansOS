<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 536: #186 narrow re-check (2026-12-05)

**Seat:** Jarvis. **Branch:** `codex/pr186-recheck-jarvis`.
**Reviewed head:** `0204c81fdd6853b7c7cfc7848675551a1a2eb3fe`.
**Fix range:** `21223739..0204c81f`.
**Scope:** the five failures/partial passes in `Plans/RETURN-2026-12-05-pr186-i2a-jarvis.md`, against the checklist in `Plans/DISPATCH-2026-12-05-relay-535-pr186-i2a-undo-trail.md`. Relay 536's explicit re-check branch and RETURN path supersede that dispatch's original delivery names. Read the current PR body at https://github.com/SecondStageTurbine/LogansOS/pull/186, including its explanation of the changed KAT expectation. All source references below are at the reviewed head.

**Verdict: PASS for this narrow re-check. All five prior findings CLOSED; none OPEN.** This is the host model/drawing rung I2a; WM execution remains I2b.

1. **CLOSED — failed actions armed.** `userland/neo-atrium/src/undo_trail.rs:88` requires `ACTION_DONE` before an available matching undo can arm a bead. The original input (turn 4, failed action seq 11 plus available undo seq 11) now produces Plain and an empty plan. Regression: `userland/neo-atrium/src/undo_trail_tests.rs:391`. The existing nonzero sequence match and plain behavior without an undo entry remain at `undo_trail.rs:86` and `undo_trail.rs:91`.

2. **CLOSED — failure did not stop the remaining plan.** `userland/neo-atrium/src/undo_trail.rs:178` adds `apply(seq, UndoResult)`: Failed records the refused sequence and returns false; `undo_trail.rs:167` then suppresses the plan until reset (`undo_trail.rs:136`). Undone/Gone mark the bead used and return true. The original `[13, 11]` case now stops at Failed(13), leaves 13 armed, and offers no 11; the KAT also checks the refusal line and reset/success paths at `userland/neo-atrium/src/undo_trail_tests.rs:420`. Newest-first reversal remains at `undo_trail.rs:171`, with explicit hand-derived `[13, 11]` at `undo_trail_tests.rs:126`. The WM must honor the returned stop signal when consuming a previously obtained plan.

3. **CLOSED — seventh, undrawn bead could be planned.** `userland/neo-atrium/src/undo_trail.rs:99` caps the sorted model beads to the same `MAX_STEPS` used by the drawing at `userland/neo-atrium/src/workfield.rs:313`. With seven armed actions seq 20 through 26, repeated back steps plan exactly `[25, 24, 23, 22, 21, 20]`; hidden seq 26 is excluded. Regression: `userland/neo-atrium/src/undo_trail_tests.rs:445`. This closes the specific hidden-step finding; it does not claim WM refresh/selection wiring has been implemented.

4. **CLOSED — drag arithmetic overflow.** `userland/neo-atrium/src/undo_trail.rs:149` widens before multiplication and rounding. On the 64-bit target, with the model capped at six beads, even `usize::MAX * 6 + usize::MAX / 2` fits comfortably in u128. Clamping keeps the rounded result within `0..=n`; zero denominator/empty trail return at `undo_trail.rs:145`. The original two-bead extreme input now lands at now; zero and half fractions land at 0 and 1. Regression: `userland/neo-atrium/src/undo_trail_tests.rs:476`; existing beyond-end/zero-denominator checks remain at `undo_trail_tests.rs:142`.

5. **CLOSED — replacing displayed marks left stale pixels.** `userland/neo-atrium/src/scene.rs:473` captures the old turn before replacing marks, and `scene.rs:476` damages exactly the shown trail when either old or incoming turn matches it. The original turn-4-marked → turn-5-marked input now repaints to the plain full-frame reference, checked at `userland/neo-atrium/src/undo_trail_tests.rs:510`. Unchanged marks and replacement between two unshown turns still cause no damage (`undo_trail_tests.rs:271`, `undo_trail_tests.rs:282`). The no-mark/clear/other-turn pixel identity KAT remains at `undo_trail_tests.rs:246`. Feature exclusion remains at `userland/neo-atrium/src/lib.rs:217` and `userland/neo-atrium/src/scene.rs:466`.

## Changed KAT: correction, not weakening

**PASS.** The assertion at `userland/neo-atrium/src/undo_trail_tests.rs:277` previously expected no damage after replacing shown turn 4's marks with turn 9's. There is a single stored mark set (`userland/neo-atrium/src/scene.rs:205`), so that replacement removes turn 4's visible markings. A repaint is required. The new exact expectation is `[trail]`, not a relaxed predicate; the new turn-9 → turn-7 leg retains the valid no-damage case. The separate whole-frame comparison at `undo_trail_tests.rs:521` independently verifies that damaged-region repaint removes the old pixels.

I temporarily restored only the old damage predicate in a detached review worktree. Both `setting_marks_damages_the_trail_only` (line 277) and `replacing_the_shown_marks_repaints_the_trail` (line 521) failed; `no_marks_draws_the_i0_trail_bit_for_bit` still passed. Restored the reviewed source afterward. Thus the amended expectation detects the original bug rather than accepting it. Other pre-existing expected values and pixel thresholds are unchanged in the fix range. New expected sequences, states and drag positions follow directly from the stated fixtures and arithmetic.

## Validation

At the exact reviewed head in a detached worktree, using repository-pinned `nightly-2026-04-16`, target `x86_64-unknown-linux-gnu`:

- `cargo test -p neo-atrium --target x86_64-unknown-linux-gnu --features undo-trail`: **107 passed, 0 failed, 4 ignored** (existing opt-in preview/performance tests).
- `cargo check -p neo-atrium --target x86_64-unknown-linux-gnu --no-default-features`: **PASS**.
- Same check with `--features workfield` (undo-trail off): **PASS**.
- Damage-predicate mutation, `cargo test ... --lib marks`: **two expected failures**, described above; restored-source marks tests rerun afterward: **3 passed, 0 failed**.

Only this RETURN is delivered; no implementation changes.
