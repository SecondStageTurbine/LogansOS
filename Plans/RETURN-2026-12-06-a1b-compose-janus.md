<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 640 — A1b compose-plan review

Reviewer: Janus (Codex).
Dispatch: relay 640, queued in `Plans/RELAY-QUEUE.md` (the queue points to the legacy relay-570 dispatch path; that file is unrelated to this review).
Source: `claude/a1b-compose-plan`, `434dd4e1b..659531cc7` (one commit, `userland/neo-atrium/src/windows.rs` and `windows_tests.rs`, +267).
Contract: `docs/THINK-2026-12-06-a1b-n-windows.md` §2.2.
RETURN branch: `codex/a1b-compose-janus`, based on `origin/main` `927492186`.

**Verdict: FAIL — one uncovered-input defect.** For on-screen damage rects, the plan follows §2.2 and the KATs pass. `Windows::plan` does not clip the base entry to the screen when given a rect that extends past the screen. Its API has no documented in-screen precondition, and a downstream compositor can index outside its output buffer.

## Review

1. **PASS — layer order, cuts, and skip.** `windows.rs:532-565` emits the base first when there is no covering client, then shown windows bottom-to-top with the focused window's light before its frost, title, and client (`:545-564`). Frost uses the frame, title uses the title band, client uses the client rect, and each is intersected with `r`; `Plan::push` drops empty pieces (`:638-642`). `first_visible` searches top-to-bottom and returns the highest shown client containing all of `r` (`:524-529`). The plan skips lower windows, emits the covering client's full `r`, then continues with layers above it (`:550-564`). Since clients are opaque and the covering window's own light, frost, and title lie below its client, this is the §2.2 skip. `shown()` excludes minimised windows; the bound is 25 slots (`:613-614`, `:620-621`).

2. **PASS — composition equivalence on-screen.** The plan KAT composes from `0xDEAD_BEEF` and compares every pixel in seven damage rects over the opened, A-raised, and B-moved states against the full-stack reference (`windows_tests.rs:672-687,724-759`). This catches omitted layers in those cases. The implementation's intersections and order also establish equivalence for other on-screen rects: without a covering client it supplies the base and all shown layers that intersect; with one, the opaque client covers everything below it, and it still supplies every intersecting layer above. The KAT is representative rather than exhaustive over every geometry and state.

3. **PASS — hand-computed pixels and entry KAT.** The eleven assertions at `windows_tests.rs:699-721` check the desktop, B's half-alpha light over A's title/client and the base, A's unlit client, and B's title/border/client. Their expected values match the fixture's stated floor blend and plane colors. The entry assertions at `:763-795` check B-client-only, A-client-only, A-client plus B-light, base-only, whole-screen count (8, within 25), and empty rect.

4. **PASS — recorded M7/M8 behavior.** The test header records M7 as failing the composition and entries KATs, and M8 as failing only the entries KAT (`windows_tests.rs:17-30`). M7 adds A's otherwise absent light over lower content, so both its pixel output and expected entries change. M8 retains lower layers beneath the covering opaque client: those layers cannot change pixels, while the entries assertion detects the lost skip. The reported distinction is correct.

5. **FAIL — no clip for off-screen `r`.** `windows.rs:547-548` pushes `r` unchanged as the base layer when no client covers it; `:560-564` clips window planes to their own rects, but there is no corresponding screen clip. Concrete input: `Windows::new(Rect::new(0, 0, 800, 600)).plan(Rect::new(799, 599, 2, 2))` includes `(Plane::Base, Rect::new(799, 599, 2, 2))`. A compositor iterating that entry for an 800×600 output reaches `(800,599)` and `(799,600)`, outside the buffer. Clip `r` to screen bounds before planning, or document and enforce that `r` is already wholly on-screen.

## Verification

In a detached worktree at `659531cc7`, `cargo test -p neo-atrium --lib windows::` passed: **25 passed, 0 failed**. The first attempted filter `windows_tests::` selected zero tests; the successful `windows::` run includes the hand-pixel, plan-equivalence, and entry KATs. `git diff --check 434dd4e1b..659531cc7` was clean.

The requested `git show origin/main:Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md` displays the Arthur-store dispatch. Relay 640 is instead the A1b review entry in `Plans/RELAY-QUEUE.md:479`; this return follows that entry's source, branch, and return path.
