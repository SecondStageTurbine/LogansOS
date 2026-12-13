<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: the block write guard — the table wins, and one superblock is not a volume

**Date:** 2026-12-13. **Seat:** Q. **Status:** design only. No guard code is changed on this branch.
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
4. In a typed partition one superblock arms the whole span (D). This one is by design; section 3.4 says what to keep.

## 2. What the guard can and cannot know

The guard reads a few sectors and decides. It does not mount. Evidence it can use:

- **Negative:** someone else's partition table or filesystem signature. Listed formats only.
- **Positive:** our sealed markers, and whether they hang together as a volume.

Two facts about NeoFS bound what is safe to check (verified in `kernel/src/fs/neofs/inode.rs` and
`tools/neofs-mkfs`):

- **Only block 0 is ours for ever.** The superblock is bytes `[0, 512)`; `[512, 4096)` is never written by mkfs or
  the kernel and reads zero. The copies at 1 MiB and 64 MiB are marked live. Every other block, including blocks 1
  to 16,383 that mkfs leaves empty, can hold file data after the first GC (`build_swept_free_map` frees every
  unreachable block from 1).
- So **a signature probe at 4096 or beyond can be matched by a stored file** (an ISO's ninth block starts
  `\x01CD001`; if it lands on physical block 8 it is the ISO 9660 probe). A rule that disarms on those would let
  file content lock a volume read-only.

And one limit no rule here removes: a foreign format we do not recognise, freshly made over an old and otherwise
intact NeoFS volume, which leaves block 0, a second copy and the root inode untouched, still looks like our volume.
Section 3.2 says which formats that could be.

## 3. The rules

### 3.1 Rule T: the table is always read

`read_table` runs for every disk. What changes is only how LBA 0 is read:

- **LBA 0 is a sealed superblock** (magic, checksum, known versions): it is not parsed as an MBR. Its bytes
  446 to 510 are 34 zero bytes and then checksum, so an MBR reading of it is noise; a 256-bit seal under our magic
  is stronger evidence of what the sector is than a 2-byte signature. This is the mimic case, kept writable.
- **Everything else is as today,** including on that disk:
  - a GPT header at LBA 1 or the last LBA that validates is `Allocated`: its metadata and every partition remove
    any claim they overlap. A whole-disk NeoFS claim starts at 0, and a GPT always allocates `[0, first usable)`,
    so **a valid GPT always removes a whole-disk NeoFS claim**. Input B is refused.
  - a GPT header that is present and does not validate is `opaque-gpt-invalid`: nothing arms.
- **A protective MBR** at LBA 0 is by definition not a superblock, so that disk takes today's path unchanged:
  valid GPT → allocated; none → opaque.
- **Block 0's remainder must be zero.** With a superblock at LBA 0, bytes `[512, 4096)` must read zero, else the
  NeoFS claim is dropped (`table=neofs-block0-in-use`). This is an allow-list, like the blank-start rule, over the
  one area NeoFS never writes. It covers the probes that live there (LVM at 512, HFS+/HFSX/f2fs at 1024, ext at
  1080, swap at 4086) without naming them, and a 512-byte-sector GPT header's remains.
- **Probes at 4096 and beyond** (md 1.2, ISO 9660, btrfs, ZFS) are not applied when LBA 0 is our superblock, for
  the reason in section 2. That is today's behaviour, now stated. See the open question in section 8.

**Cost for real disks:** a disk that had a GPT and then had a NeoFS image copied over its start still has a valid
backup GPT in its last sectors. Today the superblock hides it. Under rule T that disk does not arm until the old
table is wiped. That is the right answer on both sides: another OS reading that disk sees the old partitions and
may "repair" the primary GPT over our superblock. Provisioning must wipe both GPT copies first (section 6).

### 3.2 Rule N: a NeoFS claim is a volume, not a sector

A whole-disk NeoFS claim needs all of:

- **N1. Byte 0 is ours.** Either a valid primary, or a sector that starts with the NeoFS magic and fails its
  checks (our own damaged primary). A copied image file can never put anything at byte 0 of a disk. Input A (text
  at 0) is refused.
- **N2. Two copies.** At least two of the copy slots present on the device (0, 1 MiB, 64 MiB) hold valid, sealed
  superblocks with the same format and type version. On a device with only one slot (under 1 MiB + 512 bytes; none
  is provisioned) that one must be the primary.
