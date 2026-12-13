<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 923: write-guard design r2

**Overall: FAIL.** Items **1, 3, 4 and 8 FAIL; 2, 5, 6, 7, 9 and 10 PASS**, with the boundaries below.
The filter fixes the additive repair rules and the hybrid-partition omission. It does not establish
exclusive ownership. There is also a narrower, checkable gap: it masks bytes beyond a live file's EOF,
although the proposed file hash cannot verify those bytes. The test suite misses an independent copy-count
control and its host witness differs materially from a kernel mount witness.

Read exactly `claude/write-guard-table-wins` at `352aca03d67b8a29bede76f1d20741236cdee463`, range
`c668a2477..352aca03d`; the fetched branch tip was that commit. RETURN starts from `origin/main` at
`81ef87a58c34053b2af49489b8b9c73c38c25cfd`. Only this RETURN is committed. The reviewed range changes the
note, the test module declaration and the model; no guard implementation. The guard blob is
`384d341eac23eaca7e2bf676ee4dccb654a6143b` at the reviewed commit, fetched main and `b35811ed2`.
Nothing here approves a guard change or makes any of section 11's decisions for J.c.

References: **N** means `docs/THINK-2026-12-13-write-guard-table-wins.md`; **M** means
`tools/block-guard-logic-tests/src/r2_model.rs`. Line numbers refer to the reviewed commit, including when
describing temporary review controls. Semantic-search health check failed; used direct file reads.

1. **FAIL — the named counterexamples are addressed, but not all tests isolate their advertised reason.**
   Section 2 correctly withdraws r1's ownership and repair arguments. The mappings I checked are:

   | Relay-900 case | Note rule | Model and committed comparison test |
   |---|---|---|
   | T-F, including retained scratch | §§4.1, 4.3, 4.4 | Witness at M:131; residual probes M:141; scratch M:194; main/model assertions M:387–405 |
   | N-F, including the zero-root forgery | §§4.1–4.2 | Witness M:131; comparisons M:412–430 |
   | I-F, ISO and non-wiping btrfs over old witnesses | §§4.1, 4.3 | M:131, M:141; comparisons M:437–451 |
   | D-F: unequal secondary sizes behind damaged primary | §§4.2, 7 | Old-claim filter M:168, M:180; comparisons M:484–497 |
   | Damaged primary over a live whole volume | §4.2 | Primary validation M:103; comparisons M:499–504 |
   | Second additive layout: damaged typed-partition primary | §§4.5, 7 | Old partition claims M:169; comparisons M:602–609 |
   | P-F: foreign hybrid allocation inside the typed partition | §4.5 | M:186; positive and negative comparisons M:565–586 |
   | A, B, C, C′ and D | §§4.2–4.5 | M:593–600, M:667–698; sink/volume positive control M:649–656 |

   The repaired disagreeing-copy test is now meaningful: M:523 supplies a witness independently of the host
   verifier and M:529 supplies the same-witness positive control. It reaches the conflict at M:122 instead of
   merely failing to obtain a witness. I verified that distinction by reading the control and its acceptance.

   **Additional wrong-reason coverage:** `overwrite_except` at M:317 replaces the 64 MiB copy in T-F, N-F
   and I-F: their keep lists retain only byte zero, 1 MiB and the root. The host verifier reads **all** copy
   slots with `?` before checking any tree (`tools/neofs-mkfs/src/format.rs:1167–1173`). Thus their absent
   witness does not independently demonstrate rejection of the stale tree. Likewise, the lone-primary
   partition at M:597 has no tree and no host witness, so it cannot isolate the minimum-copy requirement.
   These are valid refusal results, but insufficient tests of the advertised layers. T-F/I-F additionally
   have independent signature evidence, exercised more directly by M:459.

   **Concrete missing control:** a 128 MiB live volume with its complete valid tree and bitmap, valid primary,
   and both secondary sectors unsealed. Main permits the volume; rule V must refuse specifically for having
   one counted copy. Supply its verified-tree witness independently, then add the 1 MiB copy as the positive
   control. The committed suite does not do this. The review mutation result is recorded under validation.
   The checksum-`55 aa` positive also lacks an r2 comparison test; the old `today_` observation alone is not
   that positive. Section 5's statement that every test explicitly checks both results/containment is too
   broad: M:459 calls `r2` directly without asserting main's result.

