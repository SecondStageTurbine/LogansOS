<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 535: #186 OT-127 I2a undo trail (2026-12-05)

**Seat:** Jarvis. **Date:** 2026-12-05. **Branch:** `codex/pr186-i2a-jarvis`.
**Reviewed:** #186 at `21223739409c99a9187407bfe9a9093ab475902b` on `claude/ot127-i2a-undo-trail`; design `docs/THINK-2026-12-05-interface-i2-undo-trail.md` on `origin/main`; dispatch `Plans/DISPATCH-2026-12-05-relay-535-pr186-i2a-undo-trail.md`.

## Summary

| Checklist | Verdict |
|---|---|
| Only undoable steps are offered | **FAIL** — an undo entry can arm an action that did not complete |
| Order and failure stop | **PARTLY PASS** — newest-first; no failure-result handling to stop the remaining plan |
| Selection after trail change | **FAIL** — trails longer than the six displayed steps can be planned without preview |
| Bounds | **FAIL** — drag fraction arithmetic can overflow |
| Kill-switch and damage | **PARTLY PASS** — no-mark path is preserved; replacing marks can leave stale pixels |
| Hand-derived KAT expectations | **PASS, with gaps** — stated fixture expectations follow the hand-built entries; missing cases leave the failures above uncovered |

## Findings

1. **FAIL — only completed actions should be armed.** `undo_trail.rs:58-71` filters actions by kind and matches an available undo record by sequence, but does not require the action outcome to be `ACTION_DONE`. Concrete input: for turn 4, an `Action` with outcome `ACTION_FAILED`, `log_seq = 11`, plus an `Undo` with outcome `UNDO_AVAILABLE`, `log_seq = 11` produces an armed bead at seq 11. The dispatch defines `log_seq` as the Done record's sequence; this input therefore must not be offered.

2. **PARTLY PASS — plan order is newest first, but failure cannot stop it.** `undo_trail.rs:127-149` filters the preview to armed beads and reverses their sequences, so the ordering passes. The model has no result type or failure transition: `mark_used(log_seq)` unconditionally changes an armed bead to Used, and `plan()` then continues to return the other armed beads. Concrete input: with armed seqs 11 and 13 both previewed, `plan()` is `[13, 11]`; if `undo(13)` returns `Failed`, there is no way to record that failure and stop before seq 11. The design requires stopping after the first failure.

3. **FAIL — the owner can be offered a hidden step.** `undo_trail.rs:56-81, 127-140` builds and plans every action, while `workfield.rs:26-27, 313-314` draws at most `MAX_STEPS = 6`. Concrete input: seven armed actions in one turn. After stepping back to the seventh bead, `plan()` contains that bead's sequence, but the Workfield draws only the first six; the owner cannot preview the planned step. The model and drawing need a shared bound or a representation that keeps all planned steps visible/selectable.

4. **FAIL — drag arithmetic can overflow.** `undo_trail.rs:116-125` multiplies the clamped numerator by the number of beads and adds half the denominator before dividing, without checked or saturating arithmetic. Concrete input: a two-bead trail and `drag_to(usize::MAX, usize::MAX)` overflows at `num.min(den) * n` (panic in checked builds, wrap in unchecked builds).

5. **PARTLY PASS — no marks preserves I0, but replacing marks can miss damage.** `scene.rs:463-478` damages the displayed trail when the incoming `turn` matches it. It replaces the single stored mark set first, though, so changing marks for another turn clears the displayed turn's marks without damaging its trail. Concrete input: show turn 4, set turn 4 marks, then call `set_trail_marks(5, Some(...))`; turn 4 now paints without marks, but no trail damage is queued. The no-mark paint and the existing KATs at `undo_trail_tests.rs:225-240` cover unchanged I0 pixels and another-turn drawing from an initially unmarked state; `:243-260` cover same-turn damage and an unchanged-mark no-op, also from an initially unmarked state. The transition above needs to damage the old displayed trail region as well.

The displayed bead looks and handle are covered by the pixel KATs in `undo_trail_tests.rs:262-308`, and the split repaint case at `:292-321` compares against a full paint. Those expectations are hand-derived for the five-bead fixture, but do not exercise failed actions/results, trails beyond the draw cap, or extreme drag fractions.
