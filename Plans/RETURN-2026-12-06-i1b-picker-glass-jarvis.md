<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 615 return: OT-127 I1b picker glass (Jarvis)

Reviewed Seat M commit `76223fac556da1bbd3da12e95b3315cfd1ab0961` (`b22f5714f..76223fac5`) on `claude/ot127-i1b-picker-glass`. The LogansOS RAG at `127.0.0.1:8404` was unavailable; review used direct source reads.

## Checklist

1. **Feature off — PASS.** `userland/neo-atrium/Cargo.toml:33-35,45-46` makes `picker-core` optional behind `picker-glass`; `userland/neo-atrium/src/lib.rs:212-217` gates the module on the feature (tests aside). Verified `cargo check -p neo-atrium` succeeds with no feature, and `cargo tree -p neo-atrium -e normal -i picker-core` prints no normal dependency.

2. **Words only from the picker/module — PASS.** `userland/neo-atrium/src/picker_glass.rs:99-138` sources title, directory, entries, selection and standing state from `Picker`; `:151-173` adds only fixed module words; `:472-521` draws those values. `suggestion` is used only for exact-name labeling at `:121-128`.

3. **Suggestion only labels its row — PASS.** `userland/neo-atrium/src/picker_glass.rs:121-128,141-158` never mutates picker selection or outcome. The chip-text control KAT moves off the suggested row and verifies the selected path and `Pick` outcome at `userland/neo-atrium/src/picker_glass_tests.rs:62-83`.

4. **Clicks equal keys — PASS.** `userland/neo-atrium/src/picker_glass.rs:210-225` maps a shown row to the Up/Down distance from the current visible selection followed by Pick; out-of-range rows and absent selection yield no inputs. `userland/neo-atrium/src/picker_glass_tests.rs:99-127,129-154` exercises all shown targets from every starting selection in its 10-entry fixture and outside/standing hits.

5. **Drawn outside every client — FAIL.** `userland/neo-atrium/src/picker_glass.rs:247-261` centers from only the screen rectangle; neither `Geometry::new` nor `paint` receives client rectangles (`:354-367`). Concrete input: `screen = Rect(0,0,1280,800)` and one client rect `Rect(0,0,1280,800)`; `Geometry::new(screen,true)` returns panel `Rect(320,156,640,488)`, which overlaps that client. The current pixel KAT (`userland/neo-atrium/src/picker_glass_tests.rs:265-291`) proves dimming outside the frame, not separation from client rectangles.

6. **Contrast and worst case — FAIL (worst case not established).** The implementation uses fixed foreground colors and mixed glass (`userland/neo-atrium/src/picker_glass.rs:408-440,472-521`). The KAT samples just one pixel at the right end of a selected and an unselected row for each flat white/black room (`userland/neo-atrium/src/picker_glass_tests.rs:235-263`); it does not calculate the worst contrast. Compute each text class's minimum WCAG ratio over its rendered text backgrounds for both room colors, including spatial dither/material variation, then assert that minimum is at least 4.5:1. The sampled assertions pass, but do not establish the requested worst case.

7. **Damage — PASS.** `userland/neo-atrium/src/picker_glass_tests.rs:325-346` checks damaged repaints against full paint across five clips; `:348-370` checks selection/toggle changes stay within the frame. Both KATs pass, including the two draft-port scenarios. The full host run reported 16 passed, 0 failed, 1 ignored preview.

8. **Bounds — PASS for picker-core inputs and `Geometry::new`.** `picker-core` caps entries at 64 and names at 47 bytes (`userland/picker-core/src/lib.rs:113-118`); the view requests at most seven visible rows (`userland/neo-atrium/src/picker_glass.rs:34-35,99-100`), and drawing iterates at most that many (`:387-394,492-495`). `Geometry::new` rejects screens too small for the panel and checks coordinate additions (`:247-261`); row/name/empty/small-screen cases are covered at `userland/neo-atrium/src/picker_glass_tests.rs:156-175,193-233`. This finding assumes the caller supplies screen-sized, valid `room`/`dst` buffers and uses `Geometry::new`, as intended; the public `Geometry` fields and `paint` do not validate arbitrary hand-built geometry or undersized buffers (`picker_glass.rs:231-233,354-380`).

9. **A defect none of the 16 KATs catch — PASS (gap identified).** A placement regression could center the panel over a client, for example the full-screen client rectangle in item 5, while every existing KAT still passes: none supplies client rectangles, and the outside-frame test checks only pixel values. Add a client-rectangle placement KAT to catch this.

10. **Pictures — FAIL.** `docs/design/interface-2026-12-04/i1b-picker-suggested-host.png` and `docs/design/interface-2026-12-04/i1b-picker-moved-whenever-host.png` have no embedded provenance (their PNG chunks are only `IHDR`, `IDAT`, `IEND`). The preview code documents a test command and writes PPMs at `userland/neo-atrium/src/picker_glass_tests.rs:372-402`; no generator or command for the committed PNGs is recorded.

## Verification

- `cargo test -p neo-atrium --features picker-glass picker_glass --lib`: 16 passed, 0 failed, 1 ignored (`picker_preview`).
- `cargo check -p neo-atrium`: passed with the feature off.
- `cargo tree -p neo-atrium -e normal -i picker-core`: no normal dependency found.
