<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK addendum: I4b, the Lens bloom on a spring (OT-127)

**Seat M, 2026-12-13.** Design note only; nothing is built yet. It builds on I4a's stepper
(`docs/THINK-2026-12-13-interface-i4a-springs.md`, branch `claude/ot127-i4a-spring`, in review as relay 919).

## 1. What changes for J.c.

**Corrected at build time (r4).** The cleared text said Esc closes the Lens. It doesn't. On main, `show_lens(false)`
is called on only three paths: a failed bloom, the Lens's session ending (`lens::end`), and the Lens dying
(`lens::watch`). Esc in the window view makes Arthur yield to Home, and no user gesture closes the Lens. So:

- **The Lens closing mid-bloom** (its session ends, or it dies) turns the iris back from where it is, at the speed it
  has. The Lens never finishes opening just to close. `desktop_spring_lens_boot` kills the Lens at the held frame:
  the close starts at weight 89, carries its speed to 114, then closes.
- **Esc mid-bloom** is a `view` cut (§3.3). Today the yield waits out up to 12 bloom frames. With I4b it is served
  on the next loop pass: the spring jumps to the Lens's state, and the view changes. `desktop_spring_esc_boot` holds
  the bloom, presses Esc and checks the cut comes before the switch.
- **A gesture to close the Lens** would be a new UI feature, J.c.'s call. It isn't in I4b.
- **The overshoot doesn't show.** `BLOOM`'s bounce of 0.15 carries the scale past open, but the weight is clamped at
  256, where the iris already covers the Lens. The bounce only shapes the timing: the bloom reaches open at frame 22.
  A visible overshoot needs the Lens's own geometry to scale, a later rung.

The frame strips are in `docs/design/interface-2026-12-13/i4b-*.png` on the build branch.

## 2. What we learnt from today's code

