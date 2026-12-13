<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-129 rung 2b.1a, the kernel-private store for the trust record (Seat Q)

Branch `claude/ot129-pq-2b-1a`, stacked on PR #115's head `361d08921` (which is on `main` at `8ee15d4b2`).
Branch-only under landing mode: no PR, no CI run. The plan is section 4.2 of
`docs/THINK-2026-12-06-ot129-2b-signed-admission.md` on `claude/ot129-pq-2b-think`.

**Why this base.** The mechanism does not depend on the record's bytes, so it needs none of the OT-129 stack. It
changes `kernel/src/fs/neofs/inode.rs`, which #115 also changes, so it sits on #115's head. When #115 lands it
re-stacks onto `main`.

## The finding: NeoFS can refuse at the resolved object

The plan's open question was whether NeoFS can refuse userland at the object and not only at the path. It can, so
the fallback (a sealed region outside the filesystem) is not needed and decision 3(e) stands as worded.

What was already there, below the syscall layer (read on `main` at `adeebf470`):
- every directory entry and every inode carries a **kind** (`format.rs`); NeoFS has no hard links and no symlinks,
  so an object has one name;
- an inode's rights come from the inode, by kind, and the VFS open refuses what they don't cover; no capability is
  consulted there;
- `unlink_at` already refuses any kind but a regular file and a directory;
- NeoFS already pins two root names against unlink and rename, inside its own directory operations.

## What is built, behind the new kernel feature `trust-store`

| Piece | Where |
|---|---|
| A new inode kind, `KernelPrivate`, on-disk value 4. Laid out as a regular file; its inode's rights are 0 | `fs/neofs/format.rs`, `docs/specs/neofs-format.md` |
| The pure rule: the two names `.neotrust.a` and `.neotrust.b` at the root, and any object of the kind under any name, are refused to userland. No capability is an argument | `fs/neofs/dir_ops_logic.rs` (`is_kernel_private`, `refused_to_userland`, `path_refused_to_userland`); host test in `tools/neofs-dir-ops-logic-tests` |
| The refusal, in NeoFS, at every way in: `resolve_path` (open in any mode, a model load, anything by path; checked on the name before the lookup and on each entry's kind during it), the three create paths, `mkdir_at`, `unlink_at`, `rename_at` (both names, and the moved entry's kind), `stat_at`, a walk through one as if it were a folder. `readdir` passes over it | `fs/neofs/inode.rs`, `fs/neofs/inode/dir_ops.rs` |
| `EPERM` for all of them | `NeoFsError::KernelPrivate` → `VfsError::KernelPrivate` → `EPERM` |
| The kernel's own access: `NeoFs::trust_read(copy)` and `NeoFs::trust_replace(copy, bytes)`. The replace is one copy-on-write commit (the existing `commit_regular_replace`) and then the mount's fsync; the copy is created on its first write | `fs/neofs/inode.rs`, `fs/neofs/mount.rs` |

No VFS inode is ever made for a kernel-private object: the lookup refuses before one is built. So write, read,
truncate and fsync, which need a handle, have nothing to act on.

**No new lock, and no change to the lock order.** The checks are inside the read phases the operations already
have. `trust_replace` calls three existing functions in turn, each taking `entries` as it already does.

## The scenario: `trust_store_private`

Kernel feature `neo-test-trust-store` (which turns on `trust-store` and `system-store`), userland feature
`trust-store-test`. Local runs: 5 of 5 on the first attempt, about 8 s each.

1. Both copies read as absent.
2. The kernel writes copy A (30,409 bytes) and reads it back. A test hook also makes two kernel-private objects
   under **ordinary** names: `/neofs/disguised` and `/neofs/deep/disguised`.
3. neo-init first checks that it holds `SystemStore`, then runs the legs. A worker that holds nothing (it inherits
   a `/neofs` scope, as Files does) runs the same legs. The legs are one function, `libneo::trust_store_test::run`.
4. The kernel finds copy A byte for byte as written, copy B still absent, and the disguised objects unchanged.
5. The kernel writes copy B at the largest record's size (171,011) and replaces copy A with the smallest
   (10,323); each reads back.
