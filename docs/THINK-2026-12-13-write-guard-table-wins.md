<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: the block write guard — looking like our format is not permission to write (r6)

**Date:** 2026-12-13. **Seat:** Q. **Status:** design only, **revision 6**. No guard code is changed on this branch.
**r1** (`ab8c9db84`) was failed by relay 900 (`Plans/RETURN-2026-12-13-write-guard-think-jarvis.md`) and **r2**
(`352aca03d`) by relay 923 (`Plans/RETURN-2026-12-13-write-guard-r2-jarvis.md`); section 2 says what was wrong
with each. r2's shape stands (relay 923 passed the filter's containment, the two-step arming, rules S, P and M,
and the residue). r3 changed the witness and narrowed every claim to what the model demonstrates. **r3** (`20f445e3e`) was failed by
relay 947 (`Plans/RETURN-2026-12-13-write-guard-r3-jarvis.md`) on one real hole and two boundaries; r4 closes
them and gives every row of the witness's table an explicit answer to "which bytes here are neither hashed nor
checked zero". **r4** (`067338f89`) was read by relay 966 (`Plans/RETURN-2026-12-13-write-guard-r4-jarvis.md`):
the copy-slot hole is closed and the mutation count reproduced (37 of 37); three smaller things stayed open, and
r5 is those three: the pointer exception is put as the project lead's choice and not as established ownership,
with a named test; the third reader's results are required by the test, not only that it ran; and the free-map
claim is qualified for the legacy format. Section 11 is rewritten in plain words for the lead.
**r5** (`ae5dd0143`) was read by relay 983 (`Plans/RETURN-2026-12-13-write-guard-r5-jarvis.md`): relay 966's three
items are closed and the mutation count reproduced (39 of 39). **r6 changes section 11 only**, adding that
review's qualifications to decisions 2, 3, 4, 5, 6, 7a, 7b and 7c so the section can be decided from alone.
**Why:** relay 892 (`Plans/RETURN-2026-12-13-write-guard-type2-jarvis.md`) failed the type-2 guard change and found
that the guard on `main` can be armed by less evidence than it should need.
**Rule this is under:** the guard keeps the kernel off a disk that is not ours (I-17). No guard change of any kind
lands without J.c.'s word. This note goes to a cross-family reviewer first.

**Exposure today:** J.c. has confirmed nothing of ours has been written to any disk he owns, and section 6 shows
no provisioned disk has the shapes below. The weakness must be fixed before the first install.

## 1. What is real today

Seven host tests on this branch (`9fdad5966` and the commit that adds input E, `tools/block-guard-logic-tests`, names starting `today_`) assert what
`judge` and `judge_with_partitions` do on `main`, at superblock type version 1. All seven pass. A passing `today_`
test records a weakness; it does not say the guard is right. `SB(n)` is a sealed superblock claiming `n` blocks.

| Input | Disk | What the guard does today | Test |
|---|---|---|---|
| A | 128 MiB; text at byte 0; `SB(1000)` at 1 MiB only | Arms `[0, 4,096,000)`, byte 0 included; `table=none` | `today_a_lone_secondary_…` |
| B | 512 MiB; valid GPT, one foreign partition from LBA 2048; `SB(1000)` at byte 0 | Does not read the table. Allows `[512, 1024)` (the GPT header) and `[1,048,576, 1,049,088)` (the partition). Without the superblock: `table=gpt`, nothing armed | `today_b_…` |
| C | 512 MiB of zeros; `SB(1000)` at 0; sealed log header at 256 MiB | Sink `[256 MiB, 272 MiB)` arms, 252 MiB past the volume's end. With text at 0 instead of the superblock it does not | `today_c_…` |
| C′ | Input B's disk with a sealed scratch sector in the last 512 bytes | Without the superblock the GPT removes the claim. With it the whole device arms | `today_a_primary_superblock_lets_a_scratch_marker_…` |
| D | The partition oracle disk; the LogansOS-typed partition holds only `SB(1000)` at its start | The whole partition `[537,919,488, 4,293,918,720)` arms, including the sector at 542,015,488 just past the volume | `today_d_…` |
| E | 288 MiB of zeros; sealed log header at 256 MiB; an md 1.0 or 0.90 superblock magic at its place near the end | Sink arms: the probes never look at the end of a disk | `today_an_md_member_…` |
| mimic | 8 GiB; one superblock whose checksum ends `55 aa`; nothing else | `read_table` alone calls the disk opaque (a damaged MBR). `judge` arms it, because it never asks | `today_a_superblock_whose_checksum_ends_55aa_…` |

The causes, in `kernel/src/drivers/block/write_guard_logic.rs`:

1. `let table = if neofs_primary { Table::None } else { read_table(disk) }`: one sealed sector at byte 0 switches
   off the partition table, the whole-disk signatures and the blank-start rule together (B, C, C′).
2. With no primary, any one valid copy is believed if no other valid copy disagrees (A).
3. Nothing checks that a superblock describes a volume that is there: no second copy, no root inode.
4. In a typed partition one superblock arms the whole span (D). This one is by design; section 4.5 says what to keep.

## 2. What r1 got wrong

r1 added hurdles to "this looks like our format": two copies, a root-inode hash, a repair path for a damaged
primary. Relay 900's point is that none of that is evidence that a volume of ours is what the disk holds *now*:

| r1 | Why it fails (relay 900) | Counterexample |
|---|---|---|
| Two agreeing copies and a root hash | Stale leftovers satisfy them; an unkeyed hash proves neither ownership nor freshness; the hash of 256 zero bytes passes | N-F, T-F, I-F |
| Probes at 4096 and beyond switched off behind a primary | md 1.2, a raw ISO, btrfs laid without wiping and raw ZFS can all sit over old witnesses | T-F, I-F |
| A repair path: our magic on a damaged primary | Magic and a bad seal do not make it *our* damaged primary; and it arms a disk `main` refuses | D-F |
| "New allows only where old allowed" | False for the repair path and for a typed partition with a damaged primary | D-F, the second additive layout |
| The typed partition's span is ours | A hybrid MBR entry can allocate inside it | P-F |
| The residual-format list | Wrong for ISO and btrfs: a format's layout is not its formatter's default wiping | I-F |
| The survey, from memory | Not a survey; three of its claims were inexact | section 9 |

**And what r2 got wrong** (relay 923):

| r2 | Why it fails | r3 |
|---|---|---|
| The mask hid whole "live" blocks | A file's hash covers only its length. A recognised signature just past the end of a one-byte file sat in a hidden block, under no hash | The witness vouches for a block only if **every byte of it is hashed or read as zero** (4.1). A signature past a file's end makes the volume unverified |
| "What is left must look like an empty disk" read as "holds no one else's data" | The checks establish less than that | The claim is stated as exactly what is checked (4.3, and the box in section 3) |
| Some tests refused for another reason than the one they named | The host verifier reads all three copy slots before any tree, so stale-tree tests with a missing copy never reached the tree; the copy count had no test of its own | Every test has a control that differs in one rule (section 5), with mutation controls (now 39, with their runner) |
| The witness came from `neofs-mkfs verify` | It is not what a mount does: it accepts a reachable block marked free, and wants all three copies | The model has its own walk, from the format spec, that does what mount does and what 4.1 adds |
| The list of what the model does not validate | Incomplete | Section 5, completed with the review's items |
| Three survey details | The ZFS commit's date, libblkid's licence evidence, repart's scope | Section 9 |

