<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 878 — OT-129 2b.1a revision 2, Janus

**OPEN.** The two requested access-control fixes and atomic first publication are present. The power-cut
scenario's fixture is missing from Git, so its new host test fails on a clean checkout and the scenario's
`include_bytes!` cannot compile. Two narrower documentation promises also need correction: the residual
visibility inventory and unconditional cleanup after a no-space failure. No userland record-access bypass
was found in the inspected paths.

Reviewed `claude/ot129-pq-2b-1a-r2` at **`99e03977f`**, specifically this round's commits `34e1cfc0c`,
`61fb1051a`, and `99e03977f`. Earlier rungs and the interleaved sequence-floor commits are not re-approved
here. References below are at that exact head. The RETURN branch starts from `origin/main` at `f4be31b8d`;
only this RETURN is committed.

## 1. Visibility contract — OPEN for the inventory; access-control changes CLOSED

The corrected boundary is explicit at `docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:301`: kernel ownership
against running userland, without secrecy or physical-disk protection. The universal older-reader claim is
withdrawn at line 313, with the older inspector's extraction behavior stated at line 319. The interrupted
first-publication exception for an older kernel remains disclosed at line 63; the older-kernel row at line
317 must be read with that exception and the completed-install rule.

The two requested changes hold:

- Root listings filter both reserved names regardless of kind, and private kind everywhere:
  `kernel/src/fs/neofs/dir_ops_logic.rs:127`, called by `kernel/src/fs/neofs/inode.rs:2178` and line 2467.
  Skipping advances the physical cursor and terminates normally. Ordinary nested namesakes remain visible.
- Private destination checks precede occupancy errors in `mkdir_at` and rename:
  `kernel/src/fs/neofs/inode/dir_ops.rs:145` and line 302. The same check covers regular creation, bulk
  creation and installer directory creation at `kernel/src/fs/neofs/inode.rs:447`, line 542 and line 741.
  These produce `KernelPrivate`, mapped to `EPERM` by `kernel/src/arch/x86_64/syscall.rs:8451`.

I traced normalized lookup/open/model access through `kernel/src/fs/neofs/mount.rs:141` and the name/kind
checks at `kernel/src/fs/neofs/inode.rs:382`; directory traversal checks private entries at line 1378.
Unlink/stat reject name and resolved kind (`kernel/src/fs/neofs/inode/dir_ops.rs:185`, line 205, line 382,
line 395); rename checks both names and moved kind (line 260, line 295). Moving a containing directory
preserves the child's private kind. A directory containing it remains nonempty. No supported hard-link
creation path was found; duplicate block ownership is rejected by `kernel/src/fs/neofs/alloc_logic.rs:190`.
Symlink kind is unsupported (`kernel/src/fs/neofs/format.rs:91`). Ordinary file/model byte operations and
handle derivation/grant require an obtainable inode/handle; these paths return no private inode. The kind's
internal regular-file representation (`kernel/src/fs/neofs/format.rs:112`) does not supply another lookup
or transfer route. Read attempts on a directory are type-refused (`kernel/src/fs/mod.rs:520`).

**Remaining inventory gap, concrete running-system sequence:** open `/neofs` for directory reading; let the
kernel complete a trust replacement without any ordinary namespace change; read another entry through that
same handle. Private publication rewrites the root (`kernel/src/fs/neofs/inode.rs:1269`, line 1531, line
1993); the handle still holds its previous generation (`kernel/src/fs/mod.rs:370`). The next listing fails
`ESTALE`, through `kernel/src/fs/mod.rs:770`, line 438 and `kernel/src/arch/x86_64/syscall.rs:8436`.
Reopening gets a current listing. The table at
`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:324` mentions sync latency but omits this observable error
and required retry/reopen. This is permitted metadata visibility, not record disclosure; say so explicitly.

