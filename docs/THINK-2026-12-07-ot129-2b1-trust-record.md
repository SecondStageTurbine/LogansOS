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
| 24 | 8 | `good_sequence`: the highest release sequence marked good |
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
- A **placed**, **trial** or **good** slot has every field, and none of the two versions or the sequence is zero.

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
3. The base is a root object, and each rotation is exactly one version above the root before it.
4. **No slot that is not empty has an anchor version below the base's** (the base rule's invariant, plan 4.1).
5. A slot holding a release: its anchor is not above the root it was admitted under; that root is on the chain if
   the slot is good, and reached by the chain plus the pending rotations otherwise; its sequence is at most
   `good_sequence` if it is good and above it otherwise.
6. At least one slot is good.
7. Pending rotations exist only while a slot is placed or on trial.
8. The epoch floor is not below the chain tip's own policy epoch.

A copy that breaks one is not a record. With both copies unreadable the device is in the plan's "no readable
record" row (4.6).

## 4. The copies

Each copy has a region of 171,011 bytes. A record starts at the front of its region; `decode_region` reads the two
counts, takes that many bytes, and ignores what follows (an older, longer record's tail).

A write goes to the copy that does not hold the current record, with the generation one higher, and is synced.
`select` reads both and takes the readable one with the higher generation. Where the two regions are (two NeoFS
objects, or one object with two halves) is rung 2b.1a's choice.
