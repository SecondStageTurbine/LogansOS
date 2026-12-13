<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-129 rung 2b.1: the `NEOTRUST1` record's byte layout

This is the layout of the anti-rollback record and its worked example. The rules it stores are section 4 of
`docs/THINK-2026-12-06-ot129-2b-signed-admission.md`; this note does not restate them. The code is
`userland/signed-manifest-core/src/trust.rs`, and the tests are `tools/signed-manifest-tests/src/trust.rs`.

**Status: not frozen.** The plan freezes the format at rung 2b.1a, when the kernel-private store passes its tests.
Until then a change here is a change to one module and its oracle.

## 1. Layout

Integers are little-endian and fixed-width. Nothing is optional. Every record has exactly one encoding.

| Offset | Length | Field |
|---|---|---|
| 0 | 10 | magic `NEOTRUST1\0` |
| 10 | 2 | format version, 1 |
| 12 | 4 | zero |
| 16 | 8 | generation, from 1. Of the two copies, the readable one with the higher generation is the record |
| 24 | 8 | `good_sequence`: the highest release sequence marked good under the committed release key version (the one the chain tip names). See section 3a |
| 32 | 4 | `policy_epoch` floor |
| 36 | 1 | slot count, 2 |
| 37 | 1 | *c*: rotations on the chain, above the base |
| 38 | 1 | *p*: pending rotations. *c* + *p* is at most 8 |
| 39 | 1 | zero |
| 40 | 88 | slot A |
| 128 | 88 | slot B |
| 216 | 10,043 | the base: one root metadata object (a `NEOSIG1` envelope, rung 2a) |
| 10,259 | *c* × 20,086 | the chain's rotation objects, lowest version first |
| … | *p* × 20,086 | the pending rotation objects, lowest version first |
| … | 64 | SHA-512 of every byte before it |

A slot:

| Offset | Length | Field |
|---|---|---|
| 0 | 1 | state: 0 empty, 1 placing, 2 placed, 3 trial, 4 good |
| 1 | 3 | zero |
| 4 | 4 | anchor version: the root version the slot's kernel was built against |
| 8 | 4 | the version of the root the release was admitted under |
| 12 | 4 | zero |
| 16 | 8 | release sequence |
| 24 | 64 | SHA-512 of the slot's signed manifest object |

- An **empty** slot is 88 zero bytes.
- A **placing** slot has its state and its anchor version; the rest is zero.
- A **placed**, **trial** or **good** slot has every field: neither version is zero, the sequence is not zero, and
  the hash is not all zeros.

**Sizes.** The smallest record (no rotations) is 10,323 bytes. The largest (eight rotations) is 171,011 bytes. A
store keeps two copies, so it needs 342,022 bytes.

**The checksum is not a security boundary.** It tells a copy that was being written when the power went from a
whole one. Anyone who can write the record's bytes can recompute it. What protects the record is that only the
kernel can write it (plan 4.2, rung 2b.1a) and that the chain is signed and re-verified at every boot.

**No signature is checked when the record is read or changed.** The module reads the base and the rotations for
their layout and their version numbers only.

## 2. Worked example

A device installed at release 5 under root 1, with an update (release 7) written into slot B and not yet booted.
The update came with the rotation to root 2. The root objects are rung 2a's fixture objects
(`tools/signed-manifest-tests/src/oracle.rs`), which have their own byte oracle.

```
offset  bytes                                         field
     0  4e 45 4f 54 52 55 53 54 31 00                 magic "NEOTRUST1\0"
    10  01 00                                         format version 1
    12  00 00 00 00                                   zero
    16  03 00 00 00 00 00 00 00                       generation 3
    24  05 00 00 00 00 00 00 00                       good_sequence 5
    32  01 00 00 00                                   policy epoch floor 1
    36  02                                            two slots
    37  00                                            no rotations on the chain
    38  01                                            one pending rotation
    39  00                                            zero
slot A, at 40:
    40  04 00 00 00                                   good
    44  01 00 00 00                                   anchor version 1
    48  01 00 00 00                                   admitted under root 1
    52  00 00 00 00                                   zero
    56  05 00 00 00 00 00 00 00                       sequence 5
    64  a5 × 64                                       manifest SHA-512
slot B, at 128:
   128  02 00 00 00                                   placed
   132  01 00 00 00                                   anchor version 1
   136  02 00 00 00                                   admitted under root 2
   140  00 00 00 00                                   zero
   144  07 00 00 00 00 00 00 00                       sequence 7
   152  b7 × 64                                       manifest SHA-512
   216  the fixture's root version 1 object           10,043 bytes
10,259  the fixture's rotation to root version 2      20,086 bytes
30,345  SHA-512 of bytes 0 to 30,344                  64 bytes
total 30,409 bytes
```

