<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 664 RETURN — A1b WM wiring step 1 re-check (Janus)

Reviewed exactly `claude/a1b-wiring` `2046e4cb3..c37208afc` (one commit,
`c37208afcdc8a2d336af0c6f0e4226b3bfd91799`). All source coordinates below
refer to that head, inspected in a detached worktree; later branch commits
are outside this review.

**Verdict: all six relay-655 failures CLOSED.** This is the requested narrow
re-check, not a full A1b gate or clearance of unrelated later steps.

1. **CLOSED — non-Arthur handshake routing.** Arthur connects with
   `shown=true` at `userland/neo-init/src/desktop_session.rs:2286`; app
   connections pass false at `:4980`. `handle_commit` selects `HANDSHAKE`
   for those apps at `:3323`. Registry/channel validation still runs at
   `:3413`/`:3426`, then the sentinel returns without copying or presenting
   at `:3445`. The subsequent app open receives that client's pixels at
   `:5005`, and snapshots them before its first present at `:11572`.
   `tools/xtask/src/main.rs:31560` requires the held-handshake marker before
   the app opens in `desktop_windows_oracle_boot`. The marker establishes
   the exercised path; source inspection establishes no copy/no present.

2. **CLOSED — raise/present before keyboard handoff.** `switch` calls
   `win_raise` at `userland/neo-init/src/desktop_session.rs:5630`, before
   Arthur's route swap at `:5632` and the app's `hand_over` at `:5638`.
   `win_raise` completes `win_present` before logging the raise at `:11667`;
   `show` at `:5752` only calls `win_show`, which snapshots/presents and
   does not raise. The handoff retains swap/discard/present order.
   `tools/xtask/src/main.rs:31764` requires the probe's second turn after
   its raise and before the front marker; the probe emits that turn after
   servicing `K` and replying `D`
   (`userland/neo-worker/src/probe_app.rs:233`). This fixes the prior weak
   raised-before-front witness, which alone could pass the reversed order.

3. **CLOSED — Super+Tab follows the shown stack.** The window-feature
   path selects `scene.win_next()` at
   `userland/neo-init/src/desktop_session.rs:5257`; the old `next_live`
   slot walk is compiled only without that feature. `win_next` at `:11699`
   delegates to `Windows::next_in_order`
   (`userland/neo-atrium/src/windows.rs:532`), which selects the bottom
   shown window only when at least two are shown. This wiring predates the
   reviewed fix commit, as stated in the dispatch. The strengthened oracle
   scenario sends Super+Tab with the probe minimised and requires
   `switch none` (`tools/xtask/src/main.rs:1402`, `:31568`); it then restores
   the probe and still checks its exact last-frame FNV at `:31611`.

4. **CLOSED — fallback preserves the set's remaining focus.**
   `fall_back` first asks `win_focused_client`, checks that client's
   liveness, and switches to it at
   `userland/neo-init/src/desktop_session.rs:5586`, before the Arthur-first
   fallback at `:5595`. `win_focused_client` reads the set at `:12032`.
   Ordinary end removes the window before fallback (`:5803`), and
   `contain_arthur` now removes Arthur and uses the same fallback when he
   held the front (`:4241`). Thus the original `[Arthur, probe, terminal]`
   example keeps probe focused when terminal ends. The existing removal
   KAT (`userland/neo-atrium/src/windows_tests.rs:302`) and three-window
   trusted-view removal KAT (`:540`) cover the set's focus semantics.
   They do not directly invoke this WM adapter; closure of the adapter is
   from source inspection.

5. **CLOSED — containment and session teardown remove windows.**
   Arthur's containment unconditionally calls `win_remove(ARTHUR)` in the
   window-feature path at
   `userland/neo-init/src/desktop_session.rs:4241`. Session teardown calls
   `win_end_session` after `end_all` at `:3218`. Its loop at `:12010` takes
   every slot ID, removes it from the set (including while frozen), clears
   its frame, and clears the light. It retains vacated glow rectangles for
   Home's repaint; `win_clear_all` drains them at `:12000`.
   `tools/xtask/src/main.rs:24665` requires Arthur's removal, continued
   probe service, the probe's removal, and return Home in the new hang
   scenario. Both required removal markers there are `n=0` (individual
   removal); the all-slot teardown loop's `n=1` and a replacement session
   are not directly witnessed by that scenario. The raise and oracle boot
   serial logs additionally show `removed client=0 n=1` and
   `removed client=1 n=1` before session end, witnessing the all-slot loop.
   A replacement session is not exercised here.

6. **CLOSED — fresh copy before first present, explicit generation guard.**
   `win_open` snapshots the incoming surface into the reused slot's copy
   (Arthur into `client_copy`) at
   `userland/neo-init/src/desktop_session.rs:11565`, before painting/light
   construction and `win_present` at `:11577`. The snapshot covers the
   whole new window client area, so retained backing storage cannot expose
   its predecessor's visible pixels on open. Each app saves its bumped
   generation at `:4998`, opens with it at `:5005`, and passes the saved
   generation on commits at `:5123`. `win_take` constructs the named
   `(slot,generation)` at `:11717` and requires equality with the slot ID
   plus `is_live` at `:11724`, before reaching snapshot at `:11740`.
   A mismatch therefore copies nothing. Arthur remains generation zero
   within each session, with the old identity removed at session end.
   `userland/neo-atrium/src/windows_tests.rs:518` covers stale-generation
   damage rejection; it does not exercise WM copy storage or the transient
   first present. Those two properties are verified from the adapter's
   control flow, not claimed as boot/KAT observations.

## Verification and coverage limits

At the exact reviewed head, `cargo test -p neo-atrium --lib --features windows`:
**119 passed, 0 failed, 3 ignored**. This includes stack cycling, removal
focus, frozen removal, and stale-generation KATs. `git diff --check
2046e4cb3 c37208afc`: PASS.

In the local `neoplutarch-dev:latest` container at the reviewed head,
`cargo neo-test desktop_windows_raise_boot desktop_windows_oracle_boot
desktop_windows_arthur_hang_boot --keep-going`: **3 passed, 0 failed**,
each on its first attempt. The oracle retained its six no-present commits
and exact restored-frame FNV check. The hang scenario observed Arthur's
removal before the probe key and its eventual independent exit, then Home.
Serial logs and captures are under `/tmp/janus-relay664/target/neo-test`;
run log `/tmp/janus-relay664-boot.log`, host log
`/tmp/janus-relay664-host.log`. These are local evidence artifacts, not
committed binaries or capture rebaselines.

Seat J's commit message explicitly limits items 4 and 6 to window-set KATs:
the distinguishing focus case needs three windows, and the replacement-copy
case occurs within one frame; one worker binary supplies one app role per
image. These explain the absent distinguishing boot evidence. The KATs
establish the underlying set semantics, while the WM changes above supply
the missing wiring. No claim of a new WM copy/fallback integration KAT,
mutation test, or full four-shard gate is made.

No implementation or tests changed for this review.

## Dispatch and environment

Fetched origin and read the exact requested relay-570 dispatch. It still
assigns the older Arthur-store review. Fetched main's
`Plans/RELAY-QUEUE.md:503` contains relay 664 with the exact range, branch,
RETURN path, and checks in the current request; those are followed here:
`codex/a1b-wiring-step1-recheck-janus` from `origin/main`, writing this file.
RAG health at `http://127.0.0.1:8404/health`: connection refused. Known
source files were read directly.
