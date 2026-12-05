<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 490 — #155 code and wording re-check — Chad

Reviewed **`68bf337cb2bbf074afd9530f2c4a9fc4892d34e2`**, using a detached
worktree of that exact commit. Compared the prior reviewed `c0f7c107` and
the rebased review-fix commits, including `c6958dc35` and `68bf337cb`.
This RETURN is on `codex/pr155-recheck-chad`, based on fetched `origin/main`
`448f9038f`. All source references below are at the reviewed head.

**Verdict: FAIL / changes requested.** The ordinary stale-folder replacement,
failed-lend reply, missing oracles and five wording rows have been addressed.
The dispatch's unqualified P1 condition still has the expressly documented
own-create exception. The PR body also retains two incorrect claims, and the
previous Arthur localization observation remains unresolved.

## 1. Each previous finding fixed, with its test — FAIL overall

### P1, reopened-folder notification — FAIL for the full condition

**PASS for the originally demonstrated out-of-front replacement.**
`userland/neo-worker/src/files_app.rs:765` reopens an externally stale folder
once and sets `changed` at `:774`. The turn consumes it at `:259`, before
painting, and the input path consumes it at `:343`.
`userland/neo-files/src/window.rs:150` installs `FilesFolderChanged`.
The replacement scenario requires `other.txt` and the notice in order at
`tools/xtask/src/main.rs:27069`, and checks every logged replacement view for
the notice at `:27094`. A missing notice fails at `:27098`.

**FAIL for a reopen following Files' own create.**
`userland/neo-worker/src/files_app.rs:749` proactively reopens when the create
counter advanced, installs the new handle at `:762`, and never sets `changed`.
The later readdir therefore sees the fresh replacement, not the old stale
handle. A create counter proves that Files changed something; it does not
prove that another process has not also replaced the directory.

Concrete input: copy a file, enter `/Documents/a`, and paste. After the create
and replace complete, but before the ensuing listing, another process renames
`a` to `saved`, creates a new `a`, and adds `a/other.txt`. The create increments
the counter at `files_app.rs:863`; paste relists through
`userland/files-core/src/files.rs:632`. The own-create branch binds the new
`a` silently and displays `other.txt`, potentially with the ordinary paste
message. This is a schedulable cross-process interleaving, even within one
Files turn. The current replacement scenario does not interleave with paste.

The PR body openly records this residual, but the dispatch accepts a read-only
model-file residual, not this exception to P1. Either notify for this reopen
as well and add its discriminator, or obtain an explicit scope ruling. No
stable inode identity mechanism is required merely to report uncertainty.

### P2, failed lend answers failure — PASS

`userland/neo-init/src/desktop_session.rs:3854` clears `EDITOR_LENT` for each
lend, `:3900` closes the local file on either result, and `:3901` records the
actual result. The broker unconditionally cleans remaining staged state at
`:5141`, then passes the open result, lend result and surviving editor/front
state into `open_with_outcome` at `:5150`.
`userland/libneo/src/atrium_launch.rs:461` requires all three for success;
`tools/atrium-logic-tests/src/lib.rs:1918` checks all eight combinations.
The old delayed-editor fault consequently produces 44 even if the handoff
later succeeds. This is a host outcome-table test plus source tracing, not a
new injected on-target timeout test.

### Complete reply-byte oracle — PASS

`tools/atrium-logic-tests/src/lib.rs:1399` lays out all **56** bytes independently,
including header, request id, status, reserved word and identity. `:1408`
compares the encoder's entire output; `:1410` decodes the fixture back to the
expected reply. The prior slice-only gap is closed.

### Hand-worked frame oracles — PASS

`userland/neo-files/src/tests.rs:440` adds both requested frames. It explicitly
expects top 18 for 30 files, selection at y=256..275, column ink and gaps,
and no thirteenth row (`:461`, `:470`, `:484`, `:495`). It then reuses the
pixel buffer for an empty folder and requires no selection or rows, with
footer ink at y=282..301 (`:506`–`:510`). Expectations use literal layout
coordinates rather than another painter invocation as the expected frame.
These are region/layout oracles, not complete glyph-by-glyph image fixtures.

### Five rows, English and Spanish — PASS

Each now states the outcome and an actionable next step, with ordinary owner
language. The busy row also covers the closed-but-reaping editor.

| Row | English | Spanish | Enforcing source |
|---|---|---|---|
| FilesOpenNotAnApp | PASS | PASS | `userland/i18n-core/src/lib.rs:618` |
| FilesOpenRights | PASS | PASS | `userland/i18n-core/src/lib.rs:621` |
| FilesOpenHandle | PASS | PASS | `userland/i18n-core/src/lib.rs:624` |
| FilesOpenRunning | PASS | PASS | `userland/i18n-core/src/lib.rs:627` |
| FilesOpenLaunch | PASS | PASS | `userland/i18n-core/src/lib.rs:630` |

