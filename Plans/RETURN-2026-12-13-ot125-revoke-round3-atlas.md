<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 893 — OT-125 revoke round 3 — Atlas

Reviewed only `d1fe2a982..03a56e64d` (one commit,
`03a56e64dd6957e4e237694236ad1e41cab9b5ee`) on
`claude/ot125-a0b2-check4`. Seat M's underlying interface stack is context,
not part of this review. Read both relay 754 and 755 RETURNs on main first:
`Plans/RETURN-2026-12-07-ot125-revoke-recheck2-janus.md` and
`Plans/RETURN-2026-12-07-ot125-revoke-recheck2-depak.md`.
All source line numbers below refer to the reviewed commit.

**Overall: OPEN.** The original successful-revoke mark leak, ignored replacement
result, and handle-reuse shortcut are repaired. However, the new shared completion
path can log `GrantRevoked` for a standing entry that was never removed. Section 1a
and the requested pitfall coverage also need correction.

| Checklist item | Verdict |
|---|---|
| 754 item 4 — all lent-cap cleanup paths, mark lifetime, DONE scenario | **OPEN**: cleanup is repaired; completion reporting has F1 below |
| 755 item 2 — replacement result, absence drain, failed-fsync discriminator | **CLOSED** |
| 755 item 4 — full mark identity and handle reuse | **CLOSED** |
| M1 — owed standing rows and reopening the view | **CLOSED** |
| M2 — distinct Busy result and host test | **CLOSED** |
| 6 — five crash cuts and record control | **CLOSED on source review**; VM results not independently rerun |
| 7 — section 1a and pitfall coverage | **OPEN** |

## 754 item 4 — OPEN: cleanup works, but a drain is not proof of removal

The original accumulation after a **successful** non-hand revoke is fixed.
`pending::clear_cap` frees every matching slot before its callback
(`userland/neo-init/src/desktop_session/permission.rs:374`), and the shared
`revoke_lent_cap` invokes it only after kernel success (`permission.rs:417`).
The four named callers use that function:

- Session cleanup: `permission.rs:184`.
- Lock transition: `permission.rs:443`.
- DONE: `permission.rs:1047`.
- Hand revoke: `permission.rs:1530`, reached from `permission.rs:1718`.

**There is a fifth caller:** the lock's second-line `revoke_if_locked`, at
`permission.rs:1074`, calls the same helper at `permission.rs:1084`.
Next request (`permission.rs:786`), undelivered reply (`permission.rs:1037`),
normal end (`permission.rs:1100`) and Drop (`permission.rs:461`) also funnel
through `Session::revoke_lent`. The remaining direct `sys_revoke` calls at
`permission.rs:967`, `:993`, and `:1009` dispose of newly derived capabilities
before `session.lend` at `:1012`; they cannot own these pending marks.

Repeated failed hand revokes of the same grant update one slot
(`permission.rs:338`). Successful cap cleanup frees all of its slots even if
the subsequent drain or audit append fails. Thus the old sequence of successful
DONE/lock/end revokes cannot permanently fill the table. Marks can legitimately
remain while revocation is still refused; the helper does not claim cleanup on
kernel failure. The non-hand callers still discard/consume their local cap state
on that failure, an inherited limitation rather than a newly established
successful-revoke leak.

The new DONE script (`tools/xtask/src/login_scenarios.rs:679`) exercises two
owed grants on one live cap, closes the view, permits the held read to succeed,
then requires DONE to revoke it. Its oracle (`login_scenarios.rs:2810`) requires
both grants' own pending-revoke messages, NAL1 kind 8 with actions 3 and 1,
`revoked=1`, an empty reopened view, and the next picker. Missing cleanup or
logging would fail these checks. This script reaches DONE with both marks already
durable; it does not cover F1.

**F1 — new completion-reporting defect.** A failed record step sets a
`durable=false` mark regardless of how far replacement got
(`permission.rs:1688`). On later cap cleanup, `permission.rs:426` merely calls
`drain_record`; success immediately logs `grant revoked pending` and appends
`GrantRevoked` (`permission.rs:430`). It neither removes nor checks the entry.
Fsync makes the current record durable; it cannot establish that the current
record lacks this grant.

Concrete failure sequence, using an ordinary transient storage error:

1. A standing grant has lent a cap. Its hand revoke fails while writing `.new`,
   before unlink (`userland/neo-init/src/desktop_session/login.rs:303`). The old
   record still contains the grant. The result is `Failed`, with a false-durability
   mark on the cap (`permission.rs:1693`).
2. Storage recovers; Arthur sends DONE. The kernel successfully takes the cap.
3. The shared helper clears its mark and fsyncs the **old, still-granting** record
   (`permission.rs:391`). That succeeds, so it appends `GrantRevoked` for the
   standing grant.
