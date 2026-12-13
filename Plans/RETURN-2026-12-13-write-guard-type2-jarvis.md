<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 892: block write guard type-2 recognition

**Overall: FAIL.** Items **1, 2, 4, 5 PASS; 3, 6, 7 FAIL** under the checklist as written.
The feature-gated predicate and checksum checks are correct. The stronger disk-ownership and
permission-locality requirements fail through existing callers of the widened predicate.

Reviewed `claude/ot129-pq-2b-1a-r2` at exactly
`fd9e175b5e8b61a2cc0f60a1060c7412ea76c014`, against parent
`073c2d428a8ae773abe1b6ccccf4a0a506d34be8`.
The fetched branch tip was `5a40aa46f2a616dc28a6d6fe53ec0911dffe6e6c`; its later changes are not reviewed.
Scope: `kernel/src/drivers/block/write_guard_logic.rs`, its host tests, and relevant feature declarations
and callers needed to assess the seven checks. No mount validator was used as an oracle.
All source line numbers below refer to the named review commit.

Semantic search health check failed; used direct file reads.

## Checklist

1. **PASS — feature off preserves behavior for every input.**
   `kernel/src/drivers/block/write_guard_logic.rs:56` gates the new constant;
   `kernel/src/drivers/block/write_guard_logic.rs:168` gates the widening assignment.
   The ungated local at line 167 is the original `sb[12] == 1` predicate, and line 174 tests its negation.
   For a fixed-size byte array this extraction has no side effects or additional failure path.
   Substituting that predicate and removing the gated additions reproduces the entire parent file exactly,
   which establishes the all-input equivalence; finite tests alone would not establish it.
   The original 70 host tests also pass with the feature off.

2. **PASS — the direct recognizer adds exactly type 2, subject to the existing checks.**
   `kernel/src/drivers/block/write_guard_logic.rs:166` through line 181 still requires the exact magic,
   BLAKE3 seal, format version 1, block-size logarithm 12, nonzero block count and nonoverflowing size.
   The new disjunct at line 169 accepts only byte value 2. With the feature on, I checked all 256
   resealed type values: only 1 and 2 pass. With it off, only 1 passes.
   I also checked all 130,560 single-byte replacements of a sealed type-2 fixture, without resealing:
   every replacement is rejected, including changes to the seal itself and byte 12.
   Resealed bad magic/format/block size, zero/overflowing block count, and a volume exceeding the device
   are rejected. Device capacity is enforced by `kernel/src/drivers/block/write_guard_logic.rs:545`.
   This PASS concerns the guard's unchanged structural predicate, not proof of a live filesystem.

3. **FAIL — a surviving type-2 marker is sufficient; a genuine live volume is not established.**
   `kernel/src/drivers/block/write_guard_logic.rs:545` accepts each newly recognized copy;
   lines 550–563 accept a lone secondary and turn its size into a claim beginning at byte zero.
   **Concrete input A:** a 128 MiB, 512-byte-sector sparse disk, bytes zero except the ASCII string
   `used data; no live NeoFS metadata` at byte zero and `SB2(1000)` at 1 MiB (fixture defined below).
   There are no live trees or other volume metadata. This models retained secondary-superblock data
   after other contents were replaced. Parent and feature-off code return no claims. Feature-on code
   returns `NeoFs [0,4096000)` and allows `[0,512)`.
   A real old type-2 superblock retained at that location has the same provenance problem: the checksum
   cannot establish that its former volume is still the disk's current owner.
   **Concrete input B** below additionally demonstrates acceptance with a still-valid foreign GPT.
   Ordinary foreign magic or arbitrary damaged bytes do not newly pass the predicate: a complete sealed
   type-2 NeoFS-looking marker is necessary. The failure is the checklist's stronger exclusion of
   leftover markers and mixed disk contents, not discovery of a new checksum-free magic alias.
   The same ownership limitation existed for type 1; this commit makes type-2 instances newly eligible.