**And what r3 got wrong** (relay 947):

| r3 | Why it fails | r4 |
|---|---|---|
| Every secondary copy slot was in the witnessed set, with only bytes 512 to 4,095 checked | An unsealed slot's first sector is under no hash and was still masked. On a volume of 64 MiB + 8,192 bytes the md 1.0 superblock's place is exactly the 64 MiB slot: foreign md metadata there was hidden | A slot is witnessed only as a sealed copy with zeros after it, or as a block that is zero throughout. Otherwise it is ours by position only, and the probes see it (4.1). His layout is a test |
| "A wrong pointer in use fails the content hash" | The hash is of the data the pointer leads to, not of the pointer; two blocks with the same data are interchangeable | 4.1 says what a pointer slot in use is: not hashed, not zero, structurally checked. It is the one such kind of byte, and it is named |
| "Inside the set a match is a stored file's own bytes" | The set also holds metadata: the free map, inodes, pointers | 4.3 says "our own verified bytes": a file's hashed content, or metadata under its own hash or check |
| The walk was looser than mount's parser | It accepted a superblock generation of zero and required a free map | The walk applies the kernel parser's field rules and accepts the legacy format with no map; each rule has a test (section 5) |
| No independently authored fixture for the walk | (Added after he began: the hand-laid volume, checked by a third reader) | Section 5, first row |
| The mutation runner was not in the range | He could not reproduce the count | `tools/block-guard-logic-tests/model-mutations.py`, 37 controls |

**And what r4 left open** (relay 966):

| r4 | Why it is not enough | r5 |
|---|---|---|
| A pointer slot in use was described as "exempt as a checked pointer" | Structural checks are a defensible reason to allow it; they cannot prove the bytes have no other meaning. That is a policy, and it was written as a fact | 4.1 and decision 7b state it as a choice with both costs. His 64 GiB case is a named test with controls (section 5) |
| The test of the third reader required that it ran and printed `a.txt` | The reader exits 0 and still lists the file when a hash does not match, and it can pick a native BLAKE3 | The test forces the reader's own BLAKE3 and reads its report line by line; three corrupted volumes must fail that reading (section 5) |
| "The free map's hash, and the free map agreeing with what the tree reaches" | The walk accepts the legacy format, which has no free map | The box in section 3 says "when the volume has one", and what holds without one |
| Decision 4 said a GPT-looking block inside the set "is file content" | The set also holds metadata | Decision 4 uses 4.3's categories |
| 4.1a: "no in-place patching of a tree" for mkfs's variants | One test variant patches a directory's data in place | The row says so; the padding conclusion is unchanged |

## 3. Two questions, three kinds of evidence

The guard answers **"may this kernel write here?"**. It used to answer it with **"does this look like our
format?"**. They are different questions.

| Evidence | What it can show | Who produces it |
|---|---|---|
| **Exclusion** | Someone else has a claim here: a partition table, a recognised signature, a marker of ours that contradicts another | The guard itself, from a few sectors. Pure, independent of the filesystem |
| **A live volume** | Our whole metadata tree is here and consistent, now: not two sectors of it | A **read-only mount**, which already does this work. The guard takes its result; it does not redo it |
| **Provenance** | The owner said this disk, or this partition, is ours | The installer, a provisioning tool, a first-boot confirmation. Never the guard |

The rule: **a NeoFS claim needs all of the first two, and nothing on the disk can supply the third.** A disk
that held our volume and was then given to something that overwrote none of what we check is indistinguishable,
from the disk alone, from our volume. That residue is stated in section 6 and handled where the owner is: at
install and at first boot.

> **What a NeoFS claim under these rules establishes, and nothing more.** (a) A sealed superblock of a known version is at
> the region's start, with the rest of its block zero, and every other sealed copy names the same volume. (b)
> One of those copies names a tree that verifies from the root: every inode's checksum, every directory's content
> hash, the content hash of every file whose blocks the witness names (all files, in the model); **when the
> volume has a free map**, the map's hash and its agreement with what the tree reaches (a volume in the legacy
> format has no map: for it nothing is established about which blocks are free, only that no block the tree
> reaches is reached twice or is a copy slot); and every byte in the witnessed blocks that is not under one of
> those hashes is zero, **except pointer slots in use. Those are block numbers that pass structural checks; that
> they mean nothing to anyone else is not established, and whether to accept them is decision 7b** (4.1). (c)
> Outside the witnessed set (the tree's blocks, the map's, and the copy slots that verified), none of the offsets
> the guard probes holds a partition table or a signature it recognises. It does **not** establish that nobody
> else has data on the disk (section 6).

Three consequences that shape the rules:

- **No repair in the guard.** A damaged primary means no writes. Repair is a separate, owner-invoked tool.
- **Arming is in two steps.** At registration the guard can only say "candidate" for a NeoFS claim. The volume
  arms when a read-only mount has verified it and hands the guard a witness. Sinks and scratch never have a
  witness and are judged at registration, as now.
- **The new guard only removes.** It is built as a filter over what `main`'s guard allows, so the containment holds for every
  input by construction, not by a corpus.

## 4. The rules

`old` is what `main`'s guard gives today (`judge`, or `judge_with_partitions` with `neofs-partition`). Each rule
removes claims from `old`; none adds one. (The one addition is type 2, section 4.7.)

### 4.1 The witness

What a read-only mount hands the guard for a volume it has verified:

- the 512 bytes of the superblock copy it selected (the newest sealed copy whose tree verifies);
- the set of blocks its tree accounts for, **with this meaning: every byte of every block in the set is under a
  hash the tree carries, or was read and is zero, or is a pointer slot in use (the one kind that is neither; a
  choice, decision 7b).** The table answers, row by row, which bytes are neither hashed nor checked zero.

| Block | Under a hash | Checked to be zero | Neither hashed nor checked zero |
|---|---|---|---|
| Block 0 | Bytes 0 to 511: the primary, under its own seal (the seal covers bytes 0 to 479; bytes 480 to 511 are the seal) | Bytes 512 to 4,095, by rule V itself | **None** |
| A secondary copy slot holding a sealed copy | Bytes 0 to 511, under that copy's own seal. (Whether it agrees with the primary is rule V's question, not the witness's) | Bytes 512 to 4,095 | **None** |
| A secondary copy slot that reads zero throughout | — | All 4,096 bytes | **None** |
| A secondary copy slot holding anything else (an unsealed or damaged copy, or a sealed copy with bytes after it) | — | — | **The block is not in the set.** It is ours by position (no tree block may be there), and that is all: the probes read it as they read any unaccounted block |
| An inode's block | Bytes 0 to 223 under the inode's checksum, bytes 224 to 255 being the checksum; the root's 256 bytes also under the superblock's root hash | Bytes 256 to 4,095. (The inode's own reserved field, bytes 160 to 223, is under the checksum and must also be zero, as the kernel's parser requires) | **None** |
| A file's data block | The bytes within the file's length, under the inode's content hash | The rest of the last block | **None** |
| A directory's data block | All of its entries (64 bytes each; the length is exactly entries × 64), under the directory inode's content hash | The rest of the block | **None** |
| A pointer block | — | The slots not in use | **The slots in use.** Each is a block number: checked to be inside the volume, not a copy slot, named by no one else, and to lead to a block whose content is under a hash. It is not itself hashed: two blocks holding the same data could be swapped without any hash changing. This is the one kind of byte in the set that is neither hashed nor zero. **Whether the probes should be blind to it is a choice, not a finding** (below, and decision 7b) |
| A free-map block | All of it, under the superblock's free-map hash | — | **None** |

