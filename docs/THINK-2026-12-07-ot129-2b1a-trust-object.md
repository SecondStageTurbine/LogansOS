<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-129 rung 2b.1a: a kernel-private object in NeoFS for the trust record

**Status: revision 2, for a second design read. The format is not frozen.** The plan is section 4.2 of
`docs/THINK-2026-12-06-ot129-2b-signed-admission.md` (on `claude/ot129-pq-2b-think`).

**Revision 2 (2026-12-13).** Relay 827 (Janus) failed revision 1's design on four points, and J.c. accepted the
one-way format change with two conditions from the PM. **Section 12 answers all of them** and is the place to
start. Sections 1 to 11 are revision 1 with its wrong statements corrected in place; each correction points to
section 12.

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

**The misleading message cannot be fixed in kernels already built.** It can be fixed from here on, and section
12.4 proposes how: the superblock's type version, so that a kernel can tell "installed by a newer release" from
damage.

**Decided (2026-12-13).** J.c. accepted this one-way change: nothing is installed or released yet, so there is no
older install to break. The PM's two conditions (fresh installs only; say "newer release" where that can be told
from damage) are section 12.4.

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
| **Creating a name that is hidden** | Refused with `EPERM` for the two names, always. Under any other name a hidden object can exist only by the test hook; `mkdir_at` and a rename onto that name also answer `EPERM` (revision 1 answered "exists", which told the caller something was there: section 12.1) |
| **A folder that holds one** | Is not empty, so it cannot be removed. In a product build only the root holds them, and the root is not removable |
| **The root's 64-entry capacity** | The two copies use two of the root's 64 entries, permanently, once written. A root with 63 or 64 visible entries could not get its second copy; `trust_replace` then fails with "no space" and the device keeps its one copy. Section 12.3 closes it: the installer writes the first record to both copies before the volume is bootable, so the two entries exist from the start |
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
already take, and the kernel's replace is one commit under the locks a file create takes, then the mount's fsync
(section 12.3). The record's bytes reach the disk through the block layer's write guard like every
other NeoFS write. A fault in the store's code is a NeoFS fault; it has no path to the governance locks.

**Kill-switch.** The feature is `trust-store`. Off:
- the kind is not in the enum, and value 4 on a disk is an unknown type, as before;
- no name is reserved; no check is compiled;
- the kernel's read and replace are absent;
- **The feature-off kernel's code and constants are byte for byte the kernel's from before this rung.** Revision 1
  reshaped two functions for both configurations and could not show this. Revision 2 adds only gated lines, and
  section 12.7 has the comparison: `.text` and `.rodata` identical, and 532 line numbers in panic locations moved.

