<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 651: e3 editor clip narrow re-check (Janus)

PASS — the relay-648 regression is fixed in `claude/e3-editor-clip` commit `32a5c126d` over `d79889476`.

`pending_cut` now retains both the original byte range and copied text (`userland/neo-editor/src/view.rs:427`). `clip_set_done` cuts only on successful clipboard storage and when both the current selection range and selected text match (`userland/neo-editor/src/view.rs:434-446`).

Every key event clears the pending cut before any handling (`userland/neo-editor/src/view.rs:292-295`); every pointer event does the same before refusal/prompt/phase handling (`userland/neo-editor/src/view.rs:646-651`). Thus a click cancels even when that pointer phase does not itself move the selection. Other public editor methods between Ctrl+X and the callback (`save_done`, time/reduced-motion setters, wheel, render, and read-only accessors) do not change the selection. The only selection-changing editor paths are key and pointer handling, and both cancel first. The callback consumes the pending cut with `take()`, so it cannot be replayed.

The `a_cut_never_removes_text_it_did_not_copy` KAT exercises changed text, same text retyped and reselected, and a click before the answer (`userland/neo-editor/src/tests.rs:1044-1079`). E6 (both input cancellation and text guard removed) and E7 (cancellation removed while the text guard remains) are documented as failing that KAT (`userland/neo-editor/src/tests.rs:958-966`). The text guard alone is a recorded backstop; input cancellation currently makes a between-callback selection change unreachable through the public API.