Then the free map, when the volume has one, is checked against the tree: no reachable block is marked free, and
nothing past the high-water mark is. The legacy format has no map; the walk accepts it, and then there is no
such check to make.

**The pointer exception is a policy, with a cost either way** (relay 966). The structural checks are a reason to
accept a pointer slot in use. They are not proof that its eight bytes mean nothing to another system.

- **Allow** (what the model does): a pointer block that passes the checks is in the witnessed set, so the probes
  do not see it. On a volume over about 46 GiB a valid block number can spell a signature: block 12,235,020 is
  `0c b1 ba 00`, the ZFS uberblock magic, and a pointer block at byte 0x20000 of the volume is where the guard
  looks for it. The cost: if those bytes were in fact another system's, inside a volume of ours that otherwise
  verifies in full around them, the guard would not notice.
- **Refuse:** leave pointer slots visible to the probes. The cost: a healthy large volume can become read-only
  because one of its own block numbers looks like a signature, with nothing wrong on the disk and nothing the
  owner did. The chance grows with the volume's size and the number of probes.
- **A third way, not in this change:** put pointer blocks under a hash in a later format version; then there is
  nothing to except.

The named test `model_pointer_exception_a_block_number_that_spells_a_signature` lays his 64 GiB case out by hand
and shows both outcomes: armed with the pointer block witnessed, refused with it left visible, in a typed
partition and on a whole disk (where `main` arms it too: a superblock at byte 0 is judged before any foreign
signature is looked for). Its controls give no witness at all: a target outside the volume, a target that is a
copy slot, a target owned twice, and bytes in a slot the file does not use.

**"What is not hashed is zero" is a new rule about the format.** A volume that breaks it is not damaged; it is
read-only under the guard until rewritten. Decision 7a. Whether today's writers already obey it was audited
(next).

#### 4.1a The audit of every writer (read of `main`, 2026-12-13; nothing was run)

Every NeoFS writer in the kernel (`kernel/src/fs/neofs/`), `tools/neofs-mkfs`, the xtask image builders and the
installer's seed step was read for one question: is every byte outside the hashed range written as zero,
including after a shrink then a grow and when a freed block is reused? I checked the inode writer, the cache's
partial write, truncate and the seed expansion myself; the rest is a read-only sweep with file and line for each.

| Writer | Where | How it writes | Verdict |
|---|---|---|---|
| Every inode write (create, write, truncate, replace, mkdir, large write, directory inode) | `inode.rs:2317-2332` `write_inode_to_cache` | A zeroed 4,096-byte buffer, 256 bytes copied in, the whole block written | **Zero**, also when a freed block is reused |
| File data (write, truncate, replace) | `inode.rs:3178-3193` `write_content_blocks_cached` | A zeroed buffer per block, the content copied in; the content is exactly the new length | **Zero** |
| Partial, extending and appending writes | `inode.rs:757-835` `commit_regular_write`, `:2968-2986` | The whole file is rebuilt into new blocks: exactly `file_size` bytes read, holes filled with zeros inside the hashed length | **Zero** |
| Truncate: shrink, and grow after shrink | `inode.rs:837-910` | Copies `min(old, new)` bytes, extends with zeros, writes to **fresh** blocks; the old tail is not carried | **Zero** in both orders |
| Pointer blocks | `inode.rs:1571-1686`, `:3195-3206`; `tree_logic.rs:212` | A zeroed block with only the used slots set | **Zero** |
| Large one-piece files | `inode.rs:600-652` `write_large_run` | The run's tail filled with zeros before the write | **Zero** |
| Directories (create, add, remove, rename, rmdir) | `inode.rs:1725-1769`; `dir_ops.rs:395-426` | Rebuilt from the list of entries into a zeroed block; `file_size` is entries × 64; a removed entry leaves nothing | **Zero** |
| Free map (commit, grow, GC) | `inode.rs:3552-3571`, `:716-755`, `:3342-3358` | Whole blocks from the in-memory map, which starts zero and is extended with zeros; bits at or past the volume's end are never set | Hashed whole |
| **Superblock copies** | `inode.rs:3605-3628` → `cache.rs:341-416` `write_bytes_at` | **512 bytes merged into the block already on the device** (a read, then an overwrite of the span) | **Keeps whatever is there.** Nothing in the kernel ever zeroes bytes 512 to 4,095 of blocks 0, 256 and 16,384 |
| mkfs | `tools/neofs-mkfs/src/format.rs:342-1113`, `:2150-2177` | A new all-zero sparse file; every inode, data, directory and pointer block from a zeroed block | **Zero** |
| mkfs's image variants; xtask's image builders | `format.rs:2201-2479`; `tools/xtask/src/main.rs` | Rewrite superblocks over zero tails, or add blocks built the same way. One test variant (the reserved-type one, `format.rs:2254-2286`) patches a directory's data in place; it keeps the block's zero padding (relay 966) | **Zero** |
| The installer's seed | `installer.rs:682-702`; `install_bundle_logic.rs:297-310` `expand_into` | Fills the buffer with zeros, then copies the stored runs: every byte of the seed's span is written, holes included | **Zero** over the seed; beyond it, blocks join the tree only when allocated, and every allocation writes a whole block |

