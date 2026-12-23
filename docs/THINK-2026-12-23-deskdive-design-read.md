<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: what DeskDive's design teaches Arthur's action path (2026-12-23)

Seat L. Research only; docs. J.c. (2026-12-23): "we can definitely learn from this." The brief is
`Plans/PM-STATE.md`, "Queued for resume: DeskDive design read".

## 0. The source, and what was read

- **DeskDive** (`github.com/lymvista/DeskDive`): a Rust agent that lets a model drive a desktop's pointer and
  keyboard on Linux (X11, Wayland), macOS and Windows.
  - Pinned at `f78582940922687d727d3e1aeb32cf0653a5b3db`, the repository's HEAD on 2026-12-23 (`git ls-remote`).
  - Licence: `MIT OR Apache-2.0`, from `Cargo.toml`'s `license` field and `LICENSE-MIT`, both fetched raw.
  - Version 0.x. The README names release v0.4.2, and `docs/architecture.md` says v0.5.0, at the same commit.
- **Read:** `README.md`, `docs/architecture.md` and `docs/host-protocol.md`. Each was fetched raw with `curl`, at
  that commit's HEAD.
- **Not done:** we didn't run it (it needs X11, Wayland, macOS or Win32), didn't read its source code, copied
  nothing, and filed nothing upstream.
- **Its speed figures are its own.** It reports, for example, a 10.74 ms stop acknowledgement and 5.57–10.63 ms
  takeover release. They are quoted below only as what it claims.

**The one difference that shapes every answer.** DeskDive gives the model the human's own tools: screen pixels in,
synthetic pointer and key events out. Its safety features protect a human from a model that holds the mouse.

Arthur doesn't hold the mouse. Arthur sees no pixels and sends no input events. It acts only through a capability
the WM lends for one action, which the WM revokes when the action is done:
- `userland/neo-arthur/src/desktop_actions.rs:2–6`;
- `userland/neo-init/src/desktop_session/permission.rs:1–28`;
- `docs/THINK-2026-12-04-arthur-acts.md` §4.1.

So several of DeskDive's mechanisms have no direct counterpart in our design, and are answered here by asking what
our version of the same risk is.

Code references are to main `b2e055fcd`. OT-127's grants panel and confirm panel (I1a, I1c) aren't on main yet; they
are on Seat M's branch `claude/ot127-i1-caps-wm`. Where they matter, that is said.

## 1. The eight ideas, against our action path (OT-125, OT-127)

### 1. A risky action waits for a confirm that only real physical input can give

DeskDive's claim: its confirm card is answered only by a physical click. External MCP callers and synthetic events
can't answer it, and on a Wayland backend that can't tell physical input from synthetic, the card returns
`Unavailable` instead of trusting the input.

**We: already do it, by structure, with one gap to guard.**
- **Only hardware drivers produce input events in a product kernel.** The kernel's input route, `route_event`
  (`kernel/src/atrium/focus.rs:359`), is called only from the device drivers:
  - PS/2: `kernel/src/drivers/ps2/i8042.rs:836`, `:890`;
  - USB keyboard and mouse: `drivers/usb/hid_keyboard.rs:341`, `drivers/usb/hid_mouse.rs:297`;
  - I2C touchpad: `drivers/i2c_hid/touchpad.rs:1372`.

  The one software injector, `SYS_INPUT_FOCUS_TEST_INJECT` (`kernel/src/arch/x86_64/syscall.rs:1562`, body
  `:10626`), exists only under test features (`neo-test-atrium-input-routing`, `neo-test-product-integration` and
  similar, `:1555–1561`). No syscall lets Arthur, or any process, produce an input event.
- **The prompt reads its answer from the WM's own input focus.**
  - The picker (the prompt that is the grant, A0.1) activates the WM's focus: `permission.rs:1078`.
  - It drops keys queued before it and again once it is drawn, so a pick is a key pressed with the picker on screen
    (`:1081`, `:1094`).
  - It then reads only that focus (`:1101`).
  - Arthur's channel can't draw there or answer it (arthur-acts THINK §4.2).
- **The secure-attention chords are fixed in the kernel, and nothing can feign them.**
  - Super+L locks and Super+G opens the grants view.
  - They are recognized from the decoded keyboard and latched lock-free (`kernel/src/atrium/sak_logic.rs:2–21`,
    `focus.rs:794`); no principal can configure the table.
- **The confirm for consequential acts** is the WM's view, built from the structured request, never from Arthur's
  words. Its view model is `userland/arthur-view-core/src/confirm.rs:63`; the panel itself is on Seat M's branch.

