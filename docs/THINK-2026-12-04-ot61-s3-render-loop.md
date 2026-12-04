<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-61 S3, the rendering loop (a timer, a click, frames drawn)

**Seat:** D. **Date:** 2026-12-04. **Status:** plan, for the PM before any build. **Ladder:**
`docs/THINK-2026-12-02-ot61-script-in-the-page.md` §3, rung S3 ("Timers and one event": `setTimeout` and a `click`
through the browser app's input path (#28) change the DOM; reflow; render through WebRender/SWGL; hand-derived pixel
probes on the frame after the click, then the frame hash). **Carries** S2's deferred check (the PM's ruling on #129):
a display list must follow a change made *after* the load. **Builds on:** S2 (#129: script drives layout), L3/L4
(WebRender 0.70 on SWGL, `userland/layout-smoke`), #28 (the browser app's input focus), DI-1a (kernel pointer
records and the in-kernel stand-in WM, `di1_forward`).

## 1. What S3 has to show

After the page has loaded, two things change it, and each change reaches the screen:

1. **A timer.** The page's script sets a `setTimeout`. When it fires, its callback changes the DOM, the script
   thread's own rendering loop reflows, and a new display list reaches paint *after* the change (S2's deferred
   check). The host draws it with WebRender on SWGL.
2. **A click.** A real mouse click (QEMU's `usb-mouse`) travels our input path into the content process, the host
   turns it into Servo's input event, script's own hit test finds the element, its `onclick` changes the DOM, and
   the frame after the click shows it.

The frames are checked with hand-derived pixel probes first; only then is a frame hash recorded.

## 2. What the code says (read, not assumed)

- **A post-load change is drawn by the rendering loop, not synchronously.** S2's one display list came from
  `allow_layout_if_necessary` when the page source loaded. After that, a change sets `needs_rendering_update`, and
  at the end of the event-loop turn the script thread schedules `update_the_rendering` on a 20 ms timer in its own
  `TimerScheduler` (`event_loop/script_thread.rs:1294-1351`). A window's `setTimeout` is scheduled on the same
  scheduler (`event_loop/timers.rs:658` → `GlobalScope::schedule_timer`, `dom/globalscope/globalscope.rs:2271`,
  "`Window`s use a shared scheduler associated with their `ScriptThread`" → `script_thread.rs:602`). So S3 is the first rung whose frames depend on the script thread's timed waits.
- **Input arrives as `ScriptThreadMessage::SendInputEvent(webview, pipeline, ConstellationInputEvent)`**
  (`servo-script-traits` 0.8.0 `lib.rs:193`, `:436`). Script hit-tests itself: it takes only
  `hit_test_result.point_in_viewport` and runs layout's `elements_from_point` query (`dom/window/window.rs:3407`),
  so the host supplies a point, not a WebRender hit test. `MouseButtonAction` is only `Down` and `Up`
  (`servo-embedder-traits` 0.8.0 `input_events.rs:273`); script synthesizes `click` from a down and an up on the
  same element (`dom/document/document_event_handler.rs:1300`).
- **Our input path.** A client's focus (`input::create`, #28) receives events only while it is the live route, and
  only the input-system holder (the WM) may activate a route (`sys_input_focus_activate_impl`,
  `kernel/src/arch/x86_64/syscall.rs:10022`, the OT-66 L2 fix). With no WM pointer route claimed, a mouse report is
  delivered to the active focus as a kind-2 relative event (`kernel/src/atrium/focus.rs:507`); with one claimed, the
  WM gets kind-4 records and forwards kind-3 absolute, surface-local events to the client
  (`pointer_route_logic.rs`, `forward_record`). Both are real paths; D1 picks one.
- **Drawing.** Servo 0.8.0's paint API names `webrender_api` 0.70.0, the version L3/L4 draw with. Its graph needs
  `webrender` **0.70.1** (`servo-malloc-size-of` asks for `^0.70.1`; L3 draws with 0.70.0), which S0-S2 only
  compiled. Drawing with it needs L3's frame-time patch (std's `SystemTime::now` aborts in the browser bundle):
  S3a carries it as `third_party/ot61-browser/patched/webrender-0.70.1`, the same two-file diff, which applies
  unchanged because `internal_types.rs` and `profiler.rs` are identical in 0.70.0 and 0.70.1. `swgl` 0.70.0 is
  ot61-swgl's patched copy. L3's paint host reads a display list's
  info and data from the two receivers that follow `SendDisplayList`, after the send returns (it can't inside the
  callback: `neo-static-page` `lib.rs:54`), and L4 adds the fonts and instances layout sent before drawing text.

## 3. Decisions for the PM

