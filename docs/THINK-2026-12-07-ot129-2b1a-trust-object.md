<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-129 rung 2b.1a: a kernel-private object in NeoFS for the trust record

**Status: for a design read. Not approved.** The plan is section 4.2 of
`docs/THINK-2026-12-06-ot129-2b-signed-admission.md` (on `claude/ot129-pq-2b-think`).

**The code on this branch was written before this note and before any design read.** The PM asked for the note
and a read first; I had not read that message when I built it. So this note describes a design and, at each point,
says what the code on the branch does today. If the read changes the design, the code changes or goes. Section 9
lists what is built.

## 1. The one-way format change, first

The record's two copies are NeoFS objects of a **new inode kind, on-disk value 4**. That is a change to NeoFS's
on-disk format, and it goes one way.

**A kernel that does not know kind 4 cannot use a volume that holds a record.** It fails closed. It does not
misread:

- NeoFS decodes a directory entry's kind with `NeoFsKind::from_disk`; an unknown value is `UnsupportedType`, and
  the whole directory fails to parse.
- Mount validates each superblock copy's tree, the root directory first. A copy whose tree fails is rejected, and
  mount takes the newest copy that validates (`select_superblock`, `kernel/src/fs/neofs/mount.rs`).
- The copies are in the root, so on a volume with a record every superblock copy is rejected, and the mount
  returns `NoValidSuperblock`. The older kernel never mounts a tree that holds a kind-4 entry, read-only or
  read-write.
- Boot then prints `boot-neofs: no valid NeoFS superblock; boot continues` and goes on **without `/neofs`**
  (`mount_boot_neofs_from_device0_readwrite`, `kernel/src/fs/mod.rs`). I found no kernel path that formats a
  volume when the mount fails.

**Measured, not only read.** The scenario has a leg that reads kind 4 through the unknown-type arm for one mount
attempt, as a kernel built without the feature does: the result is `NoValidSuperblock`
(`older_kernel=no_valid_superblock` in the pass line). It is this kernel with one arm switched, not an older
build, so it shows what the format's reader does and not everything an older build does.

**The plain consequences.**

| Situation | What happens |
|---|---|
| A machine is installed by a release that has signed admission (2b.3). Someone later boots an **older LogansOS stick** on it | The old system starts. The installed disk's volume does not mount. The message says there is no valid NeoFS superblock, which reads like an empty or damaged disk. **It is neither.** Nothing is written to it unless the person then tells that old system to install over it |
| **Rescue** of such a machine | Needs rescue media at least as new as the release that wrote the record. Older media cannot read the volume at all |
| **Downgrade** to a release from before signed admission | Only by installing it afresh, which makes a new volume. There is no in-place downgrade. The plan already says the way back from "no slot boots" is the installer (4.6) |
| The fallback slot holds a kernel from before the kind | It could not mount the volume. **This must never be set up**: the first record may be written only on a volume no older kernel is counted on to boot. With the first record written by a fresh install (2b.3), every kernel in either slot is at least that release |
| A volume made **before** this change, used by a kernel **with** the feature | Mounts and works as before. It has no record. Section 6 |

**The misleading message cannot be fixed in kernels already built.** It can be fixed from here on: section 10
asks whether this kernel should tell "a tree I cannot read because it is newer" from "no superblock", so that the
next format change does not repeat this.

**Why not make older kernels able to read it.** Section 8. In short: an older kernel that could mount the volume
read-write would let its userland remove or replace the record, because that kernel does not enforce the refusal.
Failing closed on older kernels is what keeps a fallback kernel from being the way around the store.

**The one window where an older kernel could still mount.** Each commit rewrites all three superblock copies
(`write_superblock_copies_cached`). If
power is cut during the publish of the very commit that first creates a record, some copies still name the tree
from before it. An older kernel would take that tree, which has no record, and carry on from it; the record's
creation would be undone. A kernel with the feature takes the newer copy. This window exists once per volume, and
the plan's install order closes it: the first record is written and synced before the target is made bootable
(4.5), so no kernel boots from that volume until the creating commit is whole.

