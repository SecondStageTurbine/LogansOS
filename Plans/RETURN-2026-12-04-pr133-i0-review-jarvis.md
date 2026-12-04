<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 450 — #133 OT-127 I0 Workfield review

**Reviewer:** Jarvis (Seat M)  
**Reviewed head:** `e55d29de6c1e6e17e37d5d230b64ee4d739f56e8` (`claude/ot127-i0-workfield`)  
**Result:** changes requested for Workfield geometry tracking; remaining findings below are scoped to I0.

Line references are at the reviewed head.

## The Workfield model — FAIL

- A named intent increments the WM's session counter, replaces the intent, clears the old trail and starts with `asked` (`userland/neo-init/src/desktop_session.rs:8777-8794`). Empty intent does not start a turn (`:8778-8783`).
- The 1080p KAT constructs `list /`, turn 2, and checks hand-derived geometry (`userland/neo-atrium/src/workfield_tests.rs:13-19,42-63`). Its no-room inputs are a single window at y=131 (no room), y=132 (fits), y=600 (no room), and no members (`:65-73`). Pixel tests cover setting and clearing a Workfield, and assert that clearing restores the original image (`:75-123`).
- The live scene only has an optional Workfield view with `turn`, `intent`, `trail`, and `undo_note`; there is no surface/member identity in the model (`userland/neo-atrium/src/workfield.rs:50-63`). `set_workfield` always derives members from the main frame and current Lens (`userland/neo-atrium/src/scene.rs:431-459`). This cannot represent or enforce a surface belonging to at most one Workfield. In the current I0 path, only the WM's Arthur frame and Lens are attached; ordinary app launches do not call the Workfield opener (`userland/neo-init/src/desktop_session.rs:4941-4950,8851-8864`).
- Closing the Lens clears the displayed Workfield (`userland/neo-init/src/desktop_session.rs:8576-8585,8818-8844`); the KAT's `set_workfield(None)` covers pixel clearing, but there is no surface-close or client-death test. No test covers a client dying while a Workfield is displayed. The WM's Workfield tracking does not maintain a per-member liveness set.

Concrete uncovered lifecycle input: show the `list /` Workfield, then terminate the Lens client without going through `lens::end`; there is no test proving the member and tether are removed. A direct launch of Terminal after that intent is also untested for remaining untethered.

## The scene — FAIL

The overlay paints the stored Workfield intent, trail and geometry (`userland/neo-atrium/src/scene.rs:1053-1067`; `userland/neo-atrium/src/workfield.rs:165-292`). `Geometry::new` computes a tether endpoint for each member supplied to it (`userland/neo-atrium/src/workfield.rs:81-112`), and an absent Workfield draws no overlay. However, geometry is computed only when `set_workfield(Some(...))` runs (`userland/neo-atrium/src/scene.rs:435-459`). `move_frame` / `place_frame` update the layout without recomputing the stored Workfield geometry (`userland/neo-atrium/src/scene.rs:479-532`).

Concrete failing input: show a Workfield, then move or resize the window (with the Lens docked). The window and Lens move, but the Workfield's stored span, endpoints, heading and trail remain at their original coordinates; tethers no longer reach the windows. The scene KATs check static geometry and damage repaint, not this movement case (`userland/neo-atrium/src/workfield_tests.rs:42-63,125-145`).

## The title-band fix — PASS

The title is selected by front-client slot, including Browser, Terminal, Editor and Arthur with their corresponding cues (`userland/neo-init/src/desktop_session.rs:4442-4453`). `switch` assigns `apps.front` and emits `DESKTOP apps front client=...` before calling `retitle` as its last step (`:4552-4569`); `retitle` updates and presents the title band (`:4456-4469`). Thus the front-client serial witness is emitted before the title present, matching the required switch order.

## Seam with Seat L — PASS

