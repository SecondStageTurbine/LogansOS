<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay #755, OT-125 standing-grant revoke re-check 2 (Depak, DeepSeek)

MODEL: DeepSeek, EFFORT: high.
SEAT: Depak
DATE: 2026-12-07
BRANCH: `deepseek/ot125-revoke-recheck2-depak`

Reviewed `claude/ot125-a0b2-check4`, `8d694e406..d1fe2a982` (one commit), against
`docs/THINK-2026-12-04-arthur-acts-A0b2.md` §1a/§1b and my relay 736 RETURN. Source
review, host tests and an independent parse of the new oracle record; I did not run the
QEMU cells. Line numbers are at `d1fe2a982`.

## Verdict

**OPEN — items 2 and 4 have concrete holes; item 5's list is correctly classified but
incomplete; item 6 stays closed.**

- **Item 2 — OPEN.** The record-first order and the five crash legs are right, and the
  "renamed but not drained" outcome is acceptable because the revoke was never reported.
  But `remove_durably` **discards `replace_whole`'s false return** and decides from the
  cache read-back, so a failed post-rename fsync still reports `Revoked`; a power cut
  before a later drain then leaves the old record and the next boot lends. This is the
  cut-driven way the code can tell the user "revoked" while the next boot lends; item 4
  has a separate sequence that does it without a cut.
- **Item 4 — OPEN.** Detail 14 and the R6 oracle are correct, and the history suppresses
  the failed revoke. The pending table is not per grant: it stores `(cap, rights)` and no
  path, and marks are not cleared when `done`/the lock/the session ends revoke the cap.
  A stale mark plus the kernel's lowest-free handle reuse can make a later revoke skip
  the record rewrite and return `Revoked` with the record entry still there — a revoked
  grant that still lends. The full-table refusal itself is safe.
- **Item 5 — OPEN on completeness.** Each of the five listed gaps is correctly a
  non-lending gap. The list omits the two holes above, both of which can keep a revoked
  grant lending, so "Only things that can't keep a revoked grant lending" is false as a
  completeness claim.
- **Item 6 — CLOSED.** Relay 736 item 1 (F2), item 3, the process-crash half of item 2
  and the screen half of item 4 still hold. Host tests are green.

## 2. Power-cut durability — OPEN

### What is right

- `replace_whole` writes `.new` whole and fsyncs it, unlinks the old record, renames
  `.new`, then opens the resulting record and fsyncs it; it returns false on any failure
  (`userland/neo-init/src/desktop_session/login.rs:288-354`; the post-rename fsync is
  `login.rs:338-353`, `FS replace failed step=fsync` at `:350`).
- The NeoFS premise is true. A regular file's fsync is a mount-wide drain
  (`fsync_regular`, `kernel/src/fs/neofs/inode.rs:1037-1055`), and a successful
  `drain_all` (`cache.rs:509-528`) passes every dirty directory/superblock block through
  `drain_pass`, which flushes the device and only then clears `flush_required`
  (`cache.rs:1186-1260`). The rename publishes through
  `commit_dir_tree`/`commit_root_entries`
  (`fs/neofs/inode/dir_ops.rs:475-519`, `inode.rs:1693-1714`) and
  `write_superblock_copies_cached` (`inode.rs:3605-3625`). So after the post-rename
  fsync returns 0, the unlink and rename are durable, and a cut cannot bring the old
  record back.
