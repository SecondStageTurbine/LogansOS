<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-129 rung 2b.3 — signed admission in the installer (design only)

**Date:** 2026-12-13. **Seat:** Q. **Status:** a design note. No code, no CI.
**Parent plan:** `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` (section 3, 4.2, section 7's row for 2b.3,
and section 20 for the functions it calls).
**Depends on:** 2b.2 (in review, relay 924), 2b.1a (parked on the write guard), the write-guard decisions
(`docs/THINK-2026-12-13-write-guard-table-wins.md`, r2 in review, relay 923). Section 8 lists exactly what waits
on those.

Code facts below were read on `claude/ot129-pq-2b-1a-r2` (the tree that has both the installer and the
kernel-private store). Nothing was built or run for this note.

## 1. What this rung does

Today the installer trusts its bundle because the bundle's BLAKE3 equals a value compiled into the kernel. After
this rung it also requires a release manifest signed by both algorithms under the root the kernel was built
against, checks every part of the bundle against that manifest, and leaves the installed volume with its first
trust record. Nothing is written to the target until all of that has passed.

What it does not do: updates, the second slot, the boot check, or what boots when a slot fails (2b.4, S13, S14).

## 2. What is there now

| Thing | Fact | Where |
|---|---|---|
| Who runs an install | A userland process holding `Handle::Installer` makes `SYS_INSTALL_RUN`. The install runs synchronously **on the caller's own 32 KiB kernel stack**, with interrupts enabled. There is no kernel thread | `arch/x86_64/syscall.rs` (`sys_install_run_impl`), `installer_ui.rs` |
| The bundle | Limine module `/install/bundle`, already in RAM; the installer never reads the boot medium | `installer.rs` |
| Its format | `NEOINST1`: a 32-byte header and 96-byte part entries (name, kind, offset, stored length, expanded length, BLAKE3). Five parts: two ESP templates, two slot maps, the NeoFS seed | `install_bundle_logic.rs` |
| Its pin | `LOGANSOS_INSTALL_BUNDLE_BLAKE3`, set by xtask at kernel build; checked at build (`check_staged`) and at run time (`load_bundle`) | `installer.rs`, `tools/xtask/src/install_bundle.rs` |
| The order | `preflight` (W0, no writes: load, claim, checks) → W1/W2 tables with the partition marked INCOMPLETE → W3 ESP → W4 seed, flush, mount through the claim, `grow` → W5 deployment files, read back → W6 complete tables. A failure stops; the disk classifies as incomplete and Finish redoes W3 to W6 | `drivers/block/install_logic.rs`, `installer.rs` |
| Kernel thread stacks | One size, 32 KiB; `Thread::new` takes no size | `sched/thread.rs` |
| A large stack that already exists | The inference stack: 256 KiB, mapped once at boot, guard pages both sides, entered by `run` / `run_checked` under a yielding lock, with a high-water reader | `mm/inference_stack.rs` |
| Verification's stack | 92.6 KiB measured for the kernel target in release, 155.7 KiB in dev, on the host and without interrupt frames. The verifier refuses to start with less than 176 KiB remaining; the constant to provide is 192 KiB | `Plans/RETURN-2026-12-07-seat-q-pq-2b-0-qualify.md`, `signed-manifest-core/src/verify.rs` |
| The record's store | `NeoFs::trust_read(copy)` / `trust_replace(copy, bytes)`: two kernel-private objects, `.neotrust.a` and `.neotrust.b`, one commit per write, refused unless the volume's superblock type version is 2. No production caller yet | `fs/neofs/inode.rs`, `mount.rs`, `dir_ops_logic.rs` |
| The seed | A prebuilt NeoFS image from `neofs-mkfs --variant arthur-memory`: **type version 1** | `tools/xtask/src/install_bundle.rs` |
| ML-DSA in the kernel | Not linked by any product feature. The kernel's only use of `signed-manifest-core` is the record decoder in one test scenario | `kernel/Cargo.toml` |

## 3. The design

### 3.1 Where verification runs: one dedicated stack, entered by the caller

Plan section 3 chose "in the kernel, on a stack made for it" and described a worker thread that callers hand work
to. The code suggests a smaller form of the same thing, and I recommend it:

- **One verification stack**, built the way the inference stack is: mapped once when the feature is on, 192 KiB
  usable plus headroom for interrupt frames (interrupts stay enabled during an install), guard pages below and
  above, a high-water reader.
- **Entered by the calling thread** with `run_checked`-style switching, under one yielding lock. The lock is the
  queue: one admission in flight, the next caller waits.
- The verifier is given that stack's real lowest address as its `StackBounds`, so too little stack is an error
  and never an overflow.

