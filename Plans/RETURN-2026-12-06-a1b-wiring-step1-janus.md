<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 655 RETURN — A1b WM wiring step 1 (Janus)

Reviewed `claude/a1b-wiring`, exactly `85f9810fe..50ecc0bce`
(`50ecc0bcea8f1f443b05c5f74f7389bf79608a2e`), including `7f7c7938d`,
`e5be8902f`, `fee56f67b`, and `50ecc0bce`. The already-cleared THINK commits
are context; this is the compositing-core wiring review, not clearance of later
wiring steps. All source coordinates below are at `50ecc0bce`.

**Verdict: FAIL.** The real-screen caller check is closed, and the compose and
frost construction pass. First-commit client routing, raise/handoff ordering,
stack-based selection, client-end integration, and copy lifetime do not meet
the cleared THINK.

## Failures

1. **FAIL — every non-Arthur handshake commits into Arthur's copy/window.**
   `userland/neo-init/src/desktop_session.rs:2020` calls `handle_commit` from
   the shared `handshake`, used by both Arthur and app `connect` calls. But
   `handle_commit` hard-codes `ARTHUR` in its new `commit` argument at line
   3253. Previously an app handshake's `shown = false` suppressed its copy
   and present; the new feature branch ignores `shown` at line 3367. Concrete
   input: Arthur has painted his answer, then opens the probe. Its first
   handshake commit is registry-valid for the probe but is passed as client
   0, so `win_take(0, probe_pixels, rect)` overwrites Arthur's copy and
   presents those pixels in Arthur's existing window. The probe's own
   `win_open(1, generation)` happens only after `connect` returns, at line
   4888. Carry the actual client identity through connect/handshake, or
   accept the initial app commit without copying/presenting until its own
   window exists. Test Arthur's copy during another client's handshake;
   steady-state `apps::turns` routing alone cannot catch this.

2. **FAIL — present the raise before transferring the keyboard.**
   `userland/neo-init/src/desktop_session.rs:5400` swaps Arthur's route before
   calling `show` at line 5401. Other clients run `hand_over` at line 5405,
   whose swap is at line 5407 and whose *last*, present closure calls `show`
   at line 5418. `userland/libneo/src/atrium_handoff.rs:35` defines that order
   as swap, discard, present. Only inside `show`, at
   `userland/neo-init/src/desktop_session.rs:5523`, does `win_raise` run;
   `win_raise` presents its damage at line 11301. Thus the new comment at
   line 11287 promises an order the caller reverses. THINK §2.4
   (`docs/THINK-2026-12-06-a1b-n-windows.md:164`) requires raise/present, then
   the existing swap/K/D handoff. Concrete input: with the probe above Arthur,
   press Super+Tab. Arthur receives the route while the probe is still on top;
   the raise follows. Move the raise/present outside and before the handoff,
   preserving the handoff's own swap/discard/present order.

3. **FAIL — Super+Tab still follows slots rather than the window stack.**
   `userland/neo-init/src/desktop_session.rs:5127` calls `next_live`; its
   implementation at line 5300 walks increasing client indices. It never
   calls `Windows::next_in_order` (`userland/neo-atrium/src/windows.rs:532`),
   the bottom-shown selection required by THINK §2.1/§2.4. Concrete sequence
   with `atrium-windows,atrium-editor`: open probe 1, Super+Tab to Arthur 0,
   then launch editor 4. Bottom-to-top order is `[1,0,4]`, front 4. The next
   Super+Tab selects slot 0; the THINK requires window 1. Two-window boot
   coverage cannot distinguish these selectors.

4. **FAIL — ending the focused app overrides the next shown window's focus.**
   `userland/neo-init/src/desktop_session.rs:5572` removes the window, but
   line 5574 calls `fall_back`, which chooses Arthur whenever he is alive
   (line 5367), raising him through `switch`. `Windows::remove` already
   preserves remaining order and chooses the next shown window down
   (`userland/neo-atrium/src/windows.rs:474`). Concrete input: stack
   `[Arthur 0, probe 1, terminal 3]`, terminal focused, then terminal exits.
   Removal leaves probe 1 focused; fallback instead raises Arthur and gives
   him the keys. Use the set's remaining focus, including the failed-handoff
   fallback, rather than the former one-front policy.

