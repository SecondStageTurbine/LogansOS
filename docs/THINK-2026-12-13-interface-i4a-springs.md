<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK addendum: I4a, interruptible springs (OT-127)

**Seat M, 2026-12-13.** Rung I4 of the interface ladder (`docs/THINK-2026-12-04-interface-gap-and-ladder.md` §2, I4):
"interruptible spring motion (a bloom you can grab mid-flight) … a spring stepper ported from Flutter's BSD
`SpringSimulation` math, integer-stepped and oracle-checked like `motion.rs`". This note covers I4a, the host-side
stepper. No surface uses it yet; I4b wires the first one.

## 1. What J.c. will see (from I4b on)

Today every transition is a fixed count of frames on an ease-out cubic (`motion.rs`, DM-1). A transition that starts
runs to its end: a second click during a window's open waits it out. With springs, a moving thing is redirected from
where it is, at the speed it has. Click again mid-bloom and the Lens turns back from that point; release a drag and the
window carries its momentum into its place. Nothing ever waits for an animation to finish.

## 2. The stepper (`userland/neo-atrium/src/spring.rs`, feature `spring`)

- **The spring.** Mass 1, stiffness `k`, damping `c`, described by a perceptual duration and bounce exactly as
  Flutter's `SpringDescription.withDurationAndBounce` (and SwiftUI's `spring(duration:bounce:)`):
  - `k = 4π²/T²`;
  - damping ratio `ζ = 1 − bounce` for a positive bounce, `1/(bounce + 1)` otherwise;
  - `c = 2ζ√k`.

  The bounce is clamped to ±0.5. Past +0.5 a spring rings for seconds, and past −0.5 it crawls.
- **One frame is a matrix.** The closed-form solution (Flutter's critical, overdamped and underdamped forms, ported as
  math) is linear in the start state. So one 60 Hz frame is a 2×2 matrix `M`, and `(x, u) ← M·(x, u)`:
  - `x` is the displacement from the target, in 1/256 px;
  - `u` is the velocity, in 1/256 px per frame.

  `Spring::new` evaluates `M` once, in `f64` through `libm` (the same on every host), and keeps it in Q30.
- **The steps are integers:** `x' = ⌊(m00·x + m01·u + 2²⁹) / 2³⁰⌋`, likewise `u'`, computed in i128. The same start
  gives the same frames on every machine, and an independent oracle checks them.
- **Interruption.**
  - `retarget(t)` keeps the value and the velocity: only the displacement is recomputed.
  - `fling(u)` adds velocity.
  - `jump(t)` is Reduce Motion, or any cut: there at once, still.
- **Rest.** Within ¼ px of the target and moving under 1/16 px a frame, the value snaps to the target and stops. Past
  600 frames (10 s) it snaps regardless. That guard is never reached by the named springs: from ±4000 px and ±200 px
  a frame, they rest within 240 frames (KAT).
- **The domain (relay 919).** The stepper holds only values inside it, and every public entry point clamps into it:
  - positions within ±2²⁴ sub-pixels (±65 536 px: four times a 16K screen's width);
  - displacements within ±2²⁵ (between any two positions);
  - velocities within ±2²⁴ a frame;
  - matrix entries within ±2³² (4.0 in Q30). The matrix is private and built only by `Spring::new`; the real
    entries are about 1.0 (tested over every duration from 16 ms to 10 s and bounce in steps of 0.025);
  - durations are clamped to 16 ms to 10 s.

  Inside the domain each product is at most 2⁵⁷, so the sum is at most 2⁵⁸ and the result at most 2²⁸: no
  overflow and no narrowing. A test proves it at every corner, for the named springs and for every sign of the
  largest matrix the type allows.

  Outside the domain:
  - `at_rest`, `retarget` and `jump` clamp the position;
  - `fling` clamps its argument, then the sum;
  - `step` clamps its inputs, then its result.

  A test covers each, including the reviewer's two inputs (an all-`i64::MIN` matrix and state, and `SNAPPY` from
  `i64::MAX`).
