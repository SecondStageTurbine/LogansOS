<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 621, editor catalog — Chad

**Verdict: PASS with one Spanish wording suggestion; runtime scenario hashes not verified.** The catalog and editor host checks pass. The requested QEMU desktop scenario could not be built because this environment has no Limine installation.

Reviewed `claude/editor-catalog` at `294e30da6` against `5b9e769`: 9 files, +483/-61. The review used a detached worktree at the reviewed head. The RETURN branch is `codex/editor-catalog-chad`, based on fetched `origin/main`.

## Checklist

| Item | Result | Evidence at reviewed head |
|---|---|---|
| 1. Feature-gated 27-row English/Spanish catalog | **PASS** | `userland/i18n-core/src/lib.rs:651-714` gates `editor` behind `feature = "editor"` and defines the 27 rows. `neo-editor/Cargo.toml:20-22` enables it for the editor. `editor_tests.rs:23-38` checks every row exists in both languages, no lookup falls back, and argument counts agree; `fixtures/en-editor.txt` is pinned at `:41-59`. `cargo test -p i18n-core --features editor`: 12 passed, 0 failed, 3 ignored. `cargo check -p i18n-core --no-default-features`: passed. |
| 2. Every editor UI string comes from the catalog; English remains byte-identical | **PASS at source and host-test level; QEMU hashes unverified** | `editor_logic.rs:17-18, 280-308, 359-394, 491-536` maps refusal, status, find, title and prompt strings through catalog IDs; `view.rs:219-232, 764-795, 901-920` uses the selected language for refusal, status and prompt drawing. User document text and the document name remain data, not UI copy. English defaults to `Lang::En` (`view.rs:155`) and the pinned table exactly preserves the prior English strings (`editor_tests.rs:41-59`; `neo-editor/src/tests.rs:113-121, 134-165, 202-213`). The render KAT returns to the identical English frame after switching to Spanish and back (`tests.rs:894-915`). The desktop scenario gate, which checks scenario frame hashes, did not run: `cargo neo-test desktop_editor_boot` failed image build after four retries because `/home/neo/limine` is missing. Thus no runtime scenario hash comparison is claimed. |
| 3. Both tables complete, no fallback; rows fit where drawn | **PASS** | Table completeness and no-fallback checks are at `i18n-core/src/editor_tests.rs:23-38`. T0 width checks cover refusals, title, every status message, find line, prompt question and all buttons for both languages at `neo-editor/src/tests.rs:829-889`. `cargo test -p neo-editor`: 31 passed, 0 failed. |
| 4. Language changes redraw title, status and open prompt | **PASS** | Language starts at English and `set_lang` changes it and invalidates an open prompt at `neo-editor/src/view.rs:155, 239-247`. Render signatures consume localized title/status text at `:729-740, 810-850`; prompt redraw is gated by `drawn_prompt` at `:803-808`. KATs verify title/status redraw and English round-trip at `tests.rs:894-915`, and the open prompt redraw at `:918-943`. Mutation check removing `self.drawn_prompt = false` made `a_language_change_redraws_an_open_prompt` fail. |
| 5. The two mutation checks fail | **PASS, executed** | Removing the prompt invalidation made `neo-editor`'s `a_language_change_redraws_an_open_prompt` fail (`tests.rs:921-943`). Blanking the Spanish `EditorSaved` entry made `i18n-core`'s `every_editor_id_has_an_entry_in_both_tables_and_none_falls_back` fail (`editor_tests.rs:23-38`). Both mutations were restored in the disposable worktree. |
| 6. Spanish reads naturally | **PASS with one wording recommendation** | The rows are idiomatic overall (`i18n-core/src/lib.rs:665-709`). I would change `EditorHistoryTrimmed` at `:693` from **“Historial de deshacer recortado”** to **“Se redujo el historial de deshacer.”** The current passive phrase reads like a literal translation. |
| 7. Feature off changes nothing | **PASS** | The new module and its tests are compiled only with `editor` (`i18n-core/src/lib.rs:662, 713`); the feature is declared independently at `i18n-core/Cargo.toml:9-14`. `cargo check -p i18n-core --no-default-features` passed. `neo-editor` enables the feature only for its own dependency at `neo-editor/Cargo.toml:20-22`. |
| 8. Existing assertions were retained | **PASS** | The diff adapts existing English assertions to take `Lang::En`; the prior `Message::TooLarge` English assertion is preserved at `neo-editor/src/tests.rs:160-162`; the diff changes it to pass `Lang::En` rather than removing it. The test diff adds KATs and does not remove or relax scenario assertions. |

## Executed validation

- `cargo test -p i18n-core --features editor`: **PASS**, 12 passed, 0 failed, 3 ignored.
- `cargo test -p neo-editor`: **PASS**, 31 passed, 0 failed.
- `cargo check -p i18n-core --no-default-features`: **PASS**.
- `cargo check -p neo-editor`: **PASS**.
- Two targeted mutation checks: **expected failures observed** as described above; mutations restored.
- `cargo neo-test desktop_editor_boot`: **not completed**. The build retried four times and failed because `/home/neo/limine` is absent. No scenario hash result is available from this environment.
- RAG health `http://127.0.0.1:8404/health`: connection refused; discovery used direct reads and exact searches.

The temporary worktree was used for builds and mutation checks; only this RETURN file is changed on the RETURN branch.
