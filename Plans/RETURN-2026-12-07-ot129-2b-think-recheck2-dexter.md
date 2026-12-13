<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 723 — OT-129 rung 2b THINK re-check #2 (Dexter)

**MODEL:** DeepSeek (Dexter), medium. Docs-only re-check: no code, no QEMU, no close-gate run, no disk reclaim
(the relay calls this a docs-only RETURN).

- **Reviewed:** `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` on `claude/ot129-pq-2b-think` @
  `b96f7ba0b1dd7ac02b68a9b4eea257e238462887`, one commit over `1777e209ed5a5c4c7991bb4886d7346b216afb01`
  (one file, +63/-12). All THINK line numbers below are that file at that commit.
- **Prior RETURN:** `Plans/RETURN-2026-12-07-ot129-2b-think-recheck-dexter.md` (relay 715), reviewed at
  `1777e209e`. Its open item is this re-check's subject.
- **RETURN branch:** `deepseek/ot129-2b-think-recheck2-dexter`, based on `origin/main` @
  `d19d41458eae73577c4554cb4c1f42c27c4e591b`. This file is the only change.
- **Relay / dispatch:** RELAY 723, `Plans/RELAY-QUEUE.md`. It names
  `Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`; that dispatch file still carries relays 576–578
  only, so the task text is the queue line, as it was for relay 715.
- **RAG:** `http://127.0.0.1:8404/health` was unreachable (connection refused). Fell back to `git show`,
  grep and read. Not a blocker.

## Verdict

| # | Check | Verdict |
|---|---|---|
| 1 | §4.6 has the row for an anchor below the record's base, with a recovery path | **CLOSED** |
| 2 | §4.1's new base rule leaves no live slot below the base and no kernel lie that moves it | **OPEN** — the rule is right; the anchor field's lifecycle and validation are not specified, and the self-report is not authenticated |
| 3 | §4.5's old-slot account is consistent with §4.1/§4.6; the old root is trusted in neither case | **CLOSED** on the account; **OPEN** on one stale 4.5 sentence (`THINK:202`) |
| 4 | The damaged-chain row trusts the highest proven root, not the bare anchor | **CLOSED** |
| 5 | The two §7 lines are corrected | **CLOSED** |

**Overall:** the relay-715 case is answered. The base no longer advances at mark good, an anchor below the base
is refused and never trusted, and the old slot's account no longer restores the pre-rotation root. The remaining
work is in the format contract 2b.1 lays out and 2b.1a freezes: when the per-slot anchor field is cleared, what a
reported anchor below the base or off the chain does, what the first record's base is, and whether the version
comes from the kernel or the signed manifest. Those are 2b.1/2b.1a items, not 2b.0 blockers.

---

## 1. §4.6 below-base row and recovery — CLOSED

**The row exists and is the right rule.** `THINK:252` is the row for "the anchor's version is below the record's
base": **refused**, the anchor is not trusted, and "doing so would accept a root the device rotated away from".
That is the relay-715 input exactly (an old slot booted after the base rose), and it does not fall back to the
anchor.

**Recovery is stated.** `THINK:256-259`: what boots instead is S13's choice, the other slot if it is `good` and
passes its own check; if no slot passes, the installer from signed media, which verifies its bundle against its
own anchor and writes a new record (2b.3). That is the requested path (other slot; otherwise installer from
signed media).

**The invariant is stated.** `THINK:261-263`: a slot the record still lists as `placed`, `trial` or `good` never
has an anchor below the base, by §4.1, so this row refuses only retired content. That is the right shape; whether
§4.1 actually makes it true is item 2.

Two small points, neither a reason to reopen the row:

- The installer path should say the installer's own anchor must be at or above the record's base, or else old
  signed media can reset the base to an older root. This is the same physical-access limit as the missing-record
  row (`THINK:254`), but the recovery paragraph should state it so "the installer from signed media" is not read
  as an unconditional root reset.
- "The other slot, if it is `good`" is the conservative rule: a `trial` or `placed` slot is not eligible. That is
  safe; no change needed.

## 2. §4.1's new base rule — OPEN on the anchor field, not on the min rule

### 2a. What is right

