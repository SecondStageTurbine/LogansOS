<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 934 — revoke section 1c build — Atlas

Reviewed `be4f91e51..517f32eee`, exactly the three named commits:
`3d5f87b64` (model), `4c1b5bc34` (tests first), and
`517f32eee9a65078fe5c11a6be529c214a92da6a` (implementation), on
`claude/ot125-a0b2-check4`. The fetched tip was the named implementation.
Read the standing dispatch, queue line, and relay-893 and relay-898 RETURNs.
Line numbers below refer to the reviewed implementation.

**Overall: FAIL / OPEN for R1 below.** The two obligation-lifecycle defects
from relay 898 are repaired. The broader section-1c promise of one standing
row per re-granted grant is not implemented for a picker that selects a grant
whose record entry survived the failed revoke. This is an inherited writer/view
gap exposed by the newly stated contract, not a regression in the obligation table.

| Requested check | Verdict |
|---|---|
| 1. Section 1c, two obligation kinds, admission, scope | **FAIL** as a blanket section-1c claim because of R1; the specified obligation representation/admission rules and production scope **PASS** |
| 2. Promotion, capability departure, checked completion | **PASS** on source review |
| 3. Once and overlap discriminators for the earlier findings | **PASS** on source review; named before/after VM executions are Seat L's reported results |
| 4. Regrant: one standing row and consistent history | **FAIL**, R1; the history repair and named absent-entry regrant case **PASS** |
| 5. Logged whenever pick supersedes the obligation | **PASS** on source review |
| 6. Five crash cuts and B-17 boundary | **PASS** on source review; VM executions not repeated |
| 7. Record control reaches the changed code and fails at the picker | **PASS** on source review; control execution not repeated |
| 8. Obligation uniqueness and the three requested interleavings | **PASS** for the serialized WM paths described below |

## 1. Representation, admission and scope

`userland/neo-init/src/desktop_session/permission.rs:294` defines `Owed::Cap`
with handle/durability and `Owed::Record` without a handle. The old `NO_CAP`
sentinel is gone; `NONE` at `:288` denotes an empty slot, not a fake capability.
`slot_for` at `:358` keys by path/rights. `set` at `:374` updates an existing
grant's slot before looking for a free one. `admits` at `:407` permits an
existing grant or a free slot; the Busy return at `:1761` precedes record I/O
and revocation. Conversion at `:440` needs no additional slot. The picker
path bound (`userland/picker-core/src/lib.rs:145`) supplies the path-size
premise for these ordinary WM-created grants.

Failure transitions at `permission.rs:1795` and `:1839` implement the model's
non-durable capability/record obligation and durable capability obligation.
Record-only to capability is replacement, including at full capacity. Thus
relay 898's capacity hole is closed.

The production changes are the WM permission code and the history projection;
there is no kernel revocation implementation change. `kernel/Cargo.toml:1346`
and `kernel/src/test_harness.rs:615` add scenario features/names only. The
remaining changes are test wiring, scenarios, the history test, and documentation.
The reason the complete section-1c claim fails is its view-union requirement
at `docs/THINK-2026-12-04-arthur-acts-A0b2.md:285`, detailed under item 4.

## 2. Promotion and completion

At `permission.rs:1752`, only an `Owed::Cap` naming the currently lent handle
sets `owes_lent`; only that condition promotes Absent/NoMatch at `:1780`.
An `Owed::Record` leaves the planner's ordinary absent-entry branch intact
(`userland/arthur-view-core/src/revoke.rs:88`), so it cannot take a later Once
capability merely because its path/rights match.

Successful `sys_revoke` enters `pending::cap_gone` at `permission.rs:495`.
Each matching capability obligation becomes Record in its existing slot
before the callback (`:440`). `record_lacks` at `:1573` drains unless the
removal was already durable, then always performs the checked re-read.
A matching entry, failed drain or failed read keeps Record and logs incomplete
at `:500`; verified absence appends the grant's own revoke at `:504` and ends
the slot. The hand caller's `own` exception at `:496` is justified by its
already completed `durable_absent` re-read at `:1661`; the unreadable-record
path explicitly does not claim that exception (`:1830`).

