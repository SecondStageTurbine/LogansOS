<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: the interface of the future — the gap, and the ladder from here (OT-127, Phase 1)

**Date:** 2026-12-04. **Seat:** M. **Dispatch:** `Plans/DISPATCH-2026-12-04-seat-m-interface.md` (with J.c.'s
amendment, 2026-12-04). **Branch:** `claude/ot127-interface-think`.
**Read with:** `docs/THINK-2026-07-08-gui-vision-SYNTHESIS.md` (the ratified vision), the design-language,
glass-frost, G0, G1 and desktop-UX THINKs, ADR-073/074, and Seat L's `docs/THINK-2026-12-04-arthur-acts.md` §4b.
**Pictures:** `docs/design/interface-2026-12-04/`, drawn on the host by `neo-atrium`'s own code
(`userland/neo-atrium/examples/interface_mock.rs`).

## 0. In one breath

What we have is a well-made, capability-secured **window manager**: glass chrome, a Home intent field, a Spine of
app chips, one frame that clients take turns in, a docked read-only Lens, a text permission prompt, a busy spinner.
Underneath it sits almost everything the July vision needs: the kernel surface and input-focus objects, a hash-chained
action log, a grant store, all five trust materials defined in code, an undo store in Arthur's console path. **None of
that substrate is on screen.** The vision's four big ideas are absent from the pixels: the Workfield (one intent and
everything it touched), visible capabilities you can grant and cut by hand, an undo trail you can scrub, and Arthur as
the room's light instead of a lettered chip.

J.c.'s amendment (2026-12-04) settles the one tension in the July text: **the windowed desktop and typing stay
first-class, and the intent layer goes on top.** So the gap is not "replace the desktop". It is "add the layer that
makes the desktop's real substrate visible", in rungs that each leave the windows exactly as they are when switched
off.

**The ladder:** I0 the Workfield → I1 visible capabilities → I2 the scrubbable undo trail → I3 Arthur's presence →
I4 the design language across the surface → I5 measured frame-time latency. **First rung: I0.** It needs no kernel
change and no new data from Seat L to start.

---

## 1. Vision versus built

Evidence is `file:line` on `main` @ `6f9970519`. "Against" means built in a way that works against the vision, and is
a finding, not a blame: every one of these was the right next step at the time.

### 1.1 The ratified points

| Ratified point | Built | Partly | Missing | Against the vision |
|---|---|---|---|---|
| **Intent-first, not app-first** (now: intent *on top of* windows) | Home's intent field; Enter hands the line to Arthur (`neo-init/src/desktop_session.rs:1360-1385`, loop at `:6215`) | Arthur maps intents by **exact string**: `"open terminal" \| "terminal"`, `"open editor"`, `"open browser"` (`neo-arthur/src/main.rs:1275-1295`); everything else goes to the model | Nothing *blooms*: an intent opens one app window or prints an answer; no result appears "where your attention is" | The A2 app chips (`neo-atrium` feature `app-chips`; `desktop_session.rs:4264-4272`) turn a click into an intent *word*, an app launcher dressed as an intent. Under the amendment the chips **stay**; what is missing is everything above them |
| **The Workfield** (intent + turn + command graph + surfaces + caps + liveness + undo) | — | The DS-1c Lens: a read-only instrument bloomed from Arthur's `list /` (`desktop_session.rs:4871-4906`, `:8083`), ending with Arthur's session (`:2654`) | No type binds a turn to what it touched. "workfield" is only a layout rect (`neo-atrium/src/layout.rs:161`) and the protocol role `ROLE_WORKFIELD_ROOT` (`libneo/src/atrium_protocol.rs:154`), used only by the DW-1 test WM | One frame, clients take turns in it (one `client_copy` layer, `desktop_session.rs:1088-1099`; Super+Tab cycles, `:3520-3545`): the opposite of "everything this intent touched, together" |
| **Capabilities visible; grant and revoke by hand** | All five trust states and their hue-independent halos, as data (`neo-atrium/src/material.rs:33-99`); the WM lends a derived cap per action and revokes it at `OP_PERMISSION_DONE` (`desktop_session/permission.rs:1-45`); LaunchCap broker (`libneo/src/atrium_launch.rs:143`, advisory until OT-66) | The Lens's dashed read-only halo (`neo-atrium/src/scene.rs:905-913`) | Only `Owned` is ever drawn (`scene.rs:711`, `:781`). No by-hand grant or revoke. No surface shows what it holds | The grant is a modal text prompt, "1 Allow once 2 Always 3 Deny" (`permission.rs:630-636`): the consent-dialog pattern the vision named as the thing to beat (macOS TCC is the counter-example in §5). **The frame title is hard-coded "Arthur · owned"** (`scene.rs:1195`) even when the terminal or editor is in front: a trust cue that can be wrong. That is a defect, not just a gap (§1.3) |
| **Reversibility is a visible object** | The NAL1 action log: hash-chained, WM-only writer, written *before* a lend (`action-log-core/src/lib.rs:1-52`; `desktop_session/action_log.rs`); copy-before-write undo in Arthur's console path (`neo-arthur/src/reversibility_logic.rs:9`) | Kinds `GrantRevoked`=8 and `Undone`=9 are reserved (`action-log-core/src/lib.rs:46-47`) but never written (`permission.rs:81-95` emits 1-7) | No desktop undo record, no undo UI, nothing reads the log but its appender. `UndoArmed` and `SolidTicksUndo` exist only as enum values | — |
| **Arthur is a presence, not a face** | — | The busy emblem shows while a line is with the model (`neo-arthur/src/main.rs:1329-1337`) | No room reaction to work; no light | Arthur is a **lettered chip** ("A / Arthur", `scene.rs:1202`) and a chat window: an avatar in all but name |
| **Liveness is honest** | The emblem is gated on real model work and ends at Arthur's reply commit | — | No measured channel (tokens, cap check, device wait, undo write, present) | The emblem turns on the WM's own clock at 12 fps (`neo-atrium/src/busy.rs:16`): honest about *whether*, silent about *how much*. A spinner, which the vision ruled out |
| **Latency is beauty** (input to photon within a frame) | Present fences; RDTSC build and frame stats (`desktop_session.rs:5300-5320`, damage-frame stats `:5548-5575`) | — | No input-to-photon number. Kernel input events carry no timestamp (`kernel/src/atrium/input_logic.rs`, `input_queue_logic.rs`) | — |
| **Grammar, not uniformity** (light, material, motion, type) | Threshold backdrop (`backdrop.rs`), cached CPU frost (`blur.rs`, never per frame), Reduce-Transparency floor with a contrast helper (`material.rs:24`, `contrast.rs`), Inter/Plex text (`neo-text`) | Motion: an integer ease-out cubic over fixed frame counts (`motion.rs:1-41`), not interruptible springs | Per-thing silhouettes: every client gets the same frame | — |
| **`neo>` is the exact deterministic layer** | The terminal app (`neo-worker/src/terminal_app.rs`, `neo-terminal`) | — | No command-graph view: an intent never shows "here is the exact `neo>` equivalent" | — |

