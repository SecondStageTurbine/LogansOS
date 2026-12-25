<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 951 — revoke 1c build recheck — Atlas

Reviewed exactly `517f32eee..beb71f0dd`, one commit, on
`claude/ot125-a0b2-check4`; fetched tip was
`beb71f0ddc3db6d6dbccde2fb567a08eda0ecba8`. RETURN branch starts at
`origin/main`. All code line references below are at the reviewed tip.

**R1's surviving-entry duplicate-row case: CLOSED. Overall checklist: OPEN**
because the upsert does not distinguish all different rights on the same path.

## Checklist

1. **CLOSED — identical-grant upsert and record-view deduplication.**
   `userland/neo-init/src/desktop_session/permission.rs:763` returns before
   append when scope/path already exists, including when the record is full.
   `permission.rs:1541` deduplicates record rows by exact path and rights,
   including duplicates written by older code. An identical READ regrant
   passed a host probe of the actual extracted `record` function and real
   grant-store parser/serializer; replacing that function with the parent
   version failed with two entries instead of one. The view's deduplication
   is a source check, not a guest execution.

2. **CLOSED by source review — named scenario and section-1c union in R1's case.**
   `tools/xtask/src/login_scenarios.rs:780` defines
   `login_grants_revoke_upsert`'s surviving-entry sequence: early replacement
   failure, DONE, request for `tobe.txt`, picker moved to `todo.txt`, whenever,
   DONE, reopen grants. The checker at `:3271` requires the early write
   failure and incomplete revoke, then the regrant and exactly the marker
   `GRANTS fill rows=2 standing=2 lent=0`; `:3310` requires zero kind-8
   GrantRevoked records. Registration is at `tools/xtask/src/main.rs:5012`;
   feature wiring is at `userland/neo-init/Cargo.toml:278`.
   With seeded read/write grants, the repaired writer keeps two entries,
   the record loop emits two distinct rights rows, and the successful logged
   regrant ends its obligation (`permission.rs:1081`). The union loop at
   `:1560` adds no duplicate; this-request rows are appended separately at
   `:1570`. THINK `docs/THINK-2026-12-04-arthur-acts-A0b2.md:299` records
   Seat L's earlier-code failure with three standing rows. I did not execute
   that before/after VM scenario; my parent-code probe confirms the duplicate
   record premise, not the serial transcript.

3. **OPEN — same path, different rights can be merged by the writer.**
   See F1 below. **PASS** for different paths (`permission.rs:765`, `:1544`),
   ordinary read versus write on one path (distinct scopes at `:666`), and
   Once versus Standing: Once does not call `record` (`:1060`) and the live
   this-request row is added after standing deduplication (`:1570`). Host
   probes passed the different-path and read-versus-write cases. The view
   itself preserves different rights correctly (`:1544`).

4. **PASS for R1; OPEN as an unconditional claim — owed revoke and history.**
   Deduplicating display rows does not mutate obligations. Obligations remain
   keyed by path/rights (`permission.rs:358`), and missing record rows are
   supplied from obligations (`:1560`). Only a successfully logged
   AllowedAlways ends the matching obligation (`:1076`); Once, lending from
   record, failed recording and failed logging do not enter that branch.
   For R1's identical regrant, supersession is justified and logs no revoke.
   `userland/arthur-view-core/src/from_log.rs:59` retains each AllowedAlways
   event, and `:101` marks all active matching path/rights events revoked on
   a later GrantRevoked. The existing
   `a_regranted_grant_revoked_once_is_revoked` host test passed. F1 means a
   successful return from `record` does not always prove that the requested
   grant was recorded, so the broad history/supersession guarantee is open.

5. **PASS — B-21.** The row is `docs/BACKLOG.md:29`, and the THINK reference
   is `docs/THINK-2026-12-04-arthur-acts-A0b2.md:272`. This remains the stated
   history-only restart reconciliation backlog, not a claim it is fixed.

## F1 — upsert identity omits rights

Enforcing defect: `userland/neo-init/src/desktop_session/permission.rs:765`
compares scope and resource only. Section 1c defines identity by path and
rights (`docs/THINK-2026-12-04-arthur-acts-A0b2.md:230`). Scope does not
uniquely determine rights: READ and LIST both use FileRead (`permission.rs:666`),
and the parser accepts rights independently of scope
(`userland/libneo/src/grant_store.rs:442`, `:485`, `:504`).

Concrete accepted-record input and sequence:

1. Supply a valid version-1 grant record containing FileRead,
   resource `/neofs/todo.txt`, rights `["lookup"]`, granted_by `fixture`.
   This is a parser-valid fixture; I am not claiming that the present picker
   normally writes this particular combination.
2. Request READ for that existing file. `recorded` rejects the entry as a
   READ grant because it checks rights (`permission.rs:743`). Select the file
   and whenever; assume file open and action-log append succeed.
3. `record(READ, path)` finds equal scope/path, returns true, and leaves only
   LOOKUP in the record. READ was not saved. Nevertheless `:1068` selects
   AllowedAlways, and `:1076` logs a standing READ grant.
4. After DONE, the record-based view has the LOOKUP row, while the history
   has an active standing READ event. A later READ still opens the picker.
   If a READ RecordOwed exists, `:1081` also clears it on this false-success
   path despite failing to establish the intended recorded READ grant.

The direct writer portion was reproduced with the real `record` and
`scope_rights` function bodies extracted unchanged into the existing host
shim crate, using the production grant-store parser/serializer and an
in-memory record I/O shim. The assertion that a successful READ record
contains READ failed: **"record returned success without recording READ"**.
The picker/log/obligation consequences above are source traces, not VM runs.

Repair direction: use the same grant identity for the upsert as the view,
including rights, or explicitly validate and enforce a narrower store
invariant before returning success. Add this same-scope/different-rights
case to regression coverage. The original identical-grant R1 stays closed.

## Validation and limits

- `cargo test -p arthur-view-core -p neo-atrium -p picker-core -p action-log-core -p xtask -p arthur-grant-logic-tests`:
  **495 passed, 6 ignored, 0 failed** (22 + 140 + 21 + 13 + 275 + 24).
  The named history regression passed within this run; doc-tests also passed.
- Temporary writer probes on reviewed code: **3 passed, 1 failed** (F1).
  Identical grant, different path, and read/write passed; same-scope differing
  rights failed.
- Parent-function negative control: identical-grant test **failed**, two
  entries versus one, as expected. Temporary source changes were restored.
- `git diff --check 517f32eee beb71f0dd`: passed.
- No kernel/guest build, QEMU run, crash-cut run, or close-gate run. QEMU was
  unavailable. The named scenario's reported earlier three-row failure is
  Seat L's evidence, not my execution.
- Semantic search was unavailable; used direct reads and exact searches.
- Prior-art requirement: not newly applicable to this narrow writer/view
  correction; it adds no driver, concurrency/SMP mechanism, or new feature.
  Section 1c's existing state table and identity/union claims were checked
  above; the identity mismatch is reported rather than treating the document
  as proof. No reviewed-branch source changes are part of this RETURN.

Cleanup: ran Cargo clean in the relay checkout; removed `.relay951-review`, including temporary probes and logs, and pruned worktrees after pushing; preserved all pre-existing files.
