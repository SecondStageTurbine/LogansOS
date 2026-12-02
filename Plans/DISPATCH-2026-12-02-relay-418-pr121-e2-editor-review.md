<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 418: Jarvis, a code review of E2, the editor app (#121)

**MODEL** GPT-6-Luna, **EFFORT** high.
Why: it's contained userland code (one new app, the WM's client table and a launch line), with no SMP core and no new
syscall. The kernel change is test-only features.

- **Head:** `cb7ba3a5` on `claude/e2-editor-app`. Its PR run is green on all four shards.
- **Dispatch:** `Plans/DISPATCH-2026-12-02-e2-editor-app.md`. **Design:** `docs/THINK-2026-10-29-ot67-editor.md`
  (§2–§5, §7's E2 row, §8's D1–D7) and `docs/THINK-2026-10-29-ot88-app-model.md` (§2.3, §2.4, §4.3).
- **J.c.'s decisions that bind it:** D6, a handle without WRITE opens as a read-only view and Save is unavailable;
  D7, an edit that would take the file past 4 MiB is refused whole, checked against the serialized size (CRLF and
  BOM included) before the document changes.

Answer each item pass or fail with the enforcing `file:line`. Give a concrete input (keys, file bytes, handle rights)
for any fail.

1. **D7 in `neo-edit-core`** (`Document::check_cap`, `try_type_text`, `try_paste`):
   - [ ] The size compared is the serialized size: a CR per line end in a CRLF file, plus the BOM.
   - [ ] The check runs before the document changes; a refused edit leaves text, selection and undo history unchanged.
   - [ ] Every path that grows the document goes through the check (typing, paste, Enter, Tab, undo of a delete).
   - [ ] The app uses this one check; there is no second copy in `neo-editor`.
2. **D6** (`editor_logic.rs`, `view.rs`):
   - [ ] The decision comes from the handle's rights, not from the file name or a flag the app sets itself.
   - [ ] In a read-only view every edit is refused, and Save never reaches W1.
3. **Saving** (`neo-worker` `editor-app`):
   - [ ] Every save goes through `SYS_FILE_REPLACE`; there is no `ftruncate` plus `write` path anywhere.
   - [ ] A failed save leaves the document marked unsaved and says so on the status line.
   - [ ] The close prompt's three answers do what they say: Cancel keeps the window, Don't save writes nothing, Save
     closes only if the save worked.
4. **The lent file** (`neo-init` `atrium-editor`, `apps::lend_editor_file`, `editor_launch.rs`):
   - [ ] The editor holds only the lent handle: no directory capability, and the scenario's root-form open is refused.
   - [ ] Every lend step is a try-only call with a deadline, so the WM never parks (CP-57); a lend that isn't taken
     leaves the editor with no file and no leaked handle.
   - [ ] A failed connect closes the stashed handle (CP-55).
5. **Opening:** a non-text file is refused with "This isn't a text file" (§3.4), and a file over the cap is handled
   as §3.3 says.
6. **The kill-switch:** with the `neo-editor` module off, the product image's userland binaries are byte-identical to
   `main`, as the PR body claims. Check the method (`-Zlocation-detail=none`, stripped compare) proves that.
7. **The byte oracle:** the scenarios' expected file bytes, the screendump hash and the layout constants are computed
   in xtask independently of the drawing code.
8. **Was anything weakened?** (CLAUDE.md, 2026-12-02): does this PR weaken any test, budget, timeout or guard? The PR
   adds a heap floor for the test kernels; check that it's a floor for the new features only and is stated. Weakening
   the PR body states and explains is a pass; silent weakening is a fail.
9. **The prior-art section** the build needed is present (the THINK §6 survey; the PR says nothing new is borrowed),
   and the concurrency table's claims hold.

**RETURN:** `Plans/RETURN-2026-12-02-pr121-review-jarvis.md` on `codex/pr121-review-jarvis`. Commit it and push it.
