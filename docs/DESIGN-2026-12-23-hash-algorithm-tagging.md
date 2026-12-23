<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: naming the hash algorithm in the three stored formats that leave it unsaid

**Date:** 2026-12-23. **Asked by:** J.c. ("yes, have a seat write the tagging design note"), after the Veilid
read (`docs/THINK-2026-12-23-veilid-design-read.md` on `claude/veilid-design-read`, adoption 1).
**Kind:** design only. Nothing is built, no format changes, no builds or gates were run.
**Follows:** `Plans/DECISION-2026-12-04-ot129-post-quantum.md` ("every stored format gets an algorithm identifier
and a version", line 21; row 5, line 15).

Every `file:line` is on `origin/main` at `c230a45f2` unless a branch is named.

## 0. Summary, and one thing to settle first

Three stored formats use BLAKE3 without saying so: the action log's chain, the install bundle's part digests, and
NeoFS's checksums. This note says where a tag goes in each, with bytes, and how each would be changed over.

They are not equally worth doing, and the note recommends treating them differently:

| Format | Recommendation | Why |
|---|---|---|
| Action log (`NAL1`) | **Do it, first.** Version 2 with a tagged, full-width link | It is the only one of the three with a real weakness today: its link is BLAKE3 cut to 128 bits (`docs/RESEARCH-2026-12-04-post-quantum-FINDINGS.md:111`), and decision 5 already says to version it. Userland only; no guard. |
| Install bundle (`NEOINST1`) | **Do it, small, after OT-129 2b.3 lands** | Four bytes in a reserved header field and a version bump. The bundle is built with its kernel and never outlives it, so there is nothing to migrate. |
| NeoFS | **Do not change the format now.** Write into the spec that format version 1 means BLAKE3, reserve the tag's place for version 2, and make the change only together with the write-guard build | The decision says "NeoFS's checksums stay as they are" and "a filesystem-wide hash migration isn't justified for checksums" (line 15). A tag needs a format-version bump, and the block write guard reads that version, so **the NeoFS rung touches the guard** (section 6). |

**The thing to settle first (question Q1, section 9):** the brief lists NeoFS; the decision of 2026-12-04 says its
checksums stay. Naming the algorithm is not changing it, so the two do not contradict each other, but a tag
cannot be added to NeoFS without a guard change. The NeoFS design is given in full below so that J.c. can choose.

## 1. The tag

**Reuse `pq-core`'s `SuiteTag` as it is** (`userland/pq-core/src/suite.rs:10-17`): 4 bytes, registry version `01`,
a reserved `00`, a 16-bit algorithm identifier, little-endian. A reader rejects a tag it does not know
(`suite.rs:5-8`).

The registry on `main` has no hash class. The unmerged OT-129 branch adds one: class `0x04`, with `0x0401` for
SHA-512 (`userland/pq-core/src/suite.rs:29` on `claude/ot129-pq-2b-3a`), which the signed manifest already uses
for artifact digests (`userland/signed-manifest-core/src/release.rs:19,156` on that branch).

**This design adds one identifier:**

| Identifier | Algorithm | Tag bytes |
|---|---|---|
| `0x0402` | BLAKE3, unkeyed hash mode, 256-bit output | `01 00 02 04` |

Rules that go with it:

- **The tag names the function; the format fixes the width.** A format that stores fewer bytes than the function
  gives stores the leading bytes, and says how many in its own layout. The tag does not carry a length.
- **Keyed BLAKE3 and BLAKE3 key derivation are different algorithms** and would get identifiers of their own.
  None is used by these three formats.
- **Untagged means BLAKE3-256**, for these three formats only, and only at the format versions that exist today.
  No later version may be untagged.
- **Whether an algorithm is allowed for a purpose is policy** (`suite.rs:31-32`), not a property of the tag. Each
  reader below has a fixed list of what it accepts; today that list is one entry.

Dependency: rung R0 (section 8) adds `0x0402`. If it lands before the OT-129 branch, it also adds the hash class
and must use the same class number and leave `0x0401` for SHA-512, so the two do not collide.

## 2. The action log, `NAL1`

### 2.1 Today

`userland/action-log-core/src/lib.rs`. One file, `/neofs/.system/actions.log` (`:33`), written only by the window
manager. Each record names the first 16 bytes of the BLAKE3 of the record before it (`:5-7`, `link` at
`:175-179`).

| Offset | Size | Field | Source |
|---:|---:|---|---|
| 0 | 4 | magic `NAL1` | `:26` |
| 4 | 2 | version = 1 | `:27` |
| 6 | 1 | kind | `:159` |
| 7 | 1 | action | `:160` |
| 8 | 8 | sequence | `:161` |
| 16 | 8 | wall-clock seconds | `:162` |
| 24 | 4 | detail | `:163` |
| 28 | 2 | path length | `:164` |
| 30 | 2 | intent length | `:165` |
| 32 | 16 | `prev`: first 16 bytes of BLAKE3(previous record) | `:166` |
| 48 | 1 | flags | `:167` |
| 49 | 15 | reserved, zero | `:168`, checked `:203` |
| 64 | | path, then intent | `:169-170` |

A reader that meets a record it cannot decode treats the chain as broken there (`verify`, `:275-284`). The window
manager then **cuts the rest of the file off**, keeps the cut bytes in `actions.broken`, and writes a record saying
so (`userland/neo-init/src/desktop_session/action_log.rs:13-14,292,303`).

### 2.2 Version 2: where the tag goes

A version 2 record has the same first 32 bytes, then a short fixed part, then one or two **links**, each tagged.

| Offset | Size | Field |
|---:|---:|---|
| 0 | 4 | magic `NAL1` |
| 4 | 2 | version = **2** |
| 6 | 26 | kind, action, sequence, time, detail, path length, intent length: as version 1 |
| 32 | 1 | flags (as version 1's byte 48) |
| 33 | 1 | link count `L`: 1 or 2 |
| 34 | 14 | reserved, zero |
| 48 | `L` × 40 | links |
| 48 + 40`L` | | path, then intent |

One link, 40 bytes:

| Offset | Size | Field |
|---:|---:|---|
| 0 | 4 | suite tag. Accepted today: `01 00 02 04` only |
| 4 | 1 | scope: `0` the record before this one; `1` every byte of the log before this record |
| 5 | 3 | reserved, zero |
| 8 | 32 | the digest, full width |

Rules:

- The first link always has scope 0. A record's scope-0 digest is over the previous record's complete bytes,
  links included.
- A second link, if present, has scope 1 **or** scope 0 under a different algorithm; never the same tag and
  scope twice.
- A reader refuses a record with a link count other than 1 or 2, an unknown tag, an unknown scope, or non-zero
  reserved bytes. Refusing means the chain is broken at that record, as today.
- Sequence numbers run on across the version change.

### 2.3 Hand-laid bytes

Laid out by hand from the tables above. The digests were computed with the pure-Python BLAKE3 in
`tools/neofs-inspect.py` (`blake3_digest`, `:122`), which shares no code with the Rust crate; it was first checked
against the published values for the empty input and for `abc`.

**Old layout.** Two version 1 records: sequence 0 (`Asked`, read, time 1,700,000,000, path `a`, intent `b`, UTC
flag) and sequence 1 (`Done`, one second later).

```text
record 0 (66 bytes)
4e 41 4c 31 01 00 01 01  00 00 00 00 00 00 00 00   NAL1, v1, kind 1, action 1, seq 0
00 f1 53 65 00 00 00 00  00 00 00 00 01 00 01 00   time, detail 0, path len 1, intent len 1
00 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00   prev: zero (first record)
01 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00   flags 1, 15 reserved
61 62                                              "a" "b"

BLAKE3(record 0) = aa65a1a1d52870f4498e309be6f9c7f5 cbf288a332af6eb87162225e5c469a24

record 1 (66 bytes)
4e 41 4c 31 01 00 07 01  01 00 00 00 00 00 00 00   NAL1, v1, kind 7, action 1, seq 1
01 f1 53 65 00 00 00 00  00 00 00 00 01 00 01 00
aa 65 a1 a1 d5 28 70 f4  49 8e 30 9b e6 f9 c7 f5   prev: first 16 bytes of BLAKE3(record 0)
01 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
61 62

BLAKE3(record 1)             = 22379514cb11b705c2bb339a147e45e2874d0937570219f6063ba20ebbfe6e3a
BLAKE3(record 0 ‖ record 1)  = c92842413c3efcb6f97938242e28aaf2f5c53d19cb8bc14c6382d8ffb89bbf6c
```

**New layout.** The first version 2 record is the **continuation record** (section 2.5): sequence 2, kind 6
(`Refused`), detail `0xFFFFFFFC`, path `actions.log`, intent `132` (the old file's length in bytes), two links.

```text
continuation record (142 bytes)
4e 41 4c 31 02 00 06 00  02 00 00 00 00 00 00 00   NAL1, v2, kind 6, action 0, seq 2
02 f1 53 65 00 00 00 00  fc ff ff ff 0b 00 03 00   time, detail fffffffc, path len 11, intent len 3
01 02 00 00 00 00 00 00  00 00 00 00 00 00 00 00   flags 1, 2 links, 14 reserved
01 00 02 04 00 00 00 00                            link 1: BLAKE3, scope 0
22 37 95 14 cb 11 b7 05  c2 bb 33 9a 14 7e 45 e2     BLAKE3(record 1), all 32 bytes
87 4d 09 37 57 02 19 f6  06 3b a2 0e bb fe 6e 3a
01 00 02 04 01 00 00 00                            link 2: BLAKE3, scope 1
c9 28 42 41 3c 3e fc b6  f9 79 38 24 2e 28 aa f2     BLAKE3(record 0 ‖ record 1)
f5 c5 3d 19 cb 8b c1 4c  63 82 d8 ff b8 9b bf 6c
61 63 74 69 6f 6e 73 2e  6c 6f 67 31 33 32         "actions.log" "132"

BLAKE3(continuation record) = 64d1ff3e0099e210eb0254c192a5f8353e67060ef7ff08d95eb1677aa964e8b7

next record (90 bytes): seq 3, Asked, read, path "a", intent "b"
4e 41 4c 31 02 00 01 01  03 00 00 00 00 00 00 00
03 f1 53 65 00 00 00 00  00 00 00 00 01 00 01 00
01 01 00 00 00 00 00 00  00 00 00 00 00 00 00 00   flags 1, 1 link
01 00 02 04 00 00 00 00                            link 1: BLAKE3, scope 0
64 d1 ff 3e 00 99 e2 10  eb 02 54 c1 92 a5 f8 35
3e 67 06 0e f7 ff 08 d9  5e b1 67 7a a9 64 e8 b7
61 62
```

The first 16 bytes of link 1 in the continuation record are what a version 1 `prev` would have held. The build
commits these bytes as the oracle and asserts them against the encoder and the decoder separately.

### 2.4 Two algorithms side by side, and when the old one may go

A chain cannot be strengthened after the fact by adding a second digest to each new record: record `n`'s new
digest covers record `n-1`, but record `n-1` reaches further back only through the old algorithm. So the change
is made at one record:

- **The change record** carries two links: scope 0 under the old algorithm (so a reader that knows only the old
  one can still walk across it), and scope 1 under the new algorithm, over every byte of the log before it. That
  second link pins the whole history under the new algorithm as of that moment.
- **Every record after it** carries one link, under the new algorithm.
- **The old algorithm may be dropped from the reader** once no log that the machine may still be asked to verify
  contains a record whose only link is under it and which lies after the last change record. In practice: the old
  algorithm stays readable for as long as the old part of the log is kept, and is never written again.
- The same mechanism lifts the version 1 history from a 128-bit link to a 256-bit one (section 2.5), with the
  algorithm unchanged.

After a rotation (the oldest records dropped, `lib.rs:101-105`) a scope-1 link whose range began before the
rotation point can no longer be recomputed. A reader reports it as "history before the rotation is gone", which
is what rotation already means, and still checks every scope-0 link.

### 2.5 Migration

**The hazard.** An older window manager that opens a log holding version 2 records cuts them off (section 2.1).
The bytes are kept beside the log, so nothing is destroyed, but the log no longer reads in order. An older
system can meet a newer log when an older install or live medium is booted on the same disk, and later when
updates can roll back.

**The rule: version 2 goes in a new file; the version 1 file is never written again and never rewritten.**

- New file: `/neofs/.system/actions.v2.log`. The old file stays byte for byte as it was.
- The new file's first record is the **continuation record**: kind `Refused`, a new detail value `0xFFFFFFFC`
  ("continues the version 1 log"), sequence = the next sequence number, path = the old file's name, intent = the
  old file's length in decimal. Link 1 (scope 0) is the full BLAKE3 of the old file's last record; link 2
  (scope 1) is the BLAKE3 of the whole old file.
- A machine with no old log starts the new file at sequence 0 with a zero scope-0 digest and one link, as
  version 1 starts with a zero `prev`.
- **Reading an old log:** by version 1 rules, unchanged. Untagged means BLAKE3 with a 16-byte link.
- **Reading across the boundary:** walk the old file by version 1 rules; check that its length is the one the
  continuation record names and that both of that record's digests match; then walk the new file.
- **An old system on a new disk:** it sees only its own file, intact, and appends version 1 records to it. When
  the newer system returns, the old file is longer than the continuation record says. That is not treated as
  damage: the newer window manager writes a record (kind `Refused`, a second new detail value, "the older log
  grew by N records after the boundary") and carries on. The extra records stay in the old file, verifiable by
  version 1 rules, and their place in time is given by their own timestamps. Nothing is cut.
- **In-place rewriting is not done at all.** The old file is evidence; rewriting it would destroy what it is
  evidence of.

### 2.6 What stays verifiable

The whole version 1 history, by version 1 rules; the join, by two full-width digests; everything after, by
full-width links. Truncating or replacing the old file after the change is detected by the continuation record's
scope-1 digest, which the 128-bit links alone could not promise.

What this does **not** give: protection against someone who can rewrite both files and recompute every link.
That needs a key or a trusted checkpoint, which is the other half of decision 5 ("authenticated audit evidence,
with a trusted checkpoint") and waits for the key service. This layout leaves room for it without another
version: a third scope value for a signature or checkpoint link, and 14 reserved bytes. See Q3.

### 2.7 Guard, kill-switch, invariant

- **Write guard:** not touched. The log is a file inside NeoFS.
- **Kill-switch:** a feature on `action-log-core` and the window manager (working name `action-log-v2`). Off: the
  writer produces version 1 records in `actions.log`, byte for byte as today, shown by the existing oracle
  (`userland/action-log-core/src/tests.rs:2`) staying unchanged and passing, and by the window manager's binary
  being identical to `main`'s with the feature off. On: the reader accepts both versions; the writer writes
  version 2.
- **I-12** (`docs/complexity-governance.md:83`): not relaxed. The version 1 oracle stays; the bytes in 2.3 are
  added as a second oracle. No new invariant.

## 3. The install bundle, `NEOINST1`

### 3.1 Today

`kernel/src/install_bundle_logic.rs`. Header, 32 bytes (`:12-17`):

| Offset | Size | Field | Checked |
|---:|---:|---|---|
| 0 | 8 | magic `NEOINST1` | `:170` |
| 8 | 4 | version = 1 | `:173` |
| 12 | 4 | part count | |
| 16 | 8 | bundle length | `:177` |
| 24 | 8 | reserved, zero | `:180-181` |

Part entry, 96 bytes (`:18-25`): name (32), kind (4), reserved zero (4, checked `:197-198`), offset (8), stored
length (8), expanded length (8), **BLAKE3 of the stored bytes (32)**, checked when a part is used (`:261`).

Two more things rest on BLAKE3 without saying so: the **pin**, the BLAKE3 of the whole bundle as 64 hex
characters compiled into the kernel (`kernel/src/installer.rs:61`, `LOGANSOS_INSTALL_BUNDLE_BLAKE3`), and the
NeoFS seed image inside the bundle, which is section 4's subject.

### 3.2 Version 2: where the tag goes

One tag for the whole part table, in the header's reserved field.

| Offset | Size | Field |
|---:|---:|---|
| 8 | 4 | version = **2** |
| 24 | 4 | suite tag for every part digest. Accepted today: `01 00 02 04` only |
| 28 | 4 | reserved, zero |

Part entries do not change. The digest column stays 32 bytes; an algorithm with a longer output would be a
version 3 with a wider entry.

The pin becomes `<tag as 8 hex characters>:<digest as hex>`, for example `01000204:` followed by the 64
characters. A bare 64-character pin means BLAKE3, as today.

### 3.3 Hand-laid bytes

A five-part bundle of 8,192 bytes; only the header differs between the layouts.

```text
old header (32 bytes)
4e 45 4f 49 4e 53 54 31  01 00 00 00 05 00 00 00   NEOINST1, version 1, 5 parts
00 20 00 00 00 00 00 00  00 00 00 00 00 00 00 00   length 8192, reserved zero

new header (32 bytes)
4e 45 4f 49 4e 53 54 31  02 00 00 00 05 00 00 00   NEOINST1, version 2, 5 parts
00 20 00 00 00 00 00 00  01 00 02 04 00 00 00 00   length 8192, tag BLAKE3, reserved zero
```

The build extends the existing hand-laid bundle (`tools/install-bundle-logic-tests/src/tests.rs:89,115`) with a
version 2 twin whose part digests are the same bytes.

### 3.4 Two algorithms side by side

The bundle does not need a second digest column, because the second algorithm is already there one layer up.
With OT-129 2b.3 the signed manifest names every part by length and **SHA-512**, tagged `0x0401`
(`kernel/src/install_manifest_logic.rs:13,34-36` and `signed-manifest-core/src/release.rs:19` on
`claude/ot129-pq-2b-3a`). So a part is already held under BLAKE3 (the bundle's own table, checked against the
pin) and under SHA-512 (the manifest, checked against two signatures).

- **To change the bundle's algorithm:** build bundles with the new tag; the kernel of that build accepts only
  the new tag. There is nothing in the field to carry over, because a bundle is built with its kernel, pinned by
  it, and used once.
- **When the old one may be dropped:** in the same build that stops writing it.

### 3.5 Migration

- **An untagged (version 1) bundle** is read as BLAKE3 by a kernel built to accept version 1. A kernel is built
  to accept exactly one version, the one its own build produced; it does not need both.
- **Rewriting:** none. Bundles are build outputs.
- **An old kernel with a version 2 bundle** refuses twice over: the pin does not match (its pin is its own
  bundle's), and if that were bypassed the version check returns `BadVersion` (`:173`) before any part is read.
  It cannot misread.
- **A new kernel with a version 1 bundle:** the same two refusals, the other way round.

### 3.6 What stays verifiable

- **The signature.** The manifest signs the bundle's first 512 bytes as the item `install.table`
  (`install_manifest_logic.rs:34-36,87-92` on the branch). Those bytes include the version and the tag, so the tag
  is under both signatures and cannot be altered without the check failing. The manifest is built after the
  bundle, so nothing already signed is invalidated.
- **The pin** covers the whole bundle, header included.

### 3.7 Guard, kill-switch, invariant

- **Write guard:** not touched. The bundle is a boot module in memory; what the installer writes goes through
  the claim as today, and none of the guard's markers change.
- **Kill-switch:** a kernel and xtask feature (working name `install-bundle-v2`). Off: xtask writes version 1 and
  a bare pin, and the kernel's `.text` and `.rodata` equal `main`'s (the comparison method used for 2b.3). On:
  version 2 and a tagged pin.
- **I-12:** not relaxed; a second oracle beside the first.

## 4. NeoFS

### 4.1 Today

`kernel/src/fs/neofs/format.rs`; spec `docs/specs/neofs-format.md`. One function hashes everything
(`format.rs:296-298`). BLAKE3 values on disk:

| Where | Field | Source |
|---|---|---|
| Superblock, bytes 48..80 | hash of the root inode | `format.rs:171,310` |
| Superblock, bytes 104..136 | hash of the free map | `:316,404-405` |
| Superblock, bytes 480..512 | checksum of bytes 0..480 | `:142,318-319` |
| Inode, bytes 104..136 | hash of the file's or directory's content | `:237,335`; `inode.rs:637,2435` |
| Inode, bytes 224..256 | checksum of bytes 0..224 | `:188,340-341` |

The superblock carries `format_version = 1` at byte 8 and `type_version = 1` at byte 12 (`:24-25,145-147`). Bytes
13..16 and 136..480 are reserved and must be zero (`:152,388`); an inode's bytes 10..12 and 160..224 likewise
(`:191,194`).

**The write guard reads the same superblock with its own copy of the rules**
(`kernel/src/drivers/block/write_guard_logic.rs:158-173`): magic, BLAKE3 checksum, format version
(`NEOFS_FORMAT_VERSION = 1`, `:50,164`), block size, type version. It does **not** look at the reserved bytes.

### 4.2 Where the tag would go

One tag for the whole volume, in the superblock. No inode changes.

| Offset | Size | Field |
|---:|---:|---|
| 8 | 2 | `format_version` = **2** |
| 136 | 4 | suite tag for every hash on the volume. Accepted today: `01 00 02 04` only |
| 140 | 340 | reserved, zero |

- Every hash in the table in 4.1 is under that one algorithm. Digest fields stay 32 bytes.
- The reader takes the tag from byte 136, refuses the copy if the tag is not one it accepts, and only then
  checks the checksum with that algorithm. The tag is inside the checksummed range.
- **Why the version must change, and a tag in the reserved bytes alone is not enough:** with the version left at
  1 and a tag at byte 136, an older filesystem would refuse the volume (reserved bytes not zero) while an older
  write guard would still accept its superblock as a valid claim and arm writes to the extent. A volume one half
  of an old kernel refuses and the other half is willing to write is exactly the kind of disagreement the guard
  work has been removing. With `format_version = 2`, both refuse: the filesystem at `format.rs:145`, the guard
  at `write_guard_logic.rs:164`.

### 4.3 Hand-laid bytes

A superblock with 1,000 blocks, next free block 20, generation 1, root inode at block 16, a root inode hash of
`00 01 02 … 1f` (a placeholder that reads easily), inode size 256, next inode generation 2, no free map. Bytes not
shown are zero. Checksums computed as in 2.3.

```text
old (format_version 1)
000: 4e 45 4f 46 53 76 31 00  01 00 0c 00 01 00 00 00   NEOFSv1\0, version 1, 4 KiB blocks, type 1
016: e8 03 00 00 00 00 00 00  14 00 00 00 00 00 00 00   total 1000, next free 20
032: 01 00 00 00 00 00 00 00  10 00 00 00 00 00 00 00   generation 1, root inode block 16
048: 00 01 02 … 1f                                       root inode hash (32 bytes)
080: 00 01 00 00 02 00 00 00                            inode size 256, next generation 2
136: 00 00 00 00                                        reserved
480: 64 59 2a 25 68 6e 65 0d  38 79 0c c1 cc 37 95 3f   checksum = BLAKE3(bytes 0..480)
     d9 39 ea 01 e7 e7 a2 f1  58 3b 8c 6c d8 d2 1f 55

new (format_version 2)
000: 4e 45 4f 46 53 76 31 00  02 00 0c 00 01 00 00 00   version 2
136: 01 00 02 04                                        tag: BLAKE3
480: ef 3c 5f 7e 22 5b 72 ae  8b ab c0 12 51 35 ed da   checksum = BLAKE3(bytes 0..480)
     00 b7 b0 51 86 b9 83 42  1b 4e ef 35 58 29 fb 19
```

All other bytes are the same in both.

### 4.4 Two algorithms side by side

**Not offered, on purpose.** Every inode holds two digests and every directory and file is hashed, so holding a
second algorithm beside the first means a second set of fields in every inode, or two trees. That is the
"filesystem-wide hash migration" the decision declined (line 15). So:

- A volume has one hash algorithm for its whole life.
- Changing the algorithm means writing a new volume and copying the files across (the installer and `neofs-mkfs`
  already build volumes from files). The tag is what lets the two volumes be told apart, and lets a reader refuse
  one it does not support, without guessing.
- These are integrity checksums against damage and against a disk that is not ours. They are not a signature,
  and the research found their width adequate (`RESEARCH…:110`).

### 4.5 Migration

- **An untagged (version 1) volume** is read as BLAKE3, by version 1 rules, for good.
- **It is never upgraded in place, not even on the next write.** A NeoFS commit writes superblock copies one
  after another and a reader takes the valid copy with the highest generation
  (`docs/specs/neofs-format.md`, 3.2). Midway through an upgrade the disk would hold copies of both versions;
  an older kernel would see only the version 1 copies, pick an older generation, and write from a stale tree.
  A volume that stays version 1 has no such window.
- **New volumes** (`neofs-mkfs`, the installer's seed) are version 2 once the rung is on.
- **An old kernel with a version 2 volume:** the filesystem refuses every copy (`InvalidSuperblock`) and the
  guard makes no claim from it, so the old kernel neither mounts nor writes it. It cannot tell "newer format"
  from "damaged", and it does not need to: under the guard design J.c. adopted on 2026-12-13, a disk that is not
  recognisably ours is never written.
- **A new kernel** reads both versions.

### 4.6 What stays verifiable

The sealed superblock: its checksum covers bytes 0..480, which include the version and the tag, so neither can be
changed without the seal failing. The tree below it is checked exactly as now.

### 4.7 The write guard: this rung touches it

Plainly: **the NeoFS rung cannot be built without a guard change.**

- `write_guard_logic.rs:50,164` must accept `format_version` 2 and check the tag.
- The witness design (`docs/THINK-2026-12-13-write-guard-table-wins.md` on `claude/write-guard-table-wins`, the
  claim "a sealed superblock of a known version", rules V and X) and its model
  (`tools/block-guard-logic-tests/src/guard_model.rs`) name the superblock layout and would gain the version and
  the tag.
- `tools/neofs-mkfs`, `tools/neofs-inspect.py` and xtask's marker builders carry their own copies of the layout.

No guard change lands without J.c.'s word. The guard's two other markers, the log-sink header's seal and the
scratch sector's seal (`write_guard_logic.rs:9-14,141`), are also BLAKE3 by silence. They were not in the brief;
if the guard is opened for NeoFS they should be considered in the same change, not separately (Q2).

### 4.8 Kill-switch, invariant

- **Kill-switch:** a kernel feature (working name `neofs-format-v2`) that only affects what `mkfs` and the
  installer create. Off: every volume is version 1, the kernel's `.text` and `.rodata` equal `main`'s, and the
  guard's host tests and model are unchanged. A version 1 volume is handled identically with the feature on or
  off, which the existing scenarios show by passing unchanged.
- **I-12:** not relaxed; a version 2 oracle beside the version 1 one. **I-17** (the write guard,
  `docs/complexity-governance.md:88`) is touched and is re-proved with the guard's own gates, as part of that
  build.

## 5. What is not in this note

Other places that use BLAKE3 without naming it, from the research's inventory
(`docs/RESEARCH-2026-12-04-post-quantum-FINDINGS.md:100-115`): sign-in and settings checksums, boot-module pins,
the guard's log-sink and scratch seals, disk claims, tensor de-duplication, and the IPv6 interface identifier.
None was in the brief. The first three are stored formats in the decision's sense and would follow the same
pattern; the last three are not stored across versions or are not hashes of anything a reader must agree on.
The build-time crypto inventory the decision calls for
(`Plans/DECISION-2026-12-04-ot129-post-quantum.md:22`) is where they
should be listed first.

## 6. Guard interaction, in one place

| Rung | Touches the write guard? |
|---|---|
| R0 registry identifier | No |
| R1 action log | No |
| R2 install bundle | No |
| R3 NeoFS | **Yes**: the guard's version constant, its checks, the witness model, and the tools that mirror the layout |

## 7. Kill-switches and invariants, in one place

| Rung | Off equals | Shown by | Ledger |
|---|---|---|---|
| R0 | No consumer uses the new identifier | Host tests | None |
| R1 | Version 1 records in `actions.log`, same bytes | The unchanged version 1 oracle; the window manager binary equal to `main`'s | I-12 extended, not relaxed |
| R2 | Version 1 bundle, bare pin | The unchanged bundle oracle; kernel `.text` and `.rodata` equal to `main`'s | I-12 extended |
| R3 | Every volume version 1 | The unchanged NeoFS and guard tests; kernel sections equal to `main`'s | I-12 extended; I-17 re-proved with the guard build |

No rung adds an invariant. The ledger has 18 rows and asks for a consolidation before a 19th
(`docs/complexity-governance.md:280`); this design does not press on that.

## 8. The rungs

```text
R0 (registry: 0x0402) ──► R1 (action log v2)
        │
        ├──► R2 (install bundle v2)      waits for OT-129 2b.3 to land
        │
        └──► R3 (NeoFS v2)               waits for J.c. (Q1) and for the write-guard build
```

| Rung | What | Depends on | Gate tier (expected; `gate-plan` decides) | AAG | Cross-family review | Cycles |
|---|---|---|---|---|---|---|
| R0 | Add `0x0402` and, if not yet on `main`, the hash class, with the hand-laid tag in the registry's oracle | Agreement with the OT-129 branch on class `0x04` | Quick (host crate) | None (not kernel-touching) | Light, one reviewer | 1 to 2 |
| R1 | `action-log-core` version 2 (decode both, encode one), the window manager's new file and continuation record, the "older log grew" record, any reader that shows the log | R0 | Quick or full-shared (userland; the action-log scenarios run) | None required; it is userland | One reviewer, contained code, plus the "was anything weakened" item; a second reviewer because it is evidence the owner relies on | 3 to 5 |
| R2 | `install_bundle_logic` version 2, xtask's builder, the pin's text form | R0; OT-129 2b.3 merged (it reads the table's first 512 bytes) | Full-alone (it changes `tools/xtask/` beyond a scenario) | 3 lenses: format and byte oracle, parser memory safety, completeness | One reviewer, contained code | 2 to 4 |
| R3 | NeoFS version 2 in the kernel, the guard, `neofs-mkfs`, `neofs-inspect.py`, xtask's builders; the guard's model | R0; J.c.'s word (Q1); built inside or directly after the write-guard build | Full-alone | 5 lenses, and the guard's security read by another model family | As the write-guard build: J.c. sees the finished PR | 6 to 10 |

**R1 goes first** (after R0). It is the only rung that closes a weakness found by the research, it has no guard
and no kernel in it, and it does not wait on any held build. R2 is small but collides with unmerged 2b.3 code, so
it follows that. R3 is last, or not at all in this form, by Q1.

All of this is design. Builds, QEMU runs and gates are paused; none of these rungs starts until they resume.

## 9. Questions that need J.c.'s word

**Q1. NeoFS: change the format now, or only write down what version 1 means?**
The decision of 2026-12-04 says NeoFS's checksums stay as they are. A tag does not change them, but it needs a
format-version bump, and that touches the write guard.
*Recommendation:* do not change the format now. In `docs/specs/neofs-format.md`, state that `format_version = 1`
means BLAKE3-256 for every hash on the volume (tag `01 00 02 04` implied), and reserve superblock bytes 136..140
for the tag from version 2 on. Build R3 only when the guard is already open for the write-guard build, so the
guard is changed once, under one review. This costs nothing now and loses nothing: a version 1 reader already
knows the algorithm from the version.

**Q2. If the guard is opened for NeoFS, do its own two seals get tags in the same change?**
The log-sink header and the scratch sector are sealed with BLAKE3 by silence.
*Recommendation:* yes, in the same change and the same review, because each of them already has a version field
the guard checks, and opening the guard twice costs two full reviews. Not before.

**Q3. Action log: bump the version once now, or wait and bump it together with authentication?**
Decision 5 wants the log authenticated, with a trusted checkpoint. That needs the key service, which does not
exist yet.
*Recommendation:* bump now. Version 2 as laid out here carries authentication later as a new link scope, so
there is no version 3. Waiting leaves the 128-bit link in place for as long as the key service takes.

**Q4. Action log: a new file, or version 2 records appended to the old file?**
Appending is simpler, but an older system that opens the file cuts the version 2 records off it.
*Recommendation:* a new file, with the old one frozen (section 2.5). It is the only form in which an older system
cannot disturb newer records.

**Q5. The action log's old file: keep it for good?**
The continuation record can only be checked while the old file exists.
*Recommendation:* keep it. It is small, it is the owner's record, and existing rotation rules do not apply to a
file that is no longer written. If space ever matters, removing it is a decision for the owner to make in
Settings, recorded in the new log.

**Q6. May R0 land ahead of the OT-129 branch?**
It would add the hash class to `pq-core` on `main` before the branch that introduced it merges.
*Recommendation:* yes, with the class number and `0x0401` fixed as the branch has them, and one line in the
registry's documentation naming SHA-512's identifier as reserved. This is a PM-level sequencing call unless
J.c. wants to hold everything OT-129 together.

## 10. Checks made for this note

- Every layout above was read from the source at the lines cited, not from memory.
- The byte examples were laid out by hand; the digests come from an implementation independent of the Rust one,
  checked first against two published BLAKE3 values.
- Not done, because builds are paused: nothing was compiled, no test was run, and the examples have not been run
  against the encoders and decoders. That is the first step of each rung.