**The gap DeskDive's `Unavailable` points at.** Our guarantee is "only drivers produce events", not "each event says
where it came from". Nothing today would break that silently. But three likely additions would put a non-physical
source on the same route: a remote-desktop session, an on-screen keyboard, or an accessibility switch device. If one
arrives, the confirm must refuse its input or mark it, the way DeskDive fails closed, rather than accept every event
on the route. Proposal 1 makes this a guarded rule.

### 2. Physical input takes control from the assistant at once, with a measured stop time

DeskDive's claim: moving the mouse past a deadband or pressing any key pauses the automation and releases held
inputs. Double Escape or the HUD's Stop halts the session. It reports the stop's latency.

**We: partly.** There is no pointer to take back, since Arthur never had it. Our analogue is the owner stopping
Arthur's authority.
- **The lock takes back what is lent.** Super+L engages the lock, which revokes the cap lent now before anything
  else (`permission.rs:227`, `on_lock`). Every session turn re-checks (`:858`, `revoke_if_locked`). A cap is never
  granted while the screen is locked (`:239`, `may_grant`).
- **What's missing:**
  - A **stop that isn't the lock.** The owner can't say "stop" to Arthur and keep working; the lock ends the session
    view too.
  - A **measured stop time.** No scenario measures how long it takes from the owner's chord to the moment the kernel
    refuses Arthur's next use of the cap. The lend-leg work (#247) bounds the WM's waits, not this.

Proposal 2.

### 3. Held keys and buttons have a hard time limit and a guaranteed release

DeskDive's claim: a bounded hold (`max_hold_ms`, default 250, hard maximum 1000) whose release always happens, and
that never queues behind another hold.

**We: N/A for keys (Arthur holds none). For our analogue, a lent cap: release is guaranteed, but there is no time
limit.**
- **Guaranteed release.** A lent cap is revoked through the cap graph whatever Arthur does with its copy:
  - at Arthur's `OP_PERMISSION_DONE` (`permission.rs:831`);
  - at Arthur's next request, if it never reported (logged `DONE_UNREPORTED`, `:114`);
  - at the lock (`:227`, `DONE_LOCKED` `:110`);
  - and at the session's end, by the `Session`'s `Drop` (`:245`).
- **No hard time limit.** An Arthur that takes a cap and never sends DONE keeps it until one of those events. That
  can be a long time, while the owner is typing at Home and Arthur makes no new request. For a file read that's a
  small exposure. For A4's network cap or A5's form submit it matters more.

DeskDive's "bounded hold" has a direct analogue in a **lease**: a lent cap expires after a bound, and the kernel
refuses it then. It is not among the three proposals, because Proposal 2's stop covers the case the owner sees.
A4 should take it up, since its caps are network caps.

### 4. Each action records one of five outcomes, kept apart from the later check that it worked

DeskDive's claim: every dispatch records a disposition: not dispatched, already satisfied, dispatched, partial or
uncertain. That is kept apart from the adapter's receipt, the application's settlement and the post-action check.

**We: partly.**
- **The log records the grant's life, not the act's result.** The NAL1 kinds are Asked, AllowedOnce, AllowedAlways,
  Denied, LentFromRecord, Refused, Done, GrantRevoked and Undone (`userland/action-log-core/src/lib.rs:38–53`).
