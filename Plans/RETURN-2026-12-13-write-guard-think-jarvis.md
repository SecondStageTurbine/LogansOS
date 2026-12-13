<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 900: write-guard THINK design review

**Overall: FAIL.** Items **1, 5, 8 PASS; 2, 3, 4, 6, 7, 9, 10 FAIL** as specified below.
The table-first change fixes B and the GPT/scratch bypass, but the proposed rules still admit
foreign contents, and the proposed all-input tightening property is false for the repair paths.
This is a design review, not approval of guard code or a report of present exposure. The project
lead's statement that none of his disks has had this system written to it is the exposure premise.

Reviewed `claude/write-guard-table-wins` at exactly
`ab8c9db84167adb90b5d36ff7252ded372afd725`, including tests at
`9fdad5966e055e145d4d7f4d031d60898b8bfd89`. Fetched tip equals the named THINK commit.
Baseline: `origin/main` at `b35811ed269a6e3bdd1b9c6b56f0ca3a2403ca83`.
The guard source at the review commit is byte-identical to that baseline. No guard code changed.
References to `THINK:L` below mean `docs/THINK-2026-12-13-write-guard-table-wins.md:L`
at the named commit; other repository references use the reviewed tree unless stated otherwise.

Semantic search health check failed; used direct file reads.

1. **PASS — the six `today_` tests reproduce the observations, at type 1.**
   `tools/block-guard-logic-tests/src/lib.rs:1143` reproduces A's text at zero and lone
   secondary, including the exact 4,096,000-byte claim. Line 1187 reproduces B's two valid GPT
   copies and foreign entry, confirms `read_table` sees GPT, then checks writes to the header
   and partition that `judge` permits. Line 1218 reproduces C's independently armed sink
   beyond the volume and its foreign-start control. Line 1252 replaces the backup GPT header
   with scratch, retains the valid primary GPT, and shows the same bypass through scratch.
   Line 1281 searches for a correctly sealed checksum ending `55 aa`: direct table reading
   becomes opaque while `judge` skips it and arms. The helper at line 103 sets type 1.
   `tools/block-guard-logic-tests/src/partition_guard_tests.rs:501` reproduces D's exact span
   and outside-volume write, with partition and GPT-metadata boundary controls.
   I ran all six and the complete committed suite: **6/6 and 76/76 passed**.
   These are observations of main, not successful tests of the proposed guard.
   The comment at `lib.rs:1213` calls C a bare-metal layout; the THINK correctly withdraws
   that rationale. Also, THINK:181 must not literally flip every test to an empty result:
   the mimic needs a positive live-volume replacement and C may retain a legitimate NeoFS claim.

