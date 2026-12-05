<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-61 S4, into the window (the browser app runs S3's page under OT-88)

**Ladder:** `docs/THINK-2026-12-02-ot61-script-in-the-page.md` §3, the last S rung: "The L5 browser app runs S3's page
under the OT-88 app model. Gate: the compositor readback hash equals S3's." **Builds on:** S3a (#174) and S3b
(`claude/ot61-s3b-click-on-174`), both still to land; this note is design only and needs neither on `main`.
**App model:** `docs/THINK-2026-10-29-ot88-app-model.md`. Line numbers below are at `main` `4e19dfb3` plus S3a/S3b.

## 1. What S4 has to show

S3 runs the whole engine (Servo 0.8.0's script thread, layout, WebRender 0.70.1 on SWGL) in a probe binary that draws
into its own buffer and checks its own pixels. S4 moves that engine into the browser **app**: spawned by the WM,
drawing into a window the WM composites, receiving the click from the real WM. The rung is done when the page's
frames are on the **screen** (QEMU's screendump, read by xtask), not just in the app's buffer.

## 2. What the code says (read, not assumed)

- **The L5 browser app** is `userland/layout-smoke/src/browser.rs`, bin `browser`, staged as `/modules/neo-browser`,
  module id `MODULE_BROWSER = 5` (`userland/libneo/src/atrium_launch.rs:41,69`). It:
  - creates its surface over the session channel with `nmc1_client::create_surface` (ROLE_TEXT, 640 × 400,
    `browser.rs:189-192`), receives the surface channel by grant, and maps an XRGB buffer (`:196-203`);
  - lays out the static page with `neo_static_page::StaticPage` on an 8 MiB thread (`:248-262`), draws it with
    WebRender 0.70 on SWGL through `l3::render_into` (`l3.rs:120-150`), and flips SWGL's bottom-up rows (`:271-274`);
  - checks every pixel against a hand-derived frame, logs `frame fnv1a64=` over the RGB bytes, top row first
    (`:275-295`), and commits (serial 2, `ok(96)`, `:296-300`);
  - grants its input activator to the WM after a `FOCUS_REQUEST` (`:226-236`);
  - then only answers focus handoffs (`K` → `D`) in a blocking `recv` loop, and exits 0 when the session closes
    (`:303-331`). **No polling, no input handling, no second frame.**
- **The WM accepts only a 640 × 400 client** (`neo-init/src/desktop_session.rs:75-76`, checked at `:1651-1658`).
  S3's page is 800 × 600.
- **The app's closure is not S3's.** `layout-smoke` links Servo **0.7.0** layout with `servo-script` stubbed
  (`layout-smoke/Cargo.toml:322`) through `neo-static-page` and `neo-layout-dom`; S3 is the **0.8.0** closure in
  `userland/script-closure-probe`. There is no `browser-script` feature anywhere yet (only in docs).
- **Spawn:** `spawn_browser` gives `[session_client, runtime]` (a BrowserRuntime handle with USE|GRANT and
  THREAD_SPAWN) under `BROWSER_BUDGET = 256 MiB` (`desktop_session.rs:3976-4004`). S3's probe ran under 512 MiB.
  The handshake deadline is `HANDSHAKE_NS = 2 s` (`:3241`).
- **The OT-88 loop:** a client in front polls; out of front it parks in its session receive
  (`THINK-2026-10-29-ot88-app-model.md:244-250`).
- **The L5 scenario** `desktop_browser_boot` (kernel `neo-test-desktop-browser-boot`, userland
  `desktop-browser-boot-test`) types `open browser`, waits for `ok(96)`, takes a screendump and runs
  `check_browser_capture` (`tools/xtask/src/main.rs:26596`): every client-rect pixel except under the pointer sprite
  must equal the hand-derived frame, and the browser's logged hash must equal FNV-1a over that frame (computed in
  xtask). The editor's `check_editor_window` (`:27360`) is the same method.
- **S3's hash is not that hash.** S3's `render::fnv1a` covers all four bytes (BGRX) of an 800 × 600 buffer in GL row
  order (`script-closure-probe/src/render.rs:34-53`); S3b pins F2's as `0x4f8beaffc285c765`. A 640 × 400 RGB
  top-first hash of the screen can never equal it.

## 3. Decisions for the PL

> **Decided (the PM, 2026-12-05, under the PL's delegation), all as recommended:** **D1 (a)**, a new app bin on S3's
> closure, staged only with `browser-script` on; **D2 (a)**, the gate at 640 × 400 with L5's screen check, and the
> ladder's S4 row reworded to it; **D3 (a)**, `BROWSER_BUDGET` 512 MiB with the feature on; **D4 (b)**, S4a then
> S4b. S4a is built on a branch stacked on S3b, since it can't land before S3 does.

- **D1: where the engine-in-a-window lives.**
  - (a) **A new app bin in `script-closure-probe`'s crate** (S3's host and closure), speaking NMC1 the way
    `browser.rs` does. With `browser-script` on, xtask stages it as `/modules/neo-browser`; off, it stages today's
    `layout-smoke` `browser`, so the kill-switch is bit-for-bit **by construction**: the off build doesn't compile the
    new bin into the image at all.
  - (b) Move `layout-smoke`'s browser to 0.8.0 with script behind the feature. That puts two Servo versions behind
    one crate's feature (one `Cargo.lock`, two closures), rewrites `neo-static-page`, and makes the off build a
    *different* build of the same bin, which then has to be proven equal.
  - **Recommendation: (a).** The engine already builds and is gated where it is (the closure CI job, the A4 check),
    and (b) is churn in exactly the code the kill-switch must keep unchanged. D3 of the ladder (`neo-layout-dom`
    stays until S4 is accepted) holds either way.
- **D2: the gate, at the window's size.** The ladder's "the compositor readback hash equals S3's" can't hold
  literally (§2, last point).
  - (a) **Keep S3's page and frames, at 640 × 400.** Every box and probe in S3's oracle sits inside 640 × 400 (`#a`
    is 0..200 × 0..100 at its widest; the furthest probe is (250, 50)). The app logs its frame hash in L5's format,
    and xtask runs L5's check on the screendump: every client-rect pixel against the hand-derived 640 × 400 frame,
    and the logged hash against FNV-1a over that frame. "Equals S3's" becomes "the same page, the same probes, the
    same hand-derived frames as S3, now read from the screen". S3's pinned 800 × 600 hash stays S3's regression.
  - (b) Let the WM take an 800 × 600 client for this app. That changes the WM's one client size, its layout and its
    tests, for a test's convenience.
  - **Recommendation: (a)**, and the ladder's S4 row reworded to it.
- **D3: the memory budget.** S3's probe needed a 512 MiB budget; the app gets 256 MiB.
  - (a) **`BROWSER_BUDGET` = 512 MiB when `browser-script` is on**, 256 MiB off (the kill-switch keeps today's).
  - (b) Measure first: run S4a at 256 MiB and raise it only on an OOM.
  - **Recommendation: (a)**, with S4a logging the account's peak so a later rung can lower it on a number. (b) spends
    a gate cycle to learn what S3 already showed (C3c-2b: an OOM kills the content process, so it would fail cleanly).
- **D4: one rung or two.** (a) One PR. (b) **S4a**: the app in the window draws F0 and then F1 (the timer), with no
  input; **S4b**: the click through the real WM's pointer forwarding, F2 on screen. **Recommendation: (b)**, as S3:
  the window and the WM's input are each new to this engine and each can take several gate cycles.

## 4. The app (S4a)

One process, in this order, so the 2 s handshake never waits on the engine:

1. **Handshake first**, exactly `browser.rs`'s: create the 640 × 400 surface, receive the surface channel, map and
   attach the buffer, grant it, then the focus request and the activator grant. Only then start the engine.
2. **The engine**: S3's `Host` (`host.rs`) with the viewport 640 × 400, S3's page, `ScriptThread::create`, the load.
3. **The OT-88 loop** (§2.3 of the app-model note): in front, each pass runs `host.pump(10 ms)`, then
   `channel::try_recv` on the session (a `K` means hand focus back: answer `D` and park), then `input::recv` (S4b).
   Out of front it parks in the session `recv`; script keeps running and its lists wait.
4. **Drawing**: each kept display list goes through S3's `render::draw` into the window's buffer, rows flipped
   (SWGL's bottom-up order, as `browser.rs` does), then `commit_damage` and an NMC1 `COMMIT_DAMAGE` with the next
   serial. The app logs each frame's hash in L5's format (RGB, top row first) and which anchor it followed.
5. **Teardown**: when the session closes (`BrokenPipe`, the WM ended the app or exited), the app sends
   `ExitScriptThread`, shuts the renderer down (S3a's synchronous shutdown and its CP-111 predicate), and exits 0.

**S4b** adds the click: the real WM forwards the pointer to the focused client as kind-3 events (what S3b's stand-in
did), and the app hands each to script with S3b's `send_input`. HMP moves the pointer to the client rect's
(50, 50) on screen and clicks once the app logs its focus live.

## 5. The oracle

S3's page at 640 × 400, hand-derived:

| Frame | Anchor | Screen check (client rect, xtask) | App log |
|---|---|---|---|
| F0 | first list | every pixel: white, `#a` red over 0..100 × 0..100 | hash of F0 |
| F1 | first list after `timer` | every pixel: white, `#a` blue over 0..100 × 0..100 | hash of F1 |
| F2 (S4b) | first list after `click` | every pixel: white, `#a` blue over 0..200 × 0..100 | hash of F2 |

The screendump is taken after the frame's commit is acknowledged (the WM presents a shown client's commit before it
replies, as L5 relies on). The pointer sprite is masked as L5 masks it. The hashes are FNV-1a over RGB, top row
first, computed in xtask from the hand-derived frame, never from the app's code.

## 6. Prior art and traps

No new engine or library: S4 joins three pieces we already have. The window, the handshake and the screen check are
L5's (`browser.rs`, `check_browser_capture`); the engine is S3's host; the screen-versus-log hash is the editor's
method too. Servo's own embedders (servoshell) hand WebRender's output to a window through a rendering context; we
read that for the principle only (MPL-2.0) and take no code, because our host already replaces the compositor side.

| Trap | Discriminator |
|---|---|
| T1. The handshake misses its 2 s because the engine starts first | The app logs each handshake step with its time; §4 puts the handshake before the engine |
| T2. Rows upside down, or BGRX read as RGBX | F0's every-pixel check names the first wrong pixel and its colour; `#a`'s corner makes a flip or a channel swap visible |
| T3. The screendump is taken before the frame is presented | The capture is keyed to the app's commit acknowledgment line, not a delay; a stale frame shows as F0 where F1 is expected, named by the colour check |
| T4. Out of front, the app stops drawing and the test waits forever | The scenario keeps the app in front until F1 (S4a) or F2 (S4b); every wait has a bound and logs its step |
| T5. The budget is too small | D3; an OOM kills only the app (C3c-2b), and the WM logs the client's death |
| T6. The session closes while script or the renderer is mid-frame | §4 step 5's order, with S3a's teardown predicate printed; the WM's close is the trigger the scenario ends on |
| T7 (S4b). The WM forwards the click to another client or at the wrong point | The WM forwards to the grabbed client at the surface-local point, clamped to the surface (`desktop_session.rs:7877`), and logs a forwarded press with its point (`log_forward`, `:7878-7881`, under `desktop-session-boot-test`); the app logs every kind-3 event |

## 7. Concurrency (pitfall bank)

S4 adds no kernel code. Inside the app, the threads are S3's (script, layout, WebRender, Stylo and SpiderMonkey
pools) plus the app's own loop, which now also waits on the session channel.

| Class | S4 | Discriminator |
|---|---|---|
| CP-14 lost wakeup | Touches: the app parks in the session `recv` out of front while its engine threads keep running | Rendezvous the kernel already guards; the app logs every park and wake; a lost wake is a hang whose last line names it |
| CP-53 the route's holder dies | Reads: if the WM dies, the session closes and the app tears down (§4 step 5) | S3b's CP-53 row; the app logs `BrokenPipe` and its teardown |
| CP-85 a process exit that retires only the calling thread | Touches: the app exits with engine threads alive unless step 5 runs first | S3a's teardown predicate, then the kernel's exit-joins-all |
| CP-111 a last reference dropped under a lock whose `Drop` waits | As S3a: the renderer's shutdown | S3a's check, per frame's renderer |
| CP-58, CP-107 | As S1-S3 (the futex parker, the sequence condvar) | Their rows in S1-S3 |

The app's loop is single-threaded with respect to the session and the input focus, so no new lock is added. The
cross-family lens for S4 is a contained-code review (one app, no SMP-core change), GPT-6-Luna high by the routing
table.

## 8. Kill-switch, invariants

- **Kill-switch:** `browser-script`, off by default. Off, the image stages today's `layout-smoke` `browser` and
  `BROWSER_BUDGET` stays 256 MiB: `desktop_browser_boot` runs unchanged and must stay green, the regression the
  ladder names (§5 there).
- **A1:** no JIT. **A2:** the engine's memory is under the app's frame account (D3). **A4:** the new bin gets the
  same PAL syscall-site check as S3's probe; its NMC1 calls must be ones `browser.rs` already makes. **C2:** no
  socket, no file outside the bundle.
- **No input-system grant to the app.** Unlike S3b's stand-in, the real WM holds it; the app holds only its focus
  and grants the activator, as L5 does.

## 9. Found on the way (fixed in S4a)

- `browser.rs:30-32` says the scenario "hashes the screen's client rect the same way". It doesn't:
  `check_browser_capture` hashes the hand-derived frame and compares the browser's logged hash with that, and
  separately checks every screen pixel except under the pointer sprite. Together the two checks are as strong as the
  comment claims outside the sprite. S4a corrects the comment to say what the check does.
- The app-model note lists Files as module 5 (`:214-217`); the code has the browser at 5 and the terminal at 4.
  S4a corrects the note to the code's ids (the PM's ruling: these two fixes go in S4a, not a separate docs PR).

## 10. Steps

1. D1-D4: decided (§3).
2. S4a on `claude/ot61-s4a-window`, stacked on S3b (it lands after S3): the app bin, the staging switch, the budget,
   the scenario (a copy of `desktop_browser_boot`'s flow with `browser-script` on) and F0/F1's screen checks.
   Full-alone tier (xtask and harness).
3. S4b: the click, F2.
