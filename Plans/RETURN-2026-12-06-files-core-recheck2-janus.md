<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 617, Files core narrow re-check 2 — Janus

**Relay 602 item 2 CLOSED.** The repaired failed-paste KAT now reaches
the stale-reopen note guard and rejects the `if !own` mutation.

Read the requested dispatch verbatim from fetched `origin/main`:
`Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md`.
Its Arthur branch/RETURN names differ from this relay's explicit names;
used relay 617's `codex/files-core-recheck2-janus` and this RETURN path.
RETURN branch base: `1d6defb26596b2d6d35004cf85103063c0a241a4`.
Reviewed `claude/files-core-handle-model` at
`682fe6ce4ef2b0a29dbc47ac1ed2c436ba3b13b1` in a detached worktree.
Scope is only relay 602 item 2; references below are at that reviewed head.

## Finding

**CLOSED — error-preservation KAT coverage gap.**
`userland/files-core/src/tests.rs:1778` still injects the failed Replace;
`:1783` now injects `fail_next(Op::Readdir, FsError::Stale)` before Paste.
This forces the final listing through `files.rs:325-333`, despite the
cleanup unlink having made the old handle current. The unexplained
outside file reaches the note-priority guard at `files.rs:344-350`.
The KAT requires `FilesErrNoSpace` at `tests.rs:1787`, checks the current
listing at `:1788`, and requires a silent next refresh at `:1790-1791`.

Concrete mutation: replace the entire `if !own && matches!(...)`
condition at `userland/files-core/src/files.rs:344-348` with `if !own`.
The targeted KAT now **fails**, exit **101**, at `tests.rs:1787`:
actual `Some(FilesFolderChanged)`, expected `Some(FilesErrNoSpace)`.
That overwrite is inside the stale-reopen arm, confirming the KAT reaches
the intended guard. Restoring the original guard makes the KAT pass.

`git diff 6e8728c8 682fe6ce4 -- userland/files-core` contains exactly
**5 insertions, 0 deletions**, all in `src/tests.rs`: four comment lines
and the forced Readdir failure. No production code differs in files-core;
the diff excluding `src/tests.rs` is empty. No existing assertion changed.

## Executed validation

- Unmodified reviewed head: `cargo test --manifest-path
  userland/files-core/Cargo.toml` — **55 passed, 0 failed**.
- `if !own` mutation: `cargo test --manifest-path
  userland/files-core/Cargo.toml
  a_failed_paste_keeps_its_error_over_a_folder_change` — **0 passed,
  1 failed**, exit **101**, with the mismatch above.
- Restored original source, reran the targeted KAT — **1 passed**.
- Disposable worktree restored to the reviewed head; `git diff --exit-code`
  passes and `git status --short` is empty. No source changes committed.
- RAG health `http://127.0.0.1:8404/health`: connection refused. Used direct
  source reads and exact searches. No QEMU run for this narrow re-check.
