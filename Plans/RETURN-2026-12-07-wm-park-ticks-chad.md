<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 770: WM park ticks (H3, H4)

Reviewed `claude/wm-park-ticks`, range `f47fd4a52..ddfa1975d` (two commits).

1. **H3 — PASS.** `userland/neo-init/src/desktop_session.rs:2974-2978` bounds the park only when `lens::live(&lens)` is true; `userland/neo-init/src/desktop_session.rs:11182-11185` defines that as a present session. After `watch` takes the ended session (`:11187-11204`), subsequent parks have no Lens deadline. With no Lens, this adds no tick. The new scenario is configured with `desktop-park` (`tools/xtask/src/main.rs:5738-5744`; `userland/neo-init/Cargo.toml:429-430`) and runs the Lens exit probe while the WM is parked. It requires the exit and WM sighting in serial order and limits their gap to 1500 ms (`tools/xtask/src/main.rs:32523-32563`); the scripted three-second pause before `q` makes a later unrelated key insufficient. The scenario therefore exercises the parking image, not the polling build.

2. **H4 — PASS.** The deadline is bounded only when `editor_motion_owed` reports an extant editor and an outstanding state (`userland/neo-init/src/desktop_session.rs:5092-5108`); a successful send records the delivered state in `sync_editor_motion` (`:4932-4950`), and the absent-editor path returns false (`:5095-5100`). The retry is 250 ms, not the 10 ms client tick (`userland/libneo/src/atrium_launch.rs:342-363`). The host test checks no owed deadline change, an owed deadline, preservation of an earlier deadline, saturation, and the slower-than-100-ms floor (`tools/atrium-logic-tests/src/lib.rs:2056-2080`). Thus an editor that never receives the note cannot induce 10 ms WM wakes.

3. **PASS.** The pending-work deadline is established first (`userland/neo-init/src/desktop_session.rs:2967-2971`), then both independent deadlines take `min` against it (`:2972-2988`). A zero/past pending-work deadline remains earliest; otherwise the earlier Lens or motion deadline wins. Neither later min can lose an earlier deadline.

4. **PASS.** Both additions only choose when the existing session loop wakes. They do not change the wait items, dispatch conditions, lock handling, or Home handling. The Lens check remains the existing `WNOHANG` poll (`userland/neo-init/src/desktop_session.rs:11187-11204`); the motion retry remains the existing try-send path (`:4932-4950`). The only new behavior is that the existing checks run at their bounded deadline while the corresponding work is live/owed.

5. **PASS.** The runtime changes are limited to the two requested deadlines and the derived editor-owed predicate. The other touched files add the isolated H3 boot scenario, its test-only exit/sighting instrumentation, and the H4 host logic test. No unrelated runtime behavior or weakened test was found in the range.

No tests were run for this review.