The hand completion ends a retained obligation at `:1863`, promotes its
otherwise NotFound result to Revoked, and appends once at `:1875`. A later
retry with neither entry nor obligation returns NotFound without another
revoke. As in the accepted design, append failure is explicitly reported as
`grant revoked unlogged` (`:505`, `:1875`); this is not a guarantee of a durable
audit entry despite a failed append or a crash.

## 3. Both reviewer sequences have discriminating named scenarios

`login_grants_revoke_once`: the common setup at
`tools/xtask/src/login_scenarios.rs:681` fails the post-rename fsync, then fails
DONE's drain, leaving Record. The next picker grants Once; the old standing
row is retried. The oracle at `:3123` requires the later read to succeed,
forbids hand capability revocation, and counts exactly one read GrantRevoked
(`:3139`, `:3154`, `:3159`). The old sentinel promotion takes that new
capability; the new `owes_lent` condition does not. This closes relay 898 F1a.

`login_grants_revoke_overlap`: the script at `login_scenarios.rs:784` first
leaves the write grant in the record after a pre-unlink failure and DONE.
Its next held read comes from the surviving record. Retrying the write row
removes the entry but encounters the injected capability refusal. DONE then
completes it. The oracle at `:3169` requires exactly the remaining read row
at `:3200`, exactly one write revoke at `:3212`, and no read revoke at `:3219`.
The earlier code adds a live mark alongside its sentinel mark and leaves the
extra row; the new grant-keyed `set` replaces the Record obligation, so DONE
ends the only write obligation. This closes relay 898 F1b. The original
relay-893 drain-is-not-removal discriminator also remains at `:3289`.

The message of `517f32eee` reports both new scenarios failing by these names
before the implementation: Once read `-9`, and two standing rows after the
overlap completion; both pass afterward. It also reports the old/new history
test result. I verified the scenario logic and independently reproduced only
the history test's old/new failure/pass, not these VM runs. The tests-first
commit contains the scenarios and their injection seams before the table fix.

## 4. R1 — duplicate standing rows on a regrant whose old entry remains

**FAIL: section 1c promises a union by grant, but rows emits every record
entry and only deduplicates obligations against those rows.** The writer at
`permission.rs:758` parses existing entries and unconditionally appends at
`:763`; serialization at `:770` preserves duplicates. The view unconditionally
pushes each parsed entry at `:1529`. Its deduplication at `:1544` is too late
to merge two entries already supplied by the record.

Concrete owner-input/storage sequence, with room in the record:

1. A standing read grant G for `todo.txt` lends a capability. Its hand revoke
   fails before unlink; DONE takes the capability and leaves a Record
   obligation because the record still holds G (`permission.rs:1807`, `:500`).
2. Make a read request for a different, ungranted file in the same directory,
   such as `notes.txt`. `from_record` is computed for that suggestion at
   `permission.rs:999`, so the picker opens.
3. In that picker, select `todo.txt` and turn on whenever. The picker allows
   changing the selection (`:1411`) and returns the selected path (`:1443`).
   `decide` replaces `picked` at `:1009` but does not recompute `from_record`
   for the selected file. It therefore calls `record` for G at `:1059`.
4. The old G entry survives and the writer appends a second identical G.
   The successful AllowedAlways ends its obligation at `:1074`, correctly
   superseding the old revoke. Open the grants view: it shows **two Standing
   rows for G**, in addition to the separate ThisRequest row while lent.

This requires no edited record or malformed input. A temporary host probe
using the actual grant-store serializer/parser confirmed that the two
identical entries are preserved as two; the production row loop then emits
both. The probe also confirmed that `revoke_grant` removes both entries
(`userland/libneo/src/grant_store.rs:1530`). The full picker sequence is a
source trace, not a VM reproduction.

The named `login_grants_revoke_regrant` scenario (`login_scenarios.rs:740`,
`:3229`) instead starts with the old entry already absent after rename.
Appending then happens to leave one entry, so its expected row count passes.
It does not cover the sequence above. Make recording a grant an upsert and/or
deduplicate the record side of the view union, and add this surviving-entry
picker case to the regression coverage.