### 1.2 The July build ladder (synthesis §5)

| Rung | State | Evidence |
|---|---|---|
| **G0** the one-Workfield paradigm prototype | **Not built.** The desktop-UX track (DW/DS/DI/DM) went to windows first; DS-1c's Lens is the nearest thing | `docs/THINK-2026-10-18-ds1-home-spine-shell.md` |
| **G1** cap-native compositor (software) | **Built.** Kernel `SharedPixelBuffer` + fences, kernel-routed `InputFocus`, a userland WM composing damaged layers | `kernel/src/atrium/buffer.rs`, `focus.rs`; `libneo/src/atrium_wm.rs:375` |
| **G2** resolution-independent text | **Partly, on the CPU:** outline text from TTF via `ttf-parser` with subpixel bins, not a GPU path | `neo-text/src/layout.rs:124` |
| **G3** two surfaces + cap-routed input + Workfield protocol objects | **Partly:** multiple surfaces, per-client focus, SAK; no Workfield, Cap Halo, Undo Shadow or Liveness Thread objects | DW-1 (`dw1_desktop_wm.rs`), `sak_logic.rs` |
| **G4** intent summons a Workfield | **Partly:** intent → Arthur → Lens bloom, one hard-coded case | `desktop_session.rs:4871` |
| **G5** GPU composition | **Seams only:** `PresentMode::HardwareFlip`, the Gen9 blur reference | `kernel/src/atrium/present_backend.rs:46`, `blur.rs`, `glass.rs` |
| **G6** full design-language pass | **Partly:** glass, RT, contrast, motion, intro, clock | `neo-atrium/src/*` |
| **G7** multi-principal, voice, install-by-grant | **Not built** (OT-22, OT-126) | — |

### 1.3 One defect found on the way

The window title band says **"Arthur · owned"** whatever client is in front (`neo-atrium/src/scene.rs:1190-1197`). A
trust label that can lie is worse than none, and it is exactly the class of cue I1 makes load-bearing. I1 fixes it as
its first commit (the WM knows the front client and what it was lent); until then it is a known limitation, reported to
the PM with this THINK.

---

## 2. The ladder from here

Each rung is **one PR**, is **something J.c. can see**, has a **framebuffer scenario** that renders and checks it, a
**screenshot** in the PR, and a **kill-switch: feature off ≡ the desktop as it was, bit for bit** (the standing
rule; the witness is the existing scenario run unchanged without the feature). The windowed desktop is never removed
or put behind a mode switch: every rung *adds* to what is on screen.

### I0: the Workfield (the first rung)