2. **PASS — actual model containment is structural, with no additive layout.**
   Sections 3, 4 and 7 match M:168 and M:180–202: start with main's `judge_with_partitions`, retain some
   claims, and copy each retained claim unchanged. Main's `allows` accepts a request contained in a single
   claim; deleting claims cannot create such containment. No disk layout makes this model allow a write
   that that same main judgement refuses. This is stronger than the corpus assertion at M:309.

   **Type 2 is proposed, not implemented by this model.** M:103 calls main's type-1-only validator
   (`kernel/src/drivers/block/write_guard_logic.rs:161–172`), and M:168 obtains no type-2 claims to retain.
   Section 4.7's intended exception is a fully qualified type-2 NeoFS volume/partition with `trust-store`;
   a complete such volume is a future additive layout, not an actual counterexample to this model.
   Its implementation needs separate expected results and must not enable sinks or scratch as a side effect.
   The present model covers neither the feature-off `judge` selection nor that addition.

3. **FAIL — V plus X cannot support the unqualified exclusion claim; the live-block mask has an extra hole.**
   Section 4.2's primary, zero remainder, copy count/conflict and witness conditions are enforced at
   M:99–133. Section 4.3's residual probes are M:135–141. B's surviving backup GPT is refused after masking;
   P-F's hybrid allocation is independently refused at M:186. A free-block ISO, btrfs, md or ZFS signature
   is refused by M:459–470, and end-md by M:658–662. A genuine protective-only MBR cannot also be a normal
   mount-valid primary; a seal ending in the boot signature is the separate mimic case, not proof of an MBR.
   Stored images whose probed bytes really are verified file bytes should be accepted as files.

   **Concrete additional layout:** a 128 MiB otherwise valid volume, all three agreeing sealed copies,
   bitmap consistent with its reachable tree, and `hello.txt` relocated to physical block 8. Give that file
   length **one byte**, value `01`, and the correct content hash. Put `CD001` at bytes 32,769–32,773, immediately
   beyond its EOF. The remaining ISO descriptor fields can occupy the same block's unused tail; other ISO
   metadata/data can occupy otherwise unchecked blocks. The NeoFS file hash still passes: it covers byte
   32,768 only. M:65 hides the entire block, including the foreign signature, and M:141 sees nothing.
   Main and the model both permit `[32768,36864)`. Requiring the proposed hash-check of this file changes
   nothing: `kernel/src/fs/neofs/inode.rs:2387–2402` hashes only `file_size` bytes, as specified in
   `docs/specs/neofs-format.md:208`.

   This is a recognized signature at a checked offset hidden in **unverified slack**, not merely an unknown
   format outside the finite probe list. The temporary review fixture exercises the signature and hash
   behavior, not a mounted complete ISO image. Section 6 already defeats any universal ownership guarantee;
   this narrower case also needs stating or closing. Mask verified byte spans, or establish a checked rule
   for slack/metadata padding before treating every byte of an accounted block as verified.