4. **PASS — byte 12 is covered by the checksum.**
   `kernel/src/drivers/block/write_guard_logic.rs:48` fixes the checksum start at 480;
   line 171 compares BLAKE3 of bytes `[0,480)` with bytes `[480,512)`; lines 145–146 implement the hash.
   Byte 12 is inside that covered range. Changing a sealed type-1 fixture's byte 12 to 2, without
   replacing the checksum, returns `None` even with the feature on. The single-byte sweep also checked
   every replacement of byte 12 in the type-2 fixture. Recomputing an unkeyed checksum is a different
   operation; this checksum provides damage detection, not ownership authentication.

5. **PASS — control exclusions and current product/bare-metal presets are unchanged.**
   `kernel/src/drivers/block/mod.rs:1054` still forbids the guard-off control with bare-metal mode,
   `product` or `fb-progress-console`; its image marker remains at line 1047.
   `tools/xtask/src/main.rs:10142` still refuses the bare-metal control feature, line 10169 handles
   qualified spellings, line 10182 scans images, and line 18219 applies the scan to bare-metal bundles.
   None of these implementations changed in this commit. The kernel manifest's only feature-definition
   change is the new boot-test feature at `kernel/Cargo.toml:1701`.
   I traversed the feature graph: `trust-store` is absent from all 13 named default/product/desktop/
   bare-metal feature closures, including `product` (`kernel/Cargo.toml:172`) and bare-metal mode
   (`kernel/Cargo.toml:2578`), and from the product image list at `tools/xtask/src/main.rs:9524`.
   The host declarations at `tools/block-guard-logic-tests/Cargo.toml:12` and
   `tools/xtask/Cargo.toml:21` are empty, opt-in features. The kernel feature at
   `kernel/Cargo.toml:2243` is reached by the explicit trust-store tests at lines 929 and 935.
   This is a finding about current presets, not a new prohibition on manually combining `trust-store`
   with other kernel features. Both xtask feature states compile in host checks.

6. **FAIL — independent tests exist, but do not cover every required case.**
   `tools/block-guard-logic-tests/src/lib.rs:8` mounts the guard directly, and lines 103–112 hand-lay
   the superblock. They do not import the mount code. Lines 461–475 cover resealed types 0, 2 and 3,
   a conditional expectation for both feature states, and one damaged type-2 byte (offset 20).
   However, the committed type-2 tests never call `judge` or `judge_with_partitions`; the disk fixtures
   at lines 494–495 and 600 still use type 1. There is no type-2 test for the byte-12 unsealed flip,
   all other byte positions, higher type values, resealed structural errors, or the newly reached disk
   interactions. **Concrete missing inputs:** A and B, and the outside-volume inputs C and D below.
   All 70 committed tests pass in both feature states while these inputs gain the disallowed permissions.
   My temporary probes establish those outcomes; they are not coverage supplied by the reviewed commit.

7. **FAIL — wider recognition can change table handling and enable permissions outside the volume.**
   The filtering arms themselves still only remove claims
   (`kernel/src/drivers/block/write_guard_logic.rs:617` and line 621), but a recognized primary bypasses
   table inspection entirely at lines 592–598. **Concrete input B:** 512 MiB, 512-byte sectors;
   a valid primary/backup GPT with 128 entries of 128 bytes, first usable LBA 34, last usable LBA
   1048542, primary array at LBA 2, backup array at LBA 1048543, backup header at LBA 1048575;
   one foreign-type entry spans LBAs `[2048,1048542]`. Put `SB2(1000)` at byte zero; retain both valid
   GPT copies and array CRCs. The foreign entry's type bytes are `a0` followed by 15 zero bytes.
   Parent/feature-off code reports `table=gpt`, no claims. Feature-on code reports `table=none`,
   claims `[0,4096000)`, and permits writes to the GPT header `[512,1024)` and the foreign partition's
   first sector `[1048576,1049088)`. A direct `read_table` call still recognizes the GPT.

   **Concrete input C:** a 512 MiB, 512-byte-sector zero-filled disk with `SB2(1000)` at byte zero and
   the valid 16 MiB provisioning log header at byte 268435456.
   Parent/feature-off code has no claims and reports `none-start-in-use`. Feature-on code recognizes
   the primary, bypasses the blank-start condition at `kernel/src/drivers/block/write_guard_logic.rs:606`,
   and additionally arms the separate sink `[268435456,285212672)`, beyond the NeoFS volume's end
   at 4096000. The sink carries its own valid marker; the new superblock recognition changes whether
   that other marker is permitted to arm.

   There is also an existing explicit additive partition rule: lines 509–515 arm the whole partition
   when the superblock size merely fits, and line 525 appends that claim.
   **Concrete input D:** the existing 4 GiB GPT oracle layout with a complete NeoFS-typed partition
   `[537919488,4293918720)`, containing only `SB2(1000)` at its start. Parent/feature-off
   `judge_with_partitions` returns no claims. Feature-on code arms that entire partition, including
   `[542015488,542016000)` immediately beyond the superblock's claimed volume.
   It still refuses bytes beyond the partition and GPT metadata on this partition path.
   These are pre-existing caller policies newly reachable for type 2, rather than new table-parsing code.

