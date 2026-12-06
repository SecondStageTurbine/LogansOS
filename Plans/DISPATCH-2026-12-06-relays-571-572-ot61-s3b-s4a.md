<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 571-572: the browser's S3b (click) re-check and S4a (window) review, before their PRs open

Seat D's (Claude-authored) browser work, rebased on main `b5f6201d` and pushed as branches with no PR:
- S3b: `claude/ot61-s3b-click-main` @ `2e988c51`, range `b5f6201d..2e988c51` (8 commits, 15 files). Reviewed before by
  relays 480 (Janus, code) and 481 (Depak, security) on `51c6cff4..e5678790`, both passed.
- S4a: `claude/ot61-s4a-window-main` @ `143af981`, stacked on S3b, range `2e988c51..143af981` (3 commits, 13 files).
  Not reviewed yet.

Read with `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relays-571-572-ot61-s3b-s4a.md`, then fetch
the branch named in your section. RAG: `http://127.0.0.1:8404/health`; if it's down, note it. Answer pass/fail with
`file:line`, and a concrete input for any fail. Push your RETURN (docs-only: no close-gate run, no disk reclaim).

## Relay 571: S3b narrow re-check (Janus, GPT-6.1-Sol, medium)

BRANCH: `codex/ot61-s3b-recheck-janus`. RETURN: `Plans/RETURN-2026-12-06-ot61-s3b-recheck-janus.md`.

1. The CP-53 pitfall-bank row added after relay 480, and its probe check: the row describes the real hazard at this
   seam, and the check fails if the guard is removed.
2. The rebase change: `HMP_TO_CLICK_POINT` moved from `0xBC` (now F2 from OT-88 F1b) to `0xC0`. No two HMP messages
   share a byte, every sender and receiver uses the new value, and nothing caps the byte range.
3. Otherwise S3b's own diff is identical to the one you reviewed in relay 480 (compare the ranges and say how).

## Relay 572: S4a review (Chad, GPT-6-Luna, high)

BRANCH: `codex/ot61-s4a-review-chad`. RETURN: `Plans/RETURN-2026-12-06-ot61-s4a-review-chad.md`. Review
`2e988c51..143af981` only. Contained code: one app, the staging switch and its scenario; no SMP-core or syscall change.

1. The window the browser draws into is sized and clipped to its surface: no write outside the surface for any size,
   including zero and the maximum.
2. The staging switch behind S4a is off by default, and with it off the browser behaves exactly as with S3b alone.
3. The scenario `desktop_browser_script_boot` checks what S4a claims (name what it asserts), and can fail.
4. The one named weakening (the desktop memory test listing this scenario at 4096M) is justified, stated in the PR
   body, and limited to this scenario.
5. The traps T1-T6 and the CP rows in the draft PR body are real and each has a discriminator.

## Relay 582: S4b review (Atlas, GPT-6-Luna, high)

`claude/ot61-s4b-click` @ `f8195e20`, stacked on S4a `143af981`; review `143af981..f8195e20` only (1 commit, 3 files).
S4b makes the browser app wait for a click once F1 is on screen; the window manager forwards the press and release to
its focus as kind-3 events, the app hands each to script via S3b's `send_input`, and the page's `onclick` draws F2.
The scenario moves the pointer with a new HMP byte `0xC1` (`mouse_move 732 421`), clicks, and xtask checks the F1 and
F2 frame hashes and the forward line at `local=50,50`.
BRANCH: `codex/ot61-s4b-review-atlas`. RETURN: `Plans/RETURN-2026-12-06-ot61-s4b-review-atlas.md`.

1. Only the focused window gets the forwarded press and release, and the browser only acts on its own surface's
   events.
2. The click point maps to page coordinates correctly at the window's (50, 50), including the window's offset.
3. HMP byte `0xC1` is unique, and every sender and receiver uses it.
4. The F1 and F2 pixel checks and hashes are computed independently of the drawing code, and the masked arrow region
   can't hide a wrong pixel elsewhere.
5. The wait for the click is bounded: no click means the scenario fails by name, not a hang.
