<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: C1, the clipboard (and E3, the editor's cut, copy and paste)

**Seat J, 2026-12-04.** Asked for by the PM after F1b (#155). Builds on `docs/THINK-2026-10-29-ot88-app-model.md`
§6.2 (the sketch: the WM keeps the one clipboard), `docs/THINK-2026-10-29-ot67-editor.md` §7 (E3 needs C1) and
`docs/THINK-2026-12-04-arthur-acts.md` §A0.1 (Seat L's picker as the grant). Tracked under OT-88 and OT-67.

**The one-line finding.** §6.2's rule, "paste is answered only on a paste key the WM itself saw", can't be built as
written. After a handoff, keys go from the kernel's focus route straight to the focused client
(`libneo/src/atrium_handoff.rs:4-9`, ADR-074), so the WM never sees the key. This THINK replaces it with a
**focus gate**: only the client holding the keyboard route may set or read the clipboard. That is Wayland's and
Genode's rule. A paste-chord check in the kernel is offered as a later, stronger rung (decision D1). Arthur is the
exception: it holds focus most of the session, so it never reads through the focus gate. It reads only through
the WM's trusted view, and the owner's yes there is the grant (Seat L's powerbox).

## 1. What exists today

- **No clipboard.** There's no `atrium-clipboard` feature, no clipboard opcode and no store.
- **The editor already reserves the keys.** `neo-editor/src/editor_logic.rs:118` names Ctrl+X, Ctrl+C and Ctrl+V as
  E3's. `neo-edit-core`'s `Document::try_paste` (`document.rs:294`) inserts text as one undo step and refuses the
  whole paste when the result would pass `MAX_FILE_BYTES` (4 MiB, `format.rs:15`). So E3 is wiring, not editing
  logic.
- **The protocol.** NMC1 messages are at most 72 bytes (`atrium_protocol.rs:12`), with a 24-byte header and a 24-byte
  identity. Anything longer goes as one raw message after the request: that's how `OP_PERMISSION` carries its path
  (`:68`), and how F1b's `OP_OPEN_WITH` carries its name. Opcodes 1-13 are on `main`, and F1b (#155) takes 14. The
  kernel's `sys_send` copies a message of any length by rendezvous (`syscall.rs:6841`), so a clipboard's bytes can
  be one raw message.
- **Arthur's grants.** §A0.1 of the Arthur-acts THINK: a pick in a WM-owned trusted view is the grant, the verbs come
  from the mode (fixed WM strings), and cancel lends nothing.

## 2. The model

**The WM holds one clipboard, in memory.** It holds a copy of the bytes, not a promise to fetch them from the source
later. A Wayland selection is lazy: the source sends the data when someone pastes, so when the source dies, its
selection dies too. We copy eagerly at set time, bounded by the cap (§4). That way the clipboard never depends on
the source staying alive (§5), and the WM never waits on a client to answer a paste.

**Text only, in C1.** One kind, UTF-8 text (`kind = 1`). The field is there so images or file references can come
later without a new opcode. The WM checks that the bytes are valid UTF-8 at set time, and refuses invalid bytes
whole.

**Never persisted.** The clipboard lives in the WM's memory only. It's gone at logout, shutdown and restart, and it's
never written to NeoFS.

### 2.1 Who may set and read it

| Who | Set (copy, cut) | Read (paste) |
|---|---|---|
| The client that holds the keyboard route now | Yes | Yes |
| A client in the background (shown or not) | **Refused** (`STATUS_CLIP_FOCUS`) | **Refused** (`STATUS_CLIP_FOCUS`) |
| Arthur (client 0) | Yes, while focused, and every set is logged (§2.2) | **Never through the focus gate.** Only through the WM's trusted view (§2.2) |
| Any client while the session is locked | Refused (`STATUS_CLIP_LOCKED`) | Refused (`STATUS_CLIP_LOCKED`) |

**Why the focus gate also covers set:** a background app that could set the clipboard could swap what the owner just
copied for something else, such as a command for the terminal. Genode's clipboard has the same rule: it accepts
reports only from the focused domain (`repos/os/src/server/clipboard/main.cc:113`, read for the principle only;
AGPL).

**What the focus gate doesn't stop:** the focused app can read the clipboard at any moment, without a paste key.
Wayland accepts the same exposure (the `selection` event is sent "immediately before receiving keyboard focus",
`wayland.xml:1052-1064`). Closing it needs a kernel check (D1).

### 2.2 Arthur

The PM's rule: **Arthur must not read the clipboard without a grant.** The focus gate alone can't enforce that,
because Arthur holds the keyboard for most of the session (Home is its view). So:

- **Arthur never reads through `OP_CLIP_GET`.** The WM refuses Arthur's `OP_CLIP_GET` with
  `STATUS_CLIP_GRANT`, whether or not it has focus.
- **Arthur reads only through the trusted view, as a new mode in Seat L's table (§A0.1):**

  | Mode | The view shows | The owner's yes grants |
  |---|---|---|
  | `clipboard` | "Give Arthur **what you copied**?", with the first three lines of the text drawn by the WM, and its length | The bytes, once, delivered on Arthur's channel. No cap and no standing grant |

  - The request is `OP_PERMISSION` with mode `clipboard` and no path. The view is the picker's trusted channel: WM
    focus, the client held, WM-drawn, and the lock outranks it.
  - **There's no "whenever Arthur needs it" option for this mode.** A standing read of whatever the owner copies
    next is a different grant from a standing read of one file, and C1 doesn't offer it (D3).
  - Cancel delivers nothing. Arthur may not ask again in the same turn unless the owner asks (§A0.1's no-picker-storm
    rule).
  - Each delivery is one record in Arthur's action log ("read the clipboard, N bytes"), so "What Arthur did" (A0b)
    shows it.
- **The owner pasting into Arthur's chat line is the same act.** Arthur's line is drawn by Arthur, so a Ctrl+V there
  goes to Arthur as a key, not to the WM. Arthur answers it by asking for the `clipboard` mode, so the owner sees the
  view once per paste. That's one extra confirm per paste into Arthur. D2 asks whether the WM should take over the
  chat line's paste instead.
- **Arthur setting the clipboard** ("copy that for me") is allowed while Arthur has focus, as for any app, and every
  set is a logged action. The WM tags the clipboard with its source (Arthur or not). D4 asks whether a paste of
  Arthur-sourced text into the terminal should show a WM notice first, because a prompt-injected Arthur could plant a
  command there.

**Fit with Seat L's model:** Seat L owns what an answer in the view means, and this adds one row to its mode table.
Seat M draws the view. C1's first PR draws it plainly in the WM's trusted-view style, as A0a does, so the gate
doesn't wait on the look. If A0a hasn't landed when C1 builds, C1 ships without the Arthur path: Arthur's
`OP_CLIP_GET` is refused, the `clipboard` mode is absent, and that row becomes C1-A after A0a.

## 3. The opcodes and their bytes

Both opcodes sit behind the `atrium-clipboard` feature (cfg'd like `OP_OPEN_WITH`), and take the next free numbers
after F1b: **`OP_CLIP_SET = 15`**, **`OP_CLIP_GET = 16`**. Both carry a 40-byte payload: the identity (24..48),
then:

| Offset | Type | `OP_CLIP_SET` | `OP_CLIP_GET` |
|---|---|---|---|
| 48 | `u32` | `len`: the byte count of the raw message that follows (1..=`CLIP_MAX`) | `max_len`: the largest answer the client takes (1..=`CLIP_MAX`) |
| 52 | `u16` | `kind`: 1 = UTF-8 text | `kind`: 1 = UTF-8 text |
| 54 | `u16` | reserved, 0 | reserved, 0 |
| 56 | `u64` | reserved, 0 | reserved, 0 |

- **Set:** the request, then one raw message of exactly `len` bytes. The WM replies after it has both.
- **Get:** on status 0, the reply is followed by one raw message holding the text; its length is the count `recv`
  returns. If the clipboard holds more than `max_len` bytes, the WM refuses with `STATUS_CLIP_SIZE` rather than
  truncating, because a truncated UTF-8 string can end mid-character.
- **Statuses** (a new block, 50-56): `STATUS_CLIP_FOCUS` 50, `STATUS_CLIP_SIZE` 51, `STATUS_CLIP_TEXT` 52 (not UTF-8),
  `STATUS_CLIP_KIND` 53, `STATUS_CLIP_EMPTY` 54, `STATUS_CLIP_LOCKED` 55, `STATUS_CLIP_GRANT` 56 (Arthur through
  the focus gate).
- **A nonzero reserved field** is refused as malformed (`BadMessage`), as for every NMC1 verb.

**Byte oracle.** These are hand-laid, independent of the writer and reader, and asserted in
`tools/atrium-logic-tests` as `open_with_byte_oracle` is. Identity namespace `0x1122334455667788`, surface 1,
provenance `0x99`:

```
OP_CLIP_SET, request 3, len 5, kind 1 (64 bytes), then the raw message 68 65 6c 6c 6f ("hello")
  0..  8  4e 4d 43 31 01 00 0f 00     magic "NMC1", version 1, opcode 15
  8.. 16  28 00 00 00 00 00 00 00     payload_len 40, reserved
 16.. 24  03 00 00 00 00 00 00 00     request_id 3
 24.. 32  88 77 66 55 44 33 22 11     namespace
 32.. 40  01 00 00 00 00 00 00 00     surface 1
 40.. 48  99 00 00 00 00 00 00 00     provenance
 48.. 56  05 00 00 00 01 00 00 00     len 5, kind 1, reserved 0
 56.. 64  00 00 00 00 00 00 00 00     reserved

OP_CLIP_GET, request 4, max_len 65536, kind 1 (64 bytes)
  0..  8  4e 4d 43 31 01 00 10 00     opcode 16
  8.. 16  28 00 00 00 00 00 00 00
 16.. 24  04 00 00 00 00 00 00 00     request_id 4
 24.. 48  (identity as above)
 48.. 56  00 00 01 00 01 00 00 00     max_len 0x10000, kind 1, reserved 0
 56.. 64  00 00 00 00 00 00 00 00
```

The KATs also check the refusals: `len` 0 and `CLIP_MAX + 1`, `kind` 2, and a nonzero byte at 54 and at 56.

## 4. The size cap

**`CLIP_MAX = 64 KiB` (65,536 bytes) in C1.**
- It's enough for any paste a person does by hand in a text editor or terminal. Qubes uses the same order for its
  inter-qube text clipboard (`max_clipboard_size = 64000`, `gui-daemon/guid.conf:87`).
- It bounds the WM's memory (one buffer, allocated once at session start) and the rendezvous copy the WM takes in a
  turn.
- A set over the cap is refused whole (`STATUS_CLIP_SIZE`), and the clipboard keeps its old content. That's the
  editor's rule for an over-cap edit (D7 of the editor THINK).
- **The editor's own cap still applies on paste.** `try_paste` refuses a paste that would take the file over 4 MiB,
  and the editor shows its existing over-cap message.
- Raising it later is one constant plus a measured budget check, not a format change: `len` is already a `u32`.

## 5. What happens when the owner dies

"Owner" here means the client that set the clipboard.
- **The content stays.** The WM holds a copy (§2), so the source's death, exit or kill from the Spine changes
  nothing. The next focused app can paste it. That's the main reason to copy at set time.
- **A set that dies halfway** (the request arrived, but not its raw message) leaves the old content unchanged. The
  WM's pending state for that client is cleared by the client's death, or by the bounded try that serves every
  client (`Link::within(DISCARD_NS)`, `desktop_session.rs:3198`, and the pending-reply rule). It never blocks the WM.
- **A get whose client dies before taking the answer:** the WM's send of the raw message is a bounded try like every
  other reply. A dead or stuck client loses its paste and nothing else.
- **The source tag (§2.2) outlives the source.** A tag of "Arthur" still means Arthur put it there.
- **What clears it:** a new set, logout, shutdown and restart. A lock doesn't clear it (the owner may copy, lock,
  unlock and paste), but nothing is served while locked.

## 6. Prior art

The licences and dates were read from each project's own repository on 2026-12-04 (shallow clones; the commit
shown is the default branch's tip).

| Project | What it is | Licence | Last commit | What we take |
|---|---|---|---|---|
| Wayland core protocol (`wl_data_device`), freedesktop.org | The selection protocol: per-seat selection, offered to the client with keyboard focus; `set_selection` takes the serial of the input event that caused it | MIT (`COPYING`) | `f2ecaa61`, 2026-10-27 | **The design.** The focus gate and the "triggered by an input event" idea (D1). Not its lazy transfer (§2) |
| Genode clipboard server (`repos/os/src/server/clipboard`), Genode Labs | A report/ROM service; accepts new content only from the focused domain, and passes it on under a configured information-flow policy | AGPL-3.0 (`LICENSE`) | `0f275e7a`, 2026-05-20 | **The principle only** (AGPL code is never copied): focus-gated set, and the content as data the WM owns |
| Qubes OS GUI daemon (`qubes-gui-daemon`) | Inter-VM clipboard: copying from a qube to the global clipboard and pasting into another needs the owner's chord (Ctrl+Shift+C / Ctrl+Shift+V) seen by the trusted domain; a policy per pair; a text size cap | GPL-2.0 (`LICENSE`) | `9d1dc964`, 2026-11-13 | **The principle only:** a transfer the owner triggers through the trusted side (our Arthur view), and a size cap (the 64 KiB order) |
| `arboard` (1Password) | Rust crate: clipboard access on Windows, macOS, X11 and Wayland | MIT OR Apache-2.0 | `53807348`, 2026-11-02 (crate 3.7.0) | **Nothing.** It's a client of host clipboards, not one. Listed to say so |
| `smithay-clipboard` | Rust crate: a Wayland clipboard client for apps | MIT | `26c2f53f`, 2025-11-02 | **Nothing**, for the same reason. Last commit over a year ago, still within the two-year line |
| xterm "bracketed paste" (control sequences `ESC[200~` / `ESC[201~`) | A terminal wraps pasted text so the shell can tell it from typing | Documented in xterm's ctlseqs (no code taken) | not checked (no code borrowed) | **The trap for the terminal** (§7, T-paste) |

**The decision:** write it ourselves. Nothing above is an embeddable clipboard server for a capability WM. The two
servers that are (Genode, Qubes) are AGPL and GPL, so they're read for the principle only. No code is vendored.

**Traps from prior art, seeded into the gates (§7):**
1. **Lazy transfer loses the clipboard when the source exits** (Wayland's model; X11's too, which is why clipboard
   managers exist). We copy at set time.
2. **Background apps snooping or replacing the clipboard** (Genode's focus check, and Wayland offering the
   selection only to the focused client). The focus gate, for both set and get.
3. **Pastejacking in the terminal.** A copied text with a hidden newline runs a command on paste. A terminal paste is
   wrapped in bracketed-paste markers when the shell turned that mode on, and an `ESC[201~` inside the pasted text is
   removed so it can't end the bracket early.
4. **Truncating UTF-8 mid-character.** Refuse instead (§3).

## 7. Rungs

| Rung | What | Needs | Gate | Kill-switch |
|---|---|---|---|---|
| **C1** | The WM's clipboard: the store, `OP_CLIP_SET`/`OP_CLIP_GET`, the focus gate, the lock rule, the source tag, the byte oracle | A1a (on main) and #155 (for the opcode numbers) | Host KATs: the oracle; the refusals. QEMU: the probe app copies, Files' or the editor's window takes focus and pastes the same bytes; a background client's set and get are both refused (status 50) and the clipboard is unchanged; the source is killed from the Spine and the paste still works; an over-cap set is refused and the old content stays; invalid UTF-8 is refused; locked, both are refused; with the switch off, the opcodes are unknown and every desktop scenario's captures are unchanged | `atrium-clipboard` (off ⇒ no opcodes, today's image) |
| **C1-A** | Arthur's `clipboard` mode in Seat L's view (§2.2) | C1, Seat L's A0a | QEMU: Arthur's `OP_CLIP_GET` is refused (56) with and without focus; Arthur asks for the mode, the scenario cancels, and Arthur gets nothing; it asks again, the scenario says yes, and Arthur gets exactly the bytes; the action log has one record. **Muse reads it** (it adds an authority path) | `atrium-clipboard` and `arthur-actions` both on |
| **E3** | The editor's Ctrl+X/C/V through C1, cut as one undo step | C1 | QEMU: copy a line in the editor, close it, open another file, paste, save, and read the bytes back on the volume; an over-cap paste shows the editor's message and changes nothing | `atrium-clipboard` |
| **T-paste** | The terminal's paste, with bracketed paste (trap 3) | C1, T2 | QEMU: paste into the shell with bracketed paste on; a pasted `ESC[201~` is removed; with the mode off, the pasted newline is a newline, as in xterm | `atrium-clipboard` |

**Concurrency.** The WM is single-threaded, so no new lock or atomic is needed. The one seam is the WM's
rendezvous with a client: the pending set or get is per client and bounded, under the existing pending-reply rule.
`docs/concurrency-pitfalls.md`: **CP-61** (a wait registered on what a mutable slot held, not on the slot) is the class
this touches, through a client's death and its slot's reuse while a set or get is pending. C1 guards it with the "source killed mid-set" and "slot reused" legs. No kernel code changes, so no AAG
beyond the per-PR review.

**Invariants.** No new cross-cutting invariant. The clipboard is data in the WM, not a capability, so the cap graph
doesn't change. D1's kernel check would be one, and would ship with its guard.

## 8. Decisions for J.c.

- **D1. A paste-chord check in the kernel, later?** The focus gate lets the focused app read without a paste key.
  Closing that needs the kernel's focus route to record that the last key it delivered was a paste chord, and the WM
  to ask before answering a get: Wayland's input-serial idea, in our kernel. **Recommended: not in C1.** Revisit if
  third-party apps arrive.
- **D2. Should the WM take over paste into Arthur's chat line?** Today that would show the trusted view once per
  paste (§2.2). The alternative is that the WM, not Arthur, handles Ctrl+V in Arthur's line, so a paste the owner
  typed needs no confirm. That needs the WM to own part of Arthur's view. **Recommended: keep the confirm in C1-A**,
  and revisit after Seat M's work on Arthur's view.
- **D3. A standing clipboard grant for Arthur?** **Recommended: no.** A standing read of whatever is copied next is
  much wider than a standing read of one file.
- **D4. A notice before pasting Arthur-sourced text into the terminal?** **Recommended: yes, in T-paste**: a WM line
  saying "Pasting text Arthur copied". It's cheap, and the source tag already exists.

## 9. Which prior-art rules apply

- **Unfamiliar-feature survey:** §6, with licences and dates. No code is vendored.
- **The concurrency pitfall bank:** CP-61, §7.
- **The byte oracle:** §3.
- **Driver trap-mining:** not a driver. The traps in §6 come from the same habit.