4. A later ordinary request still finds the entry and follows the record-lending
   branch (`permission.rs:924`, `:973`). History has meanwhile consumed the
   false revoke (`userland/arthur-view-core/src/from_log.rs:95`).

No power cut or handle reuse is needed. The hand result was correctly `Failed`;
the incorrect completion is the later NAL1/history result. Lock/end and a hand
revoke of another grant sharing the cap can reach the same callback. Require
verified durable absence for a non-durable mark before logging completion;
otherwise retain an incomplete outcome. Add a pre-unlink failure followed by
DONE to distinguish this from the existing post-rename failure test.

## 755 item 2 — CLOSED

`durable_absent` uses `login::replace_whole` as its `done` result and requires
`done &&` the checked absence read-back (`permission.rs:1549`, `:1561`).
Replacement itself requires the post-rename fsync to return zero
(`login.rs:357`). A cached absence takes `drain_record` first
(`permission.rs:1558`); every readable standing revoke executes this step,
including a planned `NotFound` (`permission.rs:1686`, `:1753`).
The no-record/no-`.new` case returns true without fsync (`permission.rs:404`);
the replacement protocol never removes both names, so this is not the failed
rename retry case.

The durability premise remains supported by
`kernel/src/fs/neofs/inode.rs:1049` (mount-wide drain),
`kernel/src/fs/neofs/cache.rs:509` (drain until no dirty blocks/flush obligation),
and `cache.rs:1230` (device flush). The record-first hand path no longer reports
success from cached read-back alone.

The non-crash seam returns false after rename, before its fsync
(`login.rs:344`). The oracle requires the injected fsync line followed by a
**record** failure, then a drained absence on retry
(`tools/xtask/src/login_scenarios.rs:2715`). It also requires exactly three
failed attempts (`login_scenarios.rs:2774`). If the replacement result is ignored
again, the cached absence instead advances directly to the injected cap refusal:
the required record-failure line is missing and the attempt sequence/count changes.
Thus the test would fail even though that first cap refusal also says `Failed`.
This is source analysis of the discriminator, not an executed mutation or a
claim that the non-crash test proves a block-device power cut.

## 755 item 4 — CLOSED

Slots now contain handle, path, rights and durability (`permission.rs:283`);
lookup compares the full path and rights (`permission.rs:324`). A hit only
restores the obligation to revoke the live cap in the plan
(`permission.rs:1672`). It does not suppress record reading or
`durable_absent` (`permission.rs:1664`, `:1686`).

Handle-reuse check: start with a failed hand revoke and its mark, then successfully
end that lend with DONE. Cleanup clears the old mark. Grant the same path again
and suppose the allocator returns the same numeric handle H. Revoking the new
grant reads its current entry, rewrites and drains it, then revokes H; the old
mark supplies no shortcut. Reusing H for a different path cannot match the old
path either. Even a hypothetically retained matching mark would not skip the
record step now. A replacement failure returns `Failed`, rather than a success
leaving that entry untouched. F1 concerns automatic completion reporting, not
this repaired hand-revoke shortcut.

## M1 — CLOSED

`hand::rows` first lists the record, then adds each pending path/rights pair as
`Scope::Standing`, deduplicating against the record
(`permission.rs:1440`, `:1458`). Consequently both owed rows survive reopening
after their entries disappear. The scenario closes/reopens after the two cap
refusals (`login_scenarios.rs:650`) and requires `rows=3 standing=2 lent=1`
again in order (`login_scenarios.rs:2733`). The DONE scenario requires zero
rows after cap cleanup (`login_scenarios.rs:2837`).

The open panel remains a snapshot: after one hand revoke clears another grant's
mark, only the selected row is removed immediately
(`userland/neo-init/src/desktop_session/grants_view.rs:261`). The sibling can
remain displayed until retried or the view is reopened. This inherited display
limitation is not a claim of automatic live refresh. The changed main script now
really selects the remaining read standing row: reopened order is lent, owed
write, owed read; after removing write, two Downs from no selection reach read
(`login_scenarios.rs:654`; `userland/neo-atrium/src/grants_panel.rs:344`).

## M2 — CLOSED

A new standing revoke with no matching mark returns `Busy` on a full table
**before** reading/replacing the record or taking the cap
(`permission.rs:1656`). Existing marked retries remain admitted. With the
single WM thread and the validated path bound, the subsequent mark insertion
has the capacity checked here (`permission.rs:338`;
`userland/picker-core/src/lib.rs:145`). There is no full-table silent success.

The view preserves the row/selection and sets busy rather than failed
(`grants_view.rs:267`, `:282`); the panel draws the distinct retry text
(`grants_panel.rs:802`). The host test
`a_busy_revoke_keeps_the_row_and_says_when_to_retry`
(`userland/neo-atrium/src/grants_panel_tests.rs:789`) passed. It checks the
rendered row, retry target and absence of the failure line; it is not an
eight-slot saturation test of the WM static table.

## 6 — CLOSED on source review; VM execution not repeated

