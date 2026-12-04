<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 445 — PR #114 left-empty-row wording (Chad)

Reviewed `33708872` on `claude/f1a-files-core`. This RETURN changes no
implementation files.

1. **PASS — English.** `FilesErrPasteLeftEmpty` reads naturally, says that
   the paste did not finish, identifies the empty file left behind, and tells
   the user they can delete it at `userland/i18n-core/src/lib.rs:611`. It uses
   the catalog's terms "paste" and "file". No replacement is required.

2. **PASS — Spanish.** The translation at
   `userland/i18n-core/src/lib.rs:612` naturally matches the English:
   `El pegado no terminó. El archivo vacío que dejó está seleccionado; puedes
   eliminarlo.` It uses "pegado" and "archivo", and the tú form `puedes`
   matches the Files catalog's informal second-person wording. No replacement
   is required.

3. **PASS — Consistency.** The English row is present identically in
   `userland/i18n-core/fixtures/en-files.txt:44` and
   `userland/i18n-core/TRANSLATION-NOTES.md:205`; the catalog's EN and ES rows
   are at `userland/i18n-core/src/lib.rs:611-612`. No replacement is required.

All Section 445 checks pass; no failure input or corrective wording is
required.
