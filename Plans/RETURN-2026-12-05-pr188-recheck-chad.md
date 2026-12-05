<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 542 — #188 bounds and termination re-check (Chad)

Reviewed `7d0c05a9fd158030852013bc9b0c07c98e193076` on
`claude/ot127-i4-spring`. This is the requested narrow re-check of Chad's
relay-538 bounds and termination FAILs under
`Plans/DISPATCH-2026-12-05-relays-537-538-pr187-pr188.md`.
Per relay 542, this RETURN is on `codex/pr188-recheck-chad`, based on fetched
`origin/main`, using the replacement RETURN filename requested in that relay.
All source line references below refer to the reviewed head.

**Verdict: both prior FAILs CLOSED.**

1. **Bounds — CLOSED / PASS.**
   `userland/neo-atrium/src/spring.rs:42` defines `MAX_POS = 2^20` pixels;
   `:48-54` define the position and Q16 clamps. `Spring::at()` clamps before
   storing the initial position (`:78-82`), and `set_target()` clamps before
   scaling the target (`:88-92`). The prior concrete failure,
   `Spring::at(0).set_target(1_i64 << 47)`, now selects `MAX_POS` and settles
   there; its regression is at `spring_tests.rs:125-138`, including `i64`
   extremes. The supported input policy is saturation to ±1,048,576 pixels.

   `MAX_Q = 2 * MAX_POS * 65536 = 2^37` (`spring.rs:44`), enforced after
   retargeting at `:92` and after both matrix updates at `:104-105`.
   State is private (`:58-64`). Each coefficient magnitude is below 65536,
   so each multiplication is below `2^53` in magnitude, with ample room for
   rounding and the two-term sums. Retargeting's intermediate subtraction
   is bounded by `2^38`; `.abs()` at `:106` cannot encounter `i64::MIN`.
   Checked arithmetic is unnecessary here because the guards establish
   these bounds before arithmetic. `position()` (`:114-115`) is likewise
   safe: its conservative bound is ±`3 * MAX_POS`. The API clamps initial
   positions and targets; this is not a claim that every moving output is
   itself clamped to ±`MAX_POS`.

2. **Termination — CLOSED / PASS.**
   `userland/neo-atrium/src/spring.rs:46` states `MAX_SETTLE_FRAMES = 64`.
   Once both state components are below half a pixel, `:106-108` snaps both
   to zero, making `settled()` true (`:127-128`) and `position()` exactly the
   clamped target. The bound applies after the last retarget; continual
   target changes need not settle.

   The added sweep (`spring_tests.rs:175-195`) covers distances 1–2048,
   powers of two through the full `2^21` width, and full width minus one,
   from both ends. It requires exact final position and at most 64 frames.
   The retarget KAT (`:144-167`) exercises changes every 1, 2, 3, 5, 8, and
   13 frames and checks settling after changes stop.

   Independently, I exhaustively exercised all integer distances
   0–2,097,152 in both directions (4,194,306 cases): worst settling time
   **61 frames**, exact target in every case. Translation does not affect
   the offset recurrence, so this covers all integer rest-to-rest distances
   in the supported range. I also exercised 100,000 deterministic sequences
   of repeated retargets, including `i64::MIN`/`MAX` inputs, checking a copy
   for exact settling after each sequence segment: worst **60 additional
   frames**. This stress sample is not exhaustive over retarget histories.

Validation: extracted the exact reviewed `spring.rs` and `spring_tests.rs`
into a temporary standalone Rust harness. Ran
`rustc +1.88.0 --edition=2024 --test -O -C overflow-checks=yes` and its test
binary: **9 passed, 0 failed** (eight repository KATs plus the independent
exhaustive/stress test). The harness supplied the float oracle's `libm::exp`
and `libm::round` names through host `f64::exp`/`round`; production integer
code and repository assertions were unchanged. This was a focused harness
run, not a full Cargo/workspace build.

The diff from `6e12c02c6` to the reviewed head changes only the spring and
its tests. Existing coefficient, 1,000-pixel curve, retarget, Reduce Motion,
and rest assertions remain intact (`spring_tests.rs:19-112`); no existing
assertions were weakened. The prior-art derivation remains at
`spring.rs:5-17`. No production source changes were made in this review.