The five cut scenarios retain their distinct durable states. Failure injection
is excluded from crash builds (`login.rs:346`). The write-back hold remains at
`kernel/src/test_harness.rs:5245`; `cache.rs:587` holds the worker while explicit
fsync can drain. The seam exits at `permission.rs:1598`, and the test exit at
`test_harness.rs:45471` does not unmount/drain NeoFS.

| Cut | Boot-two expectation | Enforcing source |
|---|---|---|
| `new` | Old record still lends; revoke unreported | `login.rs:307`; `login_scenarios.rs:2929` |
| `unlinked` | Durable `.new` is recovered; picker opens | `login.rs:321`; `login_scenarios.rs:2945` |
| `undrained` | Old on-disk record still lends; revoke unreported | `login.rs:334`; `login_scenarios.rs:2929` |
| `renamed` | Replacement drained; picker opens | `permission.rs:1697`; `login_scenarios.rs:2953` |
| `revoked` | Replacement drained, cap gone, no revoke log yet; picker opens | `permission.rs:1736`; `login_scenarios.rs:2953` |

Here `login.rs`/`permission.rs` mean the desktop-session files cited above,
and `login_scenarios.rs` means `tools/xtask/src/login_scenarios.rs`.
The runner boots twice with the same data disk (`login_scenarios.rs:2895`,
`:2930`), rejects any premature view result (`:2920`), requires the sibling
notes grant every time (`:2951`), and rejects lending todo in the three
picker cases or prompting for the sibling (`:2969`). These are block-layer
cut checks rather than just a stopped WM followed by graceful persistence.

The record control now fails its first attempt and keeps the record on all
attempts (`permission.rs:1544`). Its two cap refusals still precede eventual
cap cleanup. Reopening under the control leaves record order read/write, so
the next two selected standing rows differ from the real owed-row order;
both are nevertheless processed. Waiting on any result after the last selected
row (`login_scenarios.rs:663`) allows the script to reach the next request.
That request is lent from the kept record and never opens the picker awaited
at `login_scenarios.rs:666`. Thus its intended failure remains the missing
picker, not the old earlier `not-found` wait. The normal oracle still requires
`not-found` (`login_scenarios.rs:2745`).

## 7 — OPEN: section 1a and pitfall coverage

The added hand-revoke ordering, full mark identity, Busy and owed-row paragraphs
match their code. But the following claims do not:

- F1 contradicts the blanket claim that after `grant revoked pending` the record
  durably lacks the grant (`docs/THINK-2026-12-04-arthur-acts-A0b2.md:185`,
  `:189`). Its concrete sequence is given above. A successful drain alone is
  not a successful record removal.
- The section 1a failure table still says step 1 failing leaves the old record
  and "nothing changed" (`:100`). The very new injected post-rename fsync failure
  leaves the replacement in cache; a subsequent successful worker drain can
  leave the new record on disk despite the returned `Failed`. The table needs
  separate pre-mutation, uncertain-durability and durable-absence states,
  including the false-durability mark and Busy.
- "The row's retry drains again" after incomplete automatic completion (`:175`)
  is not guaranteed: fail post-rename fsync, then let DONE take the cap while
  its drain also fails. `pending::clear_cap` has already erased the mark
  (`permission.rs:379`); reopening sees neither an entry in cache nor a mark,
  and therefore offers no owed row. This is unreported incompletion, not a
  false hand-revoke success, but the promised retry row is absent.
- There is no change-specific pitfall mapping in this note or its parent design;
  `:352` instead says the bank does not apply. The requested table is missing.
  `docs/concurrency-pitfalls.md:15` explicitly covers changed atomic code, and
  CP-12 at `:566` is directly relevant to this handle-reuse repair. The single
  WM thread can justify N/A for concurrent publication, but it should be an
  explicit mapping with the cleanup/reuse discriminator, not a blanket omission.
  The source sequence for that pitfall is the handle-reuse check above.

## Validation and limits

- Ran `cargo test -p action-log-core -p arthur-view-core -p neo-atrium --target-dir .relay893-target`
  at the reviewed commit: **13 + 21 + 140 passed**, five neo-atrium preview/performance
  tests ignored, no failures. Included the failure-detail oracle, history tests,
  and new Busy-row test.
- Ran `git diff --check d1fe2a982 03a56e64d`: clean. Read the entire commit diff,
  callers, record replacement/recovery, NeoFS drain, scenario scripts and oracles.
- Did not run QEMU, a kernel/image build, workspace clippy, or a mutation build.
  The commit message reports passing normal/DONE/five-cut scenarios and a record
  control failure at the picker; those are Seat L's results, not mine.
- Semantic search was unavailable; used direct file reads and exact-symbol searches.

Cleanup: removed relay-created `.relay893-target` with `cargo clean`; no throwaway checkouts/worktrees or build output outside the worker folder were created; pre-existing files were left alone.
