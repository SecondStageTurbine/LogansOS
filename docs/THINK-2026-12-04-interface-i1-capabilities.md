<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK addendum: I1, visible capabilities: the seam, the picker and the confirm (OT-127)

An addendum to `docs/THINK-2026-12-04-interface-gap-and-ladder.md` (§2, rung I1). It updates I1 for three things
that changed after that THINK landed:
- J.c.'s Q5 answer: picking a file is the grant.
- His answers to Seat L: an explicit instruction from the owner is the consent; the vault unlocks at sign-in.
- Seat L's A0a picker (PR #138, `picker-core`).

Design only; no code. Seat L's THINK is `docs/THINK-2026-12-04-arthur-acts.md` (§A0.1 the picker, §A5/§A5.1 the
confirm and its matcher, §4b the seam). This addendum follows that split: **Seat L owns what a grant, a pick, a
revoke and a confirm mean and say; Seat M owns how they look and move**. It asks Seat L for four additions to the
shared view model (§5).

## 1. What J.c. sees

**Every window wears what it holds.** The five `TrustState` materials already exist in `neo-atrium`
(`material.rs:33`); today only *owned* is ever drawn. I1 draws each from real state, never from a client's claim:

| Window state | Material and halo | Where the state comes from |
|---|---|---|
| His own app holding only what he opened | **owned** (solid hairline, corner ticks) | The WM launched it and lent nothing else |
| Arthur's window, or the Lens, holding a cap lent for this request or this turn | **tethered** (dashed hairline and a tether to the grant chip) | Seat L's live lend (§5, addition 1) |
| A file Arthur changed that can still be undone | **undo-armed** (the undo shadow) | Seat L's undo entry, outcome "available" |
| A request the owner cancelled or the kernel refused | **denied** (a broken edge that points at the chip) | The view model's action entry, outcome denied or refused; it lasts for the rest of that turn |
| The browser's page | **untrusted** | The WM's client kind (already in the title band since I0's fix) |

**A grant is a chip on the tether.** In a Workfield, each lent object hangs off the window that holds it as a small
chip: `notes.txt · read · this request`. A standing grant reads `notes.txt · read · whenever`, with a small ring
marking it as kept. The words come from Seat L's mode table (the picker's verbs), never from Arthur.

**One place shows everything Arthur holds.** It's a WM trusted view, *What Arthur holds*, opened with Super+G or by
clicking any chip. In order, it shows:
1. **The vault line, always first:**
   - `Passwords: locked. Sign in to unlock.`
   - `Passwords: unlocked at sign-in, 09:12. Super+L locks them.`
   - `Passwords: not set up.` (Vault Phase B isn't built yet, so this is the line today.)

   It shows the state only, never an item, an origin or a count.
2. **Lent now:** every cap Arthur holds this request or this turn, with its turn's intent.
3. **Whenever:** every standing grant from the record (`.system/arthur-grants.json`), with the turn and date it was
   granted.

**Revoking by hand.** Select a row and press Delete, or use the chip's cut handle. The WM calls Seat L's `revoke()`.
In the same frame, the row reads `cut`, the chip's tether breaks, and the window it fed changes material (tethered →
owned when nothing else is lent). The trail gets a bead: `you revoked notes.txt`. Telling Arthur "stop using my
notes" opens this view with that row selected (Seat L's rule: Arthur can't revoke on the owner's behalf). The owner
presses Delete there himself.

## 2. The picker, drawn (I1b)

Seat L's `picker-core` holds the state and meaning: the mode, the listing, the selection, the standing toggle and
the outcome (`APK1`). The WM's first plain view draws `Picker::rows()`. I1b replaces only how that looks:

- **A glass panel in the middle of the room, the room dimmed behind it.** While it's up, the WM holds the client
  and composites only its own frames (Seat L's trusted-view rule). The dim and the panel come from the WM's own
  scene, so no client can draw a lookalike *over* the room. A client can draw a lookalike inside its own window,
  though. So the panel's mark is its **position and frame**: centred over the dimmed room, outside every client
  rectangle, with the system halo (solid, a double hairline that no client material uses).
- **Its title is the mode's fixed words** (`Mode::title()`): "Choose a file for Arthur to read". The suggestion is
  only the pre-selected row, and the row says so: `notes.txt  (Arthur suggested)`.
- **The listing is rows of glass.** Each row has a file or folder glyph and the name. The selected row is lit, and
  a pointer click on a row maps to the same `Input` as the keys (Up/Down/Pick), so pointer and keyboard can't
  disagree.
- **The standing choice sits under the list,** off by default: `Let Arthur use this whenever it needs to`. When it
  is on, the panel's foot names what that means: "kept until you revoke it in What Arthur holds".
- **The keys are on the panel:** Enter picks, Esc cancels, Space toggles the choice.
- **The pick lands in the Workfield.** On a pick, the panel folds into the chip on the requesting window's tether,
  so the owner sees where the grant went.
- **A lock ends it.** The lock screen outranks the picker: on lock, the panel vanishes and the outcome is Cancelled
  (Seat L's step 7).

## 3. The confirm, drawn for J.c.'s rule (I1c)

J.c. (to Seat L, overnight): an explicit instruction from the owner is the consent. So a consequential act (pay,
send, delete, submit or enroll) runs **without** a confirm when it is exactly what he told Arthur. The WM's matcher
(`§A5.1`, Seat L's, deterministic, no model) shows the confirm only when:
- **(a)** Arthur reached the act on its own;
- **(b)** a material detail differs from what he said;
- **(c)** the instruction didn't come from him on the trusted channel.

Two consequences for the interface:

**3.1 When there's no confirm, the act is still visible.** Honest liveness: an act done on the owner's word gets
its own bead in the Workfield's trail and a line under the heading. The line is drawn from the structured act and
the turn's own words: `Paid $40.00 to Ada · as you said: "pay the $40 invoice to Ada"`. A consequential bead is
drawn heavier than a read bead, so a pay never looks like a read. Where the act is reversible (a delete with undo),
the bead is undo-armed (I2 picks it up).

**3.2 When there is a confirm, it says why, in the matcher's terms.** It is a trusted panel of the picker's kind: the
dimmed room, WM text only, built from the structured request, never from Arthur's words. Its parts, top to bottom:
- **The act, as a field table** (Seat L's material fields per kind): `Pay · Amount $45.00 · To Ada · For invoice
  1043`.
- **What doesn't match, side by side:** `You said $40 · About to pay $45`. Each mismatched field is outlined in
  the denied material. For (a) and (c) there is no "you said" column, and the reason line says why.
- **One reason line, a fixed string per case:**
  - (a) `Arthur reached this on its own while working on "tidy my downloads".`
  - (b) `The amount isn't what you said.` (one line per mismatched field kind)
  - (c) `This didn't start from you: it came from text on a web page.` The source kind comes from the matcher:
    page, file, message or memory.
- **Cancel / Confirm, with Cancel the default.** Enter cancels. Confirming takes Tab to reach Confirm, then Enter, or
  a click on it. A stray Enter can't pay, and Esc always cancels.
- **On Confirm, the act runs and gets its bead, marked as confirmed by hand. On Cancel, the bead is denied.**

The confirm never offers "always": a standing grant never covers a consequential act (Seat L, §4.2).

## 4. What I1 does not do

- It decides nothing about authority. Every grant, revoke and confirm answer goes to Seat L's operation; I1 draws the
  result the WM reports back, so a drawing bug can't grant anything.
- It never reads `.system/` or Arthur's directory itself; it reads the view model.
- It doesn't show vault contents, ever.
- No kernel change.

## 5. What I1 needs from Seat L (four additions to the seam)

The `AVM1` entry (Seat L's THINK §4b) covers actions, grants and undo entries with a turn and a log sequence. I1
needs four more things, all Seat L's to define:

1. **The grant's rights and scope in each entry.** I1 has to say `read · this request` versus `read and change ·
   whenever`, and AVM1 has no rights or scope field (only the action kind). Proposed: `AVM2`, adding `rights` (`u16`,
   the cap rights lent) and `scope` (`u8`: 0 this request, 1 this turn, 2 standing). That is a version bump with its
   own worked example, as §4b says.
2. **Live lends as entries, not only standing grants.** Kind 2 with outcome "active" today means a record entry.
   I1's *Lent now* list and the tethered material need the caps lent for this request or turn too (scope 0 or 1). Each
   leaves the view model when Seat L's code revokes it at DONE or at turn end.
3. **`revoke(entry)` and its result.** It takes the entry the owner selected (by log sequence, or a grant id if Seat
   L prefers) and returns revoked, or not found if the grant was already gone. The WM logs it with turn 0 (a hand
   revoke). I1 draws from the result, not from the request.
4. **The vault's state, as plain data:** `NotSetUp`, `Locked`, or `Unlocked { since_s }` (wall-clock seconds of the
   sign-in). The WM fills it from the vault (or OT-66's login) and updates it on lock, unlock and sign-out. Until
   Phase B exists, the value is always `NotSetUp`.

And one for I1c: **the confirm's view model** is the act kind, the material fields with the said and about-to
values, and the matcher's reason (a, b or c, with the source kind for c). It should be one `no_std` type next to the
matcher, so the panel can be drawn and checked on the host. Seat L owns the strings' meaning; I1c draws them.

## 6. Rungs, gates and order

| Rung | What | Depends on | Gate | Kill-switch |
|---|---|---|---|---|
| **I1a** | The five materials from real state, the chips, *What Arthur holds* with the vault line, hand revoke | I0 (#133), A0a (#138), the view model with additions 1–4 (A0b) | `desktop_caps_boot`, detailed below | Feature `desktop-caps`; off = today's I0 scene (`desktop_workfield_boot` unchanged) |
| **I1b** | The picker drawn as glass | A0a (#138) | `desktop_picker_glass_boot`, detailed below | Feature `desktop-picker-glass`; off = Seat L's plain view, so `login_arthur_permission` and `desktop_product_picker` stay unchanged |
| **I1c** | The confirm and the no-confirm bead | A5's matcher and its view model | Host KATs now; the QEMU scenario arrives with A4b's fixture site | Feature `desktop-confirm-glass`; off = Seat L's plain confirm |

**`desktop_caps_boot` checks:**
1. Arthur asks to read; the scenario picks a file. The Lens or Arthur's window is drawn tethered, with the chip
   reading the file and `read · this request`.
2. After DONE, the material goes back to owned.
3. A standing pick shows `whenever`.
4. Super+G and Delete revoke it. The next read through the old cap is refused by the kernel, and the screendump shows
   the cut row and the owned material.
5. The vault line reads `not set up`.

**`desktop_picker_glass_boot` checks:** Seat L's eight picker steps, on the glass view; a screendump at the panel;
and a pointer click that picks the same file the keys would.

**Every I1 scenario also checks** that the screendump's chip text matches the mode, not Arthur's request (a control:
Arthur suggests `a.txt`, the owner picks `b.txt`, and the chip must say `b.txt`).

**Order.** I1b can start once #138 lands, because it needs nothing new from Seat L. I1a waits for A0b's view model
with the four additions. I1c draws from host fixtures until A5.

**Review.** I1a and I1b sit on the authority path's display, and a wrong drawing could mislead the owner about what
Arthur holds. Security review goes to Muse, as for Claude-authored authority-adjacent code, or to its stand-in when
J.c. is away. The code review goes to Jarvis, the standing reviewer, on GPT-6-Luna, high. I1c's confirm gets a
second, outside reviewer, because it is the last thing between Arthur and a payment.

## 6a. The grants view's acceptance list (PM ruling on relay 1011, 2026-12-13)

The WM's grants view (Super+G opens *What Arthur holds*) was taken out of the combined interface PR: with its list
stubbed empty it tells the owner Arthur holds nothing when he may hold grants, which is false, so it must not land
even behind its feature. It lands only when all four of these hold:

1. **Real data.** The view reads the real grants list and calls the real revoke (Seat L's A0b-2). Order: the combined
   interface PR lands, then Seat L's revoke, then this view.
2. **The secure-attention escape.** While the view is open, the SAK escape (Super+Escape) takes effect exactly as it
   does in the session loop; a plain Escape still only closes the view.
3. **Scenarios** cover: a non-empty list; each of the three revoke results (revoked, already gone, failed closed),
   including a revoke the kernel refuses; stale input queued before the view opens, which must not act in it; and the
   escape chord.
4. **The combined-feature scenario with the spring** (`login_spring_grants`): the view opened over a held Lens bloom
   cuts the spring before it is drawn. Built and passing on `claude/ot127-grants-view` at `53aedbe36`.

## 7. Prior art

The interface THINK's §5.4 survey covers it: the CapDesk powerbox, Qubes' trust frames and Genode's visible
capability edges. Seat L's A0.1 survey covers the picker: macOS security-scoped bookmarks for "whenever", Android
SAF, and the xdg-desktop-portal principle. Two more are worth naming for the confirm, both design only:
- **Apple Pay's sheet:** a system-drawn sheet showing the merchant and the amount, outside the app's window, with a
  deliberate second gesture to pay.
- **Android's `ConfirmationPrompt` (protected confirmation):** a trusted-UI prompt whose text the app supplies, but
  which is shown and signed outside the app.

Both separate *what is about to happen* (system-drawn) from *who asked*, as §3.2 does. Neither shows "you said versus
about to": that comes from J.c.'s rule and is ours. No code is taken.
