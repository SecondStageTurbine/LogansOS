<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 460 — #133 OT-127 I0 narrow re-check

**Reviewer:** Jarvis
**Reviewed head:** `f441f67b43a3747a24cb21904120dfd8feed3cb9` (`claude/ot127-i0-workfield`)
**Fix range:** `e55d29de..f441f67b` (one commit)
**Result:** changes requested. Geometry tracking is fixed and its KAT detects removal of the refresh. Actual client-death cleanup remains incomplete; membership is keyed by WM slots/roles, and the cap has no active-owner protection.

All source line references below are at the reviewed head, read in a detached worktree. The RETURN branch is based on `origin/main`, as dispatched. Scope is relay 450's findings and the seven relay 460 items.

## 1. The Workfield follows its windows — PASS

The shared recomputation resolves members to their current visible frames (`userland/neo-atrium/src/scene.rs:511-535`), queues the old and new geometry regions plus the Lens title (`:539-548`), and the WM consumes that damage, repaints and presents it (`userland/neo-init/src/desktop_session.rs:8885-8905`). The four paths are:

- **Move:** `BaseScene::move_frame` delegates to `place_frame` (`userland/neo-atrium/src/scene.rs:556-558`); the layout assignment is `:588`, followed by refresh at `:609-611`. WM `move_window` calls it at `userland/neo-init/src/desktop_session.rs:691` and synchronizes damage at `:699-701`.
- **Resize acknowledgement:** WM `apply_configure` places the acknowledged frame at `userland/neo-init/src/desktop_session.rs:802`, using the same scene refresh, and synchronizes at `:817-818` after presenting the client.
- **Reset:** WM `reset_client_size` calls `place_frame` at `userland/neo-init/src/desktop_session.rs:832-834` and synchronizes at `:847-849`. In Home it returns at `:839-840` after updating geometry; no Workfield is displayed there. The window-view switch paints the current Workfield regions at `:6315-6323`; queued damage remains available for a subsequent sync. A reset which changes nothing returns at `:835-836`.
- **Lens shown:** `set_lens(true)` refreshes at `userland/neo-atrium/src/scene.rs:640-643`; WM `show_lens` calls it at `userland/neo-init/src/desktop_session.rs:8738-8741` and synchronizes at `:8745-8748`.

Other paths: the pre-bloom slide uses `move_window` (`userland/neo-init/src/desktop_session.rs:904-913`). The reviewed implementation has no separate maximise operation. Front-client changes call `set_front` and sync in `apps::retitle` (`:4472-4481`); scene `set_front` refreshes (`userland/neo-atrium/src/scene.rs:476-479`). Release and close refresh through `release_surface` / `end_workfield` (`:459-469`) and synchronize through WM `released` / `closed` (`userland/neo-init/src/desktop_session.rs:8849-8870`). I found no additional implemented frame-mutating path bypassing recomputation. Whether a death actually reaches release is a separate failure below.

## 2. The KAT can fail — PASS (mutation checked)

`workfield_follows_a_moved_and_resized_window` moves to `(474,300)` and then reduces the client by `80x40` (`userland/neo-atrium/src/workfield_tests.rs:181-193`). It asserts independently reconstructed geometry, changed geometry, old/new damage coverage, and incremental/full pixel equality (`:197-217`).

At the exact head, `cargo test -p neo-atrium workfield_tests -- --nocapture` passed: **9 passed, 0 failed, 1 ignored** (the existing host preview). In the detached worktree only, I removed the `place_frame` refresh at `scene.rs:609-611`. Running `cargo test -p neo-atrium workfield_follows_a_moved_and_resized_window -- --nocapture` then exited **101**, failing the geometry equality at `workfield_tests.rs:197`. Stored span remained `(674,337,1064,442)` while expected span was `(474,300,1064,442)`. The mutation was restored and the same test passed again. No mutation is part of this RETURN.

## 3. Membership is by identity — FAIL for the full requirement

**What is enforced:** members are explicit `Surface` values (`userland/neo-atrium/src/workfield.rs:63-75`), independent of window positions. `Room::open` removes incoming members from other turns (`:91-99`), `release` removes the value everywhere (`:104-108`), and `tidy` drops empty Workfields (`:128-129`). The room KAT checks transfer, release and last-member removal (`userland/neo-atrium/src/workfield_tests.rs:226-248`).

**Limit:** the actual keys are `Client(u8)` WM slot numbers and a singleton `Lens`, not generation-bearing surface identities (`workfield.rs:68-75`). The WM already has per-slot generations for owed replies (`userland/neo-init/src/desktop_session.rs:3568-3571`), but Workfield membership does not include them. `surface_frame` checks only slot equality / the Lens visibility flag (`userland/neo-atrium/src/scene.rs:511-515`). Normal other-client teardown releases the slot before reuse (`userland/neo-init/src/desktop_session.rs:4655-4663`), and ordinary session teardown releases Arthur (`:2684-2689`); I found no normal teardown/relaunch input that bypasses those releases and proves inherited membership. Nevertheless, destruction/death is not universally connected to release, so the full identity/liveness guarantee does not hold.