- The five crash legs are guest block-layer power cuts, not process stops. The kernel
  holds the write-back worker for the whole boot
  (`kernel/src/test_harness.rs:5237-5249`; `drain_worker_cycle` returns early while
  `writeback_hold` is set, `cache.rs:587-591`), while an explicit fsync still drains.
  The boot ends at the seam by `libneo::sys_exit(0)`
  (`permission.rs:1440-1452`), and `debug_exit` writes the debug-exit port and halts
  without unmounting or draining (`test_harness.rs:45467-45475`); the login image does
  not enable `power-clean` (`kernel/Cargo.toml:1270-1278`). The five seams cover the
  durable states: `new` (old record plus a complete `.new`), `unlinked` (the unlink
  drained, so `.new` only), `undrained` (rename in cache, so old record plus `.new`),
  `renamed` (new record, drained) and `revoked` (new record, cap gone, log not written).
  A cut *during* the post-rename drain is bracketed by `undrained`/`renamed`; it is not
  a separate seam, and no result has been reported at that point. The hold stops only
  the worker: `throttle_dirty` (`cache.rs:659-665`, called at the start of the unlink
  and rename, `dir_ops.rs:134,176,243`) and any other fsync can still drain at 128
  dirty blocks. These legs' record writes stay below that, and a throttle drain would
  make the `new`/`undrained` expected-lend check fail, so a passing leg is the evidence
  that the intended state was the one cut.
- The sibling grant is real: `seed_revoke` writes a notes.txt read beside todo.txt's
  (`permission.rs:1615-1662`), `revoke_grant` removes only the matching scope/path, and
  boot 2 requires "notes lent from record" and no notes picker for every cut
  (`tools/xtask/src/login_scenarios.rs:2729-2829`).
- The "renamed but not drained" outcome is **acceptable**. The WM was cut before
  `revoke` returned, so nothing was reported; the old record is what the person had
  before the request, and it still lends. That is the pre-revoke state, not a revoked
  grant left lending. In production (no hold) the same window can instead drain the new
  record; then the grant is gone but still unreported. Both are the safe direction: no
  false "revoked". The crash cell asserts the old-record half for `new`/`undrained` and
  the gone half for `unlinked`/`renamed`/`revoked`.

### The hole: a failed post-rename drain is ignored

`remove_durably` does not use `replace_whole`'s result:

- `permission.rs:1379` is `let _ = login::replace_whole(RECORD_DIR, RECORD_NAME, ...)`.
  A failed fsync prints `FS replace failed step=fsync` and returns false, but the caller
  throws that false away.
- `permission.rs:1381-1383` then calls `read_record_checked()` and returns true when the
  record has no entry. `read_record_checked` (`permission.rs:59-68`) calls
  `finish_replace` (a no-op here: the renamed record exists) and `read_checked`
  (`permission.rs:447-457`), which opens and reads through the VFS cache — it is not a
  medium read. The cache holds the renamed, entryless record, so `remove_durably`
  returns **true** even though the drain failed.
- `revoke` then revokes the cap and reaches the `Revoked` result
  (`permission.rs:1553-1604`); the view removes the row
  (`grants_view.rs:255`).

This contradicts the THINK's "step 1 holds only when that returns 0" and the table's
"step 1 fails | the old record | `Failed`" row. Concrete case:

1. The record has a standing read of `/neofs/todo.txt`; Arthur reads it, cap H lent.
2. The owner revokes. `replace_whole` writes `.new`, fsyncs it, unlinks the old record,
   renames `.new`, and the post-rename fsync fails (a device write/flush error, the path
   the code already has a `fail(b"fsync")` for).
3. `remove_durably` ignores the false, reads the cache (new record, no entry), returns
   true. The cap is revoked, `GrantRevoked` is logged, the view says `Revoked`.
4. Power is cut before the write-back worker (or any other fsync) drains the failed
   rename. The disk still has the old record.
5. The next boot reads the old record and lends the grant. The person was told
   `Revoked`.

So the answer to the queue's question is **yes**: a cut can leave the user told
"revoked" while the next boot lends, through this ignored drain. With the drain's 0
honoured, the answer is no: `Revoked` is only reached after a successful post-rename
fsync, and that fsync makes the rename durable. The `undrained`/`new` cuts are before
any report; `unlinked`/`renamed`/`revoked` are also before it.

