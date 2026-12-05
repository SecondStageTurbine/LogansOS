<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 494 — #155 round-3 re-check — Chad

Reviewed **`86d09cc99dcae11737ef841f1b4f0d7089415585`** in a detached
worktree, including the stated `007c9706..86d09cc9` fix range and the
Arthur/catalog changes in `007c9706` itself. Scope: my round-2 findings in
`Plans/RETURN-2026-12-05-pr155-recheck-chad.md`, as requested by Section 494.
This RETURN is on `codex/pr155-round3-chad`, based on fetched `origin/main`
`11db94e085bd4c0c506d2976fc77976eaace340e`. Source references below are at
the reviewed head.

**Verdict: PASS within the dispatch's names-based reopen rule.** The remaining
same-name replacement limitation and the host test's scope are explicit below.

## 1. Reopen after Files' own create — PASS

`userland/neo-worker/src/files_app.rs:899` records each successful create's
folder path and name. On an own-create reopen, `:776` takes the creates for
that folder, and `:784` builds the expected names from the handle's previous
complete listing plus those creates. Each decoded name is accumulated at
`:830`; at end of listing, `:808` calls
`files_core::fs::same_after_own_creates` and `:812` marks a mismatch changed.
The comparator at `userland/files-core/src/fs.rs:232` compares sorted names
against the deduplicated union, without depending on enumeration order.
`userland/files-core/src/files.rs:300` reads through the terminating batch.

The notice reaches the window before painting through
`userland/neo-worker/src/files_app.rs:259` and `:343`;
`userland/neo-files/src/window.rs:150` installs `FilesFolderChanged`, replacing
the normal paste answer. The ordinary external-stale reopen still marks
changed at `files_app.rs:798`.

My prior concrete input is covered: start with empty `/Documents/a`, paste
`notes.txt`, then another process renames `a` to `saved` and creates a new
`a` containing `other.txt` before the listing. Expected `[notes.txt]` differs
from actual `[other.txt]`, so the listing reports the change. The host case
`userland/files-core/src/tests.rs:1613` checks that comparison at `:1634`,
plus extra names, missing old names, missing copy, ordering and overlapping
names. Temporarily making the comparison always accept caused that test to
fail at `:1634`, exit 101; restored afterward.

**An interleaving can still bind a replaced folder silently:** after the paste,
rename `a` away and make a new `a` containing exactly `notes.txt`, with different
contents, size or kind. The names compare equal. Likewise, replacing an old
entry while preserving its name is invisible to this predicate. This is the
names-only limitation documented at `userland/files-core/src/fs.rs:229`, and
is permitted by the dispatch's explicit condition; it is not proof of folder
identity. I found no bypass of the completed-listing name comparison in the
own-create reopen path.

The host leg exercises the shared comparison with the interleaving's resulting
name sets. It does **not** schedule another process, execute the syscall adapter,
or verify the notice wiring by itself. That wiring was checked by source read.
The existing on-target positive paste witness still requires `Pasted.` at
`tools/xtask/src/main.rs:27237`, so a false notice would fail that leg.

## 2. Arthur's catalog replies and byte-string scan — PASS

`userland/neo-arthur/src/main.rs:1594` uses `ArthurFilesOpened`, and `:1600`
uses `ArthurFilesRefused`. Both catalog rows have English and Spanish at
`userland/i18n-core/src/lib.rs:366` and `:367`. Both-language completeness is
enforced by `userland/i18n-core/src/tests.rs:28`. Arthur explicitly selects
`Lang::En`: runtime session-language delivery is still absent, as the existing
`SetupBodyLanguageArthur` row at `lib.rs:200` and the new comment at
`neo-arthur/src/main.rs:1589` explain. This passes catalog coverage; it does
not claim Arthur now answers in Spanish at runtime.

`userland/i18n-core/src/stray.rs:44` includes Arthur's source, and `:347`
scans its `open_files` block with byte strings counted by `:253` and `:279`.
Coverage is this intent's block, not all older Arthur replies. Temporarily
restoring `b"I opened Files."` at the success sink made the stray test fail
with that exact literal, exit 101; restored afterward.

## 3. Body and broker comment — PASS

Read the live [PR #155 body](https://github.com/SecondStageTurbine/LogansOS/pull/155)
through GitHub's API; its head matched the full reviewed SHA. The libneo bullet
now says “64-byte request and 56-byte reply”. The independent reply fixture
remains at `tools/atrium-logic-tests/src/lib.rs:1399`, compared in full at
`:1408`; `userland/libneo/src/atrium_protocol.rs:13` fixes reply length at 56.
The scenarios heading now acknowledges two `files-core` changes; the body
identifies the Refused-stat policy and the new own-create comparison.

`userland/neo-init/src/desktop_session.rs:5092` now names the shared name/R/grant
`DISCARD_NS`, the lend's separate `DISCARD_NS`, the handshake's `HANDSHAKE_NS`,
and the pending reply's `REPLY_NS`. These match the shared link at `:5128`,
lend deadline at `:3951`, handshake at `:4270`, and pending-reply bound at
`:3353`. Constants at `:3241`, `:3244`, `:3247` remain 2 s, 5 s and 1 s.

## 4. Copy leg compares both files with the fixture — PASS

`tools/xtask/src/main.rs:27314` extracts both `Documents/gone/notes.txt` and
`Documents/notes.txt`, comparing each byte vector with `EDITOR_NOTES` at
`:27316` and failing on any mismatch. The fixture at `:21065` is the literal
`Hello\r\nworld\r\n`. A different 14-byte copy or a changed source no longer
passes merely because its size is right. The prior tree/size checks at
`:27288` remain in place.

## 5. Nothing weakened — PASS within this re-check

Read the round-3 commits, including `007c9706`. No existing assertion, runtime
deadline or broker guard is relaxed. The own-create reopen gains a comparison;
the copy leg retains its old checks and gains content checks. The stray scan
retains all 19 existing sources (`userland/i18n-core/src/stray.rs:307`) and adds
Arthur's byte-aware block. Its new allowed strings are reserved volume names
and the two serial log tags, not the visible replies (`:83`).
The scenario count correction at `tools/xtask/src/main.rs:1403` makes the array
length 62 after the rebase; it removes no scenario. The split-F2 dialog witness
at `:27232`, replacement notice at `:27251`, and full reply-byte oracle at
`tools/atrium-logic-tests/src/lib.rs:1408` remain. Janus's security findings
are outside this RETURN's review scope.

## Validation

- At the exact head, ran `cargo test -p neo-files -p files-core -p atrium-logic-tests -p i18n-core --features i18n-core/files`:
  **10 + 48 + 171 + 13 passed**, 3 intentional i18n fixture/report tests ignored.
- The two temporary negative checks above failed for the expected assertions.
  Restored their source files and reran the host suite; no source edits remain.
- No local QEMU or full-tier rerun. As the dispatch directs, the PM checks the
  running full tier before landing. This RETURN makes no claim about its result.
- Known paths and symbols sufficed; no semantic discovery query was needed.
  Only this RETURN is committed.
