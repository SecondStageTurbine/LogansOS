<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: A1b, several windows on screen

**Seat J, 2026-12-06.** OT-88's rung A1b (`docs/THINK-2026-10-29-ot88-app-model.md`, rung table, and §2.3 items 1-3).
It was blocked on A3p (#189, landed 2026-12-06). It comes after J.c.'s one-window-first decision
(`Plans/DECISION-2026-11-11-one-window-first.md`), which moved A1b and A1c off the critical path to "Files opens a file
in the editor". Files, the editor and Arthur now all run as clients, one in front at a time. This note maps what A1b
must change in today's WM, and how the gate proves it.

**The one-line finding.** The policy is already decided (§2.3 of the app-model THINK). What it needs from the code:
- the client table has no frame: no position, no size, no stacking order, no shown or minimised state;
- the scene has one client plane, one glow and one frame panel;
- the WM bakes the chrome into the base layer, under every window;
- `commit` presents only `apps.front`.

So A1b is mainly a **scene change**: per-window frames composited in stacking order. The client table, the turns, the
parked loop and `hand_over` stay nearly as they are. One choice makes the cost much lower than the app-model THINK
assumed: blur the backdrop **once**, at full screen, and cut every window's frost out of that (§3.3).

**Scope.** A1b only, as the rung table splits it, and as the PM confirmed (2026-12-06): designed for the apps as they
exist, with frame geometry kept per window. §6 lists what A1c will need from that model:
- N windows, stacking, focus and raise, hit-testing and grabs, minimise and restore;
- moving each window by its title band is in A1b, since a stacked window that can't move can't uncover another (§3.5);
- per-window resize and snap stay in A1c.

The frame model below keeps geometry per window so A1c only adds the gestures.

## 1. Today's WM, as A1b finds it

All `ds:` references are to `userland/neo-init/src/desktop_session.rs` at `origin/main` 6eb46ad08; `na:` is
`userland/neo-atrium/src/`.

| Part | Today | Where |
|---|---|---|
| Client table | `Clients { slots: [Option<Client>; 6] }`, Arthur at 0. A `Client` holds its channels, process, buffer, activator, registry, identity and read-only pixel mapping: no geometry, no shown state | ds:106-158 |
| Which one shows | `Apps.front`, one index. `switch` runs `hand_over` (swap the route, `K`, wait for `D`), then `show` copies that client into the one `client_copy` | ds:4106-4126, 5310-5387, 5444-5451 |
| The others | Keep their turns; commits are accepted and their registries updated, nothing presented (`shown = apps.front == index`) | ds:4890, 3286-3327 |
| Compose | Up to 5 layers: the base (backdrop with frost, title and frame chrome baked in), the glow, the one client copy, the busy emblem, the Lens. `compose_layers_xrgb8888` back to front over one damage rect | ds:1097-1206; `libneo/src/atrium_wm.rs:375` |
| Present | One `sys_buffer_commit_damage` + `sys_fb_present` per rect, one fence wait. The WM composes into its own persistent output plane, so there is no buffer-age problem (pitfall 10 of the survey) | ds:1220-1253 |
| Frost | `blurs: Option<[Blurred; 4]>`; the frame panel is re-blurred from the backdrop on each move (`place_frame`) | na:scene.rs:123, 571-617 |
| Geometry | One `Layout { frame, client, glow }`, centred; Arthur's DI-1b move and resize, the configure mailbox minted for Arthur only | na:layout.rs:152-335; ds:714-851, 6655-6725 |
| Pointer | One `Ctx` (client, frame, title, activator of the front). Press order: resize edges, title, client (if focused), chips, frame (if unfocused: `FocusWindow`, consumed), Spine. `Grab::Client{target}`; a grab ends when the front changes | ds:8721-9111 |
| Keyboard | The route, moved by `home::swap_to(activator)` inside `hand_over` | ds:5331-5347, 7894 |
| Loop | Per pass: Arthur's flush, `apps::turns` (one request per client, rotating start), `pointer_tick`, one Arthur request, park on `sys_wait_any` (every client's surface and session, cap 14 of 16) | ds:2369-2555, 3679-3755, 4860-5073 |
| Switch | `atrium-apps` (off: the Arthur-only WM) | `userland/neo-init/Cargo.toml:94-100` |

## 2. What changes, part by part

### 2.1 The window set (a new pure module, host-tested)

`neo_atrium::windows` (built host-only on `claude/a1b-windows`). It is pure, with no syscalls; every decision is a
function of it. Its full contract (Janus, relay 624, item 1):

**Representation.**
- `Rect { x, y, w, h }`, `usize`, **half-open**: it holds `x..x + w` by `y..y + h`. An empty rect (`w` or `h` 0)
  holds nothing.
- `Id { client, generation }`: the client's table index (`< MAX` = 6) and its generation (`apps.generation[]`).
  Every reference to a window across turns is an `Id`: a grab, a pending raise, a configure, a commit (CP-12).
