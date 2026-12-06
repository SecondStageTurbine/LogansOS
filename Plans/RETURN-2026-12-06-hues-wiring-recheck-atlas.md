<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Return: Relay 620 app hues wiring re-check (Atlas)

Re-checked `claude/ot127-i4-hues-wiring` at `36da9d45a` (`7d19f5416..36da9d45a`, one test-only commit).

## Result

**PASS — coverage is closed.** `userland/neo-atrium/src/app_hues_tests.rs:112-169` paints Glass and
ReduceTransparency scenes for all three `ChipLook` values. It compares the accent against every pixel
whose `app_inner_coverage` is 255, excluding `app_dot`, and uses a separately painted bare-chip scene
as the ground. It checks `LABEL_SECONDARY` against every pixel in the measured Inter 10 px name box
and asserts that the box contains rendered name ink.

## Checks

- **PASS — excluded pixels are explicit.** Hairline/outside pixels are excluded by
  `app_hues_tests.rs:141-145` through `scene.rs:714-719`; running-dot pixels are excluded by the
  `dot.contains(x, y)` predicate at `app_hues_tests.rs:143`.
- **PASS — bare ground matches the scene.** `app_hues_tests.rs:115-119` constructs the same mode/look
  scene and only removes app icons and names via `set_bare_chips`; chip panels and dots remain painted.
  The test-only render skips are `scene.rs:1364-1367` and `scene.rs:1436-1440`.
- **PASS — hooks are test-only.** `bare_chips`, `set_bare_chips`, and `app_inner_coverage` are gated
  with `cfg(all(test, feature = "app-chips", feature = "app-icons"))` at `scene.rs:174-177` and
  `scene.rs:708-719`; the render checks are also under `cfg(test)`.
- **PASS — focused execution.**
  `cargo test -p neo-atrium --features 'app-chips app-icons app-hues' app_hues_tests::rendered::painted_accents_are_the_hue_and_show_on_the_chip -- --exact --nocapture`
  passed: 1 test.
- **NOTE — RAG unavailable.** `http://127.0.0.1:8404/health` refused the connection.
