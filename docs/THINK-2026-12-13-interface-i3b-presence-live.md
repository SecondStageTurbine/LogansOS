<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK addendum: I3b, Arthur's presence made live (OT-127)

An addendum to `docs/THINK-2026-12-04-interface-gap-and-ladder.md` (§2, rung I3). J.c. answered Q3 with **A**: the
room's own light gathers where Arthur works, with a thread of light to what he is touching. The host half is built
(`neo-atrium::presence`, PR #203, cleared in relay 691): the light, its attack and decay, the thread, the colour
shift, and contrast KATs. Its doc comment fixes one rule: **the light follows only a measured channel, and it
never rises on a timer.** What is missing is that channel and the WM wiring. This note designs both. Design only;
no code.

**Why this slice next.** It is the rung that makes the computer look awake. J.c.'s vision is a computer that wakes
when spoken to and visibly acts, and today Arthur's work shows only as a busy emblem beside a text line. The other
open rungs wait on other seats: I1's view waits on Seat L's revoke round 3, I2 waits on Seat L's undo operation, and
I5b (kernel input stamps) is a measurement, not something J.c. sees. I3b depends only on I0, which has landed, and on
#203.

## 1. What J.c. sees

- **At rest**, the room is as it is today. Bit for bit: the light at level 0 adds nothing.
- **He gives Arthur an intent.** The light gathers around the Workfield of that turn within a frame or two, at a low,
  steady level: Arthur is working but has produced nothing yet (reading the prompt, which on the real model is the
  prefill).
- **Arthur starts answering.** The light rises with the rate the model actually produces tokens, and shifts from
  Electric Blue toward cyan as it brightens (§6b of the ladder THINK). A slow answer still shows, and a fast one
  doesn't saturate at once (the host half maps rate to level by square root).
- **A thread of light** runs from the pool to the surface the turn most recently opened: the newest member of the
  turn's Workfield (the Lens he opened, the file window he is writing to). This stands in for "the surface he is
  touching", and the design claims no more than that (relay 846; J.c. confirms the stand-in, §7).
- **Arthur waits on J.c.** (a permission picker, a confirm): the pool holds at the low waiting level, and the thread
  runs to the picker. Waiting on the owner reads as work, not as rest.
- **He finishes**, or the turn ends any other way: the light falls back to rest over about half a second (the
  decay is slower than the rise, so a pause between sentences doesn't flicker).
- **Reduce Motion** keeps today's busy emblem and draws no light (the ladder THINK §2 I3). **Reduce Transparency**
  keeps the light, which is additive outside glass, and drops the vibrancy shift on glass.

## 2. The channel: what is measured, and by whom

The light must not be Arthur's word about himself. An AI that can make the room look busy (or idle) by saying so
would break the one meaning the light has. So every input to the level comes from something the **WM or the
kernel** measures, never from a message Arthur sends.

| Input | Measured by | Gives |
|---|---|---|
| A turn is in flight: the WM handed Arthur an intent and hasn't had his done | The WM (I0 already numbers turns at hand-off) | The waiting level, and the pool's place (that turn's Workfield) |
| A picker or confirm of the turn is up | The WM (it owns the trusted panels) | The waiting level; the thread runs to the panel |
| Tokens decoded so far by Arthur's process | **The kernel**, in the decode loop | The rate, so the level, measured with the WM's own clock |
| Prefill or decode phase | **The kernel** | Prefill reads as waiting, decode as rate |
| The surface the turn most recently opened (a stand-in for the one Arthur touches) | The WM (the turn's Workfield members, newest first) | The thread's end |

### 2.1 The kernel counter (the one kernel-touching part)

Arthur's reply is one blocking `sys_generate` call: the kernel prefills and then decodes every token inside it
(`generate_inventory_greedy`, `kernel/src/arch/x86_64/syscall.rs`). Nothing crosses to userland until the whole
reply is done, so no userland process can see the rate while it happens. The kernel can: its decode loop already
has a per-step hook (`watchdog::set_step`).

**Proposal: a per-process decode counter, read through `SYS_INSPECT`.**
- The process struct gains two fields:
  - `decoded`, an `AtomicU64` count of tokens this process has decoded, ever (monotone, never reset);
  - `infer_phase`, an `AtomicU8`: idle, prefill or decode.
- The generate paths store them: the phase at prefill start, at decode start and at the end; `decoded` gets one
  `fetch_add` per token, beside `set_step`. They are written only by the generating thread.
- `SYS_INSPECT` grows a v2 snapshot: `ProcessSnapshotV2`, 88 bytes. It is the v1 layout, then four explicit
  fields, so there is no implicit padding (an implicit pad byte the kernel never writes would copy kernel stack to
  userland). The caller's buffer size picks the version, as the call already passes `size_of` the struct:
  - 68 bytes gets v1, byte for byte, written by today's writer;
  - 88 bytes gets v2;
  - any other size is refused with `EINVAL`, as today. A larger buffer is never read as v2.

  v2 gets its own hand-laid byte oracle beside v1's I-12 oracle (the format rule). It is in §2.1a below, and its
  expected bytes are written out by hand, never derived from the struct under test.
- The WM already holds Arthur's process handle (it spawned him; containment and kill use it). It reads the snapshot
  once per frame while a turn is in flight, and computes the rate as Δ`decoded` over Δ(its own monotonic clock). It
  never uses a rate the kernel or Arthur computed.

### 2.1a The byte oracle: v1 and v2 for the same process

**Layout.** v1 is today's (`kernel/src/arch/x86_64/syscall.rs`, the I-12 oracle). v2 adds offsets 68 to 87.
All fields are little-endian.

| Offset | Size | Field | v1 | v2 |
|---|---|---|---|---|
| 0 | 4 | `version` | 1 | 2 |
| 4 | 4 | `state` | yes | yes |
| 8 | 4 | `pid` | yes | yes |
| 12 | 4 | `exit_code` (i32) | yes | yes |
| 16 | 4 | `thread_count` | yes | yes |
| 20 | 4 | `handle_count` | yes | yes |
| 24 | 4 | `channel_handle_count` | yes | yes |
| 28 | 4 | `network_handle_count` | yes | yes |
| 32 | 4 | `name_len` | yes | yes |
| 36 | 32 | `name` | yes | yes |
| 68 | 4 | `_align`, always 0 | (end: 68 bytes) | yes |
| 72 | 8 | `decoded` (u64) | | yes |
| 80 | 4 | `infer_phase`: 0 idle, 1 prefill, 2 decode | | yes |
| 84 | 4 | `_pad`, always 0 | | yes (end: 88 bytes) |

**The example process:**
- state 1, pid 7, exit code 0, 2 threads, 9 handles, 3 channel handles, 0 network handles;
- name `arthur` (6 bytes: `61 72 74 68 75 72`);
- 0x0102030405060708 tokens decoded (a value chosen so every byte differs and byte order shows), in decode phase.

**v1, 68 bytes** (offsets in hex):

```text
00: 01 00 00 00  01 00 00 00  07 00 00 00  00 00 00 00   version=1 state=1 pid=7 exit=0
10: 02 00 00 00  09 00 00 00  03 00 00 00  00 00 00 00   threads=2 handles=9 channels=3 network=0
20: 06 00 00 00  61 72 74 68  75 72 00 00  00 00 00 00   name_len=6 name="arth" "ur" then zeros
30: 00 00 00 00  00 00 00 00  00 00 00 00  00 00 00 00   name (zeros)
40: 00 00 00 00                                          name (zeros); end at 68
```

**v2, 88 bytes:** the same as v1 except byte 0, plus the tail.

```text
00: 02 00 00 00  01 00 00 00  07 00 00 00  00 00 00 00   version=2 state=1 pid=7 exit=0
10: 02 00 00 00  09 00 00 00  03 00 00 00  00 00 00 00   threads=2 handles=9 channels=3 network=0
20: 06 00 00 00  61 72 74 68  75 72 00 00  00 00 00 00   name_len=6 name="arth" "ur" then zeros
30: 00 00 00 00  00 00 00 00  00 00 00 00  00 00 00 00   name (zeros)
40: 00 00 00 00  00 00 00 00  08 07 06 05  04 03 02 01   name end | _align=0 | decoded (LE)
50: 02 00 00 00  00 00 00 00                             infer_phase=2 | _pad=0; end at 88
```

The kernel KAT fills a snapshot with these values through the writer and compares all 88 (and all 68) bytes with
these literals. A compile-time assert pins the v2 offsets (68, 72, 80, 84) and size (88), as v1's does. Chad's
relay 846 laid out the same tail (offsets 68 to 87) independently, from the proposal alone; it matches.

**Why not the alternatives.**
- **Arthur reports samples (a new `OP_PRESENCE` message):** self-reported, so it fails the rule above. And Arthur
  can't report anything while he is blocked inside `sys_generate` anyway.
- **Arthur decodes one token per syscall and reports between them:** every call would redo the prefill (the KV
  cache lives for one call), which multiplies the reply's cost. The repetition guard (`penalize`, `loop_end`) also
  works over the tokens generated within one call, so the reply could differ. Rejected on cost and on correctness.
- **The kernel writes progress into memory shared with the WM:** Arthur's mapping of that memory is writable, so he
  could write it too. Unless the page is mapped read-only to Arthur, which is a new kind of mapping, it is
  self-reported again.
- **A global counter (as the watchdog's `STEP`):** it can't say whose tokens they are, and other processes may
  generate (the agentic decode, a future second model).

### 2.2 Concurrency (pitfall bank, `docs/concurrency-pitfalls.md`)

| CP | Touched? | How it is handled | Discriminator |
|---|---|---|---|
| CP-11, wrong `Ordering` | Introduced: a counter written on one CPU, read on another | `decoded` is a pure counter whose value orders nothing else: `Relaxed` on both sides is enough. The reader needs only monotonicity, which a single atomic location gives under any ordering (coherence). `infer_phase` is advisory (it picks the waiting or the rate level), so `Relaxed` too. | A host test: a reader thread asserts `decoded` never goes backwards across 10⁶ writer increments. A comment states why `Relaxed` is enough. |
| CP-13, torn multi-word read | Introduced: the snapshot is several fields | Each field is its own atomic; the WM never needs `decoded` and `infer_phase` to agree with each other. A phase read that is one step stale costs one frame of the wrong level, which the next frame fixes. Nothing is derived from the pair. | Stated in the ABI doc; the scenario asserts the level follows the phase within two frames. |
| CP-14, lost wakeup | Introduced on the WM side: the light must keep animating while the WM would otherwise park | While the level is above 0 or a turn is in flight, the park rule's deadline is the next frame (Seat J's `park_rule::deadline` gains one input, the same shape as `GrantsRequested`). At level 0 with no turn in flight, nothing is pending and the WM parks as today. | `desktop_presence_boot` logs every frame's level; a frame gap longer than 2 frame periods while the level is above 0 fails the scenario. |
| CP-66, force-kill inside a queue | Left N/A: the counters are fields of the process, freed with it | The WM's handle to a dead Arthur makes `SYS_INSPECT` fail (it does today), and the WM treats a failure as level 0. | The existing containment scenarios, with presence on. |

Nothing here touches the scheduler, the SMP core, interrupts or locks: two atomics in the process struct, written
by their own thread. Under OT-58 the PR is kernel-touching but not SMP-core.

## 3. The WM side

- **State:** `presence::Light` (host half), one per session, advanced once per presented frame by the host half's
  attack and decay. The target is computed each frame from §2's table: no turn in flight gives 0; a turn in flight
  in prefill, or a panel up, gives the waiting level; decode gives the level from the rate.
- **Drawing:** an additive layer over the base plane, outside every glass rect (the host half's contract, so cached
  blurs are never recomputed). Damage is the pool's bounding rect and the thread's, never the whole screen.
- **Log lines** (stable, for the scenario): `PRESENCE frame turn=T phase=P decoded=N level=L` while the level is
  above 0 (rate-limited to one line per 8 frames, plus every change of phase), and `PRESENCE rest turn=T` when it
  reaches 0.
- **Kill-switches.**
  - `desktop-presence` (neo-init), off: no reads, no light, the busy emblem as today. The witness is
    `desktop_home_boot` and `desktop_workfield_boot` unchanged and passing.
  - `inference-progress` (kernel), off: the fields aren't written, and v2 reads them as zero. On or off, a v1 caller
    gets v1 bytes (the oracle). Two named tests prove the off mode:
    - **`inspect_progress_off`** (kernel boot test, built without `inference-progress`): Arthur's stand-in runs
      `sys_generate` for at least 4 tokens; then `SYS_INSPECT` v2 must return `decoded == 0`, `infer_phase == 0`
      and `_align == _pad == 0`, and the 68-byte read must equal the same process's v1 bytes from before the
      generate, apart from the counts that legitimately changed (none in this test: it opens and closes nothing).
    - **`presence_progress_off_is_i3b0`** (WM host KAT): the WM's per-frame target function, fed a recorded
      sequence of frames (turn starts, panel up and down, turn ends) with every progress read at zero (the off
      mode), gives exactly the I3b-0 target sequence for the same frames, frame for frame. So with the kernel
      switch off, the light is I3b-0's light, never brighter and never earlier.
  - Reduce Motion: the emblem, no light.

## 4. Gates and falsification

Each claim names what would prove it wrong.

1. **The light is measured, not timed.** Scenario `desktop_presence_boot`, on the smallest fixture model that
   `sys_generate` runs in the gate image:
   - type an intent; the log must show the level rise only after `decoded` grows, and fall to `rest` after the done;
   - a second leg pauses Arthur (a test feature that holds his done) after the reply: `decoded` stops growing, so
     the level must fall to the waiting level and hold there while the turn is in flight, never rising on its own.

   **Falsified by** any frame whose level is above the waiting level while Δ`decoded` over the previous 8 frames is
   0.
2. **v1 callers see no change.** The v2 byte oracle, hand-laid, plus the existing v1 oracle unchanged. **Falsified
   by** any v1 byte that differs with `inference-progress` on.
3. **Off is today.** `desktop-presence` off: the existing desktop scenarios pass unchanged and their screendumps
   match. At rest with it on, the frame equals the off frame bit for bit. **Falsified by** any differing pixel at
   rest.
4. **The decode loop isn't slowed.** One relaxed `fetch_add` per token against a forward pass of milliseconds.
   I5a's harness measures reply wall time with and without the feature on the gate's reference config. **Falsified
   by** a difference above the run-to-run spread.
5. **Screens.** Two screendumps, at rest and mid-answer, differ only inside the pool and thread rects, and the
   mid-answer one meets 4.5:1 for every text pixel under the light (the host half's `legible_at` KAT, now on a real
   frame).

**The uncertain part** is look and feel, as the ladder THINK said: whether the light reads as a presence and not as
decoration. That takes J.c. looking at frames. The PR carries the two screendumps and a short frame strip
(prefill, decode, wait, rest), and the constants (`TOKENS_FULL`, `ATTACK`, `DECAY`, `PEAK`) stay one-line changes.
`TOKENS_FULL` is a guess until the rate on the Zenbook is measured; on QEMU's TCG the fixture model's rate is far
from real, so the scenario asserts the order of events, not the brightness.

## 5. Slicing

- **I3b-0 (userland, quick tier):** the WM wiring with the WM-measured inputs only: a turn in flight and a panel up
  give the waiting level; the thread goes to the newest member. No kernel change. J.c. sees the room answer an
  intent at once. The rate shows nothing yet: the pool holds the waiting level until done.
- **I3b-1 (kernel-touching, full tier, AAG):** the per-process counter, `ProcessSnapshotV2` with its oracle, and the
  WM reading the rate. The light follows the tokens.

I3b-0 is honest by itself: every input it uses is the WM's own state. It is a good first PR because it puts the
look in front of J.c. while I3b-1's kernel review runs.

## 6. Prior art (checked 2026-12-13)

Nothing is borrowed as code. The only code-shaped idea, a per-process counter read through a process handle, is
ours already (`SYS_INSPECT`). So this survey is about the look and the measurement principle.

| Candidate | What it does | Licence | Take |
|---|---|---|---|
| Apple's Siri / Apple Intelligence edge glow (macOS, iOS) | A screen-edge light while the assistant listens or works | Proprietary product | The idea only, already in J.c.'s Q3 answer: the light is the room's, not a widget's. Not its look, and not its edge placement (ours gathers where the work is). |
| llama.cpp's per-token timing (`llama_perf`, ggml-org/llama.cpp) | Tokens per second from a decoded count over wall time | MIT | The principle: rate is a count difference over the observer's clock, not a value the generator reports. Not read for code. |
| Linux `/proc/<pid>/stat` counters | Per-process kernel counters read by an observer | GPL-2.0 | The principle only (never copied, per the GPL rule): monotone per-process counters, read without stopping the process. |

**Dates (relay 846 item 6).** Checked 2026-12-13 by web search, not at a commit:
- **Apple's glow:** a shipped product with no repository, so there is no commit to date it by. **Undated at a SHA.**
- **llama.cpp:** the newest *dated* release found is build b9537, 2026-06-06 04:34 UTC, from a release-feed mirror.
  A release index lists builds up to b10816 with no date. So it is active, but **undated at a SHA**.
- **Linux:** active. The 6.18 series is current; this session's own host runs 6.18.44. **Undated at a SHA.**

This session's GitHub access covers only this repository, so no commit SHA was read for either project. Nothing in
this survey is borrowed as code, so the undated rows support no decision. If a later build borrows code from
either, it records the last commit date and SHA from the raw repository first, as the survey rule requires.

## 7. Seams and J.c.'s review

- **J.c. (relay 846 item 7):**
  - The thread ends at the turn's newest Workfield member, a WM-measured stand-in for the surface Arthur is
    actually touching.
  - Recommendation: accept it for I3b, and label it as the surface the turn most recently opened.
  - Move to the surface of the turn's last logged action once Seat L's action records name the window an action
    touched.
  - J.c. also reviews the rest and mid-answer captures (§4, the look).

- **Seat J (park rule, `f47fd4a52`, cleared and waiting to land):** one more `PendingWork` input (`PresenceAnimating`) and its row in the pinned list
  `the_list_is_the_reviewed_one`, reviewed like `GrantsRequested`.
- **Arthur's owner:** no change to Arthur at all. The counter lives in the kernel's generate paths, and every
  generate path (`sys_generate`, the constrained and masked-step calls, the real-LM greedy path) must bump it.
  Missing one makes the light under-report, which is the safe direction; the scenario covers the path the gate
  image uses.
- **The kernel ABI owner:** the v2 snapshot is an ABI change with its own oracle. The I-12 row in the invariant
  ledger gains v2.

## 8. Review routing (for the PM)

- **I3b-0:** contained userland, one subsystem. GPT-6-Luna, high.
- **I3b-1:** a new ABI version plus kernel atomics in the AI path, not the SMP core. GPT-6-Luna, high, with the AAG
  (ABI and on-wire lens, memory-ordering lens, completeness lens). The byte oracle is the cross-check for the ABI.