2. **FAIL — T's table handling is an improvement, not exclusion of foreign owners.**
   THINK:62, :68, :74 and :78 describe the intended enforcement. The GPT reasoning is sound:
   `kernel/src/drivers/block/write_guard_logic.rs:293` tries the primary then the last-LBA
   backup, and :401 reserves the prefix from zero even when only the backup is used.
   Thus a damaged primary plus valid backup, or zero primary plus valid end backup, removes
   a whole-disk claim. A genuine protective MBR without valid GPT remains opaque (:318).
   A real hybrid MBR is parsed and its entries added to the allocations (:315); a sealed
   NeoFS sector only bypasses MBR interpretation, not GPT discovery. Test both logical
   sector sizes, unreadable headers, and the checksum mimic with byte 482 equal to `ee`.
   This agrees with [UEFI 2.10, section 5](https://uefi.org/specs/UEFI/2.10/05_GUID_Partition_Table_Format.html).

   **Concrete failure T-F:** a 256 MiB tableless disk retains sealed type-1 copies naming
   128 MiB at 0 and 1 MiB, zero bytes `[512,4096)`, and their old root inode at 2 MiB.
   It now belongs to an md 1.2 member with metadata at 4096 and foreign array data elsewhere;
   the old NeoFS directory/free-map structures have been replaced. There is no GPT signature
   at either probe. T deliberately skips the md probe; N's two copies and root hash survive.
   `[4096,8192)` is writable although it contains the owner's array metadata. This is a
   permitted layout, not a claim that every md creation command preserves these bytes.
   A retained matching scratch marker at the end can widen this example to the whole disk;
   S does not require N's evidence for scratch. Closing the GPT instance alone does not close
   tableless mixed ownership. Hybrid allocations also need applying to P, as item 4 shows.

3. **FAIL — N proves local consistency, not a live volume or current ownership.**
   THINK:90, :93, :96 and :98 add useful hurdles, and taking the minimum is safer than taking
   the maximum. But an unkeyed hash authenticates neither ownership nor freshness. Matching
   versions do not identify a volume, generation, or common committed tree. Define how all
   valid copies, mixed versions and conflicting roots participate; do not choose a convenient
   subset that discards a smaller or contradictory copy. Require checked, partition-relative
   bounds, a nonzero root block, and a structurally valid directory inode within the final
   minimum extent. A root hash matching one larger copy is insufficient to establish the
   smaller copy's usable volume.

   **Concrete failure N-F:** on a 128 MiB tableless disk, preserve copies at 0 and 1 MiB
   naming 32,768 blocks and the old 256-byte root inode at 2 MiB. Keep `[512,4096)` zero;
   replace the root's directory block, children and free map with foreign data. N1–N4 still
   hold, but there is no mountable old volume. The claim permits overwriting that foreign data.
   A forged pair can even name a zero block and store the hash of 256 zero bytes there:
   the literal N3 hash test passes without an inode. Mount separately parses the inode,
   directory, children and free map (`kernel/src/fs/neofs/mount.rs:474`); N does not.
   Parsing the inode would remove the zero-block example but not the stale valid-inode case.
   T-F supplies a recognizable foreign format satisfying the same retained evidence.

   THINK:113's repair path makes sense only after ownership is established independently.
   Magic plus an invalid seal cannot establish that the primary is *our damaged primary*.
   It also loses availability when the magic itself is damaged or the remaining two copies
   fail; a damaged checksum ending `55 aa` may now encounter the MBR refusal path. Requiring
   a valid primary would deliberately make `corrupt-primary` read-only, rather than destroy
   its data. A separate, explicitly targeted repair operation can recover it after read-only
   verification and conflict checks. Automatic repair writes all present copy slots
   (`kernel/src/fs/neofs/inode.rs:3605`); it must not revive obsolete metadata over T-F or N-F.
   Finally, damaged-primary copies of unequal sizes conflict with item 6's promised property.

4. **FAIL — S is sound for C; P omits a hybrid conflict and inherits N's limitations.**
   THINK:125 removes the primary-superblock exemption: C loses the independent sink claim.
   Blank starts and table-unallocated sinks retain today's controls. THINK:129 correctly
   closes C-prime through T. THINK:134 requires multiple copies and a root inside the typed
   partition, so D's lone superblock is rejected. Keeping the entire *owned* partition is
   justified by grow and the exact-span persistence check (`kernel/src/fs/mod.rs:1522`).

   **Concrete failure P-F:** use D's valid 4 GiB GPT, with a complete NeoFS-typed partition
   `[537919488,4293918720)`. Put a live 128 MiB volume inside it, including all three copies,
   root and zero block-zero remainder. In a second MBR entry, beside the protective entry,
   put foreign type `07`, start LBA 1,050,624, length 8,192 sectors. That foreign MBR allocation
   overlaps the first 4 MiB of the typed partition. The preserved five conditions and P all
   hold, but the statement at THINK:137 that nothing foreign is allocated inside is false.
   `judge_with_partitions` appends P after table filtering
   (`kernel/src/drivers/block/write_guard_logic.rs:515`); `partition_claims` checks GPT
   metadata and GPT type but not the hybrid MBR (:475, :483). T's union does not protect
   the appended claim. My temporary host probe confirmed main permits the first sector of
   this overlap; adding N's valid evidence does not add a hybrid-conflict condition.
   Apply foreign MBR exclusions to partition claims while distinguishing the typed GPT
   entry's own allocation. Also refuse/recover ambiguous contents inside typed partitions;
   stale GPT types plus N-F or T-F remain possible there.

5. **PASS — one supported-type policy is the right design.**
   THINK:143–149 specifies format 1, 4 KiB, checked nonzero capacity and the mount-supported
   type ceiling, with type equality among copies. Type 2 must require `trust-store`; unknown
   types stay refused. Share a pure constant/predicate usable by the host crates without
   importing the mount implementation as their oracle. This is a design PASS, not an
   implementation or binary-equivalence result: the shared ceiling is proposed, not present
   in main's `kernel/src/fs/neofs/format.rs:145` and guard :161. Test every type byte, sealed
   structural errors, byte-12 edits without resealing, both feature states, and every caller.
   Define mixed-copy rejection explicitly; a quorum must not silently select two stale type-1
   copies behind an unsupported primary. The old feature-off type predicate can remain
   equivalent while T/N/S/P deliberately tighten the complete feature-off judge.

6. **FAIL — one-way comparison is valuable, but the stated proof and corpus are insufficient.**
   THINK:178–182 specifies range inclusion with type 2 the sole additive exception (despite
   saying "Two named exceptions"). Inclusion proves non-expansion only for inputs checked;
   it does not prove that old permissions are safe, or that all disk inputs were covered.
   Compare the actual `allows(start,end)` semantics, including single-claim containment and
   boundaries, for both `judge` and `judge_with_partitions`, not formatted table names or
   marker counts. Pin the baseline commit and its dependencies. The existing frozen file
   identifies an older main, `e0a59501`
   (`tools/block-guard-logic-tests/src/legacy_write_guard_logic.rs:2`), and does not supply
   the present partition rule; do not relabel it as current main.

   **Concrete failure D-F:** a 256 MiB disk, magic intact but checksum damaged at primary,
   sealed same-type secondaries at 1 MiB and 64 MiB naming 32,768 and 49,152 blocks, a matching
   root at block 512, zero remainder and no table/other markers. Main rejects the unequal
   secondaries (`kernel/src/drivers/block/write_guard_logic.rs:540`). N accepts two copies
   of equal versions and takes 128 MiB. That is a type-1 permission addition. My temporary
   host probe verified main's refusal; the proposed result follows directly from N2–N4.
   A preserved valid old inode instead of the probe's zero-byte hash witness gives the same
   difference even if N3 is strengthened to parse an inode.

   **Second additive layout:** a typed GPT partition with damaged primary but two valid
   equal secondaries and a live root. P arms the entire partition; today's primary-only
   `partition_claims` (:497) refuses. Either preserve these baseline refusals, or name and
   separately justify additional exceptions. The single type-2 exception cannot cover them.
   Restrict that exception to qualified NeoFS permissions; it must not exempt newly enabled
   scratch or sink writes.

   Today's mutation sweep (`tools/block-guard-logic-tests/src/lib.rs:1094`) flips one bit
   in each byte of two GPT headers and two primary entries across five bases: 2,200 mutations.
   Most break CRCs; it does not mutate the proposed root/copy relationships at all. Section 4
   adds good witnesses but lacks P-F, D-F, stale tree/free-map cases, coherent resealed edits,
   missing/mixed/conflicting copy combinations, read failures, truncated slots, min-extent
   boundaries, and realistic foreign-over-old layouts. Cross these with 512/4096 sectors,
   typed partitions, all markers and both feature states. Keep independent expected results
   as well as differential tests; old/new agreement on T-F is not a safety proof.

7. **FAIL — the residual-format list is wrong; file-content false positives are real.**
   THINK:46–52 correctly identifies the allocator problem:
   `kernel/src/fs/neofs/inode.rs:3352` frees unreachable blocks starting at 1 and :3367 pins
   the copy blocks. A signature appearing in an ordinary stored file can therefore occupy a
   probe offset. But THINK:119 incorrectly says ISO 9660 and btrfs overwrite sector zero
   as a property of their formats. The verified layouts are:

   | Format | Relevant layout and consequence |
   |---|---|
   | ISO 9660 | Sectors 0–15 are a system area with unspecified contents; descriptors start at sector 16 (32 KiB with 2 KiB sectors). NeoFS-looking boot-area bytes are allowed. See [ECMA-119, fifth edition, 7.2.1 and 7.3](https://ecma-international.org/wp-content/uploads/ECMA-119_5th_edition_december_2024.pdf). |
   | btrfs | Primary superblock at 64 KiB, magic at +64; mirror at 64 MiB can overwrite one NeoFS copy, leaving 0 and 1 MiB. Byte-zero replacement is not a format requirement. See [btrfs format](https://btrfs.readthedocs.io/en/latest/dev/On-disk-format.html). |
   | md 1.1 / 1.2 | Metadata at zero / 4 KiB respectively; 1.2 can leave the boot area and old witnesses. See [mdadm's super1 implementation](https://raw.githubusercontent.com/md-raid-utilities/mdadm/main/super1.c). |
   | raw ZFS vdev | Initial 8 KiB padding, 8 KiB boot environment, configuration at 16 KiB, uberblocks at 128 KiB; labels also occur near the end. Distinguish this from whole-disk tooling that writes GPT. See [OpenZFS label structure](https://raw.githubusercontent.com/openzfs/zfs/master/include/sys/vdev_impl.h). |
   | XFS | Allocation-group-zero superblock starts at zero; its required magic replaces NeoFS. See [XFS format definitions](https://raw.githubusercontent.com/torvalds/linux/master/fs/xfs/libxfs/xfs_format.h). |
   | ext / HFS+ and HFSX / f2fs | Primary metadata at 1024, with ext magic at +56; nonzero reserved remainder detects these even if byte zero survives. See [ext layout](https://docs.kernel.org/filesystems/ext4/super.html), [Apple TN1150](https://developer.apple.com/library/archive/technotes/tn/tn1150.html), [f2fs definitions](https://raw.githubusercontent.com/torvalds/linux/master/include/linux/f2fs_fs.h). |
   | LVM / swap | LVM2 labels can occupy the first four 512-byte sectors, not only sector 1. Swap magic is page-size-dependent; modern swap's version/header at 1024 still trips the zero-remainder check. See [LVM probing](https://raw.githubusercontent.com/util-linux/util-linux/master/libblkid/src/superblocks/lvm.c) and [swap layout/probing](https://raw.githubusercontent.com/util-linux/util-linux/master/libblkid/src/superblocks/swap.c). |

   The other boot/header probes already in `whole_disk_contents` (:346–379), including
   FAT/NTFS/exFAT/BitLocker, LUKS, APFS and ReFS, occupy the beginning of block zero; the
   fixed headers of those layouts conflict with a normal NeoFS primary. This finite list
   is not exhaustive filesystem recognition. End-metadata md variants and unlisted formats
   also need survey; they are not automatically excluded by the first-block rule.

   **Concrete failure I-F:** a valid 128 MiB ISO with a preserved NeoFS primary in its
   system area, zero `[512,4096)`, an old sealed copy at 1 MiB, and an old matching inode at
   2 MiB. Those latter bytes can reside in ISO file extents; its directory and path tables
   reside elsewhere. No GPT, no live NeoFS directory/free map. T/N admit a 128 MiB NeoFS
   claim. A write to physical block 8 destroys the ISO descriptor, and other permitted writes
   can destroy its directories/files. A non-wiping btrfs layout with its valid primary at
   64 KiB, retained NeoFS copies at 0 and 1 MiB and retained inode likewise loses btrfs
   metadata/files inside the old claim. T-F can lose array metadata/data; raw ZFS can lose
   labels, uberblocks and pool data. These are format-level possibilities, not experiments
   with default formatter wiping behavior. A default formatter may destroy the old witnesses;
   its defaults are not an invariant the guard can rely on.

8. **PASS — the image/scenario inventory identifies the principal compatibility costs.**
   THINK:188–216 is credible for the named generated artifacts, subject to the failures above.
   Mkfs truncates/zero-extends and writes three copies, free map and root
   (`tools/neofs-mkfs/src/format.rs:886`); its minimum is 64 MiB + 36 KiB (:1384).
   The corrupt-primary variant changes byte 480 (:2201), preserving magic, so the proposed
   repair path preserves that fixture. Highest-generation/rotation can use another root
   witness; they need reruns, not just seal counts. Grow already has an installer claim
   (`tools/xtask/src/main.rs:8920`), relevant when ordinary arming takes the old minimum.
   Typed partitions retain their span; scratch, sealed blank-start sinks and sinks beyond
   the ISO allocations retain their intended layouts. All-copies corruption stays refused.

   Lone-marker fixtures, mixed Windows-marker differential expectations, build-time includes,
   the format's reserved-zero statement and the runbooks need updating. An image placed over
   a formerly GPT disk now refuses because of its surviving end table; sparse placement may
   also retain the primary. The one named real-disk candidate is the **768 MiB model-volume
   artifact at THINK:206–208**, not evidence that any owned disk is exposed. Inspect its
   intended destination read-only before first provisioning; do not automatically wipe a GPT
   because NeoFS witnesses also exist. Any later table wipe must be part of deliberate
   provisioning of the identified destination. The unrelated zero-sink instruction also
   needs correction. I did not run these image scenarios or inspect physical media.

9. **FAIL — decisions 1 and 3 cannot be approved as unconditional first-install policy.**
   THINK:234–244 lists five decisions; my view on each follows.

   1. **Beyond-4096 probes: reject the recommendation to accept this residue silently.**
      T-F and I-F are concrete foreign layouts, including two formats omitted from the note.
      Prefer refusal of conflicting evidence before the first install, accepting a read-only
      false positive over destructive writes. For writable volumes that can store arbitrary
      files, define versioned reserved physical probe blocks, allocator/GC exclusions and
      migration rules, or establish ownership through explicit provisioning evidence outside
      these stale on-disk witnesses. Blocks 1, 8, 16 and 32 cover the current front probes,
      not all end labels, GPT positions or all foreign formats. Simply deferring the problem
      preserves the weakness. More complete negative probes reduce ambiguity but do not
      authenticate ownership either.
   2. **Two copies: agree as a redundancy/availability choice.** Requiring all three prevents
      healing one damaged copy. Define disagreement and volume identity, require coherent
      evidence and test N-F; two unkeyed copies are not an ownership quorum.
   3. **Damaged primary: reject automatic broad arming on magic plus surviving witnesses.**
      N-F with a damaged primary has the same ownership ambiguity, and D-F contradicts
      the claimed tightening. Preserve a separately targeted repair path with read-only
      validation and the same foreign-conflict checks. If ordinary boot insists on a valid
      primary, document the resulting read-only fixtures and recovery process. Do not call
      this data loss or a requirement to recover only through another OS.
   4. **Invalid last-LBA GPT: agree with refusal.** Damaged foreign metadata remains a reason
      to stop. Document false positives from stored image content and include a recovery
      fixture. End-sector reservation or explicit provisioning identity is preferable to
      ignoring the signature merely because N holds. A valid primary GPT may legitimately
      supply the table when its backup is damaged; keep that separate case.
   5. **Frozen oracle: agree with retaining an immutable baseline, reject calling it proof.**
      Keep the older oracle's provenance; freeze current main and its partition/GPT behavior
      separately. Exercise both directions of intended outcomes and the explicitly bounded
      exceptions. D-F and the damaged-partition case require design changes or additional
      reviewed exceptions, not an unchecked exclusion from testing.

10. **FAIL — the memory-based prior-art section does not establish its claims.**
    THINK:220–224 gives broad licence-family labels, but no pinned inspected revisions,
    exact per-component licence evidence, source links or inspection dates. It is not a
    completed dated survey. A proper survey must record upstream project/release or commit,
    revision date, access date, exact files/sections, verified SPDX/licence terms, what was
    learned, applicability limits, and whether any code/data would be copied. No code needs
    vendoring for these principles.

    Cover libblkid **safeprobe's actual collision rules**, wipefs detection versus erasure,
    filesystem/RAID/partition probing order, tolerances and backup signatures; systemd-repart's
    empty/foreign-table policies, type matching, initialization and explicit destructive modes;
    OpenZFS label identity, transaction groups, best-uberblock/config selection and recovery;
    and UEFI's independently validated primary/backup GPT, CRCs, protective/hybrid layouts,
    sector size, relocation and stale-table handling. Compare these with NeoFS's unkeyed
    seals, stale copies, mount selection, repair writes and allocator reuse. Survey actual
    formatter wipe/discard behavior separately from each format's required bytes, and the
    consequences of conflicting recognizable versus unknown formats.

    **Concrete claim counterexamples:** a device with RAID plus filesystem signatures does
    not necessarily get the blanket ambivalence result asserted in the note: [libblkid's
    safeprobe documentation](https://www.kernel.org/pub/linux/utils/util-linux/v2.39/libblkid-docs/libblkid-Low-level-tags.html)
    describes RAID precedence, tolerant formats and no RAID-to-RAID collision check. A GPT
    with existing partitions and spare space can be incrementally extended by repart using
    matching definitions; its policy is more specific than "only its own table"
    ([repart documentation](https://www.freedesktop.org/software/systemd/man/249/repart.d.html)).
    Four ZFS labels are not evidence of a mandatory majority: [OpenZFS's loader](https://raw.githubusercontent.com/openzfs/zfs/master/module/zfs/vdev_label.c)
    describes selecting the best uberblock and associated configuration, with transaction
    consistency, rather than simply believing a quorum of matching labels. A raw vdev with
    damaged redundant labels needs analysis under those rules, not the note's quorum analogy.
    I fetched these primary sources for this review; I did not complete a pinned survey for
    every project on the author's behalf. I-F and the btrfs layout above also disprove the
    format exclusions on which the current memory-based recommendation depends.

## Verification and limits

- Fetched origin, read the standing dispatch and relay 900 queue line, checked the named
  commits and unchanged guard blob, and read guard, GPT, host-test, mount, allocator, mkfs,
  persistence and relevant scenario/runbook sources.
- In the test-commit worktree: `cargo test -p block-guard-logic-tests --no-default-features
  --target-dir .relay900-target`: **76 passed**. The separate `today_ -- --nocapture`
  selection passed **6**.
- Two temporary host tests selected by `relay900 -- --nocapture`: **2 passed**, recording
  main's unequal-secondary refusal and hybrid-MBR partition overlap permission. The first
  compilation needed a module-path correction; the corrected two-test run passed. A test
  selection accidentally run in the worker root matched zero tests and is not evidence.
  The temporary probes changed test files only and are not part of this RETURN.
- Checked the linked primary format/project sources. The proposed T/N/S/P implementation
  does not exist: its outcomes above are design deductions, not executed new-guard results.
- Did not run a kernel build, feature-on type-2 build, QEMU, hardware writes, scenario image
  generation, performance measurement or close gate. No reported seat run is claimed as mine.

Cleanup: removed the temporary probes and `.relay900-review` worktree, cleaned both relay-created `.relay900-target` directories with Cargo, removed those output directories, and pruned worktree registrations; pre-existing work was left alone.
