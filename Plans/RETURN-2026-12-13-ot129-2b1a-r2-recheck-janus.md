<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 891 — OT-129 2b.1a r2 re-check, Janus

**CLOSED on all seven requested items.** Reviewed `fd9e175b5` and the run-table commit
`5a40aa46f`, at exact head `5a40aa46f2a616dc28a6d6fe53ec0911dffe6e6c` of
`claude/ot129-pq-2b-1a-r2`, in `99e03977f..5a40aa46f`. No re-review of
`08b6993ba` or `073c2d428`, and no review of the block write guard's changed lines
(relay 892). This RETURN starts from `origin/main` at `b14173eac`; only this file is committed.
All references below are relative to the reviewed head.

## (5) Fixture delivery and clean-checkout reproduction — CLOSED

`.gitignore:11` explicitly excepts `tools/signed-manifest-tests/fixtures/trust-chain-9.bin`;
`git ls-files` confirms that exact fixture is tracked. The host test at
`tools/signed-manifest-tests/src/trust.rs:1320` builds root 1 and rotations 2 through 9
using the record tests' signing helpers, compares every fixture byte to that chain
(line 1333), and constructs the largest record (line 1337). The scenario embeds the
fixture at `kernel/src/test_harness.rs:1189`.

In a fresh detached worktree of the exact commit, without fixture generation or copied
untracked inputs, I ran:

- `cargo test -p signed-manifest-tests --locked --offline the_kernel_scenarios_chain_is_this_chain`:
  **1 passed**.
- From `kernel/`, `cargo build -Zjson-target-spec --locked --offline --features neo-test-trust-store-cut`:
  **passed**, including linking the scenario kernel; 13 dead-code warnings.

The initial build invocation without `-Zjson-target-spec` was rejected by Cargo; the
corrected invocation above passed. This independently checks clean Git delivery using
a fresh registered worktree rather than a separate clone, as the dispatch requires.
The seat separately reports its clean-clone test and build at
`Plans/RETURN-2026-12-07-seat-q-pq-2b-1a-kernel-private-store.md:278`.

## (1) Visibility inventory — CLOSED

`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:329` now gives the complete
open-root-handle, private replacement, next-read `ESTALE`, reopen sequence, explicitly
permitting its timing visibility. Line 330 gives the disguised private child's empty
listing versus `stat_at` count of one and nonempty removal result, explicitly permitting
the count. Line 328 qualifies 88 blocks as the two live trees, excluding CoW peak,
deferred reuse and directory/free-map publication. These close the inventory objections;
they do not claim secrecy for metadata.

## (3) Failed-create reservation cleanup — CLOSED

The failure row at `docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:380`
now distinguishes rollback after completed allocation and before publication from
partial-allocation and directory-publication failures. The latter retain reservations
until remount or sweep. This matches `kernel/src/fs/neofs/inode.rs:1210` (allocation
escapes with `?`), line 1212 and line 1234 (`or_release`), line 1274 (planning failure
release), and line 1278 (publication escapes without that release). The shared helper's
explicit exclusions remain at line 1483. The prior unconditional promise is removed;
this is a documentation closure, not newly implemented allocator rollback.

## (4) Type version, diagnosis, precedence and preservation — CLOSED

`kernel/src/fs/neofs/format.rs:183` checks magic, line 186 checks the checksum,
then line 193 diagnoses a higher format version or a higher type version in the known
format as `NewerFormat`. Known fixed fields are validated afterward. Thus a changed
version byte without a matching checksum remains damage. A whole newer header does
not certify the rest of the filesystem.

`kernel/src/fs/neofs/mount.rs:478` scans all copies and validates known candidates'
trees; line 500 selects the highest known valid generation. Only when none succeeds
does line 518 choose `NewerFormat` if any whole newer copy was seen, otherwise
`NoValidSuperblock`. The six asserted cases at `kernel/src/test_harness.rs:1497` are:
all known; one known/two newer; one known/two damaged; all newer; one newer/two damaged;
and a checksum-damaged newer header/two damaged. The first three mount, the next two
report newer, the last reports no valid superblock. Tree validity is part of “known
whole,” as the specification expressly says at `docs/specs/neofs-format.md:102`.

The boot probe propagates newer results across whole devices and partitions at
`kernel/src/fs/mod.rs:1253` and line 1299; boot emits the requested installed-by-newer-
release message at line 1670. Selection fails before mount state creation
(`kernel/src/fs/neofs/mount.rs:89`); these read/error paths do not write, repair or
format the rejected disk. The no-repair rule and explicit installer distinction are
stated at `docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:420` and
`docs/specs/neofs-format.md:106`.

