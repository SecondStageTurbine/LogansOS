<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 476, #138 OT-125 A0a code re-check, round 3 (Dexter)

Reviewed head: `claude/ot125-a0a-actions-image-a` at
`d1456dd42ea5b963efdc1677e1909d169923a80c` (`d1456dd4`).
Fix range: `58cd087b..d1456dd4` (eight commits, 17 files, +972/−128). Base: `f156f72e`.
Dispatch: `Plans/DISPATCH-2026-12-04-relays-476-477-pr138-recheck-2.md`, Section 476.
Reviewer: Dexter (DeepSeek). This is a review only: no file on the PR branch was changed.
Worktree: `/home/logans/workers/dexter` (this RETURN's branch). The PR head was read in a detached
review worktree, `/tmp/pr138-r2`, created from that tree; nothing from it was committed.

**Gate evidence checked.** CI run
[`47409989262`](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47409989262) is on exactly
`d1456dd42ea5b963efdc1677e1909d169923a80c`, `conclusion: success`: all four QEMU shards (1/4–4/4),
`Host Tests, Format & Lint`, `Build Checks (product build, feature clippy, SPDX, identity)`, the product
kernel boot, the RNG seed boot, the decoder fuzz; `Batch report` is skipped on a plain PR run. Locally at
the head: `cargo test -p picker-core` = 21 passed; `cargo test -p atrium-logic-tests` = 169 passed;
`cargo test -p xtask every_permission_refusal_goes_through_the_recorder` = 1 passed.

## Verdict

| Item | Status |
|---|---|
| N1 — the undo record's read bound is the record's, not the data's; 16 KiB + a long path | **PASS** |
| Every refusal is recorded; one exit; the host guard | **PASS** (with two small notes) |
| The decision byte — byte oracle, G/N, N-then-nothing, G-then-one grant, no session end | **FAIL** (two gaps; the rest passes) |
| ADR-060's amendment matches the code | **PASS** |
| Nothing weakened in the fix range | **PASS** |

N1 is fixed, and the refusal recording is real (the xtask guard fails on the old unrecorded
non-UTF-8 return when I put it back). The decision byte has no hand-laid byte oracle, and image A's
live lend path (`lend_decided`) is not the one the host tests exercise: after `G` it parks in a
blocking `sys_grant` with no deadline, so the "`G` and then no grant" case is a WM stall, not a
refusal. The `N` path is also not exercised anywhere, and the seat's reason for that ("the `R` wait
blocks") is contradicted by the code. Details below.

## Checklist

### N1 — PASS: the record is read under its own bound, and the exact-16 KiB boundary round-trips.

- `undo::RECORD_MAX = HEADER_LEN + PATH_MAX + DATA_MAX` = 16,655: `userland/picker-core/src/undo.rs:31-34`.
  `PATH_MAX` is 255 (`userland/picker-core/src/lib.rs:114`) and `valid_path` bounds the path at that
  (`lib.rs:145-158`), so no valid record exceeds it.
- `read_all` now takes the caller's `max`, and the check is the *data's* length against it:
  `undo.rs:70-92`, the `if data.len() > max` at `:88-90`. A file of exactly `max` is `Ok` (the next
  read returns 0), which is the old off-by-the-header bug's fix.
- `read_undo` passes `RECORD_MAX`: `userland/neo-init/src/desktop_session/permission.rs:309-315`
  (`read_checked(UNDO_RECORD, RECORD_MAX)` at `:311`), and `read_checked` hands that `max` straight to
  `read_all` with no second cap: `permission.rs:402-411`. `keep_for_undo` still reads the target file
  under `DATA_MAX` (`:289-300`, `read_checked(path, DATA_MAX)` at `:291`).
- KAT: `the_largest_record_reads_back_whole`, `userland/picker-core/src/tests.rs:381-420`. It builds a
  16 KiB copy under a 255-byte path, asserts the encoded record is exactly `RECORD_MAX` (16,655) and
  lays the 16-byte header out by hand (`:396-402`), reads it back whole under `RECORD_MAX` and asserts
  `decode` returns the record (`:405-410`), then asserts the same bytes are refused under `DATA_MAX`
  (`:413-419`) — i.e. the old behaviour, so the test fails without the fix. The old call sites in
  `the_undo_copy_is_refused_on_any_failed_read` were updated to the new signature (`tests.rs:349-375`).
- **Concrete input:** a write to `/neofs/notes.txt` (16-byte path) whose file is exactly 16,384 bytes
  now produces a 16,416-byte `AUN1`; `arm_undo` reads it back (it used to be refused as `TooLarge` at
  16,384), so the write is lent and the copy can be undone. A 255-byte path gives the full 16,655.

### Every refusal is recorded — PASS, with two small notes.

- One exit: `serve` (`permission.rs:561-575`) is `decide(...)` plus `match`; every refusal in `decide`
  is a `Decision::Refuse` (18 `return refuse(Refusal::…` sites at `permission.rs:653-793`), the undo is
  `Decision::Recorded(undo(intent))` (`:687`, and `undo` records its own refusals), and the one answer
  built is the lend's (`:796-800`). `serve` sends `Decision::Refuse(why, path, intent)` through `refuse`
  (`:579`).
- The exit: `refuse` (`permission.rs:594-614`) logs the line (`:595`), then appends the record through
  the shared `note` (`:596-597`, `record.kind() as u8`, `action`, `reason`, `path`, `intent`), then
  answers. `Refusal` maps all 11 variants to a record kind + reason and a distinct line:
  `userland/picker-core/src/refusal.rs:14-106` (`ALL` at `:60-72`, `record` at `:75-89`, `line` at
  `:91-105`). `Locked`/`Cancelled` are `Denied` (kind 4); the rest are `Refused` (kind 6); only
  `Cancelled` has reason 0. `REFUSED_UNLOGGED` (10) is new: `userland/action-log-core/src/lib.rs:90-92`.
- The host table test is exhaustive by construction: `every_refusal_leaves_a_record_and_a_line`,
  `picker-core/src/tests.rs:464-518`. Its `slot` match has no wildcard (a new variant does not compile
  until it is listed), it asserts every slot is seen once, that each record is a well-formed NAL1 record
  of the right kind, that reason 0 is only `Cancelled`, and that all 11 lines are distinct.
- The xtask guard is real: `every_permission_refusal_goes_through_the_recorder`,
  `tools/xtask/src/main.rs:30905-30946`, slices `decide`'s body and requires every `return` to be
  `return refuse(Refusal::` or `return Ok(Decision::`, then forbids a hand-built `Answer`, `note(REFUSED`,
  `note(DENIED`, and the two status constants in `decide`. I put the old unrecorded non-UTF-8 return
  back (`return Ok(Decision::Recorded(STATUS_PERMISSION_PATH))`) and the test failed with "decide()
  answers a refusal itself: STATUS_PERMISSION_PATH"; the edit was reverted (`/tmp/pr138-r2` clean).
- The QEMU leg now records the encoding refusal: `lockqueue` sends a 1-byte `0xff` path behind the
  lock; the serial expects `PERMISSION refused reason=encoding` and `status=33 read=-`
  (`tools/xtask/src/login_scenarios.rs:319-323`, `:1519-1523`), and the chain expects
  `Refused, action 1, REFUSED_PATH, "?"` (`:1684-1692`).
- **Note 1 (pre-existing, one line):** `undo`'s `note(UNDONE, …)` failure path returns
  `STATUS_PERMISSION_DENIED` without appending a `Refused` record (`permission.rs:359-363`). It cannot
  append one to a log that just refused the `Undone`, so this is the "log is broken" case, not a new
  hole; the item's one-exit claim covers the request refusals, and this is the undo's own path.
- **Note 2 (guard is a heuristic, not a proof):** the xtask scan would allow
  `return Ok(Decision::Recorded(<literal>))`, which would bypass the recorder; the real code's only
  `Decision::Recorded` is `undo(intent)` (`:687`), which records. The picker table test is the proof of
  completeness for the *reasons*; the xtask scan is the proof for *returns in this function*, and it
  catches the specific old shape. Worth a comment in the test if the PM wants the limitation written
  down.

### The decision byte — FAIL (two gaps; the G/N behaviour itself passes).

What is there and passes:

- Encoding: `LEND_GRANT = b'G'`, `LEND_NONE = b'N'`, one byte after the client's `R`, before the grant:
  `userland/libneo/src/atrium_lend.rs:88-92`; the state machine at `:107-145` sends `N` and stops when
  `may()` is false (`:121-128`, no grant after `N`), and sends `G` then calls `grant()` with no retry
  between (`:130-139`; `NotReady` after `G` is `Failed`, `:135-138`). The bytes go out in that order.
- Arthur's side: `userland/neo-arthur/src/showcase_surface.rs:1272-1285` reads exactly one decision
  byte; `_ => return Err(47)` at `:1283`; `N` returns `STATUS_PERMISSION_DENIED` with no cap and does
  not read a grant (`:1280-1282`); `G` reads exactly one `sys_recv_grant` (`:1285`) and acks `A`.
- `N` is followed by nothing on both sides: the WM returns right after the `N` (`desktop_session.rs:5171-5173`
  for image A; `atrium_lend.rs:121-128` for the client table), and Arthur returns right after reading it.
- The host tests: `tools/atrium-logic-tests/src/lend_kats.rs:174-334`, including the lock at a retry
  before `R` (`:243-269`), the lock while the decision byte waits (`:271-290`), `G` then one grant with
  no retry between (`:292-315`), and a `grant` that breaks the contract after `G` being a failure, not
  a retry (`:317-334`). They pass (169 tests).

**Gap D1 — no hand-laid byte oracle.** `grep` over the head finds `LEND_GRANT`/`LEND_NONE` only in the
two definitions and their users. The assertions are `assert_eq!(io.sent, [LEND_NONE])` /
`[LEND_GRANT]` (`lend_kats.rs:266, 287, 307`), i.e. the same constants the implementation uses: changing
`LEND_GRANT` to any other byte keeps every host test green and leaves the ADR claiming `G`. The
dispatch asks for a hand-laid byte oracle; none exists (the hand-laid vector in this range is the
`AUN1` header in `tests.rs:396-402`, which is item N1, not this byte). **Concrete fix:** pin the
literals where the encoding is defined, e.g. `assert_eq!(LEND_GRANT, b'G'); assert_eq!(LEND_NONE, b'N');`
and have the mock channel assert `[0x4e]` / `[0x47]`, not the constant.

**Gap D2 — image A's live path is not the host-tested one, and "`G` then no grant" is a park, not a
refusal.** Image A has no `atrium-apps`, so the caller uses `permission::lend` →
`lend_decided` (`userland/neo-init/src/desktop_session.rs:5153-5177`), not `atrium_lend::Decision`.
`lend_decided` sends `G` and then calls the **blocking** `sys_grant` with no deadline and no
`between`/`guard_input` (`:5174-5176`). If the peer reads `R`/`G` and then does not call
`sys_recv_grant`, the WM parks in `Channel::grant` (`kernel/src/ipc/mod.rs:500-553`, the park at
`:541-552`) and never reaches `recv_control(A)` or the session loop, so it is not "refused without
ending the WM's session" — the desktop stops with `LOCKED` never set and no lock screen painted. The
client-table path is bounded (`desktop_session.rs:3447-3458`, `sys_try_grant` with `REPLY_NS`), but
that is not image A. This is the same blocking-grant shape the old `grant_over` had (`:5138-5142`), so
it is not introduced here, but the item claims the case is handled, and it is not.
**Falsification test:** add a probe that reads the decision byte `G` and then yields without
`sys_recv_grant`; press Super+L. If the WM logs `LOCK locked` and paints the lock, this read is wrong.
If it does not, the claim fails as stated; the fix is to make image A's grant step the bounded
`sys_try_grant` loop (or route image A through `Decision`/`lend()` so there is one tested
implementation instead of two).

**Gap D3 — the `N` path is not tested, and the seat's reason for that is wrong.** The PR/seat says
this boot test's WM waits for `R` in a blocking call, so the lock cannot engage inside the handshake.
Under `feature = "login"` (image A and the boot test both have it) `recv_control` polls
`sys_try_recv` and calls `lock::guard_input()` on every `EAGAIN`
(`desktop_session.rs:5189-5203`, the call at `:5196`). `guard_input` takes the SAK and calls
`lock_input` (`desktop_session/lock.rs:294-305`, `:303`), which sets `LOCKED` and calls
`permission::on_lock()` (`lock.rs:311-317`); `on_lock` revokes the cap lent now
(`permission.rs:227-234`), so `may_grant` (`:239-241`) is false and `lend_decided` sends `N`
(`:5171-5173`). The seat's own comments say the same: "the wait for it serves the lock"
(`permission.rs:815-817`) and "the wait for it serves the lock, whose transition may have revoked
`handle`" (`desktop_session.rs:5146-5148`). The boot test has `desktop-pointer`
(`tools/xtask/src/main.rs:9567-9573`), so Super+L during an `R` hold reaches this. So the lock *can*
engage inside the handshake in QEMU; a leg is possible, not impossible. No scenario holds `R`: the
`lockqueue` leg sends the request behind the lock and is refused before any lend
(`login_scenarios.rs:319-323`), so `N` — the path the new byte exists for — is code-read only for
image A's implementation (the host tests cover `Decision`).
**Falsification/leg:** a `holdready` probe (send the request, wait before sending `R`), then
`PAUSE, HMP_SUPER_L`; expect the WM's `PERMISSION lend decision=none`, Arthur's `status=33` with no
cap, the kept cap's read failing, and the chain holding `Done DONE_LOCKED` and no grant. If the
current code does not produce that, the `N` path has a bug; if it does, the leg belongs in the
scenario.

### ADR-060's amendment — PASS: it matches the code.

`docs/ADR-060-ot18-arthur-grant-store-e1.md:184-189` says: one byte after `R`, `G` (`LEND_GRANT`) then
the grant, or `N` (`LEND_NONE`) with no grant; `N` when the screen locked while it waited for `R`; the
lock has revoked the cap; the client takes `N` as `STATUS_PERMISSION_DENIED` with no cap and its
session goes on; only the permission lend carries the byte. The code is `atrium_lend.rs:91-92` (the
constants), `desktop_session.rs:5153-5177` / `atrium_lend.rs:119-139` (the decision and the no-retry grant),
`lock.rs:311-317` (the lock revokes), and `showcase_surface.rs:1280-1282` (`N` = denied, no cap). The
other atrium lends are untouched (`atrium_lend::lend` `:59-86` is unchanged). The only narrowness is
"while it waited for `R`": the client-table `Decision` also sends `N` if the lock is served at a
decision-byte retry before `G` (`atrium_lend.rs:119-128`; test `lend_kats.rs:271-290`), which is a
superset of the ADR's wording, not a contradiction.

### Nothing weakened — PASS.

- No assertion, timeout, budget or feature was removed in `58cd087b..d1456dd4`. The only test lines
  changed in `picker-core/src/tests.rs` are the `read_all` call sites (`:349-375`), which now pass the
  bound the code needs. `read_checked`'s old `data.len() <= max` check moved into `read_all`
  (`permission.rs:402-411`, `undo.rs:88-90`), so it is equivalent, not dropped.
- The scenario got stricter: `UNLOCKS` 4 → 5 (`desktop_session/lock.rs:692`), the two `Refused
  INCOMPLETE` records still pushed (moved into `stalls()`: `login_scenarios.rs:1677-1680`, called for
  both boots at `:1690` and `:1810-1811`), two new `Refused UNLOGGED` records (`:1625-1640`), and
  the `lockqueue` leg's `Refused REFUSED_PATH "?"`. The two line-order changes are the code's new
  order (revoke before `LOCK locked`, `record undone` before `refused reason=log`), not dropped lines:
  `login_scenarios.rs:1506-1519`, `:1453-1469`.
- The old `decide`'s `session.revoke_lent()` moved to `serve` *before* the path is read
  (`permission.rs:568`), which closes last round's N2 (a lock inside `recv_part` while a previous cap
  was out) and is stronger than the old placement.
