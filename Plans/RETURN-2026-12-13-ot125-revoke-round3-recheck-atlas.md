<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 898 — OT-125 revoke round 3 narrow re-check — Atlas

Reviewed `03a56e64d..be4f91e51`, exactly one commit,
`be4f91e51ac37145d748f888659996063812732c`, on
`claude/ot125-a0b2-check4`. Read the standing dispatch, relay 898 queue line,
and relay 893 RETURN. Line numbers refer to the reviewed commit.

**Overall: OPEN.** The original drain-only false completion is repaired.
The new cap-less obligation is still conflated with an obligation on a later
live cap, and automatic completion can leave its cap-less counterpart behind.

| Item | Verdict |
|---|---|
| F1 — verified absence and cap-less mark lifetime/identity | **OPEN**, two sequences below |
| 2 — early-failure scenario and old-logic discriminator | **CLOSED on source review** |
| 7 — section 1a corrections and pitfall rows | **CLOSED** for the requested amendments |
| 4 — justification for skipping crash/control reruns | **OPEN**: the control reaches the changed callback |
| 5 — other relay-893 closures | **CLOSED** within their original scope; new mark-lifecycle defects are under F1 |

## F1 — OPEN

The original completion defect is closed. At
`userland/neo-init/src/desktop_session/permission.rs:440`, every automatic
pending-grant completion calls `hand::record_lacks`. At `permission.rs:1506`
that helper drains unless the prior removal was durable, then performs a checked
read and requires absence/no match. Failed drain/read or a matching entry logs
incomplete and inserts `NO_CAP` (`permission.rs:441`). `clear_cap` frees the
live slot before its callback (`permission.rs:389`), so conversion itself has
room. The view enumerates and deduplicates these marks at `permission.rs:1475`.
The hand path still verifies durable absence at `permission.rs:1723` before
its own successful completion; its `except` bypass is therefore justified.
No production completion path found that substitutes a drain for the re-read.
The deliberately dishonest record-control branch remains test-only
(`permission.rs:1576`).

However, the new fallback at `permission.rs:1682` throws away whether a hit
identified the current cap or `NO_CAP`. Both become `Record::Match` when the
record lacks the entry (`permission.rs:1708`), and the planner can consequently
take a later cap. The sentinel is not passed directly to `sys_revoke`; the
problem is semantic association with the current real cap.

**F1a: an incomplete standing row can take a later independent Once grant.**

1. Revoke a standing read grant P while its cap is lent. The replacement
   reaches rename but its fsync fails (`login.rs:369`, in the same desktop-session
   directory); the cache lacks P and the cap has a non-durable mark
   (`permission.rs:1728`).
2. DONE takes that cap, but its drain fails. Completion retains `(NO_CAP,P,read)`
   (`permission.rs:440`). The cap that was owed no longer exists.
3. Storage recovers. A fresh request for P opens the picker because the record
   lacks P; the owner grants Once. That creates a distinct live grant H
   (`permission.rs:941`, `:993`, `:1029`), without clearing the old cap-less mark.
4. Retry the old standing row. The cap-less fallback changes `NoMatch` into
   `Match`. `userland/arthur-view-core/src/revoke.rs:49` matches H by path/rights,
   and its Match branch at `revoke.rs:93` requests H's revoke. The WM takes H
   at `permission.rs:1743`, despite this being a retry of the old, now cap-less
   standing obligation. The planner's ordinary absent-entry branch explicitly
   preserves a later picked grant (`revoke.rs:86`); the fallback defeats it.

Keep record-only obligations distinct from marks naming the currently lent cap.
A record-only hit must not manufacture evidence that a new Once cap came from
the removed standing entry. Add the above sequence to the regression coverage.

**F1b: a completed grant can retain a row and be logged revoked twice.**

1. Use the new early-failure sequence: the old entry remains, DONE takes its cap,
   and `(NO_CAP,P,rights)` is retained.
2. Before retrying, request P again. Its still-standing entry lends a new cap H.
3. Retry that standing row. Removal succeeds, but the cap revoke is refused.
   `permission.rs:1762` inserts `(H,P,rights,true)` without removing the existing
   cap-less mark. With spare capacity, both marks now exist.
4. DONE successfully takes H. `clear_cap(H)` visits only H's mark
   (`permission.rs:387`); absence is verified and `GrantRevoked` is appended
   (`permission.rs:447`). Nothing here clears `(NO_CAP,P,rights)`.
5. Reopen: the old cap-less mark still supplies a standing row. Retry it with
   no cap and no entry. The fallback again supplies `Record::Match`, yielding
   `Revoked`, clearing the sentinel mark at `permission.rs:1778` and appending
   a second `GrantRevoked` at `permission.rs:1785`.

Automatic verified completion needs to settle the corresponding record-only
obligation too, or the transition to a new live obligation must merge them.
The new scenario never creates this overlapping pair.

Capacity note: a cap-less hit also bypasses the full-table guard
(`permission.rs:1691`), although adding the later H mark needs another slot
(`permission.rs:1762`). The old proof that admission guarantees this insertion
has room no longer applies. A full table of cap-less obligations is retryable,
but the live/cap-less transition needs an explicit capacity invariant.

## 2 — CLOSED on source review