- `Window { id, frame, state: Shown | Minimised }`. From the frame:
  - the client rect is `(x + PAD, y + TITLE_H, w - 2·PAD, h - TITLE_H - PAD)`;
  - the title band is `(x, y, w, TITLE_H)`;
  - the light is the frame grown by `GLOW` on every side.

  So the light holds the frame, which holds the title band and the client.
- At most one window per slot. `order` is the client indices, bottom to top. The **focused window is the top
  `Shown` one**, and there is no other focus state.

**Operations.** Each returns its damage (§3.1) or `Refused`, and changes nothing when refused.

| Op | Order and focus | Refused |
|---|---|---|
| `open(id, w, h)` | The frame at the cascade's next place: the first centred in the work area, each later one 32 px right and down from the last, wrapping to the area's top-left when the frame and its light would leave it. Pushed on top, so focused | `Frozen`; `Taken` (slot ≥ `MAX` or already holds a window, any generation); `NoRoom` (the frame and light can't fit) |
| `raise(id)` | To the top, focused. Already on top: no change, no damage | `Frozen`; `Unknown` (no window, or another generation); `State` (minimised) |
| `minimise(id)` | State only; its place in the order is kept. If it was focused, the focus goes to the next shown window down | `Frozen`; `Unknown`; `State` (already minimised) |
| `restore(id)` | Shown, to the top, focused | `Frozen`; `Unknown`; `State` (already shown) |
| `remove(id)` | Out of the order. If it was focused, the focus goes to the next shown window down. **Allowed while frozen** (§5) | `Unknown` |
| `move_to(id, x, y)` | The frame's origin, clamped so the frame and its light stay inside the work area (edge clipping is a clamp, never a partial frame). Order and focus unchanged | `Frozen`; `Unknown`; `NoRoom` |
| `next_in_order()` | Super+Tab: the bottom shown window, which the WM then raises (raising the bottom each time walks the whole stack). `None` with fewer than two shown, or frozen | none |
| `hit(x, y)` | The top shown window whose frame holds the point. Within it, the title band wins over the client, and the client over the border (the side and bottom strips). A light is not part of a window | none |
| `uncovered(id, r)` / `commit_damage(id, d)` | §2.3 and below | none: an unknown or stale `id`, or a minimised window, gives an empty region |
| `first_visible(r)` | The position in the shown order of the highest window whose client rect holds all of `r` (compose starts there, §2.2) | none |
| `is_live(id)` | Whether `id` still names a window: false once removed, and false for any other generation in the slot | none |

**Visible regions.**
- `uncovered(id, r)` is `r` ∩ the window's light, minus the client rect of every shown window above it, in stacking
  order.
- Each subtraction (`minus`) cuts each piece into at most four disjoint rects, in a fixed order: above the cut, below
  it, left of it, right of it.
- The result is a `Region` of at most `REGION_MAX` = 16 disjoint rects.

**Its bound:**
- five cuts each landing inside one piece give 1 + 3·5 = 16;
- a cut that crosses several pieces can give more. On overflow, the region becomes the bounding rect of its pieces
  before that cut.

That over-covers, but the bounding rect is still inside `r`. Compose paints every layer above a rect over it (§2.2), so
a larger damage region repaints the same pixels and only costs time. The overflow is therefore a cost, never a wrong
pixel. A KAT drives the overflow, and another a six-fragment case.

`Apps.front` remains for one rung, as `windows.focused()`, so the keyboard path keeps one source of truth. Every gate
leg below has a host KAT here first (§7).

### 2.2 Compose: per window, back to front

The base layer keeps only the backdrop and the desktop chrome: the Spine, Home and the chips. Each shown window adds
its own layers, bottom to top:
1. its glow, only for the focused window (the focus light, §2.3 item 2);
2. its frost panel, the frame's rect cut out of the full-screen blur (§3.3). Under Reduce Transparency it is the
   opaque frame colour, as today;
3. its title strip: a cached `frame.w × TITLE_H` plane, redrawn only when the title, the focus or the width changes;
4. its client copy.

Arthur's Lens stays attached to Arthur's window and stacks with it.

With six windows this is at most 1 + 6 × 4 + 2 layers. `compose_layers_xrgb8888` already takes a slice; the fixed
array of 5 becomes a bounded array of 27.

**Occlusion, cheaply.** A client copy is opaque, so before composing a damage rect the compositor walks the stack from
the top. Once a rect is wholly inside some window's client rect, every layer below that window is skipped for it.
That is one rect test per window per damage rect, never a region algebra. Partly covered rects compose every layer
that touches them, which is correct by construction: upper layers paint over lower ones. This is the cut-down form of
the opaque-region subtraction in wlroots and Serenity (survey pitfalls 3 and 4). The frost is *not* opaque in that
sense: it shows the backdrop, so it never hides a layer.

**Per-window client copies.** Today's single `client_copy` becomes one plane per client: 640×400×4 B = 1 MiB each, or
4 MiB under `desktop-resize`. Six clients is 6 MiB, or 24 MiB, as §2.3 of the app-model THINK budgeted. A copy is made
on commit (`snapshot`, as now), so a window behind another still has its last frame when it is raised.

### 2.3 Which commits present

`commit`'s `shown` becomes "the window is `Shown`", not "it is `apps.front`".

**A commit is checked against the live window first** (Janus, relay 624, item 2). The commit carries the `Id` the
WM stored with that client at its handshake. Before the snapshot or any present, `windows.is_live(id)` must hold.

The sequence this guards: client (5, g) queues a commit, exits and is removed, and (5, g+1) takes the slot before the
commit is handled. Today's structure already stops it twice:
- requests are read from each client's own channel;
- `end` closes that channel and releases its pixel mapping in the same step as `windows.remove`.

The `Id` check is the third guard, and the one a host KAT can hold. `commit_damage` of a stale `Id` is empty, so
nothing is presented. The WM also skips the snapshot, so nothing is copied into the new client's plane. The registry's
identity check (`commit` refuses another channel's identity, ds:3286-3327) stays.

Then:
- every shown window's commit damages `damage ∩ uncovered(i)`, after translating the client damage to the screen (`commit_damage`, §2.1);
- an empty intersection (fully covered) copies the pixels and presents nothing;
- a minimised window's commit is accepted, its registry is updated and it is copied, but nothing is presented. That is
  today's not-in-front path, kept for one state only.

A terminal behind the editor keeps scrolling where it shows.

**Pacing (survey pitfall 7).** A covered or minimised window is not throttled in A1b. Its commits cost one copy each,
and the turn rule (one request per client per turn) already bounds that. If the frame-time leg shows it matters,
skipping the copy for a covered window, and copying in full on reveal, is the follow-up.

### 2.4 Focus, raise and the keyboard

- **Focus is the top of the stack.** A click on any part of an unfocused window raises it and focuses it, and the
  click is consumed (`Grab::Consumed` until all buttons are up). That is today's `FocusWindow`, extended from "the
  frame" to "anywhere in the window", and it matches Haiku's default (survey (c)). Serenity and Orbital deliver the
  first click; the app-model THINK chose consumption so a focusing click never presses a button. A per-window
  accept-first-click flag is a later rung if an app needs one.
- **Raise and focus are one step, ordered so focus moves only after the raise.**
  1. `windows.raise(i)`, then the raise's damage is presented;
  2. then `hand_over` to the window's activator, the same `swap → K → D` as today.

  A failed `hand_over` (the client died mid-switch) lowers nothing and focuses the next window in the stack, the same
  as `fall_back`.
- **Super+Tab** focuses and raises the next shown window in stacking order. That replaces `next_live`'s slot order.
- **A Spine chip:**
  - not running: launch;
  - minimised: restore, raise and focus;
  - shown, not focused: raise and focus;
  - focused: minimise, and focus goes to the next window down. This is the usual taskbar toggle; the app-model THINK's
    "Spine chip shows a running, minimised app" needs a way to minimise, and the chip is the one A1b has.

### 2.5 Pointer: hit-testing, hover and grabs

**`Ctx` per press.** On a fresh press with no grab held, `windows.hit(x, y)` picks the window. Then, in order:
1. the press lands on an unfocused window: raise, focus, consume (§2.4);
2. the focused window's title band: start a move grab (§3.5);
3. the focused window's client rect: `Grab::Client { target: (client, gen) }`, with coordinates relative to that
   window's client rect.

Chips and the Spine keep their place in the order, ahead of every window.

**Hover and motion** with no button held go to the focused window's surface only, as the rung table says. The wheel
keeps going to the window under the pointer, if that is the focused one.

**One grab at a time, held until every button is up** (Serenity's and Smithay's implicit grab, survey pitfall 8).
Today's `Grab` is already this. A1b adds two resets to the "front changed" cancel:
- **the grabbed client dies:** `remove(i)` cancels a grab whose target is `(i, gen)`;
- **the grabbed window is minimised:** the same.

After a reset the WM consumes until all buttons are up (CP-52's rule), so the rest of the drag can't land on another
window. The rung table's leg ("the probe app dies mid-drag with Arthur shown: the grab resets, Arthur's window is
repainted whole, focus goes to Arthur") is this reset plus `remove`'s damage.

### 2.6 Minimise and restore

- **Minimise** removes the window from the composited set but keeps its client running, its copy current, its frame
  and its place in the order.
- **Restore** puts it back on top.

Both damage the window's whole frame and glow rect, **taken before the state changes** (survey pitfall 2: damage
taken after the window has left the list leaves a ghost). The lock screen (OT-66 L2) hides every window the same way
it hides today's one, since it composes only the lock's frame.

## 3. Costs and choices

### 3.1 Damage, per change

Two kinds of damage, with separate bounds (Janus, relay 624, item 3).

**A window-set change** (open, raise, minimise, restore, remove, move) returns a `Damage` of **at most two rects**,
presented as separate rects, never their union: two far-apart frames would union to most of the screen.
`commit_present_rects` already takes several rects.

**The coalescing rule:**
- a rect that lies inside one already held is dropped;
- a held rect that lies inside the new one is replaced by it.

**Why the pixels are the same.** Compose repaints every pixel in a damage rect from the layers, top to bottom, so a
damage set and any superset of it present identical pixels: a superset only costs time. A window's light rect holds
its frame, which holds its title strip, its frost and its client (§2.1). So any change to those is inside the light
rect, and listing the light rect covers it.

That gives every change at most two light rects:

| Change | Rects (light = the frame grown by `GLOW`) | Count |
|---|---|---|
| Open i | i's light; the old focused window's light (the focus moved off it) | ≤ 2 |
| Raise i (focus j → i) | i's light (it covers the parts that were hidden, its own title strip and its light); j's light (its light and title strip change) | ≤ 2 |
| Minimise i | i's light, taken before the change; if i had the focus, the new focused window's light | ≤ 2 |
| Restore i | i's light; the old focused window's light | ≤ 2 |
| Remove i | i's light if it was shown, taken before the change; if i had the focus, the new focused window's light | ≤ 2 |
| Move i | the old light and the new light (survey pitfall 1); none if the frame didn't change or i is minimised | ≤ 2 |

The earlier table's "two lights plus both title strips" for a focus move is exactly this. Each title strip lies inside
its own window's light, so the coalescing rule drops it and the pixels are the same. The code holds the bound with a
debug assertion. In a release build, a third rect would be unioned into the second: still a superset, so still the
same pixels.

**A commit** returns a `Region`: the client damage moved onto the screen, cut to the client rect, minus the client
rects above (§2.1). It holds **at most 16 rects**, with the overflow rule there. Its rects are presented separately,
like a change's.

### 3.2 Frame time under TCG

Today a commit composes the base plus one client over its damage. With N windows, a commit still composes only its
damage. The extra cost is the layers *under* it inside that rect: the backdrop, and the frost and title strips of any
window below. Occlusion skips everything under an opaque client rect. So:
- a commit to the top window costs about what it costs now;
- a raise or a move repaints at most one or two frames' worth of pixels, once.

**The witness the rung table asks for** reuses `desktop_drag_perf_boot`'s measurement (`DESKTOP drag perf frames=
frame_us_mean=`, ds:7015-7041):
- the same drag with one window shown, then with the probe app shown behind it;
- the scenario logs both means;
- the check is a ceiling: two windows cost at most 1.5× one window's mean. That is a budget, set by the first
  measurement and stated in the PR. It is not hidden in a tolerance.

### 3.3 The frost: one full-screen blur

Today each frame panel is blurred from the backdrop **for its own rect** (`blur_rect`, na:scene.rs:1731), on every
move. With N windows that is one blur per window per move. Instead, A1b blurs the whole backdrop **once**, when the
backdrop is set, and cuts each window's frost out of that plane:
- a move costs a blit, not a blur;
- N windows cost no more blurs than one;
- it is the cheap form niri ships ("xray" blur: blur sampled from the wallpaper only, computed once, survey
  pitfall 6), and it is exactly the app-model THINK's rule that frost samples the backdrop, not the windows beneath.

**The cost:**
- one more full-screen plane: 1920×1080×4 B ≈ 8 MiB at the larger reference screen;
- one full-screen blur at startup and on each wallpaper change, instead of a frame-sized blur per move.

**No visible difference (corrected 2026-12-06, by KAT).** This note first expected the frost's edge pixels to change,
on the theory that today's per-rect blur clamps its samples to the rect. It doesn't, for two reasons:
- `blur_region` sources `BLUR_MARGIN` = 3 × `BLUR_RADIUS` pixels around its box, exactly the reach of its three box
  passes per axis;
- both blurs clamp at the screen's edge.

So the full-screen frost equals today's per-frame frost at every pixel of every frame. The KAT
`the_screen_frost_equals_the_per_frame_blur_everywhere` (branch `claude/a1b-frost`) compares every pixel of eleven
rects: interior, each edge, the corners, 1 × 1, exactly one margin in and one past it, and the whole screen. Making the
margin one pixel short fails it. **The frost changes no capture.**

**As built (the wiring's first commit, PM-approved 2026-12-06): frost per window, no full-screen plane.** The
full-screen frost would hold three 32-bit wide planes (`Blurred`), about 24 MiB at 1920×1080, not 8. The wiring
instead blurs each window's frost over its own frame, when its frame plane is painted
(`BaseScene::paint_window`). The frost KAT shows the two are pixel-identical, so nothing on screen differs. What
this costs:
- a move or a resize costs one frame-sized blur, as it does today;
- a commit or a raise costs no blur;
- the memory is each window's frame plane, its frame's size at 4 bytes a pixel.

**Known gaps in the first wiring** (each named here so a review reads them with the code):
- **The Lens isn't composited under `atrium-windows`.** It is Arthur-attached chrome in today's base; as a window it
  needs its own place in the stack. It will be its own step, or A1c. With the switch off, it is as before.
- `desktop_windows_picker_boot` waits for I1b's picker wiring on `main` (§5).

### 3.4 The kill-switch

A new feature, `atrium-windows`, implies `atrium-apps`.
- **Off:** today's one-front WM, bit for bit. The ISC is that every existing desktop scenario's captures are unchanged
  with the feature off, the same rule A1a used for `atrium-apps`.
- **On:** the window set, per-window compose and the full-screen frost.

Image A turns it on only when A1b's gate passes; the image plan is the PM's.

**The rebaseline (the PM's decision 3, §10).** The frost no longer forces one (§3.3, corrected): a capture changes
only where A1b changes what is on screen, for example a second window shown, or a title strip drawn as its own
layer if it differs from today's base. **The PR lists every capture hash it rebaselines:** the scenario, the
old and new hash, and the reason (a second window on screen, a title strip). Any capture that changes with
the feature off is a failure, not a rebaseline.

**As built: the rebaselined-hash list is empty.**

*Feature off.* All 50 `desktop_*` scenarios were swept without `atrium-windows` at `6cbb98875`, the head the
relay 678 review cleared. That head includes the relay 668 fixes and neo-init's dev `opt-level = 1`. The sweep ran
locally under QEMU:
- all 50 pass;
- the sweep writes 56 captures, and all 56 sha256 values are identical to the base `85f9810fe`'s.

An earlier sweep, at the step-6 head `663bde923`, also passed 50 of 50. One of its captures,
`desktop_apps_grab_boot.ppm`, differed once there. Four reruns, two at each commit, all matched the base, so it was
capture-timing variance; the sweep at `6cbb98875` doesn't show it.

*Feature on.* No existing capture changes. The existing scenarios don't build `atrium-windows`, and no scenario
pins a whole-frame hash. The captures under the feature are all new, so none has an earlier hash to replace. Each
is checked by its logs and, where the leg asks for it, an FNV over a client rect:
- `desktop_windows_two_boot` and `_end`;
- `desktop_windows_raise_boot`;
- `desktop_windows_move_boot` and `_end`;
- `desktop_windows_minimise_boot`, `_restored` and `_end`;
- `desktop_windows_perf_boot`;
- `desktop_windows_oracle_boot` and `_end`;
- `desktop_windows_drag_death_boot`;
- `desktop_windows_arthur_hang_boot`.

`login_windows_lock` and `login_windows_open_with_lock` check their serial logs only. Image A doesn't turn the feature on in this branch, so no product
capture changes either.

### 3.5 Moving windows by the title band, in A1b

The rung table puts move and resize "per window" in A1c. A1b needs **move** anyway: two windows of the same size, one
on top of the other, are a stack nobody can uncover. The app windows are all 640×400 and start in the same place.
- **What A1b takes from A1c:**
  - DI-1b's move (the title-band drag, the outline, the move on release) made per window;
  - a cascade for new windows: each opens 32 px right and down from the last, wrapping inside the workfield.
- **What A1c keeps:** resize by edges and corners per window, and the snap. Those need the configure mailbox per
  client; A1b leaves the mailbox Arthur's only.

The rung-table leg "Arthur and the probe app shown side by side" uses the cascade plus one move, with no resize.

## 4. Concurrency pitfall bank (`docs/concurrency-pitfalls.md`)

The WM is one thread; A1b adds no thread, lock or atomic. The classes it touches are those of cross-turn state that
names another client:

| CP | Touches | How A1b stands | Discriminator |
|---|---|---|---|
| CP-12 (ABA, slot reuse) | Introduces a risk. A grab, a pending raise or a focus target that names a slot outlives that client, and the slot is reused by the next launch | **Guard:** every such reference is `(client, gen)`; `remove` cancels any reference whose gen matches | Host KAT: a grab on `(5, g)`, the client ends, a new files client takes slot 5 at `g+1`, the release reaches nobody. QEMU: the probe-dies-mid-drag leg |
| CP-14 (lost wakeup) | Leave as is. The parked loop's wait set already holds every client's surface (`wait_items`, ds:3720-3755); A1b adds no wait item. Making more windows present does not change what wakes the WM | N/A | `desktop_idle_parks` with two windows shown stays parked (no spin) |
| CP-52 (a lost button-up leaves a stale grab) | Touches it. More windows means more targets for a stale grab | **Guard:** the grab resets on death and on minimise (§2.5) and then consumes until all buttons are up; RESYNC handling (`pointer_grab::decide`) is unchanged | Host KATs on `decide` with a window removed mid-grab; the QEMU drag-death leg |
| CP-54 (a bounded step with an uncapped lookup) | Touches it. Hit-testing walks the stack | **Guard:** the stack has at most `MAX` = 6 entries, so `hit` is ≤ 6 rect tests and `uncovered` ≤ 5 cuts. The cuts' *output* is bounded separately: a `Region` holds ≤ 16 rects, and on overflow it falls back to a bounding rect (§2.1). Six cuts don't bound the fragment count by six (Janus, relay 624) | Host KATs: the stack refuses a seventh slot; a six-fragment case; the overflow case |
| CP-61 (a wait registered on what a slot held) | Leave as is. A1b changes no wait registration; a window's state change doesn't move its surface handle | N/A | `desktop_apps_reuse_boot` unchanged |

No new invariant enters the ledger. I-14 is unaffected: no driver path, no DMA.

## 5. Trusted views and the lock, with N windows

Seat M's two cleared branches touch the same loop:
- `claude/ot127-i1a-wm-grants` @ `e532508a7`: the `sak_latch` module, through which every read of the kernel's SAK
  latch now goes, with an xtask check that fails a direct read anywhere else in `neo-init`; and Super+G's
  `grants_request`, served by the session loop only with nothing owed to Arthur.
- `claude/ot127-i1b-picker-glass` @ `c30e009c3`: `neo_atrium::picker_glass`, whose `paint` draws the trusted picker
  from `base`, the WM's own scene with **no client surface in it**. Its KAT
  `a_full_screen_client_never_reaches_the_frame` holds the frame to be equal with and without a client.

The trusted-view rule (`docs/THINK-2026-12-04-interface-i1-capabilities.md` §2) is that while a trusted view is up,
the WM holds the client and composites only its own frames. Today "the client" is one front window. With N windows,
A1b holds to these rules:

1. **`base` stays client-free.** A1b moves the frame panel and title out of the base and into per-window layers
   (§2.2). The base is then the backdrop and the desktop chrome only, which is what `picker_glass::paint` asks for.
   The full-screen frost plane is made from the backdrop alone, so it carries no client pixel either. No window
   layer, frost cut or title strip, is ever passed to a trusted view's paint. The trusted view draws over the dimmed
   base, and no window shows at all while it is up. That is stronger than "outside every client rectangle", and it
   holds with six windows as with one.
2. **The window set is frozen while a trusted view is up** (the picker, the grants view when #185 lands, the
   permission prompt):
   - no raise, minimise, restore or focus change;
   - Super+Tab and chip clicks are not served;
   - a held grab is cancelled when the view opens, and the pointer consumes until all buttons are up (CP-52);
   - every window's commits are accepted and copied, and none is presented (the minimised path, for all of them).

   When the view closes, the whole screen is repainted from the window set, and focus goes back to the window that
   held it (`hand_over` to its activator).

   **A client that ends while frozen** (Janus, relay 624, item 4):
   - Its removal is applied at once: an ended client can't stay in the set, and `remove` is the one operation the
     freeze allows. Its damage is discarded, since nothing is presented while frozen and the close repaints the
     whole screen.
   - There is no saved-focus copy to reconcile. The focus is always the top shown window, so after the removal it is
     already the next shown window down, and the close hands the keyboard to `windows.focused()` as it stands then.
     If none is left, the keyboard goes to the Spine, as `fall_back` does today.
   - The order of the others is untouched.
   - A commit that client queued before it ended fails the live-`Id` check (§2.3), frozen or not.
   - Host KAT: a client ends under a frozen set, and the focus and order after thaw are checked.
3. **Super+Tab is a SAK bit,** so A1b reads it only through `sak_latch::take`, never directly. The xtask check
   enforces that. A1b adds no new chord.
4. **The lock (OT-66 L2).** `compose` already composes only the lock's frame while locked (ds:1097-1102), so one
   early return hides every window. While locked:
   - the window set is frozen, as for a trusted view;
   - minimised windows stay minimised;
   - a grab is cancelled at lock time.
   The unlock repaints every shown window and restores the focus held before the lock. Super+G typed at the lock is
   dropped, as I1a does; nothing in A1b carries a window action past an unlock.

   *As built (relay 668 item 3):* nothing opens a window while the set is frozen, which covers two paths.
   - **Files' "open with".** One that arrives as the session locks is held. Files waits for its reply, which
     costs it nothing. The held request is launched on the first turn after the unlock's thaw. If Files ended in
     the meantime, the request is dropped and its file closed.
   - **Every other launch.** `apps::open` refuses any other launch while the session is locked or locking
     (Arthur's, say), as A2 drops a switch. It logs `DESKTOP apps launch dropped lock` and returns the spawn
     failure.

   `win_open` no longer thaws the set to open a window under the lock. `login_windows_open_with_lock` drives
   the first path: the request reaches the WM 1.5 s after Super+L, then it is held, released after the thaw,
   and the editor opens. The refused-launch path has no scenario.
5. **The order of the two branches against A1b.** Both are cleared and queued to land first. A1b rebases onto them.
   The seams they share are `pointer::take_sak` (I1a) and the base passed to the picker's paint (I1b, wired by
   `desktop-picker-glass`). A1b's compose change keeps the base's name and contents, so the wiring doesn't move.

**Gate addition.** One more leg, `desktop_windows_picker_boot`, with two windows shown and the picker opened:
- the screendump equals the same picker over a session with no clients (I1b's own check, now with two windows);
- after the pick, both windows are repainted and the focus is back where it was.

## 6. What A1c will need from the frame model (requirements only)

A1c adds floating and snap. A1b's model must not rule any of these out:

| A1c needs | A1b's model | Ruled out? |
|---|---|---|
| Position and size per window | `Window.frame` is a per-window `Rect`; the client rect and glow are derived from it per window (`Layout::placed`, made per window) | No |
| A z-order that isn't the client table's order | `order` is its own list of client indices, bottom to top, apart from the table's slot order | No |
| A snap target as a rect | A snap is a frame `Rect` (the left or right half of the workfield) given to the same per-window frame field, plus the size before the snap to restore. That needs one more field (`restore: Option<Rect>`), which A1b doesn't add and doesn't preclude | No |
| The damage of a moved window | `move_to` returns the old and the new frame-and-glow rects, presented separately (§3.1). Resize and snap are the same change with a different size | No |
| A resize through the client's configure mailbox | The mailbox is per session and minted only for Arthur today (ds:6705-6725). Each `Window` names its client, so a per-client mailbox hangs off the client table, not the window set. A1b doesn't touch the mailbox | No, but it is A1c's main piece of work |
| Size-dependent client copies | A1b sizes each copy plane at the buffer maximum (`BUFFER_W` × `BUFFER_H`), so a resize never reallocates | No |

## 7. The gate

Host KATs come first, in `neo_atrium::windows` and the compose path:
1. the stacking ops (raise, minimise, restore, remove), `focused`, `next_in_order`;
2. `hit` over overlapping frames, including the title, client and border of each;
3. `uncovered` with 0, 1 and 2 windows above;
4. the damage of every change in §3.1, checked against hand-computed rects (the byte-oracle rule: the expected rects
   are written out, not derived from the code under test);
5. compose: two overlapping windows on a fixed-advance fixture, the result compared pixel for pixel with a
   hand-composed expectation, including the occlusion skip;
6. the CP-12 grab-on-reused-slot case;
7. the frozen set: with a trusted view up, raise, minimise, restore, focus and Super+Tab change nothing; a client
   that ends under it is removed, and the focus after thaw is the top shown window left (§5);
8. Janus's oracle cases (relay 624):
   - a stale generation and slot reuse: every operation on the old `Id` is refused, and its commit is empty;
   - a duplicate open is refused;
   - the hit boundaries: half-open rects, title over client over border;
   - fragmented visibility: two clients over a third leave six fragments, checked against hand-computed rects
     and the area;
   - the region overflow.

**Then the QEMU legs, one scenario each, every one under `atrium-windows`:**

| Leg (the rung table's words) | Scenario | Check |
|---|---|---|
| Arthur and the probe app shown side by side, both committing; the capture shows both, the focused one lit | `desktop_windows_two_boot` | *As built (relay 668 item 5):* the probe app opens cascaded on top of Arthur's window. The pointer leaves the windows, then two keys go to the probe app. After the WM answers the second key's commit, the probe app logs that frame's FNV (`probe-app-key-fnv`). The capture taken then has the same FNV over the probe app's client rect (714, 403, 640, 400). **Gaps:** Arthur's window has no FNV check, because Arthur logs none of his frame. The windows aren't moved apart, and the glow isn't checked by pixel. Super+Tab then raises Arthur's window |
| A click on the unfocused window focuses and raises it, and the app does not receive that click | `desktop_windows_raise_boot` | After the click, `DESKTOP focus client=<probe>` and the raise logged. The probe app's pointer count is unchanged across the click and +1 after a second click |
| Keys reach only the focused window | the same scenario | Each client's receive count (as A1a's leg) |
| The probe app dies mid-drag with Arthur shown: the grab resets, Arthur's window is repainted whole, focus goes to Arthur | `desktop_windows_drag_death_boot` | *As built (relay 668 item 5):* a press on the probe app's title band starts a move, and held moves carry it. Then the probe app's key ends it while the button is still down. Its window leaves the set (`DESKTOP windows removed client=1`), and the front goes to Arthur (`via=client-ended`). The next held move resets the drag (`DESKTOP pointer grab reset kind=move reason=front-changed`), so the release moves no window: no `DESKTOP windows moved` line appears. Before the fix, the release would have moved Arthur's window. The next press reaches Arthur. **Gap:** the damage of Arthur's repaint isn't checked |
| A minimised app's commits are not presented | `desktop_windows_minimise_boot` | The probe app keeps committing while minimised; the presented-rect log shows none of its rects; restore presents its latest frame (FNV) |
| Frame-time witness for two windows against one | `desktop_windows_perf_boot` | §3.2's two means and the ceiling |
| Two windows and the trusted picker (§5) | `desktop_windows_picker_boot` | The picker frame equals the no-client frame; after the pick, both windows are repainted and focus is restored |
| The switch off: every desktop scenario unchanged | every existing `desktop_*` scenario, built without `atrium-windows` | Captures and logs unchanged (the kill-switch ISC) |

The PR is `full-alone` under OT-58 (it changes the WM's present path), so its PR run is the 4-shard gate.

**As built: the WM's debug stack (relay 668 fixes).** In the debug QEMU build, a client that ended in a login session
made the WM fault at its 64 KiB stack's guard page. The page fault's address was 67,080 bytes below the stack's top.
- **Where the stack goes.** The session loop holds about 49 KiB before any client work starts (`run` 28.5 KiB,
  `arthur_session_turns` 12.7 KiB, `apps::turns` 7.2 KiB). The client-ended path then adds about 16 KiB (`end`,
  `fall_back`, `switch`, `retitle`, `repaint_chrome`, `paint_labels`, `Font::from_bytes`, then the ttf parser).
- **How it was confirmed.** `login_windows_open_with_lock` failed at 64 KiB and passed with a 256 KiB stack (a local
  experiment, not committed).
- **The fix.** The fix follows the `Cargo.toml` precedent (argon2, ttf-parser, neo-text): neo-init builds at
  `opt-level = 1` in dev, which cuts the loop to about 19 KiB (`apps::turns` drops to 1.1 KiB). The kernel's stack size
  is unchanged. The release (product) build is not affected.
- **Its own commit.** The change is in a commit of its own, because it changes how every neo-init scenario is built.

## 8. Prior art (survey, read 2026-12-06)

The licenses, dates and SHAs were read from each repo's LICENSE file and commits page, not from summaries. Where a
canonical host was unreachable, the row says so.

| Project | License | Last commit | Status | What we take |
|---|---|---|---|---|
| Redox **orbital** (Rust, CPU blit) | MIT | 2026-11-30, `5dd55e2` (GitHub mirror; `gitlab.redox-os.org` unreachable from here) | Active | Design: the window order kept in focus order, damage before and after a change. No occlusion culling, no blur |
| **Smithay** (`OutputDamageTracker`, `Space`) | MIT | 2026-12-01, `57e6972` | Active | Design: damage the last-known geometry of moved, removed and hidden elements; an effect under blur is redrawn when anything beneath it changes |
| **wlroots** scene graph | MIT | 2026-12-03, `efb9f03` (GitLab feed; the GitHub repo is archived) | Active | Design: visible region = own region minus opaque regions above; opacity < 1 is never opaque; frame callbacks paced by visibility |
| **SerenityOS** WindowServer | BSD-2-Clause | 2026-12-05, `358eb93` | Active | Design: the implicit grab until all buttons are up; opaque and transparent rects kept apart; the reason transparent areas spread damage |
| **Haiku** app_server | MIT | 2026-12-05, `c899898` (GitHub mirror) | Active | Design: the focusing click is consumed by default (`B_WILL_ACCEPT_FIRST_CLICK` opts in); moves blit the still-valid pixels |
| **niri** | GPL-3.0 | 2026-12-05, `cdd93aa` | Active | Principle only: "xray" blur sampled from the wallpaper, computed once |
| **cosmic-comp** | GPL-3.0 | 2026-12-04, `c911861` | Active | Nothing |

**No code is vendored.** Each design is small enough to write in our shape: a fixed six-entry stack, rect tests,
the existing `compose_layers_xrgb8888`. The two GPL projects were read for principle only. Nothing here goes
upstream, so the AI-contribution policies don't apply.

## 9. Order of work

1. `neo_atrium::windows` and its KATs (§2.1, §7 items 1-4, 6-8). Built host-only on `claude/a1b-windows`.
2. The full-screen frost and the per-window layers behind `atrium-windows`, with the compose KAT (§2.2, §3.3, §7 item 5).
3. Rebase onto I1a and I1b once they land (§5, item 5). Then the WM: frames per client, the cascade, `shown` by state, raise and focus, the pointer `Ctx` per press, grabs by
   `(client, gen)`, the chip toggle (§2.3-2.6).
4. The scenarios, then the kill-switch check over every desktop scenario.
   **The wiring review checks one carried item** (Janus, relay 643): every caller of `Windows::plan` passes the real
   screen rect (`geo.screen`), not the work area, so the base is composed past the work area and nothing past the screen.
5. The A3p long-message comment fix (`4e672f894`) rides on this branch, since it edits the same file.

**Size:** a moderate-to-high scene change, with an expected two to three scenario cycles for the compose and drag
legs (the rung table's estimate). One `full-alone` gate per bounce. It is off the critical path (the
one-window-first decision), so it can go when the landing order allows.

## 10. Decisions (PM, 2026-12-06)

1. **The title-band move is in A1b (§3.5).** It is pulled forward from A1c. Resize by edges and corners, and the snap,
   stay in A1c.
2. **The focused app's Spine chip toggles minimise (§2.4),** the taskbar convention. A1b has no minimise button in the
   title band.
3. **The frost's edge pixels may change (§3.3).** Every frame capture changes once when image A turns on
   `atrium-windows`. Two conditions:
   - with the feature off, every capture stays byte-identical;
   - the PR lists each rebaselined hash, with the reason for it.

   *Later (2026-12-06):* the frost turned out byte-identical (§3.3, corrected), so it causes no rebaseline. The two
   conditions still hold for any capture A1b does change.