## 2. The format change, byte for byte

Two existing one-byte fields take a new value. No field moves, no length changes, the format version stays 1.

**Kinds** (`docs/specs/neofs-format.md` 4.1): 0 regular, 1 directory, 2 symlink (reserved), 3 model, and now
**4 kernel-private**. Values 5 to 127 stay reserved.

**A kernel-private object is laid out exactly as a regular file**: the same block tree, the same content hash,
the same inode checksum. Two things differ: the kind is 4, and the inode's `available_rights` is 0.

### 2.1 The directory entry, 64 bytes

From the format's entry table (section 5 of the spec): name at 0, NUL-padded to 48; child inode block at 48; kind at 56;
zero to 64. For the first copy, with its inode in block 16,412 (`0x401C`):

```
offset  bytes
     0  2e 6e 65 6f 74 72 75 73 74 2e 61      ".neotrust.a", 11 bytes
    11  00 × 37                               padding to 48
    48  1c 40 00 00 00 00 00 00               child inode block 16,412
    56  04                                    kind: kernel-private
    57  00 × 7                                zero
```

### 2.2 The inode record, 256 bytes

From the format's inode table (4.2 of the spec). The object here is copy A at the smallest record's size, 10,323
bytes (`0x2853`), which is three 4 KiB blocks, all direct. The block numbers are examples.

```
offset  bytes                                 field
     0  4e 45 4f 46 53 49 4e 4f               magic "NEOFSINO"
     8  04                                    kind: kernel-private
     9  01                                    type_version 1
    10  00 00                                 flags 0
    12  07 00 00 00                           generation 7 (any value from 1)
    16  53 28 00 00 00 00 00 00               file_size 10,323
    24  03 00 00 00 00 00 00 00               block_count 3
    32  1d 40 00 00 00 00 00 00               direct block 0: 16,413
    40  1e 40 00 00 00 00 00 00               direct block 1: 16,414
    48  1f 40 00 00 00 00 00 00               direct block 2: 16,415
    56  00 × 40                               direct blocks 3 to 7: unused, zero
    96  00 × 8                                single indirect: none
   104  <32 bytes>                            content_hash = BLAKE3(the 10,323 bytes)
   136  00 × 8                                double indirect: none
   144  00 × 8                                triple indirect: none
   152  00 00 00 00                           available_rights: none
   156  00 00 00 00                           directory_entry_count 0
   160  00 × 64                               reserved
   224  <32 bytes>                            checksum = BLAKE3(bytes 0 to 223)
```

A record with rotations is larger than 32 KiB, so its inode has all eight direct blocks and a single indirect
block, as any file of that size has. The largest record, 171,011 bytes, is 42 blocks.