The English fixture and translation notes agree (notes at
`userland/i18n-core/TRANSLATION-NOTES.md:209`). The pinned-table, glyph,
both-language coverage and card-width tests pass; their enforcement starts at
`userland/i18n-core/src/files_tests.rs:25`, `:56`, `:71`, and `:116`.
The scenario expects the new visible refusal text at
`tools/xtask/src/main.rs:27168`, `:27171`, and `:27174`.

### Corrected body claims — FAIL

Read the live [#155 body](https://github.com/SecondStageTurbine/LogansOS/pull/155)
while its head was the exact reviewed SHA. Timeout budgets and kill-switch
qualifications are corrected. Two contradictions remain:

- Under “What's here”, libneo still promises “the hand-laid 64-byte request
  and reply”. Concrete counterexample: encode the existing OPEN_WITH status-41
  fixture; the reply is 56 bytes, enforced by
  `userland/libneo/src/atrium_protocol.rs:13` and the new oracle at
  `tools/atrium-logic-tests/src/lib.rs:1399`. Say “64-byte request and 56-byte
  reply”.
- The heading still says “fixed in the adapter; `files-core` is unchanged”.
  Concrete counterexample: make `stat_at` return Refused for a listed entry.
  `userland/files-core/src/files.rs:316` now skips it, and the added
  `an_entry_the_kernel_refuses_to_stat_is_left_out` test exercises the change.
  The body itself acknowledges this change farther down. Correct the heading.

The source comment at `userland/neo-init/src/desktop_session.rs:4975` also still
says every step uses DISCARD_NS; the actual handshake uses HANDSHAKE_NS at
`:4214`. This is stale documentation, not a weakened runtime deadline.

### Other previous observations — still open

**FAIL, Arthur catalog coverage:** the visible responses remain raw byte strings
at `userland/neo-arthur/src/main.rs:1591` and `:1595`. Concrete input: in a
Spanish session, type `files` in Home and return to Arthur; its new answer is
English outside the catalog. Files' documented English-only runtime does not
explain uncatalogued Arthur output. `userland/i18n-core/src/stray.rs:10`
explicitly skips byte strings, and its scanned Files sources at `:37` do not
include Arthur. The passing drift test cannot establish coverage of this sink.

The previous copy-content observation also persists:
`tools/xtask/src/main.rs:27113` checks the copied file's size only. A 14-byte
wrong copy with valid filesystem hashes passes that assertion. This remains a
coverage observation; the open-with save leg separately compares saved bytes.
The suggested status-43 broker IO-sequence test is likewise not added by these
fixes; this RETURN does not claim the pure outcome table exercises that path.

## 2. First-turn setup after D — PASS

`userland/neo-worker/src/files_app.rs:224` starts with `ui=None` and
`in_front=false`. Only the K branch sets `in_front`, after sending D at `:239`.
It builds the layer and window at `:244`–`:250`, then destructures the option
at `:252`. The event loop's separate guard at `:279` protects every subsequent
layer/window use. M/m notes continue waiting without accessing either object.

A failed layer construction returns 40 at `:247`; a missing option also returns
40, and `userland/neo-worker/src/main.rs:485` passes that result to `sys_exit`.
Paint/commit runs only with initialized objects. A root/listing error is handled
by the existing Files error model rather than an uninitialized window. This
read verifies the explicit fallible setup paths; it does not inject allocator
failure or claim recovery from arbitrary allocation aborts.

## 3. Split F2 still fails without a dialog — PASS

`tools/xtask/src/main.rs:911` sends F2 alone; the next step waits for the exact
`FILES dialog=rename field=|New folder|` prompt before sending the edits.
Missing that line prevents progress and can time out at `:18633`.
Independently, the final witness still requires it at `:27052`, and a missing
line fails the ordered matcher at `:26999`. Thus even early serial closure
cannot turn an absent dialog into a passing witness. Only the stale capture's
step index moves from 9 to 10; the dialog assertion remains.

## 4. Nothing weakened — PASS within this re-check

The inspected feature/fix diff preserves the earlier host assertions and
runtime budgets. The two reply slices become the stronger full fixture;
the granted-handle test now refuses bit 26; the root expectation follows the
PM's Documents ruling. The scenario's ready count changes from one to two
because the added directory-refusal leg deliberately reaches the grant, with
its refusal required at `tools/xtask/src/main.rs:27148` and the exact count
enforced at `:27195`. The new replacement leg adds notice checks. The explicit
Refused-entry listing policy has its new core test. The remaining failures
above concern incomplete promises and existing residual behavior, not a newly
relaxed timeout or removed guard.

## Validation

Executed at the exact reviewed head:

- `cargo test -p neo-files -p files-core -p atrium-logic-tests -p i18n-core --features i18n-core/files`:
  **10 + 46 + 170 + 13 passed**, 3 deliberate i18n reporting/fixture tests
  ignored, no failures.
- Independently read GitHub's API for [run 47429061976](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47429061976):
  completed/success at full SHA `68bf337cb2bbf074afd9530f2c4a9fc4892d34e2`.
  I did not rerun QEMU or the four-shard gate locally.

Known paths and exact symbols sufficed for this re-check; no semantic discovery
query was needed. No implementation files were changed.
