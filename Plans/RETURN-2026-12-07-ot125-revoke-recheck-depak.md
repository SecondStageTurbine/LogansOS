<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay #736, OT-125 standing-grant revoke re-check (Depak, DeepSeek)

MODEL: DeepSeek, EFFORT: high.
SEAT: Depak
DATE: 2026-12-07
BRANCH: `deepseek/ot125-revoke-recheck-depak`

Reviewed `claude/ot125-a0b2-check4`, `d59b0e445..8d694e406` (commits `8fd6721e9` and
`8d694e406`), against `docs/THINK-2026-12-04-arthur-acts-A0b2.md` §1a and my relay 721
RETURN. Source review plus the host tests; I did not run the QEMU cells. All line numbers
are at `8d694e406` unless said otherwise.

## Verdict

**FAIL — changes required.** Item 1 (F2) is closed and item 3 is closed. Items 2, 4 and
5 are open:

- **Item 2:** the process-crash window I named in 721 F1 is closed, and the table matches
  the code at every *process* stop. But the "made durable" step is not durable across a
  power cut: `replace_whole` fsyncs only `.new`, never the rename. A cut after the rename
  leaves the old record plus `.new`, and `finish_replace` deliberately ignores `.new` when
  the old record is present. The next boot lends the revoked grant.
- **Item 4:** the durable NAL1 record for a failed revoke says `REFUSED_OPEN` (detail 5),
  whose documented meaning is a lend that could not open its path, not a failed revoke.
  Separately, the single pending slot can be overwritten, so a retry can answer
  `NotFound` (row removed, no warning) while the cap is still lent.
- **Item 5:** the THINK lists "a real power cut" as a stated gap, but it is a way to keep
  a revoked grant lending. The pending overwrite is not listed at all.

## 1. F2 — CLOSED

`hand::revoke` now chooses the log's action from the grant being revoked, not the cap
lent now:

- standing grant: `revoke::grant_action(id.rights)` (`permission.rs:1458-1463`);
- this-request grant: the lent cap's action (that cap is the grant);
- `grant_action` maps write -> 3, list -> 2, read -> 1 (`arthur-view-core/src/revoke.rs:106-114`).

**My exact read+write case is correct.** Record has a read entry (`rights` 0x1) and a
write entry (`rights` 0x3) on `/neofs/todo.txt`; a write cap is lent (`rights` 0x3); the
owner selects the **read** row. `id.rights` is 0x1, so the log action is 1 (read), and
`lent_from` is false because 0x3 is not within 0x1 (`revoke.rs:49-61`), so the write cap
is correctly left alone. The record loses only the read entry, and `from_log` shows the
read grant revoked and the write grant active. The host test
`a_revoke_names_the_grant_not_the_cap_lent` (`userland/arthur-view-core/src/tests.rs:562`)
is that history case and passes. The reverse (read cap lent, write row revoked) gives
action 3 and takes the read cap with it.

The QEMU cell exercises the write-row direction (expects `kind=8 action=3`,
`login_scenarios.rs:2665`); the read-row direction above is covered by the host test and
the code path, not end to end. That is a coverage note, not a defect.

**Failed append.** `note(GRANT_REVOKED, ...)`'s return is now checked
(`permission.rs:1522-1529`): a false result emits `PERMISSION grant revoked unlogged`, so
the append is never silently treated as recorded. The happy-path cell forbids that line
(`login_scenarios.rs:2683`). The view still says `Revoked`, which is true — the record
and cap are gone; only the audit append failed.

## 2. Crash window — OPEN (process part closed; power-cut stop does not match the table)

The window I named in 721 F1 (cap revoke first, record rewrite after) is gone. The order
is now record -> cap -> log (`permission.rs:1488-1534`), and a process stop gives:

| Stop | Code | Table |
|---|---|---|
| step 1 fails | `remove_durably` false -> `failed("record")`, cap not taken, old record (`permission.rs:1355-1385,1490-1492`) | matches |
| crash before the unlink | old record, `.new` may be stale; the next reader ignores `.new` because the record exists (`login.rs:342-344`) | matches |
| crash between unlink and rename | `.new` only; `finish_replace` renames it (`login.rs:331-353`) | matches for a process stop |
| crash after step 1 | new record, cap dies; no `GrantRevoked` (stated) | matches |
| step 2 refused | cap restored, pending set, `Failed` (`permission.rs:1502-1513`) | matches |
| done | cap revoked, `Revoked`, logged with the grant's action | matches |