**The history half passes.** `userland/arthur-view-core/src/from_log.rs:101`
updates every active matching path/rights entry. The host test at
`userland/arthur-view-core/src/tests.rs:616` requires both events active before
the revoke and both revoked afterward. It passed here; replacing only
`from_log.rs` with its tests-first version made that exact named test fail,
and restoring the reviewed implementation made it pass again. The regrant
scenario's ordered Refused/AllowedAlways/GrantRevoked evidence and count at
`login_scenarios.rs:3272` support that projection for its named case.

## 5. Successful logged whenever pick

`permission.rs:1059` chooses AllowedAlways only after the record write
succeeds. `:1067` appends it; `:1072` ends only that grant's obligation, only
on successful append, and emits no GrantRevoked. Failed recording falls back
to AllowedOnce (`:1063`); failed logging leaves the obligation intact and
attempts record rollback (`:1076`). Lending from an existing record uses
LentFromRecord (`:1048`), which cannot accidentally supersede an owed revoke.

The previous lend is ended before a new request is decided (`:861`). In the
specified successful-capability-cleanup paths, the remaining obligation is
about the record; the owner's durable, logged regrant genuinely supersedes it.
The regrant scenario forbids an intervening pending revoke (`login_scenarios.rs:3264`).
R1 affects the number of rows, not the validity of this supersession.

## 6. Crash cuts and the history-only restart gap

All record-based lending reads through recovery (`permission.rs:59`, `:734`),
and a fresh grants view uses that same record (`:1526`). Obligations are WM
statics, so none populate the next boot's view. The runner starts a second
boot against the same data image (`login_scenarios.rs:3415`); capabilities
from the first boot do not survive that reboot.

| Cut | Durable record / next boot | Enforcing location |
|---|---|---|
| `new` | Old entry survives; lending remains valid; revoke not reported | `userland/neo-init/src/desktop_session/login.rs:319`; `login_scenarios.rs:3414` |
| `unlinked` | Drained replacement is recovered; removed grant must prompt | `login.rs:333`, `:338`, `:385`; `login_scenarios.rs:3430` |
| `undrained` | With writeback held, old on-disk entry survives; lending remains valid | `login.rs:347`; `login_scenarios.rs:3414` |
| `renamed` | Absence is durable; removed grant must prompt | `permission.rs:1813`; `login_scenarios.rs:3438` |
| `revoked` | Absence durable, capability gone, audit append not yet made; must prompt | `permission.rs:1855`; `login_scenarios.rs:3438` |

Here `login.rs` is the desktop-session file named in the first row, and
`login_scenarios.rs` is `tools/xtask/src/login_scenarios.rs`.
The oracle preserves the sibling grant (`:3436`) and rejects lending the
removed grant in the three prompting cases (`:3455`). These scripts test
lending after restart; they do not open the grants/history views on boot two.
Their view claims are supported by the readers above, not a screenshot assertion.

The stated exception is the history: AllowedAlways still yields an active
history event (`from_log.rs:58`) when the crash prevented GrantRevoked. It
does not feed the picker, lending decision or fresh grants list.
`docs/THINK-2026-12-04-arthur-acts-A0b2.md:268` locates that gap correctly and
`docs/BACKLOG.md:29` records B-17 as not started. Thus “no active grant absent
from the record” holds for the fresh grants view, with the requested explicit
history exception. Seat L reports all five cuts passing on the new code; I
did not repeat them.

## 7. Record control

`permission.rs:1644` deliberately fails its first record attempt and then
claims success without removal. The two hand capability refusals still
create read/write obligations. On the later successful hand revoke, only
the selected grant gets `own`; the sibling enters the changed `cap_gone`
callback at `:495`, whose re-read sees the retained entry and leaves Record
with an incomplete diagnostic. The following hand retry ends that obligation
under the deliberately dishonest control's record result.

