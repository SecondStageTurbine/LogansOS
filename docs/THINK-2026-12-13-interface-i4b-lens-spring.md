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
    motion: spring::Motion,   // the iris scale, 0 (closed) to 256 (open), in 1/256 units
    rects, anchor, bounds,    // the Lens's two regions and its halo, as today
}>
```

- **Start (`show_lens(true)`, profile Full, feature on):**
  - F and T are captured exactly as `play` does today: the screen into `motion_from`, the composed Lens-on change
    into `motion_to`;
  - the spring starts at rest at 0 and is retargeted to 256;
  - no frame is drawn here; the call returns at once to the event loop.
- **Each WM frame while it moves:**
  - the park deadline includes the spring's next frame (the same input as the light's: one `Animating` reason, not
    two);
  - one `Motion::step()`;
  - the scale is `a = clamp(value, 0, 256)`. It drives both the iris (`motion::iris`'s formula, with `a` in place of
    `a(k)`) and the blend (`motion::frame`'s per-pixel rule with weight `a`);
  - the frame is drawn over the Lens's rects and presented. Overshoot above 256 clamps: the iris already covers the
    bounds, and the blend is T.
- **Esc during the bloom (`show_lens(false)` while `lens_spring` is moving):** the chrome's Lens state flips as
  today, and the spring is retargeted to 0. F and T are kept: the iris shrinks back over the same pair, so nothing
  is recomposed mid-flight.
- **Rest:**
  - At 256, the WM presents its ordinary Lens-on present, as `transition`'s finals do today. The end frame is
    therefore the change's own present by construction, and `end_mismatch` is measured as today (`out` against `T`).
  - At 0, it presents the ordinary Lens-off present, and `end_mismatch` is measured against a fresh Lens-off
    composition, not against F. F was the screen before the bloom, and the Lens-off present must not trust it.
- **Anything else touching the Lens's rects mid-flight** (a repaint of those regions for another reason, the view
  switching to Home, a session end) first `jump`s the spring to its target and presents that state, then proceeds.
  The F/T pair is only valid while nothing else changes under it. This is logged (`DESKTOP spring cut reason=…`) so a
  scenario can tell a cut from an interruption.
- **Not in I4b:** Arthur's window sliding to make room for the bloom (`bloom_origin`) stays instant, as today. Springs
  for the other kinds (open, close, view, focus) follow once the Lens has been seen.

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
  - every spring frame was presented and paced (no frame before its deadline; the oversleep witness, CP-14), and
    damage stayed within the Lens's rects;
  - **each spring motion rested within 60 frames** (1 s). A spring that rests later, or only by I4a's 600-frame
    guard, fails the scenario. The number comes from `BLOOM`'s integer steps (the oracle's arithmetic):
    - a bloom from closed to open rests in 38 frames;
    - a close started after 1 to 39 frames of bloom rests in at most 39.

    60 is about 1.5 times the worst case and a tenth of the guard. If J.c. retunes `BLOOM`, the bound is recomputed
    with it and stated again.
- **`desktop_spring_rm_boot`** (§4).
- **Tier:** userland plus scenario rows in `tools/xtask/src/main.rs`, so `gate-plan` decides (likely full-alone
  because of xtask, as I3b's).

## 6a. The secure-attention key and the sign-in prompt during a bloom

Neither may be delayed or drawn over by a bloom.
- **The SAK is not delayed.** Today a bloom does delay it: `play` doesn't return to the loop that reads the SAK latch
  (`WAIT_KIND_SAK`, `pointer::take_sak`) until the 12 frames end, about 0.2 s. With I4b the bloom is state in the
  event loop, so the latch is read on the next loop iteration, as with no bloom at all. The spring adds one reason to
  wake (its next frame) and never a reason to wait.
- **Nothing is drawn over the lock or the sign-in prompt.** The moment the WM takes the SAK, shows the lock, or shows
  a sign-in prompt:
  - it first `jump`s any moving spring to its target, logging `DESKTOP spring cut reason=lock` (or `reason=sak`);
  - no spring frame is presented while the lock or sign-in is up, because the spring is at rest and no new motion
    starts while they are shown (`show_lens` under the lock changes the chrome only, as today);
  - the cut's state is presented underneath first, so the lock is drawn over a settled scene and nothing from the
    bloom shows through or after it.
- **The test:** a second leg of `desktop_spring_lens_boot`. The bloom is held at frame 4 as before, then the harness
  sends the SAK instead of Esc. It asserts:
  - the WM logs the cut, then the lock in the same loop iteration (no spring frame between them);
  - no `DESKTOP spring` frame line appears while the lock is up;
  - the lock's capture equals `login_lock_*`'s lock view (the lock scenarios' oracle).

  **Open, to settle at build time:** `desktop_lens_boot`'s image may not build the lock (the lock scenarios run on
  the login image). If it doesn't, this leg runs on the lock image with the Lens and the feature on, as its own
  scenario. Its assertions stay the same.

## 7. Pitfalls and seams

- **CP-14 (lost wakeup):** the spring's frames depend on the park deadline, exactly as the light's. The same witness
  applies: the WM measures each park's oversleep against the spring's own next frame. It shares the light's
  `Animating` input, so the two can't disagree about whether the WM must wake.
- **Two animations at once:** the light and the bloom both damage the same frame. Their rects are unioned into one
  present per frame, and the light never paints inside glass (the Lens's frame is glass), so their pixels don't
  overlap.
- **No kernel, no SMP:** WM-only, single-threaded.
- **Seat J's park rule:** `Animating` replaces I3b-0's light-only reason, with its row in the pinned list reviewed, as
  `GrantsRequested` was.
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
