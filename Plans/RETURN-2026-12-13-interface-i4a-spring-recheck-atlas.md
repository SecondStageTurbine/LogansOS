<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 932: interface I4a spring narrow re-check

Reviewed `claude/ot127-i4a-spring` at the requested range `95326aa9d..b024753f5` (the named one-commit change; tip `b024753f5`). Host only.

## (2) Matrix bounds and exact step arithmetic — CLOSED

- `Spring::m` is private (`userland/neo-atrium/src/spring.rs:102-106`). Production construction goes through `Spring::new` and `from_q30`; the latter is crate-private and clamps every oracle entry to `±M_MAX` (`:108-123`). `matrix()` returns a copy, so callers cannot mutate it.
- `every_spec_in_the_domain_has_a_bounded_matrix` sweeps all durations 16–10,000 ms and bounce values −500 to 500 in increments of 25, plus out-of-range duration/bounce edge inputs (`userland/neo-atrium/src/spring_tests.rs:253-281`). It asserts the bound and reports a worst entry below 1.25 Q30, against the allowed 4.0.
- In `step_exact`, each product is bounded by `2^32 × 2^25 = 2^57`; two products plus rounding fit below `2^58` in i128. After the Q30 shift, the result is within `2^28`. `steps_at_the_domain_corners_are_exact` checks all seven selected x and u edge values for each named spring and all 16 sign combinations of the limiting matrix (`spring_tests.rs:284-310`). The result is explicitly clamped to the i64 range before conversion (`spring.rs:141-148`), so the conversion cannot truncate or wrap. Public `step` also clamps its input and output state (`:131-134`).

## (3) Entry-point domain handling and in-domain behavior — OPEN

`at_rest` clamps its position (`spring.rs:229-237`); `retarget` clamps the current value and target, while their difference is bounded by `X_MAX` (`:263-269`); `jump` delegates to `at_rest` (`:280-282`). `fling` clamps the input before addition and clamps the sum (`:273-276`), so the bounded addition is exact. `step` clamps displacement and velocity state, but `Motion::step` does not clamp the resulting *position* returned by `self.value()` (`:285-297`).

Concrete input: `Motion::at_rest(Spring::new(SNAPPY), POS_MAX)`, then `fling(U_MAX)`, then one `step()`. The SNAPPY matrix's x-from-u entry is `757360232` (`spring_tests.rs:22`); this produces displacement `11,833,754`, so the returned position is `28,610,970`, greater than `POS_MAX = 16,777,216`. The existing boundary test permits this broader position (`spring_tests.rs:347-350`), so the stated position-domain guarantee is not enforced by `Motion::step`.

The requested outside-domain inputs are present in tests: all-`i64::MIN` matrix and state, SNAPPY from `i64::MAX`, retarget from `i64::MAX` to `i64::MIN`, and fling at `i64::MAX` followed by one (`spring_tests.rs:313-344`). The same test checks exact in-domain fling additions (`-1` after reaching `U_MAX`, and `-1` addition after a prior positive velocity). Existing literal oracle sequences remain unchanged and pass: `the_integer_steps_are_the_oracles` (`:47-98`), with literal frame values. I read relay 919 item 1's sequences as these unchanged expected arrays in the reviewed tree.

## Tests

Ran `cargo test -p neo-atrium --features spring` on the host: **133 passed, 0 failed, 3 ignored**. No QEMU or target build run.

Cleanup: removed the temporary review worktree after the RETURN push; left the pre-existing untracked worker content untouched.
