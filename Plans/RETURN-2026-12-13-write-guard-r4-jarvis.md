<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 966: write-guard design r4

**The secondary-copy hole is CLOSED. Overall review remains OPEN:** the pointer exemption
needs the project lead's explicit policy decision; the committed independent-reader assertion
is insufficient; and section 3 must qualify its free-map claim for the accepted legacy format.
No guard change or policy adoption is approved by this RETURN.

Reviewed `20f445e3e..067338f89dcceb986d46e1dd510b0679c5a297d5`, including `398fd9844`
and the dispatch's 11:46 UTC update, on `claude/write-guard-table-wins`. The final commit
changes only the note. RETURN starts from fetched main
`d8b20b57db52607ff319a8a56abf010d2d583fb8` on `codex/write-guard-r4-jarvis`.
The range changes only the note, model and mutation runner. Reviewed-tip and main guard
blobs are both `384d341eac23eaca7e2bf676ee4dccb654a6143b`.

References: **N** = `docs/THINK-2026-12-13-write-guard-table-wins.md`; **M** =
`tools/block-guard-logic-tests/src/guard_model.rs`; **R** =
`tools/block-guard-logic-tests/model-mutations.py`. Their lines refer to `067338f89`,
not an intermediate mutation. Kernel/writer references refer to the fetched main above.
Semantic search was unavailable; direct source reads were used.

## Relay-947 items 3 and 4

**Item 3: copy-slot defect CLOSED; the universal claim still needs the legacy qualification
below. Item 4: file-only wording and copy exemption CLOSED; pointer policy OPEN for the lead.**

N §§4.1, 4.3 now distinguish accounting for a position from verifying its bytes. M:228–236
reserves every in-volume secondary slot but witnesses it only if its tail is zero and its
first sector is sealed or zero. M:83 prevents using even an unwitnessed slot as tree data;
M:269 includes those reserved positions in the free-map consistency check. M:321 blanks
only witnessed blocks, and M:397 applies both table/signature and end-md probes to the rest.
The seven “None” rows of N:131–139 account for the full block through a hash/seal and/or
checked zeros. The other two rows have different meanings:

* **Unwitnessed secondary: acceptable under the stated bounded rule; CLOSED.** It is outside
  the exemption, rather than an exception to byte verification. An unrecognised residue can
  still arm; N §6 expressly allows that residual risk. “Ours by position” does not prove that
  those bytes are ours.
* **Used indirect-pointer slots: accurate description, not a hash guarantee.** M:135 takes
  the pointer block, M:138 reads used slots, M:141 requires unused slots zero, M:154 applies
  range/non-copy/single-owner checks to targets, and M:160 hashes the logical content reached.
  Direct pointers in an inode are already under its checksum; the exception concerns the
  separate indirect block. Identical content in different physical blocks remains
  interchangeable without changing the file hash.

The exact relay-947 layout is now a passing regression, M:928–954: 16,386 blocks, valid
copies at 0 and 1 MiB, compact tree/map in blocks 1–5, and md magic at the 64 MiB slot.
The end-md offset is precisely that slot. The walk succeeds without witnessing it; main
arms and the model refuses. Both controls arm: the sealed third copy, and non-signature
`junk` at that position. M:907–925 separately checks a zero slot, a sealed slot, a damaged
copy and a sealed copy with a nonzero tail. These tests ran successfully.

N:235–238 correctly changes the exemption to “our own verified bytes,” including hashed
metadata and the named pointer exception. It no longer claims every masked match is file
content. One stale formulation remains in decision 4, N:517–518: an accounted GPT-looking
block need not be “file content”; use the same categories there.

**Pointer judgment: retain this as an explicit project-lead decision, not a closed safety
finding.** Decision 7 already names the exception, so it need not be a new numbered decision,
but approval must expressly cover its consequence. Structural consistency is a defensible
policy for allowing an ordinary pointer; it cannot prove that matching bytes have no other
interpretation. The note must not present that tradeoff as established ownership.