Why not a worker thread: nothing in the kernel today hands a request to a worker and waits for the answer, so
that would be a new sleep-and-wake hand-off, a new queue and a new thread, all for a job that has one caller and
is already synchronous. A lock around a stack switch has a precedent in the tree and fewer ways to go wrong.

What the plan asked of the worker still holds:

| Plan 4.2 / section 3 | With the stack-switch form |
|---|---|
| One writer of the record, one request at a time | The record is read and written only inside the locked section |
| No verdict for a state that was not persisted | The decision and the record write are one locked section; the caller gets the result after the write returns |
| The caller's memory is not visible to the verifier | The bundle is kernel memory already; for a later syscall that brings objects from userland (2b.4), the copy into a bounded kernel buffer happens before the lock is taken |
| The global thread stack size is not raised | It is not |

**This changes the plan's wording ("a worker"), so it is the first decision in section 9.** If the answer is "a
worker thread as written", the rest of this note stands and section 5's pitfall list grows.

### 3.2 How the signed manifest reaches the installer

- The bundle gains a **sixth part**, the signed release manifest (a `NEOSIG1` envelope, role release).
- The manifest's artifact list names **every other part and the `NEOINST1` table itself**, each by name, length
  and SHA-512 of its stored bytes. Nothing in the bundle is outside a signature.