6. A second, read-only mount of the same device (its validation of the volume included) reads both from the disk.
7. **Host cross-check, by two readers that share no code with the kernel:** `tools/neofs-inspect.py` and
   `neofs-mkfs verify` take the disk. Both copies are `KernelPrivate`, sizes and content hashes right, the
   extracted bytes equal the scenario's, the free map and root hash match. xtask then reads the raw disk and
   requires byte 56 to be `04` in every directory entry that has either name.

**The legs, each expecting `EPERM`, for each of the two callers:**

| Legs | Operation |
|---|---|
| 10 to 17 | `open` of copy A for read, for write, with create, as a directory scope; of copy B (absent) for read and with create; of a path written beneath each |
| 18, 19 | a model load of each |
| 20 to 25 | `stat_at`, `mkdir_at`, `unlink_at` of each |
| 26 to 28 | `rename_at` out of each name: within the root, into a folder |
| 29 to 31 | `rename_at` into each name: from the root, and from a folder's file that has the same name |
| 40 to 43 | the root's listing names neither copy and still names `hello.txt` and the caller's own file |
| 60 to 72 | the same operations on the two disguised objects: thirteen refusals that can only be the kind's, since no name there is reserved |
| 74, 75 | neither listing names a disguised object |
| 76 to 79 | the folder holding one can't be removed (not empty); it can be renamed, and the object is then refused under the new path |

Positive controls in the same run: an ordinary file and folder are created, stat'd, renamed and removed, and
`.neotrust.a` **beneath a folder** is an ordinary name that is created and removed.

**Copy B does not exist while the legs run**, and both names answer the same, so a refusal says nothing about
what exists.

**Revert-check, run by hand:** `NEO_TEST_EXTRA_FEATURES=neo-test-trust-store-control` makes NeoFS refuse nothing
as kernel-private. neo-init then exits at leg 10 (the first refusal is not `EPERM`). The run also ends in the
frame audit's panic, because neo-init left without draining; the leg is the result.

## Two things the scenario found

1. **Create over a disguised object answered `EINVAL`, not `EPERM`** (leg 62; and leg 63, a path beneath one).
   The open-with-create path goes straight to NeoFS's create, which reported "name taken" or "not a directory".
   Nothing was reachable, but the answer was not the rule's. Fixed: the create path and the walk through a
   directory chain refuse by kind too.
2. **The frame audit after neo-init exits found one or two frames still in use** in three runs, when the callers
   exited straight after their file operations. With a drain (`sys_fsync`) before neo-init exits it finds none
   (five runs). A drain can't return leaked frames, so they were held by writes not yet on the disk. **Traced since**
   (`Plans/NOTE-2026-12-13-frame-audit-and-writeback.md`): they are virtio-blk's DMA buffers for writeback
   requests still in flight, one to three frames, returned when the request ends. Not a leak. If you want that run down, it is a question about the audit and pending writeback, not
   about this rung; `mount_authority` and `arthur_store_gate` don't see it.

## Limits, stated

- **This is the path and handle surface.** A holder of the `Installer` capability writes whole disks, and whoever
  has the disk can change any byte. The plan says so (4.6, the "no readable record" row); nothing here changes it.
- **`mkdir_at` or a rename onto the name of a disguised object** answers "exists", not `EPERM`: it reveals that the
  name is taken and reaches nothing. Only a test hook can put a kernel-private object under a name that is not
  reserved, so this is a property of the test's fixture, not of the record.
- **A second mount of the same device** goes through the same NeoFS code and refuses the same way. I did not add a
  leg for it; `mount_authority` shows the mount itself works.
- **Syscalls that take a path or a directory handle and a name**, as I found them in `syscall.rs`: `open` (every
  flag), the model load, `mkdir_at`, `unlink_at`, `rename_at`, `stat_at`, `readdir`. Each has a leg. Spawn takes a
  module name, not a path. Mount and unmount take a directory handle and a name in the VFS mount table, need the
  `MountAuthority`, and act on mount points, not on NeoFS entries: a mount point given one of the two names would
  shadow that path for userland and reach nothing, because the kernel reads the record through the volume and
  not through a path. No leg covers that. If there is another I did not find, it reaches NeoFS through `resolve_path` or the
  directory operations, where the refusal is.

## Kill-switch