- **N3. A live root.** At least one of those copies names a root inode block inside the volume whose 256 bytes
  hash to its `root_inode_hash`.
- **N4. Extent.** `[0, the smallest volume any counted copy names)`. A stale or mid-grow copy can only narrow it
  (R1-6 kept).
- Then rule T is applied to the claim.

Why these and not others:

| Option | Buys | Costs | Verdict |
|---|---|---|---|
| Primary alone (today) | — | One sector arms megabytes | Replace |
| All present copies valid | Most evidence | One bad sector at 1 MiB makes the volume read-only for ever, since we could not rewrite it | No |
| Two of the present copies (N2) | A second, distant witness | One extra condition; every provisioned volume has three copies | **Yes** |
| Root inode hash (N3) | The superblock points at something real | One 4 KiB read and one hash per counted copy, at arming only | **Yes** |
| Free-map hash too | A larger live structure | One block read per 128 MiB of volume: 32 MiB of reads on a 1 TiB disk at every boot | No; mount already does it |
| Arm only after a successful mount | The full check | The guard would depend on the code it guards, and mount accepts a lone secondary | No |

The damaged-primary path in N1 exists so that a volume whose first sector rots can still be repaired by its own
next commit (mount takes the newest valid copy; the commit rewrites all three). Without it such a volume is
read-only until another OS fixes it.

What still passes N wrongly: a foreign format we do not recognise that leaves sector 0, `[512, 4096)`, one of the
1 MiB / 64 MiB sectors and the root inode all untouched. Read from each format's own source (section 7):

| Format made over an old NeoFS disk | What it writes at the start | Result under T and N |
|---|---|---|
| Anything with a boot sector, XFS, APFS, LUKS, md 1.1, a raw ISO | Sector 0 | Refused: byte 0 is no longer ours |
| btrfs | `mkfs.btrfs` zeroes the first 2 MiB, 2 MiB at each superblock mirror, and the last 2 MiB | Refused |
| swap | `mkswap` zeroes the first 1,024 bytes, then writes its signature at the end of the first page | Refused |
| ext2/3/4 | `mke2fs` leaves sectors 0 and 1 alone by default and writes its superblock at 1,024 | Refused by the block-0 rule |
| LVM, HFS/HFS+, f2fs | Label or superblock inside `[512, 4096)` | Refused by the block-0 rule |
| **md 1.2** | Superblock at 4,096; nothing in sector 0 or `[512, 4096)`; data starts 4 KiB to 64 MiB in | **Still armed** until the array's contents overwrite a copy or the root |
| **md 0.90 and 1.0** | Nothing at the start: the superblock is at the end of the device | **Still armed**, likewise |
| **ZFS on a raw device** | Labels at 0 and 256 KiB, but the first 8 KiB of a label is padding ZFS never writes; 512 KiB to 4 MiB is a reserved gap | **Still armed** if the root inode lies outside the labels |

So the residue is md (0.90, 1.0, 1.2) and raw-device ZFS made over a disk that held NeoFS and was not wiped.
Section 8, question 1.

### 3.3 Rule S: a sink or scratch marker stands on its own

- **Log sink.** It arms only on a disk with no table whose first 1 MiB is zero, or beyond a valid table's
  allocations: today's rule, with the exemption for a NeoFS primary **removed**. No provisioned disk has a
  superblock at 0 and a sink at 256 MiB (section 6), and NeoFS reserves nothing at 256 MiB, so a sink inside a
  whole-disk volume would be overwritten by file data anyway. Input C is refused.
- **Scratch.** No new rule: it was only ever wrong because the superblock hid the table. Under rule T, C′ is
  refused by the GPT.

### 3.3a Rule M: an md member is someone's disk

Added to scope by the PM (2026-12-13): the same guard, the same class of hole, fixed in the same change.

On a disk with no table, the whole-disk probes also read the two places an md superblock sits at the end of a
device (offsets from `mdadm`'s `super1.c` and `libblkid`'s `linux_raid.c`, section 7):