The new crash legs do not inject an fsync failure, so they exercise only the successful
drain. The `grants_revoke_checks` absence check for `FS replace failed` is on the
non-crash scenario and no failure is injected there either
(`login_scenarios.rs:2712-2716`). A `grants-revoke-crash-fsync`-style leg (fail the
post-rename fsync, assert `Failed`, the record entry still there, no `Revoked`) would
close this.

## 4. Failed revoke, the log/history/panel, and the pending table — OPEN

### What is right

- **Detail 14 and the oracle.** `REFUSED_REVOKE_FAILED = 14` is in
  `action-log-core/src/lib.rs:102`; `failed()` logs it with the grant's own action
  (`permission.rs:1473-1490`). R6 is a hand-laid 79-byte record and L6 its link
  (`action-log-core/src/tests.rs:401-432`). I parsed R6 independently: magic `NAL1`,
  version 1, kind 6, action 1, seq 6, time 1796601610, detail 14, path
  `/neofs/todo.txt`, flags 1, `prev` = L5 (`38b8affd…`), BLAKE3 link `77cb2b85…` — the
  test's bytes and link. The writer is not the source.
- **History suppression at the immediate failure.** `from_log.rs:70-77` skips a
  `Refused` with detail 14, so the history shows no refused action and the grant stays
  `GRANT_ACTIVE`; the host test `a_failed_revoke_leaves_the_grant_active`
  (`arthur-view-core/src/tests.rs:588-605`) and the 13+21 tests pass.
- **Screen text at the immediate failure.** `Failed` is the only result that draws
  `NOT_TAKEN_BACK` (`neo-atrium/src/grants_panel.rs:89,794`), and both the record-failure
  and cap-refusal paths return `Failed` while the grant/cap stands
  (`permission.rs:1544-1573`). `Revoked`/`NotFound` remove the row
  (`grants_view.rs:255-256`).
- **Full table.** `pending::full()` refuses before `read_record_checked`
  (`permission.rs:1520-1524`), so nothing in the record is touched and no cap is left
  lent with its record entry gone and no mark. The requested Relay 735 two-mark sequence
  is exercised (`login_scenarios.rs:2640-2700`).

### The hole: the pending mark is not per grant and is never invalidated

The table is `(cap, rights)` only: `pack` is `cap.0 | rights << 32`
(`permission.rs:1400-1402`), and `holds` compares only that pair
(`permission.rs:1418-1421`). The grant's path is not in the mark, and the mark is
cleared only by a successful *hand* revoke of that cap
(`pending::clear_cap`, `permission.rs:1428-1434,1578-1588`). `done`
(`permission.rs:876-893`), `on_lock` (`permission.rs:272-278`) and
`Session::revoke_lent` (`permission.rs:184-193`) all `sys_revoke` the cap and free its
handle but do not clear its marks. The kernel reuses the lowest free handle index
(`HandleTable::install`/`install_excluding`,
`kernel/src/sched/process.rs:2292-2303,2353-2375`).

Concrete sequence (same path; no cross-path subtlety needed):

1. Standing read of todo.txt, cap H lent.
2. The owner revokes. Step 1 removes the record entry; `sys_revoke(H)` is refused; the
   cap is restored and `pending::add(H, READ)` sets `(H, 1)`
   (`permission.rs:1560-1573`). `Failed`.
3. Arthur sends DONE (or the lock engages). `done`/`on_lock` revokes H; the mark stays.
4. The owner grants todo.txt read again (an Always pick writes the record); Arthur reads
   it. The kernel takes the lowest free index, so once the WM's short-lived record/log
   opens have closed the new cap is H again (a test can force this by closing every
   other handle). The record has the entry.
5. The owner revokes it. `pending` is true because `lent.path == id.path` and
   `pending::holds(H, READ)` (`permission.rs:1515-1518`); the record is **not read**
   (`:1526-1527`), step 1 is skipped (`if plan.rewrite && !pending`, `:1544`), the cap is
   revoked, `clear_cap` clears the mark, `GrantRevoked` is noted and `revoke` returns
   `Revoked` (`:1578-1604`).