With `trust-store` off: the kind does not exist in the enum, `from_disk(4)` is `UnsupportedType` as before, no
name is reserved, no check is compiled, and the kernel's two functions are absent. `create_regular` became a thin
call to a function that takes the kind and the rights; `commit_regular_replace` now passes the record's own kind
to the directory entry instead of the literal `Regular` (its only caller checks the inode is regular first).

Evidence that the feature-off kernel behaves as before: `neofs_dir_ops`, `arthur_store_gate` and `mount_authority`
pass locally on this branch (none turns the feature on), and kernel clippy is clean with the feature off and on.
No image turns `trust-store` on; rung 2b.3 does. **Not shown:** bit-for-bit equality of a feature-off kernel with
the previous one. Source lines moved, so panic locations differ, and I did not attempt it.

## Format compatibility

- A kernel without `trust-store` cannot read a directory that holds a kind-4 entry. The record is in the volume
  root, so such a kernel cannot use that volume. This is acceptable only because the first record is written by a
  fresh install (2b.3), after which every kernel on the device knows the kind.
- Host readers of NeoFS images that had to learn the kind: `tools/neofs-mkfs` (its `verify`) and
  `tools/neofs-inspect.py`. The image builder never writes one. I found no other reader.

## Prior-art rules

- **Concurrency pitfall bank** (`docs/concurrency-pitfalls.md`). The change adds no lock, no cross-CPU path, no
  atomic and no wake.

  | Class | This change | How it is shown |
  |---|---|---|
  | CP-56, CP-37 (IF discipline around `entries` and `MOUNTS`) | leaves as is: the new checks run where the operations already read; `trust_replace` uses the existing create, replace and fsync | the scenario's kernel legs run them; the existing NeoFS scenarios pass |
  | CP-114 (a park that owns kernel state, and kill deferral) | N/A here: the callers are the kernel's boot thread in the test. **For 2b.3:** the verification worker will park on `entries` and on the drain inside `trust_replace`; it is a kernel thread, not a killable user thread, and the dispatch must say so | named for 2b.3 |
  | CP-74 (a long computation in a syscall at IF=0 on a 32 KiB stack) | N/A: no syscall calls the new functions | |
  | CP-14, CP-33, CP-67, CP-98 (wake, kill and teardown ordering) | N/A: no wait queue or teardown path is touched | |

- **Unfamiliar-feature survey.** Nothing is borrowed. The design is this repo's own kinds, rights and pinned
  names. Other systems' ways of keeping a file from userland (immutable or system attributes, a reserved inode
  range) were not read at source and none is claimed.
- **Byte oracle.** The on-disk change is one value in two existing one-byte fields. The spec has the worked
  directory entry, and the scenario's host check reads the byte from a kernel-written disk with independent
  readers.

## Gate tier

`cargo xtask gate-plan --base 361d08921 --head HEAD`: **`full-alone`** (the kernel's `Cargo.toml` beyond adding
`neo-test-*` features, `syscall.rs`, `test_harness.rs`, xtask). `shard-coverage 8` passes with the new scenario.
It is kernel-touching, so it needs an AAG. It is not SMP-core by the list in CLAUDE.md (no scheduler, lifecycle,
wait-queue, migration, accounting, lock-order or kill path).

## Run

