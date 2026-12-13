<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-129 rung 2b.3 — signed admission in the installer (design only, revision 2)

**Date:** 2026-12-13. **Seat:** Q. **Status:** a design note. No code, no CI, nothing built or run for it.
**Revision 1** (`723c8358b`) was failed by relay 933 (`Plans/RETURN-2026-12-13-pq-2b-3-note-janus.md`): it passed
fresh admission and the inventory of guard dependencies, and failed the description of today's interrupts, the
stack and its lock, the artifact list, the ordering around the record, the split, and the completeness of tests
and prior art. Section 10 maps each finding to the change.
**Parent plan:** `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` (section 3, 4.2, 4.5, section 7's row for
2b.3, section 20 for the functions).
**Depends on:** 2b.2 (in review), 2b.1a (parked on the write guard), the write-guard decisions
(`docs/THINK-2026-12-13-write-guard-table-wins.md`, in review). Section 8 lists what waits on those. **Nothing in
this note changes or needs a change to the block write guard beyond what section 8 lists as already waiting.**

Code facts were read on `claude/ot129-pq-2b-1a-r2` and checked against relay 933's citations on `main`.

## 1. What this rung does

Today the installer trusts its bundle because the bundle's BLAKE3 equals a value compiled into the kernel. After
this rung it also requires a release manifest signed by both algorithms under the root the kernel was built
against, checks everything it is about to install against that manifest, and leaves the installed volume with its
first trust record. Nothing is written to the target until all of that has passed, and a target that was cut off
before its record was written does not boot as an installed system.

Not in this rung: updates, the second slot, the boot check of 2b.4, what boots when a slot fails (S13, S14).

## 2. What is there now

| Thing | Fact | Where |
|---|---|---|
| Who runs an install | A process holding `Handle::Installer` makes `SYS_INSTALL_RUN`; preflight and install run synchronously on the caller's own kernel stack, 32 KiB | `arch/x86_64/syscall.rs:10503`, `installer_ui.rs:170`, `:183`, `sched/thread.rs:58` |
| Interrupts | **The syscall enters with interrupts off** (SFMASK clears IF) and nothing on the path to preflight turns them on. Individual waits inside the install open interrupt windows; the syscall as a whole is not "interrupts on". Revision 1 said otherwise | `syscall.rs:725`, `:928`, `:1516`; relay 933, item 1 |
| The bundle | Limine module `/install/bundle`, in RAM; found by `boot_modules::find` | `installer.rs:59`, `:133` |
| Its format | `NEOINST1`: a 32-byte header and 96-byte part rows (name, kind, offset, stored length, expanded length, BLAKE3). Five parts: two ESP templates, two slot maps, the NeoFS seed. The table is 32 + 5 × 96 = 512 bytes | `install_bundle_logic.rs` |
| Its pin | BLAKE3 of the whole module, compiled into the kernel (`LOGANSOS_INSTALL_BUNDLE_BLAKE3`): **the bundle is built before the kernel** | `installer.rs:61`, `:134`; `tools/xtask/src/install_bundle.rs:6`, `:20`, `:98` |
| What gets installed | The bundle's parts; the deployment (the running kernel file and four userland modules); and the pinned sources (model and vocabulary) | `installer.rs:166`, `:219`, `:240`, `:733` |
| The order | `preflight` W0 (no writes) → W1 backup table, W2 MBR and primary table, the NeoFS partition marked INCOMPLETE → W3 the ESP: loader, `limine.conf`, slot A's files → W4 seed, mount under the claim, `grow` → W5 deployment and pinned files, read back → W6 complete tables | `drivers/block/install_logic.rs:308-380`, `installer.rs:599-892` |
| **When the target becomes bootable** | **After W3**, not W6. The ESP then has a loader and a configuration naming `slot/A/kernel`. INCOMPLETE is read by our classifier and guard on the NeoFS partition; no loader looks at it | `installer.rs:599`, `:629`, `:661`; `tools/xtask/src/esp_template.rs:48`; relay 933, item 5 |
| After a cut | W1/W2: the table may be partial and classify as foreign or unreadable, so it is refused, not offered Finish. W3 to W5: incomplete, Finish redoes W3 to W6. W6: either table, both after W5 | `install_logic.rs:154`, `:206` |
| Kernel thread stacks | One size, 32 KiB | `sched/thread.rs:58` |
| A large stack that exists | The inference stack (MPL-2.0, in-tree; last changed at `c2223ebce`, 2026-12-03): 256 KiB, guard pages, entered by `run_checked`, which sets and restores IF itself. Its own header documents its limits: no stack probes, a timer-frame copy can fault at the guard, and a lifecycle wrapper that the inference syscall adds separately | `mm/inference_stack.rs:16`, `:28`, `:42`, `:263`, `:359` |
| Killing a thread | A thread parked on a token can be taken by the kill scan unless it is kill-protected; the ordinary in-syscall protection covers Ready threads only. A guard it held is dropped without its `Drop` | `sched/scheduler.rs:1390`, `:1651`, `:1655`; relay 933, item 2 |
| Verification's stack | 94,792 B (release) and 159,464 B (dev) for the kernel target, measured on the host with no interrupts. The verifier refuses to start with less than 176 KiB remaining; the constant to provide is 192 KiB | `Plans/RETURN-2026-12-07-seat-q-pq-2b-0-qualify.md`; `signed-manifest-core/src/verify.rs` |
| The record's store | `NeoFs::trust_read` / `trust_replace`: two kernel-private objects, one commit and sync per write, refused unless the superblock's type version is 2 | 2b.1a: `fs/neofs/inode.rs`, `mount.rs` |
| The seed | `neofs-mkfs --variant arthur-memory`: type version 1 | `tools/xtask/src/install_bundle.rs` |