**What J.c. sees.** He types *"list /"* (and, with Seat L's A0 in the image, *"read /notes.txt"*) into Home or into
Arthur. The answer no longer lands only as a chat line: a **Workfield** blooms, holding the intent as its heading, Arthur's
turn, the surfaces the turn opened (Arthur's own window and the Lens), what each surface holds (the Lens: one directory,
`LOOKUP | READDIR`, lent), and the turn's trail read from the action log (asked → allowed → done). His own windows
(terminal, editor) stay where they were, untethered.

**How (CPU, userland only, zero kernel delta).**
- **Data:** a `Workfield` view model in `neo-atrium` (pure, host-testable): `turn`, `intent`, the surfaces with their
  holdings, the trail entries. The WM assigns the turn number when it hands an intent to Arthur (it already dispatches
  every intent, `b"I"` + text). Until Seat L's view-model crate lands, the trail comes from `action-log-core`'s reader,
  read-only; the crate replaces that source without changing the scene.
- **Scene:** the Workfield is drawn by the WM, never by a client (the server-side-chrome invariant): a heading line,
  tethers from it to each member window, holdings in each member's title band, the trail as a row of beads. Layout
  follows J.c.'s answer to Q1; the scene code keeps the form a parameter, so the answer changes one function.
- **Gate:** scenario `desktop_workfield_boot`: type `list /`; the screendump must show the heading text in its box,
  a tether pixel run between heading and Lens, the Lens title band reading its holding, and three trail beads; the log
  line `DESKTOP workfield turn=1 surfaces=2 trail=3` must appear. Host: a scene-oracle fixture for the Workfield
  geometry (`scripts/desktop/scene_oracle.py` gains a `workfield` mode, the same independent-oracle pattern as v1.8).
- **Kill-switch:** feature `desktop-workfield` (neo-init) / `workfield` (neo-atrium). Off: `desktop_lens_boot` and
  `desktop_home_boot` run unchanged and pass.
- **Review:** contained code, userland WM only → GPT-6-Luna, high.

### I1: visible capabilities, granted and cut by hand

**Sees:** every window wears the material and halo of what it actually holds: the editor lent one file is *tethered*
with the file named; the browser's page is *untrusted*; a refused request leaves a *denied* edge that points at the
grant. Clicking a tether and pressing Delete (or the halo's cut handle) **revokes** it; the window changes material
in the same frame. Granting by **designation** (choosing the file *is* the grant, CapDesk's powerbox) replaces the
"1 / 2 / 3" prompt where J.c. says so (Q5).
**How:** draws all five `TrustState`s from real state; calls Seat L's `revoke()` / `grant()`; first commit fixes the
§1.3 title defect. **Gate:** `desktop_caps_boot` (lend, show tethered, revoke by key, show cut, log kind 8 written by
Seat L's op). **Review:** grant/revoke touches the authority path → Muse (security, cross-family) plus GPT-6-Luna.
**Depends on:** I0; Seat L's `revoke()` (A0).

### I2: the scrubbable undo trail

**Sees:** the trail's beads under each Workfield. Drag the handle back and the room *previews* the past (files
returning, the undo shadow on what can still be reverted); release keeps the present; Enter undoes to that point.
**How:** reads Seat L's undo entries (WM-owned `.system/undo/`, linked by log sequence); preview is read-only; commit
calls `undo(seq)`. **Gate:** `desktop_undo_boot` (write via Arthur, scrub back, screendump shows the preview, Enter,
file restored, kind 9 logged). **Depends on:** I0; Seat L's undo records (A0/A1). Form follows Q2.

### I3: Arthur's presence

**Sees:** no letter, no spinner. The room's own light (Q3 option A) or horizon (option B) gathers while Arthur works,
its brightness following a **measured** channel (tokens per second from the model, device wait, cap check), and a
thread of light runs to the surface he is touching. Rest is calm.
**How:** a liveness channel from Arthur to the WM carrying real counters (replacing the binary `OP_BUSY`); the light is
an additive layer *outside* glass regions plus a vibrancy shift on glass, so the cached blur is never recomputed
(the per-frame CPU cost stays at one damage rect). **Gate:** `desktop_presence_boot`: two screendumps, at rest and
mid-answer, differ in the light region by a measured amount, and the WM log ties each frame's light level to a
received counter. The busy emblem stays available as the Reduce-Motion form.

### I4: the design language across the surface

**Sees:** interruptible spring motion (a bloom you can grab mid-flight), distinct silhouettes per kind of surface,
the type scale applied to Workfields and windows alike, Reduce-Transparency and Reduce-Motion covering everything new.
**How:** a spring stepper ported from Flutter's BSD `SpringSimulation` math (§5), integer-stepped and oracle-checked
like `motion.rs`. **Gate:** the motion scenarios gain mid-spring captures; RT and RM witnesses for every I0-I3 surface.

### I5: frame-time latency, measured

**Sees:** a number. Input-to-photon p50/p99 per interaction, on screen in a debug corner and in the log.
**How:** the kernel stamps each input event (TSC) as it routes it; the WM carries the stamp to the present fence's
completion. This is the ladder's one **kernel-touching** rung (QEMU gate, AAG, I-14 section). **Gate:** a scenario
that types and asserts the stamps are monotone and the measured latency is under a stated budget on the gate's
reference config. **Can run early:** it does not depend on I0-I4, and an early baseline makes every later rung's cost
visible. Scheduling it beside I0 is the PM's call; I recommend it as the second build.

**Order and depth.** I0 → I1 → I2 is a chain (each needs the one before and a Seat L operation). I3 and I4 need only
I0. I5 is independent. Two lanes can run at once (I0/I1 chain + I5), within the merge funnel. The genuinely
uncertain rung is I3 (how a light reads as *a presence*, not decoration, is a look-and-feel question with several
cycles of J.c. looking at screenshots); the others are mechanical once Q1-Q5 are answered.

---

## 3. How the existing apps live in it

Nothing is rebuilt. Every app stays an ADR-073 surface client that draws into its own buffer; the WM draws everything
that states authority (the server-side-chrome invariant, desktop-UX synthesis point 5). What changes is the chrome the
WM draws around each, and whether it is a member of a Workfield.

| App | Today | Opened directly (no intent) | Opened by an intent (member of a Workfield) | What it needs |
|---|---|---|---|---|
| **Terminal** (`neo-worker` `terminal-app`, `neo-terminal`) | A client in the shared frame | An ordinary window, *owned* | It **is** the Workfield's command graph: the exact `neo>` line the intent ran, shown and re-runnable | Nothing in the client. The WM shows its holdings honestly: until OT-66, `sys_open` is ambient, so its material must say "broad", not imply a narrow grant |
| **Editor** (`neo-worker` `editor_app`, `neo-editor`) | Lent its file by grant after the handshake (`134deef57`) | *Owned* window, typing without Arthur (J.c.'s "a place to type and write") | *Tethered* to the file it was lent, named in the halo; Arthur's draft edits arm the Undo Shadow | The WM already knows the lent file; it draws it. Ctrl+Z stays the editor's own (in-document); the Workfield trail is file-level |
| **Browser** (`/modules/neo-browser`, Servo layout) | A client in the frame | *Owned* window; the page area *untrusted* | Tethered to the hosts it may reach (Seat L's A4) | A network-holding descriptor from the broker, and an untrusted inner region (the frame stays WM-drawn) |
| **Files** | Not built ("Not yet", `desktop_session.rs:4270`) | When F1 builds it: the Lens grown up | A designation surface: picking a file grants it (I1's powerbox) | F1 should build on the Lens's lent-handle shape, not on ambient `sys_open` |
| **Arthur** | A chat window plus a lettered chip | Still available as a window (typing to Arthur) | The voice of the Workfield: his turn is the heading's second line; his presence is the room's light (I3) | The chip letter retires behind I3 |

Two WM changes serve all apps, both in I0: (1) **more than one client visible at once** (today they take turns in one
frame); DW-1 already proved the composition, so I0 lifts the one-frame limit for Workfield members; (2) the **holdings
descriptor** per client, taken from what the broker lent at spawn (it already knows), so a title band can say what
the window holds.

---

## 4. The seams with the other lanes

### 4.1 Seat L (OT-125): who owns which data — AGREED

Seat L proposed the split in its THINK (`docs/THINK-2026-12-04-arthur-acts.md` §4b, branch
`claude/ot125-arthur-acts-think` @ `14bc4c8a4`); **Seat M accepted it as written** (message to the PM, 2026-12-04),
with one addition. **Status: agreed, and confirmed by the PM (2026-12-04)**, both additions included (the turn and
intent text on every entry; the crate host-testable, no syscalls). The PM has also asked Seat L for a hand-laid byte
example and a KAT of the view model, since it is a versioned format between two seats (the byte-oracle rule).

| Data or operation | Owner | Seat M |
|---|---|---|
| Grant record `.system/arthur-grants.json` (`libneo::grant_store`) | **Seat L**; the WM's authority code is the only writer | Reads through the view model; shows each grant |
| `grant()` / `revoke()` | **Seat L** (derive and revoke the cap, log it) | Calls them from the UI; a hand revoke is the same call the prompt uses; never touches caps or files |
| Action log `.system/actions.log` (NAL1, byte oracle) | **Seat L**; WM only writer | Reads records; draws them |
| Undo records (moving to WM-owned `.system/undo/`, linked by log sequence) and `undo(seq)` | **Seat L** | Shows the trail; scrubbing previews read-only; commit calls `undo(seq)` |
| The prompt's and confirm's words and outcomes | **Seat L** | How they look, within the trusted-view rule (WM-drawn, no client pixels, text not from Arthur) |
| Arthur's memory (A2) | **Seat L** | Shown only through Arthur's memory view |
| How any of it looks, moves and is arranged | — | **Seat M** |

**The contract:** a versioned, read-only, host-testable view model in a small shared crate (grant, action and undo
entries, each with its log sequence number) plus the three operations, in-process in the WM. Seat L's A0b "What
Arthur did" is the plain list over it; I1/I2 replace its presentation, never its data.
**Seat M's addition:** every entry carries the **turn** it served (a WM-assigned number, given when the WM hands an
intent to Arthur) and the intent text. That is how a Workfield groups "one intent and everything it touched". It lives
in the view model; NAL1's byte format does not change for I0.

### 4.2 OT-126 (voice)

Keyboard first, voice optional (J.c.). Every intent enters as a **text line** at one entry point (Home's field or
Arthur's window). Voice, when it lands, produces the same line at the same point; nothing in I0-I5 assumes speech.
When the microphone exists it is a capability like any other: a *tethered* surface while listening, in the room where
the user can cut it, and a liveness channel ("listening") for I3. Meets OT-125's A3 (wake and greeting).

### 4.3 OT-63 (GPU)

The CPU path works first and stays as the floor (Reduce-Transparency is already the GPU-absent mode). Every rung keeps
the split that `neo-atrium` already has: **retained scene state** (what is where, in which state) separate from **pixel
functions** (`view_pixel`, `glass`, `blur_region`). A GPU backend replaces the pixel functions and the cached blur; the
Workfield, trail and presence logic do not change. The kernel seams for that are in place (`PresentMode::HardwareFlip`,
the Gen9 blur reference in `kernel/src/atrium/blur.rs`). Zoom (Q4 option B) is the one choice that wants the GPU: on
the CPU it is a stepped zoom over cached tiles, not continuous.

---

## 5. Prior art (checked 2026-12-04)

Method: each GitHub row's license and head commit were read from a shallow clone of the default branch (the license
file or the Cargo `license` field, and `git log -1`), not from a summary. Rows marked *web* are from a web search
only. **No code is borrowed in Phase 1.** Code may be vendored later only under the licenses on `CLAUDE.md`'s list;
GPL/LGPL/AGPL is read for principle only.

### 5.1 Spatial, intent-first and zoomable interfaces

| Project | Approach | License | Last commit | Status | What we take |
|---|---|---|---|---|---|
| Eagle Mode | Everything is a zoomable panel; detail grows with size | GPL-3.0 (*web*) | 0.96.4, date unverified | Alive (*web*) | Design only: semantic zoom (Q4-B) |
| Arcan | Lua-scripted display server; `shmif` shared-memory client protocol | Mixed: engine/shmif BSD-3, `arcan_lua.c` GPLv2, frameservers LGPL | `6b8d9e0a3`, 2026-07-29 | Alive, quiet | Design of shmif's segment negotiation; no code |
| Durden | Arcan WM; every action is a path in one menu tree | BSD-3-Clause | `0bd81a8a7`, 2025-08-10 | Slowing | Design: every action addressable by name, which an intent field can reach |
| Pipeworld | Dataflow canvas, cells are processes | BSD-3-Clause | `edc382140`, 2023-02-05 | Abandoned | Design only |
| Zed GPUI | Rust UI framework, GPU-only | Apache-2.0 (the crate; Zed itself is GPL) | `e0c88ef21`, 2026-12-04 | Very active | Design of frame scheduling; not vendorable (std, GPU-only) |
| egui `Scene` | Pan/zoom canvas widget | MIT OR Apache-2.0 | `daf857d…`, 2026-12-02 | Active | Reference for the pan/zoom transform and hit-testing |
| tldraw | Infinite canvas (TS) | Proprietary "tldraw license", not OSI | `3e7a4c47a`, 2026-12-03 | Active | Nothing; all rights reserved |
| Ubiquity (Mozilla) | Natural-language command line with live preview | MPL-1.1 / GPL-2.0 / LGPL-2.1 | `11dc94e43`, 2011-01-26 | Abandoned | Design: verb + noun, **preview before run** (the Workfield shows the `neo>` line before it acts) |
| Enso / Archy (Raskin) | Quasimodes; modeless; search to navigate | Enso: BSD per Launchpad, file unverified; Archy: book | unverified | Abandoned | Principles: no modes the user must manage (J.c.'s "a mode switch doesn't count") |
| Mercury OS | Concept: intent "flows" instead of apps | Concept, no code | n/a | n/a | Vocabulary only |

### 5.2 Retained-mode animation and motion

| Project | Approach | License | Last commit | Status | What we take |
|---|---|---|---|---|---|
| Core Animation | Model/presentation layer trees; compositor-side interpolation | Proprietary, concept | n/a | n/a | Design: animate in the WM so a stalled client never drops a frame |
| Flutter animation | Controllers, curves, `SpringSimulation` | BSD-3-Clause | `5a4d79d44`, 2026-12-04 | Very active | **Code-portable math:** the damped-spring closed form for I4 |
| Rive runtime / rive-rs | State-machine vector animation | MIT / MIT | `2c9f27fac` 2026-12-04 / `3d26aa1c3` 2025-07-04 | Active / stale | Design only |
| velato | Lottie on Vello | Apache-2.0 OR MIT | `83336b651`, 2026-09-16 | Alive | Only if we adopt Lottie assets |
| keyframe | Keyframes and easings | MIT | `309885a98`, 2022-07-11 | Abandoned | Nothing; easing is a few lines |

No maintained standalone Rust spring crate was found; porting Flutter's BSD math is the plan.

### 5.3 Vector rendering and text

| Project | Approach | License | Last commit | Status | What we take |
|---|---|---|---|---|---|
| Vello (incl. `vello_cpu`) | 2D vector renderer; CPU backend is `no_std`, GPU backends share the scene API | Apache-2.0 OR MIT | `ac1baf2e5`, 2026-12-03 | Very active | **Strongest candidate for the GPU path** (OT-63), matching the ratified Vello verdict; not needed for I0-I3 |
| tiny-skia | Skia-subset CPU rasterizer, `no_std` | BSD-3-Clause | `5d4754777`, 2026-08-20 | Alive | Conservative CPU fallback if our own rasterizing runs out |
| kurbo | Curve geometry | Apache-2.0 OR MIT | `f978aa9e1`, 2026-12-01 | Active | With Vello |
| Parley | Text layout (bidi, line breaking), `no_std` + alloc | Apache-2.0 OR MIT | `e4fb6d7c9`, 2026-12-04 | Very active | The text-layout path when `neo-text` needs shaping |
| HarfRust | Official Rust port of HarfBuzz shaping | MIT | `c81db7062`, 2026-12-03 | Active | Shaping; **rustybuzz is superseded** (its README says to switch) |
| swash / fontdue / cosmic-text | Scaling; simple raster; shaping+editing | Apache/MIT; MIT/Apache/Zlib; MIT/Apache | `db9d67310` 2026-11-13; `1a84e6d31` 2026-10-18; `b07cb90a8` 2026-10-27 | Alive | One of Parley or cosmic-text, not both |
| Slug reference shaders | GPU glyphs straight from Béziers | MIT OR Apache-2.0; **patent US 10,373,352 dedicated to the public domain in 2026** | `be3c13eb7`, 2026-04-15 | Published | GPU-phase text (translate the HLSL) |

### 5.4 Capability and permission interfaces

| Project | Approach | License | Last commit | Status | What we take |
|---|---|---|---|---|---|
| Qubes OS GUI daemon | Trust-colored window frames drawn by the trusted compositor | GPL-2.0-or-later | `9d1dc9648`, 2026-11-13 | Active | Concept (already ours): trust drawn outside the client |
| CapDesk / E powerbox | Picking a file in a trusted dialog **is** the grant | unverified (historical) | unverified | Historical | **The key design for I1 / Q5:** designation as authorization, no separate consent |
| Genode Sculpt | The user routes capabilities as edges in a graph | AGPL-3.0 with linking exception | `0f275e7af`, 2026-05-20 | Alive | Concept: authority as visible edges (our tethers) |
| Fuchsia Ermine | Session shell over component capabilities | BSD-style (*web*) | unverified | Deprecated (RFC-0220) | Concept only |
| macOS TCC | Up-front modal consent per resource class | Proprietary | n/a | n/a | **Counter-example:** prompt fatigue and broad grants (our "1/2/3" prompt is this shape) |

### 5.5 Undo timelines

| Project | Approach | License | Last commit | Status | What we take |
|---|---|---|---|---|---|
| vundo / undo-tree (Emacs) | Undo as a tree you can see | GPL-3.0-or-later | `21f12a71e` 2026-11-26 / `f55637665` 2024-05-25 | Active / slow | Concept: never lose a branch when you edit after rewinding |
| Loro | CRDT with version DAG, checkout, `UndoManager` | MIT | `48c1f8427`, 2026-12-01 | Very active | Design of checkout-as-preview for I2 (std-heavy; code only if `no_std` fits) |
| Automerge | CRDT with full history | MIT | `4d522589c`, 2026-12-03 | Very active | Design reference |
| Photoshop / Figma history | Named steps, scrub, branch on edit | Proprietary | n/a | n/a | UX: named beads, preview while scrubbing |

**AI-contribution policies:** nothing is offered upstream in this lane; checked per project if that changes.

---

## 6. Questions for J.c.

**J.c.'s answers (2026-12-04, recorded on OT-127, `main` @ `07958ece`): he took all five recommendations.**
- **Q1 → A.** A Workfield is ordinary windows tethered to the intent by lines of light.
- **Q2 → A.** Undo is a timeline you drag back along.
- **Q3 → A.** Arthur is the room's light gathering where it works, with a thread to what it touches.
- **Q4 → A first.** The Spine lists Workfields above the apps. The zoom-out overview may come later, as a key.
- **Q5 → yes.** Picking a file in a trusted picker is the grant. Consequential acts keep Seat L's confirm; Seat L
  owns what a grant means.

The questions as asked follow.

Each is one question. The pictures are rendered from our own code: the Atrium's backdrop, blur, glass and trust-state
table and our bundled fonts (`docs/design/interface-2026-12-04/README.md` says how to regenerate them). Every picture
also shows a window you opened yourself (the editor, typing a book chapter) next to the Workfield, per your
amendment: windows and typing stay; the intent layer sits on top.

**Q1. When you ask for something, should its Workfield be a group of ordinary windows tied to the intent by lines of
light (A), or one larger window that holds its pieces as panes (B)?**
- A: `q1a-workfield-constellation.png` — each piece moves and resizes like any window; the tethers show they belong
  together. *Recommended:* it keeps one way to handle windows, and the room stays a room.
- B: `q1b-workfield-slab.png` — tidier, one thing to move, but a window inside a window.

**Q2. Should the undo trail be a timeline you drag back along (A), or past steps stacked behind you that you step
back into (B)?**
- A: `q2a-undo-ribbon.png` — scrubbed back one step, the moved files show returning. *Recommended:* cheap on the
  CPU, readable at a glance.
- B: `q2b-undo-depth.png` — more spatial, more GPU-hungry (each layer is another glass region).

**Q3. Should Arthur's presence be the room's own light gathering where he works (A), or a horizon of light along the
bottom that brightens while he works (B)?**
- A: `q3a-arthur-light.png` — with a thread of light to what he is touching. *Recommended:* it says *where* as well
  as *that*.
- B: `q3b-arthur-horizon.png` — quieter, never near your work.

**Q4. Should the side rail list the Workfields you asked for alongside the apps you open yourself (A), or should there
be no rail, and pressing a key zooms out to show every window and Workfield in the room at once (B)?**
- A: `q4a-spine-of-intents.png` — today's Spine, with Workfields above the apps. *Recommended first:* it builds on
  the Spine that exists.
- B: `q4b-room-overview.png` — closer to "a place you inhabit"; continuous zoom wants the GPU, so on the CPU it is a
  stepped overview. A and B can both exist later (B as the overview key).

**Q5. When Arthur needs a file, should choosing the file in a trusted picker be the grant itself, replacing the "1
Allow once / 2 Always / 3 Deny" prompt (as CapDesk's powerbox did)?** Seat L owns what a grant means; this asks only
whether the *gesture* may become "point at it" instead of "answer a prompt". *Recommended:* yes, for files; keep the
prompt for consequential acts (Seat L's A5 confirm).

For reference (ratified, not a question): `ref-trust-materials.png` shows the five trust materials and their halos as
the WM's own `TrustState` table draws them. Today only *owned* is ever on screen.

---

## 6a. J.c.'s mock-up: what belongs in Home and the Spine (2026-12-04)

J.c. shared a mock-up of a future-facing desktop. The standing rule holds: we take the spirit, never the names,
characters, art or look of its source. The PM's reading, in words: a generated ambient backdrop that shifts with the
time of day and with system or network state; a thin status line at the top (time, network, battery); a rail of large
labelled entries down the left, each sliding a panel into focus beside it instead of opening a floating window; mail
and a news feed on the home view; small procedural sounds; a "launch" entry that gives the whole screen to one
activity. His rulings bind: windows and typing stay first-class, and the intent layer goes on top. So the question is
what of this joins Home and the Spine, not whether it replaces the windowed desktop.

| Idea | Home and the Spine today, or planned | Verdict, and the rung |
|---|---|---|
| **Generated backdrop** | Already generated in code, never a picture: the Threshold backdrop, a Void ground with two soft lights and two ring arcs (`neo-atrium/src/backdrop.rs`). It is fixed. | **Add a slow time-of-day drift, at I4.** The lights' colour and height follow the wall clock (OT-85), stepped a few times an hour. Each step recomputes the backdrop and the cached frost under glass once, never per frame. Reduce-Motion holds it still. **Not with system or network state:** that is the one conflict here (below). |
| **Status line at the top** | A 36 px bar exists (`layout.rs:72`). It carries a label; the time is in Home's readout (`desktop-clock`). | **Add it, beside I1.** The bar shows the time, then network and battery, **each only once a real source reaches the WM**. The network drivers know their link state but nothing passes it to the WM yet, and nothing reads the battery at all. A blank slot beats a guessed icon. The bar is also where I1 puts the vault's state and the grants entry (Super+G), so it becomes the honest strip: WM-drawn, never a client's. |
| **A rail whose entries open a side panel** | The Spine exists: Arthur's chip, the Lens, Install, the app chips. Q4 put Workfields above the apps. The Lens already docks beside the frame (`lens_regions`). | **Add the docked side panel for WM-owned views only, at I1a.** The first is the grants view: it opens beside the Spine from Super+G or a chip click, not as a floating window. "What Arthur did" (Seat L's A0b list), the power and lock card and the system view follow in that slot. Apps keep windows. Large labels: the Spine keeps its chips, with the label shown on focus (as now); a wider labelled Spine is an I4 option for J.c. to see in a screenshot. |
| **Communications panel (mail, news)** | Nothing: no mail or feed backend, and no authority for Home to fetch anything. | **Not on the ladder yet.** It needs its own lane for the backend and the network grant (the PM's and J.c.'s call). When it exists it is an app, or a Workfield's member, wearing the *untrusted* material for fetched content. At most, Home later shows one plain row ("3 new") that opens it. |
| **Procedural sounds** | None in the WM; Seat O is building audio (relay 448, rung 0). | **Add at I4, once Seat O's output path lands.** Short sounds for real events only: a Workfield blooms, a grant is cut, an undo commits. A sound is a liveness claim, so the honest-liveness rule applies: never on a timer. There's a quiet setting, like Reduce-Motion, and nothing ever depends on hearing it. |
| **"Launch": one activity takes the whole screen** | The WM composes full screen, but a client gets at most the frame beside the Spine. | **Add a focus mode after I1, with a trust guard.** One window takes the screen; Super+Escape, which already hands the keyboard back to the Spine (DI-1a), brings the room back. The guard: a thin WM-drawn edge stays, so a full-screen client can never pose as the lock screen, the picker or the grants view. |

**What conflicts with J.c.'s rulings, and stays out:**
- **Backdrop light that follows system or network state.** Q3 made the room's light *Arthur's* presence, and I3
  ties its brightness to measured work. A backdrop that also brightens for the network would make the same light
  mean two things, and honest liveness says one light, one meaning. That state goes in the status line.
- **Side panels instead of windows for apps.** Windows stay first-class, and Q1 made a Workfield ordinary windows
  tethered by light. The panel slot is for the WM's own views.
- **A fixed menu of categories as the primary way in.** Intent sits on top and Q4 lists Workfields above the apps.
  The Spine stays a list of what you asked for and what you opened, not a set of departments.
- **Full screen that hides the trusted chrome.** The WM draws everything that states authority. Focus mode keeps
  an edge of it.

No build from this note until the PM has read it on `main`. The queue is unchanged: #134 after #133, then I1b after
#138.

---

## 6b. Two more references from J.c. (2026-12-04): take, adapt or leave

Both are input for I4 and the design language. Neither starts a build.

**1. A large vendor's redesign for the AI era, built on one metaphor, "energy" (reported 2026-12-02).**
- **Take: light appears only while the assistant is actually working.** It already agrees with Q3 (the room's light is
  Arthur's, one light with one meaning) and with honest liveness. I3's light follows a measured channel and goes to
  rest when Arthur is idle. Today's busy emblem is already gated on real model work.
- **Adapt: brighter colours shift in hue as they brighten** (blue toward cyan, red toward warm pink). The vendor tested
  this as more legible. I3's light could brighten along such a ramp rather than only gaining white. Every step must
  still pass our contrast helper (`contrast.rs`), and the trust halos stay hue-independent, as they are now.
- **Adapt: one dominant hue and a distinct silhouette per app.** Our Spine icons (`assets/icons/*.svg`) have distinct
  silhouettes but share one treatment: grey strokes and the same blue accent on every icon. Giving each app its own
  hue would make them faster to tell apart, the vendor's reported gain. The limit is that a hue must never collide
  with a trust material's colour, so the app hues come from a set kept clear of the five trust states. That check
  belongs in I4, with a screenshot for J.c.
- **Leave: stripping the room to grey while the assistant works.** The vendor greys its assistant app's own frame. Doing
  that to the room would dim J.c.'s own windows whenever Arthur answers, against windows-first. At most, Arthur's own
  window could go quiet so his light carries the meaning.
- **Keep the reader's lesson: a design language is only what ships.** Every I4 change lands with its framebuffer
  scenario and its Reduce-Motion and Reduce-Transparency witnesses, on every surface it touches. A motion or a hue rule
  that covers half the surfaces is worse than none, so I4 doesn't merge a rule until it covers the whole surface.

**2. "A new grammar of ornament" (essay, 2026-12-02; backlog B-10).** It argues that a style for now could come from
AI itself, from visualisations of what a network's units respond to, built up into a pattern book of motifs, friezes,
dividers and palettes. Its author calls the result a rough sketch.
- **Take the aim: a look that is ours, not borrowed,** which our rule of taking only the spirit of our inspirations
  already asks for. A backdrop and ornament drawn from Arthur's own model would mean the room is drawn from the mind
  that lives in it.
- **Adapt the method, honestly.** The essay's pictures come from image networks, where a unit's preferred input *is*
  an image. Arthur's model reads text. Its "what a unit responds to" is tokens, not pictures. So an image from it is
  drawn from the model's *structure* (its weights and activations laid out as fields), not from what it sees, and the
  THINK should say so rather than claim more.
- **The smallest honest experiment** (host-only, no image change, no borrowed code):
  1. A `neo-atrium` example reads the on-device model file Arthur already loads.
  2. It renders two or three fixed fields from it: an embedding-matrix slice, one attention head's weight map, and a
     layer's activations over a fixed prompt.
  3. It clusters their colours into a palette.
  4. It tiles one motif into a frieze.
  5. It draws a home-screen screenshot with today's Threshold backdrop beside one using the derived palette and frieze.
  - The result is pictures for J.c. to judge: no crate, feature or scenario.
  - The pipeline is written from the method, not copied. If any of the essay's code is borrowed later, the prior-art
    survey (licence, last commit, AI-contribution policy) comes first.
- **Leave for now: a typeface from symmetry groups.** We have Inter and Plex shipping, and text legibility is not where
  the room needs to be original.

---

## 7. Close

- **First rung:** I0, the Workfield (§2). Contained userland WM code, zero kernel delta; review GPT-6-Luna, high.
  It can start before J.c. answers Q1 (the form is one function), but its screenshot should show his choice.
- **Recommended second build:** I5's baseline measurement, in parallel (the one kernel-touching rung; stagger per the
  gate rules).
- **Defect to queue:** the hard-coded "Arthur · owned" title (§1.3), fixed as I1's first commit unless the PM wants it
  sooner.
- **This PR** adds this THINK, the pictures, and the host-only example that draws them (`neo-atrium/examples`, plus a
  dev-dependency on `neo-text`'s Plex face). Nothing ships in an image; `cargo test`, clippy and fmt pass for
  `neo-atrium`.