## Fixtures and execution

`SB2(n)` is 512 zero-initialized bytes with `NEOFSv1\0` at `[0,8)`, little-endian u16 value 1 at
`[8,10)`, little-endian u16 value 12 at `[10,12)`, byte 12 equal to 2, little-endian u64 `n` at
`[16,24)`, and BLAKE3 of `[0,480)` stored in `[480,512)`. Hashes in the extra byte oracle were
computed with `blake3::hash`, independently of mount code. GPT input B used the committed hand-laid
`put_gpt` helper (`tools/block-guard-logic-tests/src/lib.rs:119`); D used the existing partition oracle
(`tools/block-guard-logic-tests/src/partition_guard_tests.rs:29`).

I ran:

- `git fetch origin`, read the standing dispatch and relay 892 queue line, and inspected the exact
  commit/parent diffs and complete guard file.
- In the exact-commit checkout, `cargo test -p block-guard-logic-tests --no-default-features
  --target-dir .relay892-target`: **70 passed**.
- The same command with `--features trust-store`: **70 passed**.
- Five temporary `relay892` host probes in each feature state, selected with
  `cargo test -p block-guard-logic-tests --no-default-features --target-dir .relay892-target
  [--features trust-store] relay892 -- --nocapture`: **5 passed per state**, asserting and printing
  the before/after behavior described above. They compiled the exact parent guard beside the new
  guard, checked all 256 types and all 130,560 single-byte replacements per state, and exercised A–D.
  A passing probe means its asserted observation was reproduced, including the checklist failures.
- `cargo check -p xtask --no-default-features --target-dir .relay892-target`, and the same with
  `--features trust-store`: **both passed**.
- Python source-equivalence and TOML feature-closure checks described in items 1 and 5: **passed**.

I did not run a kernel build, QEMU, hardware writes, a full xtask test suite or a close gate.
No results from the seat's report are presented as my runs. Temporary test additions are not part of this RETURN.

## Standing-dispatch prior-art check

**PASS for this scope.** The dated, licensed survey is present at
`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:532`; the pitfall applicability table is at
`Plans/RETURN-2026-12-07-seat-q-pq-2b-1a-kernel-private-store.md:134`.
The in-scope change introduces no locking, atomics, waits, allocation or new checksum algorithm.
I checked the relevant survey principles against the upstream
[ext4 feature-version rules](https://docs.kernel.org/filesystems/ext4/super.html) and
[RedoxFS header validation](https://raw.githubusercontent.com/redox-os/redoxfs/master/src/header.rs):
unknown incompatible features are refused and RedoxFS requires an equal version, respectively.
Those principles do not prove disk ownership or address the caller interactions above.

Cleanup: removed `.relay892-review` and its temporary probes, cleaned its `.relay892-target` with Cargo, and pruned worktree registrations; existing files and checkouts were left alone.