`tools/xtask/src/login_scenarios.rs:681` implements the requested sequence:
select write, fail its hand revoke, close, wait for DONE, reopen both standing
rows, retry write. `userland/neo-init/src/desktop_session/login.rs:307` injects
the first write failure before unlink; the early feature excludes the usual
post-rename injection at `login.rs:357`.

The oracle at `login_scenarios.rs:2918` requires the write failure, successful
held read, incomplete write log, DONE with `revoked=1`, exactly two standing
rows on reopening, and successful removal/revoke on retry. At `:2958` it
rejects `grant revoked pending` and the unmarked/unlogged diagnostics; at
`:2971` it counts exactly one write `GrantRevoked` and rejects a read revoke.
Restoring the old callback produces `grant revoked pending` at DONE instead
of the required incomplete line and adds a premature revoke event. Thus the
scenario discriminates the old implementation by source analysis. It does
not cover a later grant or overlapping sentinel/live marks (F1a/F1b).

## 7 — CLOSED for the requested amendments

`docs/THINK-2026-12-04-arthur-acts-A0b2.md:100` adds Busy and separates
pre-unlink failure from the uncertain post-rename-fsync outcome. The latter
correctly stops promising that a failed return means the old record remains.
At `:179` the note explains why a drain is insufficient and describes the
record-only retry row; completion case 4 at `:200` explicitly requires the
re-read. These correspond to `permission.rs:1506` and `:1777`.

The explicit pitfall rows at `:374` cover CP-12, CP-11, CP-17, CP-53 and CP-87.
The single-WM-thread explanation supports the atomic ordering/publication
N/A entries, and the kernel graph walk is unchanged. The handle-reuse row's
record-step claim holds. These additions close the missing-table and
drain-only documentation findings; they do not establish correct identity
for the new record-only marks. F1a/F1b require follow-up implementation and
discriminators before treating that broader lifecycle as closed.

## 4 — OPEN for the stated non-reachability justification

The five-cut omission is reasonable for this narrow callback change, with a
qualification: `new`, `unlinked`, `undrained` and `renamed` stop before cap
completion (`login.rs:319`, `:338`, `:347`; `permission.rs:1735`). The `revoked`
cut is after `revoke_lent_cap`, not before it (`permission.rs:1753`, `:1772`),
but its successful first attempt has no pending marks, so the new callback
body is not reached. Crash builds exclude the non-crash failures
(`login.rs:357`; `permission.rs:1551`). The second-boot expectations are
unchanged at `tools/xtask/src/login_scenarios.rs:3043`.

The record-control claim does **not** hold. Concrete control sequence:

1. Its first record step fails; subsequent steps return success without
   removing entries (`permission.rs:1576`). The two cap refusals create write
   and read marks (`permission.rs:1557`, `:1762`).
2. Reopening lists the retained read/write entries. The script selects read
   first on the reopened view (`login_scenarios.rs:654`). Its successful hand
   revoke skips only its own read mark via `except` (`permission.rs:432`).
3. The sibling write mark enters the changed callback. The new re-read sees
   the retained write entry and logs **incomplete**, making a cap-less mark;
   the old logic would log **revoked pending**.
4. The script then retries write and clears that cap-less mark. Its later
   request still lends from the retained read entry and misses the picker
   awaited at `login_scenarios.rs:668`.

Thus the original expected control failure still follows on source review,
but the claim that its path does not reach the changed code is false. Correct
the justification and rerun the control to substantiate the changed trace;
this RETURN does not claim a new VM result.

## 5 — CLOSED within the original closures' scope

- 755 item 2: whole-file replacement still requires its returned success and
  checked absence (`permission.rs:1589`, `:1593`); an already absent entry
  still drains (`:1591`). The ordinary failed-fsync discriminator is unchanged
  (`login_scenarios.rs:2759`, `:2818`).
- 755 item 4: exact live mark lookup still includes cap/path/rights
  (`permission.rs:327`), and no mark skips the record step (`:1721`). The
  earlier reused-handle shortcut remains repaired. New record-only identity
  issues are explicitly F1 above.
- M1: pending entries remain standing rows, deduplicated by path/rights
  (`permission.rs:1475`); cap-less entries now survive failed completion too.
- M2: an unmarked new revoke still returns distinct Busy before mutation
  (`permission.rs:1691`). The Busy UI/test files are unchanged by this commit.
  The new capacity-transition caveat is under F1, not a claim that Busy vanished.
- Original item 6: the five cut outcomes and the control's missing-picker
  failure remain supported by source, subject to item 4's corrected reachability
  explanation. No crash mechanism or block-drain implementation changed here.

## Validation and limits

Read the full eight-file diff, relevant callback/mark/planner/record/lending
paths, scenario script and oracle, feature wiring, prior RETURN and pitfall
entries. Ran `git diff --check 03a56e64d be4f91e51`: clean. The failure sequences
above are source traces, not executed reproductions.

Did not run builds, host tests, QEMU, crash cuts, control or mutation tests.
The reviewed commit reports passing early/ordinary/DONE scenarios, an old-logic
mutation failure, xtask tests and workspace clippy; those are Seat L's results,
not independently reproduced here. Semantic search was unavailable; used
direct reads and exact-symbol searches.

Cleanup: no throwaway checkouts/worktrees or build outputs were created; nothing removed, and pre-existing files were left alone.