- **Kinds:** the manifest format (rung 2a, cleared) has five artifact kinds and refuses any other. The installer's
  parts map onto them without a new kind, so 2a's byte oracle does not change:

  | Bundle part | Kind | Name in the manifest |
  |---|---|---|
  | The `NEOINST1` table (header and entries) | `BootImage` | `install.table` |
  | ESP template, 512-byte sectors | `BootImage` | `esp.512` |
  | ESP template, 4,096-byte sectors | `BootImage` | `esp.4096` |
  | The two slot maps | `BootImage` | `slots.512`, `slots.4096` |
  | The NeoFS seed | `SystemVolume` | `seed` |
  | The kernel file and the userland modules of the deployment | `Kernel`, `AppBundle` | their file names |
  | The pinned model and vocabulary | `Model` | their file names |

  The names are this note's proposal; the dispatch fixes them and gives the mapping a hand-laid byte example
  (the table bytes, the manifest's artifact entries for them, and the SHA-512 of each).
- **The deployment files** (the kernel and the userland modules) are not in the bundle: the installer gathers
  them from what booted. They are in the manifest too, and are checked the same way before anything is written.
- **The compiled anchor** is the root metadata object the kernel was built against, a constant in the image.
  Gate images are built against the test root in the repo's fixtures; a product image built against the test root
  is refused by the build (plan 4.6).
- **The BLAKE3 pin stays**, checked first as now. It is a second, independent check, not a replacement.

### 3.3 The decision: one more pure function

`admit_fresh(anchor, manifest object, product, platform, time if confirmed, stack)`, in `signed-manifest-core`
beside `admit`, host-tested like it. A fresh install has no record, so `admit` (which requires one, and a running
slot) is the wrong function. `admit_fresh`:

1. verifies the anchor under its own root pair;
2. verifies the manifest under that root: both signatures, the release key the root names, the manifest's epoch
   equal to the root's, product and platform, expiry when the time is known;
3. requires the manifest's **kernel root version to equal the anchor's version** (a bundle built against another
   root is refused: `fresh_install_base_is_manifest_anchor`);
4. requires `min_installed_sequence` to be 0 (there is nothing installed to apply over);
5. returns the verified release and the **first record**: slot A `good`, the anchor as the base, the manifest's
   sequence as the floor, the root's epoch, the manifest's SHA-512 (2b.1's `Record::first`).

It takes no rotations: a fresh install starts at the anchor.

### 3.4 Where it sits in the installer's order

| Step | Today | Added |
|---|---|---|
| W0 `preflight` (no writes) | Load the bundle, check the pin, parse the table, gather the deployment, claim, check the target | After the pin: find the manifest part; on the verification stack run `admit_fresh`; then check **every** bundle part and every deployment file against the manifest by length and SHA-512. Any failure refuses the install here, with the reason, before the claim writes anything |
| W1, W2 | Tables, partition INCOMPLETE | — |
| W3 | ESP | — |
| W4 | Seed, flush, mount through the claim, `grow` | The seed is a **type-2** volume (section 3.5) |
| W5 | Deployment files, read back by content hash | The signed manifest object is written into the slot (`deploy/A/`), where the boot check will read it (2b.4). Then the first record is written to both kernel-private copies with `trust_replace`, inside the locked section, and read back and compared |
| W6 | Complete tables | Unchanged, and it stays last: **an install is complete only if its record is on the disk** |

- "Checks each part's SHA-512 as it copies" (plan section 7): the bundle is in kernel memory and does not change,
  so every part is checked once, in W0, before any write. W5's existing read-back still proves what reached the
  disk. The dispatch says this in place of "as it copies".
- **Power cut:** before W6 the disk is incomplete and Finish redoes W3 to W6. The record write is repeatable: the
  same inputs give the same generation-1 record, byte for byte. A cut between the two copies leaves one copy,
  which `select` accepts and the redo rewrites.
- **"Mark good" is the end of a successful install**, not a first boot (plan section 7). One slot, no fallback:
  if the installed system does not boot, the installer is run again. A stated limit.

### 3.5 The seed becomes a type-2 volume

`trust_replace` refuses a type-1 volume, and the seed is type 1 today. So with this feature the seed is built with
type version 2 (`neofs-mkfs` already has `--type-version 2`), and the kernel that installs it has `trust-store`.
Consequences are in section 8: the write guard does not arm a type-2 volume today.

### 3.6 Features and the kill-switch

- One kernel feature (name for the dispatch; `signed-install` here) = `installer` + `trust-store` +
  `signed-manifest-core`'s verify half.
- **Build kill-switch (I-2):** with the feature off, the kernel and the installer are what they are today: no
  change to any other crate's resolved features, and the installer's serial transcript and the installed disk
  byte for byte the same as `main`'s on `install_fresh`. Checked the way rung 0b checked `pq`.
- **Run-time kill-switch:** there is none that loosens. With the feature on, an unsigned bundle is refused; no
  setting installs it anyway.

## 4. Tests the build owes

**Host** (`signed-manifest-tests`): `admit_fresh` positives and one refusal per gate (one signature, wrong key,
wrong role, wrong epoch, wrong product, wrong platform, expired with a confirmed time, kernel root not the
anchor's, `min_installed_sequence` not 0); the first record through 2b.1's rules; the byte example of the
bundle-to-manifest mapping; mutation controls.

**xtask** (host): the bundle builder writes the sixth part; `check_staged` refuses a bundle whose manifest does
not verify under the image's anchor or does not name every part.

**QEMU** (VM only, as the installer is), each driven like `install_fresh`:

| Scenario | Bundle | Expected |
|---|---|---|
| `install_signed` | Signed, complete | Installs; both record copies decode to the expected first record; the manifest object is in the slot; the volume is type 2 |
| `install_unsigned` | No manifest part | Refused in W0; no write is submitted to the target |
| `install_one_signature` | Each signature damaged in turn | Refused; untouched |
| `install_wrong_root` | Signed under another root | Refused; untouched |
| `install_wrong_platform` | Platform label changed, correctly signed | Refused; untouched |
| `install_damaged_part` | One byte of the seed changed, pin recomputed so only the manifest catches it | Refused; untouched |
| `install_signed_power_cut` | Cut after one record copy, then Finish | Completes; one record, two copies |
| Existing `install_*` with the feature off | — | Unchanged |

Each refusal scenario has a control build that skips the new check and must then fail.

## 5. Standing rules

- **Gate tier:** kernel-touching. It adds a stack and a lock used from a syscall path, so it is treated as
  SMP-core: `full-alone`, an AAG with a lens from another model family, and the pitfall bank.
- **Pitfall bank** (`docs/concurrency-pitfalls.md`), classes the dispatch must answer with a discriminator each:
  a yielding lock held across block I/O (the record write is inside it); interrupts arriving on the borrowed
  stack; the lock taken on a path that can already hold it; a thread killed while on the borrowed stack (the
  force-kill classes); the stack's mapping and guard pages across CPUs. With a worker thread instead: add the
  sleep-and-wake hand-off and the lost-wakeup classes.
- **I-14:** no driver, no DMA path, no ISR lock is added. The installer's writes go through the claim as now.
- **Byte oracle:** the bundle-to-manifest mapping (3.2). The record's and the manifest's own oracles are 2b.1's
  and 2a's, unchanged.
- **Prior art:** no new source. The designs are those surveyed for 2a and the 2b plan (TUF's roles and root
  chain; Android Verified Boot's stored state). The stack-switch form copies this tree's own inference stack.
- **Nothing weakened:** the BLAKE3 pin and every existing install refusal stay.
- **Stack measurement:** the high-water mark on the real stack, in the kernel, under interrupts, in dev and
  release, reported in the RETURN. The host figures above are not that.

## 6. Failure modes this design expects

| If | Then |
|---|---|
| The dev build's 155.7 KiB plus interrupt frames does not fit 192 KiB | The verifier refuses to start (`StackTooSmall`) and the install is refused with that reason; the stack is sized from the in-kernel measurement before the rung closes |
| The record write fails after the deployment is written | The install fails before W6; the disk is incomplete; Finish retries |
| The manifest names a part the bundle lacks, or the bundle has a part the manifest does not name | Refused in W0: both directions are checked |
| A type-2 seed meets a kernel without `trust-store` | That kernel reports a newer release's volume and does not mount it (2b.1a's rule) |

## 7. Order of work, in dependencies

1. `admit_fresh` and the mapping's byte example, host only. Needs 2b.2 cleared. No QEMU.
2. The verification stack, with its in-kernel measurement and a scenario that verifies the fixture manifest on
   it. Needs nothing from the guard.
3. The bundle's sixth part and xtask's checks. Host and build only.
4. The installer's W0 checks and the refusal scenarios. Needs 1 to 3.
5. The type-2 seed, the record write and `install_signed`. **Needs 2b.1a landed, which needs the guard
   decisions** (section 8).

Steps 1 to 4 do not touch the guard and could be built and gated before the guard is settled, as a rung that
verifies and refuses but does not yet write a record. Whether to split it that way is decision 2.

## 8. What is blocked on the write-guard decisions

So nothing is forgotten when they are made. "The guard" is `kernel/src/drivers/block/write_guard_logic.rs`.

| # | Item | Why it waits | Where it stands |
|---|---|---|---|
| 1 | **The guard recognises a type-2 superblock** (with `trust-store`) | Relay 892 failed the change; no guard change lands without J.c.'s word | Reverted on `claude/ot129-pq-2b-1a-r2` (`c80677919`, `55b13094d`). Designed as r2's section 4.7: one validator, type ceiling from a constant shared with mount, the only addition over `main`, for NeoFS claims only |
| 2 | **The same for a typed partition** | An installed system's volume is a NeoFS-typed GPT partition; `partition_claims` uses the same validator. With a type-2 seed and today's guard, **an installed system could not write its own volume at all** | Not yet written anywhere but here and r2 4.7. It is why step 5 above cannot land first |
| 3 | The two `trust-store` feature declarations in `tools/xtask` and `tools/block-guard-logic-tests` | They exist only so those crates compile the guard's file once it names the feature | Reverted with item 1 |
| 4 | The guard's host tests for type 2: type 2 is ours only with the feature; type 0 and 3 never; mixed copies refused; both feature states | Part of item 1's change | Written once, reverted; r2 section 10 lists them as owed |
| 5 | The feature-off kernel measured against `main` after the guard change | The first form of the change altered the feature-off function; the measurement caught it | To be repeated on the guard build |
| 6 | `trust_store_private` | Its first write is refused by `main`'s guard on a type-2 volume, and it has no guard-off form | Fails at `9b3d598f7`; passes again when item 1 lands |
| 7 | Rung 2b.1a landing at all | Items 1 and 6 | Parked at `9b3d598f7` |
| 8 | **The kernel-private objects under r2's rule X** | r2 arms a volume only when a read-only mount's verified tree accounts for its blocks. The two record objects are a new inode kind (4) at the root: mount's walk, its live set, and the host verifier (`neofs-mkfs verify`) must all count their blocks, or the guard would see record blocks as unaccounted space | A requirement on the guard build and on 2b.1a's mount code; not checked yet. The r2 model uses type-1 mkfs volumes with no private objects |
| 9 | **When the record may be written after boot** | Under r2 a volume is writable only after its read-only mount hands the guard a witness. Any record write (2b.4's updates, mark good) must come after that | A sequencing rule for 2b.4; the installer is not affected, since it writes under its own claim |
| 10 | The installed volume passing r2's copies rule | r2 refuses copies that disagree. The installer's `grow` rewrites all copies in one commit under the claim, so a completed install agrees; a cut inside `grow` is finished by Finish, under the claim | To be shown by `install_signed_power_cut` and the existing stop-and-finish scenarios on the guard build |
| 11 | `usb_persist_*` and `vm_one_disk_*` with a type-2 volume | They arm through the partition rule (item 2) | Only if those images move to type 2; they need not in this rung |
| 12 | The installer writing the first record | Needs items 1, 2 and 7 | Step 5 of section 7 |

Not blocked by the guard: 2b.2 (host only); steps 1 to 4 of section 7; `trust_store_power_cut` (its writes go to a
model device and it passes with `main`'s guard).

## 9. Decisions wanted

1. **A stack entered under a lock, or a worker thread** (3.1). Recommended: the stack and lock. It changes the
   plan's word "worker", keeps every property the plan asked of it, and follows a pattern the tree already has.
2. **Split the rung** (section 7): "verify and refuse" first (steps 1 to 4, no guard dependency), "write the
   record" after the guard is settled. Recommended, so the lane does not stand still behind the guard.
3. **The names and kinds of the bundle's parts in the manifest** (3.2). Recommended as tabled, with no new
   artifact kind, so rung 2a's cleared format is untouched.
4. **Check parts once in W0 instead of "as it copies"** (3.4). Recommended: the bundle is immutable kernel memory,
   and checking before the first write is stricter than checking during it.