`THINK:108-109` is the correct structure: the base may rise only to the **lowest anchor version among the slots
in `placed`, `trial` or `good`**, and a slot whose anchor is still unknown holds the base. `THINK:110-112` moves
the base on retirement (`placing`) or when a kernel records its anchor, not at mark good. For honest metadata
this gives the invariant: a slot in those states has a recorded anchor at or above the base, an unknown one holds
it, and a retirement removes the slot before the rise. The base never falls ("may rise only"; §14 at
`THINK:504-505` says "never falls"), so the relay-715 rollback is closed: an old root cannot become the base
again.

That is the right decision, and I am not asking for a different rule. The points below are what the rule needs to
be a build spec.

### 2b. The anchor field is not cleared when a slot's content is replaced

`THINK:95` says each slot records its kernel's anchor version, "written by that kernel at its first boot check;
unknown until then". The update sequence at `THINK:229` writes the slot `placing`, then `placed`, but neither
write is said to reset the anchor field to unknown. A value left over from the slot's previous content can drive
the min rule.

Concrete input (a stale higher value):

1. Slot B's previous content is a release whose kernel anchor is `R5`; the slot is `good` but not running (the
   person rolled back to slot A under the same epoch; `THINK:161-162` keeps that).
2. Update B with a release whose sequence is higher than B's old one but whose kernel anchor is `R3` (legal: the
   build-host forward check at `THINK:267-270` is relative to the *previous release's* anchor, not to the slot's
   previous content, and the running slot is the older A; the rotations from `R3` to `R5` were root-pair only, so
   the release pair and epoch are unchanged and a manifest under `R3` still verifies under `R5`).
3. B is set `placing` and then `placed`; if the old `R5` stays in the anchor field, B is live with a recorded
   anchor above its new content's `R3`.
4. The other slot A is retired; the base may rise to the lowest live anchor, which is now B's stale `R5`, above
   B's real `R3`. B is `good`/`trial` with an anchor below the base; its next boot hits the below-base row.
   `THINK:261-263` is then false.

**Fix:** the write that changes a slot's content (`placing`, or at latest `placed`) sets its anchor version to
unknown; add `stale_anchor_cleared_on_placing` to 2b.1's tests. This is a format rule, so it belongs before
2b.1a freezes `NEOTRUST1`.

### 2c. A reported anchor below the base, or off the chain, is not handled

- **Below the base.** `THINK:108` only says the base may rise; it does not say what the write does if a boot
  check reports an anchor *below* the current base. An honest kernel should not (the base is at or below its live
  anchor), but a buggy or lying one can. The write must refuse it / fail the slot rather than store a live slot
  below the base; otherwise the invariant in `THINK:261-263` is only "usually true". Concrete input: a kernel
  reports `R2` while the base is `R3`; the write must refuse it. Add `reported_anchor_below_base_refused`.
- **Off the chain.** The base is a root object on the chain, but `THINK:108` speaks only of a version. The write
  should require the reported version to be the version of a root on the chain (byte-identical, the fork row at
  `THINK:251`) before moving the base; a version beyond the chain is refused. Otherwise a lie can name a version
  with no root object. Concrete input: the chain's tip is version 5 and a kernel reports version 9; there is no
  root object at 9. Add `reported_anchor_not_on_chain_refused`.

### 2d. The first record's base is still not pinned

`THINK:91` says at install the base is "the root the device was installed with", and `THINK:228` writes the
first record with the slot `good`, but neither names the base's value. If the installer's compiled anchor is
above the installed kernel's compiled anchor, the first boot is refused by the below-base row: the slot is
`good`, its anchor is unknown, and the base is already above it.

Concrete input: an installer built against `R5` bundles a kernel built against `R3` (the installer verifies the
bundle's manifest against its own `R5`, not the kernel's compiled anchor). The first record's base is `R5`;
the kernel's first boot reports `R3`, below the base, and is refused. The fresh install is unbootable.

**Fix (one sentence, as relay 715 asked):** the first record's base is the installed kernel's anchor; or the
installer/build refuses a bundle whose kernel anchor is below the installer's anchor. Add
`fresh_install_base_is_kernel_anchor` to 2b.3's tests.

### 2e. A recorded anchor reached only by pending rotations