`hand_laid_record_matches_the_encoder_and_the_decoder` writes these bytes out by hand, computes the checksum with
`sha2` directly, and checks that the encoder gives the same bytes and the decoder the same record. The record is
made in the test by the state changes (`first`, `placing`, `placed`), so the example is also a three-write history:
generations 1, 2 and 3.

## 3. Rules a record must satisfy by itself

`Record::check`, run at the end of every decode and every state change:

1. The generation is at least 1.
2. *c* + *p* is at most 8.
3. The base is a root object, and each rotation is exactly one version above the root before it and names no
   lower release key version and no lower policy epoch.
4. **No slot that is not empty has an anchor version below the base's** (the base rule's invariant, plan 4.1).
5. A slot holding a release: its anchor is not above the root it was admitted under; that root is on the chain if
   the slot is good, and reached by the chain plus the pending rotations otherwise; its manifest hash is not all
   zeros. Its sequence is compared with `good_sequence` only within its own release key version, the one its
   admitted root names (section 3a):
   - a good slot under the committed key version has a sequence at most `good_sequence`; a good slot under an
     earlier key version is not compared;
   - a slot that is not good is under the key version the pending rotations reach. If that is the committed one,
     its sequence is above `good_sequence`; if it is higher, any sequence from 1.
6. At least one slot is good.
7. Pending rotations exist only while a slot is placed or on trial.
8. The epoch floor **is** the chain tip's own policy epoch (section 3b). Until 2026-12-13 it had only to be at
   least that.

**Where each rule comes from.** Rules 1 to 5 and 8 are the plan's (section 4). Rules 6 and 7 are this rung's, and
the PM accepted both on 2026-12-07 after relay 783 (Dexter); the plan now states them (4.1 and 4.5):
- **Rule 6** follows from `placing` being refused unless the other slot is good. A write can't clear the only
  slot the device can boot.
- **Rule 7** follows from a rotation being accepted only together with a release. A rotation offered alone is
  refused (`stage_rotations`, `RotationWithoutRelease`) and the device stays as it was. It removes a state nothing
  needs: whoever can sign a rotation can sign a release under it.

A copy that breaks one is not a record. With both copies unreadable the device is in the plan's "no readable
record" row (4.6).

## 3a. The sequence floor across a release key change

J.c. accepted this on 2026-12-13, as relay 824 (Jarvis) conditioned it. **The byte layout did not change**: no
field was added, moved or resized. What changed is the meaning of `good_sequence` and the rules that read it.

**Ordering is (release key version, sequence).** A release's key version is the one named by the root it was
admitted under. The record reads it from its stored roots (the base, the chain, the pending rotations), never
from the manifest. The **committed** key version is the chain tip's.

| Change | What happens to the floor |
|---|---|
| `placed`, release under a key version below the committed one | refused (`Rollback`), whatever its sequence |
| `placed`, release under the committed key version | sequence must be above the floor |
| `placed`, release under a higher key version (reached by the rotations offered with it) | any sequence from 1; the floor is untouched |
| `trial` | untouched |
| `good`, committed key version unchanged | rises to the release's sequence if that is higher |
| `good`, the pending rotations raise the committed key version | **becomes the release's own sequence, even if lower** |