**Concrete failing input:** open `list /`, directly launch Terminal and keep it alive, then kill Arthur. `contain_arthur` kills/reaps Arthur at `desktop_session.rs:3502-3505` without releasing `Client(0)`. The shell continues serving other clients at `:2658-2667`; Arthur's membership is retained until `:2684-2689`, after that loop exits. A destroyed member therefore remains in the room for as long as Terminal lives. At the model boundary, reusing a slot without release also aliases the old membership: open a field with `Client(3)`, replace that slot's surface, then `set_front(3)`; `scene.rs:514` tethers the replacement. There is no generation check to reject it. This model example is not a claim that the normal app teardown currently omits its release.

## 4. Client death — FAIL; direct launch — PASS

**Concrete failing input:** show the `list /` Workfield, kill the Lens process while Arthur stays alive, then continue using Arthur. The Lens session is stored at `userland/neo-init/src/desktop_session.rs:4970`; its process is waited on during bloom failure (`:8466-8473`) or explicit session end (`:8605-8612`). There is no post-bloom Lens-death polling path that calls `show_lens(false)` or releases `Surface::Lens`. The stored pixels, visibility flag, membership and tether can remain until session teardown. Arthur's delayed cleanup with a surviving Terminal is the second input in item 3.

The new death-named KAT calls `scene.set_lens(false)` itself (`userland/neo-atrium/src/workfield_tests.rs:255-270`). That correctly releases the Lens and leaves Arthur's one-tether Workfield (`userland/neo-atrium/src/scene.rs:640-645`), but does not prove that killing the client triggers hiding/release. Explicit `lens::end` instead ends the entire current Workfield (`userland/neo-init/src/desktop_session.rs:8605-8609`, `:8849-8852`), matching the PR body's ordinary “ends with the Lens” path. Actual unexpected death does not reach either behavior.

Other app-channel failure does reach `apps::end` (`desktop_session.rs:4223-4247`) and releases membership before reaping (`:4655-4663`). Direct launch remains untethered: I0 opens fields only with Arthur and Lens (`:8922-8928`); front selection resolves only member slots (`userland/neo-atrium/src/scene.rs:511-530`). The direct-launch KAT checks no Terminal holder and only a Lens tether (`workfield_tests.rs:279-291`), and passed locally.

## 5. Cap of eight — FAIL for active-owner preservation; explicit policy is present

`MAX_FIELDS = 8` and its comment explicitly says “the oldest goes first” (`userland/neo-atrium/src/workfield.rs:78-79`). After each open/release, `tidy` removes empty fields, computes excess over eight and unconditionally drains the oldest entries (`:128-131`). There is no active/owner-use predicate or refusal result.

**Concrete input:** open turns 1 through 8 with distinct members `Client(0)` through `Client(7)`; keep turn 1's client in front; open turn 9 with `Client(8)`. The room retains turns 2 through 9 and loses `holder(Client(0))` despite that client's continued use. Thus eviction is explicitly stated in code, not silent or hidden, but active-owner preservation cannot be asserted. This is a room-model input; current I0's opener uses only Arthur and Lens (`desktop_session.rs:8928`), so nine distinct populated fields are not reachable through that opener today.

## 6. PR body wording — PASS for the trail

The live [PR #133 body](https://github.com/SecondStageTurbine/LogansOS/pull/133), retrieved through the GitHub API during this review with head `f441f67b43a3747a24cb21904120dfd8feed3cb9`, explicitly says I0 draws “asked”, then “opened Lens”; it places “allowed → done” with the later action-log work. Source begins with `asked` (`userland/neo-init/src/desktop_session.rs:8809-8816`) and passes `opened Lens` after successful bloom (`:4970-4974`), appending that step at `:8918-8921`. The body's client-death implications remain subject to item 4.

## 7. Nothing weakened in the fix range — PASS

Reviewed the complete four-file `e55d29de..f441f67b` diff. No new ignore, relaxed assertion, raised budget/timeout or gate change. Existing Workfield tests adapt to `open_workfield`/damage consumption and keep their geometry, region, clearing and repaint assertions; four behavioral KATs are added (`userland/neo-atrium/src/workfield_tests.rs:180-291`). The opt-in host preview ignore at `:298` already existed in the parent. The range changes no Cargo, xtask, kernel, CI or budget files.

## Validation and requested follow-up

Local validation was the targeted host tests and refresh-removal mutation above. I did not rerun QEMU or the full tier; run `47322976166` being green on four shards is dispatch-supplied evidence, not a local result. Inspecting the known files and exact symbols sufficed; no semantic-index discovery was needed.

Wire unexpected Lens death and Arthur containment/destruction to timely membership release and repaint; test the actual death event rather than manually hiding the scene. Before claiming general surface identity, bind membership to a lifetime-bearing identity or prove release on every destruction/reuse path. If active Workfields must survive the cap, make eviction consult that state; otherwise retain and document the explicit oldest-first policy and its current I0 reachability limit.