5. **FAIL — not all client-end paths remove their windows.**
   The ordinary non-Arthur `end` is wired at
   `userland/neo-init/src/desktop_session.rs:5572`; Arthur's containment at
   line 4108 is not. It kills/reaps Arthur, marks `arthur_gone`, and switches
   clients without removing window 0. Whole-session teardown likewise calls
   `end_all` at line 3151; `end_all` at line 5667 has no scene argument and
   never removes any windows. The `Scene` and its `wins` survive the session.
   Concrete input: show Arthur and the probe, then make Arthur fail while the
   probe remains alive. His dead window remains `Shown`, is still composed
   behind the probe, and still participates in visibility calculations.
   Alternatively, finish that
   session and start a new one: the old windows remain in the set, and the
   new Arthur's first commit skips `win_open` because line 3368 sees an ID.
   Remove every ended identity on containment and teardown, before composing
   or accepting a replacement session.

6. **FAIL — a replacement generation initially presents its predecessor's copy.**
   `userland/neo-init/src/desktop_session.rs:11275` clears the ID and frame
   on removal but retains `copies[index]`. `win_open` at line 11247 allocates
   only when that copy is absent; it installs the new ID and presents open
   damage at line 11254 before `switch`/`win_show` snapshot the new client.
   Concrete input: probe `(1,g)` commits a distinctive frame, exits, is
   reaped, and probe `(1,g+1)` is launched. Its newly presented window first
   contains `(1,g)`'s pixels. Clearing the reusable copy or populating it from
   the new client's surface before the first present prevents this
   cross-generation frame.

   The explicit third generation guard is also missing from the WM API:
   `commit` takes only `index` at line 3330 and `win_take` obtains the
   *current* slot ID at line 11314. It cannot compare a queued `(1,g)` with
   current `(1,g+1)`; `is_live(current_id)` always validates the replacement.
   The existing per-client channels/registries and synchronous turn loop
   still protect today's normal delivery; this is not a claim that an old
   closed channel can reach the replacement. Nevertheless THINK §2.3
   (`docs/THINK-2026-12-06-a1b-n-windows.md:133`) explicitly requires the
   handshake ID as that third independent guard. Carry it to `win_take` and
   check it before snapshot, then test stale-ID no-copy as well as no-present.

## Passing checks

- **PASS — carried real-screen check.** The production call is
  `plan(atrium_rect(damage), atrium_rect(l.screen))` at
  `userland/neo-init/src/desktop_session.rs:11446`, where `l = self.geo`.
  `Windows::plan` clips to that screen at
  `userland/neo-atrium/src/windows.rs:612`. This closes relay 643's open
  caller item; it does not pass the work area.
- **PASS — opaque base and covering-client skip.**
  `userland/neo-init/src/desktop_session.rs:11447` builds the opaque screen
  base, and line 11461 starts with one layer. The plan's Base entry is
  skipped at line 11464. A covering client starts the plan at that client
  (`userland/neo-atrium/src/windows.rs:623`), so all lower window layers and
  that client's own underlying light/frame/title remain skipped. Its opaque
  copy overwrites the mandatory base. This satisfies the compositor's
  full-screen first-base validation at
  `userland/libneo/src/atrium_wm.rs:394` without reintroducing lower windows.
- **PASS — per-window frame, title, copy, and focused light construction.**
  Frame storage and copies are per slot at
  `userland/neo-init/src/desktop_session.rs:11199`; Arthur uses `client_copy`.
  `win_paint_frame` uses that window's placed layout and title at line 11389.
  The frame carries straight alpha, and the client uses opaque composition
  (lines 11477 and 11511). Only the set's focused ID supplies a light, and
  line 11466 additionally requires the window view to hold keyboard focus.
  The title is already in the frame plane, so omitting the separate Title
  plan item is correct. The known Lens/picker deferrals are recorded in the
  as-built THINK and are not new findings in this step.
- **PASS for correctly named, live identities — steady-state copy and visible
  damage.** The session turn names Arthur at
  `userland/neo-init/src/desktop_session.rs:2621`; app turns supply their
  index at line 4997. Registry/channel validation remains first.
  `win_take` snapshots the selected
  window's copy at line 11329, including covered/minimised clients, then asks
  `commit_damage` for visible screen rectangles at line 11332. Each is
  presented separately at line 3382; `shown == front` is ignored in this
  feature path. `Windows::commit_damage` clips/translates, and `uncovered`
  subtracts shown opaque clients above it
  (`userland/neo-atrium/src/windows.rs:574`, line 559). No live window ID
  means no snapshot in `win_take`; pure stale-ID damage is empty. This
  passing subcheck does not excuse the handshake misrouting in failure 1,
  failures 5–6, or the missing handshake-ID comparison.
- **PASS — opening/cascade.**
  `userland/neo-atrium/src/windows.rs:357` opens Arthur at his layout and
  seeds `last_open`; later opens cascade by 32 pixels and focus the new top.
  `userland/neo-init/src/desktop_session.rs:4888` installs the app window
  with the bumped generation before switching. `win_open` paints its frame,
  updates the light, and presents open damage. The replacement-copy failure
  above applies to reopened slots.
