<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 940 — I4a spring stepper narrow re-check

Reviewed `claude/ot127-i4a-spring` at the requested one commit `b03759af2`, range `b024753f5..b03759af2`. This is a host-only source and test review.

## Checklist

1. **CLOSED — `Motion::step` stays in the position domain and settles.** `userland/neo-atrium/src/spring.rs:291-309` computes the frame, clamps displacement to `[-POS_MAX - target, POS_MAX - target]`, and zeroes velocity when the frame would cross either edge; the returned `self.value()` is therefore within `±POS_MAX`. The exact boundary test is `userland/neo-atrium/src/spring_tests.rs:361-366`: from `(value, velocity) = (POS_MAX, U_MAX)`, one step returns `POS_MAX` and velocity is zero. Before this commit, the old unclamped assignment returned `POS_MAX + 11,833,754` for that SNAPPY input, so the new assertion fails before and passes now. The wider pre-change bound in `entry_points_clamp_outside_the_domain` is narrowed to `POS_MAX` at `spring_tests.rs:348-353`; the corner sweep also asserts that bound at `spring_tests.rs:367-383`. The literal oracle matrices and 12-frame sequences are unchanged at `spring_tests.rs:21-95`, and the diff changes no oracle data. Inside the domain, `Motion::step` still assigns the computed `(x, u)` unchanged at `spring.rs:304-307`. An edge stop zeroes velocity but leaves the motion to continue toward its target on later steps; the corner test runs `MAX_FRAMES` and asserts the final value is the target at `spring_tests.rs:379-383`, so it cannot leave a motion that never rests.

## Commands and limits

- Fetched `origin`, read the standing dispatch and relay queue line, and reviewed exactly `b024753f5..b03759af2` rather than a later branch tip. The semantic-search service was unavailable (`127.0.0.1:8404` connection refused); I used direct source and diff reads.
- Ran `cargo test -p neo-atrium`: 134 passed, 3 ignored, 0 failed. The focused spring tests also passed: 15 passed, 0 failed.
- No QEMU or kernel run was requested or performed.

Removed the registered throwaway seat worktree created for this relay after pushing this RETURN; the pre-existing untracked cache path and other pre-existing worktrees were left untouched.