Concrete intended-policy boundary, source-derived and not executed: on a 64 GiB volume,
a nine-block file can use an indirect block at block 32 (byte `0x20000`). Its first used
slot can name block 12,235,020; the little-endian number begins with the ZFS probe bytes
already identified in N:138. With unique in-range targets, consistent allocation, correct
content hashes and zero unused slots, M:135–160 admits that pointer block and M:321 masks
it. The probe at `kernel/src/drivers/block/write_guard_logic.rs:377` consequently sees zeros.
This is exactly the proposed exception, not the repaired secondary-slot defect. The current
suite does not demonstrate this large-volume pointer case. Before adopting the exception,
add a named positive and refusal controls for invalid targets, duplicate ownership and
unused-slot bytes, or explicitly carry that coverage as owed. The alternative of leaving
pointer bytes visible can reject an otherwise valid volume; choosing that cost is also policy.

## Relay-947 item 8

**Parser-field and disclosed-mount-difference findings CLOSED. Independent fixture exists
and its bytes agree with an independent hash implementation, but its committed oracle
assertion remains OPEN.**

N §5 now names the model's actual limits. M:198–204 matches the added superblock field
checks against `kernel/src/fs/neofs/format.rs:145–166`; M:103–106 matches the inode version,
flags, reserved field and generation rules at `format.rs:191–208`; M:172–175 matches name,
reserved-byte and UTF-8 rules at `format.rs:272–280`. M:241 accepts the legacy absent-map
extension. Existing size/pointer/kind checks remain at M:111–160.

The field tests do reseal the affected hash chain:

| Cases | Enforcement and test evidence |
|---|---|
| Superblock generation, flags, inode size, root bounds, high-water bounds | M:198–204; M:811–831 edits all copies through the resealing helper M:538–543. Main allowance is asserted. |
| Inode version, flags, reserved bytes, generation | M:103–106; M:836–850 recalculates the child inode checksum. A directory hashes its entries, not child-inode bytes, so no ancestor digest needs changing. |
| Directory reserved bytes, post-NUL bytes, missing NUL | M:172–175; M:856–875 recomputes directory content, root checksum, root hash and superblock seal. |
| Legacy map absent; zero-filled fake root | M:241, M:99; M:883–899 includes the legacy positive and a zero-root case with the bitmap intact and root hash updated. |

The two root-bound mutations are correctly identified as equivalent rather than counted
as kills: R:114–118. Removing the explicit checks leaves block 0 forbidden by M:83 and
out-of-range reads refused by M:76. Other rejection paths can therefore refuse those test
disks too; their result is not proof of unique dependence on the explicit field predicate.

N:369–389 now discloses direct/single-indirect only, kind 4 refusal, the lower file-size limit,
eager hashing and zero checks, child-kind enforcement at every depth, and missing required
root entries. The last distinction is real: `mount.rs:503–532` requires regular `hello.txt`
and model `model.neom`; M:169–183 simply follows the entries present. The 64-block fixture
with only `a.txt` is a concrete witness accepted by this walk that does not satisfy mount.
This is now documented, not a newly discovered guard acceptance in the kernel. State,
type-2/features, arithmetic, I/O errors, geometry, lazy hashing and post-GC coverage remain
explicit build obligations rather than claims of kernel equivalence.

**Fixture:** M:667–718 lays out six blocks directly: primary 0, map 1, root inode 2,
directory 3, file inode 4 and `hello` data 5. M:748–798 checks the exact witnessed set and
eleven displaced bytes. It does not use mkfs to lay out this fixture. Its `seal` calls do
use the same Rust BLAKE3 crate as the walk, as N:378–379 admits.

**Remaining oracle defect:** M:759–773 requires only inspector success and `a.txt` in stdout.
`tools/neofs-inspect.py:190–203` can select a native BLAKE3 backend, and did in the ordinary
host-test environment. More importantly, `tools/neofs-inspect.py:413–414` reports a content
hash mismatch as text, then `:514` still returns zero. Thus those assertions do not establish
agreement of the independent reader's hashes. This is a validation defect, not evidence that
the fixture itself has a wrong hash.