| Format | Offset of the superblock | Magic at its first 4 bytes |
|---|---|---|
| md 1.0 | `(capacity & !0xfff) - 0x2000` | `fc 4e 2b a9` |
| md 0.90 | `(capacity & !0xffff) - 0x10000` | `fc 4e 2b a9` or `a9 2b 4e fc` (it is written in the host's byte order) |

A match is `opaque-filesystem`: nothing arms. The magic alone is enough; `libblkid` also checks version fields,
and we are stricter. A read error there is `opaque-unreadable`, as for the other probes.

- It applies where the other probes at 4096 and beyond apply: not when LBA 0 is our superblock (section 2: the end
  of a whole-disk volume is file data). That case stays in question 1.
- It does not apply inside a claimed sink's own region. xtask's sink disk is 288 MiB with the sink at
  `[256, 272)` MiB, so both offsets (301,981,696 and 301,924,352) are outside it. A probe offset that fell inside
  a sink's region would be reading our own log bytes; such a disk (272 MiB to 272 MiB + 64 KiB) is refused rather
  than special-cased, and none is provisioned.

### 3.4 Rule P: inside a typed partition

Keep the five conditions, and replace condition 4 ("the first block is a valid superblock") with rule N applied
inside the partition: N2 and N3 with offsets from the partition's start, and `[512, 4096)` of the partition zero.
N1 is the GPT entry itself. The claim stays the **whole partition**: the entry's type is the statement that the
span is ours, nothing foreign is allocated inside it, the installer's `grow` needs the space past the seed, and
the persistence census requires exactly one claim equal to the span (`fs/mod.rs`). Input D's disk (one superblock,
no second copy, no root) is refused; a real installed partition is armed as before.

### 3.5 How a type-2 volume is recognised

