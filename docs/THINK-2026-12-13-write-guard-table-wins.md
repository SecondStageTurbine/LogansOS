<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: the block write guard — looking like our format is not permission to write (r4)

**Date:** 2026-12-13. **Seat:** Q. **Status:** design only, **revision 4**. No guard code is changed on this branch.
**r1** (`ab8c9db84`) was failed by relay 900 (`Plans/RETURN-2026-12-13-write-guard-think-jarvis.md`) and **r2**
(`352aca03d`) by relay 923 (`Plans/RETURN-2026-12-13-write-guard-r2-jarvis.md`); section 2 says what was wrong
with each. r2's shape stands (relay 923 passed the filter's containment, the two-step arming, rules S, P and M,
and the residue). r3 changed the witness and narrowed every claim to what the model demonstrates. **r3** (`20f445e3e`) was failed by
relay 947 (`Plans/RETURN-2026-12-13-write-guard-r3-jarvis.md`) on one real hole and two boundaries; r4 closes
them and gives every row of the witness's table an explicit answer to "which bytes here are neither hashed nor
checked zero".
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
| Some tests refused for another reason than the one they named | The host verifier reads all three copy slots before any tree, so stale-tree tests with a missing copy never reached the tree; the copy count had no test of its own | Every test has a control that differs in one rule (section 5), with mutation controls (now 37, with their runner) |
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
> hash, the content hash of every file whose blocks the witness names (all files, in the model), the free map's
> hash, and the free map agreeing with what the tree reaches; and every byte in the witnessed blocks that is not
> under one of those hashes is zero, except pointer slots in use, which are checked block numbers (4.1). (c) Outside the tree's blocks, none of
> the offsets the guard probes holds a partition table or a signature it recognises. It does **not** establish
> that nobody else has data on the disk (section 6).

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
  hash the tree carries, or was read and is zero, or is a pointer slot in use.** The table answers, row by row,
  which bytes are neither hashed nor checked zero.

| Block | Under a hash | Checked to be zero | Neither hashed nor checked zero |
|---|---|---|---|
| Block 0 | Bytes 0 to 511: the primary, under its own seal (the seal covers bytes 0 to 479; bytes 480 to 511 are the seal) | Bytes 512 to 4,095, by rule V itself | **None** |
| A secondary copy slot holding a sealed copy | Bytes 0 to 511, under that copy's own seal. (Whether it agrees with the primary is rule V's question, not the witness's) | Bytes 512 to 4,095 | **None** |
| A secondary copy slot that reads zero throughout | — | All 4,096 bytes | **None** |
| A secondary copy slot holding anything else (an unsealed or damaged copy, or a sealed copy with bytes after it) | — | — | **The block is not in the set.** It is ours by position (no tree block may be there), and that is all: the probes read it as they read any unaccounted block |
| An inode's block | Bytes 0 to 223 under the inode's checksum, bytes 224 to 255 being the checksum; the root's 256 bytes also under the superblock's root hash | Bytes 256 to 4,095. (The inode's own reserved field, bytes 160 to 223, is under the checksum and must also be zero, as the kernel's parser requires) | **None** |
| A file's data block | The bytes within the file's length, under the inode's content hash | The rest of the last block | **None** |
| A directory's data block | All of its entries (64 bytes each; the length is exactly entries × 64), under the directory inode's content hash | The rest of the block | **None** |
| A pointer block | — | The slots not in use | **The slots in use.** Each is a block number: checked to be inside the volume, not a copy slot, named by no one else, and to lead to a block whose content is under a hash. It is not itself hashed: two blocks holding the same data could be swapped without any hash changing. This is the one kind of byte in the set that is neither hashed nor zero, and it is exempt from the probes as a checked pointer, not as content. Consequence stated: on a large volume a valid block number can equal a signature's bytes (ZFS's magic `0c b1 ba 00` is block 12,235,020, valid on volumes over about 46 GiB); in a pointer slot in use at a probed offset that is a pointer, and is read as one |
| A free-map block | All of it, under the superblock's free-map hash | — | **None** |

Then the free map is checked against the tree: no reachable block is marked free, and nothing past the
high-water mark is.

**"What is not hashed is zero" is a new rule about the format.** A volume that breaks it is not damaged; it is
read-only under the guard until rewritten. Decision 7. Whether today's writers already obey it was audited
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
| mkfs's image variants; xtask's image builders | `format.rs:2201-2479`; `tools/xtask/src/main.rs` | Rewrite superblocks over zero tails, or add blocks built the same way; no in-place patching of a tree | **Zero** |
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
  (it hashes everything); the build chooses, and section 5 lists the second form's tests as owed.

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
  under its own hash (an inode, a directory, the free map, a sealed copy); or a pointer slot in use (4.1's one
  named exception). It is never an unchecked byte: a signature past a file's end is not zero, so the walk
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

Twenty-one tests, all passing. Each test of the model's rules asserts `main`'s result on the refused disk as well
as the model's, and checks that every claim the model keeps is one of `main`'s. Each rule has a control that
differs from its refused case in that rule alone; the two rows without one say why. The walk's own tests assert
the walk.