I extracted the exact unmodified fixture function into a throwaway Rust emitter, then used
`python3 -S tools/neofs-inspect.py ... --verify` to force the bundled pure-Python backend.
The superblock, map, root hash and file checks agreed. I also directly compared all seven
digests using that Python implementation, including the root inode checksum and directory
content hash, which the printed tree report does not itself assert. All seven matched.
Concrete negative control, executed: the same 64-block fixture with its first data byte
at block 5 changed, leaving every recorded hash unchanged. The inspector printed
`CONTENT HASH MISMATCH`, returned zero and still printed `a.txt`. Both current subprocess
assertions would therefore pass. Require the actual verification results, and select or
assert the independent backend, before closing the automated-oracle item. This RETURN
does not modify either test or inspector.

**Mutations: PASS.** I ran R unchanged: **37 of 37 caught**, exit zero, with actual failed
tests rather than compile errors. It contains 13 rule, 13 walk and 11 field controls;
the two equivalent controls are not included in 37. R:125 checks unique anchors and
R:145–146 restores the original file. I verified restoration with a clean tracked diff.
This proves these mutations are detected, not that all parser paths or policy exceptions
have independent test coverage.

## Writer audit against main

**PASS for the padding conclusions of the listed main writers, as source inspection.**
The audited files are unchanged between the reviewed tip and fetched main. I checked the
following implementations; no write/readback or power-cut test is claimed:

| N §4.1a row | Main source checked and result |
|---|---|
| Inodes | `kernel/src/fs/neofs/inode.rs:2311–2331`: both direct and cached writers copy the 256-byte inode into a zero 4 KiB buffer. |
| File data / replace | `inode.rs:3161–3191`: direct and cached paths build every data block from zero and copy only logical content. |
| Partial / extending / append | `inode.rs:774–811`, `:2968–2985`: logical content is rebuilt, holes are zero-filled, and the full-block writer handles the final tail. |
| Shrink then grow | `inode.rs:856–886`: reads only `min(old,new)`, extends with zeros, allocates a new layout and writes complete data/pointer blocks. Old EOF slack is not carried into the new file. |
| Pointer blocks | `inode.rs:1602`, `:1619`, `:1635`, `:1662`, `:1679`, `:3195–3204`; `kernel/src/fs/neofs/tree_logic.rs:203–217`: zero buffers, used slots populated, full blocks written. Used numbers are the explicit unhashed exception. |
| Large one-piece files | `inode.rs:608–638`: writes only the padded run length after zeroing its tail; the pointer encoder resets the reused output buffer. |
| Directories | `inode.rs:1732–1758` and `kernel/src/fs/neofs/inode/dir_ops.rs:395–425`: nonempty versions rebuild zeroed directory blocks; empty versions use zero data blocks and an empty-content hash. The older helper's empty-directory oddity is not a nonzero-padding path. |
| Free map / grow / GC | `inode.rs:745`, `:3342–3357`, `:3531–3568`: zero extension/rebuild and full-block output. The entire map is hashed; it has no uncovered padding. |
| Superblock copies | `inode.rs:3615–3621` and `kernel/src/fs/neofs/cache.rs:381–407`: merges 512 bytes into existing block contents. Direct writes at `inode.rs:2716`, `:3596` also preserve the tail: a 512-byte-sector write leaves other sectors alone; larger sectors use read/modify/write at `:2815–2822`. |
| mkfs | `tools/neofs-mkfs/src/format.rs:886–890` creates/truncates and extends a zero-reading file; `:2150–2177` constructs data and inode blocks with zero padding; pointer builders at `:2001`, `:2020`, `:2037`, `:2068`, `:2092` start zero. |
| Variants / xtask | `format.rs:2201–2478` preserves existing zero tails or writes padded new blocks; `tools/xtask/src/main.rs:22579–22639` delegates image creation to mkfs. The row's “no in-place patching of a tree” wording is too broad: the reserved-type test variant patches directory data at `format.rs:2254–2286`. It still preserves zero padding. |
| Installer seed | `kernel/src/installer.rs:688–699` writes every seed chunk; `kernel/src/install_bundle_logic.rs:297–308` zeroes each output buffer before copying stored runs. Sparse seed holes are physically written as zeros. |

