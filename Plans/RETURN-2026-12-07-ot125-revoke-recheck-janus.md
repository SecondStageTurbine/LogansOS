<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay #735, OT-125 standing-grant revoke re-check

Reviewed `claude/ot125-a0b2-check4`, `d59b0e445..8d694e406` (commits
`8fd6721e9` and `8d694e406`), against `docs/THINK-2026-12-04-arthur-acts-A0b2.md`
§1a and the relay 720 findings. Source review only; I did not run the QEMU
scenarios or tests.

## 1. Relay 720 findings — CLOSED

- **720.1, checked kernel revoke: CLOSED.** `userland/neo-init/src/desktop_session/permission.rs:1335-1347,1500-1513`
  now treats only `sys_revoke(cap) == 0` as success. On refusal it restores the
  still-live cap to `lent_now`, sets pending for a standing revoke, and returns
  `Failed`; it does not log a successful revoke.
- **720.3, independent NAL1 byte oracles: CLOSED.**
  `userland/action-log-core/src/tests.rs:312-394` lays out and checks `GrantRevoked`
  and `Done` with `DONE_REVOKED` independently of `encode`, including decode,
  link, and chain verification.
- **720.4, exact revoked-cap errno: CLOSED.**
  `tools/xtask/src/login_scenarios.rs:2643-2645` requires `read=-9` and then
  requires the remaining standing read to lend; later it requires the picker
  after that grant is revoked (`:2651-2657`).

## 2. Crash table and preservation of unrelated grants — OPEN

The logical operation order is sound for process stops: `replace_whole` writes
and fsyncs `.new` before unlinking the old record, then renames it
(`userland/neo-init/src/desktop_session/login.rs:279-325`); only after a
read-back shows the target entry absent does `revoke` try the cap
(`permission.rs:1375-1384,1488-1518`). If stopped before unlink, the old record
still grants and the hand revoke has not removed the cap. If stopped after
unlink, `.new` contains the complete rewritten record; after the rename, the
record no longer contains the revoked grant. `revoke_grant` retains entries
other than the matching scope/path (`userland/libneo/src/grant_store.rs:1508-1545`).

However, `replace_whole` fsyncs the temporary file but does not fsync the
containing directory after unlink/rename (`login.rs:262-276,303-325`). The
crash scenario stops the WM between unlink and rename, then reboots; it does not
simulate a storage power cut (`tools/xtask/src/login_scenarios.rs:2691-2764`).
Thus the stated “made durable” claim is not established for a power loss after
the rename: a filesystem that loses the unflushed directory update could
recover the old record and lend the revoked grant on the next boot. Nor does
the scenario exercise stops at the other cuts or check that a sibling grant
survives. Add a directory durability step (or establish that neofs persists
namespace operations synchronously), and extend the crash oracle to cover
both the revoked and surviving entries across cuts.

## 3. Reader completion, stale/partial `.new`, and competing readers — CLOSED

`write_whole` finishes all writes, truncation, and file fsync before
`replace_whole` unlinks the target (`login.rs:262-276,303-325`). A partial
temporary write therefore returns before unlink, leaving the original record
present. `finish_replace` only renames when the target is absent and `.new`
exists (`login.rs:328-352`); the cut after unlink is downstream of the
successful `.new` fsync. If two readers race after observing that state,
`sys_rename_at` can consume the source name only once: one rename succeeds and
the other fails because `.new` is gone. The surviving target is the complete,
fsynced replacement. Current calls are in the single WM reader path as well
(`permission.rs:56-68,475-478,503-507,1379-1383,1475-1479`).

## 4. Pending cap state — OPEN

The ordinary failed-revoke retry is handled: pending is keyed by cap and grant
rights, and the immediate retry treats a matching pending revoke as a record
match (`permission.rs:1392-1412,1464-1471`). But the single pending slot can be
overwritten by revoking another standing grant on the same record while the
first cap is still live.

Concrete sequence: the read cap is lent from a standing write grant and a
standing read grant on the same path. Revoke the write row; the record entry is
removed, `sys_revoke` refuses, and pending stores `(cap, WRITE)` at
`permission.rs:1502-1513`. Before retrying that row, revoke the read row. Its
record entry is removed; if its cap revoke also refuses, `pending::set` replaces
the slot with `(cap, READ)` (`:1508-1511`). Retrying the write row now has no
record entry and `pending::holds(cap, WRITE)` is false (`:1464-1479`), so the
plan is `NotFound` and does not revoke the still-lent cap. The cap is left live
with no record entry and no matching pending mark. Keep pending state per cap
and grant, or make all revokes of that lent cap consult a cap-scoped pending
obligation that cannot be overwritten; cover the second-row/refusal/retry
sequence.

## 5. Scenario assertions — CLOSED for the stated paths

`login_grants_revoke` checks the initial lend, the injected record failure,
the durable removal followed by injected cap refusal, the retry, `-9` on the
held cap, successful lending from the surviving read grant, picker after its
revoke, and the expected log kinds/actions/details in order
(`tools/xtask/src/login_scenarios.rs:2614-2688`). It also requires exactly two
failed revoke results and rejects `grant revoked unlogged`.

`login_grants_revoke_crash` requires the explicit `after=unlinked` seam on
boot 1, rejects an early revoke result, then requires boot 2 to report replace
completion and open the picker; it also rejects any `lent from record` line
(`login_scenarios.rs:2691-2764`). These assertions cannot pass merely because
the scenario reached login completion. They do not cover the power-loss and
pending-overwrite cases noted above.

**Overall: OPEN.** The three relay 720 findings are closed; item 2 needs
namespace durability evidence and broader crash coverage, and item 4 has a
pending-slot overwrite that can leave a live cap untracked.
