<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 538 — #188 I4 spring (Chad)

Reviewed `claude/ot127-i4-spring` at `6e12c02c6`, as required by
`Plans/DISPATCH-2026-12-05-relays-537-538-pr187-pr188.md`. This RETURN is on
`codex/pr188-spring-chad`, based on fetched `origin/main`. All source
references below are at the reviewed head. I inspected the source and KATs;
I did not run tests.

**Verdict: FAIL.** The ordinary 1,000 px case and Reduce Motion path are
covered, but unchecked public inputs overflow the Q16 arithmetic. The dispatch
asks for a named safe range and guard; neither is present.

1. **Correctness — PASS for the specified 1,000 px case.**
   `userland/neo-atrium/src/spring.rs:5-17` states the critically damped
   closed form and its one-frame matrix derivation. The Q16 constants are at
   `:26-34`; the independent floating-point KAT recomputes each coefficient
   from that closed form at
   `userland/neo-atrium/src/spring_tests.rs:10-27`. The 1,000 px KAT checks
   every drawn frame against the exact curve within 1 px, monotonic motion,
   no overshoot, and exact settling at `:29-64`. Its frame bound is 34, also
   asserted at `:52-64`. Retargeting preserves position and velocity at
   `spring.rs:66-71`, exercised at `spring_tests.rs:67-92`.

2. **Termination — FAIL for the unrestricted public input domain.**
   The demonstrated 1,000 px move settles in 34 frames (`spring_tests.rs:52-64`),
   but there is no supported input range or global frame bound. Concrete
   input: `let mut s = Spring::at(0); s.set_target(1_i64 << 47);` The target
   scaling at `spring.rs:70` overflows `i64` (panics with overflow checks; wraps
   otherwise), invalidating the invariant needed to settle on the requested
   target. The same input is the bounds failure below.

3. **Bounds — FAIL.**
   `spring.rs:47-53` multiplies and rounds without checked arithmetic;
   `:67-70` scales targets and subtracts without bounds checks; `:82-84`
   multiplies and adds state terms and calls `.abs()` without guarding
   `i64::MIN`. There is no documented safe range or input guard. For the
   concrete target `1 << 47` from rest at zero, `target * ONE` at `:70`
   overflows. Thus the implementation cannot name a safe range that its API
   enforces.

4. **Reduce Motion — PASS.** `Spring::jump()` clears offset and velocity at
   `spring.rs:73-77`; the KAT verifies immediate target position, settled
   state, zero-motion next step at `spring_tests.rs:94-102`.

5. **Prior-art note / nothing weakened — PASS, with provenance limited to the
   checked diff.** The module documents the textbook closed form and derives
   the one-frame matrix from it at `spring.rs:5-17`; the four-file change adds
   the spring module, feature gate, and KATs without modifying existing
   behavior. The non-test module is feature-gated at
   `userland/neo-atrium/src/lib.rs:210-213`; tests are included under `cfg(test)`
   at `:222-223`. No copied implementation is apparent in the reviewed diff;
   the repository cannot independently establish the author's provenance.

Close the bounds and termination gaps by defining and enforcing a safe
position/velocity range (with checked arithmetic), then state and verify the
settling-frame bound for that range. No source changes were made in this
review.