- **"Done" carries Arthur's own report**, 0 or an errno, with no WM check behind it (`permission.rs:831`, `note(DONE,
  action, outcome, ...)`). The WM writes two special values itself: `DONE_LOCKED` when the lock took the cap
  (`:110`), and `DONE_UNREPORTED` when Arthur never reported (`:114`).
- **What's missing:**
  - **"Already true", "partly" and "uncertain".** A write that failed after some bytes looks the same as one that
    wrote nothing; a cap revoked mid-action by the lock is "done by the lock", not "partly done".
  - **A WM-side check, kept separate.** For a write, the WM already keeps the undo copy (`permission.rs:289–337`), so
    it could compare and record what changed. It doesn't.

  This matters most at A4 and A5: a form submit that the network dropped half-way is exactly "uncertain", and the
  owner should see that word, not "done".

Proposal 3.

### 5. The assistant's own overlay is left out of the frames it sees

DeskDive's claim: its HUD is excluded from the frames it captures. Its frame tap shares frames only when the
exclusion is verified, and revokes on review, pause, takeover or stop.

**We: N/A today, and stronger than exclusion: Arthur sees no frames at all.** There is no screen-capture syscall and
no screen read in `userland/neo-arthur/src/`. Arthur reads files it is lent and, from A4 on, the browser's page
model, not pixels (arthur-acts THINK §A4).

**Kept as a rule for later:** if a rung ever gives Arthur pixels (a vision model reading the screen), the WM's own
views must never be in them:
- the picker;
- the confirm;
- the grants view;
- the lock;
- Arthur's own presence (OT-127's room light).

And the frames must stop while any of those is up, as DeskDive's tap revokes on review. The arthur-acts THINK §4.2
already has the prompt composite only the WM's frames; the rule would extend that to what Arthur can read.

### 6. A per-app exclusion list blocks screen and text reads

DeskDive's claim: `[privacy] excluded_apps` refuses excluded or unidentified windows before any semantic read or
crop.

**We: partly, by default-deny, with one fixed exclusion.**
- **Arthur reads only what is lent.** That is the exact grant the owner picked or recorded, by scope, path and
  rights (`libneo::grant_store`; the record is in the WM-only store, `permission.rs:5–8`). There is no ambient
  read to exclude from.
- **One exclusion is built in:** the picker refuses any path with a segment that starts with a dot
  (`userland/picker-core/src/lib.rs:145–157`). That covers `.system/`, where the grant record and the action log
  live, even if the owner tried to pick it.
- **What's missing:** an exclusion the owner sets ("never lend this folder to Arthur"), which would catch a mis-pick
  (Enter on the wrong pre-selected row) and a standing grant made too wide. It is lower value than the three below,
  because every lend already needs the owner's pick or a record entry he made. It is noted for OT-127's grants view,
  where it would naturally sit.

### 7. One model role is required, and the rest are optional

DeskDive's claim: five roles (Speech, Brain, Decide, Motor, Verify); only Brain is required.

**We: already do it, and require less.**
- **The desktop and Arthur's session come up with no model at all.** Arthur answers "no model is installed yet"
  and never takes the desktop down (`userland/neo-arthur/src/main.rs:715–741`, `:1084`).
- **The one model role** is the local language model (`real-lm`, Qwen2.5-0.5B on the CPU).
- **Speech (OT-126) and the GPU path (OT-128)** are optional lanes, not yet in image A.
- **The verify role is the gap.** DeskDive's separate Verify role corresponds to idea 4's missing check. Ours
  would be WM-side and deterministic (compare against the undo copy), not a model.

### 8. A plain table of what data leaves the machine in each mode

DeskDive's claim: a four-row table (diagnostics; local models; a turn-based API; live voice and screen), each with
the data that leaves and where it goes.

**We: lack the table. The facts exist, scattered:**
- `docs/design.md:114`: intent events never leave the machine;
- the voice research: speech is on-device, push-to-talk, no audio leaves
  (`docs/RESEARCH-2026-07-08-ot46-voice-substrate-FINDINGS.md`, and `docs/RESEARCH-2026-12-04-arthur-voice-FINDINGS.md`);
- `docs/THINK-2026-12-04-arthur-acts.md` §4.1: a browse task gets a network cap scoped to the hosts the owner named;
- the kernel's dial capability and its public-only right: `kernel/Cargo.toml:294–300`.

Our answer for today's image A would be short: nothing leaves, since Arthur's model is local and Arthur holds no
network cap. That is exactly why it is worth writing down now, before A4 adds the first row that isn't "nothing".

This isn't among the three proposals, because it is docs work with no gate. **Recommended anyway:** a table in the
product docs now, and on the Settings page when A4 lands. It should have one row per mode (no model, the local
model, a browse task, voice), with the data sent and the destination.

## 2. Three proposals, ranked by value

| # | Change | Touches an invariant or the permission model? |
|---|---|---|
| 1 | Guard "only physical input answers the WM's views" | **Yes: a new cross-cutting invariant. J.c.'s** |
| 2 | An owner stop for Arthur, with a measured stop time | **Yes: a new SAK chord's meaning, and the permission model's revoke path. J.c.'s** |
| 3 | Split an action's outcome from its check, in the log | No: an on-disk format change (the byte-oracle rule applies) |

### Proposal 1: guard "only physical input answers the WM's views"

**Why first:** idea 1 holds today, and every confirm and every pick rests on it. But it holds only because nobody has
yet added a second source of input events. DeskDive's lesson is to fail closed when an event's origin can't be
known.

**The change:**
- **Name the rule** in the invariant ledger: in a product kernel, only a hardware input driver produces an event on
  the input route.
- **Guard it mechanically:**
  - a host lint that every caller of `route_event` is in `drivers/` or is cfg'd to a test feature;
  - a `product-elf-check` assertion that the injection syscall number isn't dispatched in a product kernel.
- **A rule for the future:** any non-physical input source (remote desktop, on-screen keyboard, switch access) must
  mark its events. The picker, the confirm and the lock then refuse marked events, as DeskDive's card returns
  `Unavailable`.

**Dependency chain:** the ledger entry → the lint (host crate, like `irq-window-logic-tests`) → the product check (an
xtask addition). There are no runtime changes today.

**Gate cost:** host tests only, plus one product-build check. That is the quick tier; no QEMU leg is needed until a
marked source exists.

**Goes to J.c.:** it adds an invariant to the ledger (the invariant-budget rule), and the future-source rule decides
what remote and accessibility input may do.

### Proposal 2: an owner stop for Arthur, with a measured stop time

**Why second:** it is DeskDive's headline feature (takeover and stop), translated. Our version: one chord the owner
can press at any time revokes every cap lent to Arthur and parks Arthur's current task. The owner keeps his desktop;
nothing is locked.

**The change:**
- **The chord.** The obvious choice is Super+Escape: Escape is already in the fixed SAK table
  (`sak_logic.rs:39–46`). It needs a meaning in the WM.
- **What it does:** it calls the same revoke as `on_lock`, logs a new reason, and tells Arthur that its task was
  stopped.
- **The scenario measures the stop.** It counts guest ticks from the chord's latch to the moment the kernel refuses
  Arthur's next use of the revoked cap (EACCES). A fixed ceiling is set from the first measurement. DeskDive's
  numbers aren't a target: they measure a different thing on different hardware.

**Dependency chain:**
- the SAK chord's meaning (WM);
- the revoke-all, which reuses `on_lock`'s and A0b-2's revoke paths (A0b-2 is held with the revoke check);
- the scenario;
- for A4, the same stop must also cancel a browser task in flight.

**Gate cost:** one QEMU scenario and its control (a WM that ignores the chord must fail the measurement). That is
one quick-tier cell. It isn't SMP-core.

**Goes to J.c.:**
- it gives a SAK chord a new meaning, which is his to choose: Super+Escape, or another key;
- it adds a revoke reason to the permission model.

### Proposal 3: split an action's outcome from its check, in the log

**Why third:** it matters most when A4 and A5 bring acts that can half-happen (a submit, a send). Today's image A
only lends reads and undoable writes, so the value grows later.

**The change:**
- **Record the outcome:** `Done`'s detail becomes one of five outcomes, kept from what the WM itself saw:
  - *not sent* (the cap was revoked before use);
  - *already true* (the write's bytes equal the file's);
  - *sent*;
  - *partly sent* (Arthur reported an error after some effect, or the lock revoked mid-act);
  - *uncertain* (Arthur never reported, or the network dropped).
- **Record the check separately:** a second record, *checked*, the WM's comparison against the undo copy for a
  write. A0b's "What Arthur did" view shows both, and says "uncertain" plainly.

**Dependency chain:** the NAL1 format (`action-log-core`: a new kind or a versioned detail field, with a hand-laid
byte example and a host KAT, per the byte-oracle rule) → the WM's `done()` and its undo comparison → the view model
(`arthur-view-core`, a new row state) → OT-127's panel (Seat M).

**Gate cost:**
- host KATs for the format;
- one QEMU scenario per outcome that image A can produce (not sent, already true, sent, partly sent; uncertain
  needs a dropped DONE, which the existing lend legs already inject).

That is the quick tier; it isn't SMP-core.

**Invariant:** none. It's an on-disk format change, so the byte oracle is required, and the hash chain must still
verify across the version change.

## 3. What isn't proposed, and why

- **A lease on lent caps (idea 3):** for A4, which lends network caps. Proposal 2 covers the case the owner sees.
- **An owner exclusion list (idea 6):** for OT-127's grants view. Default-deny already covers most of it.
- **Frame exclusion (idea 5):** a rule for a future rung that reads pixels. Nothing to build now.
- **The data table (idea 8):** recommended as docs now and as a Settings row with A4; it needs no gate.

## 4. Prior art, and the licence line

DeskDive is the prior art read here. The licence check: `MIT OR Apache-2.0`, both compatible with our MPL-2.0 tree.

No code, text or table was copied. The proposals are written against our own primitives (the cap graph, the SAK
latch, NAL1), and DeskDive's names (`DispatchDisposition`, `Bounded Hold`, `Frame Tap`) appear only to say which of
its ideas each item answers.

Nothing is filed upstream. Before anyone does, DeskDive's own contribution policy for AI-written text would have to
be read first; this read didn't look at it.