No image turns the feature on; 2b.3 does.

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
| **The real writer's block order goes through the cut model** | **Done in revision 2: section 12.5** (`trust_store_power_cut`). Revision 1 said: each copy is one NeoFS file replaced by one copy-on-write commit: new data blocks, a new inode, then the directory and the three superblock copies, with flushes between (`commit_logic`). The old file's blocks are not overwritten. NeoFS's own commit order has a host cut model (`tools/neofs-commit-logic-tests`) and QEMU cut scenarios, and they cover a file replace in general. **What is missing is the two together**: the record's two-copy selection run over NeoFS's actual block writes for a replace. It needs a writer that can be driven on the host, or a QEMU scenario that cuts a `trust_replace` at each device write |
| **A block half written** | On the copy being written: the file replace never exposes a partly written file, and a torn inode or data block fails NeoFS's own hashes before the record's checksum is reached. On the copy holding the current record: the store never writes it. The record's writer replaces only the other copy |
| **A sync that lies** | NeoFS refuses a writable mount on a device that cannot flush (`NoDurableFlush`). Beyond that it trusts the device, as everything on the volume does |
| **An earlier write landing after a later one** | NeoFS orders every write against the superblock publish with flushes (`commit_logic`'s barrier). Within one copy that is the file replace. Across the two copies, the record's writer finishes one replace, synced, before it starts the next |
| **Someone who can write the store's bytes** | The plan's stated limit for whoever has the disk. Unchanged |

Two copies on a filesystem whose file replace is already atomic are more than one copy needs. They are kept
because the record's reader was designed and tested for two, and because the writer then never replaces the file
that holds the current record. **Revision 1 added "a second copy also survives the loss of one file". That was
false**: damage to either copy stops the volume mounting (section 12.2).

## 11. Decisions needed

*Revision 2: where each stands.* 1 is **accepted by J.c.** (2026-12-13). 2 is now a concrete proposal, section
12.4, still to be decided. 3 stands as recommended (leave a squatter alone); with fresh installs only it cannot
arise on an installed machine. 4 is the install rule of section 12.3. 5 is **done**, section 12.5. 6 is unchanged.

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

## 12. Round 2 (2026-12-13): relay 827's four points, the power-cut run, and the conditions on the format change

Relay 827 (Janus) read revision 1 and failed the design on four points. J.c. then accepted the one-way format
change (section 1), because nothing is installed or released yet, so there is no older install to break. The PM
attached two conditions. This section answers all six. Where an earlier section said something this section
corrects, that section now says so and points here.

**The format is still not frozen.** Section 12.9 lists what a reviewer and the PM have to agree to first.

### 12.1 What the store guarantees, and what it does not (point 1)

**The guarantee is ownership, on the running system.** With `trust-store` on, no userland process, whatever it
holds, can read, write, replace, remove, rename or stand in for either copy of the record. The kernel is the only
writer and the only reader.

**It is not secrecy.** The record holds nothing secret: a generation, two floors, two slot entries with the
SHA-512 of a signed manifest each, and root metadata that is public and signed. Nothing in the design depends on
the record not being read.

**It is not protection from someone who has the disk.** A tool that reads the raw device reads the record, and one
that writes it can replace it. The plan says so (4.2, decision 3(e)); a TPM counter is the later home (plan
section 8).

**"Every older reader fails closed" was wrong, and section 1 no longer says it.** What each reader does:

| Reader, from before this change | On a volume that holds a record |
|---|---|
| A LogansOS kernel | Does not mount the volume. This is the property the store needs: an older kernel is never a way to write the record |
| `neofs-mkfs verify` | Refuses: "unsupported inode type id 4" |
| `tools/neofs-inspect.py` | **Lists the entry as `reserved(4)` and can extract its bytes.** It is a read-only tool for a person with the disk. That is inside "not secrecy" above, and it is not a hole in the guarantee |

**What userland can still learn, and why none of it matters.** None of this gives a byte of the record, and that a
record exists is not a secret: every installed machine has one.

| What | How |
|---|---|
| That two root entries are taken | The root holds 64 entries. With both copies written, the 63rd visible entry cannot be created. Section 12.4 makes this the same on every installed volume from the first boot |
| That a listing skipped something | `readdir`'s cursor counts entries, hidden ones included, so the cursor values a listing returns have gaps |
| That blocks are in use | The two live copies hold up to 88 blocks (360,448 bytes: two copies of the largest record, 42 data blocks each, with an inode and a pointer block each). **That is the live trees, not the most the store ever holds**: while a copy is replaced the new tree exists beside the old one, the old one's blocks are reusable only after every superblock copy is durable, and each replace also writes a new root directory and free map. Userland has no free-space call today |
| That the root changed, through a directory handle held open (relay 878) | A process opens `/neofs` for listing. The kernel replaces a copy; nothing in the ordinary namespace changed, but the root directory was rewritten. The next read through that handle fails `ESTALE`, as it does after any change to the directory, and the process must reopen. So a process that holds the root open can tell **when** the kernel wrote the record. Permitted: it is timing, like the sync latency below, and gives nothing of the record |
| That a folder holds something it cannot list (relay 878) | Only where a kernel-private object is in a folder other than the root, which a product build never makes (the scenario's test hook does). There a listing of the folder is empty while `stat_at` on the folder reports one entry, and removing the folder answers "not empty". Permitted: a count, not a name and not a byte |
| When the kernel wrote | A record write ends in a sync of the mount, which other writers can see as latency |

**Two changes to the code since revision 1 that belong to this point:**

- **A listing leaves out anything with a reserved name at the root, whatever its kind**, and not only objects of
  the kernel-private kind. So what a listing shows does not depend on whether a record has been written, and it
  never shows a name whose use would then be refused. The rule is pure (`dir_ops_logic::unlisted`) and
  host-tested.
- **A kernel-private object as a destination answers `EPERM`,** the same answer the reserved names give.
  Revision 1 answered "exists" for `mkdir_at` and for a rename onto one, which told the caller that something was
  there. The scenario has four new legs (`mkdir_at` and a rename onto the disguised object, at the root and in a
  folder), for the session root's holder and for a process holding nothing: 22 + 17 refusals each.

### 12.2 Two copies do not survive damage to one (point 2)

Revision 1's section 10 ended "a second copy also survives the loss of one file". **That was false.**

NeoFS checks every block of every file against its hash when it mounts. A copy of the record is a file. So damage
to either copy's bytes on the medium stops **the volume** from mounting, and the other copy is then out of reach
with everything else. Measured in `trust_store_power_cut`: with one byte changed in the first data block of the
current copy, and separately of the other copy, the mount fails both times
(`damaged_copy=volume_does_not_mount`).

**What two copies do protect:** a record write that did not finish. The writer replaces the copy that does not
hold the current record, so the current one is never the file being written. Section 12.5 is the test of exactly
that.

**What follows.** A volume with a damaged copy is the plan's "no readable record" row (4.6) by way of "no
volume": the way back is the installer. This is how NeoFS treats damage to any file today, and the record adds two
files that are always there. Whether NeoFS should mount around a damaged file is a question about NeoFS, not
about this store, and I have not changed it.

### 12.3 The first creation (point 3)

Revision 1 created a copy in two commits: an empty object, then its content. A cut between them left an empty
object under the name. **It is now one commit** (`private_put`, `kernel/src/fs/neofs/inode.rs`):

1. the data blocks, the pointer block and the inode (kind kernel-private, no rights) are written. Nothing refers
   to them yet;
2. one directory commit points the name at the new inode. If the name was free the entry is added; if it held an
   older version the entry is re-pointed, and that same publish frees the older version's blocks.

So after a cut the name is absent or holds whole content: the old bytes, or the new. Never an empty or partial
object.

| Case | Result |
|---|---|
| Cut while the first copy is being created, nothing before it | No record, or the new one. `trust_read` answers "absent" for a name with no entry, and `select` over two absent copies has no current record: the plan's "no readable record" row |
| Cut while the second copy is being created | The record in the first copy, whichever way the cut falls |
| The create fails (no space, or the root is full) | An error to the caller, the name is not published and the directory is untouched. **The blocks it reserved are given back only for some failures** (relay 878 corrected the unconditional claim): a failure after the allocation and before the publish (a cache write, the inode's write) releases them. A failure **inside** the allocation (two blocks free where three are needed: the two are taken, then "no space") and a failure of the directory publish itself do not: those reservations stay taken in memory until the next mount, or NeoFS's sweep, rebuilds the free map from the tree. That is NeoFS's existing allocator limit (its `release_on_error` says so), reached by this writer as by every other; nothing on the disk is wrong, and the volume has less free space until then |
| The name is held by something that is not kernel-private | Refused. The kernel does not take over, or delete, an object it did not make (section 6's squatter) |

**The rule for the install (rung 2b.3):** the installer writes the first record to copy A and then the same bytes
to copy B, each synced, **before the target is made bootable**. Then both names exist on every installed volume
from the first boot, the root's capacity is 62 from the start (so it says nothing later), and the "second copy
could not be created" case of section 5 cannot arise on an installed machine. Two copies with the same generation
are fine: `select` takes copy A and names copy B for the next write. The power-cut scenario's first two writes
are exactly this.

**One writer.** The copies are written only by the verification worker, one request at a time (plan 5). The store
does not serialise two writers of its own accord beyond NeoFS's directory lock; if the name's entry changes
between the lookup and the commit, the commit is refused and its blocks are given back.

### 12.4 Fresh installs only, and telling "newer" from "damaged" (the PM's two conditions)

**Fresh installs only.** A record is written for the first time only by the installer, onto a volume the
installer has just made (above). A kernel never adds a record to a volume that was made without one. Section 6's
"a volume made before this change" then has one answer: it mounts and works as before, it has no record, and
admission of updates is off on it until it is installed afresh.

**Can a kernel tell "this disk was installed by a newer release" from damage? Today, no. With one byte, yes.**

*Today:* a kernel that does not know kind 4 fails to parse the root directory, rejects all three superblock
copies, and reports `NoValidSuperblock`. Damage reports the same.

*The field already exists.* The superblock has `type_version: u8` at offset 12, value 1, inside the bytes its
BLAKE3 checksum covers (`docs/specs/neofs-format.md`). Every kernel so far refuses a superblock whose type
version is not 1. It has never been used to mean anything else. **The PM accepted the proposal below on
2026-12-13, inside the one-way format change J.c. accepted, and it is built** (the end of this section says what
was run):

| | |
|---|---|
| **Type version 2** | "This volume may hold inodes of kind 4." The only byte that changes is superblock offset 12: `01` becomes `02`, in all three copies. Inodes keep their own `type_version` 1 |
| **Who writes it** | The installer's volume builder, when it makes a volume for a release with signed admission. A kernel never changes a mounted volume's type version, so a type-1 volume stays type 1 (fresh installs only, mechanically) |
| **A kernel with `trust-store`** | Mounts type 1 and type 2. Writes a kernel-private object only on a type-2 volume; on a type-1 volume `trust_replace` is refused |
| **A kernel without it, built from now on** | A superblock with the right magic, a **valid checksum**, and a type version above the one it knows is not damage: the superblock is whole and says so itself. When every readable copy is like that, the mount fails with a new error, and boot prints `boot-neofs: this disk was installed by a newer release of LogansOS; it is not mounted and nothing on it is changed` |
| **A damaged superblock** | Fails its checksum, as now, and is reported as now. **The checksum is checked first**, before the version is looked at, so a valid checksum with a higher type version cannot be produced by damage short of a BLAKE3 collision |
| **Three copies that disagree** | A volume has three superblock copies. If any copy is whole and of a version the kernel reads, and its tree validates, the kernel mounts the newest such copy, whatever the others are. If none is, and at least one is whole and newer, the answer is "newer release". If none is whole, it is "no valid superblock" |
| **What the diagnosis does not say** | That the rest of the volume is intact: only that its superblock is whole and newer. And it changes nothing: no kernel path formats, repairs or writes a volume because a mount failed. Installing over such a disk is a person's explicit act in the installer, as it is for any disk |
| **Kernels already built** | Cannot be changed. They see type version 2, reject the superblock, and say "no valid NeoFS superblock". Nothing is installed, so none of them is on a machine |

*What this also removes.* Section 1's "one window where an older kernel could still mount" (a cut during the
commit that first creates a record leaves a superblock copy naming the tree from before it). With the type
version written when the volume is made, every superblock copy on such a volume says 2 from the start, and no
tree on it is readable by an older kernel.

*What it costs the kill-switch.* The kernel **without** `trust-store` is the one that has to print the new
message, so that part cannot be behind the feature: a feature-off kernel would differ from today's by one error
value, one branch in the superblock parser and one boot message, on a path that today returns
`InvalidSuperblock`. For every volume that exists (type version 1) it would behave as it does now. The same
field's "format version" (offset 8) gets the same treatment for free.

**The kill-switch cost, plainly.** The kernel **without** `trust-store` gains this one diagnosis, and it is not
behind any feature, because that kernel is the one that has to say it:
- one error value, `NeoFsError::NewerFormat`;
- one branch in the superblock parser, after the magic and the checksum have passed: a format or type version
  above the kernel's own returns it;
- the mount's copy selection and the boot's device probe (whole disks and partitions) pass it up where they
  returned "no valid superblock";
- one boot message.

For every volume that exists today (type version 1) such a kernel does what it did. So section 12.7's "byte for
byte" comparison is true of the round's first two commits and **no longer true of the head**: the feature-off
kernel's code now differs by this diagnosis, on purpose.

**Measured at the head** (`71533269d`), the same way as 12.7: dev kernels with `trust-store` off and the same
build identifier, the kernel from before the rung against this one, loaded sections by size.

| Section | Default features: before, after | With `boot-neofs` (the boot path that prints the message): before, after |
|---|---|---|
| `.text` | 3,076,100 to 3,076,356: **+256 bytes** | 3,081,540 to 3,081,860: **+320 bytes** |
| `.rodata` | 191,705 to 191,705: same size | 192,601 to 192,793: **+192 bytes** (the message) |
| `.data` | 160,400 to 160,384: 16 bytes smaller | 160,656 to 160,608: 48 bytes smaller |
| `.bss` | 4,215,280 to 4,215,288: +8 | 4,215,288 to 4,215,296: +8 |
| `.rela.dyn`, `.got`, `.dynamic` | same size | same size |

Because code was added, what follows it moves, so the sections' contents differ throughout and a byte count of
differences says nothing; the sizes are the measure. I have not explained the 16 and 48 bytes by which `.data`
shrank or the 8 by which `.bss` grew, beyond that they are the compiler's layout of the same statics after the
change. The default build has no boot path for NeoFS, so it gains the parser's branch and the pass-through only.

**The guard's lines are out of the landing set (2026-12-13, after relay 892).** Relay 892 failed the guard
change and found a larger weakness in the guard as it is on `main`
(`docs/THINK-2026-12-13-write-guard-table-wins.md`, branch `claude/write-guard-table-wins`). So two commits revert
the guard's part and the two `trust-store` feature declarations it needed in `tools/xtask` and
`tools/block-guard-logic-tests`: `c80677919` (reverts `71533269d`) and `55b13094d` (reverts `32f2e6e92`). After
them `write_guard_logic.rs` and the guard's host tests are byte-identical to `main`. What that costs, measured at
`55b13094d`:

- The guard as on `main` takes type version 1 only, so **a type-2 volume is never armed for writes**. A kernel with
  `trust-store` mounts it and reads it, and every write is refused. The trust record cannot be written on any real
  disk until the guard's design is settled and built.
- `trust_store_private` **fails**: the first write is refused (`block: WRITE REFUSED device=0 ... table=none
  blocked_by_table=0`, then `reason=trust_store_first_write_failed`). There is no guard-off form of it: the guard's
  control feature belongs to the guard's own scenario and does not build beside another scenario's feature.
- `trust_store_power_cut` **passes** (550 s, 730 cuts, 2,150 states, 1,685 old and 465 new): its writes go to the
  model device, which the guard does not judge.
- So this rung does not land until the guard does. The paragraphs below describe the reverted commits, kept as the
  record of what was tried.

**The write guard, in commits of its own.** The block write guard decides which devices the kernel may write,
and it recognises a NeoFS volume by its superblock, type version included
(`write_guard_logic::neofs_volume_bytes`). A kernel with `trust-store` must be able to write its own type-2
volume, so with the feature the guard also takes type version 2. It is security-reviewed code (PRs #85 and #88),
it is out for its own review (relay 892), and it does not land without J.c.'s word. So it is separable:

| Commit | What |
|---|---|
| `be469b625` | Takes the guard's part out of the mixed commit. **The tree here is the type version without any guard change** |
| `32f2e6e92` | Puts the guard's part back, alone, as first written |
| `71533269d` | Rewrites it so the function's existing lines are untouched: the type-2 case is an early path compiled only with `trust-store`, which checks the checksum and then judges a copy that says type 1 by the same checks |

*Why the third commit.* As first written the change reshaped the one condition both builds share. The answers
were the same, but a kernel without `trust-store` compiled different instructions for that function, and the
measurement showed it. Now, **with the feature off, the kernel with the guard commits and the kernel without
them have identical `.text`, `.rodata`, `.rela.dyn`, `.got` and `.dynamic`**; `.data` differs in 52 words, each
the line number of a panic location in `write_guard_logic.rs` (resolved through its relocation), moved down by 5
or 19 lines.

*What each half does alone.* The type version without the guard change (`be469b625`): every kernel reports a
newer release's volume, and a kernel with `trust-store` mounts and reads a type-2 volume, but the guard does not
let it write one, so the record cannot be written and the two trust scenarios do not pass there. The guard
change without the type version would be a guard that accepts a superblock no mount accepts: harmless, and
pointless.

Its host tests cover both builds: type 2 is NeoFS's only with the feature, type 3 and type 0 never, and a type-2
superblock with a changed byte is damage.

**What was built and run.**

| Leg the PM asked for | Where | Result |
|---|---|---|
| A type-1 volume on the new kernel | `trust_store_power_cut`, last leg: the scenario's disk with its three superblock copies rewritten at type 1 | Mounts read-write; both copies absent; `trust_replace` refused (`UnsupportedType`); still absent after |
| A type-2 volume on the new kernel | `trust_store_private` and `trust_store_power_cut`, whose disks are now made at type 2 | Both pass, the host cross-check included |
| A type-2 volume on a feature-off kernel | new scenario `boot_neofs_newer_release` | Boot prints `this disk was installed by a newer release of LogansOS; it is not mounted and nothing on it is changed`, and never "no valid NeoFS superblock" |
| A damaged superblock | the same scenario: the type-2 superblock with one byte changed in its body, in its checksum, and at byte 12 itself | `InvalidSuperblock` each time, as before |
| The byte oracle | `hand_laid_superblock_at_each_type_version` in `tools/neofs-mkfs`; the bytes are in `docs/specs/neofs-format.md` 3.1a | The writer gives the hand-laid bytes at each version; they differ at byte 12 and in the checksum only |

The image builder makes a type-2 volume with `--variant kernel-objects` or `--type-version 2`.

**Not done:** the installer's own volume builder does not write type version 2 yet; that is rung 2b.3, where the
first record is written. `tools/neofs-inspect.py` reads a type-2 volume as it reads a type-1 one and does not
print the type version.

*Prior art for the field:* section 12.6.

### 12.5 The real writer under power cuts (revision 1's first obligation; relay 827 asked for it before the freeze)

**`trust_store_power_cut`.** Real records, NeoFS's real write path, and the record's real reader.

- **Records.** Ten, made by `signed_manifest_core::trust`'s own state changes from a fixture chain of nine signed
  roots (`tools/signed-manifest-tests/fixtures/trust-chain-9.bin`; a host test holds the file to the chain the
  record's tests sign). The kernel links `signed-manifest-core` as an optional dependency that only this
  scenario's feature turns on. Sizes run from the smallest record (10,323 bytes) to the largest (171,011 bytes,
  eight rotations) and back.
- **Writes.** Eleven: the install's two (above), then each record to the copy `select` names. Each is
  `NeoFs::trust_replace` on a mount of its own.
- **The device** (`kernel/src/drivers/block/cut_device.rs`) keeps the medium in memory over the scenario's disk,
  which it only reads. It separates sectors that were flushed from writes still pending, and counts every write
  and every flush as one event.
- **The cut.** Each write is first run whole, to count its events (the mount's included). Then it is run again
  once per event with the power going at that event: the event is answered with an error, and so is everything
  after it.
- **The states checked after each cut:** nothing since the last flush; the cut write half on; the cut write whole
  (which is also "everything before the next event"); and two arbitrary subsets of the unflushed writes, for a
  device with a volatile cache that kept some and not others.
- **The check.** For each state the volume is mounted cold, read-only, both copies are read, and the record's own
  `select` chooses. It must choose the record from before the write or the one being written; where there was
  none before, none or the new one; and if the write had reported success, the new one. A volume that does not
  mount, a copy that does not read, or any other record, fails the scenario.

**Result. Every cut left the record from before the write or the record being written.** The gate's run sweeps
five of the eleven writes and writes the other six whole:

| Write | Record | To | Device events | Swept |
|---|---|---|---|---|
| 1 | generation 1, 10,323 bytes (the install) | copy A, created | 82 | every event |
| 2 | generation 1 again (the install) | copy B, created | 82 | every event |
| 3 | generation 2, 10,323 bytes | copy B, replaced | 82 | every event |
| 4 | generation 3, 171,011 bytes (growth to the largest) | copy A | 402 | every event |
| 5 to 10 | generations 4 to 9, 171,011 bytes each | alternating | 402 each | written whole, then read back |
| 11 | generation 10, 10,323 bytes (shrink to the smallest) | copy B | 82 | every event |

730 cuts, 2,150 post-cut states: 1,685 held the record from before, 465 the new one, none anything else, and
every one mounted and read. The scenario then shows 12.2's damage result. It took 570 s of QEMU on this machine
(with another scenario's runs sharing it for part of that); its timeout is 1,500 s.

**The largest record replacing the largest** (write 6) is not in the gate's run, for time: each post-cut check is
a cold mount that hashes both copies, and the dev-profile kernel is slow at it. An earlier run of this round swept
it too before running out of time in a later write: 402 events, 1,198 states, all the old record or the new
(1,050 cuts and 3,110 states in that run). `neo-test-trust-store-cut-all`, run by hand, sweeps all eleven; a
complete run of it is not in this note.

**What the event count says about the store.** A write of the smallest record is 82 device events and of the
largest 402, the mount's own included. So the claim "the copy holding the current record is never written" is
tested against a few hundred real block writes per record, not against the model's idea of them.

**What it does not show.**
- The device is a model. A sector is whole or absent; nothing outside the written sectors is damaged; a flush the
  device answered did happen. A real disk can break each of these.
- Recovery is a read-only mount. The scenario does not mount the cut volume read-write and write the next record
  on top of it.
- One history. Other orders of the same changes (an abandoned update, a slot written twice) are in the record's
  host model and not here.
- virtio-blk is read, never written, in this scenario; no real device's write path is exercised.

### 12.6 Prior art for a filesystem object only the kernel uses, and for the version field

Read at the raw file host on 2026-12-13. Nothing is copied from any of them; the GPL and CDDL sources are read for
the principle only. Commit dates are not obtainable from that host in this session, so each row gives the file's
SHA-256 prefix as read.

| Project, file | Licence | What it does | What we take |
|---|---|---|---|
| Linux ext4, `Documentation/filesystems/ext4/special_inodes.rst` (`21f412349dbf67e0`) | GPL-2.0 (principle only) | Reserves inode numbers 1 to 10 for the filesystem's own use (journal, quota, resize) and keeps other internal inodes "not referenced from standard directory hierarchy", "generally reference[d] from the superblock" | **The other way to do this.** ext4 keeps its private objects out of the namespace altogether. We keep ours in the root directory and refuse it there. Section 8, second row, is why: a superblock pointer needs a superblock change and a second owner for blocks in the free-map check. A reviewer may weigh that differently |
| Linux ext4, `Documentation/filesystems/ext4/super.rst` (`85442d4267c1d66d`) | GPL-2.0 (principle only) | Three feature sets in the superblock. For the incompatible set: "if the kernel or fsck doesn't understand one of these bits, it should stop" | The rule of 12.4: a reader that meets a feature it does not know stops, and can say why, because the field is in a superblock it could otherwise read. One version byte is enough for one feature; a bit set is the shape to move to if there is ever a second |
| littlefs, `SPEC.md` (`6dd74dfc58ac9358`) | BSD-3-Clause | Superblock version: major in the upper 16 bits, minor in the lower | The same idea with two levels: a minor a reader may ignore, a major it must not. Not needed for one change |
| RedoxFS, `src/header.rs` (`8425a860375dd865`) | MIT | The header's version must equal the reader's, else the header is invalid | Where NeoFS is today: newer and damaged look the same |
| OpenZFS, `include/sys/dmu.h` (`34abc538c9111a69`) | CDDL-1.0 (principle only; not on our vendoring list) | Pool-wide objects live in a meta object set, outside every dataset's namespace, found from a fixed object number | The same "outside the namespace" answer as ext4 |
| Trusted Firmware-M, `docs/design_docs/services/tfm_its_service.rst` (`e9ae4e8ca154f6c0`) | BSD-3-Clause | Internal Trusted Storage: a small store the secure side owns, separate from the filesystem applications use, named as the place for "rollback counters" | The separation of owner, which decision 3(e) gets by kind inside NeoFS and TF-M gets with a separate store. Section 8's third row is that alternative |

None of them is a Rust `no_std` component we could take, and the mechanism here is forty lines inside NeoFS's own
functions, so writing it ourselves is justified.

### 12.7 The kill-switch bar (point 4)

**The feature-off kernel's code and constants are byte for byte the kernel's from before this rung.** What
differs is line numbers in panic messages.

How it was made so: revision 1 reshaped two functions for both configurations. Round 2 rebuilt
`kernel/src/fs/neofs/inode.rs` from the version before the rung and added only lines under
`#[cfg(feature = "trust-store")]`, so with the feature off the compiler sees the same tokens.

How it was checked: two dev kernels built with the feature off and the same build identifier, one at the commit
before the rung's first kernel change and one at this round's head, compared section by section.

| Section | Before | After |
|---|---|---|
| `.text` (3,076,100 bytes) | | identical |
| `.rodata` (191,705 bytes) | | identical |
| `.rela.dyn`, `.got`, `.dynamic` and every other loaded section but one | | identical |
| `.data` (160,400 bytes) | | 569 four-byte words differ, and nothing else |
| The debug sections (not loaded) | | differ |

Every one of the 569 words is the line number of a panic location (`core::panic::Location`: a pointer to the
file name, its length, the line, the column). Each was resolved through its relocation to the file it names:

| File | Words | Lines moved down by |
|---|---|---|
| `kernel/src/fs/neofs/inode.rs` | 357 | 5 to 284 |
| `kernel/src/fs/neofs/format.rs` | 81 | 28 |
| `kernel/src/fs/mod.rs` | 72 | 4 to 78 |
| `kernel/src/mm/heap.rs` | 19 | 2 |
| `kernel/src/drivers/block/mod.rs` | 18 | 2 |
| `kernel/src/fs/neofs/mount.rs` | 17 | 31 |
| `kernel/src/arch/x86_64/syscall.rs` | 5 | 2 |

Those are the seven files that gained lines above existing code: gated code in five, a gated module line in
`block/mod.rs`, and in `heap.rs` a comment and one more test-only feature in a compile-time condition whose value
does not change. No column, file name or length differs.

**What this evidence does not cover:**
- It is the dev profile. The release profile was not compared.
- **It is true of this round's first two commits, and not of the head.** 12.4's diagnosis is now built, and the
  feature-off kernel differs by it, on purpose (12.4, "The kill-switch cost").

### 12.8 The policy epoch is the root's (the PM's ruling on relay 847, item 9)

This is a rule of the record and the verifier, not of the store. It is written here because the PM ruled it into
this round, and because it must be in before the record's format is frozen with the store.

**The problem (relays 824 and 847).** A manifest's policy epoch had only to be at least its root's and at least
the device's floor, and marking a release good stored the manifest's epoch as the new floor. So whoever holds the
release key could sign one release at the largest epoch, and after it was marked good no release at a lower epoch
was ever admitted again, a new release key or not. The sequence floor now recovers from that kind of attack
(plan section 19). The epoch did not.

**The ruling.** The policy epoch becomes **root-authoritative**: a release manifest's `policy_epoch` must
**equal** the `policy_epoch` of the authenticated root it is verified under. That is carried through admission and
through mark-good.

| Where | Today | With the ruling |
|---|---|---|
| `verify_release` | manifest epoch at least the root's and at least the device's | manifest epoch **equal** to the root's; the root's at least the device's |
| `Record::good` | takes the manifest's epoch; stores it if not below the floor and not below the new chain tip's own epoch | stores the new chain tip's own epoch. The argument can only be that value, so it goes, or stays as a check that must equal it |
| The record's rule 8 | the floor is not below the chain tip's epoch | the floor **is** the chain tip's epoch |
| `check_step` | the floor never falls | unchanged. Roots' epochs never fall along a chain (`advance`), so it follows |

So only the root can raise the epoch, by a rotation that both root pairs sign. A release signer cannot move it.

**No recovery path for a stored epoch that was already poisoned,** by the PM's ruling: nothing is installed
anywhere yet, so there is no such device. If one is ever wanted it is its own design, with its own authority and
its own power-cut tests.

**The byte layout does not change.** The header's `policy_epoch` field stays; its value is now determined by the
chain. The field in the manifest stays too: a signed manifest still states the epoch it was built for, and a
mismatch is a refusal with a name.

**Tests that change with it.** `a_key_change_does_not_lower_the_policy_epoch` shows today's limit and is replaced
by: a release whose epoch is above its root's is refused at admission; one below is refused; `good` leaves the
floor at the tip's epoch whatever a manifest said. The rung 2a tests that use a manifest epoch above the root's
as "accepted" change to "refused".

**Built** on `claude/ot129-pq-2b-1` at `02923754c` and brought into this branch; the record's layout note,
section 3b, is the rule as built, with its tests and four mutation controls.

### 12.9 What is still open before the format is frozen

1. **A read of this round** against relay 827's four points.
2. **12.8's epoch rule** is built on rung 2b.1 (`02923754c`) and out for a narrow review.
3. **12.4's type version** is built; it wants a read, the write guard's part above all.
4. **The install rule of 12.3** (both copies, then bootable) is rung 2b.3's to implement; it is stated here so the
   format's reviewer knows the root always has both entries.
5. **Rebase.** The branch is stacked on #115's head and on rungs 2a, 2b.0 and 2b.1. The close-gate and the full
   tier wait for those to land.