The I0 code explicitly says it does not read or write the action log (`userland/neo-init/src/desktop_session.rs:8752-8759`). It builds the trail from the WM's own `asked` and `opened Lens` steps (`:8780-8794,8847-8864`), and uses the read-only Lens note `nothing to undo: read-only` (`:8859-8864`). No grant, action-log or undo record is read, and no capability decision is made in this code.

## `desktop_workfield_boot` — PASS

The xtask requires the named-turn serial sequence and a 1920×1080 capture (`tools/xtask/src/main.rs:26162-26181`), then checks heading ink, both line pixels, both tethers and both beads (`:26187-26231`). The launch/run fails if the Workfield is not drawn or a tether/bead is absent. For example, with the expected `list /` turn, a missing tether at the first sample `(1104,307)` fails the blue-vs-background check (`:26211-26221`); a missing first trail bead at `(754,831)` fails the bead check (`:26224-26230`).

The PR body says the trail beads are `asked` and `opened Lens`, and the serial oracle expects `trail=2` (`userland/neo-init/src/desktop_session.rs:8860-8901`; `tools/xtask/src/main.rs:26167-26171`), consistent with the implementation. The dispatch's three-step `asked → allowed → done` description is not what this I0 implementation renders.

## Kill-switch — PASS for the I0 feature

`desktop-workfield` is opt-in and composes the existing Lens feature with `neo-atrium/workfield` (`userland/neo-init/Cargo.toml:133-137`); the Atrium module, scene field, paint path, and Lens title change are gated by `workfield` (`userland/neo-atrium/src/lib.rs:213-214`; `userland/neo-atrium/src/scene.rs:192-193,435-470,1064-1067,1316-1317`). The WM turn storage, draw/clear calls, view-region additions, and opening/closing hooks are gated by `desktop-workfield` (`userland/neo-init/src/desktop_session.rs:353-354,1981-1982,6191-6223,6271-6299,8580-8585,8760`). The PR body names `desktop_lens_boot` as the feature-off witness; the in-process KAT also checks that an enabled scene with no Workfield matches its original pixels (`userland/neo-atrium/src/workfield_tests.rs:75-123`).

The only kernel diff is the Cargo scenario feature and harness scenario constant (`kernel/Cargo.toml:1281-1282`; `kernel/src/test_harness.rs:674-676`). The separate title-band correction is unconditional, so “bit-for-bit” here applies to the I0 feature delta against the title-fix parent, not to the pre-title-fix desktop.

## Fidelity — PASS, with a scoped departure

The visible form matches Q1: ordinary windows are tied to the intent by lines of light (`userland/neo-atrium/src/workfield.rs:2-10,183-202`). The desktop and Home remain first-class; the layer is added over the window scene. This I0 is intentionally narrower than the ratified synthesis's complete Workfield: it carries the intent and WM trail, and currently attaches Arthur plus the Lens, but has no per-surface holdings, action graph, capability records or undo records (`userland/neo-atrium/src/workfield.rs:50-63`; `userland/neo-init/src/desktop_session.rs:8851-8864`). Those are departures to report to the PM; they do not contradict the selected Q1 form or §6's choice to put the intent layer on top of ordinary windows.

## Nothing weakened — PASS

The PR body says the only added ignored test is the opt-in host preview, that no existing check was weakened, and that the Workfield KATs check geometry, draw/clear, title pixels and damage repaint. The source agrees: the preview is the only ignored test in `workfield_tests.rs` (`userland/neo-atrium/src/workfield_tests.rs:162-178`), and the KATs implement the stated checks (`:42-160`). The scenario adds serial and framebuffer assertions (`tools/xtask/src/main.rs:26162-26231`). I found no removed or relaxed assertion in the reviewed diff.

## Required follow-up

Recompute and repaint Workfield geometry whenever a member frame moves or resizes, and add a KAT for the moved/resized case. Add explicit member/liveness tracking and a client-death/close test before claiming general surface membership and cleanup; current I0's Lens-specific normal close path is covered only indirectly by code inspection.