**Open: a power cut is a different stop, and the table's `.new`-only row is wrong for it.**
`replace_whole` calls `write_whole(&tmp)`, which fsyncs `.new` (`login.rs:263-277`), then
unlinks and renames (`login.rs:303-325`). It never fsyncs after the rename. In neofs the
rename's superblock publish goes through the block cache and is marked dirty
(`kernel/src/fs/neofs/inode.rs:1836,3605-3623`; `kernel/src/fs/neofs/cache.rs:404-412,1157-1176`),
so it is not on the medium until the write-back worker drains. A directory fsync is not
available (`kernel/src/fs/neofs/inode.rs:2078-2083` returns `TypeForbidden`), but a
regular-file fsync drains the whole mount, so a post-rename fsync of the record would
close this.

Concrete sequence: seed the standing read; Arthur reads and keeps the cap; the owner
revokes; `remove_durably` writes `.new`, fsyncs it, unlinks the old record, renames
`.new` (superblock still dirty), reads the new record back, and returns true; the cap is
revoked and the person sees `Revoked`. Cut power before the write-back worker drains the
rename. The durable superblock is the pre-unlink one, so the disk has the **old record +
`.new`**. On the next boot `read_record_checked` calls `finish_replace`; it sees the old
record present and returns false without touching `.new` (`login.rs:342-344`), then reads
the old record. `recorded` matches it (`permission.rs:482-499,753`) and the first read is
lent from the record: no picker, no failure message, no log entry. The revoke is silently
undone, which is the F1 outcome moved to the power-cut stop. The crash cell stops the WM
(`crash_seam`, `permission.rs:1418-1426`; `login_scenarios.rs:2704-2725`), so it cannot
show this.

## 3. Secondary points — CLOSED

- **Constants from `action-log-core`.** `DONE_REVOKED` and `GRANT_REVOKED` are now
  imported (`permission.rs:139,141`) from `action-log-core`; the local duplicates are
  gone. (`DONE_LOCKED`/`DONE_UNREPORTED` remain local at `permission.rs:110,134`, but
  those pre-date this change and were not the two I flagged.)
- **Kind-scoped reuse documented and non-colliding.** The `DONE_REVOKED` doc now states
  that detail values are read with their kind and names the `REFUSED_TRUNCATED`
  coincidence (`action-log-core/src/lib.rs:115-122`). `is_rotation` checks kind and
  detail together (`lib.rs:135-137`); the other consumers are `Refused`-only
  (`userland/neo-init/src/desktop_session/action_log.rs:218,309`). There is no
  cross-kind detail comparison.
- **Byte oracle hand-laid and independent.** `R4`/`R5` are literal 79-byte records with
  separate links (`action-log-core/src/tests.rs:316-395`). I independently parsed them
  with Python (`struct`) and recomputed BLAKE3 with the `blake3` package: R4's magic,
  version, kind 8, action 1, seq 4, time 1796601600, detail 0, path `/neofs/todo.txt`,
  flags 1, and link `d92524f9…` match; R5's kind 7, seq 5, time 1796601605, detail
  `0xfffffffd`, link `38b8affd…` match. The test also chains R0..R5 and verifies the
  head. The writer is not the source of the literals.

## 4. What the user and the auditor are told — OPEN

The screen side is right:

- `Failed` is the only result that draws `NOT_TAKEN_BACK` (`grants_view.rs:254-256`;
  `userland/neo-atrium/src/grants_panel.rs:89,793-794`), and both the record-failure and
  cap-refusal paths return `Failed` while authority may remain (`permission.rs:1438,1491,1513`);
  `Revoked`/`NotFound` remove the row without that warning (`grants_view.rs:255`).
- The serial line names the real step: `reason=record` or `reason=cap`
  (`permission.rs:1428-1440,1491,1513`).
- A failed `GrantRevoked` append says `grant revoked unlogged`; the view's `Revoked` is
  still true for authority.

**Open (a): the durable audit record names the wrong failure.** `failed()` writes
`note(REFUSED, action, REASON_OPEN, ...)` (`permission.rs:1438`), i.e. detail 5
(`permission.rs:123`), whose documented meaning is "The WM couldn't open the path to lend
it" (`action-log-core/src/lib.rs:78-79`). The cell pins exactly that (`detail=5`,
`login_scenarios.rs:2662-2663`). An auditor reading the log sees a refused *lend*; what
happened was a failed *revoke* at the record or cap step. The screen is true; the durable
record is not. A revoke-failure reason (or no `Refused` record for this path) would make
them agree; the cell and the THINK evidence would need the same change.

