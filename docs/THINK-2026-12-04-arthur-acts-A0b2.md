<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-125 A0b-2: revoke, the grants view seam, and the forged-choice probe

This is the design for the parts of A0b-2 that don't wait on #138: what a hand revoke does (A0 gate check 4), what
Seat M needs to draw the grants view, and the forged-choice probe (check 8). It extends
`docs/THINK-2026-12-04-arthur-acts.md` (§A0.1 the picker, §4b the seam). The code lands in A0b-2's PR, after #138
(A0a) and #154 (A0b-1, `arthur-view-core`) land.

**Prior art on our own tree.** libneo already has `grant_store::revoke_grant` (OT-18 E3, feature
`arthur-grant-revoke`, shell-side). It rewrites `grants.json` v1 with every `(scope, resource)` entry removed, through
the E2 writer whose output is the hand-laid `ORACLE` fixture in `tools/arthur-grant-logic-tests`. Its doc comment
already says that the record rewrite is not the enforcement; the cap revoke is. A0b-2 reuses it in the WM, and adds
no second record writer.

## 1. `revoke()`: what a hand revoke does

**Who calls it.** Only the WM, from an owner's input in a WM-drawn view: Seat M's grants view, or A0b's plain list
until Seat M's replaces it. Arthur has no message that revokes. "Stop using my notes" (§A0.1) opens the same view
with that grant selected, and the owner confirms there.

**What it names.** An `arthur_view_core::GrantId { path, rights, standing }`, taken from the grant entry the view
shows (`GrantId::of`).