**One finding against the zero rule: the three superblock copy blocks.** The kernel never makes their
remainders zero; it preserves them. They are zero today only because both things that create a volume (mkfs, and
the installer's seed expansion) write zeros there. A volume created some other way, for example an image copied
onto a used disk with a tool that skips the image's zero runs, would keep the disk's old bytes in those three
remainders, and the kernel would carry them forever. Under r4 block 0's remainder still makes that volume read-only (rule V), and the two secondary slots are
simply not witnessed: the volume arms unless a probe finds something recognised there. 
**Settled one way in the rule** (this is the same hole relay 947 found, seen from the writer's side): the guard
never assumes a copy block's remainder is zero; it checks. A copy block whose remainder is not zero is not
vouched for. For block 0 that means rule V refuses the claim; for a secondary slot it means the slot is not
witnessed and the probes read it. So the rule holds whatever the superblock writer does, and no kernel writer
has to change for it. Making the superblock writer write its whole block, zeros after the 512 bytes, would stop
the kernel carrying stale bytes forward and is good hygiene; it is not something the guard relies on.

**No other case was found.** A freed block that is reused is always rebuilt from a zeroed buffer and written
whole, for every kind of block.

**Limits of the audit.** It is a reading, not a test: the build owes a test per writer (write, then read the
block back and check the bytes past the hashed range), including shrink-then-grow and reuse. It read `main`,
where the kernel-private put of rung 2b.1a does not exist; that writer must be audited when it lands. The block
drivers under the `BlockDevice` trait were not read; a whole-sector write is assumed to write exactly those
sectors. One oddity noted and believed unreachable: a directory written with no entries would record one block
and a length of zero (`inode.rs:1738-1751`), which the inode parser rejects (`format.rs:202-208`).

**What mount does today, and what this adds.** Today (`kernel/src/fs/neofs/mount.rs`): the root's hash, the root
directory's contents, each root entry's inode and (unless it is a model file) its contents, the free map's hash,
and the free map against a walk of the whole inode tree. Added: every file's contents, and the zero rule.

- **Cost of hashing every file:** a read of every used block before the volume is writable: for a volume holding
  a multi-gigabyte model, that much I/O at each boot.
- **The cheaper form, same guarantee:** a file whose contents have not been hashed is simply **not in the
  witnessed set**. Its blocks are then visible to rule X like any unaccounted block. If a probe finds a signature
  in one, the filesystem hashes that one file (and checks its slack) and the block joins the set; if the
  signature is past the file's end, or the hash fails, the claim is removed. The model implements the first form
  (it hashes everything); the choice is decision 7c, and section 5 lists the second form's tests as owed.

### 4.2 Rule V: a whole-disk NeoFS claim

Kept only if all hold:

1. **A valid primary at byte 0.** No other copy stands in for it. (No repair path: D-F, input A.)
2. **Block 0's remainder, `[512, 4096)`, is zero.** NeoFS never writes it. (ext, LVM, HFS, f2fs, swap, a 512-byte
   GPT header's remains.)
3. **Every sealed copy says the same thing.** Each of the other present slots (1 MiB, 64 MiB) is read. A slot that
   is sealed under our magic must name the same block count and versions this kernel knows; if one does not, it
   is a conflict and **nothing arms**, neither the smaller nor the larger. A slot that is not sealed is not
   counted. At least two copies are counted (one, on a device with one slot).
4. **A witness** (4.1), whose superblock is byte for byte one of the counted copies, and whose blocks lie
   inside the volume.
5. **Nothing foreign is left** (rule 4.3).

The extent is the primary's, which rule 3 makes every copy's.

*A grow in flight:* a cut between a grow's copy writes leaves copies of two sizes, so rule 3 refuses. Grow runs
under the installer's claim (`neofs_grow_write`), and that is where it is finished.

### 4.3 Rule X: nothing the probes recognise outside the witnessed blocks

Take the region (the disk, or the partition). Read its first sector as zero and every block in the witness's set
as zero. Run the table and signature checks on what remains: `read_table`, with every probe it has, plus the two
md places of rule 4.6. The answer must be "no table, nothing recognised". Otherwise the claim is removed.

- A valid GPT (either copy) → removed. Input B.
- A GPT header that does not validate, in a block outside the set → removed.
- md 1.2 at 4096, ISO 9660 at 32,769, btrfs at 0x10040, ZFS at 0x20000, md at the end: outside the set →
  removed (T-F, I-F).
- **Inside the set, a match is our own verified bytes**: a file's content within its hashed length; or metadata
  under its own hash (an inode, a directory, the free map, a sealed copy); or, if decision 7b allows it, a
  pointer slot in use (4.1's one named exception, which is checked for structure and is not proof). It is never
  an unchecked byte: a signature past a file's end is not zero, so the walk
  produces no witness; and a copy slot that is not a sealed copy or all zero is not in the set at all.
- The sector-0 mimic (a checksum ending `55 aa`) is not read as an MBR, because sector 0 is blanked only when
  rule V has found a valid primary there.

What this gives: the probes run **always**, and a stored ISO or disk image cannot stop its own volume from being
written, without a format change or reserved blocks. What it does not give is in the box in section 3 and in
section 6.

### 4.4 Rule S: a sink or a scratch marker stands alone

- **Log sink:** `old`'s rule without the exemption for a NeoFS primary. A disk with a sealed superblock at byte 0
  never arms a sink (input C). No provisioned disk has both (section 8).
- **Scratch:** "the whole device is scratch" cannot be true beside a volume. If any copy slot carries our
  magic, sealed or not, the scratch claim is removed (C′, T-F with a retained marker). With table-first, a
  scratch disk also gets every probe, with no witness to excuse a hit.

### 4.5 Rule P: a typed partition

`old`'s five conditions, then:

- **No other allocation overlaps it.** An MBR entry that is not the protective one and overlaps the partition's
  span removes the claim (P-F). `old` checks GPT metadata and the entry's type, not a hybrid MBR.
- **Rules V and X inside the partition,** with offsets from its start and a witness for that partition. `old`
  already needs the partition's own primary, so nothing here can add (the second additive layout stays refused).
- The claim stays the **whole span**: the persistence census needs exactly that (`fs/mod.rs`), and `grow` needs
  the space past the seed.

### 4.6 Rule M: an md member is someone's disk

On a disk with no table, the probes also read the two places an md superblock sits at the end of a device
(`mdadm` `super1.c`, `libblkid` `linux_raid.c`):

| Format | Offset | Magic |
|---|---|---|
| md 1.0 | `(capacity & !0xfff) - 0x2000` | `fc 4e 2b a9` |
| md 0.90 | `(capacity & !0xffff) - 0x10000` | `fc 4e 2b a9` or `a9 2b 4e fc` |

A match, or a read error there, removes every claim. Inside a volume it goes through rule X like any other probe.
xtask's sink disk is 288 MiB with the sink at `[256, 272)` MiB, so neither place is inside its own log.

### 4.7 Type 2

One validator for every rule: magic, seal, format 1, 4 KiB blocks, a non-zero count that fits, and a type version
this kernel mounts (1; or 1 to 2 with `trust-store`), from a pure constant shared with mount. This is the **only
addition** over `old`, it applies to NeoFS claims only, and a type-2 claim passes rules V, X and P like any other.
A kernel that does not know type 2 counts no copy on such a disk. The feature-off kernel is measured against
`main` in the build.

### 4.8 How arming works

1. **Registration:** the guard runs `old` and rules S and M. Sinks and scratch arm or not, finally. A NeoFS claim
   that passes 4.2's rules 1 to 3 (and 4.5's first rule, in a partition) is a **candidate**: not writable.
2. **Read-only mount** of the candidate. It needs no write (a volume the guard does not arm mounts and reads:
   measured on the 2b.1a branch, a type-2 volume under `main`'s guard).
3. **The filesystem asks the guard to arm,** with the witness. The guard re-reads the copies itself, checks rule
   4 and rule X, and arms the extent.
4. A failed mount, or no request, leaves the device unarmed. Nothing is retried in the background.

**The witness is a hand-off in memory, never something read from the disk.** A disk cannot make the filesystem
call the guard by containing bytes. The witness is bound to one device, one region (the disk or one partition),
one mount attempt and the state of the region as it was verified; it is void after any write to the region that
did not go through that arming (the installer's claim), after a media change, and when the device is
re-registered. The model's witness is a plain value built by a function and does not model that boundary.

What moves in the kernel: the read-write decision for a persistence partition (`fs/mod.rs`, which reads the
arming report) comes after the read-only verification; `GuardedDevice`'s arming gains a candidate state. How
that sits with the installer's claim and the write path's read of the arming is the build's pitfall-bank item
(section 10); I have not read that locking for this note.

## 5. The counterexamples, run

Because "no guard code" must hold and an argument is not a result, the rules are an **executable model in the
test crate** (`tools/block-guard-logic-tests/src/guard_model.rs`):

- `model`: a filter over `main`'s `judge_with_partitions` (rules V, X, S, P, M);
- `walk`: the witness. A NeoFS reader written for the model from `docs/specs/neofs-format.md` alone. It takes
  the newest sealed copy whose tree verifies, as mount does; checks the free map against the reachable set, as
  mount does; hashes every file; and applies the zero rule of 4.1. It is checked against the host verifier
  (`neofs-mkfs verify`) on a fresh volume, where both accept and the walk accounts for exactly the blocks mkfs
  wrote; and it has a byte fixture of its own, laid out by hand (first row below), because it is itself a reader
  of a byte layout;
- volumes are real `neofs-mkfs` images; files that are moved or resized are re-sealed as the format says.

Twenty-two tests, all passing. Each test of the model's rules asserts `main`'s result on the refused disk as well
as the model's, and checks that every claim the model keeps is one of `main`'s. Each rule has a control that
differs from its refused case in that rule alone; the two rows without one say why. The walk's own tests assert
the walk.

| Rule or case | Refused disk | Control (arms) | Test |
|---|---|---|---|
| **The walk's own byte fixture** | A 64-block volume laid out by hand in the test from the format spec, by neither the walk nor mkfs (superblock, free map, root directory of one entry, one five-byte file); then eleven single bytes displaced in turn, each refused | The walk accepts it and accounts for exactly its six blocks. `tools/neofs-inspect.py --verify`, a third reader, verifies the same bytes, **and the test requires its results, not that it ran** (relay 966): it is run with `python3 -S` so it hashes with its own pure-Python BLAKE3, and its report must say so, show the sealed copy, `free_map = MATCHES`, `root_inode_hash = MATCHES` and `inode ok; CONTENT OK` for the file, with nothing reporting a mismatch, an error or a skip. The reader exits 0 on a mismatch, so three volumes with one byte changed and every hash left alone (in the file, the free map, the root inode) must each fail that reading, and do | `model_the_walk_reads_a_hand_laid_volume` |
| **The walk keeps the kernel parser's field rules** (relay 947, item 8) | Each field, with every hash above it redone so the field's rule is what refuses: superblock generation zero (his layout), a reserved flag byte, an inode size other than 256, a root block of zero or past the end, a high-water mark past the end; an inode's type version, flags, reserved field, generation zero; a directory entry's reserved bytes, bytes after its name's end, a name with no end; the zero-root forgery on an otherwise whole volume. `main` arms each superblock case | The same re-sealing with no edit; **the legacy format with no free map verifies**, with no map block in the set | `model_the_walk_keeps_the_kernel_parsers_field_rules` |
| **Copy slots** (relay 947, items 3 and 4) | His layout: a volume of 16,386 blocks, valid copies at 0 and 1 MiB, an md 1.0 magic in the 64 MiB slot, which is also md's place at the end of that disk | The same volume with its third copy; the same with other bytes in the slot that are no signature; on the 128 MiB volume a damaged or trailed copy is not in the set and the volume still arms | `model_an_unverified_copy_slot_is_not_witnessed` |
| **The pointer exception** (relay 966; decision 7b) | A 64 GiB volume laid out by hand: a nine-block file whose pointer block is at byte 0x20000 and whose first slot is block 12,235,020 (`0c b1 ba 00`). Refused when the pointer block is left out of the witness (the probe reads the magic). No witness at all for: a target outside the volume, a target that is a copy slot, a target owned twice, bytes in an unused slot (`main` arms each) | The same volume with the pointer block witnessed: armed, in a typed partition and on a whole disk. **This records what the proposal does. Whether it should is the lead's choice** | `model_pointer_exception_a_block_number_that_spells_a_signature` |
| The walk agrees with mkfs | — | A fresh volume: verified, exactly mkfs's blocks | `model_the_walk_reads_a_real_mkfs_volume` |
| The walk's refusals (each a volume that otherwise verifies) | The reachable root marked free with the map's hash updated in all copies (relay 923, item 8); a free bit past the high-water mark; a changed content byte; a non-zero byte in an inode block's padding; a file whose data pointer names a copy slot, and a file made of an unwitnessed slot's own bytes; an inode field changed without re-sealing; a re-sealed root the superblock's hash does not name; a free-map bit changed without the hash | The last case with the hash updated; the newest copy's tree gone and an older copy's whole: the older is taken | `model_the_walk_refuses_what_a_mount_must` |
| A live volume | The same disk with no witness (a candidate only) | The volume: the same claim as `main` | `model_a_live_volume_arms_exactly_as_main_does` |
| The sector-0 mimic | — | A live volume whose primary ends `55 aa` (found by search): read as a table it is opaque; the model arms it | `model_a_live_volume_whose_primary_ends_55aa_arms` |
| V: block 0's remainder | `53 ef` at 1080; `LABELONE` at 512; one byte at 4095. The walk verifies each | The untouched volume | `model_block_zero_remainder_must_be_zero` |
| V: two copies (relay 923, item 1) | A whole verified tree with both secondaries unsealed | The same with only the 64 MiB copy unsealed | `model_one_counted_copy_is_refused_and_two_arm` |
| V: copies agree | A sealed 64 MiB copy naming a larger volume; the walk's witness is the primary's | The same disk without it | `model_copies_that_disagree_arm_nothing` |
| V: the witness is for a counted copy | A witness with another superblock; a witness naming a block past the volume | The walk's own witness | `model_a_witness_for_another_superblock_is_refused` |
| V: a valid primary (D-F, r1's repair case) | Unequal secondaries behind a damaged primary (`main` refuses too); a fully live volume behind a damaged primary, with the walk's witness from a secondary (`main` arms) | The same with the primary intact | `model_a_damaged_primary_never_arms` |
| The witness: **N-F** | All three sealed copies and the root kept, the tree replaced; three copies naming a zero block with the hash of 256 zeros | The untouched volume | `model_nf_stale_copies_and_root_without_a_tree` |
| **T-F, I-F** | The same leftovers under an md 1.2, ISO or btrfs signature; and T-F with a retained scratch marker. Refused with no witness, and refused again when handed the old volume's witness | — (the layers are shown separately) | `model_tf_and_if_foreign_formats_over_old_witnesses` |
| X: a signature outside the set | md, ISO, btrfs or ZFS magic at its probe offset on a volume that verifies | The same bytes forty blocks on | `model_a_signature_in_an_unaccounted_block_is_refused` |
| X: the exemption (relay 923, items 3 and 4) | `hello.txt` moved onto the probed block and ending just before the signature: the walk refuses (the bytes past its end are not zero) | The same file long enough to contain the signature: verified, armed | `model_a_signature_is_excused_only_inside_a_files_hashed_bytes` |
| **P-F** | The oracle GPT, live volume in the typed partition, MBR entry type 07 at LBA 1,050,624 for 8,192 sectors | The same without the entry: the whole span | `model_pf_a_hybrid_mbr_entry_over_the_typed_partition` |
| P: V and X inside a partition | One superblock (D); a whole tree with both secondaries unsealed; a damaged primary; stale leftovers; a byte in the partition's block-0 remainder | The live volume in the partition | `model_a_typed_partition_needs_a_live_volume` |
| S and M | The sink disk with md at each of three places; a sink beside a volume; md at the end of a volume's disk; scratch beside a remnant of our magic | The sink disk; the md bytes 4,096 lower; the volume; scratch alone | `model_sink_scratch_and_md_at_the_end` |
| A, B, C, C′ | B with the walk's witness; C; C′'s whole-device claim; A | The volume on a disk with no table; the volume beside C′'s marker | `model_the_first_reviews_inputs` |
| **The residue** | — | A live volume with unknown foreign bytes in an unaccounted block: **arms** | `model_residue_unknown_foreign_bytes_in_unaccounted_blocks_still_arm` |

The slack test also shows why the zero rule is in the walk and not in the mask: handed a witness that names the
slack block anyway, the model arms. The model is only as good as its witness.

**Mutation controls, with their runner in the tree.** `tools/block-guard-logic-tests/model-mutations.py` applies
39 one-line changes in turn (13 to the model's rules, 13 to the walk's hashes, zero rule and structure, 11 to the
field rules, 2 to the pointer rules: an unused slot may hold bytes, a block may have two owners), runs the
model's tests after each and restores the file. Relay 966 ran r4's 37 unchanged: 37 caught. On r5's 39 the first full run caught 38: "a block may have two owners" survived, because the new test's two-owner control was being refused by the content hash and not by the ownership rule. The control was rebuilt so that every hash is right for a block named twice, and that mutation is then caught (run by hand). The second full run, on the corrected model: all 39 caught. History, so the
count is not taken on trust: r3 reported 23, of which 5 survived until each got a test; r4's additions first ran as 39,
of which 2 survived until each got a test (the root hash, whose old test had become a generation-zero case; and
"a copy slot may be a tree block", which needed a file made of a slot's own bytes), and 2 were found to change no
verdict and are listed in the runner as equivalent with the reason (a root block of zero, or past the end, is
refused anyway when it is taken or read). r5 lists a third: dropping the range check where a block is accounted
for changes nothing, because a block past the end is refused when it is read. As relay 966 says, a caught
mutation shows that mutation is detected, not that every parser path or policy has a test of its own.

**What the model does not validate.** It is a model of the decision, not of the kernel:

- **No type 2.** It calls `main`'s validator, which knows type 1 only; 4.7's addition and both `trust-store`
  states are not modelled. Nor is the choice between `judge` and `judge_with_partitions` by `neofs-partition`.
- **No state.** `model` is one function call. The candidate state, the hand-off, the witness's binding to a
  device, region, mount and snapshot, its invalidation, stale or cross-device witnesses, and every lock and
  interleaving are not modelled.
- **The walk is not the kernel's mount.** Where they are the same by test: the superblock's and inode's field
  rules, directory entries, the free map's hash and its agreement with the reachable set, the newest verifying
  copy, the legacy format. **Where they differ, each on purpose or as a limit:** the walk reads direct and
  single-indirect files only (mount reads double and triple); it refuses kernel-private inodes (kind 4) and does
  not apply the kernel's maximum file size as such (its 520-block limit is lower); it hashes every file and
  applies the zero rule, which mount does not do today; it requires a child's kind to equal its entry's at every
  depth (mount checks that for the root's entries); and it does **not** require the entries mount requires at
  the root (`hello.txt` and a model file, `mount.rs`'s `validate_children`), so a volume without them gets a
  witness here and would not mount. The lazy form of 4.1 is not modelled.
- **The walk's fixture** is laid out in the test and its hashes are computed with the same BLAKE3 crate the walk
  uses; the independence is the third reader's own BLAKE3 agreeing on the same bytes, which the test now
  requires from the reader's report. The report does not itself print a verdict on the root inode's checksum or
  the directory's content hash; relay 966 compared all seven digests by hand with that Python implementation
  and they matched. The large-volume fixture has no third reader.
- **Signatures and spans:** a signature that straddles a file's end is covered by the zero rule in principle and
  by no test of its own (bytes in a pointer block's unused slot now have one); changed contents of a nested or model file
  are covered only by the content-hash test on one root file.
- **Geometry and errors:** 512-byte sectors only; no read errors at any read; no truncated or single-slot
  regions; no volume smaller than its region except the 128 MiB volume on larger disks; exact partition and
  volume ends only where a test names them; backup-only, protective-only and hybrid tables under the blanked
  view only as in B and P-F.
- **Arithmetic:** untrusted sizes, offsets and block numbers are not checked for overflow in the model.
- **A real stored image:** the exemption is tested with one small file placed on a probed block, not with a
  mounted volume that stored a whole ISO and was garbage-collected.

## 6. What no check on the disk can close

Stated plainly, so it is decided and not discovered:

1. **An intact old volume, and a new owner who wrote only where we check nothing.** Our whole metadata tree
   verifies; the new owner's bytes are in blocks our volume has free and are in no format the probes know; or they
   replaced the contents of a file whose hash has not been checked (none, if every file is hashed as in 4.1's
   first form). From the disk alone this is our volume.
   The model's residue test shows it arming.
2. **A disk someone built to pass.** Whoever can write the disk can write a volume of ours on it. That is not a
   leftover; it is their disk and their choice.
3. **Formats the probes do not list.** The list is finite. Rule X makes an unknown format in free space the same
   case as 1.
4. **If decision 7b allows it: another system's bytes that are also a valid pointer of ours.** A pointer block
   that passes every structural check is not looked at by the probes. For that to hide someone else's data, the
   rest of our volume must verify around it.

Where it is handled:

- **The installer** already writes only under its own claim, on a target the owner chose, and makes the table.
  It is the one place a disk becomes ours.
- **A first-boot confirmation** for a volume this installation has not seen before (decision 5 below).
- **Narrowing what is looked at** (a follow-up, not this change; it narrows exposure and proves nothing: a
  copied GUID is not an owner): the boot configuration the installer writes
  names the partition by its GPT unique GUID, and the kernel considers only that one, instead of every disk
  attached. A stale volume on another disk is then never a candidate.

What on-disk checks could still narrow, and at what price (relay 923, item 7): more signatures in the probe
list; requiring unaccounted space to be zero after an explicit, authorised preparation (which would also refuse
the ordinary remains of deleted files and costs a read of the whole volume). An unkeyed marker, more copies or
more hashes cannot supply freshness or the owner's intent. Only state or a confirmation outside the candidate
disk can.

## 7. The proof that this only tightens

- **By construction:** every claim the filter keeps is one of `old`'s claims, unchanged in extent, or it is absent. The build
  keeps `main`'s guard file at a pinned commit (`b35811ed2`, the guard blob relay 900 read) as `old`, for both
  `judge` and `judge_with_partitions`. The older frozen file (`e0a59501`) keeps its own name and role.
- **Checked on the semantics:** `allows(start, end)` over range starts, ends and one-sector boundaries of every
  claim, on every test disk, in both directions: new ⇒ old always; old ⇒ new on every provisioned layout
  (section 8), where the two must be **equal**.
- **One named addition, proposed and not in the model:** a type-2 NeoFS claim with `trust-store`. Nothing else,
  and never a sink or scratch. It needs its own expected results in the build.
- **Not a safety proof:** agreement with `old` says nothing about `old` being right. The independent expected
  results are section 5's.

## 8. Every image and scenario whose behaviour would change

From a sweep of `tools/xtask`, the kernel's writers and the runbooks.

**Armed as now** (the model's live-volume test is the pattern; each is re-run in the build):
- every mkfs whole-disk volume (128 MiB to 3 GiB; mkfs always writes three copies, a root and a free map);
- `highest-generation` and the variants that rewrite copy 2 with a newer superblock of the same size, if the copy
  mount selects verifies;
- the superblock-rotation scenario's sealed copy with a bogus root: mount selects another;
- every scratch disk, every 288 MiB sink disk, sinks beyond our ISO's GPT;
- installed and persistence partitions.

**Changes:**
- **`phase3_neofs_mount_rejects_bad_superblock`** (`corrupt-primary`: byte 480 of copy 0 flipped): the volume
  mounts from a secondary as now and is **read-only**. Whether the scenario writes after mounting is checked in
  the build; if it does, it changes to assert the refusal.
- **When a volume becomes writable:** after its read-only mount, not at registration. Any scenario that writes a
  NeoFS device without mounting it would change; the sweep found none (the installer writes under its claim).
- A grow cut between copy writes: read-only until the installer path finishes it.
- **A volume with a non-zero byte where the zero rule wants zero** (4.1): read-only. None should exist if every
  writer pads with zeros; the build proves that or finds the writer.
- **Boot cost:** with every file hashed before arming, a volume's used blocks are all read first.
- Host tests: the seven `today_` tests flip to their new results (the mimic and C keep a positive form with a live
  volume); `neofs_claims_its_volume` and `r1_p5_neofs_primary_alone_sets_the_extent` need a live volume; the
  differential corpus's lone-superblock disks become named one-way differences; xtask's build-time checks.
- `usb_persist_corrupt`: refused before and after.
- A whole-disk volume on a disk that still carries an old GPT stops arming. Provisioning steps say to remove an
  old table deliberately, as part of choosing the destination; nothing wipes a table because our markers are also
  there.
- Docs: I-17's row and audit entry; the three bare-metal runbooks' guard sections; `docs/specs/neofs-format.md`
  (block 0's remainder is reserved zero); `docs/runbook-gpu-p1-slice4-optiplex.md` still says to zero the sink,
  which has not armed since the sealed header.

## 9. Prior art

Fetched with `git` on 2026-12-13 (shallow clones of each default branch; files read at the commit named). **No
code or data is taken.** GPL, LGPL and CDDL sources are read for principle and layout facts only.

| Project | Commit, commit date | Licence | Files read | What it does | Limit of the comparison |
|---|---|---|---|---|---|
| util-linux `libblkid`, `wipefs` | `4eceaacc1c1d`, 2026-12-08 | LGPL-2.1-or-later for libblkid (`libblkid/COPYING` and its header, per relay 923; `README.licensing` only lists the project's licences). `wipefs.c` is GPL-2.0-or-later (relay 923's reading). Nothing of either is used | `libblkid/src/superblocks/superblocks.c` (`superblocks_safeprobe`), `probe.c`, `superblocks/{zfs,linux_raid,btrfs,ext,xfs,lvm,iso9660,hfs,f2fs,swap,apfs}.c`, `disk-utils/mkswap.c`, `misc-utils/wipefs.c` | Safeprobe counts every signature found. It **stops at the first RAID or crypto signature and returns it**; otherwise more than one signature with at least one not marked tolerant is "ambivalent" and no answer. A tiny device returns its first result. wipefs lists every signature and erases only what it is told to | It identifies; it does not authorise. r1's "two signatures means nobody's" overstated it: RAID wins, and tolerant formats may coexist. Rule X is stricter: any recognised signature in space we do not account for removes the claim |
| systemd `systemd-repart` | `ca10c5696ac1`, 2026-12-13 | LGPL-2.1-or-later | `man/systemd-repart.xml` (`--empty=`), `man/repart.d.xml` | By default refuses a disk with no table. On an existing table it matches its definitions to existing partitions by type UUID in order, creates the rest in free space, and in ordinary operation never shrinks, moves or deletes. Erasing is explicit: `--empty=force`, or a factory reset, which deletes and recreates the partitions its definitions mark | r1 said "writes only its own table"; it also extends someone else's. Ownership of a partition comes from its type UUID, as in rule P; it does not look inside |
| FreeBSD GEOM | `fc71b89d21ee`, 2026-12-13 | BSD-2-Clause | `sys/geom/part/g_part_gpt.c` | Takes a GPT only when LBA 0 is an MBR or protective MBR | We take a valid GPT header whatever LBA 0 holds: stricter |
| OpenZFS | `47e36ce1d587`, 2026-12-12 (UTC; my clone printed it in a -05:00 zone as the 11th) | CDDL-1.0 | `include/sys/vdev_impl.h`, `include/sys/uberblock_impl.h`, `module/zfs/vdev_label.c` | Label: 8 KiB pad, 8 KiB boot block, 112 KiB config, 128 KiB uberblock ring; two labels in front, two at the end. Import picks the **best uberblock**: highest transaction group, then latest timestamp, then an MMP sequence tie-break, then reads the config from the same device | Not a quorum, as r1 said. What selects is freshness (the transaction group), which is what our copies cannot give as proof of ownership: the reason r2 leans on a live tree, not on copies agreeing |
| mdadm | `d3c623aea8a6`, 2026-12-10 | GPL-2.0-or-later | `super1.c` | 1.1 at 0, 1.2 at 4 KiB, 1.0 near the end | Offsets only |
| btrfs-progs | `9525e3973cd1`, 2026-12-13 | GPL-2.0 | `common/device-utils.c`, `kernel-shared/ctree.h` | Superblock at 64 KiB, a mirror at 64 MiB. `mkfs.btrfs` zeroes the first 2 MiB, each mirror's place and the last 2 MiB | That is the formatter's habit, not the format: relay 900's I-F lays btrfs without it |
| e2fsprogs | `76b5934a82da`, 2026-11-26 | GPL-2.0 (mke2fs) | `misc/mke2fs.c` | Wipes sectors 2 to 7; sectors 0 and 1 only under a build option that is off by default | Likewise a habit |
| UEFI 2.10 §5, ECMA-119 | — | — | Not fetched by me | Relay 900 cites them for the GPT rules and the ISO system area | Taken from the review, not checked by me |

**A format's layout and its formatter's defaults are different things.** r1's table of "what each format writes
at the start" mixed them. The rules do not depend on either: a foreign signature anywhere the probes look, outside our
accounted blocks, removes the claim; and what the probes cannot see is section 6.

## 10. Standing rules, and what the build owes

- **Kill-switch (I-2):** the previous layer is `main`'s guard, which the filter calls unchanged. The regression is
  section 7: equal on every provisioned layout, contained everywhere. There is no run-time switch that loosens a
  guard; the feature-off kernel is measured against `main`.
- **Concurrency:** arming gains a state (candidate) and a second transition. The build consults
  `docs/concurrency-pitfalls.md` for the lock it shares with the installer's claim and the write path's read of
  the arming, and states the discriminator for each class it touches.
- **Byte oracle:** section 5's disks; the superblock bytes are the hand-laid ones of the format spec. The witness
  interface is not a byte layout.
- **Nothing weakened:** every existing refusal stays (containment). Two tests that assert arming on a lone
  primary change to need a real volume; one scenario may change from writing to asserting a refusal (section 8).
- **Tests the build owes beyond the model:** everything under "What the model does not validate" in section 5,
  and: 512- and 4,096-byte sectors for every case; read errors at each
  read; truncated slots; mixed and unknown type versions in both feature states; a volume after GC with a stored
  ISO chunk on block 8, armed through a real witness; the lazy form of 4.1 (hashing one file when a probe hits it), if it is chosen;
  the candidate state under the installer's claim; the persistence read-write decision; every scenario of
  section 8.

## 11. Decisions for the project lead

Written to be read without the rest of this note. **The write guard** is the part of the system that decides
which disks LogansOS may write to. Today a disk can talk it into writing with a few bytes that look like our
format. These seven decisions say what it must see instead. Nothing here is adopted until you say so, and no
guard code exists on this branch. Each has the options, what each costs, and my recommendation.

Two limits apply to all of them, so they are said once. **"Looking for someone else's data" means looking at a
fixed list of places for a fixed list of known signatures** (partition tables, other filesystems); it is not a
read of every byte, and data in a format we do not know, or in a place we do not look, is not found. And
**"verified as ours" means the bytes pass our own checksums, or are zero where they must be zero, or fall under
the one exception in 7b.** It never means we have proved nobody else's data is on the disk.

**1. A volume whose main header copy is damaged is not repaired automatically.**
If the main copy of a volume's header is damaged, the system will not write to the volume. Where the rest of
the volume is intact it can still be read; that is not a promise of recovery. Repair becomes a separate tool
that you run on purpose, on a disk you name. That tool does not exist yet and would have to be built.
- *Option A (recommended): read-only until you repair it.* Cost: a volume with a damaged main header no longer
  fixes itself; you run the repair, once there is one.
- *Option B: let the system repair it when the backup copies look right.* Cost: the system writes to a disk on
  the strength of leftover bytes, which is the weakness this change exists to close.

**2. Always look for someone else's data, and excuse only what we have verified as ours.**
Before writing, the system looks at the listed places for the listed signs of another system. It disregards a
sign only where the bytes are verified as ours, in the sense above.
- *Option A (recommended): as described.* Cost: a volume becomes writable only after it has been opened
  read-only and verified, and that can be a substantial read: for a volume holding a multi-gigabyte model, up to
  the whole model (see 7c). How long that takes has not been measured. It also needs decision 7.
- *Option B: reserve areas of the disk that we never use, and look only there.* Cost: a change to our disk
  format, and a stored disk image could still collide with the rest.

**3. Two header copies of the same volume.**
A volume keeps up to three copies of its header. At least two intact copies are required, and every intact copy
must describe a volume of the same size in a version this system supports. They need not be identical: one may
be older than another, and the system uses the newest whose contents check out. If two intact copies give
different sizes, nothing is written. A very small disk has room for only one copy, and there one is enough.
(This protects against damage. It is not proof the disk is ours.)
- *Option A (recommended): two of the same size.* Cost: a volume that has lost two of its three copies is
  read-only until repaired. And a power cut while a volume is being enlarged can leave copies of two sizes with
  nothing damaged; it stays read-only until the installer finishes the enlargement.
- *Option B: one intact copy is enough.* Cost: less protection against a damaged or stale header. (The rest of
  the proposal would still require the volume's contents to verify, so this is not today's weakness, where one
  stray sector passes for a volume.)
- *Option C: every copy the disk has room for.* Cost: one damaged copy stops all writing. On a disk with room for
  fewer than three, it would mean all that fit. The main copy would still have to be intact, as in decision 1.

**4. A damaged partition table still counts as someone's.**
If recognisable remains of a partition table, even a broken one, are found at the places we check, in space our
volume does not account for, we do not write. The same bytes inside something of ours that we have verified (a
stored file, for instance) are just our data.
- *Option A (recommended): refuse.* Cost: a disk that had a partition table before our volume was put on it
  needs the old table removed on purpose when the disk is prepared.
- *Option B: ignore a table that does not validate.* Cost: we could write over a disk whose table was only
  damaged.

**5. Ask once before using a volume this computer has never seen.**
No check of a disk by itself can tell a current LogansOS volume from an old one that someone has since reused,
if the new owner wrote only where we do not look. The answer is to ask the owner the first time ("use this
disk?"), and to have an installed system look only at the partition its installer made.
- *Option A (recommended): build it as the next step after this change.* Cost: until then the gap stays. You
  have told us that nothing of ours is on any disk you own; on that statement, which this work has not checked
  for itself, nothing is exposed today. The step has costs of its own when built: a question put to the user,
  and a record of "seen before" that must be kept somewhere other than the disk being asked about. Looking only
  at the installer's partition narrows the exposure; it is not the owner's approval, because a partition's
  identifier can be copied.
- *Option B: build it into this change.* Cost: the same, plus a larger change, and the fix above waits for it.
- *Option C: never.* Cost: the gap is permanent.

**6. The "scratch disk" label in shipped images.**
Test images mark a disk as scratch with a one-sector label. There is nothing behind the label to verify. The
proposal honours it only when nothing at the places we check looks like a volume, ours or anyone's.
- *Option A (recommended): keep it under that rule for now, and decide separately whether a shipped image should
  honour it at all.* Cost: **a labelled disk may still be written anywhere on it.** If it also holds data in a
  format we do not know, or in a place we do not look, that data is not protected. And the shipping question
  stays open.
- *Option B: remove it from shipped images now.* Cost: I have not established which shipped paths rely on it, so
  something could break.

**7. What "verified as ours" means. Three linked choices.**

*7a. Unused room must be zero.* Where a block of ours has room left after its real contents, that room must be
zero. What happens when it is not depends on where:
- in a file's, a folder's or the bookkeeping's blocks, and in the block holding the main header copy, the
  volume is read-only until it is rewritten;
- beside one of the two backup header copies, only that copy stops counting. The volume can still be written if
  enough copies remain and nothing recognisable is found in that leftover room.

- *Adopt (recommended).* Cost: a new rule about our format. I read every writer on the main branch and each
  already follows it, except the leftover room beside the header copies, which the guard checks for itself
  instead of trusting. That is a reading of the code, not a test: tests that write and read back are still owed,
  the disk drivers underneath were not read, and one writer that exists only on an unmerged branch was not
  covered. Without the rule, a hole found in review stays open: someone else's data hidden just past the end of
  a small file.
- *Do not adopt.* Cost: that hole.

*7b. Block numbers in a large file's index.* A large file keeps a list of the block numbers that hold its data.
No checksum covers that list. We check each number instead: it must point inside the volume, not at a place
reserved for a header copy, at a block used only once, whose data matches the file's checksum; and the unused
entries of the list must be zero. On a large disk (over about 46 GiB) such a number can happen to read like
another system's signature; the worked example is block 12,235,020, which reads like the start of a ZFS label.
That it can happen is shown; how often it would is not measured.
- *Option A (recommended for this change): accept a number that passes those checks.* Cost: if bytes that pass
  as our list were in fact another system's, in the middle of a volume of ours that verifies in full around
  them, we would not notice. That is a narrow case, and it is not proof.
- *Option B: do not accept; let the look-for-others check see these bytes.* Cost: a healthy large volume can
  become read-only because one of its own block numbers looks like a signature. Nothing is wrong with the disk
  and nothing the owner did caused it.
- *Option C (my recommendation for later, not this change): put the list under a checksum in a future version of
  the format.* Then nothing needs excusing. Cost: a format change and a way to bring old volumes forward. It
  would still not prove the disk is ours or current.
- A test shows A and B side by side on a 64 GiB volume.

*7c. Check every file before the first write, or only when it matters.*
- *Option A (recommended): check a file's contents only when the look-for-others check finds something inside
  it.* Cost: when that happens the whole file is still read, however large. A damaged file that no check
  touches is not noticed before writing starts. And this form is not in the tested model: it still has to be
  designed and tested.
- *Option B: read and check every file at every start before any write.* Cost: every start reads the whole used
  volume, including a multi-gigabyte model. This is the form the tested model implements.

## 12. Build order, once approved

One PR, `full-alone`, nothing else in it: the validator; rules V, X, S, P, M as a filter over the pinned `old`;
mount's witness with the zero rule; the candidate state and the hand-off; the model's tests moved onto the real function, with
the tests of section 10; the feature-off kernel measured against `main`; the scenarios of section 8 re-run; a
security read from another model family. The type-2 line rides in it, and rung 2b.1a lands after it.