- **Pacing.** One step per frame (`motion::FRAME_NS`), as DM-1: a slow frame delays the motion, it never skips a step.
- **Named springs (provisional, for J.c.'s look):**

  | Name | Duration | Bounce | Use |
  |---|---|---|---|
  | `SNAPPY` | 300 ms | 0 | Something that must feel immediate: a drag's release, a panel closing. |
  | `BLOOM` | 450 ms | 0.15 | The Lens opening, a Workfield arriving. |
  | `GENTLE` | 600 ms | 0 | Ambient motion: nothing fast. |

### 2.1 One place this departs from Flutter

At bounce 0 (ζ = 1) the `f64` discriminant `c² − 4k` is a rounding error from 0, not 0. Flutter compares it with 0
exactly, so a "critical" spring may run the under- or overdamped form, and those divide by the discriminant's root.
Measured here, that cancellation costs `GENTLE` 6 Q30 units against the oracle. The module treats a discriminant
within a relative 1e-9 of 0 as critical. The oracle test fails without that.

## 3. Tests (`spring_tests.rs`, in the default test build)

- **The independent oracle:** `docs/design/interface-2026-12-13/spring_oracle.py`. It computes `exp(A·dt)` by its
  Taylor series in 60-digit decimals: a different method from the module's closed form through `libm`. It also steps
  the integers in Python's own arithmetic. Its numbers are typed into the tests; none is derived from the code under
  test.
  - The frame matrix matches the oracle within 2 Q30 units, for all three damping kinds: critical (`SNAPPY`,
    `GENTLE`), underdamped (`BLOOM`) and overdamped (400 ms, bounce −0.3).
  - The integer step, on the oracle's matrix, gives the oracle's 12 frames exactly (`SNAPPY` and `BLOOM`, 100 px from
    rest).
- A retarget keeps value and velocity; a fling adds velocity and settles back; a jump is still at once.
- Every named spring rests at its target from a grid of starts, within 240 frames.
- A critical spring released at rest never overshoots by more than the rest band.
- The matrix is smooth through bounce 0 for every duration from 50 ms to 2 s.
- The bounce clamp.
- **Mutation checks, run by hand:**
  - a wrong damping ratio (`1 − 0.9·bounce`) fails the oracle test;
  - removing the near-zero rule fails it too.

## 4. Kill-switch and gate

- Feature `spring` (neo-atrium). No image enables it, and nothing calls it, so every image is unchanged. As with the
  Workfield, the module is also in the test build, so the default workspace run carries its KATs.
- Host-only: no kernel, no WM, no scenario. Quick tier.
- No concurrency (the pitfall bank doesn't apply).

## 5. Prior art (checked 2026-12-13)

| Project | What we take | License | Checked |
|---|---|---|---|
| Flutter, `packages/flutter/lib/src/physics/spring_simulation.dart` | The parameterisation and the three closed forms, as math (no code copied: Dart) | BSD-3-Clause | master `e9c4dc6f4`, fetched raw 2026-12-13; very active (master moved past the ladder's `5a4d79d44` of 2026-12-04) |
| SwiftUI `spring(duration:bounce:)` | The same parameterisation (Flutter documents the match); nothing else | Proprietary | Design only |

The ladder's survey (§5.2) found no maintained standalone Rust spring crate.

## 6. Next: I4b

- **The first surface:** the Lens bloom and its close. A spring drives the iris radius in place of the cubic weight,
  so a second click mid-bloom turns it back.
- **The seam with DM-1:** DM-1's frame counts and its Python oracle are normative (`motion.rs`). I4b adds
  spring-driven geometry as its own mode, behind a WM feature whose off mode is DM-1 bit for bit, and a mid-spring
  capture in the motion scenarios (the ladder's I4 gate).
- J.c. judges the named springs on frames, as with the light.
