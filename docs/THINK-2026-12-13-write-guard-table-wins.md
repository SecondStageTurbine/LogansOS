<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: the block write guard — looking like our format is not permission to write (r2)

**Date:** 2026-12-13. **Seat:** Q. **Status:** design only, **revision 2**. No guard code is changed on this branch.
**r1** (`ab8c9db84`) was failed by relay 900 (`Plans/RETURN-2026-12-13-write-guard-think-jarvis.md`); section 2
says what was wrong with it. This revision replaces r1's rules.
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

## 3. Two questions, three kinds of evidence

The guard answers **"may this kernel write here?"**. It used to answer it with **"does this look like our
format?"**. They are different questions.

| Evidence | What it can show | Who produces it |
|---|---|---|
| **Exclusion** | Someone else has a claim here: a partition table, a recognised signature, a marker of ours that contradicts another | The guard itself, from a few sectors. Pure, independent of the filesystem |
| **A live volume** | Our whole metadata tree is here and consistent, now: not two sectors of it | A **read-only mount**, which already does this work. The guard takes its result; it does not redo it |
| **Provenance** | The owner said this disk, or this partition, is ours | The installer, a provisioning tool, a first-boot confirmation. Never the guard |

Rule of r2: **a NeoFS claim needs all of the first two, and nothing on the disk can supply the third.** A disk
that held our volume and was then given to something that overwrote none of what we check is indistinguishable,
from the disk alone, from our volume. That residue is stated in section 6 and handled where the owner is: at
install and at first boot.

Three consequences that shape the rules:

- **No repair in the guard.** A damaged primary means no writes. Repair is a separate, owner-invoked tool.
- **Arming is in two steps.** At registration the guard can only say "candidate" for a NeoFS claim. The volume
  arms when a read-only mount has verified it and hands the guard a witness. Sinks and scratch never have a
  witness and are judged at registration, as now.
- **r2 only removes.** It is built as a filter over what `main`'s guard allows, so the containment holds for every
  input by construction, not by a corpus.

## 4. The rules

`old` is what `main`'s guard gives today (`judge`, or `judge_with_partitions` with `neofs-partition`). Each rule
removes claims from `old`; none adds one. (The one addition is type 2, section 4.7.)

### 4.1 The witness

What a read-only mount hands the guard for a volume it has verified:

- the 512 bytes of the superblock copy it selected;
- which blocks its verified tree accounts for (a predicate over block numbers).

What "verified" means, from `kernel/src/fs/neofs/mount.rs` today: the root inode's hash; the root parsed as a
directory with its contents hash-checked; every root entry's inode read and checked, and its contents hash-checked
unless it is a model file; the free map's hash; and the free map against the set of blocks reachable from the
root by a walk of the whole inode tree. The live set of that walk is the predicate.

- **Cost:** none new at mount; the walk and its live set already exist (`collect_live_blocks`). The guard adds
  about twenty probe reads and one 3,584-byte read per volume.
- **Not verified by mount today:** the contents of model files and of files below the root's own entries. A block
  of those that a foreign owner overwrote is still "live". So when a foreign signature is found in a live *data*
  block, the guard asks the filesystem to hash-check the one file that owns it before treating it as ours (rule
  4.3). That is one file read, only when a probe hits.

### 4.2 Rule V: a whole-disk NeoFS claim

Kept only if all hold:

1. **A valid primary at byte 0.** No other copy stands in for it. (No repair path: D-F, input A.)
2. **Block 0's remainder, `[512, 4096)`, is zero.** NeoFS never writes it. (ext, LVM, HFS, f2fs, swap, a 512-byte
   GPT header's remains.)
3. **Every sealed copy says the same thing.** Each of the other present slots (1 MiB, 64 MiB) is read. A slot that
   is sealed under our magic must name the same block count and versions this kernel knows; if one does not, it
   is a conflict and **nothing arms**, neither the smaller nor the larger. A slot that is not sealed is not
   counted. At least two copies are counted (one, on a device with one slot).
4. **A witness**, whose superblock is byte for byte one of the counted copies, and whose live blocks lie inside
   the volume.
5. **Nothing foreign is left** (rule 4.3).

The extent is the primary's, which rule 3 makes every copy's.

*A grow in flight:* a cut between a grow's copy writes leaves copies of two sizes, so rule 3 refuses. Grow runs
under the installer's claim (`neofs_grow_write`), and that is where it is finished.

### 4.3 Rule X: what is left must look like an empty disk