6. The record entry was never removed, so the next read is lent from the record. The
   person was told `Revoked`; the grant still lends.

The same root has a cross-path variant because the mark has no path: a stale mark from
path A can match a later cap on path B with the same rights, skip B's record rewrite and
log `GrantRevoked` for B while B's entry remains. `clear_cap` would also log a stale A
mark with the current B path. This is the `(cap, rights)` key, not "per cap and grant".

Janus's relay 754 found the same marks exhausting the eight slots after `done`/lock
(permanent `pending-full`). That is the availability half; the sequence above is the
unsafe half: a reported revoke whose record entry survives. I found no sequence that
leaves a cap *still lent* with its record entry gone and no mark: the full-table refusal
is before mutation, and the immediate cap-refused path always sets a mark. The hole is
the mirror image (record entry left after a reported revoke).

### The history and the panel after the immediate failure

- **History after a cap-refused revoke, then DONE/lock without a retry.** The record
  entry is gone, the cap is gone, and no `GrantRevoked` was logged. The history still
  says `GRANT_ACTIVE` (it only turns red on a `GrantRevoked`). That is the safe direction
  (it cannot lend) but it is not true, and it is not in the stated gaps. The THINK's
  "the grant stays active until a revoke that takes" is false in this DONE-first case:
  the grant is neither in the record nor a cap, and no revoke took.
- **Panel after another grant's revoke takes the same cap.** In the non-crash scenario
  the write retry takes the cap and `clear_cap` logs the read grant revoked
  (`permission.rs:1578-1588`), but `grants_view` only removes the row of the explicit
  revoke (`grants_view.rs:255-256`). The read row stays marked failed and still says
  `NOT_TAKEN_BACK` for a grant that is gone. The scenario's final `not-found` does not
  select that row: after the write row is removed the list is [read standing,
  this-request]; `Down, Down` from no selection lands on the this-request row
  (`grants_panel.rs:337-348`), so `GRANTS revoke result=not-found` is the this-request
  row, not the read row. The check `&read("PERMISSION grant revoke not-found")` cannot
  tell (same action and path). The read row is never removed in the scenario, and the
  panel truth for the pending-other grant is not exercised.
- **Minor, still open from relay 736.** `failed()` discards the `note` return
  (`permission.rs:1485-1490`), so a `Refused` append failure has no `unlogged` line; the
  THINK's "log append failure" gap describes only the `GrantRevoked` append. It does not
  grant authority, but the durable log can silently lack the failed-revoke record.

## 5. The THINK's stated gaps — list correctly classified, incomplete

Checked one by one (`docs/THINK-2026-12-04-arthur-acts-A0b2.md` §1a, "Stated gaps"):

1. **A child's copy, a derived cap or a duplicate** — cannot keep a revoked grant
   lending. `revoke_handle` walks every process's derivation edges and removes the root
   and every descendant (`kernel/src/sched/process.rs:3824-3893`); Arthur's copy carries
   no GRANT/DERIVE. The scenario does not exercise it, as stated.
2. **A hostile second client** — cannot. Only `grants::revoke`
   (`userland/neo-init/src/desktop_session/grants.rs:23-25`) from the WM view calls
   `hand::revoke`; the client has no revoke message, and the view takes the keyboard
   route.
3. **A log append failure** — cannot. The record and cap are already gone; the history
   may show active while it isn't (safe direction). The `Refused` append failure is a
   second, unlogged audit gap (minor above), also non-lending.
4. **List rows and more than two standing rows** — cannot. A list entry goes through the
   same `grant_store::revoke_grant` scope/path path, `grant_action` handles list = 2
   (`arthur-view-core/src/revoke.rs:106-114`), and `entry_action` maps READDIR to list
   (`permission.rs:1243-1249`). At worst the shared `file_read` scope over-removes, which
   is safe; the eight-slot table can refuse a ninth mark before the record is touched.
