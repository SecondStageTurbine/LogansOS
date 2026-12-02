<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 418 — #121 E2 editor app review

Reviewed `claude/e2-editor-app` at `cb7ba3a5c69e4c2accfae6fc16242eb9b71b2822` against Relay 418 and the E2 design references.

## Findings

1. **D7 in `neo-edit-core` — FAIL overall.**
   - **Pass:** `Document::serialized_len_after` includes the BOM and CRLF expansion, and `check_cap` compares that serialized size (`userland/neo-edit-core/src/document.rs:240-264`). The checked APIs call it before `type_text`/`paste` mutate the buffer (`:268-279`); the KAT covers serialized sizing and refuses edits without changing state (`userland/neo-edit-core/src/tests.rs:785-906`).
   - **Fail:** the public `Document::type_text` and `Document::paste` still mutate without calling the check (`userland/neo-edit-core/src/document.rs:281-294`; mutation is applied at `:326-341`). Concrete input: load a 4 MiB LF file, then call `type_text("x")` (or `paste("x")`); the document becomes 4 MiB + 1. Make these unchecked primitives private or route every public growth API through the cap check.
   - **Pass:** the UI routes typing, Enter and Tab through `try_type_text`, and has no duplicate cap calculation (`userland/neo-editor/src/view.rs:341-358`). Undo restores an earlier state that was within the cap.

2. **D6 — PASS.** The app reads rights from `sys_handle_info` and derives access from those rights (`userland/neo-worker/src/editor_app.rs:382-395`; `userland/neo-editor/src/editor_logic.rs:252-264`). Read-only editing and Save are gated in `view.rs:330-338` and `:370-380`; the worker calls W1 only for an emitted Save effect (`userland/neo-worker/src/editor_app.rs:331-341`).

3. **Saving — PASS.** The worker’s only save operation is `sys_file_replace` (`userland/neo-worker/src/editor_app.rs:331-341`). `save_done` marks saved only on success and sets the status message either way (`userland/neo-editor/src/view.rs:382-392`); `Closer` exits on Don't save, resumes on Cancel, and exits after Save only when it succeeds (`userland/neo-editor/src/editor_logic.rs:403-451`).

4. **The lent file — PASS.** The editor is spawned with the session and name note, not a file or directory capability (`userland/neo-init/src/desktop_session.rs:3630-3661`). Each WM lend step uses `sys_try_send`, `sys_try_recv` or `sys_try_grant` under `atrium_lend::lend` with a deadline (`:3688-3743`). The worker’s root-form open probe is at `userland/neo-worker/src/editor_app.rs:426-446`. Failed connect closes the stashed file handle (`userland/neo-init/src/desktop_session.rs:3920-3927`).

5. **Opening — PASS.** The open/read path rejects files beyond the cap without loading a partial document (`userland/neo-worker/src/editor_app.rs:450-474`); `Document::load` validates the entire byte slice and refuses invalid UTF-8 or NUL (`userland/neo-edit-core/src/format.rs:49-59`). The refusal text is “This isn't a text file.” (`userland/neo-editor/src/editor_logic.rs:280-296`).

6. **Kill-switch — PASS.** The module is feature-gated in `userland/neo-init/Cargo.toml:106-113` and the optional editor dependencies are selected by `editor-app` in `userland/neo-worker/Cargo.toml:27-29,66-75`. The PR body records the requested `-Zlocation-detail=none` build and stripped-binary comparison, with all product userland binaries matching main.

7. **Byte oracle — PASS.** xtask holds its own byte fixtures and expected save bytes (`tools/xtask/src/main.rs:19928-19953` and nearby editor constants), computes its own FNV-1a (`:25643-25674`), and checks captured pixels against independently stated layout expectations (`:25865-25970`).

8. **Weakening — PASS.** The 32 MiB heap floor is limited to the editor refusal scenario and is explained in source (`kernel/src/mm/heap.rs:44-60`). The PR body discloses the two new scenarios’ 300-second timeout and the rationale; it reports no existing test, budget, timeout or guard was weakened.

9. **Prior art and concurrency table — PASS.** The editor survey is present in THINK §6 (`docs/THINK-2026-10-29-ot67-editor.md:395-403`), and no new dependency or copied code is introduced. The PR body includes the requested concurrency table; its try-only lend and bounded client-slot claims match `userland/neo-init/src/desktop_session.rs:3688-3743` and the fixed client table (`:3604-3618`).

## Additional design gap

The required caret blink is absent. THINK §4.2 requires a cursor blink driven by the WM clock (`docs/THINK-2026-10-29-ot67-editor.md:187-191`); `Editor` has no blink timing or visibility state (`userland/neo-editor/src/view.rs:87-110`), and the PR body confirms it is not implemented. This remains an E2 design requirement outside the numbered checks above.

## Review result

Two issues need resolution before this review is clean: close the unchecked public D7 mutation paths, and implement the specified caret blink or explicitly revise the E2 requirement.