## 3. The design

### 3.1 Where verification runs: one stack, held only for the signature check

Revision 1 held a dedicated stack and a yielding lock across the whole admission, record write included. Relay
933 showed what that costs: a holder parked in the record's I/O can be killed with the lock held, an interrupt at
the deepest frame is not covered by the entry check, and the lock's scope was stated two ways. The revision
shrinks what the stack and its lock are for until those problems cannot arise.

**The rule: the borrowed stack is held for the two signature checks and nothing else.**

| Property | Rule |
|---|---|
| What runs on it | `TrustedRoot::anchor` and the manifest's two signatures (the part of `admit_fresh` that needs the stack). Pure computation over kernel memory. No I/O, no allocation that can sleep, no park, no call back into the installer |
| Interrupts | **Off for the whole time on the borrowed stack**, set and restored by the runner itself, as `run_checked` sets its own state. So no timer frame ever lands on it, the thread cannot be preempted, migrated or killed while on it, and it cannot be entered again |
| The lock | A plain spin lock taken with interrupts off, one global stack. A second caller on another CPU spins for the length of one verification. Nobody parks holding it, so there is no holder to kill and no waiter to orphan |
| Everything else | SHA-512 of the parts, the claim, every write and the record run on the caller's ordinary stack, outside the lock, exactly as the installer runs today |
| Size | 192 KiB usable (the verifier's own requirement: it refuses below 176 KiB remaining), one guard page below and one above. Against the dev figure of 159,464 B that leaves 37,144 B, with no interrupt frames to budget for |
| NMI, machine check, double fault | The build must show these run on their own stacks (IST). If any does not, its frames land here, and the 37 KiB is what is left for them: that is then measured and stated |
| Overflow | Runs into the guard page: a kernel page fault and a stop, never a silent overwrite. **It is not reported as `StackTooSmall`** (revision 1 was wrong): that error is only the entry check |
| How long interrupts are off | **Measured for the code, not in a kernel** (below): about 0.8 ms in a release build, about 1.2 ms in a dev build with the crypto crates optimised, **about 70 ms in a plain dev build**. So the rule needs the crypto crates built optimised in dev, as the tree already does for other crypto; then one timer period (10 ms at 100 Hz) is not reached on hardware of this class |

**The measurement, and what it is worth.** The two checks on the fresh path (`TrustedRoot::anchor`, then
`verify_release`: two Ed25519 and two ML-DSA-87 verifications over the fixture objects) were compiled for the
kernel's target (`kernel/x86_64-neoplutarch.json`, the serial curve backend, `build-std`) as rung 2b.0's stack
probe is, linked into a host program and timed there, 20 calls each, on this seat's machine (a 2.1 GHz Xeon
virtual CPU, 4 cores, otherwise idle):

