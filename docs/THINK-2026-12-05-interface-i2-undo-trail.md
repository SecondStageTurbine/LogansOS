<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK addendum: I2, the undo trail you drag back along (OT-127)

An addendum to `docs/THINK-2026-12-04-interface-gap-and-ladder.md` (§2, rung I2). J.c. answered Q2 with **A**:
undo is a timeline you drag back along. Seat L owns the undo records and the `undo` operation
(`docs/THINK-2026-12-04-arthur-acts.md` §4b). This note says how the trail looks and moves, and what I2 needs from
Seat L. Design only; no code.

## 1. What J.c. sees

**The trail is already there.** Since I0, every Workfield has a row of beads under it, one per step of its turn
(asked, opened, read). I2 gives the steps that can be reversed their own look:
- An **undo-armed** bead is drawn with the warm undo shadow: a file Arthur changed or created that can still be put
  back.
- A **used** bead (already undone) is drawn hollow.
- Steps that change nothing (a read, a listing) stay plain. A consequential act that can't be undone (a payment)
  gets a heavier, plain bead and is never offered for undo.

**Dragging back previews; it changes nothing.** A handle sits at the right end of the trail, at "now".
- Dragging it left, or pressing Left with the trail focused, moves the point one reversible step at a time.
- Each step passed is previewed: its bead dims, and the window that holds that file shows the undo shadow. The
  Workfield's heading gains a line, `Back 2 steps: notes.txt and plan.txt as they were before turn 4`.
- Nothing on disk changes while dragging. Releasing the handle, Esc, or Right back to the end returns to now.

**Enter undoes to that point.** The WM calls Seat L's `undo` for each step after the point, newest first. Each bead
turns hollow as its result comes back, and the trail gets one more bead: `you undid 2 steps`. The owner's explicit
act is the consent (J.c.'s rule), so there is no confirm.

**Not a tree yet.** If Arthur acts again after an undo, the new steps go after the hollow beads. I2 doesn't redo.
Loro and undo-tree keep the branch; I2 keeps the record of it in the trail, and a redo can come later.

## 2. How it's built (CPU, userland, no kernel change)

- **Data:** `arthur-view-core`'s undo entries (kind 3, outcome available or used), each with its turn and log
  sequence. A step is reversible when there's an undo entry with outcome available whose `log_seq` matches the
  action's. The trail is ordered by log sequence, not by wall clock.
- **Scene:** a pure `undo_trail` module in `neo-atrium`: the beads' states, the handle's position, and the preview
  set (the steps after the point). It's host-testable like the I0 Workfield, with KATs for the geometry, the
  stepping, the preview set and the words.
- **WM:** while scrubbing, the trail takes the keyboard (Left, Right, Enter, Esc) and the pointer drags the handle.
  On Enter it calls `undo` newest first, stops at the first failure, and draws each result as it comes.

## 3. What I2 needs from Seat L

1. **`undo(log_seq) -> Undone | Gone | Failed(errno)`**, performed and logged by the WM (`Undone`, kind 9 in NAL1).
   `Gone` means the entry was already used, or its copy is missing.
2. **Ordering:** undoing an older step while a newer step on the same file is still in place must be refused
   (`Failed`), or the file would jump to an older state behind the newer change. The trail never asks for that,
   because it always undoes newest first, but the operation should guard it too.
3. **The undo store on the desktop:** WM-owned `.system/undo/` (§4b), so Arthur can't forge or erase its own trail.
   I2 waits for it (A1).
4. **Consequential acts:** an act that can't be undone has no undo entry. The view model's action kind tells I2 to
   draw it heavier.

## 4. Rungs and gate

| Rung | What | Depends on | Gate | Kill-switch |
|---|---|---|---|---|
| **I2a** | `neo-atrium::undo_trail`, its KATs and a picture | I0 (landed) | Host KATs (quick tier) | Feature `undo-trail`; off: no code |
| **I2b** | The WM's scrub, preview and `undo` calls | I2a; Seat L's undo store and `undo` (A1) | `desktop_undo_boot`: Arthur edits a file through the picker, the owner drags back one step (the screendump shows the preview and the file still changed on disk), presses Enter, and the file is restored. The log shows kind 9 and the bead is hollow | Feature `desktop-undo-trail`; off: `desktop_workfield_boot` unchanged |

I2a can start now, since it needs nothing from Seat L beyond the view model already on `main`.

## 5. Prior art

The interface THINK's §5.5 covers it: vundo and undo-tree (Emacs, GPL, concept only), Loro and Automerge (MIT,
checkout as preview), and the Photoshop and Figma history panels (named steps, scrub to preview). What we take is
design only:
- preview while scrubbing, commit on an explicit act (Photoshop's history panel);
- never lose a branch (undo-tree), recorded in the trail rather than as a tree, for now.

No code is borrowed.

## 6. Open question for the PM

Should the trail's scrub reach back across turns, or only within one Workfield's turn? I recommend **within one
Workfield**: each intent's trail is its own, which matches J.c.'s Q1 (a Workfield is one intent and what it
touched). An owner who wants to go further back opens an older Workfield from the Spine and drags there.