`THINK:249` lets a `trial` slot's anchor be a root reached by the update's **pending** rotations.
`THINK:110` says the base moves when a slot's kernel records its anchor; `THINK:209-210` says pending rotations
join the chain only at mark good. If the trial slot is the only live slot, the base could rise to a pending root
before mark good, which would require committing the pending rotations early (and would drop the rotations the
old slot needs, the exact thing this revision avoids). In the normal A/B flow the old `good` slot is live and
holds the base below the trial slot's anchor, so this does not trigger today; but the rule should say a recorded
anchor reached only by pending rotations holds the base until the update is marked good, or that moving it also
commits those rotations. Concrete input: slot A is empty, slot B is `placed` with pending rotations to `R3`, and
B's first boot records `R3`; the base must not become `R3` before B is marked good. Add a test for the
one-live-trial state.

### 2f. The literal "no way for a kernel to lie" is not true; the security consequence is bounded

The anchor version is a kernel self-report (`THINK:95`); nothing signs or cross-checks it. The kernel is also
the only writer (`THINK:151-155`), so a lying kernel can write any value. What the design does bound:

- an **upward** lie can move the base only within the chain (with 2c), to a signed root; it can strand a slot
  (possibly the liar itself) but cannot make the device trust an old root, because the base never falls;
- a **downward** lie can only hold the base (it cannot lower it), which consumes the rotation budget in 4.1 and
  can refuse future updates; it is an availability problem, not a rollback;
- the base is a signed root object, so a lie cannot fabricate a root, only select a version already on the chain.

So the true statement is: *a kernel lie cannot cause a root rollback; it can cause a refusal or a
denial-of-update.* If the plan wants the literal "no way to lie to move the base", the anchor version must come
from the signed manifest (item 6b) and the boot check must compare it with the kernel's compiled anchor. The
note's own limit at `THINK:273-277` (a kernel that isn't ours is outside the rule) covers the malicious case;
state that the self-report is inside that limit.

## 3. §4.5's old-slot account — CLOSED; one stale sentence is OPEN

**The account at `THINK:211-216` is consistent with §4.1 and §4.6.**

- The old slot's kernel finds its anchor on the chain, because §4.1 never lets the base rise above a live slot's
  anchor; it verifies forward to the new root.
- If the rotation changed the release pair or raised the epoch, the old slot's manifest no longer verifies under
  the new root, so the old slot is not bootable; that is revocation, as stated.
- If only the root pair changed, the release pair and epoch are unchanged, so the old slot's manifest still
  verifies under the new root and fallback works.
- **The old root is trusted in neither case.** A `good` slot is checked against the current root
  (`THINK:167`), and the kernel's trusted root is the chain's tip (`THINK:249`), not its anchor. The root-pair
  case verifies the old slot's manifest under the *new* root; the release-pair/epoch case refuses it. Neither
  restores the pre-rotation root as the current root.

**One imprecision, not a defect:** `THINK:212` says "the base has not moved". That is true of the mark-good write,
but the base may have moved to the old slot's own anchor when the other slot was retired (`THINK:110-112`). It is
never *above* the old slot's anchor, so the conclusion holds; "the base is never above the old slot's anchor"
would be more precise.

**The real inconsistency is `THINK:202`:** "Everything that can strand a device moves at 'mark good', and
nothing moves earlier." The base now moves at the `placing` retirement, which is earlier. It is safe (the retired
slot is not bootable and is not counted), but the sentence is false as written. Fix it to: "The floors and the
chain's current root move at mark good; the base may rise at a retirement, which is safe because the retired slot
is not bootable." The same caution applies to §9 item 7 at `THINK:419` ("the floors and the root move at mark
good"): if "root" means the current root, say so; if it means the base, it is stale.

## 4. The damaged-chain row — CLOSED

`THINK:253` now says the trusted root is **the highest root the rotations verifiably reach from the anchor**,
in order, stopping at the first that fails; it is never below the anchor, and the anchor is never below the base
(the row above refuses that first). That is not the bare anchor when more is proven, and it is consistent with
§4.6's "the trusted root changes only by a verified rotation".

The row is still a rollback relative to the record's tip, but only to the proven prefix; the note's argument at
`THINK:253`/`THINK:254` (someone who can write the record can already delete it and get the anchor) is the right
bound. No change needed. A wording nit: "the proven prefix" is clearer than "the highest root the rotations
verifiably reach".

## 5. The two §7 lines — CLOSED

- `THINK:357` (2b.3): the installer "asks the worker (the record's only writer, 4.2) to write the first
  `NEOTRUST1`". Correct, and it matches §4.2 (`THINK:151-153`) and the note at `THINK:373-375`.
