<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Return: Relay 620 app hues wiring review (Atlas)

Reviewed `claude/ot127-i4-hues-wiring` at `7d19f54168bf8f35aa0367157ab68b13ac50d3ac` (`13a00f97a..7d19f5416`, one commit).

## Result

**FAIL — rendered contrast KAT coverage does not establish the requested all-ground-pixels condition.** In `userland/neo-atrium/src/app_hues_tests.rs:106-123`, it samples only clear pixels inside the icon rectangle and above `name_top`. It omits the chip's side and lower ground pixels. It checks `LABEL_SECONDARY` against those same samples rather than checking ground under the rendered name area. For example, `Mode::Glass` / `ChipLook::NotRunning` / Settings checks only that bounded sample set. The test renders the actual Spine output, but the requested exhaustive contrast claim is not covered.

## Checks

- **PASS — hue rasterization and current pins.** `tools/icon-raster/src/lib.rs:24-53` replaces exactly one Electric Blue token in each master SVG; `tools/icon-raster/src/tests.rs:189-220` pins and re-rasterizes all four blobs. `cargo test -p icon-raster` passed (9 tests), and `cargo run -p icon-raster -- check` passed. Hashes: Terminal `4e1d2d91…42daec8`, Files `5efc30a0…aa5ea475`, Settings `5e85214f…0effa949`, Browser `3e3d7168…35491370`.
- **PASS — current variants preserve the icon shape and change the accent.** The current blob test compares all alpha bytes and checks solid accent pixels (`tools/icon-raster/src/tests.rs:227-250`); deterministic re-rasterization from the single-token SVG substitution matches the pinned blobs. The test's changed-pixel allowance at lines 239-245 is broader than a strict pixel-delta assertion, but the committed blobs match the specified rasterizer output.
- **PASS — feature-off icon selection.** With `app-hues` disabled, the production paint path selects `icons::APPS` (`userland/neo-atrium/src/scene.rs:1343-1352`); with the feature enabled, the scene defaults to hued variants (`scene.rs:169-173,406-407`). The comparison KAT checks that toggling hues changes only icon ink (`app_hues_tests.rs:59-86`).
- **PASS — Settings hue adjustment and colour-vision floors.** Settings is now `#BB7CC2`, with the prior `#B373BF` and rendered contrast issue recorded at `userland/neo-atrium/src/app_hues.rs:56-66`. `colour_vision_tests.rs:370-383` checks every app against reserved colours under each vision; `cargo test -p neo-atrium --features app-chips,app-icons,app-hues,install-chip colour_vision_tests` passed (12 passed, 1 ignored).
- **PASS — rendered KAT execution.** `cargo test -p neo-atrium --features app-chips,app-icons,install-chip app_hues_tests` passed all 3 selected tests, including both scene modes and all three chip looks. CI's existing invocation is `.github/workflows/ci.yml:1059-1060`.
- **PASS — preview recorded.** The changed PNG is `docs/design/interface-2026-12-04/i4-app-hues-colour-vision-host.png`; its generation command and Pillow conversion are documented in `docs/design/interface-2026-12-04/README.md:26-38`, including the Settings retune (`README.md:33-34`).

## Dispatch note

The fetched `origin/main:Plans/DISPATCH-2026-12-06-relay-569-app-hues.md` describes Relay 569's separate colour-science review, and names a different source branch and return path. This return follows the explicit Relay 620 source commit, branch, and path provided in the task.