**Open (b): the pending slot can be overwritten, and the retry then says `NotFound` while
the cap is still lent.** The single `pending` slot is keyed by cap handle + grant rights
(`permission.rs:1392-1413`); `pending::set` replaces it unconditionally
(`permission.rs:1509-1511`). Concrete sequence, using the cell's own state (read cap lent,
record has read and write):

1. Revoke the **write** row. The write entry is removed; the cap revoke is refused; the
   cap is restored and pending is `(cap, WRITE)` (`permission.rs:1489-1513`). `Failed`.
2. Before retrying it, revoke the **read** row. Its entry is removed; the cap revoke is
   refused again; `pending::set(cap, READ)` overwrites the first mark
   (`permission.rs:1509-1511`). `Failed`.
3. Retry the **write** row. `pending::holds(cap, WRITE)` is false (`permission.rs:1464-1467`),
   the record has no entry, so `plan` returns `NotFound` with `revoke_lent: false`
   (`revoke.rs:88-92`; `permission.rs:1470-1487,1520-1534`). The view removes the row
   (`grants_view.rs:255`) with no `NOT_TAKEN_BACK`, and the cap is still live.

The two refusals are the point of the pending design; the cell injects only one
(`REFUSED_ONCE`, `permission.rs:1341-1345`), so it cannot show this. A second refusal is
not far-fetched (the first may be transient). Keep pending per cap+grant, or make every
revoke of that cap consult a cap-scoped obligation that cannot be overwritten.

**Minor, same item:** `failed()` also discards its `note(REFUSED, ...)` return
(`permission.rs:1438`), so a refusal-append failure has no `unlogged` line. That is the
THINK's stated "log append failure" gap; it does not grant authority.

## 5. The THINK's stated gaps — OPEN

The THINK lists six (`docs/THINK-2026-12-04-arthur-acts-A0b2.md` §1a, "Stated gaps"):
a child's copy/derived cap/duplicate; a real power cut; a hostile second client; a log
append failure; write and list rows beyond the write grant; a real person on real
hardware. Checked one by one:

1. **Child's copy / derived cap / duplicate** — accurately a coverage gap. The kernel
   `revoke_handle` walks derivation edges across every process
   (`kernel/src/sched/process.rs:3824-3893`); Arthur's copy is USE-only and cannot derive
   or grant (`permission.rs:531-543`). Not a lending hole through this path.
2. **A real power cut** — the description is accurate (the cell stops the WM), but the
   consequence is not: it is a way to keep a revoked grant lending. See item 2. The
   statement "No state re-arms a revoked grant" is too broad for this gap.
3. **A hostile second client** — accurately a coverage gap. The panel is WM-only and the
   test inject is not in a product image (my 721 item 2).
4. **A log append failure** — accurately untested. It does not grant authority; the
   `GrantRevoked` path now reports `unlogged`, the `Refused` path does not (item 4 minor).
5. **Write/list rows beyond the write grant** — accurately a coverage gap; the writer and
   `grant_action` handle list (2) (`revoke.rs:106-114`), and the record writer is the
   existing `grant_store` one.
6. **A real person on real hardware** — accurately a coverage gap (HMP-injected keys).

The pending overwrite (item 4b) is **not** in the stated-gap list; it is an unstated way
to leave a cap lent after a reported revoke. So "none of them is a way to keep a revoked
grant lending" is false on two counts (2 and the missing pending case).

## What I ran

- `cargo test -p action-log-core -p arthur-view-core` at `8d694e406`: **PASS** —
  action-log-core 12/12, arthur-view-core 20/20, including
  `a_hand_revoke_is_the_oracle`, `a_grant_names_its_own_action` and
  `a_revoke_names_the_grant_not_the_cap_lent`.
- Independent Python `struct` parse of `R4`/`R5` plus BLAKE3 links (above), not the
  writer.
- RAG `http://127.0.0.1:8404/health` was **unreachable** (connection refused); I used
  direct `git show`/file reads. Not a blocker.
- No QEMU run: this is a re-check; the cell text is the evidence quoted, and I checked
  its assertions rather than re-running them.

## Suggested close

- (item 2/5) fsync the record (or otherwise drain neofs's superblock) after the rename
  in `replace_whole`, and make `finish_replace` prefer or reconcile a complete `.new`
  when the old record is also present; add a cut-before-publish leg (the neofs
  `STOP_NEXT_BEFORE_PUBLISH` seam) to `login_grants_revoke_crash`.
- (item 4a) give a failed revoke its own reason, or do not write `REFUSED_OPEN` for it;
  update the cell's expected detail.
- (item 4b/5) key pending by cap+grant, or a cap-scoped obligation that cannot be
  overwritten; add the two-refusal/two-row retry to the cell.