| Build | Best | Mean | Stack used |
|---|---|---|---|
| release (LTO, one codegen unit) | 0.76 ms | 0.81 ms | 94,776 B |
| dev, every dependency at `opt-level = 3` | 1.15 ms | 1.21 ms | 66,152 B |
| dev, as the workspace builds it today | 67.0 ms | 76.9 ms | 159,128 B |

What this is not: it is not a kernel run. No kernel on any branch links these checks yet, so there is no QEMU
number. It is the same machine code the kernel would run, on a host CPU, with caches warm after the first call
and no interrupts to hold off. Uncertainty, stated as assumptions:

- **Another CPU:** slower or faster by its integer speed; a low-power laptop core at half this speed gives about
  1.6 ms release.
- **Under QEMU without hardware virtualisation** (how the gate runs scenarios): emulation of integer-heavy code
  is commonly ten to thirty times slower. That is an assumption, not a measurement: it would put the optimised
  builds at roughly 10 to 40 ms of guest time, and the plain dev build at one to two seconds. Guest time with
  interrupts off there is not wall-clock harm to a user, but any check in the kernel that reads elapsed time
  against missed ticks would see it.
- **Cold caches, first call:** the best and the mean above differ by 5 to 15 percent.

**Against the pitfall bank** (`docs/concurrency-pitfalls.md`):

| Entry | What it warns of | Here |
|---|---|---|
| CP-74 | A long computation inside a syscall with interrupts off: CPU 0 took no tick for 29 seconds on the Zenbook; fixed by moving the work to the inference stack with interrupts on | The same class at a different scale: about a millisecond when optimised, under one timer period. **In a plain dev build it is about seven timer periods**, which is CP-74 in small. So: the crypto crates are built at `opt-level = 3` in dev (the workspace already does this for `argon2`, `blake3` and others, for the same kind of reason), and a scenario asserts the tick count across one verification, as `boot_model_load_ticks` does for the model load |
| CP-63 | One shared deep stack entered by two threads; a spin lock held across a seconds-long call so that waiters spin with interrupts off | One stack, entered under the lock, held for about a millisecond; a waiter on another CPU spins for that long, not for seconds |
| CP-2, CP-37 | An interrupts-off spin waiting for something this CPU must service; a spin lock taken both with interrupts on and off | The lock is always taken with interrupts off, and nothing under it waits for an interrupt, I/O or another CPU |
| CP-91 | Work under a global interrupts-off lock that triggers a TLB shootdown, which waits on a CPU spinning with interrupts off | Nothing under the lock frees memory mappings; the stack is mapped once at boot. A shootdown started elsewhere waits at most one verification for this CPU to answer |
| CP-73 | Interrupts-off sections back to back with no instruction at IF=1 between | One section per install; not in a loop |

**The rule this gives decision 1:** interrupts off is acceptable for an optimised build (about a millisecond).
It is not acceptable for the plain dev build (about 70 ms), so the dev profile's `opt-level` for the verifier's
crates is part of the rung, and the stack figure to size against changes with it (66 KiB to 95 KiB instead of
159 KiB). The in-kernel time and tick count are still measured in the build; if they are not near these, the
interrupts-on form is designed first.

