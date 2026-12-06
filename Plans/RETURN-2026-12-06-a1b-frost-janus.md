<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Return: A1b shared frost and THINK correction (Janus)

Reviewed `claude/a1b-frost` at `434dd4e1b` (the one-commit delta after `claude/a1b-windows` at `5525a03f5`) and `claude/a1b-think` at `1364db23c`.

## Result: PASS

- `userland/neo-atrium/src/blur.rs:12-14,170-196`: `blur_region` sources a clipped `BLUR_MARGIN` around the frame and runs three radius-8 separable box passes. The support reach per axis is exactly 24 pixels. The full-screen blur and per-frame blur therefore have the same input over every output pixel's support; at physical screen edges both use the same edge clamp. The integer passes run in the same order, so the resulting wide-valued pixels are identical.
- `userland/neo-atrium/src/windows.rs:562-580`: `screen_frost` uses the existing region blur over the whole screen, which gives the intended shared backdrop plane.
- `userland/neo-atrium/src/windows_tests.rs:568-610`: the KAT compares every pixel in 11 frames: interior, all four edges, all four corners, horizontal/vertical edge-spanning frames, a 1x1 frame, at exactly 24 and 25 pixels from the edge, and the whole screen. The two interior placements distinguish the exact margin from one pixel beyond it; edge and corner cases exercise screen clipping. The hashed wide-valued source makes pass-rounding and channel differences observable.
- KAT run: `cargo test -p neo-atrium the_screen_frost_equals_the_per_frame_blur_everywhere -- --nocapture` from `434dd4e1b`: **1 passed, 0 failed**.
- Mutation M6 (`BLUR_MARGIN = 3 * BLUR_RADIUS - 1`) was applied in a disposable worktree. The same KAT failed at `windows_tests.rs:605`, rect `(50, 30, 40, 30)` at pixel `(50, 30)`; the source was restored afterward.
- `docs/THINK-2026-12-06-a1b-n-windows.md:278-287,298-302,475-481`: the correction replaces the former edge-change claim, removes frost as a reason to rebaseline, and preserves the capture-hash rule for actual A1b visual changes. The later note in decision 3 records the correction. The already-cleared window-set, damage, commit, trusted-view and lock contracts are untouched by this diff.

## Dispatch note

The requested `git show origin/main:Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md` returned the Arthur-store Relay 570 dispatch. Its branch and RETURN paths are unrelated to this A1b review. This RETURN follows the A1b branch and path explicitly supplied in the relay message: `codex/a1b-frost-janus` and `Plans/RETURN-2026-12-06-a1b-frost-janus.md`.
