<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK addendum: I4b, the Lens bloom on a spring (OT-127)

**Seat M, 2026-12-13.** Design note only; nothing is built yet. It builds on I4a's stepper
(`docs/THINK-2026-12-13-interface-i4a-springs.md`, branch `claude/ot127-i4a-spring`, in review as relay 919).

## 1. What changes for J.c.

Today the Lens blooms when Arthur answers `list /`: a 12-frame iris grows from the Lens's halo. If Esc is pressed
during the bloom (Esc closes the Lens), nothing happens until all 12 frames have played; then a 10-frame close plays
from the fully open Lens. That costs about 0.4 s, during which the room ignores the person.

With I4b, Esc mid-bloom turns the iris back from where it is, at the speed it has. The Lens never finishes opening
just to close. The bloom has a little overshoot (`BLOOM`, bounce 0.15), so it reads as arriving, not as a wipe.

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
| `show_lens(false)` (Esc, the Lens's session ending, the Lens dying) | F ← a fresh Lens-off composition, T ← the screen now (Lens on); spring at rest at 256, retargeted to 0 | F kept, T kept; **retarget 0** from the current scale and velocity |
| The same request as the logical state (Esc twice; a second bloom while already shown) | No-op, as main's `set_lens` | No-op: the target is unchanged, nothing is recaptured |

So "bloom, Esc, bloom again before rest" is three retargets (256, 0, 256) from wherever the iris is. Only the third
recomposes T, because the new Lens session's pixels are new. A failed present during a bloom is handled as main's
`show_lens` handles it: the Lens is set hidden and the spring is cut (§3.3) to rest at 0.

### 3.3 Cuts: what else may change the pixels under a moving spring

F and T are valid only while nothing else changes the Lens's rects or the geometry they were captured in. Each path
below that can do so first **cuts** the spring, then makes its own change. A cut is:
1. `jump` to the current logical target (256 if the Lens is logically shown, else 0);
2. present the ordinary state of the Lens's rects from a fresh composition;
3. log `DESKTOP spring cut reason=R`;
4. set `lens_spring` to `None`.

After a cut no spring frame can be drawn, because there is no spring.

| Path | Where it starts (main) | `R` | Cut, then |
|---|---|---|---|
| Lock engaging (Super+L, the idle lock) | `lock::lock_input` | `lock` | the lock's input swap and its paint (§3.5) |
| A SAK escape to the Spine (Super+Escape, Super+Space, Super+Tab) | `pointer::take_sak` → `Action` | `sak` | the view switch |
| View change: Home ↔ window view, hold or resume, the Lens view | `Scene::view_transition` (from `home::hold`, `home::resume`, the Lens view), `show_home`, `show_window` | `view` | the view's own transition (DM-1, as today) |
| Geometry: a resize, a refit, a window moved, a docked Lens's slide | `refit_pending_for_dock`, the pointer's move and resize paths, `show_lens`'s bloom origin | `layout` | the new layout's paint |
| Mode: the focus light, Reduce Transparency, the motion profile | `set_focused`, the settings apply path | `mode` | the mode's repaint |
| A client present whose damage intersects the spring's `bounds` | `commit_present`/`present` for a client | `client` | that present |
| Any other base repaint intersecting `bounds` (a Workfield sync, a chip repaint) | `repaint_chrome` | `repaint` | that repaint |

Two rules hold this in place rather than a list that can drift:
- **A structural backstop.** `repaint_chrome` and the client present paths begin with `cut_if_intersects(rect, R)`.
  It cuts when the rect intersects a moving spring's `bounds` and the caller isn't the spring itself. A path missing
  from the table is then still cut before it paints.
- **Not a cut:**
  - Arthur's client presents never intersect the Lens's rects (main's `repaint_lens` comment: "these regions never
    cover" the client);
  - I3b's light never paints inside glass, and the Lens frame is glass;
  - so both run beside a moving spring. Their damage is unioned into the frame's presents.

### 3.4 Park and loops: never park past a moving spring's frame

On main there is no park "reason". Each loop computes one deadline as the minimum of its bounds and passes it to
`Scene::park`:
- `busy_deadline`, the apps tick and the latch (main `desktop_session.rs:2955-2985`);
- `lock::park_deadline_ns` inside `park` (`:488-490`);
- I3b-0 adds `presence_deadline()` at the same site (`claude/ot127-i3b0-presence-wm:2988`).

The spring does the same, and nothing more:
- `lens_spring_deadline()` is `next_ns` while a spring moves, and `u64::MAX` at rest. Every loop that parks with the
  scene reachable folds it in with `.min()`. Those are the loops that already call `lock::service`: the session
  loop, the window view's tick, Home's loop and the Lens view's loop (`lock.rs:305-311`).
- So **a park never sleeps past a moving spring's next frame**, and once every spring and the light rest, the
  deadline is what it would be without them.
- The tick after the park draws that frame. The oversleep witness measures each park against the spring's own
  `next_ns`, as I3b-0's `presence_parked` does against the light's.
- **Waits that can't reach the scene** (the `HANDOFF` closures, `lock::guard_input`'s callers) cut the spring
  (`R = handoff`) before they start, so no spring is ever left moving with no loop to step it.
- **If Seat J's park rule lands first,** the spring's deadline becomes one input to it, the same shape as the light's.
  The rule's pinned list gains that row, reviewed as `GrantsRequested` was.
- **The invariant, asserted in debug builds and by the scenario:** after any park returns, a moving spring's
  `next_ns` is at most one frame period in the future, or it is already due.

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
- `Profile::Reduced`: the 6-frame dissolve, through today's blocking `play`, unchanged. Esc pressed during it waits
  at most 5 frames (about 83 ms), as today.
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
- **Scenario `desktop_spring_lens_boot`** (feature on, profile Full): `desktop_motion_boot`'s session with one
  change. The `list /` answer blooms the Lens, and the WM holds the spring at a fixed frame (frame 4, a test-only
  hold point as DM-1's `hold_point`, logging `DESKTOP spring hold kind=bloom frame=4 scale=S`). The harness captures
  that frame, then sends Esc. Asserted:
  - the mid capture's digest equals an oracle extension (`scene_oracle.py spring-fixture`). It computes frame 4 from
    the spring's own integer steps, which `spring_oracle.py` already reproduces;
  - the WM logs `DESKTOP spring kind=unbloom from_scale=S` with `S` below 256: the close started from mid-bloom,
    not from open. It never logs a completed bloom for that Lens;
  - the close comes to rest at 0 with `end_mismatch=0` against the fresh Lens-off composition, and the end capture
    equals `desktop_lens_boot`'s Lens-off view;
  - **presents = logged spring frames × the Lens's rects, asserted** (not only reported);
  - every spring frame was presented and paced (no frame before its deadline; the oversleep witness, CP-14), and
    damage stayed within the Lens's rects;
  - **bounded completion: each spring motion rested within 60 frames** (1 s). A spring that rests later, or only
    by I4a's 600-frame guard, or never logs its rest before the session ends, fails the scenario. Frames, not wall
    time, are the bound: under TCG the WM goes unscheduled for about 0.5 s at a time (relay 889). The wall time to
    rest is reported. The number comes from `BLOOM`'s integer steps (the oracle's arithmetic):
    - a bloom from closed to open rests in 38 frames;
    - a close started after 1 to 39 frames of bloom rests in at most 39.

    60 is about 1.5 times the worst case and a tenth of the guard. If J.c. retunes `BLOOM`, the bound is recomputed
    with it and stated again.
- **`desktop_spring_rm_boot`** (§4).
- **Tier:** userland plus scenario rows in `tools/xtask/src/main.rs`, so `gate-plan` decides (likely full-alone
  because of xtask, as I3b's).

## 6a. The SAK leg: what the scenario asserts

The design is §3.5. The scenario leg holds the bloom at spring frame 4 as before, then the harness sends Super+L
instead of Esc, and asserts:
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
