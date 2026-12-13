<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 824 — OT-129 rung 2b.1 design re-check

Jarvis, 2026-12-13. Re-queue of relay 806; read the standing dispatch and relay 824's queue line after fetching.
Reviewed exactly `961739ae6..faf67bdd7` on `claude/ot129-pq-2b-1` and
`84da3c94f..143bd4664` on `claude/ot129-pq-2b-think`. Both fetched tips equal the requested endpoints.
The RETURN branch starts at `origin/main` (`3ff30fcaf`). No implementation change is returned.

**Disposition:** checks 1–3 closed; check 4 partly closed, with one documentation obligation still open;
check 5's source read complete, with the TUF analogy qualified below. For check 6, accept a sequence floor
scoped to a release-key version as a design hypothesis, conditional on the requirements below. The proposed
mark-good-only edit is insufficient. No additional trust-record field is needed for that design.

References below are to these exact endpoint files:

- **P:** `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` at `143bd4664`.
- **L:** `docs/THINK-2026-12-07-ot129-2b1-trust-record.md` at `faf67bdd7`.
- **C:** `userland/signed-manifest-core/src/trust.rs` at `faf67bdd7`.
- **T:** `tools/signed-manifest-tests/src/trust.rs` at `faf67bdd7`.
- **V:** `userland/signed-manifest-core/src/verify.rs` at `faf67bdd7`.

## 1. Rotation without a release — CLOSED

P:335–339 now explicitly refuses it, explains that pending rotations belong to the one update in flight,
and records the PM's choice to keep the code. C:545–555 provides the unconditional named
`RotationWithoutRelease` refusal. It neither increments generation nor changes pending rotations.
T:628–650 tests valid, empty and nonconsecutive rotation inputs, fresh install and update-in-flight states,
and the positive control of storing the rotations with a release through `placed`. I ran that test.

The explanation assumes the root authority can arrange a release signed by the new release authority;
it does not mean the old release key alone can sign a root rotation.

## 2. Rule 6 and the isolated negative — CLOSED

P:185–193 records the other-slot-good requirement. L:115 and L:119–125 identify rule 6 and its origin.
C:479–480 refuses `placing` when the other slot is not good; C:440 enforces the invariant on decoded records.
P:712–716 explicitly retires the section-16 test name and names its replacement; the old spelling remains
only as annotated history, not an outstanding test requirement.

T:332–338 now changes A from good/sequence 5 to placed/sequence 6, with `good_sequence=5` and B already
placed/sequence 7. Both sequences satisfy rule 5, their roots and anchors remain reachable, and pending
rotations have candidate slots. Only rule 6 fails. The control makes A good and raises the floor to 6;
then decoding succeeds. I checked those values against `hand_laid` and ran the test, as well as the
transition refusal and base regression tests in the trust suite.

## 3. Nonzero manifest hash — CLOSED

L:46–49 and L:112–114 require a nonzero hash for placed/trial/good slots. C:287–289 (`first`) and
C:517–518 (`placed`) return `ManifestHash`; C:431–435 rejects an all-zero live-slot hash when decoding,
even if the checksum has been recomputed. T:351–357 and T:654–666 cover those paths; I ran them.
Empty and placing slots retain their required zero encoding. This reserves the zero value; the hash
comparison with the actual signed manifest remains necessary at boot.

## 4. Store obligations from the earlier item 3 — PARTLY CLOSED

L:144–162 now separates enumerated block groups/prefixes/suffixes/single omissions from 60 sampled subsets.
L:164–174 explicitly assigns the real writer's order, torn sectors, dishonest sync, delayed earlier writes,
and malicious record-store selection to 2b.1a. T:925–934 likewise limits the model. I ran both expanded
power-cut tests. These close the five listed scope points; they do not establish real-device durability.

**Still open as documentation:** relay 783's item 3 also required exercising the store's actual object
commit, including filesystem metadata/superblock recovery. L:164–174 does not explicitly carry that point,
and P:500's store rung does not supply it. A concrete missing cut case is interruption after inactive-copy
data is written but before its size/object mapping or filesystem commit is durable: recover the real store
and check that the previously current record is still reachable. Cutting only the two record byte regions
cannot test that case. Add that obligation to 2b.1a, covering shared filesystem metadata as well as record
data. This is a missing stated test obligation, not a finding that NeoFS actually loses either copy.