The by-kind fixture has another permitted observation worth including: for a directory holding only a
disguised private child, listing is empty while `stat_at(parent, directory)` reports one entry and nonempty
(`kernel/src/fs/neofs/inode/dir_ops.rs:402`, line 667); unlinking that directory returns nonempty (line 217).
The nonempty consequence is already acknowledged in THINK at line 179, but the stat result is not in 12.1's
inventory. Production creates the copies only at the root. Finally, line 328's 88 blocks describes the two
live payload trees, not peak consumption during CoW replacement, deferred reuse, or directory/free-map
publication. Qualify that bound rather than treating it as total allocation headroom.

## 2. Lost-copy claim — CLOSED

The false availability promise is withdrawn at
`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:344`. Two copies protect interrupted replacement of the
noncurrent record; they do not make either file's on-media damage independently recoverable. Mount checks
private content like other non-model content (`kernel/src/fs/neofs/mount.rs:563`, line 582), before record
selection. The scenario changes a byte and requires mount failure for current and previous copies
(`kernel/src/test_harness.rs:1390`). I checked that code, not a new QEMU execution of those legs. The note
accurately preserves NeoFS's existing integrity policy and states installer recovery.

## 3. First creation and install order — OPEN for failure cleanup; atomic publication CLOSED

`private_put` allocates and writes content, pointers and a zero-rights private inode before adding the name
to a local directory plan (`kernel/src/fs/neofs/inode.rs:1200`, line 1211, line 1249). There is one publication
at line 1269 and a mount sync at line 1271; the previous empty-object commit is gone. A cut can expose no
name or a complete old/new object, subject to the device assumptions in item 5. Ordinary squatters are
refused by `resolve_private` (line 1118), and publication compares the existing private entry (line 1243).
The install rule is explicit at `docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:381`: write and sync the
same first record to A and B before bootability, only on a fresh installation (line 394). Installer wiring
is honestly deferred to 2b.3 (line 599).

**Concrete failure of the additional no-space promise at THINK line 378:** on a writable volume with the
names absent, root capacity available, and only two allocatable blocks left, call `trust_replace` with the
10,323-byte first record. It requires three data blocks. `private_put` calls `allocate_file_block_layout`
with `?` before obtaining a reservation list (`kernel/src/fs/neofs/inode.rs:1201`). `reserve_blocks` takes
the two blocks, then returns no-space on the third, dropping its vector without releasing those blocks
(line 1838, called at line 1862). No name is published, but the in-memory reservations are not returned.
A later directory-publication allocation failure also escapes without releasing the private allocation
(line 1269). The shared helper explicitly documents both exclusions at line 1474: they leak until a sweep.

This is an inherited allocator limit reached by the new writer, not a request to re-review the allocator.
Either narrow the new unconditional cleanup sentence to the failures actually rolled back, with the
existing recovery limit stated, or supply rollback for the promised cases. Atomic first-name publication
itself closes the original empty-record objection.

## 4. Kill switch — CLOSED for the stated dev-profile evidence

The method in `docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:517` supports the revised claim: compare
feature-off builds before the rung and at this head with the same build identifier, compare loaded
sections, then resolve every differing data word through its relocation to a panic location. That can
establish identical `.text`/`.rodata` and data differences confined to panic line numbers; merely counting
changed words would not. Restoring the ordinary function bodies and adding cfg-gated checks is consistent
with the `34e1cfc0c` diff. The optional dependency and model-device module are gated as well
(`kernel/Cargo.toml:75`, line 935; `kernel/src/drivers/block/mod.rs:16`).

The section sizes and 569 resolved words at THINK line 526 are **the seat's reported comparison**, not a
binary comparison I reran. The dev-only limitation is explicit at line 550; release-profile identity and
whole-ELF identity, including debug data, are not established. The proposed future diagnosis intentionally
changes feature-off behavior (line 422). This closes the revised, qualified bar, not literal identity of
every kernel-image byte in every profile.

## 5. Real-write power cuts — OPEN: required fixture is absent from the commit

