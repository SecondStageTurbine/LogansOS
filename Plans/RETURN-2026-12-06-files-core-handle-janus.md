<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 591, Files core handle model — Janus

**Verdict: FAIL items 1 and 2.** The stale reopen works, but an unrelated
change concurrent with Files' paste is hidden behind the “Pasted.” note.

Dispatch read: `Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md`
(used for its read and RAG lines). Reviewed
`b9dd27541679d31b32c99fa35c3f2b7f843bf54c..41294904906a85b1d54f4142aa01bd75a5da8934`
on `claude/files-core-handle-model`: 9 files, +338/-170. Source references
below are at that exact head. The RETURN branch is
`codex/files-core-handle-janus`, based on fetched `origin/main` at
`807fc5637`.

## Checklist

| Item | Result | Evidence at reviewed head |
|---|---|---|
| 1. Stale listing reopens once; only Files' own creates are silent; failed reopen is `Stale` | **FAIL** | `userland/files-core/src/files.rs:324-343` retries one `Stale` by opening the current path, maps any reopen error to `FsError::Stale`, and checks the reopened names against the last listing plus Files' creates. But at `:339-340` the changed-folder note is only set when `self.note` is empty. Concrete input: open `/docs` with `a.txt`, add `b.txt` externally, then paste `src.txt`. The reopened names contain the unrelated `b.txt`, so the change is not explained by Files' create, yet `a_paste_while_another_app_adds_a_file_says_the_folder_changed` asserts `FilesPasted` at `userland/files-core/src/tests.rs:1694-1703`; “This folder changed” is never surfaced. The same lines demonstrate the note-priority bug directly. |
| 2. F0 fake rule, six KATs, removal of reopen fails existing KATs | **FAIL** | `userland/files-core/src/fake.rs:152-185,329-339,528-545` tracks per-path generations, returns `Stale` after changes through another path or file replacement, and advances the acting handle after its own mutations. Six tests were added at `userland/files-core/src/tests.rs:1665-1769`; five assert their named stale outcome, but the mixed-paste case at `:1694-1703` asserts `FilesPasted` rather than “folder changed.” All 54 KATs pass at the reviewed head. In a disposable worktree, I mutated `read_listing` to propagate `Stale` without reopening; 13/54 existing KATs failed, including the own-paste, editor-save, and changed-folder KATs. The reviewed tree was restored after the mutation. |
| 3. E2 reopen reads exactly the saved bytes | **PASS (source/harness)** | `tools/xtask/src/main.rs:978-987` sends Enter on Files' second turn to reopen `notes.txt`. The serial oracle then requires the second editor's ready line to contain `EDITOR_SAVED_1` exactly at `:27647-27651` (including its byte count/hash). The QEMU scenario could not execute here: `cargo neo-test desktop_files_open_with_boot --no-meta` built the scenario, then exhausted retries because `/home/neo/limine` is absent. |
| 4. `MODULE_FILES` is 9 and does not collide with browser 5 | **PASS** | `userland/libneo/src/atrium_launch.rs:41` assigns `MODULE_BROWSER = 5`; `:351` assigns `MODULE_FILES = 9`. The stale THINK entry is corrected at `docs/THINK-2026-10-29-ot88-app-model.md:214-218`; the copied research entry is corrected at `docs/RESEARCH-2026-12-05-mail-news-FINDINGS.md:1141-1144`. |
| 5. Nothing weakened | **PASS** | The `files-core` test diff adds six tests and removes none. Existing xtask checks remain and are extended for the second editor grant, E2 read-back, and third Files turn (`tools/xtask/src/main.rs:27595-27614,27635-27652`). |

## Executed validation

- `cargo test --manifest-path userland/files-core/Cargo.toml` at the reviewed
  head: **PASS**, 54/54.
- Stale-reopen removal mutation in a disposable worktree: **EXPECTED FAIL**,
  13/54 KATs failed. The disposable worktree was restored to `41294904`.
- `cargo neo-test desktop_files_open_with_boot --no-meta`: scenario and user
  binaries built; QEMU execution **NOT RUN**, because `/home/neo/limine` is
  missing after four attempts.
- RAG health at `http://127.0.0.1:8404/health`: connection refused. Review used
  direct source reads and exact searches.