4. **FAIL — X's stored-file availability principle is sound, but the exemption is coarser than its evidence.**
   Section 4.3 and M:59–69 deliberately hide whole live blocks. That correctly avoids an ordinary stored ISO
   or btrfs image being mistaken for a competing owner when its matching bytes belong to a verified file.
   The section-3 layout defeats the stronger claim that the exemption cannot hide foreign evidence: a logical
   file hash supplies no evidence for its tail slack. The same question applies to unused bytes in inode,
   indirect-pointer and reserved-copy blocks; distinguish structural ownership from bytes actually checked.

   The committed stored-file control at M:471–474 inserts a block into a set by hand; it does not create a
   file, verify its owning inode/hash, or exercise the proposed hit-time hash-check. The review fixture uses
   a real modified file inode, correctly resealed bitmap/superblocks, and a host-verified logical hash, with
   an explicit live-set adjustment for the relocation. Its seven-byte-file control places the signature
   inside EOF and should arm; its one-byte-file case demonstrates the slack gap. Removing the block's live
   exemption makes the same raw signature refuse. This separates legitimate stored content from slack.

   Availability is also not established by the host witness helper. **Concrete layout:** an otherwise intact
   128 MiB volume with valid copies at zero and 1 MiB and a damaged/unsealed 64 MiB copy. Rule V permits two;
   a kernel mount can select a good copy. The model accepts a supplied mount witness, but M:276's host helper
   supplies none because `verify_image` rejects the third slot. This is a harness mismatch, not a reason to
   tighten the proposed two-copy policy or a claim that the intended kernel protocol itself rejects it.

5. **PASS for the stated two-step protocol; implementation evidence remains open.**
   Section 4.8 publishes only a nonwritable candidate before the read-only mount. In the pure model, M:131
   returns no NeoFS permission without `Some(witness)`; internally calculating `old` at M:168 is not publishing
   it to a write path. My no-witness positive-volume control checks that refusal. Sinks and scratch have their
   separately stated registration rules; they do not provide a NeoFS early-write exception.

   A disk cannot invoke a filesystem-to-guard callback by containing a serialized witness. This is a trusted
   in-memory handoff, not another sealed disk marker. It must be bound to the same device, partition, mount
   attempt and unchanged verification snapshot; invalidate it on an installer write, media replacement or
   competing state change. A valid filesystem constructed by a disk writer can earn a genuine witness; it
   still supplies no provenance, exactly as section 6 says. The public data struct at M:38 and hand-built
   witnesses do not model that trust boundary. Section 4.8 explicitly defers locking; I do not claim the
   kernel transition, snapshot binding or race freedom has been implemented or tested here.

6. **PASS — S, P and M have their stated bounded meanings.**
   Sections 4.4–4.6 map to M:173–194, M:145–162 and M:74–86. S removes a sink beside a sealed byte-zero
   superblock and removes scratch beside any copy-slot NeoFS magic, including an unsealed remnant. Other
   old sink/table/blank-start refusals remain because this is a filter. P rejects the foreign hybrid entry
   overlapping `[537919488,4293918720)` and preserves the clean whole-partition span; M:565–586 tests both.
   It does not reduce the claim to the seed volume.

   M tests the two aligned end offsets and both 0.90 byte orders, failing closed on a read error there;
   M:625–647 tests the sink, each end match, and a 4096-byte displacement control. Inside a volume the end
   probe uses X's masked view, as section 4.6 explicitly says, with the exemption limitation in items 3–4.
   Global M applies on a tableless disk; it is not a promise to reject every partition on a GPT disk merely
   because there are md bytes elsewhere. The offsets agree with pinned libblkid `linux_raid.c:248–273`.

7. **PASS — section 6 states the ownership residue honestly and assigns provenance to the right actors.**
   M:346–354 puts unknown foreign bytes at block 100 of an intact volume and demonstrates that r2 arms it;
   M:168–196 explains why main also retains permission. An installer act on an explicitly selected target,
   confirmation for a newly encountered volume, and narrowing discovery to the installed partition GUID
   are appropriate places to establish intent. Deferring them is a project decision, not implicit approval
   to regard a mountable old volume as current ownership. A GUID narrows discovery; a copied GUID does not
   authenticate a disk or prevent replay.

   **On-disk checks can narrow this, not eliminate it:** check all reachable file contents rather than just
   the present mount subset; cover tail slack and metadata padding; expand signature recognition; optionally
   require canonical zero free space after an explicitly authorized preparation step. A zero-free-space rule
   would also reject normal deleted-file remnants and incur a whole-volume read. An unkeyed new marker, more
   copies, or more hashes cannot supply freshness/owner intent. Replay-resistant provenance needs trusted
   state or confirmation outside the candidate disk. The particular slack case above is narrowable without
   pretending that these measures solve the indistinguishability in section 6.