- The `atrium-apps` lend path's new `grant()` is bounded (`desktop_session.rs:3447-3458`), and its
  `N` case is `Ok(true)` (`:3496-3501`), so a refused lend no longer ends Arthur's client session.

## Notes for Section 477 (Chad), without pre-empting it

- **The blocking grant wait (D2)** is the one I would put in front of the security read: it is the only
  place after `R` where a stalling Arthur can park the WM with no lock service at all, and the seat's
  "Found, not this PR's" note names the `R` and `A` waits but not this one.
- **`N` is not exercised** (D3), so "nothing is lent behind the lock" on the lock-inside-the-handshake
  path is a code read for image A, not a gate result. The host tests prove `Decision` (client table);
  image A's `lend_decided` is a second implementation of the same rule.

## What I ran

- Read every changed file at `d1456dd4` from a detached worktree (`/tmp/pr138-r2`), the dispatch, the
  PR body's "Re-check fixes, round 3" and the seat's last PR comment, and the ADR amendment.
- `cargo test -p picker-core` at the head: 21 passed, 0 failed.
- `cargo test -p atrium-logic-tests`: 169 passed, 0 failed.
- `cargo test -p xtask every_permission_refusal_goes_through_the_recorder`: 1 passed. I then put the
  old unrecorded non-UTF-8 return back (`return Ok(Decision::Recorded(STATUS_PERMISSION_PATH))`), the
  test failed as it must, and I reverted it; `/tmp/pr138-r2` is clean.
- Verified CI run `47409989262` through the GitHub API: head `d1456dd42ea5b963efdc1677e1909d169923a80c`,
  `conclusion: success`, all four QEMU shards plus host/build/RNG/decoder jobs green.
- Read the blocking-grant path in the kernel (`Channel::grant`, `kernel/src/ipc/mod.rs:500-553`) and
  the `login` `recv_control`/`guard_input`/`on_lock` chain to check the `R`-wait claim; no QEMU run
  was made (the gate is the CI run above).

**Bottom line:** N1, the refusal recorder, the ADR and the no-weakening check are good. Before I would
call the decision byte done, I would (a) pin `G`/`N` with a literal oracle, (b) make image A's grant
step bounded (or use `Decision`/`lend()` there, so the host-tested code is the shipped code), and
(c) add the `holdready` + Super+L leg or a host test of `lend_decided`, because `N` is the reason the
byte exists and the current justification for not testing it is contradicted by `recv_control`.