Take the region (the disk, or the partition). Read its first sector as zero and every block the witness accounts
for as zero. Run the table and signature checks on what remains: `read_table`, with every probe it has, plus the
two md places of rule 4.6. The answer must be "no table, nothing recognised". Otherwise the claim is removed.

- A valid GPT (either copy) → removed. Input B.
- A GPT header that does not validate, in a block the volume has free → removed. In a live block it has been
  blanked: it is file content, checked as in 4.1.
- md 1.2 at 4096, ISO 9660 at 32,769, btrfs at 0x10040, ZFS at 0x20000, md at the end: in a free block →
  removed (T-F, I-F). In a live block → ours.
- The sector-0 mimic (a checksum ending `55 aa`) is not read as an MBR, because sector 0 is blanked only when
  rule 4.2 has found a valid primary there.

This is what r1 lacked: the probes run **always**, and a stored file can no longer lock its own volume, because
the witness says which blocks are ours. It needs no format change and no reserved blocks.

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

What moves in the kernel: the read-write decision for a persistence partition (`fs/mod.rs`, which reads the
arming report) comes after the read-only verification; `GuardedDevice`'s arming gains a candidate state. How
that sits with the installer's claim and the write path's read of the arming is the build's pitfall-bank item
(section 10); I have not read that locking for this note.

## 5. The counterexamples, run

Because "no guard code" must hold and an argument is not a result, the r2 rules are written as an **executable
model in the test crate** (`tools/block-guard-logic-tests/src/r2_model.rs`): a filter over `main`'s
`judge_with_partitions`, with the witness supplied by the host verifier (`neofs-mkfs verify`) run on the volume's
bytes. Volumes are real `neofs-mkfs` images. Every test also asserts that each claim the model keeps is one of
`main`'s. Thirteen tests, all passing:

| Case | Disk | `main` | r2 model | Test |
|---|---|---|---|---|
| A live volume | 128 MiB mkfs image | Arms `[0, 128 MiB)` | The same claim | `r2_a_live_volume_arms_exactly_as_main_does` |
| **T-F** | 256 MiB; copies at 0 and 1 MiB and the old root inode kept; directory, children, free map replaced; md 1.2 magic at 4096 | Lets `[4096, 8192)` be written | Nothing | `r2_tf_md_member_over_old_witnesses` |
| T-F with a retained scratch marker | The same, sealed scratch sector at the end | The whole disk | Nothing | same |
| **N-F** | 128 MiB; copies and root kept, tree replaced | Arms the volume | Nothing | `r2_nf_stale_copies_and_root_without_a_tree` |
| N-F, forged | Two copies naming a zero block as root, with the hash of 256 zero bytes | Arms | Nothing | same |
| **I-F** | Old primary, copy and root inode under an ISO descriptor at 32,769; and under a btrfs magic at 0x10040 | Lets the descriptor's block be written | Nothing | `r2_if_iso_and_btrfs_over_old_witnesses` |
| **D-F** | Damaged primary; sealed secondaries of 32,768 and 49,152 blocks | Nothing | Nothing (cannot add) | `r2_df_a_damaged_primary_never_arms` |
| r1's repair case | Damaged primary over a fully live volume | **Arms** from the secondaries | Nothing | same |
| Copies that disagree | Valid primary, a sealed 64 MiB copy naming a larger volume | Arms the primary's extent | Nothing | `r2_copies_that_disagree_arm_nothing` |
| **P-F** | Oracle GPT, live volume in the typed partition, MBR entry type 07 at LBA 1,050,624 for 8,192 sectors | Writes under the entry | Nothing; without the entry, the whole span | `r2_pf_a_hybrid_mbr_entry_over_the_typed_partition` |
| D, the damaged partition, a stale partition | Typed partition with one superblock; damaged primary; stale copies and root | Arms; nothing; arms | Nothing ×3 | `r2_a_typed_partition_needs_a_live_volume` |
| A, B, C, C′ | The first review's inputs | Arm | Nothing | `r2_the_first_reviews_inputs` |
| Block 0's remainder | Live volume with `53 ef` at 1080; `LABELONE` at 512; one byte at 4095 (the verifier still passes) | Arms | Nothing | `r2_block_zero_remainder_must_be_zero` |
| A signature in a free block, and in a live one | Live volume with md, ISO, btrfs or ZFS magic at its probe offset | Arms | Nothing when the block is free; arms when the witness accounts for it | `r2_a_foreign_signature_counts_only_outside_our_live_blocks` |
| Sink, md at the end | The sink disk; with an md magic at each of three places; the same bytes 4,096 lower; a volume and a sink together; an md magic at the end of a volume's disk | Arms each | Sink alone arms; md → nothing; lower → arms; the volume alone; nothing | `r2_sink_and_md_at_the_end` |
| **The residue** | Live volume, foreign bytes of no known format in a free block | Arms | **Arms** | `r2_residue_unknown_foreign_bytes_in_our_free_blocks_still_arm` |