**The record is not written under this lock.** In this rung the only writer of the record is the installer,
under its install claim, on a volume nothing else has mounted; the claim is what makes it one writer. The parent
plan's "one writer, one request at a time" for records written after boot (updates, mark good) is 2b.4's, and
needs its own serialisation that is safe to park under. That is stated here so it is not assumed to exist.

**Against the parent plan's worker (decision 1):**

| The plan asked | Here |
|---|---|
| Enforcement in the kernel, on a stack made for it | Yes |
| The global thread stack size is not raised | It is not |
| One verification at a time, bounded memory | One at a time by the spin lock. The inputs are the compiled anchor and the manifest module, both kernel memory of bounded size (the envelope's own limits); no caller-supplied buffer is held while waiting |
| No verdict for a state that was not persisted | The verdict here is "the manifest is authentic", which has no state. The persisted thing is the record, written later under the claim; an install is not reported complete unless it was written (3.4) |
| A worker's independent lifetime | Not needed: nothing outlives the call, and the call cannot be interrupted |

### 3.2 How the signed manifest reaches the installer, without a cycle

Revision 1 put the manifest inside the bundle as a sixth part and had it name the bundle's table. Relay 933
found two cycles in that: the table's sixth row would hold the manifest's hash while the manifest holds the
table's; and the kernel holds the bundle's hash while the manifest inside the bundle holds the kernel's.

**The manifest is a second boot module, outside the bundle.**

- `/install/bundle` stays exactly what it is: `NEOINST1`, five parts, a 512-byte table. Its pin stays.
- `/install/manifest` is the signed release manifest (`NEOSIG1`, role release). The pin does not cover it; its
  two signatures do.
- **Build order, each step using only what came before:** the bundle → its BLAKE3 pin → the kernel (which
  carries the pin and the anchor) → the manifest (which names the kernel) → the image. No step feeds back.

**What the manifest names: everything the installer installs, and nothing else is installed.**

| What | Kind | Name | Bytes hashed |
|---|---|---|---|
| The `NEOINST1` table | `BootImage` | `install.table` | The module's first 512 bytes: header and five rows, as stored |
| Each bundle part | `BootImage`; the seed is `SystemVolume` | `esp.512`, `esp.4096`, `slots.512`, `slots.4096`, `seed` | The part's stored bytes |
| The kernel file | `Kernel` | its file name | The file |
| The four userland modules | `AppBundle` | their file names | Each file |
| The pinned model and vocabulary | `Model` | their file names | Each file |

No new artifact kind, so rung 2a's cleared format is untouched. The names are this note's proposal; the dispatch
fixes them with a hand-laid byte example (the 512 table bytes, the manifest's entries, each SHA-512).

**Completeness is checked in both directions, by the installer, not assumed:** every bundle part, the table, every
deployment file and every pinned source must be found in the manifest with the right length and SHA-512; and
every artifact in the manifest must be one of those. `check_artifact` checks only the artifact it is asked about,
so the loop over both lists is the installer's, with its own tests.

The compiled anchor is the root metadata object the kernel was built against. Gate images use the test root in
the repo's fixtures; a product image built against the test root is refused by the build (plan 4.6).

### 3.3 The decision: `admit_fresh`

A pure function in `signed-manifest-core` beside `admit` (relay 933 passed this part):

1. the anchor verifies under its own root pair;
2. the manifest verifies under that root: both signatures, the release key the root names, the manifest's epoch
   equal to the root's, product and platform, expiry when the time is confirmed;
3. the manifest's kernel root version **equals** the anchor's version;
4. `min_installed_sequence` is 0;
5. it returns the verified release and the first record (2b.1's `Record::first`: generation 1, slot A good, the
   anchor as base, the manifest's sequence and hash, the root's epoch).

**It cannot tell whether a disk is fresh, and must never be used to decide that.** The installer's own
classification does: only a blank disk (fresh) or an incomplete one (Finish) is accepted, and an installed disk
is refused in both modes, whether or not its record can be read (`install_logic.rs:177`). There is no "no record,
so fresh" rule and no syscall that resets a record. An owner who erases a disk and installs older signed media
has replaced its history; the parent plan accepts that as the limit of a disk in the owner's hands (4.6).

### 3.4 The installer's order, and when the target may boot

| Step | Today | With this rung |
|---|---|---|
| W0 `preflight`, no writes | Load the bundle, check the pin and the table, gather the deployment and pinned sources, claim, check the target | After the pin: find the manifest module; `admit_fresh` (its signature checks on the borrowed stack); then the two-way inventory of 3.2 with SHA-512 over every item. Any failure refuses the install with its reason. Nothing has been written |
| W1, W2 | Tables, partition INCOMPLETE | Unchanged |
| W3 | ESP: loader, configuration, slot A | Unchanged in what is written. See "the boot barrier" below |
| W4 | Seed, mount under the claim, `grow` | The seed is a type-2 volume (3.5) |
| W5 | Deployment and pinned files, read back | Then the signed manifest object is written into the slot (`deploy/A/`), for the boot check of 2b.4. **Then the record:** `trust_replace` to copy A, sync; to copy B, sync; both read back and compared. **If any of that fails, the install fails here and W6 does not run** |
| W6 | Complete tables | Unchanged, last |

**The boot barrier.** Between W3 and the record becoming durable, the target has a loader and a kernel and no
record. The parent plan (4.5) requires either that the target is made bootable only after the record is synced,
or that an incomplete installation refuses to boot. The ESP is written as a whole template, so making it
bootable last would mean taking the template apart; the second form is a small, checkable rule:

- **A kernel with this feature, booting from a disk whose LogansOS NeoFS partition has INCOMPLETE set, stops
  before starting any userland**, with a plain message on screen and serial: the installation was interrupted;
  boot the installer and choose Finish. It mounts nothing and writes nothing.
- The check reads the GPT entry's attribute through the existing GPT reader. It is not a guard change: the guard
  already refuses writes to an INCOMPLETE partition; this stops the boot as well.
- W6 clears INCOMPLETE only after the record is durable, so: **INCOMPLETE clear ⇒ the record was written and
  synced; INCOMPLETE set ⇒ the installed kernel does not run a system.**
- What it does not cover: a kernel without this feature placed on that ESP, or another OS's loader. Those are
  not ours to stop.

**Every cut, by where it falls:**

| Cut during | The target afterwards | What the installer offers | If booted |
|---|---|---|---|
| W1, W2 | A partial or unreadable table | **Refused** as unrecognised (not Finish); the owner chooses the disk again as blank only by erasing it | Nothing of ours to boot |
| W3 | ESP partly written, partition INCOMPLETE | Finish | May not boot; if the kernel loads, the barrier stops it |
| W4, W5 before the record | A bootable ESP, a volume with no record, INCOMPLETE | Finish | The barrier stops it |
| Between the record's two copies | One copy, INCOMPLETE | Finish rewrites both (the same generation-1 record, byte for byte) | The barrier stops it |
| W6 | One table complete, one not; the record durable | The table rules pick the valid one | Boots, with its record, or is stopped, never a system without a record |

"Mark good" in this rung is the end of a successful install. One slot, no fallback: if the installed system does
not boot, the installer is run again.

### 3.5 The seed becomes a type-2 volume

`trust_replace` refuses a type-1 volume. With this feature the seed is built with type version 2 and the
installing kernel has `trust-store`. Section 8: the write guard does not arm a type-2 volume today, so an
installed type-2 system could not write its own volume until that is settled. The installer itself writes under
its claim and is not affected.

### 3.6 Features and the kill-switch

- One kernel feature (`signed-install` here) = `installer` + `trust-store` + the verify half of
  `signed-manifest-core`.
- **Build kill-switch (I-2):** with it off, no other crate's resolved features change, and `install_fresh`'s
  serial transcript and installed disk are byte for byte `main`'s.
- **Run time:** no switch loosens. With the feature on, a bundle without a valid manifest is refused.

## 4. Splitting the rung (decision 2)

Steps that need nothing from the guard: `admit_fresh` and the mapping's byte example; the borrowed stack and its
measurements; xtask building and checking the manifest module; the installer's W0 checks.

Relay 933's point: an installer with only those steps, given a **valid** bundle, would pass W0 and then install
through W6 with no record. So the first half is defined to be unable to install:

- **First half, "verify only":** the W0 checks run, and `SYS_INSTALL_LIST` reports the verdict. `SYS_INSTALL_RUN`
  with this feature and without the record half **refuses every bundle before W1, a valid one included**, with the
  reason "this build verifies and cannot yet install". It returns no prepared state, keeps no claim, writes
  nothing. Tested through both syscalls with a valid bundle: no write submitted, no record, no completion.
- **Second half:** the type-2 seed, the manifest object and the record in W5, the boot barrier, `install_signed`.
  Needs 2b.1a landed and the guard decisions (section 8).

With that definition the split is useful. Without it, it must not be done.

## 5. Tests the build owes

**Host** (`signed-manifest-tests`): `admit_fresh` positives and one refusal per gate (each signature, wrong key,
wrong role, wrong epoch, wrong product, wrong platform, expired with a confirmed time, kernel root not the
anchor's, `min_installed_sequence` not 0); the first record through 2b.1's rules; the mapping's byte example;
the two-way inventory as a pure function, with an item missing from each side; mutation controls.

**xtask** (host): the manifest module is built after the kernel; `check_staged` refuses an image whose manifest
does not verify under the image's anchor, or does not match the inventory in either direction.

**The stack, in the kernel:** high-water use in dev and release on the real path; the time interrupts are off;
a bound too short by one page is refused at entry; two CPUs entering at once both get correct verdicts; the
stack's mapping and guard pages are visible on every CPU; NMI and machine-check frames go to their own stacks.

**QEMU** (VM only), driven like `install_fresh`. For each mutation the outer BLAKE3 pin is recomputed where
needed, so the manifest check is what refuses and not the pin:

| Scenario | Input | Expected |
|---|---|---|
| `install_signed` | Signed, complete | Installs; both record copies decode to the expected first record; the manifest object is in the slot; the volume is type 2; INCOMPLETE clear |
| `install_unsigned` | No manifest module | Refused in W0; no write submitted |
| `install_one_signature` | Each signature damaged in turn | Refused; no write |
| `install_wrong_root` | Signed under another root | Refused; no write |
| `install_wrong_platform` | Platform changed, correctly signed | Refused; no write |
| `install_damaged_part` | One byte changed, in turn, in: the table, each bundle part, a deployment file, the model, the vocabulary | Refused; no write |
| `install_inventory` | A manifest that omits an installed item; a manifest that names an item not present | Both refused; no write |
| `install_signed_power_cut` | A cut at every write and flush boundary of W1 to W6, including between the record's copies; after each, classify, and boot the target | The table in 3.4, row for row. Booting after W3, W4 and inside W5 is stopped by the barrier |
| `install_record_write_fails` | The record's write or read-back made to fail | The install fails; W6 does not run; INCOMPLETE stays; Finish completes it |
| `install_over_installed` | An installed target with its record intact, and with both record copies unreadable; both start modes | Refused, as today |
| `install_verify_only` (first half) | A valid bundle | LIST reports verified; RUN refuses before W1; nothing written, no claim kept |
| Existing `install_*`, feature off | — | Unchanged, byte for byte |

Each refusal scenario has a control build that skips the new check and must then fail. Both sector sizes for
`install_signed` and the power-cut scenario. Repeated Finish.

## 6. Standing rules

- **Gate tier:** kernel-touching; it adds a stack and a lock used from a syscall path, so SMP-core: `full-alone`,
  an AAG with a lens from another model family, the pitfall bank.
- **Pitfall bank** (`docs/concurrency-pitfalls.md`), each with its discriminator in the dispatch: a spin lock
  with interrupts off held across a long computation (the time is measured); taking it on a path that already
  holds it (the runner is not re-entrant, and nothing on the borrowed stack calls out); the stack's mapping and
  guard pages across CPUs; exception stacks (IST) for NMI, machine check and double fault; and, for the record
  write under the claim, the installer's existing I/O paths, unchanged. The kill, park and lost-wakeup classes do
  not apply to the borrowed stack as ruled in 3.1; they return if the fallback form is ever chosen.
- **I-14:** no driver, DMA path or ISR lock is added.
- **Byte oracle:** the mapping of 3.2.
- **Nothing weakened:** the BLAKE3 pin and every existing install refusal stay.
- **Prior art.** No code is taken from anywhere outside this tree.

  | Source | Revision, date | Licence | What is used | Limits |
  |---|---|---|---|---|
  | The inference stack, in this tree (`kernel/src/mm/inference_stack.rs`) | `c2223ebce`, 2026-12-03 | MPL-2.0 | The shape of a mapped, guarded stack entered by a runner that sets its own interrupt state | Its header says it has no stack probes, that a timer-frame copy can fault at the guard, and that its lifecycle marker is added by the inference syscall, not by the runner. 3.1 avoids all three by keeping interrupts off and never parking |
  | TUF (root chain, roles) and the dependency table of rung 2a | `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md` section 2; relay 909 read TUF 1.0.37 (2026-10-08) section 5.3 at source | — | Nothing new in this rung | Inherited |
  | Android Verified Boot: stored rollback state advances only from a slot that booted | Relay 909 read the AVB README at `db0f2e554a6a` at source. **I could not fetch it:** its host is not reachable from this seat, so I have no licence or date of my own to give | Not verified by me | The principle that state moves at "good", which in this rung is the end of a successful install | A precedent for a policy, not a rule of AVB as a whole; it says nothing about a fresh install |

## 7. Order of work, in dependencies

1. `admit_fresh`, the inventory function and the byte example. Host only. Needs 2b.2 cleared.
2. The borrowed stack with its measurements and a scenario that verifies the fixture manifest on it.
3. The manifest module in xtask and its checks. Build only.
4. The installer's W0 checks, the verify-only refusal of section 4, and the refusal scenarios.
5. The type-2 seed, the manifest object and record in W5, the boot barrier, the power-cut scenarios.
   **Needs 2b.1a landed, which needs the guard decisions.**

## 8. What is blocked on the write-guard decisions

Relay 933 passed this as an inventory and confirmed from the code that a sealed type-2 partition cannot arm
today's guard. It is a list of dependencies, not of things validated.

| # | Item | Why it waits | Where it stands |
|---|---|---|---|
| 1 | The guard recognises a type-2 superblock (with `trust-store`) | Relay 892 failed the change; no guard change lands without J.c.'s word | Reverted on `claude/ot129-pq-2b-1a-r2` (`c80677919`, `55b13094d`). Designed in the guard note's 4.7 |
| 2 | The same for a typed partition | An installed volume is a NeoFS-typed GPT partition and uses the same validator: **an installed type-2 system cannot write its own volume today** | Not built |
| 3 | The `trust-store` feature declarations in `tools/xtask` and `tools/block-guard-logic-tests` | Needed only once the guard's file names the feature | Reverted with item 1 |
| 4 | The guard's host tests for type 2, both feature states | Part of item 1 | Reverted; owed in the guard build |
| 5 | The feature-off kernel measured against `main` after the guard change | The first form of the change altered the feature-off function | To be repeated |
| 6 | `trust_store_private` | Its first write is refused on a type-2 volume | Fails at `9b3d598f7` |
| 7 | Rung 2b.1a landing | Items 1 and 6 | Parked |
| 8 | **The kernel-private objects in both witnesses** | The guard note arms a volume only when a walk accounts for its blocks. Mount already follows every directory child, private names included; the host verifier decodes kind 4. Neither has been shown to account for the record objects' inode, data and pointer blocks, nor to refuse an alias or a corrupt one. **Hiding `.neotrust.*` from userland must never hide its blocks from a verifier.** The guard model's own walk refuses kind 4 outright | Owed in the guard build and in 2b.1a |
| 9 | When the record may be written after boot | Under the guard note a volume is writable only after its read-only mount's witness. A write after boot cannot borrow the installer's claim | A sequencing rule for 2b.4 |
| 10 | The installed volume and the copies rule | `grow` rewrites all copies in one commit under the claim; a cut inside it is finished under the claim | To be shown on the guard build |
| 11 | `usb_persist_*`, `vm_one_disk_*` with a type-2 volume | They arm through the partition rule | Only if they move to type 2; not in this rung |
| 12 | The installer writing the first record | Items 1, 2, 7 | Step 5 of section 7 |

Not blocked by the guard: 2b.2; steps 1 to 4 of section 7 as the verify-only half; `trust_store_power_cut`.

## 9. Decisions wanted

1. **The stack held only for the signature checks, interrupts off, a spin lock** (3.1), in place of the plan's
   worker. Recommended, on condition that the measured time with interrupts off is acceptable; if it is not, the
   fallback form is designed in full before anything is built.
2. **The split** (section 4), with the verify-only half unable to install. Recommended.
3. **The manifest as a second boot module, and the names and kinds of 3.2.** Recommended: it removes both
   cycles and leaves `NEOINST1` and rung 2a's format untouched.
4. **The boot barrier** (3.4): an installed kernel stops at an INCOMPLETE partition. Recommended over making the
   ESP bootable last.
5. **Check everything once in W0** instead of "as it copies". Recommended: the inputs are immutable kernel
   memory, and before the first write is stricter than during it.

## 10. What changed from revision 1 (relay 933)

| Finding | Change |
|---|---|
| 1. "With interrupts enabled" was false | Section 2 states the fact; 3.1 has the runner set and restore the interrupt state itself |
| 2. The entry check cannot cover an interrupt at the deepest frame; no numeric reserve | Interrupts are off on the borrowed stack, so there is no such frame; the size, the spare and the overflow outcome are stated; exception stacks are a named obligation; section 6's "becomes `StackTooSmall`" is withdrawn |
| 2. A holder parked in the record's I/O can be killed with the lock held | Nothing parks under the lock: it covers the signature checks only. The record is written outside it, under the install claim |
| 2. The lock's scope was stated two ways; re-entry; I/O dependencies | One scope (3.1); the runner is not re-entrant and nothing on the stack calls out; no I/O under the lock |
| 2. Decision 1 loses the worker's lifetime without a rule | 3.1's table, and the condition on decision 1 |
| 3. The manifest/table cycle and the kernel/pin cycle | The manifest is a second module outside the bundle; the build order is stated (3.2) |
| 3. Models and vocabularies were in the table and not in the W0 check | The inventory covers every pinned source, the table and the deployment, in both directions |
| 4. (Passed) but the fresh boundary must be carried | 3.3 says what decides "fresh" and what never does |
| 5. The target is bootable after W3, not W6 | The boot barrier (3.4), and INCOMPLETE's meaning in both directions |
| 5. "Every failure is incomplete and Finish works" was too broad | The table of cuts (3.4) |
| 5. A failed record write must prevent W6 | Stated in W5; a scenario of its own |
| 7. The split could install without a record | Section 4: the first half refuses a valid bundle before W1 |
| 8. Missing tests | Section 5 |
| 8. Prior art without licences and dates | Section 6's table; AVB stated as not fetched by me |
