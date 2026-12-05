<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 535: #186, OT-127 I2a, the undo trail model and drawing (2026-12-05)

**MODEL** GPT-6-Luna, **EFFORT** high. Why: contained userland UI code in one crate; it decides which of Arthur's
steps the owner is offered to undo, so read it as safety-relevant.

Read the code at the stated head, from the repo. Pass or fail per item with `file:line`; a concrete input for any
fail. Push the RETURN to its branch (`git fetch origin && git checkout -B codex/pr186-i2a-jarvis origin/main`).

- **PR / head:** #186, `21223739` on `claude/ot127-i2a-undo-trail` (quick tier).
- **Design:** `docs/THINK-2026-12-05-interface-i2-undo-trail.md` on main. Seat L's answer (for context, not yet in
  code): an undo entry's `log_seq` is the Done record's seq; the later Undone record has its own seq and names the seq
  it undid; `undo(seq)` answers Undone, Gone or Failed, and Failed covers a newer change to the same path or a file
  that no longer matches what Arthur wrote.
- **What it adds:** `neo-atrium` `undo_trail.rs` (beads armed / used / plain in log order; a handle that steps over
  armed beads only or goes where a drag puts it; `plan()` lists the armed beads after the handle newest first;
  `mark_used` takes each result) and the drawing (`BaseScene::set_trail_marks`). 12 KATs. Picture:
  `docs/design/interface-2026-12-04/i2-undo-trail-host.png`.

## Checklist
- [ ] **Only undoable steps are offered:** a bead is armed only for an undo entry whose `log_seq` matches an action and
  that isn't used; an irreversible act is never armed or planned. Name any input that arms a wrong bead.
- [ ] **Order:** `plan()` is newest first and stops at the handle; a failure result stops the rest (per the design).
- [ ] **Selection after change:** if the trail changes while the handle is placed, the plan can't name a step the
  owner didn't preview.
- [ ] **Bounds:** long trails, empty trails, drag positions outside the trail can't overflow or index out of bounds.
- [ ] **Kill-switch:** with the feature off and no marks, the trail is the I0 trail bit for bit (the KAT); setting
  marks damages only that trail's region.
- [ ] KAT expectations are hand-derived; nothing weakened.
**RETURN:** `Plans/RETURN-2026-12-05-pr186-i2a-jarvis.md` on `codex/pr186-i2a-jarvis`.