8. **FAIL — §§5 and 10 name substantial omissions, but not the complete validation boundary.**
   They correctly owe 4 KiB sectors, read errors, truncated slots, mixed/unknown types and both type-feature
   states, the hit-time file check, real post-GC storage, installer/candidate synchronization, persistence's
   read-write decision and the scenario census. M:167 is a stateless function, so state transitions cannot
   be inferred from these tests. Additional explicit obligations are:

   - Independent one-copy/two-copy controls, with a witness obtained without the host verifier's all-slots
     prerequisite; tree-refusal controls keeping all copy seals valid; an r2 checksum-mimic positive.
   - A kernel-equivalent witness oracle. M:265 returns the original mkfs high-water interval rather than
     walking the supplied image; M:294 reports its primary rather than the verifier-selected copy. The host
     verifier is neither a full arbitrary-tree walk nor the kernel's live/free-map consistency check.
   - **Concrete oracle counterexample:** on the otherwise valid 128 MiB volume, mark its reachable root inode
     block free in the bitmap, update the bitmap hash in all three superblocks and reseal them. Host verify
     succeeds and M:276 supplies a witness, so main and the model arm. Kernel mount must refuse at
     `kernel/src/fs/neofs/inode.rs:3329–3333`. This is not a legitimate read-only-mount witness.
   - Signature spans crossing EOF, metadata/pointer-block padding and changed unverified nested/model file
     data; actual owning-file lookup and hash failure, not only adding a block at M:473.
   - Witness identity/lifetime and media-change invalidation, including cross-device/stale-witness controls,
     plus the lock/state interleavings already acknowledged in §10. Test the `neofs-partition` caller
     selection as well as `trust-store`, and the type-2 exception without widening other marker claims.
   - Checked arithmetic on untrusted sizes/offsets and witness block indices, small/single-slot regions,
     exact partition/volume ends and backup-only/protective/hybrid variants under the residual view.

   These are model/specification gaps and build obligations, not evidence of corresponding live-kernel
   exposure. The temporary bitmap fixture and the concrete one-copy/slack layouts above make the failures
   reproducible rather than speculative test-list suggestions.