- **D1: who plays the WM for the click.** The probe has no window manager, and activation needs the input system.
  (a) **The scenario grants the probe the input-system capability** (`process::root_input_system_cap()`, as the
  harness grants `root_browser_runtime_cap()`), the host activates its own focus, and the click arrives as kind-2
  relative reports from the real `usb-mouse`; the host tracks the cursor from a known start (the WM's job) and
  sends Servo the point. (b) The same grant, and the host also **claims the pointer route** and forwards each
  record to its own focus with surface-local coordinates, so the client side receives kind-3 absolute events, which
  is what the browser app gets from the real WM at S4. (c) No kernel input: the host sends `SendInputEvent`
  directly. **Recommendation: (b).** It runs the whole kernel path the browser app will use (records, consume-once
  forward, kind-3 delivery, `input::recv`), with the probe as the stand-in WM that `di1_forward` already is in the
  kernel. (c) would skip the input path the ladder names. The grant is scenario-only: the product never gives a
  content process the input system.
- **D2: one rung or two.** (a) S3 as one PR. (b) **S3a**: the timer, the post-load display list, and drawing with
  WebRender/SWGL (pixel probes on two frames); then **S3b**: the click through the input path (pixel probes on the
  frame after it, then the frame hash). **Recommendation: (b).** Drawing and input each bring a new closure piece
  (WebRender's threads in the script graph; the input grant and QMP mouse), and either can take several gate cycles;
  split, a red one doesn't hold the other back.

## 4. The oracle

One `about:srcdoc` page, 800 × 600 at scale 1, as in S1-S2. No text where pixels are probed: solid boxes at whole
pixels, so every probed pixel is an exact colour, with no anti-aliasing to allow for.

```
<!doctype html><html><head><style>html,body{margin:0;padding:0;background:rgb(255,255,255)}
#a{position:absolute;left:0;top:0;width:100px;height:100px;background:rgb(255,0,0)}</style></head>
<body><div id=a></div><script>S</script></body></html>
S = const a=document.getElementById("a");
    setTimeout(()=>{a.style.background="rgb(0,0,255)";console.log("timer")},50);
    a.onclick=()=>{a.style.width="200px";console.log("click")};console.log("ready")
```

(One line each in the code.) Frames, by hand:

| Frame | When | Probes (x, y) → expected BGRA |
|---|---|---|
| F0 | First display list (page source loaded) | (50, 50) red `00 00 FF FF`; (150, 50) white; (50, 150) white |
| F1 | First list after the `timer` log | (50, 50) blue `FF 00 00 FF`; (150, 50) white |
| F2 | First list after the `click` log (S3b) | (50, 50) blue; (150, 50) blue (`#a` is 200 wide); (250, 50) white; (50, 150) white |

The click is at (50, 50), inside `#a` before and after. **Ordering:** each frame is the first display list stamped
after its anchor log (S2's `check7_logic::displayed_after`, reused). F1's anchor proves S2's deferred check: a
list follows a post-load change. **Then the hash:** once every probe of a frame passes, the host prints the frame's
FNV-1a hash; S3b records F2's as the regression value (S3's own hash: L3 checks every pixel and records none). The probes are the oracle; the hash only guards
what they already proved.

## 5. Prior art and traps

No new engine or library: Servo's own rendering loop and input handling, WebRender 0.70 on SWGL as L3 drew it, and
our own input path. The prior art read for the principle is servoshell's embedder (it sends `SendInputEvent` after
the compositor's hit test) and WebRender's `wrench` (driving transactions from a display list); nothing is copied.
Licences are unchanged (MPL-2.0 for Servo and WebRender; WebRender's closure is already vendored for L3).

| Trap | Discriminator |
|---|---|
| T1. The post-load redraw waits on the script thread's 20 ms rendering timer (a timed channel wait over neo-crt's clock and `parking_lot_core`'s futex parker) | F1 is stamped after the `timer` log; the host prints the delay. No list within the budget, with `timer` logged, names the rendering timer, not the callback |
| T2. `setTimeout` never fires (the same scheduler) | The `timer` log never arrives; `ready` did, so the script ran and the timer is the fault |
| T3. Reading a display list inside the paint callback deadlocks (its info and data follow the send) | The host reads the receivers after the callback returns, as L3 does; a hang's last line is the `SendDisplayList` kind |
| T4. WebRender's own threads (render backend, scene builder) now run in the script graph's process | §6; a hang after `SendDisplayList` with no frame names the renderer, not script |
| T5. The display list's pipeline id and epoch don't match the transaction | L3's transaction code, unchanged; F0 failing with `SendDisplayList` seen points here |
| T6. The click is lost on our path: the route isn't live, the activation epoch drops early reports, or the record isn't forwarded (D1 (b)) | The host logs activation, every record, every forward result and every `input::recv` event; QMP sends the click only after the host prints that its route is live |
| T7. The cursor starts somewhere the host doesn't expect, or a usb-mouse report is clamped | The host warps the cursor's origin itself (the stand-in WM owns it) and logs the point it sends; the HMP script's moves are small and their sum is the click point |
| T8. Script never synthesizes `click`: down and up must hit the same element, with the pressed-button state matching | The host sends `Down` then `Up` at one point, with `pressed_mouse_buttons` as the constellation would set it; script's `click` log is the discriminator, F2 the effect |
| T9. Anti-aliasing at box edges | Probes are 50 px inside every edge |

## 6. Concurrency (pitfall bank)

New in S3: the script thread's timed waits now gate frames; WebRender's render-backend and scene-builder threads run
beside the script thread, Stylo's pool, SpiderMonkey's helpers and the font service at `NEO_SMP=4`; and (S3b) the
input route's delivery, from the HID driver's completion path to `input::recv`. No kernel change except the
scenario's grant.

| Class | S3 | Discriminator |
|---|---|---|
| CP-14 lost wakeup | Touches: WebRender's threads and the script thread park on channels between frames | Every frame arrives; a lost wake is a hang whose last line names the message |
| CP-58 a periodic rescuer hides a missing wake | **Touches** (S2 left it to S3): the 20 ms rendering timer and `setTimeout` | Only the 20 ms timer's callback or a `TickAllAnimations` sets `needs_rendering_update` (`script_thread.rs:1086`, `:1935`), and the host sends no `TickAllAnimations`. S3a's check 8 requires F1 within 1 s of the timer's log **and** no host message to the script thread in between, so F1 can only have come from the 20 ms timer: if it stops firing, there is no F1 and the check fails. The delay is printed; a miss is reported, not retried |
| CP-107 sequence condvar wake order | Touches: the renderer's and the script thread's neo-crt condvars | As S1-S2: C3c-2's guard; a hang names the wait |
| CP-111 last reference dropped under a lock | Touches: each frame's WebRender instance and its threads (scene builder, render backend, worker pool) | `draw` shuts each instance down synchronously (`RenderApi::shut_down(true)`, then `deinit`) and waits, bounded at 5 s, until: the scene builder's loop has ended (its hooks' `deregister`); the render backend's has (`RenderNotifier::shut_down`); both threads have dropped what they owned (the notifier and hooks counts are back to ours); and every worker of the pool, counted against its size (`current_num_threads`, read when the pool is built), has run its start and exit handlers. For the workers, the guarantee is exactly this: every worker ran its exit handler; after it, a worker runs only the pool's own return path and holds nothing of the renderer, the GL context or the framebuffer. The worker closure is `|| thread.run()` (rayon-core 1.13.0 `registry.rs:95`), capturing a `ThreadBuilder` (`registry.rs:21-28`), and the registry's handlers capture only the two counters (`render.rs`, the pool's build). The pool gives no join, and dropping it doesn't block (`thread_pool/mod.rs:399-402`). Check 11 (`teardown_logic.rs`, host-tested in `s3_teardown_tests.rs`, with Janus's schedule: a pool of 2, one worker started and exited) fails if any of this is missing for either frame |
| CP-85 exit retires only the calling thread | Touches: exit with WebRender's threads alive | The kernel's exit-0 / frames-returned check |
| CP-37, CP-54, CP-102 (input delivery, route cap, epoch check-then-act) | S3b reads them, changes nothing: the kernel's delivery code is unchanged | T6's logs; `di1_forward` and the input-queue scenarios stay the kernel's guards |
| Channel shutdown order (S1) | Touches: the renderer is one more party | The exit check |

It gets a cross-family AAG lens, as S1 and S2 did.

## 7. Kill-switch, invariants

- **Kill-switch:** new scenarios on probe binaries; the browser app, image A and the default build don't change
  (`browser-script` arrives at S4).
- **A1:** no JIT. **A2:** WebRender's and SWGL's allocations are on the syscall heap, under the C2.2 quota.
  **A4:** the probe's syscall-site check. **C2:** no socket, no file outside the bundle.
- **The input grant (D1)** is a scenario's `InheritedHandle`, never the product's: a content process with the input
  system could take every key. The S3b PR names it in its invariants section, and the scenario fails if the probe
  can activate without it (a negative leg: the same probe without the grant gets `EPERM` from activate, `caller_holds_input_system`,
  `syscall.rs:10273`).
  **As built (S3b):** the stand-in WM is its own process (neo-worker's `script-click-wm` role), which alone gets the
  grant; the probe grants it its activator, as the L5 browser does neo-init's WM, and std doesn't change. The
  negative leg runs that WM without the grant. `docs/THINK-2026-12-04-ot61-s3b-click-input-path.md` has the details.

## 8. Steps

1. **S3a.** The host keeps the display-list receivers and draws with L3's WebRender/SWGL path; the timer page and
   frames F0-F1; scenario `script_render_smoke`. Close-gate, full tier, PR.
2. **S3b** (after S3a lands). The input grant, the stand-in WM (D1), the HMP click; frame F2 and its hash; scenario
   `script_click_smoke`, with the negative leg. Close-gate, full tier, PR.

Each PR carries its trap rows, its CP rows and its "Weakened:" line.
