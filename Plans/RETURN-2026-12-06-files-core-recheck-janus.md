<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 602, Files core narrow re-check — Janus

**Item 1 CLOSED. Item 2 OPEN for the new error KAT's coverage gap.**
The original mixed-paste failure is fixed; the error-preservation code is
correct, but the added failed-paste KAT does not exercise that code.

Read the requested dispatch verbatim from fetched `origin/main`:
`Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md`.
Its Arthur branch/RETURN names differ from this relay's explicit names;
used relay 602's `codex/files-core-recheck-janus` and this RETURN path.
RETURN branch base: `5eb155907609c431706e58caff6d24fc1bb849c2`.
Reviewed `claude/files-core-handle-model` at
`6e8728c8ec8b427ef92c3f4a4475c71d7ddf9987` in a detached worktree,
focusing on the last commit's two-file fix and relay 591 FAILs 1 and 2.
All source references below are at that reviewed head. Items 3–5 were not
re-reviewed.

## Findings

1. **CLOSED — note priority / stale reopen.**
   `userland/files-core/src/files.rs:324-350` still reopens once, maps a
   failed open to `Stale`, and compares the reopened names with the prior
   listing plus Files' own creates. An unexplained listing now replaces
   `FilesPasted` (or an absent note) with `FilesFolderChanged`; an error
   note does not match the replacement guard. The successful own-create
   KAT stays silent apart from `FilesPasted` at
   `userland/files-core/src/tests.rs:1677-1690`. The mixed-paste KAT now
   expects `FilesFolderChanged`, checks both apps' names and the copied
   bytes, then checks a silent refresh at `:1694-1713`.

2. **OPEN — new error KAT does not reach stale-reopen note priority.**
   `userland/files-core/src/tests.rs:1774-1786` adds an outside file and
   fails `Replace`, but the subsequent successful cleanup unlink makes
   the acting folder handle current: `files.rs:755-779` calls
   `fake.rs:390-415`, whose `seen_now(dir)` absorbs the outside generation
   too. Consequently the final listing does not return `Stale`, and the
   new KAT never reaches `files.rs:344-350`.

   Concrete reproduction: in the reviewed code, replace the entire
   `if !own && matches!(...)` condition at `files.rs:344-348` with
   `if !own`, then run
   `cargo test --manifest-path userland/files-core/Cargo.toml a_failed_paste_keeps_its_error_over_a_folder_change`.
   **It still passes (1/1)** even though this mutation would overwrite an
   error whenever an unexplained stale reopen occurs.

   A minimal coverage repair is to add
   `files.fs_mut().fail_next(Op::Readdir, FsError::Stale);` after the
   failed-Replace injection at `tests.rs:1778`, ensuring the final relist
   actually takes the reopened-listing path. In a disposable experiment,
   that strengthened KAT passes the reviewed code and fails the
   unconditional-overwrite mutation with actual `FilesFolderChanged`
   versus expected `FilesErrNoSpace`. This is a test gap, not an observed
   production error-priority failure. No repair was committed here.

   The original item 2 mixed-paste expectation defect is closed at
   `tests.rs:1703-1705`. The fake's generation rule remains at
   `fake.rs:152-185,329-339,528-545`; removing stale reopen still fails
   existing KATs as required.

## Executed validation

- Unmodified reviewed head:
  `cargo test --manifest-path userland/files-core/Cargo.toml` — **55 passed**.
- Restore the old `!own && self.note.is_none()` guard — mixed-paste KAT
  **fails**, actual `FilesPasted`, expected `FilesFolderChanged`.
- Replace the guard with `if !own` — the new failed-paste KAT incorrectly
  **passes**, confirming the coverage gap above.
- Add forced `Readdir` stale to that KAT — **passes** with the reviewed
  guard and **fails** with unconditional overwrite.
- Remove the stale reopen arm, propagating `Stale` — **13/55 KATs fail**,
  including own-paste, mixed-paste, and editor-save cases.
- All disposable mutations were restored; the reviewed worktree is clean
  at `6e8728c8ec8b427ef92c3f4a4475c71d7ddf9987`.
- RAG health `http://127.0.0.1:8404/health`: connection refused. Used direct
  source reads and exact searches. No QEMU run for this narrow re-check.