**Reproduction from a clean checkout of `99e03977f`:** run
`cargo test -p signed-manifest-tests --locked --offline the_kernel_scenarios_chain_is_this_chain`.
It fails at `tools/signed-manifest-tests/src/trust.rs:1238` with `fixtures/trust-chain-9.bin: No such file
or directory`. `git ls-tree` lists only `ed25519.txt` and `make-fixtures.sh` under that fixture directory.
The new kernel scenario embeds the missing file at `kernel/src/test_harness.rs:1187`, so building that
scenario also requires an absent compile-time input. `.gitignore:7` ignores `*.bin`. No normal build/xtask
generation step references this fixture; the only writer found is the explicit host-test regeneration
option at `tools/signed-manifest-tests/src/trust.rs:1234`.

I then ran that single test with `NEO_WRITE_FIXTURES=1` in the disposable checkout: it passed, including
the largest-record construction. That identifies a missing delivery artifact, rather than a fixture
signing failure. Commit the fixture with an appropriate ignore exception/explicit add, or make deterministic
generation part of the normal dependency path. A manually prepared checkout does not close this failure.

The scenario's implementation otherwise meets the requested composition: real record transitions
(`kernel/src/test_harness.rs:1209`), real `trust_replace` (line 1266), fresh read-only mount and both copy
reads followed by the record's `select` (line 1248). It compares whole decoded records, not just generation,
and rejects an unreadable volume/copy or any third record (line 1333). Both first creations, first replace,
growth and shrink are swept; the condition at line 1312 sweeps writes 1, 2, 3, 4 and 11, with the other six
written whole. All eleven are available only through the manual feature.

The model correctly separates completed-flush sectors from pending writes
(`kernel/src/drivers/block/cut_device.rs:80`, line 282), errors the cut event and later operations (line
236), and constructs no-pending, half-cut-write, whole-cut-write and two subset views (line 149). An
interrupted flush has no cut-write payload; its pending writes are treated through the views of surrounding
write events and subset draws. Deduplicating the unchanged durable view by completed-flush count is valid
(`kernel/src/test_harness.rs:1327`).

These are adequate representative fault classes for this regression under whole-sector writes, truthful
completed flushes and no collateral damage. They are **not exhaustive enumeration of arbitrary sector
subsets/orders**: two deterministic subset draws and one half-write prefix do not prove that universal
claim. The ordinary commit barrier flushes CoW trees before any superblock publication and defers reuse
until all copies are durable (`kernel/src/fs/neofs/commit_logic.rs:7`, line 68). Combined with replacing the
noncurrent copy and checksummed mount selection (`kernel/src/fs/neofs/mount.rs:495`), that explains why the
modeled operation exposes old or new, rather than a hybrid record. I found no concrete third-record state
under those assumptions; this is source reasoning, not an independently executed cut sweep.

The limits at `docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:459`, line 475 and line 485 are honest:
model device; five of eleven writes swept in the gate; an earlier incomplete larger sweep; no completed
manual full sweep, no real virtio write test, and no post-cut read-write continuation. The 730 cuts/2,150
states are the seat's reported run. The missing tracked input prevents reproducing that run as delivered.

## 6. Deliberate test/resource changes — CLOSED

The inventory widens its allowed dependents by one and adds enforcement, rather than only a statement:
`tools/signed-manifest-tests/src/inventory.rs:168` requires the exact dependent set, an optional kernel
dependency and exactly one direct `dep:` enabling feature. The kernel declaration and feature agree
(`kernel/Cargo.toml:75`, line 935). My manifest traversal found only `neo-test-trust-store-cut` and its
manual `-all` wrapper reach the dependency; defaults do not. The targeted inventory test passed. This is
acceptable for the present graph; the textual guard is not a general future Cargo feature-closure proof.

The 64 MiB floor is selected only for the new in-memory scenario, or the already covered installer
(`kernel/src/mm/heap.rs:55`). It does not change other configurations' policy. The scenario-specific 1,500 s
timeout (`tools/xtask/src/main.rs:3658`) supplies runtime headroom for a new scenario without changing its
old/new oracle or other scenarios. Neither resource allowance weakens a product limit. The reduced sweep
coverage is a separate disclosed limit in item 5; increasing heap or timeout does not establish the missing
full sweep. The fixture delivery failure remains OPEN there.

## 7. Unbuilt proposals — CLOSED as design opinions only