- `THINK:360-362`: **2b.1a is the first kernel gate** (the kernel-private store); 2b.3 is the second, and the
  first that is SMP-core. Correct against the table (`THINK:355` is 2b.1a; `THINK:357` is 2b.3) and consistent
  with the format freeze at `THINK:373-375`.

I checked the rest of §7: the 2b.4 row's "mark good raises the floors" is about the floors, not the base, so it
does not conflict with §4.1; no other §7 line says the installer writes the record or that 2b.3 is the first
kernel gate.

## 6. The two things Seat Q lists as not established

### 6a. Whether eight rotations is enough

Not established, and the 4.1 sentence is too strong. `THINK:114-118` says the cap "binds only when one update
carries more than eight rotations above the running kernel's anchor". That is true in the normal A/B alternation,
where the inactive (old) slot is retired on the next update and the base rises to the running anchor. It is not
true under a kept same-epoch rollback: the old slot stays running, the other slot is overwritten repeatedly, the
base stays at the old anchor, and the rotations from successive updates **accumulate** above it. After enough
small updates the ninth rotation is reached by accumulation, not by one update carrying more than eight. The
failure is safe (the update is refused at admission with that reason), but the device can be unable to update
while the old slot is kept.

**What I would do:** state the accumulation in §4.1; state what the device does at the cap (refuse the update
with a reason; the old slot can still be retired by a later update, which lets the base rise); test 8 and 9
rotations both in one update and across updates under a rollback. Whether eight is *enough in practice* depends
on root-rotation frequency and update cadence; root rotations are offline and rare (decision 3(a)), so eight is
plausibly enough, but it is a policy figure, not a measurement. The safe refusal is why this is not a 2b.0/2b.1
blocker; 2b.2/2b.4 need the rule.

### 6b. Whether the anchor version should come from the signed manifest

My view: the manifest is the better provenance, and the decision should be made **before 2b.1a freezes the
format**, not after. The manifest is signed, known when the slot is `placed`, and would remove the "unknown
holds" exception, the stale-field risk (2b), and the self-report lie for the base rule; it would let 2b.1/2b.2
apply the rule before the first boot and make the record's value checkable without trusting the kernel's report.
Costs: it is a change to rung 2a's signed format (already built and under review), and the boot check must still
compare the manifest's anchor version with the kernel's compiled anchor — a manifest naming one root and a
kernel built against another is a mismatch, not trust. It also does not stop a malicious kernel that ignores the
check (the same limit as `THINK:273-277`).

So: either add the field to 2a and cross-check it, or keep the kernel report and add the lifecycle/validation
rules in 2b/2c/2e. I would not block 2b.0 or 2b.1 on it; I would block the **format freeze at 2b.1a** on a
decision, because the field's provenance is part of the format contract and changing it afterwards reopens
2b.1a.

## 7. Residuals from the prior returns (not part of the five checks)

- **§12 row 1d, `THINK:465`** still says "4.6: the anchor becomes the root, the floors are kept, the device
  boots." That is the old rule; §4.6 now refuses a newer anchor. Mark the row superseded or rewrite it. This was
  in relay 715's table and is still there.
- **§4.2's sealed-region citation, `THINK:148`** says `kernel/src/write_guard_logic.rs:11`, `:55-62`. On
  `origin/main` @ `d19d41458` the file is `kernel/src/drivers/block/write_guard_logic.rs`
  (`NEO_LOG_v1` at `:55`); `kernel/src/write_guard_logic.rs` does not exist. The line numbers are right, the
  path is not. This is the relay-605 citation correction, still not carried.
- **§4.5's fresh-install row, `THINK:228`** still does not name the first record's base; see 2d.
- **§10, `THINK:425-434`** does not list the accumulated-rotation case; add it, or let §14's "not established"
  cover it.

## Recommendation

- **2b.0:** proceed. Nothing in this re-check blocks it.
- **2b.1 / 2b.1a:** the base rule is accepted as the right decision. Before the format freeze, add the
  anchor-field lifecycle (clear to unknown on content change), refuse a reported anchor below the base or off
  the chain, pin the first record's base, and decide the manifest-vs-kernel-report provenance. The negative tests
  in §14 (`THINK:505-507`) gain those cases.
- **2b.2 / 2b.4:** state the accumulated cap and the rollback case; keep the safe refusal.
- **Docs-only:** no code, no QEMU, no close-gate, no disk reclaim.