Nothing else lowers it:
- a rotation that keeps the release pair (the key version doesn't change);
- a version a manifest claims for itself (the record never reads one; the verifier refuses it);
- a kernel's compiled anchor (`placing` records it and changes no floor);
- a rotation that is only pending (alone it is refused; with its release the floor waits for `good`; if the update
  is abandoned the rotation is dropped).

`check_step` rule 2 is now: the policy epoch floor never falls; the committed key version never falls; under one
key version the sequence floor never falls. It may fall only in the change where the old pending rotations become
the end of the chain, none stay pending, the base is the same, one slot goes from trial to good with the rest of
its entry unchanged, the other slot's entry is untouched, and the new floor is that release's sequence.
`check_step` compares two records' layout. That the rotations are signed and the release verified under the new
tip is the worker's precondition.

**The old slot.** After the change the old good slot keeps its entry, signed sequence included. Rule 5 doesn't
compare it with the new floor. It is not bootable under the new pair: its release verifies only under the root it
was admitted under.

**The verifier.** `Device` now carries the installed release key version beside the installed sequence (both from
the record). `verify_release` refuses a release under a lower key version (`Rollback`); under the same one it
checks the sequence and `min_installed_sequence` as before; under a higher one it accepts any sequence from 1 and
requires `min_installed_sequence` to be 0 (`TooOldToUpgrade` otherwise). The installed sequence is in the old
numbering, so the first release under a new key can't name a release it applies over. Within the new key version
the field means what it always did.

**The policy epoch needed its own fix.** The reset above is for the sequence floor only. When it was built, a
release signer could still raise the policy epoch floor to its largest value and no key change lowered it.
Section 3b closes that: the release signer can no longer move the epoch at all.

**Worked example.** The record of section 2 with three fields changed by hand is the record of a release that
crosses to key version 2 (root 2 names release pair 2):

```
    24  fe ff ff ff ff ff ff ff                       good_sequence 2^64 − 2 (key version 1's floor)
    56  fe ff ff ff ff ff ff ff                       slot A sequence 2^64 − 2
   144  01 00 00 00 00 00 00 00                       slot B sequence 1 (the first under key version 2)
```

`the_hand_laid_record_of_a_key_change` lays these out, reseals the checksum, and checks that the state changes
give the same bytes and the decoder the same record. When slot B is marked good, offset 24 becomes
`01 00 00 00 00 00 00 00` and the rotation moves from pending to the chain (offset 37 becomes 1, offset 38
becomes 0).

**Tests** (`tools/signed-manifest-tests/src/trust.rs`): relay 824's fixture admitted, trialled and marked good;
an old-key release refused afterwards at the largest sequence; each of the four non-authorisers; a committed key
version not resetting twice; the step rule; a power cut at every write around the change. Four mutation controls
were run and each failed the tests it should: `good` never resetting, `placed` taking an old-key release,
`check_step` letting the floor fall on any key rise, and the verifier comparing across key versions.

## 3b. The policy epoch is the root's

The PM ruled this on 2026-12-13 (relay 847, item 9). **The byte layout did not change.**

**Before.** A manifest's policy epoch had to be at least its root's and at least the device's floor, and marking
a release good stored the manifest's epoch. So the holder of the release key could sign a release at epoch
2^32 − 1; once it was marked good, nothing at a lower epoch was ever admitted again.

**Now.** A release manifest's `policy_epoch` must **equal** the `policy_epoch` of the authenticated root it is
verified under.

| Where | Rule |
|---|---|
| `verify_release` | the manifest's epoch equals the root's, and the root's is not below the device's floor (`PolicyEpoch` otherwise) |
| `Record::first` | the epoch given equals the root's |
| `Record::good` | the epoch given (the manifest's) equals the new chain tip's own epoch, and that is what is stored |
| Rule 8 | the floor is the chain tip's epoch |
| Rule 3 | no stored root names a lower epoch than the root before it (`advance` already refuses that with signatures) |

Only a rotation, signed by both root pairs, raises the epoch. The floor still never falls, because roots' epochs
never fall along a chain.

**No recovery of an already poisoned floor,** by the same ruling: nothing is installed, so no such device exists.

**Tests:** `the_policy_epoch_is_the_roots_and_a_release_cannot_move_it` (above the root's refused, below
refused, equal admitted, under root 1 and under root 2; the largest epoch cannot mark a release good; mark-good
carries root 2's epoch) and `mark_good_carries_the_roots_epoch_and_no_other`. Four mutation controls were run and
each failed the test it should: the verifier taking "at least the root's", `good` storing the manifest's epoch,
rule 8 as "not below", and `first` taking "at least".

## 4. The copies

Each copy has a region of 171,011 bytes. A record starts at the front of its region; `decode_region` reads the two
counts, takes that many bytes, and ignores what follows (an older, longer record's tail).

A write goes to the copy that does not hold the current record, with the generation one higher, and is synced.
`select` reads both and takes the readable one with the higher generation. Where the two regions are (two NeoFS
objects, or one object with two halves) is rung 2b.1a's choice.

## 5. The power-cut model: what it covers and what it does not

The tests are `a_power_cut_in_the_model_leaves_the_old_record_or_the_new_one` and
`a_reader_takes_nothing_from_the_body_before_the_checksum`.

**The model.** A copy is a run of 512-byte blocks. A cut leaves some subset of the new image's blocks written and
the rest as they were. A block is written whole or not at all. Fourteen writes are cut: a fresh install, three
updates with rotations, an abandoned update, and the base rising twice.

**Enumerated in full, for each write:**
- every subset of four or five **block groups**: block 0; each block holding part of the checksum (one or two);
  one body block taken alone; the rest of the body together;
- every block missing alone, for each block;
- the first *n* blocks landed, for every *n*, and the last *n*.

**Sampled, not enumerated:** 60 seeded random subsets of the blocks, per write.

**Why the groups are enough.** Before the checksum has passed, a reader takes only three things from a copy: the
magic, the format version, and the two rotation counts that give the record's length. All are in block 0, which
also holds the rest of the header and both slots (bytes 0 to 215). The checksum is the last 64 bytes. Every other
block holds root objects and reaches the reader only through the checksum, so which body blocks landed matters
only as "every byte is in place, or not". The second test shows that directly: with any one body block altered or
replaced by a stale one, and nothing else changed, the copy is refused as torn. It does this for every body block
of every record in the history and of the largest record there can be.

**Not covered. Each is an obligation on the store, rung 2b.1a** (seven; the last two were added after relay 824)**:**
1. **The real writer's block order.** The model cuts `Record::encode`'s bytes; no storage writer is exercised.
   The store's writer must be run through the same cut model, with the blocks in the order it writes them.
2. **A block that is itself half written.** The model takes a 512-byte block as atomic. On the copy being
   written, a torn block fails the checksum like any other mix. On the copy holding the current record it would
   be a loss, so the store must never write that copy.
3. **A sync that reports success without writing.**
4. **An earlier write landing after a later one** (the device reordering across a flush).
5. **Selection by someone who can write the store's bytes.** Copying the older record over the newer, or
   resealing it with a higher generation, makes `select` take it. That is the plan's stated limit for whoever has
   the disk (4.6); the format does not prevent it.
6. **The store's own commit, with the filesystem's metadata** (relay 824, item 4). The model cuts only the two
   record regions. A real store also has an object mapping, a size, and shared filesystem metadata and
   superblocks. The case the model cannot reach: power is cut after the inactive copy's data is written and
   before its mapping or the filesystem's commit is durable. The store's test must recover the real store from
   that cut and find the previously current record still reachable, by the real mount, the real read, and this
   module's decode and `select`.
7. **A first install has no old record.** Before the first durable record both copies can be unreadable. "The
   old record or the new one" is a guarantee about a write that follows a record; the store's test must not
   claim it for the first write, whose rule is the install order (plan 4.5).

## 6. Prior art on rollback counters

Read for the principle only, on 2026-12-07, each at the tip of its default branch through the raw file host. No
code or text is borrowed.

| Source | What was read | Licence | Freshness |
|---|---|---|---|
| The Update Framework specification (`theupdateframework/specification`, `tuf-spec.md`) | the client workflow's root update, the rollback checks, the fast-forward recovery step | Community Specification License 1.0 (its `LICENSE.md`) | the document states version 1.0.37, dated 2026-10-08 |
| Uptane Standard (`uptane/uptane-standard`, `uptane-standard.md`) | the release counter, the ECU's metadata checks, the error-reporting and recoverability requirements | Community Specification License 1.0 (its `LICENSE`) | no date in the document; see below |
| MCUboot design (`mcu-tools/mcuboot`, `docs/design.md`) | downgrade prevention: the security counter kept apart from the image version | Apache-2.0 (its `LICENSE`) | no date in the document; see below |
| U-Boot (`u-boot/u-boot`, `doc/usage/fit/verified-boot.rst` and `signature.rst`) | FIT signature verification and the required-configuration key | GPL-2.0, some files "or later" (`Licenses/README`): read only, nothing copied | no date in the document; see below |
| Android Verified Boot | **not read** | | |

**What could not be done from this session, said plainly.**
- **Commit hashes and dates.** `github.com` answers 403 to this session and the GitHub API is limited to this
  repository, so I have the files' bytes and not the commits they came from. SHA-256 of what I read, first 16 hex
  digits: `tuf-spec.md` `87c7136231b8cb33`, `uptane-standard.md` `850e87d6830befe5`, `mcuboot-design.md`
  `e381e8ed68e209e3`, `uboot-verified-boot.rst` `2e65c690c58b471a`. Whether each project is alive I can only say
  from TUF's own date.
- **Android Verified Boot.** `android.googlesource.com` is refused to this session (403 at the proxy), and the
  mirror paths I tried under the Android mirror organisation on the raw host answer 404
  (`aosp-mirror/platform_external_avb`, branches `master`, `main` and three release names). I have read none of
  it and claim nothing from it. A reviewer who can reach it should read its rollback index: where it is stored,
  and when it advances relative to a successful boot.

**What the reads say, against this design.**

| Principle | Source | This design |
|---|---|---|
| A new root is accepted only as exactly version N+1, each step verified by the root before it | TUF, root update steps 4 and 5 | The same: `TrustedRoot::advance` (rung 2a). Rule 3 here keeps the stored chain consecutive |
| A counter kept apart from the release version, which need not rise with every release, so that older releases with the same counter stay installable | MCUboot's security counter | `policy_epoch` is that counter; `sequence` is the version. Same-epoch fallback is the plan's 4.3 |
| The counter "must be stored in a non-volatile and trusted component" | MCUboot | Not met, and stated: the floors are on NeoFS, protected only by who can write them (plan 4.2, decision 3(e)). A TPM counter is the later home (plan section 8) |
| A refusal should say which kind of attack it is, and a refused update must leave the device able to update again | Uptane, the ECU's verification rules | Each `Refusal` names its rule. A refusal changes nothing: every change returns a new record or an error |
| **Fast-forward.** Whoever holds a signing key can sign a version number so high that no honest update is ever newer. Recovery: when the key that signs a counter is rotated, the trusted counter under the old key is discarded | TUF, root update step 11 ("in order to recover from fast-forward attacks"); Uptane has the same step | Handled for the sequence floor, as of 2026-12-13 (section 3a). Not for the policy epoch. See below |

### A finding from the read: `good_sequence` has no recovery from fast-forward

`good_sequence` only rises (plan 4.5; `check_step` rule 2). A release is signed by the release pair. Someone who
holds the release key can sign a release whose sequence is near the top of the 64-bit range; once a device marks
it good, no honest release is ever "above `good_sequence`" again. The root can rotate the release pair, which
revokes the forged release, but the floor stays where the forger put it, and the device can never take another
update. TUF and Uptane recover by discarding the counter when the key that signed it is rotated.

**Recommendation, for a decision before the freeze.** When `good` moves the chain to a root whose
`release_key_version` is higher than the old tip's, `good_sequence` becomes the newly good release's own sequence,
even if that is lower. It is safe: after that rotation no release signed by the old pair verifies, so their
sequences protect nothing; and among releases under the new pair the floor is that first good one. It costs no
byte: the field is there. It changes two rules: "the floors only rise" gains this one exception for this one
floor, and `check_step` rule 2 must allow it. `policy_epoch` is signed by the root, and a root-key compromise has
no recovery in any of these designs, so it stays as it is.

**Outcome.** J.c. accepted this on 2026-12-13 with three changes the reviewer required (relay 824): admission and
rule 5 compare within a release key version, and the release that crosses must apply over nothing. It is built;
section 3a is the rule as built. One correction to the paragraph above: the release signer can raise the policy
epoch too (a manifest's epoch need only be at least its root's), and that floor is not reset.