9. **PASS on the surveyed principles, with source corrections below.**
   Section 9 is now a pinned source survey with applicability limits and a no-copy statement, unlike r1.
   It has no model implementation counterpart: M:141 uses our own probe logic, not any surveyed library.
   I fetched and read the following upstream files at the specified revisions on 2026-12-13:

   | Project / licence / revision | Source evidence and limits |
   |---|---|
   | libblkid, LGPL-2.1-or-later; util-linux `4eceaacc1c1dc4007acbd6fdd3bd789ccfd45a9b`, 2026-12-08 | [superblocks.c](https://github.com/util-linux/util-linux/blob/4eceaacc1c1dc4007acbd6fdd3bd789ccfd45a9b/libblkid/src/superblocks/superblocks.c#L477) confirms tiny-device first-result handling, RAID/crypto early stop, tolerant coexistence and ambiguity on multiple results with intolerance. This describes the superblock chain, not authorization. RAID/crypto probing precedes ordinary filesystems. Licence evidence is [libblkid/COPYING](https://github.com/util-linux/util-linux/blob/4eceaacc1c1dc4007acbd6fdd3bd789ccfd45a9b/libblkid/COPYING) and `blkid.h.in`; `README.licensing` alone only lists the project's mixed licences. `wipefs.c` is GPL-2.0-or-later, not libblkid's licence; inspection confirms explicit erasure versus enumeration. |
   | systemd-repart, LGPL-2.1-or-later; `ca10c5696ac14441d78741048244ef2f0b9c9bfb`, 2026-12-13 | [systemd-repart.xml](https://github.com/systemd/systemd/blob/ca10c5696ac14441d78741048244ef2f0b9c9bfb/man/systemd-repart.xml#L190) confirms default `--empty=refuse` and the explicit create/allow/require/force policies. Its algorithm and `repart.d.xml` confirm matching by type UUID/order and ordinary growth/addition without shrinking/moving/deleting. Scope the last claim to ordinary operation: explicit factory reset deletes/recreates configured partitions. Type matching is allocation policy, not proof of current ownership. Both inspected manuals carry the stated SPDX licence. |
   | OpenZFS, CDDL-1.0; `47e36ce1d587e8048b2a0596c4c95e95a932c99d` | [vdev_impl.h](https://github.com/openzfs/zfs/blob/47e36ce1d587e8048b2a0596c4c95e95a932c99d/include/sys/vdev_impl.h#L470) confirms the 8/8/112/128 KiB label layout; [vdev_label.c](https://github.com/openzfs/zfs/blob/47e36ce1d587e8048b2a0596c4c95e95a932c99d/module/zfs/vdev_label.c#L1604) confirms txg then timestamp selection and config from the selected device, with verification, trusted-label and maximum-txg restrictions. It also has an MMP sequence tie-break after timestamp. This is not a two-copy ownership quorum. The source SPDX/header and `LICENSE` confirm CDDL-1.0. **Correct the note's commit date to 2026-12-12**, not December 11; both author and committer dates at this SHA are December 12. |

   I also checked libblkid's end-md offsets. I did not independently revalidate every other survey row or
   fetch the UEFI/ECMA documents afresh. Those limits do not change the three requested source comparisons.
   No upstream implementation text or data is copied into the guard or this RETURN.

10. **PASS — section 11 leaves six choices to the lead.**
    They are explicitly recommendations, under the opening no-change-without-J.c. condition and §12's
    “once approved” build order. The model demonstrates consequences, not approval (M:103, M:122, M:131,
    M:141, M:194); it has no installer or boot-confirmation implementation. My advice for the six choices:
    keep repair an explicit targeted operation; keep residual probes but resolve the verified-byte/slack
    boundary; retain two-copy redundancy with a truly isolated test; refuse unaccounted invalid GPT evidence;
    decide when provenance/first-boot targeting becomes a first-install prerequisite; and establish product
    scratch dependencies before deciding whether to honor that marker. Decision 5's GUID and confirmation
    recommendations narrow exposure but do not automatically close replay or establish trust by themselves.
    None of those recommendations is adopted on the lead's behalf by this review.

Validation: the committed guard host suite passed **90/90**, including **13/13 r2 tests**, with zero doctests.
Command: `cargo test -p block-guard-logic-tests` (240.88 seconds). The first run used an isolated two-package
workspace manifest for `block-guard-logic-tests` and `neofs-mkfs`; guard/model/mkfs source was unmodified.
The temporary manifest and lockfile were then restored before further controls. With **only M:128's
minimum-copy rejection disabled**, `cargo test -p block-guard-logic-tests r2_model` still passed **13/13**
(225.67 seconds). This is an additional surviving mutant, not a claim that the real rule is absent.
After restoring that rule, three temporary `relay923_` probes passed **3/3** (51.04 seconds): no-witness
refusal plus two-copy acceptance/host-helper refusal; the one-byte-slack and seven-byte-stored-signature
controls; and the hash-correct bitmap with a reachable root marked free. Each allowance probe asserted
main's allowance as well as the model's. The slack fixture's live set was adjusted for its actual relocation;
I did not run the kernel mount or its proposed hit-time callback. All temporary source edits were restored.
No QEMU, kernel build, feature matrix, physical-media test, full ISO mount, image-scenario census or guard
integration was run. No kernel guard code changed and no close-gate or disk-reclaim task was run.

Cleanup: removed the relay's temporary review worktree, its Cargo build output and temporary images, and the relay's downloaded-source/probe/log folder; pruned worktree metadata; left pre-existing work untouched.