**Superblock type version 2:** support the direction in
`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:404`. A checksum-valid unsupported version gives a forward
reader a useful incompatibility diagnosis before interpreting unknown inode kinds. Type 2 from formatting,
all copies initialized before publication, and refusal to create trust objects on type 1 make fresh-install
ownership mechanical. Keep checksum validation ahead of that diagnosis, specify mixed supported/unsupported/
damaged-copy precedence, and never turn incompatibility into automatic formatting. A valid newer header
does not certify that the rest of the volume is undamaged. Already-built readers cannot gain the new
message, and the feature-off diagnosis must be an explicit exception to the current equality bar. This
remains a proposal, correctly labeled at line 428, not an implemented acceptance check.

**Root-authoritative epoch:** support equality of manifest epoch to its authenticated root, and a stored
floor determined by the committed root (`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:564`). This removes
the release signer's ability to set an arbitrary permanent epoch floor. Apply equality to initial record
creation and decoded-record validation as well as admission and mark-good. Pending rotations must not
raise the committed floor before good; promotion must update root and epoch atomically. Check above/below
root refusals, same-epoch rotation, an epoch-raising rotation through trial/good, and cuts around promotion.
No poisoned-record migration is promised (line 577), and implementation is explicitly deferred (line 590).
This opinion does not re-review or approve the earlier verifier/record rung.

## 8. Prior art — CLOSED

`docs/THINK-2026-12-07-ot129-2b1a-trust-object.md:494` supplies six named files, licenses, read date,
content-hash prefixes, the chosen principles and reasons for independent implementation. I fetched all six
named upstream files; their SHA-256 prefixes match the table. The documentation date is supplied; missing
upstream commit dates are disclosed rather than invented.

The namespace distinction holds for the internal objects being compared:
[ext4's special-inode documentation](https://raw.githubusercontent.com/torvalds/linux/master/Documentation/filesystems/ext4/special_inodes.rst)
describes internal inodes referenced outside the ordinary directory hierarchy;
[OpenZFS's DMU header](https://raw.githubusercontent.com/openzfs/zfs/master/include/sys/dmu.h)
defines the MOS directory object at fixed object number 1. Neither establishes a precedent for NeoFS's
name-and-kind filtering within the user namespace. Do not extend the ext4 observation to every reserved
inode: its root directory is visibly inode 2. The survey acknowledges this alternative rather than claiming
the implementations use NeoFS's mechanism.

[ext4's incompatibility fields](https://raw.githubusercontent.com/torvalds/linux/master/Documentation/filesystems/ext4/super.rst),
[littlefs's version layout](https://raw.githubusercontent.com/littlefs-project/littlefs/master/SPEC.md), and
[RedoxFS's header validation](https://raw.githubusercontent.com/redox-os/redoxfs/master/src/header.rs)
support the stated version comparisons. The
[TF-M ITS design](https://raw.githubusercontent.com/TrustedFirmware-M/trusted-firmware-m/main/docs/design_docs/services/tfm_its_service.rst)
supports the distinct storage-owner comparison; rollback-counter storage is discussed there as a future
design question, not proof of rollback protection supplied by ITS itself. The note claims principle-only
use and no copied implementation; the reviewed changes introduce no upstream source copy.

## Checks and limits

- Ran the directory-logic suite: **16 passed**, including the revised listing rule and existing cut model.
- Ran the dependency-inventory test: **1 passed**.
- Ran the new fixture consistency test on the clean checkout: **failed, missing fixture**. Ran the same test
  with its explicit regeneration option in the disposable checkout: **1 passed**. The latter does not repair Git.
- Read the three requested commit diffs, relevant enforcement/commit/model paths, section 12, and relay 827's
  earlier RETURN; checked current feature reachability and upstream prior-art hashes.
- The semantic-search service was unavailable; used direct source reads.
- Did not build a kernel, run QEMU, compare kernel ELFs, run the close-gate/full tier, or complete either
  real-writer cut sweep. Seat-reported runs above are attributed accordingly.

Cleanup: removed `.relay878-review`, its generated fixture and `target/relay878` build output; pruned worktree metadata; created no build output outside this worker folder.
