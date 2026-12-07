<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 721: A0b-2 revoke authority — second reader (Depak, DeepSeek)

MODEL: DeepSeek, EFFORT: high. Authority read, second reader for the same change as relay 720.

SEAT: Depak
DATE: 2026-12-07
BRANCH: `deepseek/a0b2-revoke-authority-depak`

Reviewed:
- `claude/ot125-a0b2-revoke`, `a81bae2c2..327e66fe7` (the seam: `grants.rs`, the hand revoke,
  `DONE_REVOKED`/`GrantRevoked`, `lent_now`).
- `claude/ot125-a0b2-check4`, `398a54490..d59b0e445` (the scenario `login_grants_revoke`, the
  record control, Arthur's `revokehold` probe).
- Design: `docs/THINK-2026-12-04-arthur-acts-A0b2.md` §1, §2, §2a, §4.

All line numbers are at `d59b0e445` unless said otherwise. The same code in the seam head `327e66fe7`
has the `action` block at `permission.rs:1332-1338` and the rest within a few lines.

## Verdict

**FAIL — changes required.** Items 1, 2 and 5 pass. Item 3 fails: a crash or kill between the cap
revoke and the record rewrite leaves the old standing grant on disk, and the next boot lends from it
without a prompt. Item 4 fails: the `GrantRevoked` record is written with the **lent cap's** action,
not the revoked grant's, so the log/history can show a grant revoked that was not, and the grant that
was revoked as still active. Item 6 is the list of what the QEMU scenario cannot show; it does not
cover either failure.

## Blocking findings

### F1 (item 3): the crash window re-arms the grant silently

`hand::revoke` revokes the lent cap first (`permission.rs:1342-1351`) and only then rewrites the record
(`permission.rs:1352-1365`, through `login::write_whole`). The rewrite is an in-place
write + truncate + fsync, with no temporary file, rename, journal or tombstone (`login.rs:263-277`).
Nothing at boot reconciles an interrupted revoke: `recorded()` reads the record every request
(`permission.rs:461-479`), and `serve` lends from it without a prompt (`permission.rs:782-784`).

Concrete input: seed a standing read of `/neofs/todo.txt` (the scenario's `seed_revoke`,
`permission.rs:1385-1407`), let Arthur read it and keep the cap without DONE (the `revokehold` probe),
open the grants view and press Backspace, then kill the WM or cut power after `sys_revoke(cap)` returns
and before `write_whole` writes the new bytes. The record file is still the old, complete, valid record.
On the next boot `recorded(read, "/neofs/todo.txt")` matches it and the first read is answered
`PERMISSION lent from record` with a fresh cap — no prompt, no "couldn't be taken back", no
`GrantRevoked` (that is appended at `permission.rs:1370`, after the rewrite). The person's revoke is
silently undone.

This is the live-WM `Failed` path's design (`a failed rewrite leaves the entry and the view says so`)
applied to a case where there is no live WM to say anything. A rewrite failure the WM survives is
fine; a crash in the same window is not.

Fix: make the record state durable before the cap revoke (a crash then leaves no grant; the cap dies
with the process), or, better, write a durable "revoking" tombstone / post-revoke record first and
finish it at boot. A plain record-first reorder removes this window but opens the opposite one (record
gone, cap still held until the next DONE/request), which the tombstone handles without lying to the
view. Whichever order, the `Failed` message (item 5) must still be produced when the cap remains.

### F2 (item 4): `GrantRevoked` names the lent cap's action, not the revoked grant's

`hand::revoke` chooses the log's `action` from the lent cap whenever one is lent
(`permission.rs:1335-1341`), then writes `GrantRevoked` (and a `Refused` on failure) with that action
(`permission.rs:1367-1377`). The log record has no scope. `from_log` resolves it by action/rights
(`from_log.rs:91-101`). When the revoked row is a standing grant of a **different** action from the
cap lent now, the log points at the wrong grant.

Concrete input (a normal record, reachable through the picker):

1. Pick "whenever" for a read of `/neofs/todo.txt`: the record gets a `FileRead` entry.
2. Later ask to write it; the record has no `FileWrite` entry, so the picker opens and "whenever"
   appends one. The record now holds both entries for the same path (the format and parser allow it:
   `grant_store::parse_grants`, `userland/libneo/src/grant_store.rs:302-358`; `record()` appends,
   `permission.rs:481-508`).
3. A write request is lent from the `FileWrite` entry and Arthur keeps the cap (no DONE).
4. The owner opens the view and selects the **read** row, then Backspace. `id` is read, `lent_from`
   is false (read `0x1` is not a superset of the lent read+write `0x3`, `revoke.rs:49-61`), so the
   write cap is correctly left alone; the record rewrite removes the read entry; the result is
   `Revoked`. The `action` chosen is the **lent write** action, so the log gets
   `GrantRevoked action=3 path=/neofs/todo.txt`.
5. `from_log` marks the most recent active grant with path and write rights: the **write** grant, which
   is still in the record and still lends. The read grant, which was actually removed, stays active.

I reproduced step 5 with a temporary host test (not committed, reverted afterwards): feeding
`AllowedAlways(read)`, `AllowedAlways(write)`, `GrantRevoked(write)` to `from_log::entries` gave
`[(read, GRANT_ACTIVE), (write, GRANT_REVOKED)]`; the truth is the inverse. This is exactly
"show Revoked when it wasn't": the write grant was not revoked, and the log/history says it was.

The reverse selection has the matching false negative: revoke the **write** row while a **read** cap
is lent; the code revokes the read cap too (`revoke.rs`'s "a write entry takes a read lent from it",
`tests.rs:249-262`) and logs `GrantRevoked action=read`, so the history leaves the revoked write grant
active.

Fix: use the **revoked grant's** action for the record — `entry_action(scope, FileRights(id.rights))`
for a standing `id`; the lent action is only correct for a this-request `id`, where the cap is the
grant. Keep the lent action for the `lent revoked reason=hand` line and for the `Done` (that is the
action that was actually lent). Either carry the scope in the record or make sure the action always
identifies the row's grant. This also makes the `Failed`/`Refused` record name the right grant.

Secondary, same item:

- `note(GRANT_REVOKED, ...)`'s return is discarded (`permission.rs:1370`). If the append fails, the
  revoke is not in the log and `from_log` shows the grant active, while the view says `Revoked`. There
  is no "revoked, but not recorded" state. A log that cannot take the record should at least be
  reported/retried; the other actions refuse to run unrecorded (`permission.rs:800-813`), but a revoke
  cannot be refused once the cap is gone.
- `DONE_REVOKED = 0xFFFF_FFFD` (`action-log-core/src/lib.rs:117`, duplicated locally at
  `permission.rs:118`) is the same value as `REFUSED_TRUNCATED = 0xFFFF_FFFD`
  (`action-log-core/src/lib.rs:108`). `kind` disambiguates today, but relay 720's check 3 asked for no
  collision with existing detail values; this is one. Pick another value, or document the kind-scoped
  reuse.
- The two constants are re-declared locally in `permission.rs:118-121` rather than imported from
  `action-log-core`, so they can drift from the crate the comment says owns them.
- There is no hand-laid host oracle for the new `GrantRevoked` or `DONE_REVOKED` bytes; the only
  evidence is the QEMU serial line (kind/detail), not the record bytes. `action-log-core`'s tests do
  not mention either.

## Item-by-item

### 1. Every capability Arthur holds from the grant is revoked — PASS, with caveats

The enforcement is the kernel cap-graph revoke, and it is called on the cap the WM lent:

- The WM's cap is derived with `USE|GRANT` (`permission.rs:511-523`); `GRANT` implies `REVOKE`
  (`kernel/src/sched/file_cap_logic.rs:99-104,147-150`), so `sys_revoke(cap)` passes the `REVOKE`
  check (`kernel/src/sched/process.rs:3858`).
- `revoke_handle` removes the root and then walks the derivation edges transitively across **every**
  process, removing each cap id (`kernel/src/sched/process.rs:3861-3892`). A grant over a channel
  installs the recipient's copy with a derivation edge to the WM's cap
  (`kernel/src/sched/process.rs:4274-4280`); a spawn-inherited copy records its edge too
  (`kernel/src/sched/process.rs:4703-4705`). A grant or spawn racing the revoke is serialised by
  `CAP_GRAPH` (`process.rs:3844-3847,4224-4229`).
- Arthur's copy is offered `USE` only (`permission.rs:522`; `permission_lend` passes that
  `CapRights`), so the kernel's `actual` intersection has no `GRANT`/`DERIVE`
  (`process.rs:4252`). Arthur cannot derive a duplicate, cannot grant a copy on, and cannot call
  `sys_revoke` on it (`process.rs:3858`; the handle index is the caller's own table). A child's copy is
  reached by the walk above.
- The scenario's `revokehold` keeps the lent cap without DONE and the post-revoke read fails
  (`userland/neo-arthur/src/desktop_actions.rs:370-410`; `login_scenarios.rs:2555-2585`), which is the
  "already lent for an action in flight" case.

Caveats, not a retention through this API:

- `sys_revoke`'s return is ignored (`permission.rs:1348`), so a kernel refusal is still reported
  `Revoked` and logged (see F2/item 5). With today's rights it is not reachable except as EBADF
  (already gone) or a kernel fault.
- A syscall already past its handle lookup holds its own clone of the `OpenFile` and can finish that
  one read/write after the revoke; the capability is removed, the in-flight operation is not aborted.
  There is no file-backed `mmap` in this kernel (`SYS_MAP_REGION` is anonymous fresh memory,
  `syscall.rs:8458-8463`), so no mapped page survives.
- `plan()` deliberately leaves a cap on `Record::Absent`/`NoMatch` (`revoke.rs:88-92`). In the normal
  flow that cap is a pick's own grant (a separate row). I found no normal path where a cap lent from
  the removed standing entry is left behind; if the record can be rewritten by anything other than
  this `revoke`, that would need re-checking.
- The `lent_from` subset rule over-revokes a this-request cap on the same path when a standing entry
  of the same/broader rights exists (`revoke.rs:49-61`; the test at
  `arthur-view-core/src/tests.rs:249-262`). That is safer, not a retention, but it removes a grant the
  person did not select; noted for the log fix above.

### 2. Only the person, through the trusted panel — PASS, with a test-build caveat

- The only caller of the seam is the WM's grants view (`grants_view.rs:229-238`), which is opened from
  the session loop when the kernel's `sak-grants` latch has the Super+G bit
  (`desktop_session.rs:2790-2813`). The latch is set by the kernel's fixed chord filter on decoded
  keyboard events (`kernel/src/atrium/sak_logic.rs:14-27,55-71`; `focus.rs:793-795`), not by a client.
  Taking it requires the input-system authority (`syscall.rs:10597-10608,10511-10517`), which only the
  WM holds.
- The view takes the keyboard by activating the WM's own focus (`grants_view.rs:166`), which requires
  the caller to hold the input system (`syscall.rs:10225-10241`), and reads only that focus queue
  (`grants_view.rs:197-212`). A client's activator cannot activate or deactivate the WM's focus, and
  there is no client send-to-focus syscall.
- There is no IPC message or syscall that calls `grants::revoke`; it is compiled into `neo-init` only
  (`grants.rs:18-20`, `permission.rs:1315`). Arthur holds no `REVOKE`/`GRANT` on its copy
  (`permission.rs:522`), and `sys_revoke` only looks in the caller's own handle table
  (`process.rs:3851-3862`), so it cannot revoke the WM's handle or another process's grant.
- The record is the WM-only `.system` store (`private_tree_check`, `syscall.rs:10409-10434`), so a
  client cannot forge a row the panel would show.
- "Someone else's grant": the record is `arthur-grants.json`; `GrantId` has no principal
  (`arthur-view-core/src/lib.rs:235-252`). There is no other principal's grant in this model. The
  panel can revoke any Arthur grant, which is the owner's authority over Arthur.

Caveat: the test-only `SYS_INPUT_FOCUS_TEST_INJECT` (`syscall.rs:10612-10628`) injects a key event
into the active route with no authority check. It exists only in the `neo-test-*` feature set, not a
product image, but a hostile Arthur in a test build could forge the panel's choice with it. The
`login_grants_revoke` scenario itself uses HMP, not this syscall. Product path is clear.

### 3. Crash/power loss/kill between cap revoke and record rewrite — FAIL (F1)

See F1 above. `permission.rs:1342-1364` is the window; `login.rs:263-277` has no crash-atomic write;
`permission.rs:461-479,782-784` re-lends at the next boot; there is no boot reconciliation or
tombstone. `GrantRevoked` is appended only after the rewrite (`permission.rs:1370`), so the crash also
leaves no log record.

### 4. The log records the revoke truthfully — FAIL (F2)

See F2 above: `permission.rs:1335-1341,1367-1377` logs the lent action, and `from_log.rs:91-101`
resolves by action/rights, so a normal read+write record with a write cap lent and the read row revoked
marks the still-standing write grant `Revoked` and leaves the removed read grant active. Plus the
discarded `note` return and the `DONE_REVOKED`/`REFUSED_TRUNCATED` value collision.

### 5. The failure message appears exactly when authority may remain — PASS, with a caveat

`grants_view.rs:254-257` maps only `RevokeResult::Failed` to `failed[i] = true`; the panel draws
`NOT_TAKEN_BACK` only on that flag (`grants_panel.rs:791-797`); `Revoked`/`NotFound` remove the row
without a message. `Failed` comes from `Record::Unreadable` or `after_rewrite(false)`
(`revoke.rs:78-98,101-108`), both of which leave the record (and therefore possible future authority)
in place. `NotFound` removes the row only when the record has no matching entry and no cap is lent from
it (`revoke.rs:88-92`); `Revoked` is returned only after the rewrite reports success or a this-request
cap was taken (`revoke.rs:64-77`, `after_rewrite`).

Caveat: the `sys_revoke` return is unchecked (`permission.rs:1348`). If the cap revoke failed while the
record rewrite succeeded, the row is removed and no message is shown, although the lent cap remains.
Today's rights make that unreachable except EBADF/already gone; it is the same missing check as F2.

Also: `rows()` cannot show a standing row when the record is unreadable at open
(`permission.rs:1249-1263`), so the `Record::Unreadable -> Failed` message is reachable only if the
record becomes unreadable between opening the view and pressing Backspace. The host plan covers the
pure case; the WM path/QEMU does not. See item 6.

### 6. What the QEMU scenario cannot show

`login_grants_revoke` proves the happy path: one seeded read grant, one lent cap held without DONE,
Super+G, Down Down, Backspace, Esc, the held read fails, the next request opens the picker, and NAL1
has the lend/`GrantRevoked`/`Done DONE_REVOKED` (`login_scenarios.rs:600-630,2555-2585`). It does not
show any of the following:

1. **The F1 crash window.** No kill/power cut between `sys_revoke` and `write_whole`, no reboot. Step 7
   of the THINK ("after a reboot the record has no entry") is covered by the same-boot picker step,
   because `recorded()` re-reads the record; that proves the rewrite, not crash durability.
2. **A failed or unreadable record.** No fault injection on `read_checked`/`write_whole`, so the
   `Failed` result and the "couldn't be taken back; try again" message are not exercised in QEMU at
   all; only the host plan is.
3. **A child's copy, a derived cap, a duplicate, or an in-flight I/O.** The probe holds one cap and
   reads; it does not spawn a child, derive, grant, or race a read across the revoke. The kernel's
   general cap-graph revoke is tested elsewhere, but not this grant's path.
4. **A real reboot / power loss / fsync durability.** The QEMU disk is not cut; `write_whole`'s
   in-place rewrite and fsync are not tested against a crash.
5. **A second client or a hostile Arthur.** No probe tries to call `sys_revoke`, send a key, activate
   the WM's focus, or write the record. (Product code is authority-gated; the test-only inject is
   noted in item 2.)