5. **A real person on real hardware** — cannot. The keys are HMP-injected; not a
   lending path.

**The list is incomplete.** The fsync-ignore (item 2) and the stale `(cap, rights)` mark
(item 4) are both ways a revoked grant can keep lending and are not listed. The power-cut
gap is now covered by the crash legs, and the `undrained` outcome is acceptable as
above. The crash table's "no `GrantRevoked` in the log (a stated gap)" cross-reference is
stale: the current list's "log append failure" covers the same effect, but there is no
separate "crash after step 1" entry.

## 6. Closed items stay closed — CLOSED

- **F2 (relay 736 item 1).** The log action is the revoked grant's own:
  `revoke::grant_action(id.rights)` (`permission.rs:1508-1513`), and pending others log
  `grant_action(rights)` (`:1580-1581`). The exact read+write case still holds:
  `lent_from` requires the lent cap's rights within the grant's (`revoke.rs:49-61`), so a
  write cap is not taken by a read-row revoke, and the log says action 1; the reverse
  takes the read cap and says action 3. `a_revoke_names_the_grant_not_the_cap_lent`
  passes.
- **Relay 736 item 3.** `DONE_REVOKED`/`GRANT_REVOKED` come from `action-log-core`
  (`permission.rs:139-141`), `REFUSED_REVOKE_FAILED` at `:1486`; the kind-scoped reuse
  is documented (`action-log-core/src/lib.rs:115-130`) and `is_rotation` checks kind and
  detail together (`:141-143`). R4/R5 are unchanged; R6 is independent and verified
  above. No value collides with 0xFFFF_FFFD/FE/FF.
- **The process-crash half of item 2.** The order is record -> cap -> log
  (`permission.rs:1544-1604`); `finish_replace` completes the absent-record/present-
  `.new` state (`login.rs:360-383`); a process stop before step 1 leaves the old record
  and `Failed`. The new post-rename fsync does not change that path.
- **The screen half of item 4.** `Failed` -> `NOT_TAKEN_BACK`; `Revoked`/`NotFound` ->
  row gone (`grants_view.rs:255-256`). The new panel staleness above is a new point, not
  a regression of this.
- **Host tests.** `cargo test -p action-log-core -p arthur-view-core` at `d1fe2a982`:
  **PASS** — action-log-core 13/13 (including `a_failed_revoke_is_the_oracle`) and
  arthur-view-core 21/21 (including `a_failed_revoke_leaves_the_grant_active` and
  `a_revoke_names_the_grant_not_the_cap_lent`).

## What I ran

- `cargo test -p action-log-core -p arthur-view-core` at `d1fe2a982`: 13 + 21 pass.
- Independent Python `struct` parse of R6 and BLAKE3 of the record: fields and link
  `77cb2b8553b987494960972659cfd479` match; `prev` is L5.
- Source review of the neofs drain (`fsync_regular`/`drain_all`/`drain_pass`), the
  handle allocator, the crash harness and the scenario scripts. No QEMU run: the crash
  cells' assertions were read, not executed. RAG not used; direct `git show`/greps.

## Suggested close

- **Item 2:** make `remove_durably` return false when `replace_whole` returns false (or
  force a medium read), not only when the cache read-back still finds the entry; add an
  fsync-failure crash leg that asserts `Failed`, the old record, and no `Revoked`.
- **Item 4:** put the grant's path (or a grant generation) in the pending mark; clear a
  cap's marks in `done`, `on_lock`, `revoke_lent` and session end; on a pending hit,
  re-check the record or the path; have `clear_cap` remove or re-mark the view rows for
  the other grants it logs; make the non-crash scenario's last step select the read row
  (or re-fill the rows) and assert it is gone; report a `note` failure from `failed()`.
- **Item 5:** add the two holes above to the stated gaps (or fix them), and fix the stale
  "(a stated gap)" cross-reference and the `kernel/Cargo.toml`/userland comments that
  still describe the old single crash seam.