Type 2 means the volume may hold kind 4, rather than asserting that a record already
exists (`docs/specs/neofs-format.md:89`). With the feature, the parser retains byte 12
(`kernel/src/fs/neofs/format.rs:235`), mount transfers the selected superblock into
state (`mount.rs:90`), and the serializer writes that retained value (`format.rs:366`).
Publication/free-map writes pass that same metadata superblock (`inode.rs:2110`,
line 2127); their shared serializers are at line 3926 and line 3951.
`private_put` rejects a non-type-2 volume before allocation (`inode.rs:1185`).

**No production in-place type-1 upgrade, and no type-2-to-type-1 writeback path was
found.** The sole explicit type-version assignment under NeoFS is the test-only
copy-rewriting helper (`kernel/src/fs/neofs/mod.rs:92`). Without the feature, type 2
cannot mount, so the feature-off serializer's constant 1 cannot downgrade it. Fresh
formatting can select type 2; installer wiring remains explicitly deferred to 2b.3
(THINK line 466).

## (6) Independent hand-laid bytes — CLOSED

`tools/neofs-mkfs/src/format.rs:2564` constructs both headers directly from literal
field bytes and zero padding, then calls BLAKE3 directly at line 2583. It does not
call the writer to produce the oracle. Line 2604 compares the writer with each oracle;
line 2609 restricts their differences to byte 12 and checksum bytes 480–511. The
worked layout is independently readable at `docs/specs/neofs-format.md:109`.
I ran `cargo test -p neofs-mkfs --locked --offline hand_laid_superblock_at_each_type_version`:
**1 passed**.

## (7) Four legs detect removal of their behavior — CLOSED by assertion review

The disks for all three scenarios are actually made at type 2
(`tools/xtask/src/main.rs:21919`). I traced these concrete counterfactual failures:

- Type 1/new kernel: removing type-1 mount support stops at
  `kernel/src/test_harness.rs:1446`; removing the private-write refusal violates the
  exact `UnsupportedType` and absence assertions at line 1453, with cold readback at line 1463.
- Type 2/new kernel: removing type-2 read/write support fails the real uncut write
  or exact decoded-record readback at `kernel/src/test_harness.rs:1300` and line 1305.
- Type 2/feature-off kernel: removing the diagnosis/pass-through fails the outcome
  assertion at `kernel/src/test_harness.rs:5479`; removing only the boot message is
  caught by `tools/xtask/src/main.rs:25698`, which also forbids the old no-valid-superblock message.
  Its feature enables `neo-test` and `boot-neofs`, not `trust-store`
  (`kernel/Cargo.toml:1701`).
- Damaged superblock: removing checksum rejection, or checking the newer version
  before the checksum, fails the exact `InvalidSuperblock` expectations for body,
  checksum and type-byte damage at `kernel/src/test_harness.rs:5484` and line 5499.

These are source-level counterfactual checks, not mutation runs I executed. The seat's
runtime passes are recorded at
`Plans/RETURN-2026-12-07-seat-q-pq-2b-1a-kernel-private-store.md:268` through line 270;
I did not independently run QEMU (the executable is unavailable).

## (8) Kill-switch exception — CLOSED

The exception is precise enough. THINK at
`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:434` names the ungated error,
parser branch, mount/probe propagation and boot message; line 444 explicitly withdraws
byte identity at this head and line 445 explicitly says it was not re-measured.
The seat's RETURN repeats both points at
`Plans/RETURN-2026-12-07-seat-q-pq-2b-1a-kernel-private-store.md:256`.
This permits the intentional feature-off diagnosis change; it supplies no new binary
size/identity measurement. The earlier dev-profile evidence remains historical.

## Scope and remaining limits

The prior-art survey remains present with six files, licences, read date, hash prefixes,
principles and independent-implementation rationale at
`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:532`. Its source claims are unchanged
from relay 878's verified survey; I did not re-fetch upstream sources for this narrow
re-check. No new copied implementation appears in the reviewed diff.

Semantic-search service unavailable; used direct file reads. No close-gate, full tier,
new runtime cut sweep, ELF comparison or block-guard review was performed. The seat's
525-second cut run and other run-table results remain attributed to the seat.

Cleanup: ran `cargo clean` in `.relay891-review`, removed that throwaway worktree and its build output, and pruned worktree metadata; created no build output outside this worker folder.
