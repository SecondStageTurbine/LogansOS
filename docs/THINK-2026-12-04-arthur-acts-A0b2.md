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
   `.new` renamed into place (`login::replace_whole`). Every reader of the record first completes a replace a crash
   cut between the unlink and the rename (`login::finish_replace`): the record absent and `.new` present. The
   record's state on disk, read back, decides whether step 1 held.
2. **The lent cap, through the cap graph, its result checked.**
3. **The log:** `GrantRevoked`, naming the revoked grant's own action (`revoke::grant_action` of its rights; a
   this-request grant is the cap lent now, so its action is that cap's). An append that fails is logged as
   `grant revoked unlogged`, since a revoke can't be refused once its cap is gone.

| Stops at | On disk | The cap | What the person sees, then |
|---|---|---|---|
| step 1 fails | the old record | still lent | `Failed` ("couldn't be taken back; try again"); nothing changed |
| crash before step 1's unlink | the old record (and maybe a stale `.new`) | dies with the WM | the revoke never happened, and was never reported |
| crash between the unlink and the rename | `.new` only | dies with the WM | the next reader completes the rename: the grant is gone |
| crash after step 1 | the new record | dies with the WM | the grant is gone; no `GrantRevoked` in the log (a stated gap) |
| step 2 refused | the new record | kept lent, marked pending | `Failed`; the retry revokes the pending cap though the record no longer names the grant |
| done | the new record | revoked | `Revoked`, logged with the grant's action |

No state re-arms a revoked grant. The pending marker holds only while that cap is still the one lent now: if
Arthur's DONE revokes it first, nothing is left to do, and the record already has no entry.

**Evidence:**
- `login_grants_revoke`, on a record with a standing read and a standing write of todo.txt: the write row's revoke,
  tried three times (the record write fails, injected; then the cap is refused, injected, after the record lost the
  entry; then the pending cap goes), logs `GrantRevoked action=3` (the write grant, not the read cap lent); the read
  grant still lends; then its own revoke, and the picker.
- `login_grants_revoke_crash`: boot 1 stops between the unlink and the rename (the `grants-revoke-crash-test` seam);
  boot 2 completes the replace and opens the picker, never lending from the record.
- Host tests: `revoke::grant_action`, and the F2 history case (`a_revoke_names_the_grant_not_the_cap_lent`).
- action-log-core's hand-laid oracle for `GrantRevoked` and `Done` with `DONE_REVOKED`.

**Stated gaps** (Depak 721 item 6, still not exercised): a child's copy, a derived cap or a duplicate; a real power
cut (the crash leg stops the WM, it doesn't cut the disk); a hostile second client; a log append failure; write and
list rows beyond the write grant above; a real person on real hardware. `DONE_REVOKED`'s value is shared with
`REFUSED_TRUNCATED` by kind-scoped reuse, as `DONE_LOCKED`'s is with `REFUSED_ROTATED`; a reader reads a detail
with its kind.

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
   pitfall bank doesn't apply. The cross-family review is the security read (Muse's stand-in: DeepSeek, or Codex on
   Daybreak Blue).
