<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 648: E3 editor clipboard host half — Janus review

Reviewed `claude/e3-editor-clip` commit `d79889476` against `71aeed8c9` (one
commit; `neo-editor` and `i18n-core`). The requested dispatch path,
`Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md`, currently
contains Relay 570's Arthur-store task, not this E3 task. This review follows
the E3 scope and return path given in the relay request.

## Checks

- **PASS — key map.** Ctrl+X/C/V map to `Cut`/`Copy`/`Paste`; the existing
  Ctrl+S/Z/Y/A/F/W, navigation, and non-Ctrl key cases remain in the table:
  `userland/neo-editor/src/editor_logic.rs:164-185`,
  `userland/neo-editor/src/tests.rs:29-74`.
- **PASS — clipboard effects and empty selections.** With clipboard enabled,
  selected Cut and Copy return `Effect::ClipSet(text)`; Paste returns
  `Effect::ClipGet`. Empty selections produce no effect:
  `userland/neo-editor/src/view.rs:387-389,401-424`,
  `userland/neo-editor/src/tests.rs:982-995,1032-1045`.
- **FAIL — delayed cut can remove text that was not copied.** The pending cut
  stores only byte offsets, then checks only that those offsets still match
  the current selection (`userland/neo-editor/src/view.rs:423,430-443`).
  Concrete input: on `one two\n`, select `two` and press Ctrl+X; before the
  set callback, type `xyz` over that selection, Ctrl+Left, then Ctrl+Shift+Right
  to select `xyz` at the same offsets 4..7. Calling `clip_set_done(0)` removes
  `xyz`, although the WM received `two`. A temporary host probe reproduced
  this (`one xyz\n` became `one \n`). The pending cut needs to retain and
  validate the copied selection contents, or otherwise identify the exact
  selection/document state it copied.
- **PASS — ordinary cut completion and refusal.** A successful callback cuts
  as one undo step; a refused set changes no text; moving to a different
  selection before completion skips the cut:
  `userland/neo-editor/src/view.rs:427-449`,
  `userland/neo-editor/src/tests.rs:997-1030`.
- **PASS — paste path and caps.** Successful get data is UTF-8 checked and
  passed through `Document::try_paste`, which normalizes CRLF and enforces the
  4 MiB document cap as one edit:
  `userland/neo-editor/src/view.rs:452-461,464-501`,
  `userland/neo-edit-core/src/document.rs:293-297`.
  KAT coverage includes undo, CRLF, refusal, and the file cap:
  `userland/neo-editor/src/tests.rs:1032-1061,1078-1102`.
- **PASS — copy size cap and refusal catalog.** Copy rejects selections above
  65,536 bytes before emitting an effect; the new empty, too-large, and
  unavailable messages map to the three catalog rows:
  `userland/neo-editor/src/view.rs:416-421`,
  `userland/neo-editor/src/editor_logic.rs:343-350,367-430`,
  `userland/i18n-core/fixtures/en-editor.txt:20-22`.
- **PASS — read-only behavior.** Copy remains available; Cut and Paste call
  the read-only edit guard and return no effect:
  `userland/neo-editor/src/view.rs:404-411,452-461`,
  `userland/neo-editor/src/tests.rs:1064-1076`.
- **PASS — clipboard-off default and worker pass-through.** The editor
  initializes the switch to false and the Ctrl+X/C/V tests pin the previous
  `ClipboardLater` behavior. `neo-worker` has no changes in the reviewed
  commit; its existing `other => other` arm passes effects through:
  `userland/neo-editor/src/view.rs:156-169,395-399`,
  `userland/neo-editor/src/tests.rs:971-980`,
  `userland/neo-worker/src/editor_app.rs:354-365`.
- **PASS — mutation KATs.** Applied each documented mutation independently;
  all five failed their named KAT: E1 early cut and E2 dropped selection guard
  and E3 cut on refusal failed
  `a_cut_removes_its_text_only_once_the_wm_has_it`; E4 read-only paste bypass
  failed `a_read_only_view_copies_but_neither_cuts_nor_pastes`; E5 copy-cap
  bypass failed `the_caps_hold_on_copy_and_on_paste`.
  The mutation/KAT map is documented at
  `userland/neo-editor/src/tests.rs:947-957`.
- **PASS — no unrelated key-map KAT weakening.** The three old shared
  Clipboard expectations became the corresponding distinct commands; the
  surrounding key-map vectors remain, and clipboard behavior has dedicated
  KATs: `userland/neo-editor/src/tests.rs:29-74,945-1102`.

## Verification

- `cargo test -p neo-editor`: 38 passed.
- `cargo test -p i18n-core --features editor`: 12 passed, 3 ignored.
- `cargo check -p neo-worker`: passed.
- `git diff --check 71aeed8c9 d79889476`: passed.
- A temporary host probe confirmed the delayed-cut content mismatch above;
  it was removed after the check.
