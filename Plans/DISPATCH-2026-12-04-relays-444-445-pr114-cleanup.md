<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 444-445: #114 (F1a) re-check of the paste cleanup, and the new message's wording (2026-12-04)

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail. Push each RETURN to its named branch.

- **Head:** `33708872` on `claude/f1a-files-core`, a fast-forward on `1f639582`. **Fix range:** `1f639582..33708872`.
- **CI:** push-CI green on all 4 QEMU shards, host, build checks and fuzz (run 47256041670). #114 is host-only, so
  push-CI is its gate.

## Section 444: Janus, a narrow re-check of your relay-438 item 2

**MODEL** GPT-6.1-Sol, **EFFORT** medium.
Why: it re-checks your own finding, on a small fix range.

- **Your last RETURN:** `Plans/RETURN-2026-12-04-pr114-item1-recheck-janus.md`.
- **The PM's ruling:** fix it, don't weaken the claim. Retry the cleanup unlink on `FsError::Retry` a small fixed
  number of times. If it still fails, say so with a new message and relist with the empty file selected.

**Items:**
- [ ] **The retry:**
  - the cleanup unlink is tried at most `UNLINK_TRIES` (3) times, and only while it returns Retry;
  - NotFound counts as removed;
  - any other error stops at once.
- [ ] **The honest outcome:** when the cleanup can't remove the file, the note is `FilesErrPasteLeftEmpty`, and the
  relist selects the empty file. In every other failed-paste case, no destination remains.
- [ ] **Your KAT:** your KAT from relay 438, or its equivalent, now passes with one Retry. The three new KATs each fail
  under the mutation the PR body names (`UNLINK_TRIES = 1`; retrying every error; the old NoSpace error).
- [ ] **The PR body's cleanup claim** matches the code.
- [ ] **Nothing weakened:** the guard flags one `#[ignore]` fixture printer, named in the PR body. Say whether
  ignoring it hides a test.

**RETURN:** `Plans/RETURN-2026-12-04-pr114-cleanup-recheck-janus.md` on `codex/pr114-cleanup-recheck-janus`.

## Section 445: Chad, one new message row, English and Spanish

**MODEL** GPT-5.6-Luna, **EFFORT** medium.
Why: this is a one-row wording check.

`FilesErrPasteLeftEmpty` in `userland/i18n-core/src/lib.rs`:
- EN: "The paste didn't finish. The empty file it left is selected; you can delete it."
- ES: "El pegado no terminó. El archivo vacío que dejó está seleccionado; puedes eliminarlo."

**Items:**
- [ ] **English:** it reads naturally, says what happened and what the user can do, and uses the catalog's terms
  ("paste", "file").
- [ ] **Spanish:** it reads naturally, matches the English, and uses the catalog's terms ("pegado", "archivo"). Check
  that the tú form matches the rest of the Files catalog.
- [ ] **Consistency:** the row also appears in `fixtures/en-files.txt` and `TRANSLATION-NOTES.md`, identically.

If a row fails, give the replacement text.

**RETURN:** `Plans/RETURN-2026-12-04-pr114-left-empty-row-chad.md` on `codex/pr114-left-empty-row-chad`.