The script accepts either result at `login_scenarios.rs:671`, reaches the
next read, and then waits for the picker at `:674`. `recorded` still finds
the retained entry, so lending occurs and that picker never opens. This is
the designed failure through the changed code, not an earlier script wait.
`517f32eee` reports the control failing at that step; that execution is Seat
L's, not a fresh control run here.

## 8. Requested interleavings and exactly-once boundaries

- **Revoke during retry:** the grants loop calls revoke synchronously at
  `userland/neo-init/src/desktop_session/grants_view.rs:243`. Neither the hand
  path nor `drain_record` dispatches WM input while blocked in file I/O.
  A second Backspace is handled afterward. Failure updates the same slot;
  success ends it, and the later stale selection finds NotFound. There is
  no concurrent second producer between `admits` and `set`.
- **Two grants sharing a capability:** revoke write, then read, with refused
  capability steps. There are two slots because there are two grants.
  Retrying write takes the capability: its own slot ends without callback
  logging, the read slot is independently verified/logged, and write is
  logged by the hand path. A stale read-row retry cannot log it again.
  Enforcement is `permission.rs:427`, `:496`, `:1863`; the ordinary and DONE
  scenario oracles are `login_scenarios.rs:2902` and `:3013`.
- **Capability departure around a drain:** DONE/lock queued while the hand
  retry drains cannot execute another WM callback inside that drain. If
  departure runs first, conversion to Record precedes its own drain at
  `permission.rs:440`, so a failed drain retains the same obligation. If
  the retry runs first, it either retains the capability/obligation on
  failure or settles it before DONE/lock. A later successful cleanup has
  no capability obligation left to log. A process/boot stop during I/O is
  the separately documented restart case, not concurrent table mutation.

I checked session cleanup (`permission.rs:184`), lock (`:518`), DONE (`:1131`),
the lock's second line (`:1158`), and hand (`:1630`): successful lent-capability
revocation funnels through the shared completion. Direct revokes at `:1042`,
`:1077`, `:1093` concern capabilities not yet lent and have no obligations.
The old automatic-cleanup handling of a refused kernel syscall is unchanged;
this review does not newly certify that inherited failure handling. The
obligation repair closes the stated successful-departure/hand-refusal sequences.

The required pitfall table remains at
`docs/THINK-2026-12-04-arthur-acts-A0b2.md:501`: CP-12's handle association is
removed before reuse, CP-53 has the retained Record retry owner, and CP-11/17
are correctly scoped to the single WM thread. CP-87's kernel walk is unchanged.
“Clears its mark” in the older CP-12 wording must be read with section 1c's
explicit conversion: the capability association clears; a Record obligation
may remain. No new concurrency-core algorithm or borrowed code was introduced.

## Validation

Ran on the pinned implementation:

- `cargo test -p arthur-view-core -p neo-atrium -p picker-core -p action-log-core`:
  **22 + 140 + 21 + 13 passed**, 5 ignored preview/performance tests.
- `cargo test -p xtask -p arthur-grant-logic-tests`:
  **275 + 24 passed**, 1 ignored test.
- History regression check: exact named regrant test **failed** with the
  tests-first `from_log.rs`, then **passed** with the reviewed file restored.
- Temporary grant-store probe: **1 passed**, confirming duplicate entries
  survive serialization/parsing and both are removed by one store revoke.
  This checks R1's store premise, not a guest UI execution.
- `git diff --check be4f91e51 517f32eee`: clean. Temporary source edits were
  restored byte-for-byte; no reviewed source change is included in this RETURN.

The six ordinary host suites total **495 passed, 6 ignored**. Initial command
selection errors (xtask has no library target; an unavailable feature name)
were corrected before the successful runs above.

Did not run a guest/kernel build, QEMU, the five crash cuts, record control,
or Once/overlap VM mutations. QEMU execution was unavailable. Seat L's
before/after scenario claims are identified above rather than presented as
my executions. Semantic search was unavailable; used direct reads and exact
symbol searches. No close-gate run or production-code fix was made.

Cleanup: ran cargo clean for the disposable review checkout; removed `.relay934-review`, including its temporary probe/build outputs and host-test log, and pruned worktrees; left pre-existing files and the worker folder alone.