The `067338f89` update correctly supersedes the old two-way decision about superblock
writers. N:176–181 and decision 7 now make checking mandatory; a whole-block writer is
optional hygiene, not a prerequisite to believing bytes. For a valid 128 MiB volume with
one nonzero byte at block-0 offset 600, M:361 refuses independently of the writer. With
that byte instead at secondary-block offset 600, M:234 excludes the slot and the probes
read it; no matching signature means the volume may still arm. M:919–925 demonstrates
the secondary behavior and M:1122–1136 the block-0 rule. “Only block 0 matters” is therefore
true of unconditional refusal, not of whether secondary tails receive scrutiny.

**Unread boundaries remain notes, not fabricated failures.** N:186–191 honestly excludes
the branch-only kernel-private put and block drivers. A future put that writes a short
record into a reused block without clearing its tail can violate the proposed padding
rule. A driver that fails to write the complete supplied sectors can do the same. With
honest, current reads, the witness's hash/zero checks refuse such a block rather than
silently exempting it; copy slots get the special unmasking treatment above. A stale cache,
lying readback or an untracked write after validation instead challenges the snapshot and
device contract itself. Those need the writer readback tests and witness lifecycle work
already owed by §§4.8 and 10. I did not review the off-main writer or certify the drivers.
No concrete failure of either is established here.

## Section 3 and authority

**Authority: PASS.** N:4, N:14–15, §11 and “once approved” in §12 leave adoption to the lead.
The final commit settles the proposed rule's treatment of copy tails; it is not permission
to land a guard, change writers, adopt lazy hashing or accept the pointer exception.

**Section 3 box: not an unqualified PASS as written.** Its clauses map to these checks:

* (a): primary seal/version/extent at M:359, block-0 remainder at M:361, other sealed
  copies and count at M:375–385; positive and refusal tests at M:1072, M:1122, M:1145,
  M:1165 and M:1210.
* (b): inode/content hashes and padding at M:99, M:160, root at M:260, optional map at
  M:241–270, secondary accounting at M:234, pointers at M:135–160. Hash/field tests and
  mutation kills demonstrate the tested cases; they are not a proof over all geometries.
* (c): M:321 and M:397 probe the unmasked view. The copy/md regression, unaccounted-signature
  test and file-EOF control demonstrate the distinction. “Outside the tree's blocks” should
  mean outside the witnessed set, including its accounted metadata and copy slots.
* The non-ownership qualification is demonstrated by M:1085: unknown bytes in unaccounted
  block 100 do not prevent arming.

**Open wording counterexample:** N:100–102 unconditionally says the claim establishes a
free-map hash and agreement with reachability. M:241 deliberately accepts no map, and
M:885–890 tests that. A concrete 64-block legacy layout is primary 0, root inode 2,
directory 3, file inode 4, data 5, with superblock extension `[88,480)` all zero and block
1 unused. It has no map or map hash to verify. The walk acceptance is executed by the suite;
model allowance follows from its single-slot count, valid primary and absence of residual
signatures (source-derived, not separately executed). Say “the free map, when present”
and specify the legacy allocation guarantee. This is not a newly failing hash check.

The prior-art table remains present in N §9 with commits, dates, licences and comparison
limits, unchanged in this range. No new upstream behavior or borrowed code is introduced
here. I retain relay 947's accepted scope; I did not refetch its upstream repositories or
re-certify the deliberately unread standards. The new implementation/locking work still
owes the concurrency review in N §10.

## Executed and not executed

* `cargo test -p block-guard-logic-tests`: **98 passed**, including all 21 model tests;
  doc tests: 0. No failures or ignored tests.
* `python3 tools/block-guard-logic-tests/model-mutations.py`: **37/37 caught**, exit 0;
  tracked model source restored exactly.
* Exact hand-laid fixture emitted separately, inspected with the forced pure-Python backend;
  all seven digest comparisons passed. The corrupted-content inspector control confirmed
  the subprocess-assertion gap described above.
* Source comparison of audited writers and guard against fetched main; no guard edits.
* Not run: kernel builds, QEMU, hardware, writer readback/power-cut scenarios, mount/arming
  lifecycle tests, type-2/feature matrix, large-volume pointer-policy fixture or close gate.
  Those results are not inferred from host-test success.

Cleanup: removed the relay's throwaway review worktree, fixture emitter/images and mutation log; cleaned its Cargo build output and pruned worktrees. Only this RETURN is committed; pre-existing work was left alone.
