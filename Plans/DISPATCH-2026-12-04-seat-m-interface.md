<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — Seat M: the interface of the future (OT-127)

**J.c. (2026-12-04):** *"Remember we are building an OS of the future… We have to build the most technologically
advanced OS out there. I feel like we have strayed too far from the original goal."* And then: *"Start the
interface lane too."*

Seat M has one lane: build the interface the project already designed and ratified, so LogansOS stops looking like
an ordinary desktop.

## Where this stands
In July 2026, two seats from different model families designed the interface independently, and converged on the
whole hard core (`docs/THINK-2026-07-08-gui-vision-SYNTHESIS.md`). Most of what has been built since is closer to a
conventional desktop: windows, app chips, a terminal window, Files, an editor. Those apps stay, but they live inside
the design rather than standing in for it. The ratified points:
- **Not a desktop.** Intent-first, not app-first: you say or type what you want and the work appears where your
  attention is.
- **The room and its unit.** The room is the Atrium; the unit inside it is the **Workfield**, one intent and
  everything it touched; the atom of a Workfield is the cap-surface.
- **Capabilities are visible.** What each thing may do is shown, and you can grant or take it back by hand.
  Security becomes the beautiful part.
- **Reversibility is visible.** You can point at the undo trail and scrub back through it.
- **Arthur is a presence, not a face.** Felt through how the room behaves when it works, heard in the butler's
  register (OT-46).
- **Liveness is honest.** It is tied to real work, never a fake spinner.
- **Latency is beauty.** Input to photon within a frame.
- **Grammar, not uniformity.** One shared physics of light, material, motion and type, with distinct silhouettes
  per thing.

The inspiration J.c. names is the *spirit* of `.hack`'s ALTIMIT and The World: an OS of the future, the system as a
place you inhabit. Take the spirit only. Never use the franchise's names, characters, art, logos, music or look.
Everything is original to LogansOS.

## J.c.'s amendment (2026-12-04): typing and windows stay
*"We need to still have a place that we can type and write, I can't always be talking to Arthur vocally. So we can't
kill the entire windows desktop like gui either."*

This overrides the July synthesis's "not a desktop" point where the two conflict.
- **The windowed desktop stays a first-class way to work.** That means windows you can move and resize, apps you
  open directly, and typing and writing without Arthur. It is not a fallback.
- **The intent layer is added on top, not swapped in.** Workfields, visible capabilities, the undo trail and Arthur's
  presence sit on top of the desktop. A Workfield can be shown as windows. A window can be part of a Workfield.
- **Keyboard first, voice optional.** Every intent can be typed. Nothing in the interface requires speaking.
- The THINK must show how both live in one interface. A mode switch the user has to manage doesn't count.

## Read first (`git fetch origin && git show origin/main:<path>`)
- `CLAUDE.md`.
- `docs/THINK-2026-07-08-gui-vision-SYNTHESIS.md`, and both of its inputs (`…-cerebro.md`, `…-jarvis.md`).
- `docs/THINK-2026-07-10-atrium-design-language.md`, `docs/THINK-2026-07-19-atrium-glass-frost-amendment.md`,
  `docs/THINK-2026-07-10-atrium-g0-buildable-spec.md`, `docs/THINK-2026-07-10-atrium-text-engine-research.md`,
  `docs/THINK-2026-07-10-g1-compositor-SYNTHESIS.md`, `docs/THINK-2026-10-18-ds1-home-spine-shell.md`,
  `docs/THINK-2026-07-21-integrated-showcase-arthur-compositor.md`.
- `docs/ADR-073-atrium-surface-protocol-v1.md`, `docs/ADR-074-atrium-kernel-routed-input.md`.
- `docs/OPEN-THREADS.md`: OT-45, OT-52, OT-63 (the GPU path), OT-125 (Arthur acts, Seat L), OT-126 (voice), OT-127.
- `userland/neo-atrium/`, `userland/neo-init/src/desktop_session*`, and how the WM, Home and the Spine work today.

## Phase 1: the gap THINK
Write `docs/THINK-2026-12-04-interface-gap-and-ladder.md`. It has five parts.

1. **Vision versus built.** For each ratified point above, and each rung of the synthesis's build ladder (§5): what
   is built (`file:line`), what is partly built, what is missing, and what was built in a way that works against the
   vision.
2. **The ladder from here.** Each rung must be something J.c. can see on screen and that a scenario can gate.
   Proposed start (change it if part 1 says otherwise):
   - **I0: the Workfield.** A typed intent blooms a Workfield in the Atrium. It shows the turn, the surfaces it
     opened, the caps it holds, and its undo trail.
   - **I1: visible capabilities.** A cap's material or halo shows what it grants; granting and revoking by hand works.
   - **I2: the scrubbable undo trail.**
   - **I3: Arthur's presence.** The room responds to Arthur's real work, tied to the honest liveness channel.
   - **I4: the design language applied across the surface:** light, material, motion, type.
   - **I5: frame-time latency, measured.**
3. **How the existing apps live in it.** The terminal, Files, the editor and the browser each become a cap-surface
   inside a Workfield. Say what each needs. Nothing gets rebuilt that doesn't have to be.
4. **The seams with the other lanes.**
   - **Seat L (OT-125)** produces Arthur's actions, grants and undo records; this lane shows them. Agree the data
     each side owns, and write it into the THINK. Message the PM if you need a decision.
   - **OT-126** brings voice. **OT-63** brings GPU rendering. Design so the CPU path works first and the GPU path can
     take over.
5. **Prior art**, with licenses and last-commit dates: spatial and intent-first interfaces, zoomable UIs,
   retained-mode animation, vector text. Say what we'd take.

The THINK ends with **questions for J.c.**, each as one question. A look-and-feel choice is his to make: show him the
options as pictures. A rendered mock-up from a host tool is fine, as long as it's built from our own code.

## Phase 2: build the rungs
Each rung is one PR, with:
- the close-gate and full-tier gate;
- a kill-switch: with the feature off, the desktop is what it was;
- a scenario that renders the rung and checks it on the framebuffer;
- a screenshot in the PR;
- a cross-family review. Report which kind it needs; the PM queues it.

## Rules
- Commit and push at every checkpoint.
- No model identifiers in commits or PR text, and no personal details in anything you push.
- Never push to `main`, never force-push a branch that isn't yours, and don't merge. The PM lands PRs.
- No human-labor time estimates.

## Report
After Phase 1, report:
- the THINK's PR number and head SHA;
- the gap summary;
- the ladder;
- the first rung;
- what you agreed with Seat L;
- J.c.'s questions, with the pictures.