| Check | Result |
|---|---|
| `cargo neo-test trust_store_private` | pass, 5 of 5 first attempt; host check PASS each time |
| The control | fails at leg 10 |
| `neofs_dir_ops`, `arthur_store_gate`, `mount_authority` | pass |
| Kernel clippy `-D warnings`: default, `trust-store` | clean |
| Kernel clippy with `neo-test-trust-store` | the same 14 errors as with `neo-test-mount-authority` on this base, none in a file's lines this rung adds (scenario kernels are not clippy-clean) |
| `neo-init` and `neo-worker` clippy with `trust-store-test` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check` | clean |
| `cargo test -p xtask` 274, `neofs-dir-ops-logic-tests` 16, `neofs-commit-logic-tests` 12, `neofs-mkfs` 10 | pass |

**Not run:** the close-gate script (the base is not `main`'s tip until #115 lands), the full workspace tests, the
full QEMU suite.

## What 2b.3 must settle, from here

- How the verification worker reaches the system volume. Today only the test's accessor names the mounted NeoFS.
- Where the two copies' 171,011-byte regions meet NeoFS's file model: here each copy is one file whose whole
  content is replaced, so the store never holds a longer record's tail. `Record::decode` (exact length) is the
  reader to use, not `decode_region`.
- The record's format can now be frozen, as the plan says, once this rung is reviewed.

## Round 2 (2026-12-13), after relay 827 (Janus) and J.c.'s decision

The design note's section 12 is the account; this is what changed and what was run. Branch
`claude/ot129-pq-2b-1a-r2` (a new branch: revision 1's `claude/ot129-pq-2b-1a` is left as the reviewer read it).
It is stacked on #115's head `361d08921`, then rungs 2a, 2b.0 and 2b.1 with the sequence-floor change.

| Relay 827 / the PM | What was done | Where |
|---|---|---|
| 1. The visibility contract | Stated: ownership against userland on the running system; not secrecy; not protection from whoever has the disk. "Every older reader fails closed" withdrawn (the old inspector reads the object). What userland can still learn is listed. Two code changes: a listing hides the reserved names at the root whatever their kind; a kernel-private object as a destination answers `EPERM`, not "exists" | Note 12.1; `dir_ops_logic::unlisted` and its host test; `dir_ops.rs`; four new scenario legs |
| 2. "Survives a lost copy" | Withdrawn. Measured: one byte changed in either copy stops the volume mounting | Note 12.2; the last leg of `trust_store_power_cut` |
| 3. First creation | One commit (`private_put`): absent, or whole content. Failed create and squatter stated. The install writes the record to both copies before the target is bootable | Note 12.3; `inode.rs` |
| 4. The kill-switch bar | Feature-off `.text` and `.rodata` are byte for byte the kernel's from before the rung; what differs is line numbers in panic locations, each resolved to its file | Note 12.7 |
| The real-write power-cut run, before the freeze | `trust_store_power_cut`: real records, NeoFS's real write path on a device that loses power at every write and flush, the record's real `select` after each | Note 12.5; `cut_device.rs`; the harness |
| Fresh installs only | Stated as the rule; made mechanical by the type-version proposal | Note 12.4 |
| "Installed by a newer release", told apart from damage | Possible with a field that already exists (the superblock's `type_version`). **Proposed, not built** | Note 12.4 |
| Prior art for a kernel-owned filesystem object | Six sources read at the raw host, with licences and file hashes; nothing copied | Note 12.6 |

### What was run

| Check | Result |
|---|---|
| `trust_store_power_cut` | **Pass.** 11 writes, 730 cuts, 2,150 post-cut states: 1,685 the old record, 465 the new, none other; then one changed byte in either copy stops the mount. 570 s of QEMU |
| The same, an earlier run of this round that also swept the largest record replacing the largest | 1,050 cuts and 3,110 states, all old or new, then **timed out** at 1,500 s in the last write's sweep while other runs shared the machine. That sweep was moved to the by-hand feature |
| `trust_store_private` | Pass: `holder=eperm:22+17 capless=eperm:22+17`, the host cross-check included |
| Its control (`neo-test-trust-store-control`) | Fails, as it must: neo-init reports FAIL at its first refusal leg. The kernel then panics `frame leak ... +1`: neo-init left blocks dirty and the frame audit caught writeback in flight. That is the hazard `claude/frame-audit-block-idle` fixes, and it is not on this branch |
| `neofs_dir_ops`, `arthur_store_gate`, `mount_authority` | Pass |
| `cargo test -p signed-manifest-tests` | 60 passed (the fixture test is the new one) |
| `cargo test -p neofs-dir-ops-logic-tests` | 16 passed |
| `cargo test -p neo-sign` | 9 passed |
| Kernel clippy `-D warnings`: default, `--features trust-store` | Clean |
| Kernel clippy with `neo-test-trust-store-cut` | The same 15 dead-code errors any single scenario feature gives on this base (compared with `neo-test-mount-authority`); none is this branch's |
| `cargo fmt --all --check` | Clean |
| The kill-switch comparison | Note 12.7: `.text`, `.rodata` identical; 569 panic line numbers in seven files |
| `cargo xtask gate-plan` | Full tier (it names core paths from the rungs under it) |

### Was anything weakened

- `trust_store_private`'s pass line changed from `eperm:22+13` to `eperm:22+17`: four legs were added. Two
  expectations changed with the design: `mkdir_at` and a rename onto a kernel-private object now expect `EPERM`
  where revision 1 expected "exists" (relay 827, point 1). Nothing else in an existing test changed.
- `nothing_else_depends_on_the_contract` now allows one more dependent of `signed-manifest-core`: the kernel,
  and it checks that the dependency is optional and that exactly one feature, `neo-test-trust-store-cut`, turns
  it on. That is a wider allowance, made on purpose and stated here: no image depends on the crate.
- The kernel heap floor is 64 MiB under `neo-test-trust-store-cut` (the scenario keeps its model disk in RAM). No
  other build's heap changes.
- The scenario's timeout is 1,500 s. It is a new scenario.

### Not done

- The type version of note 12.4 is not built.
- No close-gate and no full-tier run: the branch is stacked on four unlanded rungs.
- The kill-switch comparison is for the dev profile only.
- The full sweep (`neo-test-trust-store-cut-all`, every one of the eleven writes cut) has not been run to the end.

## Round 2, second part (2026-12-13): the superblock type version, built

The PM said yes to the design note's 12.4 after relay 878 went out, so this is on top of the commits that relay
is reading (`99e03977f`). The branch also takes in the root-set policy epoch from rung 2b.1 (`02923754c`).

**What it is.** Superblock byte 12, `type_version`: 1 as before, or 2 for a volume that may hold kernel-private
inodes. A volume keeps the value it was made with. The rule and the worked bytes are `docs/specs/neofs-format.md`
3.1a; the account is the design note's 12.4.

| Piece | Where |
|---|---|
| A superblock with a valid checksum and a version above the kernel's is `NewerFormat`, not `InvalidSuperblock` (**in every kernel, feature or not**) | `kernel/src/fs/neofs/format.rs`, `parse_superblock` |
| The mount's copy selection and the boot probe (whole disks and partitions) report it; boot prints the message | `mount.rs`, `fs/mod.rs` |
| With `trust-store`: the mount reads type 1 and 2, carries the value into every superblock it writes, and writes a kernel-private object only on a type-2 volume | `format.rs`, `inode.rs` (`private_put`) |
| With `trust-store`: the block write guard counts a type-2 superblock as NeoFS's | `kernel/src/drivers/block/write_guard_logic.rs` |
| The image builder: `--variant kernel-objects`, `--type-version 2`; its reader takes both | `tools/neofs-mkfs` |
| The trust scenarios' disks are made at type 2 | `tools/xtask` |

**The kill-switch cost, measured** (note 12.4). A kernel without `trust-store` now differs from the one before
this rung by the `NewerFormat` diagnosis. Dev profile, same build identifier, at `71533269d`: with default
features `.text` grows by 256 bytes and `.rodata` keeps its size; with `boot-neofs`, which has the boot path that
prints the message, `.text` grows by 320 bytes and `.rodata` by 192. `.data` is 16 and 48 bytes smaller and `.bss`
8 bytes larger; `.rela.dyn`, `.got` and `.dynamic` keep their sizes.

**The guard's lines are reverted at the head (2026-12-13, relay 892 FAIL).** `c80677919` and `55b13094d` take
out the guard change and the two `trust-store` feature declarations in `tools/xtask` and
`tools/block-guard-logic-tests`; the guard and its host tests are byte-identical to `main`. Measured there: a type-2
volume mounts and reads but is never armed for writes; `trust_store_private` fails at its first write (refused by
the guard) and has no guard-off form; `trust_store_power_cut` passes (550 s, 730 cuts, 2,150 states). The rung
waits on the guard design, `docs/THINK-2026-12-13-write-guard-table-wins.md`. The guard rows and the
`--features trust-store` test rows below describe the tree before the reverts.

**The write guard is in commits of its own** (the PM, 2026-12-13: it does not land without J.c.'s word).
`be469b625` takes it out of the mixed commit, `32f2e6e92` puts it back alone, and `71533269d` rewrites it so the
function's existing lines are untouched. **A correction to what I said before:** I called the first form "two
gated lines: without the feature it is as it was". The answers were, the instructions were not: it reshaped the
condition both builds share, and the feature-off kernel compiled different code for that function. With
`71533269d` the feature-off kernel has the same `.text` and `.rodata` with the guard commits as without them, and
`.data` differs in 52 panic line numbers in that file. The reviewer of relay 892 should read the file at
`71533269d`.

### What was run

| Check | Result |
|---|---|
| `boot_neofs_newer_release` (kernel without `trust-store`, type-2 disk) | Pass. Boot prints `this disk was installed by a newer release of LogansOS; it is not mounted and nothing on it is changed`, never "no valid NeoFS superblock"; the superblock with a byte changed in its body, in its checksum, or at byte 12 is `InvalidSuperblock` |
| `trust_store_power_cut` (type-2 disk), on the final code | Pass, 525 s: 730 cuts, 2,150 states, all the old record or the new; damaged copy; **a type-1 volume mounts, has no record, and `trust_replace` is refused (`UnsupportedType`)**; **three superblock copies that disagree**: a known whole copy mounts whatever the others are, else a whole newer copy gives `NewerFormat`, else `NoValidSuperblock` (six cases) |
| `trust_store_private` (type-2 disk) | Pass, host cross-check included |
| `boot_neofs_no_valid_superblock`, `block_write_guard`, `neofs_dir_ops`, `arthur_store_gate`, `mount_authority` | Pass |
| `cargo test -p neofs-mkfs` | 11 passed, the hand-laid superblock at each version among them |
| `cargo test -p block-guard-logic-tests`, and again with `--features trust-store` | 70 passed each way |
| `cargo test -p signed-manifest-tests`, `-p neofs-dir-ops-logic-tests`, `-p xtask` | 60, 16, 280 passed |
| Kernel clippy `-D warnings`: default and `--features trust-store` | Clean |
| Kernel clippy with each new scenario feature | No error that `neo-test-mount-authority` does not also give on this base |
| Host clippy on `neofs-mkfs`, `block-guard-logic-tests` (both ways), `xtask`; `cargo fmt --all --check` | Clean |
| From a clean clone of the pushed branch | The fixture is there; `the_kernel_scenarios_chain_is_this_chain` passes; the scenario's kernel compiles |

### Relay 878's three open items

| Item | Done |
|---|---|
| 5. The fixture was not in Git (`.gitignore` ignores `*.bin`) | `tools/signed-manifest-tests/fixtures/trust-chain-9.bin` is tracked, with an ignore exception that names it. The host test holds it to the chain the record's tests sign. Checked from a clean clone (above) |
| 1. The visibility inventory | Note 12.1 gains the stale directory handle (`ESTALE` after the kernel rewrites the root) and the `stat_at` count on a folder that holds a private object, both stated as permitted metadata visibility; the 88 blocks are qualified as the live trees only |
| 3. Cleanup after a failed create was promised unconditionally | Note 12.3 now says which failures release the reserved blocks and which do not (a failure inside the allocation, and a failed directory publish), and that those stay taken until the next mount or sweep. No code changed: it is NeoFS's existing allocator limit |

**Item 7's conditions.** Type version: the checksum is checked before the diagnosis (tested: a bent type-2
superblock is `InvalidSuperblock`); precedence among known, newer and damaged copies is stated in the note and the
spec and tested (six cases); the note and spec say a reader never formats or repairs because of it, and that the
diagnosis does not vouch for the rest of the volume. Epoch: see rung 2b.1's RETURN (`7e1071008`).

### Was anything weakened

- `nothing_else_depends_on_the_contract` and the heap floor: as in the first part.
- `tools/xtask` and `tools/block-guard-logic-tests` each declare a `trust-store` feature, off by default, because
  both include the guard's logic file, which now names it. With it off they compile the guard as a kernel without
  the feature does. The guard's differential oracle is unchanged and still passes.
- `trust_store_private` and `trust_store_power_cut` now run on type-2 disks. That is the format they are for; a
  type-1 disk is covered by the new last leg of `trust_store_power_cut`.
- No existing assertion was changed in this part.

### Not done

- The installer's own volume builder does not write type version 2 (rung 2b.3).
- `tools/neofs-inspect.py` does not print the type version.
- The by-hand sweep of all eleven writes was started twice and stopped both times to free the machine; it has not
  run to the end. xtask gives it a 5,400 s timeout when `neo-test-trust-store-cut-all` is asked for.
- No close-gate, no full tier.