**This layout is checked against a disk the kernel wrote, by code that shares nothing with the kernel's
encoder.** After the scenario, xtask reads the raw disk, finds each copy's directory entry by its name bytes, and
checks the entry's kind byte and then the inode record field by field at the offsets above, computing both BLAKE3
values itself (`host_check_trust_store`, `tools/xtask/src/main.rs`). Two more independent readers take the same
disk: `tools/neofs-inspect.py` (Python) and `neofs-mkfs verify` (the image builder's own reader).

## 3. The rule

Pure, in `kernel/src/fs/neofs/dir_ops_logic.rs`, host-tested in `tools/neofs-dir-ops-logic-tests`:

- **The two names.** `.neotrust.a` and `.neotrust.b`, at the volume root, compared as bytes. Every userland
  operation that names one is refused, **whether or not anything has the name**. So userland cannot take a name
  before the kernel does, and a refusal says nothing about what exists.
- **The object.** Any object whose kind is kernel-private is refused to every userland operation, **under any
  name and at any depth**. The kernel never puts one anywhere but the two names, and a rename is refused, so this
  half is not reachable in a product build; it is there so that the store does not rest on the names.
- **No capability is an argument.** The answer is the same for the session root, for `SystemStore`'s holder and
  for a process holding nothing.
- The answer is `EPERM`.

The operations, as NeoFS has them: a lookup by path (which is open in any mode, a model load, and anything else
by path); creating a file or a folder; `mkdir_at`, `unlink_at`, `stat_at`; each side of `rename_at`, and the entry
being moved; walking through one as if it were a folder. `readdir` passes over an entry of the kind. Reading,
writing, truncating and syncing need a handle; no lookup returns one, and no VFS inode is ever built for the
object.

**Where the refusal is.** Inside NeoFS, in the functions every path and handle operation ends in. Not in the
syscall layer's path text, which is where `.system` and `.arthur` are refused. That is what "at the resolved
object" means here: the check is on the entry the name resolved to.

## 4. Every reader of NeoFS images, and what each does with kind 4

| Reader | Without this change, on a volume with a record | With it |
|---|---|---|
| The kernel's NeoFS, feature off (every kernel built so far, and any later image that leaves `trust-store` off) | **Refuses the volume**: `NoValidSuperblock`, as section 1 | The same. The feature-off kernel is unchanged |
| The kernel's NeoFS, feature on | | Mounts. Validation reads the objects as files: content hash, block tree, free map |
| The installer (kernel code) | It writes a new volume and then mounts **that** volume to verify it. It does not read the old one | The same. With the feature on, its create calls refuse a bundle part named as either copy, so a bundle cannot plant a record. That follows from the code; no test installs such a bundle |
| `tools/neofs-mkfs`, building an image | Writes kinds 0, 1 and 3 only | The same. It never writes kind 4 |
| `tools/neofs-mkfs verify` | **Refuses**: "unsupported inode type id 4", exit 1 (run on the scenario's disk with the tool from before the change) | Accepts; lists `name:KernelPrivate` |
| `tools/neofs-inspect.py` (used over SSH on bare metal, read-only) | Lists the entry as `reserved(4)` and still verifies its inode and content. It is a reader for people, and it does not stop on a kind it does not know | Lists it as `KernelPrivate` |
| xtask's image builders (`vm_image.rs`, `persist_image.rs`, the ISO path) | They call `neofs-mkfs` to build. They do not read a volume back, except the two host checks that run `neofs-mkfs verify` and the inspector | The same |
| The write guard's partition recognition (`write_guard_logic.rs`) | Reads the superblock magic only | Unaffected: the superblock does not change |
| The host models (`tools/neofs-*-logic-tests`) | They include the kernel's pure rule files, not its format parser | Unaffected, apart from the new rule's own test |

I found these by searching the tree for the format's magics and for uses of `neofs-mkfs`. **Not checked:** tools
outside this repository, and J.c.'s own scripts on the Linux box, if any read NeoFS.

## 5. Why an entry userland cannot see is safe

| Who looks | What they see, and why that is right |
|---|---|
| **A directory listing** | The entry is passed over. The cursor still advances past it, so a listing ends where it should. Nothing else is hidden: the test lists the root and finds its other entries |
| **Creating a name that is hidden** | Refused with `EPERM` for the two names, always. Under any other name a hidden object can exist only by the test hook; `mkdir_at` and a rename onto that name answer "exists", which reveals a name and reaches nothing |
| **A folder that holds one** | Is not empty, so it cannot be removed. In a product build only the root holds them, and the root is not removable |
| **The root's 64-entry capacity** | The two copies use two of the root's 64 entries, permanently, once written. A root with 63 or 64 visible entries could not get its second copy; `trust_replace` then fails with "no space" and the device keeps its one copy. **Not handled beyond that.** It could be closed by having the installer create both copies at once (the first record), so the two entries exist from the start |
| **Free space** | The objects' blocks are allocated in the free map like any file's. Userland has no free-space call today that I found; when it gets one, up to 342,022 bytes (84 blocks, plus two inodes and at most two pointer blocks) will be in use that no listing accounts for. That should be said where free space is shown |
| **The filesystem's own checks** | Mount validates the tree with the objects in it: each one's content hash and blocks, and the free map against the live set. The scenario's second mount does this on the disk. Garbage collection marks them live because they are in the tree |
| **A block-level copy** (`dd`, a disk image) | Carries the record, byte for byte |
| **A file-level copy or backup made by userland** | **Does not carry the record**, and cannot: userland can neither list nor read it. A volume restored from such a backup has no record. A device with no record is the plan's "no readable record" row (4.6): the compiled anchor is trusted, the floors are unknown, and admission of updates is off. So a restore from a file-level backup needs the installer, which writes a new first record. That is a consequence of the store being the kernel's alone, and it should be stated wherever backup is designed |

## 6. The names before the object exists, and a volume made before this change

- **On any volume, with the feature on, the two names are refused from the first boot**, record or no record.
  Nothing has to be written for that.
- **A volume formatted before this change has no record.** With the feature on it mounts and behaves as it did.
  The plan's "no readable record" row applies until something writes a first record. In the plan, only a fresh
  install does (2b.3). Whether a kernel may ever write a first record onto a volume that existed before is rung
  2b.4's question, and section 1's fallback rule is why the answer may be no.
- **A squatter.** Such a volume could already have an ordinary file or folder named `.neotrust.a` at its root,
  made by userland before the feature existed. With the feature on, userland can no longer reach it. The kernel's
  read finds an object of the wrong kind and reports an error; its write refuses. **As built, the store is then
  unusable on that volume**, which is again the "no readable record" row, with admission off. It is not a way to
  forge a record, because the kernel only ever reads the kind it wrote. Section 10 asks whether the kernel should
  instead remove a squatter and take the name. A fresh install cannot have one: the installer makes the volume.

## 7. Fault containment and the kill-switch

**Fault containment (I-14).** This rung adds no driver, no interrupt path and no DMA. It adds no lock and does
not change the lock order: the checks run inside the read phases the operations already have, under the locks they
already take, and the kernel's replace is three existing calls in turn (create on first use, the copy-on-write
replace, the mount's fsync). The record's bytes reach the disk through the block layer's write guard like every
other NeoFS write. A fault in the store's code is a NeoFS fault; it has no path to the governance locks.

**Kill-switch.** The feature is `trust-store`. Off:
- the kind is not in the enum, and value 4 on a disk is an unknown type, as before;
- no name is reserved; no check is compiled;
- the kernel's read and replace are absent;
- **NeoFS writes the same bytes as before** for every operation that exists with the feature off. Two functions
  were reshaped without a change of behaviour: `create_regular` now calls a function that takes the kind and the
  rights, and the copy-on-write replace passes the record's own kind to the directory entry instead of the literal
  "regular" (its one caller checks the file is regular first).

*Evidence:* `neofs_dir_ops`, `arthur_store_gate` and `mount_authority` pass on this branch with the feature off,
and kernel clippy is clean both ways. *Not shown:* that a feature-off kernel image is bit for bit the previous
one; source lines moved, so embedded panic locations differ, and I did not attempt it. No image turns the feature
on; 2b.3 does.

**The scenario's revert-check** (`neo-test-trust-store-control`): NeoFS refuses nothing as kernel-private, and the
first refusal leg fails.

## 8. Alternatives, and why not

| Alternative | Why not |
|---|---|
| **An ordinary file with no rights, under a reserved name.** Older kernels could still mount the volume | An older kernel does not reserve the name or check the kind. Its userland could unlink the file and create its own under that name. Booting the fallback kernel would then be a way to replace the record: lower the floors, or point a slot at an older signed manifest by its hash. The store would be only as strong as the oldest kernel that can mount the volume |
| **The record outside the directory tree**, in blocks named by the superblock | The superblock would change, which older kernels also refuse; and mount's free-map check would see allocated blocks nothing in the tree owns. More format surface for the same one-way door |
| **A sealed region outside the filesystem**, as the log sink is | It works, and no kernel would refuse the volume for it. It departs from decision 3(e), which puts the counter on NeoFS, so it is the PM's to choose and was the stated fallback. NeoFS can do the job, so it was not needed |
| **Refusal by path text in the syscall layer**, as `.system` and `.arthur` are | That is the model the plan rejected (4.2): it is per syscall, it reads names and not objects, and a capability answers it |

## 9. What is built on this branch, and its evidence

Everything in sections 2, 3 and 7 is implemented, behind `trust-store`. The account, with every check that was run, is
`Plans/RETURN-2026-12-07-seat-q-pq-2b-1a-kernel-private-store.md`.

The scenario `trust_store_private` (about 10 s, passing locally on every run of the final code):
1. the kernel writes copy A; a test hook also makes two kernel-private objects under ordinary names;
2. neo-init, after checking it holds `SystemStore`, and then a worker holding nothing, each get `EPERM` from 22
   operations on the two names and 13 on the two disguised objects; neither listing names them; renaming the
   folder that holds one opens no way in;
3. the kernel finds everything unchanged, writes copy B at the largest size, replaces copy A with the smallest,
   and a second mount reads both from the disk;
4. the "older kernel" leg of section 1;
5. the host cross-check of section 2.

`cargo xtask gate-plan` puts the branch in `full-alone`.

## 10. The store's obligations from rung 2b.1, and how NeoFS meets them

The record's layout note (`docs/THINK-2026-12-07-ot129-2b1-trust-record.md`, section 5, on
`claude/ot129-pq-2b-1`) lists five things its power-cut model does not cover and puts them on the store.

| Obligation | Here |
|---|---|
| **The real writer's block order goes through the cut model** | **Not done.** Each copy is one NeoFS file replaced by one copy-on-write commit: new data blocks, a new inode, then the directory and the three superblock copies, with flushes between (`commit_logic`). The old file's blocks are not overwritten. NeoFS's own commit order has a host cut model (`tools/neofs-commit-logic-tests`) and QEMU cut scenarios, and they cover a file replace in general. **What is missing is the two together**: the record's two-copy selection run over NeoFS's actual block writes for a replace. It needs a writer that can be driven on the host, or a QEMU scenario that cuts a `trust_replace` at each device write |
| **A block half written** | On the copy being written: the file replace never exposes a partly written file, and a torn inode or data block fails NeoFS's own hashes before the record's checksum is reached. On the copy holding the current record: the store never writes it. The record's writer replaces only the other copy |
| **A sync that lies** | NeoFS refuses a writable mount on a device that cannot flush (`NoDurableFlush`). Beyond that it trusts the device, as everything on the volume does |
| **An earlier write landing after a later one** | NeoFS orders every write against the superblock publish with flushes (`commit_logic`'s barrier). Within one copy that is the file replace. Across the two copies, the record's writer finishes one replace, synced, before it starts the next |
| **Someone who can write the store's bytes** | The plan's stated limit for whoever has the disk. Unchanged |

Two copies on a filesystem whose file replace is already atomic are more than one copy needs. They are kept
because the record's reader was designed and tested for two, and a second copy also survives the loss of one
file.

## 11. Decisions needed

1. **Accept the one-way format change** (section 1): after a machine is installed by a release with signed
   admission, older LogansOS kernels cannot read its volume, and they say "no valid NeoFS superblock". I recommend
   accepting it, for the reason in section 8's first row. It changes what a person with an old stick sees, so it
   may be J.c.'s.
2. **A clearer refusal from now on.** Have this kernel report "this volume has a kind this kernel does not know"
   and not "no valid superblock" when every copy is rejected for an unknown kind. It cannot help kernels already
   built. It is a small change to the mount's error and the boot message. I recommend it, in this rung.
3. **A squatter on an old volume** (section 6): leave the store unusable there (as built), or have the kernel
   remove the squatter and take the name. I recommend leaving it: a kernel that deletes a user's file to make room
   is a surprise, and the plan writes a first record only at a fresh install.
4. **The root's last two entries** (section 5): have the first record's write create both copies, so both names
   exist from the install. I recommend it; it belongs to 2b.3's first-record step.
5. **The cut model over NeoFS's real writes** (section 10, first row): before the format is frozen, or as a named
   item of 2b.3. I recommend before the freeze, as a QEMU scenario that cuts `trust_replace` at each device write
   and then runs the record's selection, because the freeze is the last cheap moment to learn the store and the
   record disagree.
6. **File-level backup** (section 5): nothing to build now. It should be written into whatever designs backup.