**Mutation controls on the model.** Nine one-line changes to the model's rules, each run against these tests:
the witness not required; the hybrid MBR not checked; a sink allowed beside a primary; scratch allowed beside our
magic; the md places ignored; what is left not examined; block 0's remainder not checked; live blocks not
blanked; a disagreeing copy skipped instead of refused. Eight failed a test at once. The ninth (the disagreeing
copy) did not: the host verifier rejected that disk before the copies' rule was reached, so the test passed for
the wrong reason. The test now gives the witness by hand, with a control, and that mutant fails it. With the
witness not required, T-F and I-F were still refused by the probes alone: the two layers are independent.

**What the model is not.** It is not the build: the witness in the kernel comes from mount, not from the host
verifier; "the witness accounts for this block" is stood in for by adding the block to the live set; 4 KiB-sector
disks, read errors, truncated slots and both feature states are tests the build owes (section 10).

## 6. What no check on the disk can close

Stated plainly, so it is decided and not discovered:

1. **An intact old volume, and a new owner who wrote only where we check nothing.** Our whole metadata tree
   verifies; the new owner's bytes are in blocks our volume has free and are in no format the probes know; or they
   replaced the contents of one of our files that mount does not hash. From the disk alone this is our volume.
   The model's residue test shows it arming.
2. **A disk someone built to pass.** Whoever can write the disk can write a volume of ours on it. That is not a
   leftover; it is their disk and their choice.
3. **Formats the probes do not list.** The list is finite. Rule X makes an unknown format in free space the same
   case as 1.

Where it is handled:

- **The installer** already writes only under its own claim, on a target the owner chose, and makes the table.
  It is the one place a disk becomes ours.
- **A first-boot confirmation** for a volume this installation has not seen before (decision 5 below).
- **Narrowing what is looked at** (a follow-up, not this change): the boot configuration the installer writes
  names the partition by its GPT unique GUID, and the kernel considers only that one, instead of every disk
  attached. A stale volume on another disk is then never a candidate.

## 7. The proof that this only tightens

- **By construction:** every r2 claim is one of `old`'s claims, unchanged in extent, or it is absent. The build
  keeps `main`'s guard file at a pinned commit (`b35811ed2`, the guard blob relay 900 read) as `old`, for both
  `judge` and `judge_with_partitions`. The older frozen file (`e0a59501`) keeps its own name and role.
- **Checked on the semantics:** `allows(start, end)` over range starts, ends and one-sector boundaries of every
  claim, on every test disk, in both directions: new ⇒ old always; old ⇒ new on every provisioned layout
  (section 8), where the two must be **equal**.