One validator, used by every rule above. A superblock counts when its magic and checksum hold, format version is
1, block size is 4 KiB, the block count is non-zero and fits, and **its type version is one this kernel mounts**:
1, or 1 to 2 with `trust-store`, taken from the same constant mount uses (`MAX_SUPERBLOCK_TYPE_VERSION`), so the
guard and mount cannot disagree. N2's copies must carry the same type version. A kernel that does not know type 2
finds no counted copy on such a disk: it is not armed, which is what its boot message already promises ("not
mounted and nothing on it is changed"). The feature-off function must compile to what it does today; the
measurement that caught the first attempt is repeated on the build.

## 4. The hand-laid disks, both directions

All built from the existing helpers (`Image`, `neofs_superblock`, `put_gpt`, `provisioning_log_header`,
`scratch_sector`) plus one new one: `live_volume(img, base, blocks)` lays three sealed copies and a root inode at
a stated block whose hash the copies carry. The superblock bytes are the hand-laid ones of
`docs/specs/neofs-format.md` 3.1a.

| Rule | Must stay unarmed | Must arm |
|---|---|---|
| T, GPT | B: 512 MiB, valid GPT + foreign partition, live volume written over the start | Same bytes with both GPT headers zeroed: `[0, volume)` |
| T, backup only | Live volume; a valid backup GPT at the last LBA with one foreign entry | Same with the backup header's CRC broken **and** its signature zeroed |
| T, invalid GPT | Live volume; `EFI PART` at LBA 1 with a bad CRC → `opaque-gpt-invalid` | — |
| T, mimic | — | Live volume whose primary ends `55 aa`, and one whose byte 482 is also `ee` |
| T, protective MBR | Real protective MBR, no GPT, copies at 1 MiB and 64 MiB → opaque | — |
| T, block 0 | Live volume with `53 ef` at 1080; with `LABELONE` at 512; with one non-zero byte at 4095 | Live volume with `\x01CD001` at 32,768 and md magic at 4096 (file data) |
| N1 | A: text at 0, copies at 1 MiB and 64 MiB, live root | Primary with byte 480 flipped (magic intact), two good copies, live root |
| N2 | Primary and root only; primary + a copy of another type version | Primary + 64 MiB copy, 1 MiB sector zero |
| N3 | Three copies, root block zeroed; root block number ≥ total blocks | Newest copy's root bogus (the rotation scenario's shape), another copy's root live |
| N4 | A write at `[small, large)` when copies name 1,000 and 2,000 blocks | A write below 1,000 blocks on that disk |
| S, sink | C: live volume at 0 + sealed header at 256 MiB → NeoFS claim only | 288 MiB zeros + header (today's sink disk); header beyond our ISO's GPT |
| M | E: the 288 MiB sink disk with `fc 4e 2b a9` at 301,981,696; with it at 301,924,352; with `a9 2b 4e fc` at 301,924,352 | The sink disk without them; the same four bytes 4,096 lower (301,977,600), which is no superblock's place |
| S, scratch | C′ | 16 MiB seed disk with the scratch sector (today's default disk) |
| P | D; three copies in the partition with the root zeroed; `[512, 4096)` of the partition non-zero | The oracle partition holding a live volume: the whole span |
| Type 2, feature off | Live type-2 volume | Live type-1 volume |
| Type 2, feature on | Copies of mixed type 1 and 2; type 3 | Live type-2 volume |

## 5. The proof that this only tightens

The guard's kill-switch is the differential oracle: `main`'s `judge` frozen in the test crate. The build keeps
today's function there and proves, over the corpus and the mutation sweep (about 2,000 mutants), that **every
range the new guard allows, the old guard allowed**. Two named exceptions, each its own test: a type-2 volume
with `trust-store`, and nothing else. The seven `today_` tests are flipped on purpose in the same change, each to
"refused".

## 6. Every image and scenario whose behaviour would change

From a sweep of `tools/xtask`, the kernel's writers and the runbooks.

**No change (still armed exactly as now):**
- Every mkfs whole-disk volume (128 MiB to 3 GiB): mkfs refuses images under 64 MiB + 36 KiB and always writes
  three copies and a root. That includes the `corrupt-primary` variant (flips byte 480: N1's damaged-primary
  path), `highest-generation`, and the variants that rewrite copy 2.
- The superblock-rotation scenario's sealed copy with a bogus root: another copy's root is live (N3).
- `neofs_grow_write` (65 MiB volume on a 96 MiB disk): three copies; N4 takes the smaller size during a grow.
- Every scratch disk, every 288 MiB sink disk, sinks beyond our ISO's GPT.
- Installed and persistence partitions (seed 128 MiB, persistence area ≥ 65 MiB): three copies inside the span.
- Everything already refused stays refused (rule: section 5).

**Changes:**
- Host tests: the seven `today_` tests; `neofs_claims_its_volume` and `r1_p5_neofs_primary_alone_sets_the_extent`
  (lone-primary disks, need a live volume); the differential corpus's "whole-disk neofs" entry and the Windows
  disks with sealed copies (become named, one-way divergences); xtask's build-time checks that include the logic
  file.
- `usb_persist_corrupt` (byte 100 of all three copies damaged): refused today and after; the refusal line's
  wording may differ.
- Any hand-made disk with one superblock and nothing else. None is provisioned by xtask or a runbook.
- **Real disks:** a whole-disk NeoFS volume on a disk that still carries an old GPT (primary at LBA 1 if the image
  was copied sparse, or the backup at the end) stops arming until the table is wiped. The runbooks'
  provisioning steps gain a wipe of both GPT copies before the image is written.
- `docs/complexity-governance.md` I-17's row and audit entry, the three bare-metal runbooks' guard sections, and
  `docs/specs/neofs-format.md` (block 0's remainder is reserved zero; that is already true, now a rule).
- Found on the way, not part of this: `docs/runbook-gpu-p1-slice4-optiplex.md` still tells the operator to zero the
  sink, which has not armed since the sealed header.

**Arming cost:** today about 3 superblock reads, the log header, the scratch sector and the table. New: the table
always; one 3,584-byte read; up to three 4 KiB root reads and hashes. Per typed partition the same again. All at
device registration, none on the write path.

## 7. Standing rules

- **Prior art.** Fetched with `git` on 2026-12-13 (shallow clone of each repository's default branch; the files
  below read at that commit). **No code or data is taken from any of them**; the GPL, LGPL and CDDL sources are
  read for the principle and for layout facts only. Nothing fits to vendor: the rule is ours because the markers
  are.

  | Project (repository) | Commit, date | Licence | Read | What it tells us |
  |---|---|---|---|---|
  | util-linux `libblkid` (`util-linux/util-linux`) | `4eceaacc1c1d`, 2026-12-08 | LGPL-2.1-or-later (`README.licensing`) | `libblkid/src/probe.c`, `superblocks/{zfs,linux_raid,btrfs,ext,xfs,lvm,iso9660,hfs,f2fs,swap,apfs}.c`, `disk-utils/mkswap.c` | `blkid_do_safeprobe` returns "ambivalent" and no answer when more than one signature that does not tolerate company is found: two claimants means nobody's. That is rule T. Its magic offsets match the guard's probes; it also probes md at the end of the device and swap at larger page sizes, which the guard does not |
  | systemd `systemd-repart` (`systemd/systemd`) | `ca10c5696ac1`, 2026-12-13 | LGPL-2.1-or-later | `man/systemd-repart.xml` (`--empty=`) | By default it refuses a disk with no partition table, writes a blank disk only when told to, and decides what is its own from the table's type GUIDs, never from contents. That is rule P's reliance on the entry's type |
  | FreeBSD GEOM (`freebsd/freebsd-src`) | `fc71b89d21ee`, 2026-12-13 | BSD-2-Clause | `sys/geom/part/g_part_gpt.c` (probe) | It accepts a GPT only when LBA 0 is an MBR or protective MBR. We are stricter on purpose: a valid GPT header wins whatever is at LBA 0 |
  | OpenZFS (`openzfs/zfs`) | `47e36ce1d587`, 2026-12-11 | CDDL-1.0 | `include/sys/vdev_impl.h`, `include/sys/uberblock_impl.h`, `module/zfs/vdev_label.c` | Label layout: 8 KiB pad (not written), 8 KiB boot block, 112 KiB config, 128 KiB uberblocks; two labels at the start, two at the end; 3.5 MiB reserved after the front labels. A pool is found from several labels, not one: the principle behind N2 |
  | mdadm (`md-raid-utilities/mdadm`) | `d3c623aea8a6`, 2026-12-10 | GPL-2.0-or-later | `super1.c` | 1.1 superblock at 0, 1.2 at 4 KiB, 1.0 near the end; the data offset choices |
  | btrfs-progs (`kdave/btrfs-progs`) | `9525e3973cd1`, 2026-12-13 | GPL-2.0 | `common/device-utils.c`, `kernel-shared/ctree.h` | What `mkfs.btrfs` zeroes; superblock at 64 KiB |
  | e2fsprogs (`tytso/e2fsprogs`) | `76b5934a82da`, 2026-11-26 | GPL-2.0 (mke2fs) | `misc/mke2fs.c` | Sectors 2 to 7 are wiped; sectors 0 and 1 only under `ZAP_BOOTBLOCK`, which is not the default |

  All seven are active (latest commit within three weeks of this note).
- **Concurrency pitfalls / I-14:** not touched. The logic is pure, runs once at registration under the locks it
  runs under today, and adds no lock, interrupt path or DMA.
- **Byte oracle:** section 4's disks are the oracle; the root inode's bytes are laid by hand in the test, not by
  mkfs.
- **Nothing weakened:** every existing refusal test stays; two tests that assert arming on a lone primary change
  to need a real volume, stated above.

## 8. Decisions wanted

1. **Probes at 4096 and beyond when LBA 0 is ours.** Recommended: leave them off (as today) and accept the residue
   in 3.2 (md 0.90, 1.0 or 1.2, or raw-device ZFS, made over an old NeoFS disk). The stronger form turns them on and has NeoFS
   never place file data in blocks 1, 8, 16 and 32, which is a format rule, an allocator change and new image
   hashes for every fixture. To catch md 0.90 and 1.0 as well it must also keep file data out of the device's
   last 128 KiB and probe there. It can follow as its own rung.
2. **Two copies or all.** Recommended: two (3.2's table).
3. **The damaged-primary path.** Recommended: keep it (magic at 0, two good copies, live root). The stricter
   choice is "no valid primary, no writes", at the price of a volume that cannot heal itself.
4. **An invalid backup GPT header inside our own volume's last sector** (a stored disk image could end there).
   Recommended: refuse, as for any GPT we cannot believe; the alternative is to ignore an invalid header there when
   rule N holds.
5. **Retire the frozen oracle's old role** (its header says after R3) and keep it as the one-way proof of section 5.

## 9. Build order, once approved

One PR, `full-alone` (it changes the guard), no other content: the validator and rules T, N, S, M, P; the flipped
`today_` tests and section 4's disks; the one-way differential; the feature-off kernel measured against `main`;
`block_write_guard`, the persistence and install scenarios re-run; a security read from another model family.
The type-2 line (3.5) rides in it, and rung 2b.1a lands after it.