- **Transitions block the WM.** `Scene::animate` → `play` (`userland/neo-init/src/desktop_session.rs`, `mod motion`)
  draws frames 1 to N in a loop, yielding until each frame's deadline, and only then returns to the event loop. No
  input is read, no client is served, and no other animation (I3b's light) steps until it ends. Interruption is
  therefore not a parameter of the curve: it needs the bloom to leave that loop.
- **DM-1 is normative.** Its frame counts, weight `a(k)`, blend and iris are specified (spec v1.7 "Motion") and checked
  by an independent oracle (`scripts/desktop/scene_oracle.py motion-fixture`). `desktop_motion_boot` and
  `desktop_motion_rm_boot` assert the plan's frame count, every frame presented and paced, damage bounded to the
  change's rects, `end_mismatch=0`, and a mid-frame digest against the oracle.
- **The bloom's two buffers already exist.** `play` copies the screen into `motion_from` (F) and composes the change
  into `motion_to` (T) before frame 1. Every frame is a function of F, T and one number (the iris's scale `s`, also the
  blend weight).

## 3. Where the spring is driven from

**The WM's own frame loop, as I3b-0's light.** A bloom becomes state, not a loop:

```
Scene::lens_spring: Option<LensSpring {
    motion: spring::Motion,   // the Lens's openness: 0 closed, 256 open (1/256 units, I4a's SUB)
    rects, anchor, bounds,    // the Lens's two regions and its halo, as today
    next_ns: u64,             // the next frame's instant
}>
// motion_from (F) holds the Lens-off picture of `rects`, motion_to (T) the Lens-on picture,
// for the motion's whole life, whichever way it is going.
```

### 3.1 Frames

- Each pass of a loop that serves the scene calls `lens_spring_tick()` (§3.4) after `pointer_tick`, as I3b-0's
  `presence_tick` is called (`claude/ot127-i3b0-presence-wm`, `desktop_session.rs:2932`). It does nothing unless a
  spring is moving and `now ≥ next_ns`. Then it does exactly one `Motion::step()`, draws, presents, and sets `next_ns`
  to one frame later. A late pass delays the motion and never skips a step.
- **The guards come first.** Before it draws, the tick checks the lock and the SAK (§3.5). If either applies, it cuts
  instead of drawing.
- **Drawing:**
  - the scale is `a = clamp(value, 0, 256)`. It drives both the iris (`motion::iris`'s formula, with `a` in place of
    `a(k)`) and the blend (`motion::frame`'s per-pixel rule, weight `a`), from F and T, over the Lens's rects;
  - overshoot above 256 clamps: the iris already covers the bounds, and the blend is T.
- **Rest:**
  - at 256, the WM presents its ordinary Lens-on present, and `end_mismatch` is measured against a fresh Lens-on
    composition;
  - at 0, it presents the ordinary Lens-off present, and `end_mismatch` is measured against a fresh Lens-off
    composition;
  - F and T are never trusted for the end frame. Then `lens_spring` is `None`.

### 3.2 Requests, including overlapping ones

Every request is a retarget from the current scale, at the current velocity. Its rule is fixed by the Lens's
**logical** state (the chrome's `lens_shown`), which flips at once as today. The pixels follow the spring.

| Request | No spring (at rest) | Spring moving |
|---|---|---|
| `show_lens(true)` (a bloom) | F ← the screen now (Lens off), T ← a fresh Lens-on composition; spring at rest at 0, retargeted to 256 | T ← a fresh Lens-on composition (a new Lens session has new content); F kept; **retarget 256** from the current scale and velocity |
| `show_lens(false)` (the Lens's session ending, the Lens dying; r4: not Esc, §1) | F ← a fresh Lens-off composition, T ← the screen now (Lens on); spring at rest at 256, retargeted to 0 | F kept, T kept; **retarget 0** from the current scale and velocity |
| The same request as the logical state (the Lens ending twice; a second bloom while already shown) | No-op, as main's `set_lens` | No-op: the target is unchanged, nothing is recaptured |

So "bloom, the Lens ends, bloom again before rest" is three retargets (256, 0, 256) from wherever the iris is. Only the third
recomposes T, because the new Lens session's pixels are new. A failed present during a bloom is handled as main's
`show_lens` handles it: the Lens is set hidden and the spring is cut (§3.3) to rest at 0.

### 3.3 What the screen shows mid-flight, and what cuts the spring

Line numbers in §3.3 and §3.4 are main at `b51c04631`, from searches of `userland/neo-init/src` (the commands are
given, so a reviewer can re-run them).

**Every pixel on the screen goes through three places.** In the desktop-session WM the only `sys_fb_present` is in
`commit_present_rects` (`:1323`). Its callers are (search `commit_present_rects(\|commit_present(`):
- `Scene::present` → `compose` (every ordinary present: client, sprite, Workfield, busy emblem, chips, Home's field,
  the views);
- the pointer's frame (`:722`), which also composes each rect with `compose`;
- DM-1's `play` (`:8203`). It never runs while a spring moves: a transition is a `view` cut (below).

The spring's own frames use `commit_present_rects` directly.

**So `compose` shows the spring.** While a spring moves, `compose` takes the Lens's rects from the spring's current
frame (F and T at weight `a`, with the iris), not from the Lens's logical state. A present that overlaps a moving
bloom therefore needs no cut. That covers the sprite over the Lens, a drag outline, a client present, the Workfield's
present and the light: each shows the bloom as it is at that frame. (Without this, a sprite moving over a blooming
Lens would flash the fully open Lens under it.)

**What does need a cut: a write to a plane `compose` reads under the spring.** `compose` reads:
- the base plane and the glow plane (both WM-painted);
- the clients' buffers (never under the Lens's rects, main's `repaint_lens` comment);
- the Lens's copy (changed only by `show_lens`, §3.2);
- the lock's plane (§3.5).

A write to the base or glow plane inside the spring's `bounds` invalidates F or T. Every such write on main
(search `base\.slice_mut\|scene\.base\b\|glow\.slice_mut\|mem::replace(&mut scene.base`):

| Site | Function | Plane | What it is | In I4b |
|---|---|---|---|---|
| `:990` | `repaint_reframed` | base | a window reframed | through the guard: `layout` cut if it meets `bounds` |
| `:1086, :1112, :1121, :1138` | `repaint_chrome` | base | any chrome repaint (focus, chips, Spine, Workfield on Home) | through the guard: `repaint` cut |
| `:1092, :1143` | `repaint_chrome` | glow | the focus light | through the guard: `mode` cut |
| `:909` | `apply_configure` | glow | a client's new size | through the guard: `layout` cut |
| `:945` | `reset_client_size` | glow | a client's size reset | through the guard: `layout` cut |
| `:12578` | `win_light` | glow | the focused window's light | through the guard: `mode` cut |
| `:8548, :8554` | `show_window` | base | the view switch to the window view | a `view` cut, before it |
| `:11185` | `repaint_lens` | base | the Lens's own regions | the spring's own start (§3.2); never a cut |
| `:11317` | `workfield::sync`, window view | base | **the reviewer's case:** a Workfield member removed mid-spring paints the base and presents directly, bypassing `repaint_chrome` | through the guard: `repaint` cut, then its paint and present |
| `lock.rs:677, :711` | `lock::show` | base (swapped) | the lock screen | §3.5: the lock cuts first |

**The guard, as built (r5).** The design first called for owning accessors (`Scene::base_mut`, `Scene::glow_mut`);
the build uses a call instead:
- `spring_guard!(scene, rect, R)` runs before each base or glow write and each lock swap. It cuts a moving spring
  whose `bounds` meet `rect` (reason `R`), and compiles to nothing without the feature. `repaint_lens`'s spring path
  is the one exempt writer (`// spring: own`).
- An xtask source-scan test (`every_plane_write_is_guarded_for_the_spring`) reads `desktop_session*.rs` and fails
  when a `base.slice_mut()`, `glow.slice_mut()` or `mem::replace` of `base` has no guard before it in its function.
- **What the scan does and does not prove (relay 981 item 3).** It proves source order: in each function, some guard
  precedes every write it can see. It does not prove that the guard's rect covers a later write in the same
  function: one guard admits every write after it (so the second lock guard, `lock.rs` after the screen-wide one, is
  redundant and its removal passes). It also can't see a write that doesn't use one of those four spellings.
  Whether each guard's rect covers the writes after it is left to review.

**A cut** is:
1. `jump` to the logical target;
2. drop the spring (`lens_spring = None`);
3. present the Lens's rects from a fresh composition, which is now the logical state;
4. log `DESKTOP spring cut reason=R`;
5. return to the caller, which makes its own write and present.

No spring frame can follow a cut, because there is no spring.

| `R` | Paths |
|---|---|
| `lock`, `sak` | §3.5 |
| `view` | `view_transition` (Home ↔ window, hold, resume, the Lens view), `show_home`, `show_window`, the installer and power views |
| `layout` | `repaint_reframed`, `apply_configure`, `reset_client_size`, `refit_pending_for_dock`, the pointer's move and resize, the bloom origin |
| `mode` | the focus light (`set_focused`, `win_light`), Reduce Transparency, the motion profile |
| `repaint` | `repaint_chrome` (the chips, the Spine, the Workfield on Home), `workfield::sync` in the window view |
| `panel` | the permission picker and the confirm panel (`permission::ask`, `:1182`, presents over the whole screen) |
| `panel` | *What Arthur holds* (`grants_view::open`, on the combined interface branch: drawn over the whole screen, keeps the scene while up) |
| `handoff` | §3.4's waits that can't reach the scene |

### 3.4 Park and loops: every wait that serves the scene steps the spring

**Which tree.** On main there is no presence code. The claim "the spring's deadline joins the light's" holds on
I3b-0's branch (`claude/ot127-i3b0-presence-wm:2988`, `presence_deadline()`), which I4b will stack on or follow.
Against main alone the claim is about the spring's deadline only.

**The spring steps in three places, chosen so that every serving wait passes through one:**
1. **`Scene::park`** (`:470`). At entry it calls `lens_spring_tick()`. Inside, it folds `lens_spring_deadline()`
   into `deadline_ns` with `.min()`, beside `lock::park_deadline_ns` (`:488-490`). The deadline is `next_ns` while a
   spring moves and `u64::MAX` at rest. So every parking wait both steps a due frame and never sleeps past the next
   one. This lives in `park` itself, not in its callers, so a new parking loop is covered without change.
2. **`Scene::pointer_tick`** (`:543`), right after its `lock::service` (`:551`). Every spinning wait under
   `desktop-pointer` calls it, or `serve_wait`.
3. **`serve_wait`** (`:7344`), right after its `lock::service`. It is the service step of `poll_control`'s spin
   (`:7362`, the reviewer's case: a client's control reply pending), the served link (`:1665`), `reap_served`
   (`:2424`) and Arthur's exit wait (`:2486`).

`desktop-lens-spring` requires `desktop-pointer` and `desktop-park`, so these are present in every image that can
run a spring.

**Every wait that serves the scene on main, classified.** Search `lock::service(\|\.park(\|sys_wait_any(\|
guard_input()\|serve_wait(\|wait_until(`:

| Site | Function | Steps the spring through |
|---|---|---|
| `:551` | `Scene::pointer_tick` | itself (2) |
| `:2341` | `settle_arthur_a` | `pointer_tick` |
| `:2801, :2859` | `arthur_session_turns` (session loop) | `pointer_tick`, then `park` (`:2974`) |
| `:3308` | `arthur_session_turns`, the lend's `between` | `pointer_tick` |
| `:4559` | `apps::serve_input` | `pointer_tick` |
| `:7346` | `serve_wait` | itself (3); serves `:1665`, `:2424`, `:2486`, `:7374` |
| `:7122` | `recv_proof` | `park` |
| `:8574, :8611` | `home::read_intent` (Home) | `park` |
| `:11081, :11092` | the Lens view | `park` |
| `permission.rs:535` | `recv_part` | `pointer_tick` |
| `permission.rs:1097` | the picker's loop | not stepped: the picker is a `panel` cut before it is drawn (`:1182`) |
| `grants_view.rs` | the view's loop (`open`) | not stepped: the view is a `panel` cut on entry, before it takes the room from the base plane |
| `installer_view.rs:141`, `power_view.rs:113` | their `next_input` | `park`. Entering either view is a `view` cut, so no spring is moving there |
| `login.rs:525`, `setup.rs:613` | sign-in's and setup's `idle` | `park`. No session yet, so no spring (`debug_assert`) |
| `:7331` | `recv_control` (spins on `guard_input`, can't reach the scene) | not stepped: its callers cut (`handoff`) before entering it |
| `:8186, :8210` | DM-1's `play` (`wait_until`) | not stepped: every transition is a `view` cut first |
| `:502` | `Scene::park`'s own `sys_wait_any` | itself (1) |

**Kept true by a test, not by this table.** The same neo-init source-scan test lists the functions allowed to call
`lock::service`, `.park(`, `sys_wait_any`, `guard_input` and `wait_until`, each with its row above. A new caller fails
the test until it is classified here and given a step or a cut.

**The invariant, asserted in debug builds and by the scenario:** after any park returns, a moving spring's frame is
due, or at most one period away. Every serving wait steps a due frame within one pass. With the I3b-0 branch
underneath, the same holds with the light's deadline in the same `min`.

### 3.5 The lock and the SAK close every window

The reviewer's sequence: a bloom is moving; the pass runs `lock::service` (not locked); then `pointer_tick` takes
Super+L. On main, `note_sak` only latches the request, and the lock engages at the *next* pass's `service`. A spring
tick later in the same pass could therefore present a frame after the key arrived. Closed as follows:
- `lens_spring_tick` draws only if `!lock::locked() && !lock::requested()`. `lock::requested()` is new: it is true
  once `note_sak` has latched Super+L, or the idle lock is due (`due()`).
- If either is true, the tick **cuts** (`R = lock`) and draws nothing. So between the key reaching the WM and the
  lock screen, the only thing drawn in the Lens's rects is the cut's ordinary state.
- `lock_input` also cuts first (the table), for the loops that engage it without a tick in between.
- While locked nothing starts. `show_lens` under the lock changes the logical state only, as main's composition
  already suppresses everything but the lock (`:1169-1174`). The spring that would follow is started at rest at its
  target, with no frames.
- **Sign-in comes before any session**, so no Lens and no spring can exist while it is shown. `debug_assert!`
  (`lens_spring.is_none()`) when the sign-in prompt is painted documents it.

### 3.6 Not in I4b

Arthur's window sliding to make room for the bloom (`bloom_origin`) stays instant, as today: it is a `layout` cut if
a spring is moving. Springs for the other kinds (open, close, view, focus) follow once the Lens has been seen.

## 4. The off mode is today's frames, bit for bit

- **Switch:** neo-init feature `desktop-lens-spring` (needs `desktop-motion` and neo-atrium's `spring`). Off, the new
  state, the new code and the new log lines don't exist (`cfg`), and `show_lens` calls `repaint_lens` → `transition`
  → `animate` → `play` exactly as on main.
- **The proof that off is today:**
  - `desktop_motion_boot` and `desktop_motion_rm_boot` are built without the feature and are unchanged. Their
    assertions are the DM-1 contract: plan frame counts for `bloom` and `unbloom`, every frame presented and paced,
    `end_mismatch=0`, and the mid-frame digest against `scene_oracle.py`.
  - The PR touches neither scenario's steps, expectations or oracle. A diff of those rows is part of the review.
- **Feature on, Reduce Motion is still today's** (§5). The same `desktop_motion_rm_boot` session is built a second
  time with the feature on, as `desktop_spring_rm_boot`. It reuses that scenario's steps, oracle digest and frame
  expectations unchanged. If its bloom lines differ from the off build's in any field, it fails. This proves the
  feature changes nothing under Reduce Motion.
- **A host KAT for the drawing:** for every `k` of DM-1's 12-frame Grow plan, the spring path's iris and frame
  functions, given `a = a(k)`, produce DM-1's iris and frame byte for byte (a synthetic F/T pair). This holds because
  the spring path reuses DM-1's iris and blend rules with only the weight changed. The KAT proves it, so a later edit
  that forks them fails.

## 5. Reduce Motion

**No spring.** DM-1's Reduce Motion is normative: "every kind is a 6-frame Dissolve; no spatial movement, only a short
cross-fade". A spring's iris is spatial movement, and its overshoot is exactly what Reduce Motion exists to remove.
So:
- `Profile::Reduced`: the 6-frame dissolve, through today's blocking `play`, unchanged. A key pressed during it
  (Esc's yield, for one) waits at most 5 frames (about 83 ms), as today.
- `Profile::Off`: one frame, as today.
- **Feature on, profile Full, a later switch to Reduce Motion while a bloom moves** (when the setting becomes live,
  not today: the profile is read once at boot): the spring `jump`s to its target, and the next change uses the
  dissolve.

## 6. Tests and gate (I4b)

- **Host (neo-atrium):**
  - the DM-1 equivalence KAT above;
  - the spring path's frame for an interrupted bloom: every pixel is F, T, or their blend at the frame's weight,
    never anything else;
  - at rest at 256 the drawn rects equal T, and at rest at 0 they equal F.
- **The scenarios, as built (r4, the premise of §1 corrected).** All three run `desktop_full_boot`'s session (the
  pointer, the Lens, resize and motion) with `desktop-park` and the feature. `desktop_motion_boot` has no pointer,
  and without the pointer the session loop blocks in `recv_incoming`, where no spring can step.
  - **`desktop_spring_lens_boot`:** the `list /` answer blooms the Lens. At spring frame 4 the WM holds it (test-only,
    frozen: the loop keeps serving) and logs `DESKTOP spring hold kind=bloom frame=4 weight=W`. The harness captures
    that frame, then moves the pointer. The move releases the hold and, with `desktop-spring-kill-test`, kills the
    Lens. `lens::watch` hides it, so the spring retargets to 0 from where it is. Then `q` ends Arthur, and the end
    capture is Home. Asserted:
    - the bloom starts from 0, its first four frames carry the oracle's weights (6, 21, 41, 65), and it holds at
      the oracle's frame and weight;
    - the mid capture's digest over the Lens's two rects equals `scene_oracle.py spring-fixture`'s;
    - the Lens is killed after the hold, and the close retargets with `0 < at < 256`. No completed bloom is ever
      logged;
    - the close's line: `from` equals the retarget's weight; at most 60 frames; presents = frames × rects; one
      frame line per frame; paced (`early=0`, `elapsed ≥ paced`); `overslept_ms` at most two 60 Hz periods (the
      WM's clock ticks every 10 ms, so one period can't be told from one tick); `end_mismatch=0` against the
      fresh Lens-off composition;
    - DM-1's other kinds (open, view, focus) still to their plans.
  - **`desktop_spring_esc_boot`:** the same bloom and hold, then Esc. Arthur yields; `show_home`'s guard cuts the
    spring (`reason=view`) before `DESKTOP view switch=home`; no spring frame is drawn after the hold; the bloom
    never completes. The hold is frozen, so Esc arrives while the spring is mid-flight. Today the yield would wait
    out the bloom's remaining frames inside `play`.
  - **Bounded completion: each spring motion rested within 60 frames** (1 s). A spring that rests later, or only
    by I4a's 600-frame guard, or never logs its rest before the session ends, fails the scenario. Frames, not wall
    time, are the bound: under TCG the WM goes unscheduled for about 0.5 s at a time (relay 889). The number comes
    from `BLOOM`'s integer steps: a bloom from closed rests in 38 frames, and a close started after 1 to 39 frames of
    bloom rests in at most 39. 60 is about 1.5 times the worst case and a tenth of the guard. If J.c. retunes
    `BLOOM`, the bound is recomputed with it.
- **`desktop_spring_rm_boot`** (§4).
- **Tier:** userland plus scenario rows in `tools/xtask/src/main.rs`, so `gate-plan` decides (likely full-alone
  because of xtask, as I3b's).

## 6a. The SAK leg: what the scenario asserts

The design is §3.5. The scenario leg holds the bloom at spring frame 4 as before, then the harness sends Super+L, and
asserts:
- **cut before any frame:** after the hold line, the next `DESKTOP spring` line is `DESKTOP spring cut reason=lock`.
  No `DESKTOP spring frame` line appears between the hold line and `LOCK locked`, nor while locked. Test builds log
  one `DESKTOP spring frame n= scale=` line per spring frame, which is what makes this checkable;
- **not delayed:** `LOCK locked` follows the cut within the same loop pass or the next (no spring frame period
  between them). The lock's own timing checks (the lock scenarios') pass unchanged;
- **not drawn over:** the lock capture equals the lock scenarios' lock view, byte for byte, outside its own
  time-dependent text;
- **after unlock:** the Lens is at its logical state (shown, the cut's target) with no spring; `end_mismatch=0`.

**Open, to settle at build time:** `desktop_lens_boot`'s image may not build the lock (the lock scenarios run on the
login image). If it doesn't, this leg runs on the lock image with the Lens and the feature on, as its own scenario.
Its assertions stay the same.

## 6b. Prior art (checked 2026-12-13)

I4b adds no new math: the spring is I4a's, whose survey (I4a note §5) covers the parameterisation. What I4b adds is
**interrupting an open or close mid-flight by retargeting the spring from its current value and velocity**, and
drawing DM-1's iris at a continuous weight. The survey is for the first; the second is our own DM-1 with its weight
made a parameter, so it has no prior art to borrow.

Each last commit below is the default branch's tip, read with `git clone --depth 1` on 2026-12-13.

| Project | How it interrupts a spring | What we take | License | Last commit |
|---|---|---|---|---|
| Flutter, `AnimationController.animateWith(SpringSimulation)` (`packages/flutter/lib/src/animation/animation_controller.dart`, `.../physics/spring_simulation.dart`) | The caller builds the new `SpringSimulation` from the controller's current `value` and `velocity` | The rule (retarget from value and velocity, never restart from rest), as design; no code (Dart) | BSD-3-Clause | `13b903daf`, 2026-12-13; very active |
| AndroidX `dynamicanimation` (`SpringAnimation.java`, `SpringForce.java`) | `animateToFinalPosition` on a running spring moves its target at the next frame (`mPendingPosition`); the running velocity carries over | The same rule, as a cross-check; no code (Java) | Apache-2.0 | `e644fd530`, 2026-12-13; active (monorepo) |
| react-spring (`pmndrs/react-spring`) | A new target mid-flight keeps the current velocity | Nothing beyond the rule | MIT | `f04909a39`, 2026-12-01; active |
| Motion (`motiondivision/motion`, formerly Framer Motion) | Interrupting a spring hands its velocity to the next | Nothing beyond the rule | MIT | `e8b778f69`, 2026-12-11; active |
| niri (`YaLTeR/niri`, `src/animation/spring.rs`), a Rust Wayland compositor with spring window animations | Not read: GPL | Nothing; listed so no seat copies from it | GPL-3.0 | `87b894424`, 2026-12-12; active |
| SwiftUI `spring(duration:bounce:)` | Retargets by default ("additive" springs) | Nothing beyond I4a's parameterisation | Proprietary | Design only |

**What the survey changes.** All four readable projects agree on one rule: an interruption retargets the running
spring and keeps its value and velocity, so motion never restarts from rest and never jumps. `Bloom::request` does
exactly that (`neo-atrium/src/spring.rs`, `Motion::retarget`), and §3.2's request table is that rule applied to
open, close and a repeat request. No project offers a frame bound for an interrupted spring; ours (§3.2, at most 39
closing frames after any bloom frame) is our own and is proved by the host test over every interrupt frame.
**Nothing is vendored**, so no licence obligation arises; the only code-level source remains I4a's port of
Flutter's closed forms, credited in `spring.rs`.

## 7. Pitfalls and seams

- **CP-14 (lost wakeup):** the spring's frames depend on the park deadline, exactly as the light's (§3.4). The same
  witness applies: the WM measures each park's oversleep against the spring's own next frame.
- **Two animations at once:** the light and the bloom both damage the same frame. Their rects are unioned into one
  present per frame, and the light never paints inside glass (the Lens's frame is glass), so their pixels don't
  overlap.
- **No kernel, no SMP:** WM-only, single-threaded.
- **Seat J's park rule:** not on main. If it lands first, the spring's deadline becomes one input to it (§3.4).
- **J.c.:** `BLOOM`'s duration and bounce are provisional until he has seen the bloom move, and so is the interrupted
  close. The PR carries the mid capture and a short frame strip (open, interrupted, closed).

## 8. Open question for the PM

The spring's frames are presented from the event loop, so a frame can be late when the WM is busy (a client commit,
a blur). One step per frame is kept: a late frame delays the motion, it never jumps it. The question is which timing
bounds the scenario asserts:
- **DM-1's lower bound:** no frame before its own deadline (`early=0`, `elapsed ≥ (N−1)·P`). It still holds and
  costs nothing.
- **I3b-0's upper bound:** no park oversleeps the spring's next frame by more than a frame period.
- **The frame gap:** under TCG a gap bound fails for reasons outside the WM (relay 889). It is reported, not asserted.

I recommend asserting the first two and reporting the third, as I3b-0 does. The number of spring frames isn't fixed,
so the scenario can't assert DM-1's "presents = (N−1)·rects" as written. It asserts instead that the presents equal
the logged spring frames times the rects.