- **PASS — §3.3 as-built frost equivalence.**
  `userland/neo-atrium/src/scene.rs:1846` blurs only the backdrop over the
  window frame. `blur_region` includes the full three-pass support margin
  (`userland/neo-atrium/src/blur.rs:177`), preserving the same integer passes
  and screen-edge clamps as the full-screen blur. The eleven-rectangle
  pixel KAT at `userland/neo-atrium/src/windows_tests.rs:577` passes, as does
  the Glass/Reduce Transparency frame-plane KAT at line 844. Opaque frame
  pixels, including title pixels, match the existing window view.
- **PASS — the added parser/stack fix on the normal commit path.**
  `userland/neo-init/src/desktop_session.rs:357` boxes `Wins`; initialization
  calls `set_bare(true)` at line 438. That parses and boxes the title font
  once (`userland/neo-atrium/src/scene.rs:1823`), so `paint_window` uses the
  cached face at line 1886 rather than entering the parser on a window's
  first commit. Ordinary commits snapshot and compose fixed-size arrays.
  Initial frame/blur/glyph heap allocations still exist as designed; this
  check concerns moving the large font parse out of the deep commit call
  chain, not a promise of zero heap allocations.
- **PASS — feature off, including the three requested captures.**
  `userland/neo-init/Cargo.toml:104` adds an opt-in feature; the new window
  set, bare-base switch, commit branch, and compose branch are gated by it.
  Without `neo-atrium/windows`, `is_bare` is false
  (`userland/neo-atrium/src/scene.rs:1160`); the original window/chrome paint
  remains. The extracted overlay retains the same outline/sprite order.
  The QEMU captures below are byte-identical to the pre-wiring baseline.

## Verification

QEMU in the local `neoplutarch-dev:latest` container at `50ecc0bce`:
`cargo neo-test desktop_windows_two_boot desktop_apps_boot desktop_editor_boot
desktop_files_open_with_boot --keep-going`: **4 passed, 0 failed**. The new
two-window capture was also inspected: the probe is cascaded above Arthur,
and only the probe has the focus light. Its PPM SHA-256 is
`51a9607b714cdff4b43c6c876c6ea12535d4891e13030430a4ec35e65854866a`.

The boot check's `raised`-before-`front` serial sequence
(`tools/xtask/src/main.rs:31088`) is not evidence of raise-before-route:
`front` is logged after the entire handoff at
`userland/neo-init/src/desktop_session.rs:5444`. Its pass does not clear
failure 2 or the first-commit misrouting; the pure stale-ID KAT likewise
does not exercise the WM's index-only adapter.

Repeated `cargo neo-test desktop_apps_boot desktop_editor_boot
desktop_files_open_with_boot --keep-going` at baseline `85f9810fe`, in the
same container with the same toolchain: **3 passed, 0 failed**. Compared each
complete binary PPM against its saved `50ecc0bce` counterpart: **all three
byte-identical**. No capture was rebaselined. SHA-256 at both revisions:

| Feature-off scenario | Identical PPM SHA-256 |
|---|---|
| `desktop_apps_boot` | `1198bc2409e749900ecf09a4ff376fc4f36cf8d16b61b9f4ab86a18cd88784b0` |
| `desktop_editor_boot` | `239954835f67d34fd510ae63802541e2f903f4d6aa828d5b1b8fc22b623cf647` |
| `desktop_files_open_with_boot` | `5afda5c41833159bc8afe60662ff213e62989745f3cbd94c56b2caff0fab75e2` |

Saved reviewed captures/serial logs and the baseline run log are under
`/tmp/janus-a1b-step1-evidence`. This is the requested step-1 review and its
three feature-off comparisons, not the full A1b multi-step/four-shard gate.

Host `cargo test -p neo-atrium --lib --features windows`: **118 passed, 0
failed, 3 ignored**, including the compose screen/occlusion, stale-generation,
fragmented visibility, frost, new frame-plane, and open_at/set_frame KATs.
`cargo -Zjson-target-spec check --features atrium-windows` from
`userland/neo-init`: **PASS**.

No test was weakened or source implementation changed for this review.

## Dispatch and environment

Fetched origin and read the requested relay-570 dispatch. It assigns the old
Arthur-store review, not relay 655. `Plans/RELAY-QUEUE.md` on fetched main
contains relay 655 with the exact A1b range, branch and RETURN path supplied
in this message. This RETURN therefore uses
`codex/a1b-wiring-step1-janus` from `origin/main` and
`Plans/RETURN-2026-12-06-a1b-wiring-step1-janus.md`.
RAG health at `http://127.0.0.1:8404/health`: connection refused; known source
paths were read directly. Later commits on `claude/a1b-wiring` are outside
this review.