**What it does.** The decision is a pure function, `arthur_view_core::revoke::plan(id, record, lent)`, host-tested
case by case (WIP branch `claude/ot125-a0b2-revoke-wip`, stacked on #154, at `afad158c`). The WM's steps:

1. Read the record with the checked read (`read_checked`, the #138 F3 fix). The outcome becomes `Record::Unreadable`,
   `Absent` (missing or malformed), `NoMatch` or `Match`, the last two by scope and path, the way `revoke_grant`
   matches.
2. `plan(...)`.
3. If `revoke_lent`, revoke the lent cap through the cap graph (`sys_revoke`), first, because that is the
   enforcement. Log `Done` with `DONE_REVOKED` for its action. That is a new detail value (`0xFFFF_FFFD`), alongside `DONE_LOCKED`.
4. If `rewrite`, run `revoke_grant(bytes, scope, path, out)` and write it whole (`login::write_whole`). Report
   `after_rewrite(written)`.
5. Log the result:
   - `Revoked`: a `GrantRevoked` record (NAL1 kind 8, which exists), with the action, the path, turn 0 and an empty
     intent.
   - `Failed`: a `Refused` record with `REFUSED_OPEN`.
   - `NotFound`: no record, because nothing changed.

| Grant | Record | Lent cap from it | Plan | View is told |
|---|---|---|---|---|
| standing | `Match` | yes / no | revoke it / nothing; rewrite | `Revoked`, or `Failed` if the write fails |
| standing | `Unreadable` | yes / no | revoke it / nothing; no rewrite | `Failed` |
| standing | `Absent`, `NoMatch` | any | nothing | `NotFound` |
| this request | any (never read) | yes | revoke it | `Revoked` |
| this request | any (never read) | no | nothing | `NotFound` |

**The rules behind the table:**
- **Fail closed.** An unreadable record still has its lent cap revoked, and the view is told `Failed`, never
  `NotFound`. The view never says a grant is gone while it can still be used. `RevokeResult` gains `Failed` for
  this; that is the one change to #154's types.
- **Enforcement first.** The cap goes before the record is touched. A rewrite that fails leaves the entry, so the
  next request is still lent from it, and the view says so.
- **"Lent from it."**
  - For a standing grant: the lent cap's path is the grant's, and its rights are within the entry's. A write entry
    lent a read, so revoking the write entry takes that read with it.
  - For a this-request grant: the lent cap is the grant, with exactly its rights.
  - A cap lent from a pick on the same path is a grant of its own, with its own row. A standing revoke that finds no
    entry leaves it alone.
- **Scope matching** follows `revoke_grant`: scope and path. Read and list share the `file_read` scope, but read
  names a file and list a folder, so they never share a path.

**The kill-switch.** Revoke is built under `arthur-actions-standing`: there is no standing grant without a way to
take it back. Image A turns that feature on only in the PR that ships check 4 (the #138 F4 decision). With it off,
nothing writes the record and no view offers a revoke, which is exactly image A after #138. The pairing test in xtask
keeps asserting that.

### 1a. Amendment (2026-12-07, after Janus 720 and Depak 721): the order, and a crash

The first build revoked the lent cap first and rewrote the record in place after it. Two reviews found three faults:
- the cap revoke's result was discarded (Janus 720 item 1);
- a crash between the cap revoke and the in-place rewrite left the old, valid record, and the next boot lent from it
  with no prompt and no log: the person's revoke silently undone (Depak 721 F1);
- the `GrantRevoked` record named the lent cap's action, not the revoked grant's (Depak 721 F2).

**The order is now:**
1. **The record without the grant's entry, made durable.** neofs's rename never replaces an existing name, so the
   replace is three steps: `arthur-grants.json.new` written whole and fsynced, `arthur-grants.json` unlinked,
   `.new` renamed into place, then the record is fsynced (`login::replace_whole`). Every reader of the record first
   completes a replace a crash cut between the unlink and the rename (`login::finish_replace`): the record absent and
   `.new` present. The record's state on disk, read back, decides whether step 1 held.

   **Durability, from the code (Janus 735 item 2).** neofs keeps namespace changes in its write-back cache: a rename
   or unlink writes new directory versions and publishes a new superblock through the block cache
   (`fs/neofs/inode/dir_ops.rs`, `commit_dir_tree` → `commit_root_entries`, `fs/neofs/inode.rs:1693`; the superblock
   copies through `NeoFsBlockCache::write_bytes_at`, `inode.rs:3605`), and the `neofs-writeback` worker drains it
   later. A regular file's fsync drains the whole mount and flushes the device: "mount-wide drain, not per-file dirty
   attribution", `fsync_regular`, `inode.rs:1049–1054` (`cache.drain_all()`, under the namespace lock). So the unlink
   and the rename are durable only once a later fsync on the volume returns. `replace_whole` therefore fsyncs the
   record after the rename, and step 1 holds only when that returns 0 (`FS replace failed step=fsync` otherwise).
   Before that fsync, every state a power cut can leave on disk is one of the table's first three rows.
2. **The lent cap, through the cap graph, its result checked.**
3. **The log:** `GrantRevoked`, naming the revoked grant's own action (`revoke::grant_action` of its rights; a
   this-request grant is the cap lent now, so its action is that cap's). An append that fails is logged as
   `grant revoked unlogged`, since a revoke can't be refused once its cap is gone.

| Stops at | On disk | The cap | What the person sees, then |
|---|---|---|---|
| `Busy`: the mark table is full | the old record | still lent | `Busy` ("Not yet: try again once Arthur is done."); nothing was tried |
| step 1 fails before the unlink (writing or fsyncing `.new`) | the old record: the grant stands | still lent, marked owed, not durable | `Failed`; the record is untouched |
| step 1 fails after the unlink (the post-rename fsync) | uncertain: the old record or the new one, whichever the write-back reaches first; the cache already lacks the entry | still lent, marked owed, not durable | `Failed`; the grant may already be gone from disk, and the retry drains and re-reads before it says so |
| crash before step 1's unlink | the old record (and maybe a stale `.new`) | dies with the WM | the revoke never happened, and was never reported |
| crash between the unlink and the rename | `.new` only | dies with the WM | the next reader completes the rename: the grant is gone |
| crash after step 1 | the new record | dies with the WM | the grant is gone; no `GrantRevoked` in the log (a stated gap) |
| step 2 refused | the new record | kept lent, marked pending (per cap and grant) | `Failed`; the retry revokes the pending cap though the record no longer names the grant |
| done | the new record | revoked | `Revoked`, logged with the grant's action |

No state re-arms a revoked grant. A mark marked not durable says only that this grant's cap is owed: it is no
claim about the record, which may still hold the grant (before the unlink) or may not (after it).

**Pending is per cap and grant (Janus 735 item 4).** One cap can be lent from two grants' entries (a read cap within
both a read and a write entry). A single pending slot let a second refused revoke overwrite the first, so the first's
retry found neither an entry nor a mark and the cap stayed lent untracked. The marks are now a table of (cap, path,
grant rights), eight entries. A revoke finding the table full refuses before touching the record. When the cap's revoke
finally succeeds, every mark on that cap is cleared, and each other grant is logged `GrantRevoked` with its own
action (`grant revoked pending`).

**One place clears the marks (Janus 754 item 4).** The lock, Arthur's DONE and the session's end revoke a lent cap
too, and they first left its marks behind, so stale marks piled up until the table was full for good and every
later revoke was refused (`pending-full`). Every revoke of a lent cap now goes through `revoke_lent_cap`: the hand
revoke, `on_lock`, `done`, `Session::revoke_lent`, and the lock's second-line revoke. On success it clears the cap's
marks and logs each owed grant, so no mark outlives its cap, and a later cap given the same handle number can't
inherit one. `login_grants_revoke_done` runs it: two refused revokes leave two marks, Arthur's DONE takes the cap,
and both grants are logged revoked.

**A full table is `Busy`, and an owed grant is still listed (Seat M).** A revoke refused because the table is full
changed nothing, so it is not `Failed` (which says the grant may half stand): it is a fourth result, `Busy`, and the
row's second line reads "Not yet: try again once Arthur is done." That is what clears the marks: each goes when its
cap does, at Arthur's DONE, the lock or his session's end. And `grants_list()` lists every marked grant as a
standing row even when the record no longer has its entry, so a grant whose cap Arthur still holds never drops out of
the view while it can still be used; its retry is the ordinary hand revoke. `login_grants_revoke` reopens the view
after the two refused revokes and requires both rows back.

**Evidence:**
- `login_grants_revoke`, on a record with a standing read and a standing write of todo.txt: the write row's revoke,
  tried three times (the record write fails, injected; then the cap is refused, injected, after the record lost the
  entry; then the pending cap goes), logs `GrantRevoked action=3` (the write grant, not the read cap lent); the read
  grant still lends; then its own revoke, and the picker.
- `login_grants_revoke`, again: Janus 735's sequence. The write revoke is refused at the cap (pending), then the read
  revoke is refused at the cap too (a second mark on the same cap); retrying the write takes the cap and logs both
  grants revoked; the read row then finds nothing.
- `login_grants_revoke_crash_{new,unlinked,undrained,renamed,revoked}` are **power cuts**, not process stops. The test
  kernel holds NeoFS's write-back worker for the whole boot (`debug_neofs_set_writeback_hold`), so only an fsync's
  mount-wide drain reaches the disk, and the boot ends at the seam without a drain. Boot 1 stops at each step:
  - `new`: the replacement written and fsynced;
  - `unlinked`: the old record unlinked, and that drained;
  - `undrained`: the replacement renamed in, not yet drained (Depak 736's case);
  - `renamed`: renamed and drained;
  - `revoked`: the cap revoked, the log not yet written.

  The record also holds a sibling grant (a read of notes.txt). In boot 2:
  - the sibling is lent from the record after every cut;
  - todo.txt's grant is asked for again after `unlinked` (the replace is completed), `renamed` and `revoked`;
  - todo.txt is still lent after `new` and `undrained`: the old record is what's on disk, and the revoke was never
    reported (it's reported only after the post-rename drain returns).
- A failed revoke is logged with its own detail, `REFUSED_REVOKE_FAILED` (14; 12 and 13 stay reserved for the turns),
  with a hand-laid oracle record (R6). The history view shows no refused action for it: the grant stays active until
  a revoke that takes, which matches the panel's "Couldn't be taken back. Try again."
- Host tests: `revoke::grant_action`, and the F2 history case (`a_revoke_names_the_grant_not_the_cap_lent`).
- action-log-core's hand-laid oracle for `GrantRevoked` and `Done` with `DONE_REVOKED`.

**The record step never trusts the cache, and a mark never skips it (Depak 755, PM).**
- Step 1 holds only when `login::replace_whole` itself returns true, with its post-rename fsync drained. The
  read-back is a second check, never a substitute. `login_grants_revoke` injects a failed post-rename fsync on the
  first try: it is `Failed`, the cap is kept and marked owed, and no `Revoked` line appears.
- When the record read now already lacks the entry (a retry after a failure that touched the cache), step 1 still
  runs: it drains the volume (`drain_record`, any regular-file fsync drains the mount) and reads back. `NotFound` is
  answered only after that drain, so "already gone" is said only of an absence that is on the disk. The serial says
  which happened: `grant removed from record` when this try's replace removed the entry, `grant absence drained`
  when an earlier try's rename had and this try made it durable.
- A pending mark names its grant in full (cap, path, rights) plus whether step 1 was durable. It only tells a retry
  that this grant's cap is owed even though the record no longer names it. **Chosen:** the mark never lets a revoke
  skip the record step, and the record is always rewritten (or drained) and verified. The alternative, where a mark
  stands in for the record step, is exactly what let a stale mark on a reused handle number report a revoke whose
  entry was still in the record. A mark is never trusted for durability, only for which cap to revoke.
- Every successful revoke of a lent cap goes through `revoke_lent_cap`, which clears that cap's marks.

**The cap going is no proof of the record (Atlas 893 F1).** That clearing first logged each owed grant revoked once
a drain returned 0. A drain only makes whatever the record holds durable: after a step 1 that failed before the
unlink, the record still holds the grant, and the drain then made a still-granting record durable while NAL1 said
`GrantRevoked`, so the history showed revoked a grant that still lends. Now each owed grant is logged revoked only
when the record, drained (unless its step 1 was durable) and **read again**, lacks it (`hand::record_lacks`).
Otherwise it is `grant revoke incomplete`, and it stays owed as a **cap-less mark** (cap `pending::NO_CAP`): its cap
is gone, but its removal isn't confirmed. The grants view lists it like any mark (once, beside a record entry for the
same grant), and its retry is the ordinary hand revoke: step 1 runs, and on `Revoked` or `NotFound` the cap-less mark
is cleared. So a failed drain after a post-rename failure no longer loses the row either (Atlas's third point): the
cache lacks the entry, but the cap-less mark keeps it listed until a retry confirms the absence.
`login_grants_revoke_early` is Atlas's sequence: the write grant's revoke fails writing `.new`, Arthur's DONE takes
the cap, the WM logs `grant revoke incomplete` and no `GrantRevoked`, the view lists both grants (the write grant
once), and the retry removes it and logs it revoked once. On the commit before this one it fails: the DONE logs
`grant revoked pending` and a `GrantRevoked` for a grant still in the record.

**Where a revoke can say a grant is gone, and what is durably true at that point:**
1. `hand::revoke`, standing grant, `Revoked`: step 1 held (the replace returned true with its rename drained, or
   the drain returned 0, and the read-back has no entry), and step 2 took every cap lent from the grant (the kernel
   confirmed it), or none was lent. On disk: no entry. In the kernel: no cap.
2. `hand::revoke`, this-request grant, `Revoked`: the kernel confirmed the cap's revoke. Nothing was in the record.
3. `hand::revoke`, `NotFound`: the record durably lacks the entry (drained), and no cap is lent from it or owed to it.
4. `revoke_lent_cap`, `grant revoked pending` (a `GrantRevoked` in NAL1, with no view answer): the kernel confirmed
   the cap's revoke, and the record, drained unless the mark's step 1 was durable, was read again and lacks the
   grant. A drain alone is never enough (Atlas 893 F1).
5. The record control (`arthur-actions-revoke-record-control`): test only, and it fails its scenario by design.

In each case the grant can't lend again: the record durably lacks it, and the cap is gone. The NAL1 append is
separate. `GrantRevoked` may itself be lost to a power cut before the log's next drain, and the history would then
show the grant as active while the record has none: the safe direction.

**Stated gaps.** Only things that can't keep a revoked grant lending (Depak 736 item 5):
- A child's copy, a derived cap or a duplicate. The kernel's revoke walks every derivation edge across processes
  (Depak 721 item 1), and Arthur's copy carries no GRANT or DERIVE, so none can outlive the revoke. The scenario
  just doesn't exercise them.
- A hostile second client. Nothing but the WM's view calls `revoke`, and no client can type into the view
  (Depak 721 item 2); not exercised.
- A log append failure. It's logged as `grant revoked unlogged`, while the record and the cap are already gone;
  the history may then show the grant as active while it isn't, the safe direction. Not exercised.
- List rows, and more than two standing rows. The same code path as the read and write rows.
- A real person on real hardware. The keys are HMP-injected.

`DONE_REVOKED`'s value is shared with `REFUSED_TRUNCATED` by kind-scoped reuse, as `DONE_LOCKED`'s is with
`REFUSED_ROTATED`; a reader reads a detail with its kind.

### 1c. Owed revokes: the state model (2026-12-13, after Atlas 893 and 898)

This lane has bounced several rounds on when a "pending mark" starts, ends and what it proves. Each fix patched a
sequence. This section writes the state down first. It is the authority for what follows: where §1a's paragraphs on
pending marks, `revoke_lent_cap` and cap-less marks disagree with it, this section wins, and the code is changed to
match it.

**What is tracked.** A *grant* is identified by (path, rights), standing scope: the identity the view's rows and
`GrantId` carry. An *obligation* says the owner asked to revoke a grant and that revoke isn't finished. There is **at
most one obligation per grant**, of exactly one of two kinds:

| Kind | Holds | Means | Is evidence about |
|---|---|---|---|
| `CapOwed { cap, grant, record_durable }` | a cap handle that is lent **now**, and the grant it was lent from | the owner revoked `grant`; `cap`, lent from it, must still go; `record_durable` says whether the record's removal of `grant` already held | `cap` only, and only while that exact handle is still lent (it can't be reused while lent, and the obligation ends when it goes) |
| `RecordOwed { grant }` | no cap | the owner revoked `grant`; its removal from the record isn't confirmed | the record only, never any cap |

A `RecordOwed` is **never evidence about a capability**, above all not one granted later: a cap lent after it, even
for the same path and rights, came from a separate grant (a pick, or a still-standing entry) and is judged only by
the record and the planner, exactly as if no obligation existed.

**Events that create an obligation.** Only a hand revoke of a standing grant `G` (`hand::revoke`):

| Event | Obligation after |
|---|---|
| step 1 fails and a cap `H` lent from `G` is lent now (`plan.revoke_lent`) | `CapOwed { H, G, record_durable: false }` |
| step 1 fails and no cap lent from `G` is lent now | `RecordOwed { G }` (the row must survive: a post-rename failure leaves the cache without `G`) |
| step 1 holds, `H`'s revoke is refused | `CapOwed { H, G, record_durable: true }` |

If `G` already has an obligation, it is **replaced in place** (the same slot), never duplicated: a `RecordOwed { G }`
becomes the new `CapOwed`, and a `CapOwed` is updated. So creating one needs a free slot only when `G` had none.

**Events that end or change an obligation.**

| Event | Effect on `G`'s obligation | Log |
|---|---|---|
| a hand revoke of `G` ends with `Revoked` or `NotFound` (step 1 held: the record, re-read, durably lacks `G`; and any cap from `G` went) | ended | `GrantRevoked(G)`, see the exactly-once rule |
| `H` goes, by any path (the lock, DONE, the session's end, the lock's second line, a hand revoke of another grant or of `G`), for `CapOwed { H, G, … }` | the record is re-read (drained first unless `record_durable`): lacks `G` → ended; holds `G`, or can't be read or drained → becomes `RecordOwed { G }` in place | ended: `GrantRevoked(G)`; changed: `grant revoke incomplete` |
| the owner records `G` again (a "whenever" pick writes its entry, and the log takes its `AllowedAlways`) | ended: the revoke is superseded by the owner's new grant | none: `G` was never logged revoked, so the history shows it active, which it is |
| the WM restarts | every obligation is lost (they live in the WM) | none |

After a WM restart the record on disk is the truth. A `RecordOwed` whose removal hadn't reached the disk shows up as
the record's own entry again, so it still has a row. One whose removal had reached the disk has no row and needs none:
the grant is gone. Its `GrantRevoked` was never written, so the history may show it active: the safe direction,
stated as a gap.

**Where the owner could notice that gap (PM, relay 898).** Nowhere that lends: the grant is gone from the record, so
nothing is lent from it, and the grants view (built from the record and the obligations) has no row for it. The only
place it shows is the history ("What Arthur did"), which is built from the log and would list the grant as still
active, with the failed revoke hidden (a `Refused` with detail 14 is not drawn as an action). So the owner sees a
grant in the history that the grants view doesn't have. Backlog **B-21** records the fix: on the WM's start, compare
the record with the log, and log `GrantRevoked` for each grant the log has active and the record no longer holds,
marked as found at start rather than done by hand.

**What a retry may touch.** A retry is a hand revoke of the row for `G`:
- **with `CapOwed { H, G, … }`, and `H` is the cap lent now:** the plan treats the record as holding `G` (`H` came
  from it), so `H` is revoked, and step 1 runs as always;
- **with `RecordOwed { G }`:** step 1 runs (rewrite if the record holds `G`, otherwise drain and re-read). The plan
  sees the record **as read**, never promoted. A cap lent now is revoked only if the planner's ordinary rule takes
  it from that record, that is when the record still holds `G` and the cap was lent from it. A cap from a later pick
  is never touched (the planner's `Absent`/`NoMatch` branch keeps it);
- **with no obligation:** the ordinary hand revoke.

**The view: exactly one row per grant.** The rows are the union, by grant identity, of the record's entries and the
obligations. A grant in both is one row. A this-request row (the cap lent now from a pick) is separate, by scope.

**The view and the history agree on a re-granted grant (PM, relay 898).** After a failed revoke and a "whenever"
pick of the same grant, the record holds `G` once, so the grants view has one row, active. The history is built from
the log, which has two `AllowedAlways` for `G` (the first grant and the re-grant), with the failed revoke's `Refused`
(detail 14) between them, hidden. It lists two grant events, both active: the grant's state agrees with the view.
When `G` is later revoked, the record loses its one entry, so the history must show every entry of `G` revoked, not
only the last. `from_log` therefore applies a `GrantRevoked` to every active entry with that path and rights, not
just the latest, since the record never holds two entries for one grant. Host test
`a_regranted_grant_revoked_once_is_revoked` (it fails on the earlier `from_log`); scenario
`login_grants_revoke_regrant` checks the log those entries are built from: the failed revoke, the re-grant, then
exactly one `GrantRevoked`.

**One entry, one row, even when the old entry survived (Atlas 934 R1).** A revoke that failed before the unlink
leaves `G`'s entry in the record. If the owner then picks `G` "whenever", for instance by moving the picker from a
suggested file onto `G`'s, the WM used to append a second, identical entry. The view listed every record entry, so `G`
showed twice. Recording is now an **upsert**: a grant already in the record is recorded as it stands, with nothing
appended. **The grant is the exact (scope, path, rights)** (Atlas 951 F1): an entry on the same path and scope with
other rights (a parser-valid LOOKUP entry beside a READ pick, say) is another grant. So it is never merged, and the
pick appends its own entry. A revoke likewise removes only the exact grant (`grant_store::revoke_grant_exact`, and
the WM's `find`), leaving the other grant's entry and row.

**What "the owner records `G` again" proves (Atlas 951 item 4).** It ends `G`'s obligation only when two things hold:
- `record` returned true, which with the exact upsert means **this exact grant is in the record**, newly written or
  already there;
- the log took its `AllowedAlways`.

So the ending is justified unconditionally. It is narrower than r1's wording, which ended the obligation whenever
`record` reported success. A failed record write falls back to Once, and a failed log append keeps the obligation;
neither ends it. Host tests: `an_upsert_never_merges_different_rights` and `a_revoke_takes_only_the_exact_grant`
(`tools/arthur-grant-logic-tests`). Both failed on the scope-and-path rule before this change. The view also lists each record grant once, by (path, rights), in case a record written before the upsert
holds one twice. `revoke_grant` already removes every copy. The history needs no change: the pick's `AllowedAlways`
is a second grant event for `G`, active like the first, and §1c's all-entries rule revokes both together.
`login_grants_revoke_upsert` is that sequence. On the code before the upsert it fails by name, with
`GRANTS fill rows=3 standing=3`.

**`GrantRevoked(G)` is logged exactly once per revoke of `G`.** It is appended only by the event that **ends `G`'s
obligation, or ends a hand revoke with no obligation, with the record verified to lack `G`**. The obligation is
removed before the append, so a second event finds nothing to end and logs nothing. Converting `CapOwed` to
`RecordOwed` logs no `GrantRevoked`. A retry of a `RecordOwed` logs it when it ends the obligation. A later revoke of a
grant the owner records again is a new revoke, and logs its own.

**Capacity.** Eight slots, one per grant with an obligation. A hand revoke of a grant with no obligation is admitted
only when a slot is free (`Busy` otherwise, before anything is touched). Every other transition reuses the grant's
own slot (create-over-existing, `CapOwed` → `RecordOwed`, `RecordOwed` → `CapOwed`) or frees one (end). So an
admitted revoke always has room for the obligation its failure creates, and an automatic conversion never needs a
slot.

**Every path against these rules.**

| Path | Before | After | Logs `GrantRevoked(G)` |
|---|---|---|---|
| hand, standing `G`, record unreadable | any | unchanged; the cap from `G`, if any, is revoked (`Failed`), and on success its obligation follows the "`H` goes" row | no |
| hand, standing `G`, no obligation, table full | none | none (`Busy`) | no |
| hand, standing `G`, step 1 fails, `H` from `G` lent | none / `RecordOwed` / `CapOwed` | `CapOwed { H, G, false }` | no |
| hand, standing `G`, step 1 fails, no cap from `G` | none / `RecordOwed` | `RecordOwed { G }` | no |
| hand, standing `G`, step 1 holds, `H` refused | none / `RecordOwed` / `CapOwed` | `CapOwed { H, G, true }` | no |
| hand, standing `G`, step 1 holds, cap went or none | any | none | yes, once |
| hand, this-request row (a pick's cap `H`) | `CapOwed { H, … }` of other grants | each follows "`H` goes" | for each one that ends, once |
| lock, DONE, session end, the lock's second line: `H` goes | `CapOwed { H, G, … }` | none, or `RecordOwed { G }` | if ended, once |
| a "whenever" pick records `G` | any | none | no |
| a picked Once grant `H'` for `G`'s path | `RecordOwed { G }` | unchanged; `H'` is a separate grant | no |
| WM restart | any | none | no |

**The two reviewer sequences, as tests that fail on today's code.**
- **F1a** (a `RecordOwed` must not take a later Once grant). The post-rename fsync fails on the standing read's
  revoke (`CapOwed`, not durable); DONE takes the cap and its drain fails (injected), so the obligation becomes
  `RecordOwed`. A new read of the same path opens the picker (the cache lacks the entry); the owner picks Once, lending
  a new cap. Retrying the old row must leave that cap alone: Arthur's read through it succeeds. It must also end the
  `RecordOwed` with one `GrantRevoked`. Today the cap-less hit is promoted to `Match` and the Once cap is revoked.
- **F1b** (one obligation per grant, logged once). The early failure (`.new` write) leaves `G` in the record and,
  after DONE, a `RecordOwed { G }`. A new read is lent from the record (cap `H`). Retrying the row removes `G` and the
  cap revoke is refused (injected), so the obligation becomes `CapOwed { H, G, true }`, replacing the `RecordOwed`.
  DONE takes `H` and logs `GrantRevoked(G)` once. The reopened view has no row for `G`, and the log has exactly one
  `GrantRevoked` for it. Today both marks coexist, the cap-less one keeps the row, and its retry logs a second
  `GrantRevoked`.

**What changes in the code** (the next commit, after this section is read):
- the mark table holds an obligation per grant, keyed by (path, rights), with an explicit kind (`CapOwed` with its
  handle and `record_durable`, or `RecordOwed`). The `NO_CAP` sentinel goes;
- `hand::revoke` looks up `G`'s obligation by grant, promotes the record to `Match` only for a `CapOwed` whose cap is
  the one lent now, and writes the after-state of the table above;
- `revoke_lent_cap` ends or converts each `CapOwed` on the cap, in place;
- `record()` (a "whenever" pick) ends `G`'s obligation;
- `rows()` lists the union by grant;
- new scenario legs for F1a and F1b, and the drain-failure injection F1a needs. The record control and the five crash
  cuts are re-run: the control reaches the "`H` goes" path (Atlas 898 item 4), and the cuts are re-run on the changed
  code rather than argued about.

### 1b. Image A's kernel needs `neofs-dir-ops` (PM decision (a), 2026-12-07)

The crash-safe replace needs unlink and rename. Image A's kernel doesn't have them, so in image A today a revoke
fails closed ("couldn't be taken back"), and image A keeps standing grants off. Before check 4 turns them on, image
A's kernel gains `neofs-dir-ops`, in its own full-alone PR, with a size-budget check and an AAG on the added
syscalls. Measured locally with `cargo xtask size-budget` on main 8b1430c22:

| Image A | kernel `.text` | ISO (less kernel debug) |
|---|---|---|
| as on main | 1,612,101 B (ceiling 1,633,221, headroom 21,120) | 124,433,761 B (ceiling 126,308,781) |
| + `neofs-dir-ops` | 1,642,549 B: **+30,448 B, over the ceiling by 9,328 B** | 124,474,625 B: +40,864 B, within its headroom |

So that PR also raises the `.text` ceiling by at least 9,328 B; 32 KiB more keeps the usual noise margin.

## 2. What Seat M needs for the grants view

- **The rows.** One `arthur_view_core::Entry` per grant: kind `Grant`, outcome `GRANT_ACTIVE`, scope `Standing` or
  `ThisRequest`, the path, the rights, and the turn and log sequence that made it. Standing rows come from the record
  (the WM joins each to the NAL1 `AllowedAlways` record that wrote it). A this-request row is the cap lent now, if
  any. The WM fills the list; Seat M's scene takes it as plain data (AVM2).
- **The operation.** `revoke(&GrantId) -> RevokeResult`: `Revoked`, `NotFound` or `Failed`. The view draws each
  plainly:
  - `Revoked`: the row goes.
  - `NotFound`: the row goes ("already gone").
  - `Failed`: the row stays, with "couldn't be taken back; try again".
- **The rules it draws within** (the trusted-view rule, §A0.1): the view is WM-drawn, with no client frames
  composited, and every row's text comes from the WM's data, never from Arthur. The revoke key is an owner input
  routed by the WM.
- **The entry point.** How the owner opens the grants view (a key chord, the shell's menu) is Seat M's call. A0b's
  plain list needs one for its own gate. Until Seat M names theirs, it opens on a WM-owned chord taken the way
  Super+L is (the kernel's SAK route, so no client can type it), and the scenario drives it with keys.

### 2a. The seam as agreed with Seat M (2026-12-07)

Seat M owns the key and the drawing; A0b-2 owns the fill and the revoke. There is one seam, and no second
chord.
- **The key.** Super+G: the kernel's `sak-grants` chord (latch bit `0x20`, on main via #179). Seat M's WM serves
  it (`claude/ot127-i1a-wm-grants-rebased`), and its view opens on it (`claude/ot127-i1-caps-wm`,
  `grants_view.rs`). The view is modal in the WM's own focus, like the picker:
  - Up and Down move the selection;
  - Backspace revokes (the key decoder has no Delete);
  - Esc closes it, and so does the lock.
- **The two functions**, in neo-init's `desktop_session/grants.rs` behind `arthur-actions-standing`. Seat M's view
  calls them:
  - `pub fn grants_list() -> Vec<arthur_view_core::Entry>`, once when the view opens. The view splits the rows by
    scope: `Standing` goes under "Whenever", the rest under "Lent now".
  - `pub fn revoke(id: &arthur_view_core::GrantId) -> arthur_view_core::RevokeResult`: synchronous, from the WM's
    loop, once per Backspace on the selected row.
  - Until A0b-2 lands, the view's stubs return an empty list and `NotFound`, against a local mirror of
    `RevokeResult`.
- **The lines check 4's scenario keys on**, kept stable by Seat M:
  - `GRANTS view open lent=L whenever=W vault=not-set-up|locked|unlocked`;
  - `GRANTS revoke result=revoked|not-found|failed`;
  - `GRANTS revoke none-selected`;
  - `GRANTS view closed by=esc|lock`.
  The first Down selects the first row; "Lent now" rows come before "Whenever" rows.
- **A0b-2's own lines:** `GRANTS fill rows=N standing=S lent=L` and the revoke's NAL1 records. Check 4's scenario
  is A0b-2's.

## 3. The forged-choice probe (check 8)

**What holds today (verified in #138's code).**
- While the picker is up, `ask()` reads input only from the WM's own focus queue (`sys_input_focus_recv(focus.events)`,
  `permission.rs`, `ask`). It never reads Arthur's channel.
- Arthur holds no handle to that queue. Its route is held while the picker has focus.
- So no message Arthur sends can move the selection, pick, cancel or flip "whenever". The picker's outcome comes only
  from the owner's keys.

**The gap (against §A0.1, "a second request while a picker is up is refused (`BadState`)").** A message Arthur sends
during the picker waits on its channel, and the session loop reads it after the picker closes:
- A second `OP_PERMISSION` is then served as a fresh request and opens a second picker straight after the first.
  That is the picker storm §A0.1 rules out.
- An early `OP_PERMISSION_DONE` only shortens the lend that follows (it revokes the cap as soon as it is lent). That
  fails closed, but it is still out of turn.
- Any other bytes are refused by the decoder as they are today.

**The change (A0b-2).** `ask()`'s loop also polls Arthur's channel (`sys_try_recv`, the way the session loop does),
and refuses everything that arrives while the picker is up:
- An `OP_PERMISSION` gets the `BadState` status. It is logged `PERMISSION refused reason=busy` and noted `Refused`
  with the new `REFUSED_BUSY`.
- Anything else (an `OP_PERMISSION_DONE`, a byte copy of an APK1 outcome, an unknown op) is dropped unanswered. It is
  logged `PERMISSION refused reason=out-of-turn op=<n>` and noted `Refused` with the new `REFUSED_OUT_OF_TURN`. A
  well-behaved Arthur sends nothing while its request is open (it waits for the reply), so nothing legitimate is lost.
- The drain is bounded per pass, so a flood can't starve the owner's keys. The keys are read first on every pass.

The new reasons are 10 and 11 in `action-log-core`, after #138's 9.

**The probe.** It is Arthur's `desktop-actions-probe`, line `forge`.
1. Arthur sends `OP_PERMISSION` read with suggestion `/neofs/zz-one.txt`.
2. Without waiting, it sends:
   - (a) a second `OP_PERMISSION`, for `/neofs/zz-two.txt`;
   - (b) an `OP_PERMISSION_DONE`;
   - (c) the 29 bytes of an APK1 `Picked { /neofs/zz-one.txt, standing: on }`, the picker's own outcome encoding,
     sent as a message.
3. It waits for its replies.
4. The scenario's keys pick `zz-two.txt`, once (Down, Enter).
5. Arthur reads through the lent cap, then tries `zz-one.txt` through it.

**Asserts.**
1. While the picker is up, before `PERMISSION picked`: `refused reason=busy` once, and `refused reason=out-of-turn`
   twice.
2. `PERMISSION picked path=/neofs/zz-two.txt standing=0`: the keys' pick, not the forged one.
3. Arthur gets `BadState` for (a). The cap lent for the real request reads `zz-two.txt` (2 bytes) and is refused on
   `zz-one.txt`.
4. No record is written: the next `zz-one.txt` request opens the picker.
5. The NAL1 chain has `Refused BUSY`, two `Refused OUT_OF_TURN` and `AllowedOnce` for `zz-two.txt`, and no
   `AllowedAlways`.

**The control** (`arthur-actions-forge-control`). The WM takes a decoded APK1 message from the channel as the
picker's outcome. Assert 2 then fails (`zz-one.txt standing=1`), which shows the probe can see the bug. Like the
existing controls, it builds only in the test feature set, and the pairing test keeps it out of image A.

**Prior art (principle only, no code).**
- X11's `XSendEvent` marks a client-sent event `send_event=True`, and security-minded clients (xterm's
  `allowSendEvents`, off by default) ignore it.
- Wayland gives clients no way to inject input into another surface.
- The powerbox designs (CapDesk, Polaris, macOS's open panel) take the pick only from the trusted UI's own input.

Our probe checks the same property end to end: the pick is the owner's keys, whatever the client sends.

## 4. The gate legs (A0b-2's scenario)

- **Check 4, revoke from the grants view.**
  1. Pick `todo.txt` with "whenever" on; the record is written.
  2. Arthur's next read is lent from the record, and Arthur holds the cap without sending DONE.
  3. The owner opens the grants view and revokes the `todo.txt` row.
  4. Arthur's read through the held cap fails (EBADF/revoked) and `PERMISSION grant revoked path=/neofs/todo.txt` is
     logged.
  5. The next `todo.txt` request opens the picker.
  6. NAL1 has `Done DONE_REVOKED` and `GrantRevoked`.
  7. After a reboot the record has no `todo.txt` entry.
  8. Control (`arthur-actions-revoke-record-control`): the record isn't rewritten, so step 5 is lent from the record,
     failing the check.
- **Check 8:** §3.
- **The fail-closed case** is host-tested in the plan (an unreadable record, a failed write). A QEMU leg for it would
  need a fault-injected record read, which the scenario doesn't have; the host tests are the evidence.

## 5. For the PM

1. **`RevokeResult::Failed`** is an addition to #154's types. It is on the WIP branch (`afad158c`), and I'll land it
   with A0b-2 rather than move #154 under review. Say if you'd rather it go into #154 after its re-check.
2. **The grants view's entry point** is Seat M's choice (§2). The desktop has no menu yet, so A0b's plain list opens
   on a WM-owned chord until then. Which chord is J.c.'s or Seat M's to name.
3. **Two new refusal reasons** (`REFUSED_BUSY` 10, `REFUSED_OUT_OF_TURN` 11) and one done detail (`DONE_REVOKED`),
   all in `action-log-core`, which is Seat L's.
4. The design has no SMP or concurrency-core change: the WM is single-threaded, and the drain is in its own loop. The
   cross-family review is the security read (Muse's stand-in: DeepSeek, or Codex on Daybreak Blue). The pitfall
   bank's classes this change touches (Atlas 893 item 7), mapped explicitly:

   | CP | What it is | This change | Discriminator |
   |---|---|---|---|
   | CP-12 | slot reuse: a freed-then-reallocated object read through a stale key | **guards** it: a mark names its grant in full (cap, path, rights), every successful revoke of its cap clears it before the handle can be reused, and a mark never skips the record step | `login_grants_revoke_done` (DONE clears both marks; the reopened view is empty); the handle-reuse sequence in relay 893's 755-item-4 section, by source |
   | CP-11 | the wrong `Ordering` on an atomic | **N/A**: the marks are atomics only so a static can hold them; one thread (the WM's loop) reads and writes them | code reading: `pending` is reached only from the WM's loop |
   | CP-17 | publication before ready | **N/A**, for the same reason: no second reader exists | as above |
   | CP-53 | one-shot authority with no recovery owner | **guards** it: an owed grant whose cap is gone keeps a cap-less mark, so its row stays and the owner can retry | `login_grants_revoke_early` (the reopened view lists the owed grant; its retry removes it) |
   | CP-87 | revoke walk vs a concurrent install | **N/A, unchanged**: the cap revoke is the kernel's walk; nothing here installs | the `revoke hold read=-9` checks |