- **One named addition:** a type-2 NeoFS claim with `trust-store`. Nothing else, and never a sink or scratch.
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
- Host tests: the seven `today_` tests flip to their r2 results (the mimic and C keep a positive form with a live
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
| util-linux `libblkid`, `wipefs` | `4eceaacc1c1d`, 2026-12-08 | LGPL-2.1-or-later for libblkid (`README.licensing`); the utilities' own headers were not checked, and nothing of theirs is used | `libblkid/src/superblocks/superblocks.c` (`superblocks_safeprobe`), `probe.c`, `superblocks/{zfs,linux_raid,btrfs,ext,xfs,lvm,iso9660,hfs,f2fs,swap,apfs}.c`, `disk-utils/mkswap.c`, `misc-utils/wipefs.c` | Safeprobe counts every signature found. It **stops at the first RAID or crypto signature and returns it**; otherwise more than one signature with at least one not marked tolerant is "ambivalent" and no answer. A tiny device returns its first result. wipefs lists every signature and erases only what it is told to | It identifies; it does not authorise. r1's "two signatures means nobody's" overstated it: RAID wins, and tolerant formats may coexist. Rule X is stricter: any recognised signature in space we do not account for removes the claim |
| systemd `systemd-repart` | `ca10c5696ac1`, 2026-12-13 | LGPL-2.1-or-later | `man/systemd-repart.xml` (`--empty=`), `man/repart.d.xml` | By default refuses a disk with no table. On an existing table it matches its definitions to existing partitions by type UUID in order, creates the rest in free space, and never shrinks, moves or deletes. Erasing is an explicit mode | r1 said "writes only its own table"; it also extends someone else's. Ownership of a partition comes from its type UUID, as in rule P; it does not look inside |
| FreeBSD GEOM | `fc71b89d21ee`, 2026-12-13 | BSD-2-Clause | `sys/geom/part/g_part_gpt.c` | Takes a GPT only when LBA 0 is an MBR or protective MBR | We take a valid GPT header whatever LBA 0 holds: stricter |
| OpenZFS | `47e36ce1d587`, 2026-12-11 | CDDL-1.0 | `include/sys/vdev_impl.h`, `include/sys/uberblock_impl.h`, `module/zfs/vdev_label.c` | Label: 8 KiB pad, 8 KiB boot block, 112 KiB config, 128 KiB uberblock ring; two labels in front, two at the end. Import picks the **best uberblock**: highest transaction group, then latest timestamp, then reads the config from the same device | Not a quorum, as r1 said. What selects is freshness (the transaction group), which is what our copies cannot give as proof of ownership: the reason r2 leans on a live tree, not on copies agreeing |
| mdadm | `d3c623aea8a6`, 2026-12-10 | GPL-2.0-or-later | `super1.c` | 1.1 at 0, 1.2 at 4 KiB, 1.0 near the end | Offsets only |
| btrfs-progs | `9525e3973cd1`, 2026-12-13 | GPL-2.0 | `common/device-utils.c`, `kernel-shared/ctree.h` | Superblock at 64 KiB, a mirror at 64 MiB. `mkfs.btrfs` zeroes the first 2 MiB, each mirror's place and the last 2 MiB | That is the formatter's habit, not the format: relay 900's I-F lays btrfs without it |
| e2fsprogs | `76b5934a82da`, 2026-11-26 | GPL-2.0 (mke2fs) | `misc/mke2fs.c` | Wipes sectors 2 to 7; sectors 0 and 1 only under a build option that is off by default | Likewise a habit |
| UEFI 2.10 §5, ECMA-119 | — | — | Not fetched by me | Relay 900 cites them for the GPT rules and the ISO system area | Taken from the review, not checked by me |

**A format's layout and its formatter's defaults are different things.** r1's table of "what each format writes
at the start" mixed them. r2 does not depend on either: a foreign signature anywhere the probes look, outside our
accounted blocks, removes the claim; and what the probes cannot see is section 6.

## 10. Standing rules, and what the build owes

- **Kill-switch (I-2):** the previous layer is `main`'s guard, which r2 calls unchanged. The regression is
  section 7: equal on every provisioned layout, contained everywhere. There is no run-time switch that loosens a
  guard; the feature-off kernel is measured against `main`.
- **Concurrency:** arming gains a state (candidate) and a second transition. The build consults
  `docs/concurrency-pitfalls.md` for the lock it shares with the installer's claim and the write path's read of
  the arming, and states the discriminator for each class it touches.
- **Byte oracle:** section 5's disks; the superblock bytes are the hand-laid ones of the format spec. The witness
  interface is not a byte layout.
- **Nothing weakened:** every existing refusal stays (containment). Two tests that assert arming on a lone
  primary change to need a real volume; one scenario may change from writing to asserting a refusal (section 8).
- **Tests the build owes beyond the model:** 512- and 4,096-byte sectors for every case; read errors at each
  read; truncated slots; mixed and unknown type versions in both feature states; a volume after GC with a stored
  ISO chunk on block 8, armed through a real witness; the file hash-check on a probe hit in a live data block;
  the candidate state under the installer's claim; the persistence read-write decision; every scenario of
  section 8.

## 11. Decisions wanted

Each has a recommendation. 1 and 2 answer relay 900's item 9.

1. **No repair path in the guard** (replaces r1's decision 3). A damaged primary is read-only. Repair is an
   explicit tool the owner runs against a named device, under the installer's kind of claim, after read-only
   validation and the same conflict checks. *Recommended.* Cost: `corrupt-primary` volumes stop self-healing.
2. **Probes always, judged against the witness** (replaces r1's decision 1). No format change, no reserved
   blocks. *Recommended.* Cost: the file hash-check on a hit; arming waits for the read-only mount.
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

## 12. Build order, once approved

One PR, `full-alone`, nothing else in it: the validator; rules V, X, S, P, M as a filter over the pinned `old`;
the candidate state and the witness hand-off from mount; the model's tests moved onto the real function, with
the tests of section 10; the feature-off kernel measured against `main`; the scenarios of section 8 re-run; a
security read from another model family. The type-2 line rides in it, and rung 2b.1a lands after it.