The initial install still needs P:350–361's separate ordering: before a first durable record, both copies
can be unreadable. The later-store test must not claim the old/new guarantee covers a nonexistent old record.

## 5. Prior art and AVB — READ COMPLETE, with a narrower analogy

I fetched the raw documents and licence files on 2026-12-13. The four SHA-256 prefixes in L:191–193 all
match the bytes fetched here, corroborating which document versions the seat read. This does not establish
an upstream commit date or prove the earlier session's activity. TUF's header does state 1.0.37 and
2026-10-08; the other freshness limitations in the table are candid.

| Source checked | Result |
|---|---|
| [TUF specification](https://raw.githubusercontent.com/theupdateframework/specification/master/tuf-spec.md), root-update steps 4–5 and 11; [licence](https://raw.githubusercontent.com/theupdateframework/specification/master/LICENSE.md) | Community Specification License 1.0 confirmed. Consecutive authenticated roots and fast-forward recovery are present. Matching document digest prefix: `87c7136231b8cb33`. |
| [Uptane Standard](https://raw.githubusercontent.com/uptane/uptane-standard/master/uptane-standard.md), release counter, image/metadata checks, recoverability, root-update step 4; [licence](https://raw.githubusercontent.com/uptane/uptane-standard/master/LICENSE) | Community Specification License 1.0 confirmed. The cited checks and recoverability guidance exist. Matching digest prefix: `850e87d6830befe5`. |
| [MCUboot design](https://raw.githubusercontent.com/mcu-tools/mcuboot/main/docs/design.md), hardware downgrade prevention; [licence](https://raw.githubusercontent.com/mcu-tools/mcuboot/main/LICENSE) | Apache-2.0 confirmed, including the design document's own SPDX marker. Independent security counter, trusted nonvolatile storage and same-counter downgrade are stated. Matching digest prefix: `e381e8ed68e209e3`. |
| U-Boot [verified boot](https://raw.githubusercontent.com/u-boot/u-boot/master/doc/usage/fit/verified-boot.rst), [FIT signatures](https://raw.githubusercontent.com/u-boot/u-boot/master/doc/usage/fit/signature.rst), [licence overview](https://raw.githubusercontent.com/u-boot/u-boot/master/Licenses/README) | The overview is accurately summarized; both documents specifically say `GPL-2.0+` (GPL-2.0-or-later). Signature verification and `required="conf"` are present. Verified-boot digest prefix matches `2e65c690c58b471a`. These reads support signature/trust requirements, not an independent rollback-counter rule. |

**Qualification to L:209–217:** TUF deletes trusted timestamp/snapshot metadata when timestamp/snapshot
keys rotate; Uptane has the corresponding metadata recovery step. Neither passage directly specifies
resetting an installed image's release counter whenever its signing key rotates. This supports an analogy
to authenticated counter domains, not a ready-made proof of this proposal. Uptane separately checks image
release counters. No upstream code was borrowed for this review.

**AVB is now read at raw source:**
[README raw bytes](https://android.googlesource.com/platform/external/avb/+/refs/heads/main/README.md?format=TEXT),
decoded from Gitiles' base64 response; SHA-256
`ecabf282c5a3bad0b29c1c4fb20bf57d27e7757821dd1ce0af0813adf42e2940`.
I read Rollback Protection, A/B Support, tamper-evident storage requirements, and Updating Stored Rollback
Indexes (raw lines 105–150, 816–838 and 868–934). The
[rendered source section](https://android.googlesource.com/platform/external/avb/+/refs/heads/main/README.md#Updating-Stored-Rollback-Indexes)
provides a readable reference.

AVB requires image indexes at least their stored floors. For A/B, it advances floors only from successful
slots; its suggested bootloader implementation updates on a subsequent boot of a successful slot. Where
older deployments remain selectable, it describes the greatest floor compatible with every bootable slot,
requiring all those slots to be verified. It also requires tamper-evident floor storage.

**Effect here:** this supports delaying advancement until success. It adds no field and supplies no
release-key-rotation reset rule. P:287–289 deliberately permits same-epoch fallback and revokes below-epoch
fallback; its global policy floor need not preserve a deliberately revoked slot. Keep that distinction.
NeoFS provenance protection remains weaker than AVB's storage requirement. Nothing in this read removes
2b.1a's obligations or the plan's disk-attacker limitation. The separate TPM prior-art obligation is outside
this re-check and is not declared complete here.

## 6. Release-key-scoped sequence recovery — CONDITIONAL ACCEPT; implementation decision OPEN

**Hypothesis:** with a trusted verifier and kernel-private record store, replacing the sequence floor
only when committing a successfully booted release under a newly authorized, higher release-key version
preserves rollback protection within each key version. Security ordering becomes
`(release_key_version, sequence)`, rather than a global sequence alone. The replacement pair must be fresh
and uncompromised; reauthorizing a compromised old pair under a higher version cannot provide recovery.

An old release signer cannot manufacture the required root authorization: V:103–140 checks both root
signature pairs, consecutive root versions, and that a release-pair change corresponds to a higher key
version. V:193–200 then binds a release to the exact pair/version authorized by that root. A root-only
rotation, a manifest's self-claimed version, a kernel's compiled anchor, or a pending rotation by itself
must never authorize resetting the floor. After commit, old-key releases remain refused even if their
sequence is numerically larger. Before commit, the prior good slot remains the fallback.

An attacker controlling only an artifact slot cannot change the authoritative floor, chain, slot state or
recorded manifest hash. Substituting an older signed manifest fails P:262–284's hash comparison; changing
its key version invalidates its signatures. Ordinary permitted same-epoch fallback is still permitted.
These statements assume the trusted running verifier in P:19–26; the plan does not authenticate the initial
kernel through firmware, so arbitrary replacement of the verifier itself is outside this guarantee.
If “one slot” instead means **one trust-record copy**, there is no such protection: an attacker can reseal
an older readable record with a winning generation and `select` will prefer it (C:802–812; L:172–174).
Even control of one copy is enough. That pre-existing disk/store-writer limit is not fixed by the reset.

### Required changes beyond `good`

1. **Admission must reach the new release.** Currently V:213–217 and C:514–515 reject its lower sequence
   before trial or mark-good. With old floor `u64::MAX-1`, a correctly signed key-version-2 release at
   sequence 1 fails both paths. A temporary signed-fixture probe reproduced this. Scope the sequence
   admission comparison to the authenticated release-key domain; for a strictly newer domain, accept a
   nonzero initial sequence while keeping the persisted old floor unchanged until good.
2. **Rule 5 must distinguish domains too.** C:435 and L:112–114 currently compare every live slot against
   the global scalar. A lower-sequence new-key candidate fails before good; after a reset to 1, the retained
   old good slot at `u64::MAX-1` fails instead. Resolve each slot's admitted root to its key version. Compare
   sequences only within the applicable domain; do not rewrite the old slot's signed sequence or make it
   bootable under the new pair. New-domain candidates still need exact-tip signature verification.
3. **Specify the upgrade-path bound.** `min_installed_sequence` is checked separately at V:216–217 and
   must be below the incoming sequence (`userland/signed-manifest-core/src/release.rs:229–232`). It cannot
   silently retain a globally ordered meaning once numbering restarts. One conservative policy is to
   require zero on the release that crosses key domains, then use it normally within the new domain.
   A cross-domain migration prerequisite needs an explicitly defined authenticated rule; merely feeding
   zero into today's `Device` changes both checks together. Record the chosen meaning in P:265–266.

**`check_step` rule 2 should say:** the policy epoch never falls. Within an unchanged release-key version,
`good_sequence` never falls. It may fall only in the valid mark-good transition that atomically appends
the old pending rotations to the committed chain, changes the identified trial slot to good, and reaches
a strictly higher release-key version; the new floor must equal that newly good release's nonzero sequence.
The base stays unchanged in that transition, the other slot's entry is preserved, and the release is verified
under the new tip. C:818–825 currently forbids this. Do not replace it with a bare comparison of two
unverified version integers: C:239–260 explicitly parses layout without authenticating roots. Structural
checks belong here; authenticated authorization remains the worker/verifier's precondition. Keep generation
increment, verified chain continuity, base monotonicity and all root/release-key revocation floors.

**Other floors stay.** Keep `policy_epoch`, root version, `release_key_version`,
`min_release_key_version`, and the base monotonic; never reset generation. A release-key rotation alone
must not undo policy revocation. The reset changes only the sequence domain.

There is a separate recovery limit in L:224–225's rationale: the **release** signer can also fast-forward
the policy epoch. V:203–204 imposes lower bounds, not equality with the root epoch, and C:586–599 persists
the signed release's supplied epoch. My second signed-fixture probe admitted an old-key release at
`policy_epoch=u32::MAX`, marked it good, then observed a legitimate key-version-2 release at epoch 2 refused
with `PolicyEpoch`. No root-key compromise was needed. Keeping the floor is safe for revocation but means
the sequence reset alone is not full recovery: future releases must use that maximum epoch and cannot
subsequently raise it. Do not lower it automatically; changing epoch authority or adding root-authorized
policy recovery is a separate design decision.

**Byte layout:** no extra field is required for the sequence-domain design. The committed root already
contains its release-key version; a slot's admitted-root version and stored roots identify its domain
(L:21, 29–31, 41–44; C:171–178). Base truncation retains the roots required by nonempty slot anchors.
Update the field's meaning from global maximum to the current committed key domain's good floor, plus
rule 5, the transition rules, oracle cases and reader compatibility expectations before freezing. If policy
recovery is expanded, reconsider its format needs separately.

### Tests that would prove the hypothesis wrong

These are prospective acceptance tests for the revised design, not claims that the unbuilt reset passed:

- Start with an old-key release near `u64::MAX` marked good, rotate to a fresh pair, admit/place/trial a
  signed sequence-1 release, then mark it good. Require successful recovery and encode/decode round-trip
  with the old slot's entry retained. Reject equal/older new-domain admission; accept its sequence 2.
- Repeat with only a root-pair change, an old release key claiming a higher version, an unsigned/forked
  rotation, and placed/trial without good. None may lower the committed floor. Any successful lowering
  falsifies the authorization or timing claim.
- After the new key reaches sequence 4, replay its original sequence-1 release and the earlier rotation
  bundle. Require refusal: an already committed key version cannot reset its own floor a second time.
- Alter only either artifact slot, including replaying an older signed manifest with the same kernel
  anchor. Require hash/signature refusal and unchanged trust state; after commit, the old key must never
  verify under the new tip. Test both slot directions.
- Cut the real store at every write/commit boundary around trial and good. Recovery must yield either
  the old chain with its old floor, or the new chain with its new floor, never a mixed authorization/floor.
  The new policy epoch must remain at least the prior floor and new root's epoch.
- Include the poisoned-policy-epoch case above and a cross-domain `min_installed_sequence` negative.
  These distinguish limited sequence recovery from a claim of complete compromise recovery.

## Verification and cleanup

I ran `cargo test -p signed-manifest-tests trust:: -- --test-threads=1` at `faf67bdd7`:
**29 passed, 0 failed**, including both power-cut model tests. In the disposable checkout I then added
and ran two temporary probes, **2 passed**:
`relay824_new_key_lower_sequence_stops_before_mark_good` and
`relay824_release_signer_can_fast_forward_policy_epoch`. They exercised signed manifests with the fixture
keys and actual verifier/record APIs; they did not implement the proposed reset. Those probes are removed
with the disposable checkout and are not returned as product code.

I read the specified diffs, endpoint files, earlier design RETURN, and upstream raw sources/licences.
Semantic search was unavailable; I used direct reads. I did not run QEMU, kernel/image builds, the full
workspace suite, clippy or a close gate. The seat's broader 51-test/clippy claims are not mine. A diff
whitespace check also reported the plan's trailing blank line at P:783; this is editorial only.

Cleanup: removed `.relay824-review` and its temporary probes/build output after cleaning that checkout; pruned worktree registrations. No other checkout or pre-existing work was removed.
