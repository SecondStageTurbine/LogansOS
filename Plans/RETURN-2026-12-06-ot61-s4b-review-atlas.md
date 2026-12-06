<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 582, OT-61 S4b review (Atlas)

**Reviewed head:** `f8195e206` (`claude/ot61-s4b-click`).
**Range:** `143af981..f8195e20` (one commit, three files), as assigned by
`Plans/DISPATCH-2026-12-06-relays-571-572-ot61-s3b-s4a.md`, Section 582.
**Verdict: PASS all five S4b checks.**

1. **Focused-window forwarding and app event scope — PASS.** The browser's loop reads events only from its granted `window.focus` channel, decodes forwarded pointer records, and hands recognized events to this app's own `Host`/script thread (`userland/script-closure-probe/src/browser_script.rs:582-601, 363-397`). The scenario requires the WM's forwarded down event for the focused Arthur client at local `50,50` and the app's exact one-down/one-up sequence there (`tools/xtask/src/main.rs:24131-24134`; `click_logic.rs:59-76`).
2. **Click coordinate mapping — PASS.** The scenario moves to screen `(732,421)`; the independent screen oracle pins the browser surface origin at `(682,371)` and asserts the click constant is exactly that origin plus `(50,50)` (`tools/xtask/src/main.rs:305-307, 19432-19434, 32668-32672`). The WM's expected local-forward log and the browser's decoded local event both require `(50,50)` (`tools/xtask/src/main.rs:24131-24132`; `browser_script.rs:615-618`).
3. **HMP byte `0xC1` — PASS.** `HMP_ORIGIN_TO_BROWSER_CLICK` is defined once as `0xC1`, used by the scenario sender and decoded by `hmp_special_for_byte` as `mouse_move 732 421`; the host assertion pins that mapping (`tools/xtask/src/main.rs:771, 19292-19296, 19433, 32674-32677`). No other HMP special constant in this file uses `0xC1`.
4. **Independent F1/F2 pixels and hashes — PASS.** The browser checks every F0/F1/F2 pixel against its hand-derived rectangle and logs a frame hash (`browser_script.rs:113-130, 419-455`). Xtask independently derives the three frame rectangles and hashes, compares each logged hash, then compares every captured F1 and F2 client pixel against that model (`tools/xtask/src/main.rs:27220-27347`). The only omitted pixels are the 12×18 pointer sprite at the known F1/F2 screen position; the mask is narrowly applied per pixel, so it cannot conceal a mismatch elsewhere (`tools/xtask/src/main.rs:27258-27300, 27335-27346`).
5. **Bounded click wait — PASS.** The app polls the WM session and script host until the click frame is displayed or `CLICK_BOUND` (60 seconds) elapses (`browser_script.rs:89-94, 572-609`). It then fails with numbered checks if the forwarded click is absent/wrong (`ok(18)`), the script did not fire the handler (`ok(20)`), or F2 was not drawn (`show`, `ok(21)`). Xtask requires those named pass lines; a timeout therefore fails the scenario instead of hanging (`tools/xtask/src/main.rs:24131-24138`).

The local RAG endpoint at `127.0.0.1:8404` was unavailable. No tests were run as part of this review.