6. **A log append failure / broken chain.** `note`'s false return is not exercised.
7. **The F2 wrong-action case.** The record is seeded with one read entry; there is no read+write
   record with a write cap lent and the read row selected, so the log misattribution cannot show.
8. **The exact kernel refusal.** The scenario checks the prefix `DESKTOP arthur revoke hold read=-`
   (`login_scenarios.rs:2572`), i.e. the sign, not `-9`; `read=-1` would also pass. Relay 720's
   check 4 asked for `-9`.
9. **The live panel on real hardware / a real person.** The keys are HMP-injected, and the panel is
   read from serial, not a real owner or a real keyboard route.
10. **Write/list rows and multiple standing rows.** Only a read grant and one standing row are tested;
    the mismatched-action case above needs two.

## What I ran

- `cargo test -p arthur-view-core -p action-log-core` at `d59b0e445`: **PASS** (18 + 11 tests).
  These do not cover F2; the `from_log` test `a_revoke_takes_back_only_its_own_grant` only feeds the
  already-correct action.
- A temporary host test (added to `arthur-view-core/src/tests.rs`, run, then reverted; not committed)
  fed `AllowedAlways(read)`, `AllowedAlways(write)`, `GrantRevoked(write)` to `from_log::entries` and
  failed with `[(0, ACTIVE), (1, REVOKED)]` against the expected `[(0, REVOKED), (1, ACTIVE)]`,
  confirming F2.
- RAG health `http://127.0.0.1:8404/health` was **unreachable** (connection refused); I used direct
  `git show`/file reads. Not a blocker.
- No QEMU run: this is a review, and the scenario was not re-run. The existing scenario text is the
  evidence quoted above.

## Notes for the PM / Seat L

- The design's fail-closed table (§1) is implemented for a live WM: `Unreadable`/failed rewrite gives
  `Failed` and revokes the lent cap (`revoke.rs:78-98`). The crash case is the hole; it is not in the
  table.
- The `lent_from` rule is path+rights, not "came from this record entry". That is what lets a write
  entry take a read cap with it (the THINK's intent) but also what lets a this-request cap on the same
  path be taken. The log fix (use `id`'s action) is independent of that rule.
- The two constants should come from `action-log-core` (`Kind::GrantRevoked`, `DONE_REVOKED`) and the
  detail value should be unique; relay 720's check 3 is the right place to settle the byte oracle.
- Suggested close for the two blockers: (F1) tombstone/record-first with boot completion, and a host
  test that simulates the interrupted state; (F2) log the revoked grant's action, with a host test
  that feeds the read+write record/revoke sequence to `from_log` (the temporary test above is the
  case).