| Rule or case | Refused disk | Control (arms) | Test |
|---|---|---|---|
| **The walk's own byte fixture** | A 64-block volume laid out by hand in the test from the format spec, by neither the walk nor mkfs (superblock, free map, root directory of one entry, one five-byte file); then eleven single bytes displaced in turn, each refused | The walk accepts it and accounts for exactly its six blocks; `tools/neofs-inspect.py --verify`, a third reader with its own pure-Python BLAKE3, accepts the same bytes | `model_the_walk_reads_a_hand_laid_volume` |
| **The walk keeps the kernel parser's field rules** (relay 947, item 8) | Each field, with every hash above it redone so the field's rule is what refuses: superblock generation zero (his layout), a reserved flag byte, an inode size other than 256, a root block of zero or past the end, a high-water mark past the end; an inode's type version, flags, reserved field, generation zero; a directory entry's reserved bytes, bytes after its name's end, a name with no end; the zero-root forgery on an otherwise whole volume. `main` arms each superblock case | The same re-sealing with no edit; **the legacy format with no free map verifies**, with no map block in the set | `model_the_walk_keeps_the_kernel_parsers_field_rules` |
| **Copy slots** (relay 947, items 3 and 4) | His layout: a volume of 16,386 blocks, valid copies at 0 and 1 MiB, an md 1.0 magic in the 64 MiB slot, which is also md's place at the end of that disk | The same volume with its third copy; the same with other bytes in the slot that are no signature; on the 128 MiB volume a damaged or trailed copy is not in the set and the volume still arms | `model_an_unverified_copy_slot_is_not_witnessed` |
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
37 one-line changes in turn (13 to the model's rules, 13 to the walk's hashes, zero rule and structure, 11 to the
field rules), runs the model's tests after each and restores the file. All 37 are caught. History, so the count
is not taken on trust: r3 reported 23, of which 5 survived until each got a test; r4's additions first ran as 39,
of which 2 survived until each got a test (the root hash, whose old test had become a generation-zero case; and
"a copy slot may be a tree block", which needed a file made of a slot's own bytes), and 2 were found to change no
verdict and are listed in the runner as equivalent with the reason (a root block of zero, or past the end, is
refused anyway when it is taken or read).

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
  uses; the independence is the third reader's own BLAKE3 agreeing on the same bytes.
- **Signatures and spans:** a signature that straddles a file's end, or sits in a pointer block's unused slots,
  is covered by the zero rule in principle and by no test of its own; changed contents of a nested or model file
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

## 11. Decisions wanted

Each has a recommendation. 1 and 2 answer relay 900's item 9.

1. **No repair path in the guard** (replaces r1's decision 3). A damaged primary is read-only. Repair is an
   explicit tool the owner runs against a named device, under the installer's kind of claim, after read-only
   validation and the same conflict checks. *Recommended.* Cost: `corrupt-primary` volumes stop self-healing.
2. **Probes always, judged against the witness** (replaces r1's decision 1). No reserved blocks. *Recommended.*
   Cost: arming waits for the read-only mount, and decision 7.
3. **Copies:** at least two, every sealed copy agreeing, a conflict arms nothing. *Recommended*, as a redundancy
   rule, not as ownership evidence.
4. **An invalid GPT header in space we do not account for** is refused; inside an accounted block it is file
   content. *Recommended.*
5. **A first-boot confirmation** before a whole-disk volume this installation has not seen is armed, and the
   boot configuration naming the installed partition by GUID. *Recommended as a follow-up rung*: it is where the
   residue of section 6 is closed, and it is installer and boot work, not guard work. Until then the residue
   stands as stated.
6. **Scratch outside test images.** The scratch marker has no structure to verify. *Recommended:* keep it as
   ruled in 4.4 for now, and ask whether a product image should honour it at all; I did not establish which
   product paths rely on it.

7. **"What is not hashed is zero" as a rule of the format (with pointer slots in use as its one named
   exception), and every file hashed before a volume is written**
   (4.1). *Recommended:* adopt the zero rule (it is what closes relay 923's slack case). The audit in 4.1a found
   every writer already obeys it except one: the superblock copies' blocks are preserved, not zeroed, and are
   zero today only because mkfs and the installer make them so. The rule does not rely on that (4.1a): a
   copy block's remainder is checked, never assumed. Take the lazy form of hashing (a file is hashed when a probe hits it) unless the full
   read at boot is acceptable. The zero rule is a new statement about the format, so it is decided, not assumed.

## 12. Build order, once approved

One PR, `full-alone`, nothing else in it: the validator; rules V, X, S, P, M as a filter over the pinned `old`;
mount's witness with the zero rule; the candidate state and the hand-off; the model's tests moved onto the real function, with
the tests of section 10; the feature-off kernel measured against `main`; the scenarios of section 8 re-run; a
security read from another model family. The type-2 line rides in it, and rung 2b.1a lands after it.
