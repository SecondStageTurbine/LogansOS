<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-129 rung 2b, signed admission (plan for a design read)

**Seat Q, 2026-12-06.** Design only: no code in this note, nothing built. It plans the rung that first links
`signed-manifest-core` (rung 2a) into an image. The PM asked for three things by name: the anti-rollback state, the
curve25519-dalek serial pin, and `Secret`'s fill-in-place constructor. They are sections 4, 5 and 6. Sections 1 to 3
set the ground they stand on, and section 9 lists the decisions I need.

Facts about the tree were read on `origin/main` at `83b4aaf1b` or later and on `claude/ot129-pq-2a-signer` at
`074d05783`, and are cited by file and line. Where I have not measured something, the note says so.

## 1. What 2b has to do, and what it can't

The research sets the bar (`docs/RESEARCH-2026-12-04-post-quantum-FINDINGS.md` §6, rung 2b): both signatures are
checked before placement, selection and boot; a missing one fails; the gates are wrong key, epoch or platform,
replay, an interrupted write, root rotation, release revocation and recovery; the kill-switch is "disable new update
admission and retain last verified deployment"; and the AND of the two signatures is never turned into an OR.

Four limits are stated up front, because the design can't remove them:

- **The chain starts at our kernel, not at the firmware.** Firmware and Limine have no post-quantum check. The
  kernel that runs the admission check was itself loaded unchecked by anything we sign. 2b protects what the running
  system installs and selects next; it does not prove the running kernel.
- **The anti-rollback state on NeoFS stops a remote attacker, not someone holding the disk**
  (`Plans/PLAN-2026-12-02-robustness-survey.md` A3; J.c.'s decision 3(e): "counter on NeoFS, TPM later"). A disk
  snapshot restore puts the old state back.
- **There is no update system yet.** The installer writes slot A only (`kernel/src/installer.rs:22-28`); slot B, the
  activation flip, tries counting and "boot good" are OT-51 slice 1 and survey steps S13 and S14, and no design for
  S13 or S14 exists on `main`. 2b can build and gate its own half without them, up to a named point (section 7).
- **Whoever holds the release key can stop updates under that key, and only the root can undo it** (relay 884,
  2026-12-13). A release signer can sign a release at the largest sequence; once a device marks it good, no later
  release under the same release key version is admitted. The signer cannot do the same to the policy epoch,
  which the root sets (section 19), and cannot reach across a key change: a root-authorised change of release key
  starts a new sequence numbering. So the recovery is a root rotation to a new release key, and nothing less.

## 2. What exists

| Piece | Where | State |
|---|---|---|
| The manifest, the root, the verifier | `userland/signed-manifest-core` | Rung 2a, cleared review; in no image |
| The host signer | `tools/neo-sign` | Rung 2a |
| The installer | `kernel/src/installer.rs`, kernel code reached by `SYS_INSTALL_RUN` | Checks one BLAKE3 pin compiled in (`:61`, `:132-154`); VM only |
| Slots | `tools/xtask/src/esp_template.rs:36-47` | A and B preallocated; only A is written |
| Durable small state | `userland/settings-core/src/lib.rs:8-27` | Two files, higher valid generation wins, checksum; production code |
| NeoFS commit | `kernel/src/fs/neofs/commit_logic.rs:1-22` | Copy-on-write, three superblocks, power-cut model tests |
| UEFI variable writer, TPM, boot counter | none | Decided (3(c), 3(e)) but not built |
| Kernel thread stack | `kernel/src/sched/thread.rs:58` | 32 KiB; syscalls run on it |
| Userland main stack | `kernel/src/sched/process.rs:4477` | 64 KiB; `nthread::spawn` takes a size but needs the browser-runtime cap (`userland/libneo/src/nthread.rs:162-167`) |
| Stack the verifier needs | `userland/signed-manifest-core/src/verify.rs:71-74` | 192 KiB, checked at entry, refused with an error if short |

## 3. Where the verifier runs

This is the first decision, and the rest depends on it.

| Option | What it means | For | Against |
|---|---|---|---|
| **A. In the kernel** | The syscall that places or selects a deployment takes the manifest bytes and verifies them itself, on a stack made for it | Enforcement sits where the write happens. A compromised userland process can't place or select an unsigned deployment. One rule to state and test. | About 190 KiB of stack the kernel doesn't have today, and ML-DSA, SHA-3, SHA-512 and curve25519 in the kernel. Size on the kernel target is not measured. |
| B. A userland admission service | A small process verifies and tells the kernel "admitted" | No new kernel code beyond one capability; the stack is a userland mapping | The kernel acts on a verdict it can't check, so the rule becomes "whoever holds the capability decides". That is weaker than the research's "kernel/init admission path" (§7a.4), and it is a new authority to guard. |
| C. Both | Userland pre-checks for a good error message; the kernel decides | Good messages | Two copies of the crypto in the image for no added safety |

**Recommendation: A.** The check is public-key only, so nothing secret enters the kernel, and the installer that it
guards is already kernel code. The stack is the cost. The plan for it:

- The verification runs on **one dedicated kernel worker** with its own stack of `signed_manifest_core::STACK_BYTES`
  plus a guard page, created when the admission feature is on. A caller hands it the object and sleeps until the
  verdict. The verifier's own entry check (`StackBounds`) is given that stack's real lowest address, so a wrong size
  is an error, not an overflow.
- This touches thread creation, so the rung that builds it is SMP-core for gate and review purposes: `full-alone`,
  a cross-family lens, and the pitfall bank (CP classes for a worker hand-off and a sleeping caller).
- **How the worker gets its stack (relay 597, condition 1).** Kernel threads are created at one global size,
  32 KiB (`kernel/src/sched/thread.rs:58`, `:313-318`). 2b.0 adds either a per-thread stack size to thread creation
  or one dedicated static stack for this worker, and proves it on the kernel target. **The global size is not
  raised:** that would give every kernel thread the larger stack.
- **The hand-off is a bounded copy (condition 2).** The worker has no view of the caller's memory. The syscall
  copies the object into a kernel buffer bounded by the envelope's own limits (a 16-byte header, a body of at most
  64 KiB, a 4,763-byte signature section; a rotation is two envelopes), and the queue holds one request in flight.
  That, not "one worker", is the bound on memory.
- **The stack size comes from the kernel-target measurement (condition 3)**, not from the user-target constant.
- **Not measured yet, and it decides whether A stands:** whether `ml-dsa`, `sha3` and `curve25519-dalek` (serial)
  build for `kernel/x86_64-neoplutarch.json`, what they add to the kernel image, and the real stack on that target.
  Rung 0b measured the user target only. Section 7's first rung is that measurement. If the kernel build fails or
  the size is unacceptable, B is the fallback and section 9 asks the PM where the line is.

## 4. The anti-rollback state

*Revised 2026-12-06 after Dexter's design read (relay 597,
`Plans/RETURN-2026-12-06-pq2b-design-dexter.md`). Section 12 maps each finding to the change.*

### 4.1 What is stored, and what protects each part

One record, **`NEOTRUST1`**. It holds what the verifier takes on trust from its caller (`verify.rs:153-161`,
`:79-101`). Its parts are protected in two different ways, and the note keeps them apart:

| Part | Meaning | What protects it |
|---|---|---|
| **The root chain**: one signed root object (the base; "The base rule" below says what it is and when it moves), then every rotation object from it up to the current root, as signed (two envelopes each) | Which root the device has advanced to | **Signatures.** At every boot the kernel finds its compiled anchor on this chain (4.6) and re-verifies every rotation above it with `TrustedRoot::advance_all`. Whoever wrote the bytes, a root the chain doesn't prove is not trusted. |
| **Pending rotations**: rotation objects that arrived with an update not yet marked good | The root a candidate slot is checked against | Signatures, the same way |
| `policy_epoch` floor | The highest epoch the device has accepted | **Provenance only** (4.2). It has one signed lower bound: the current root's own `policy_epoch`. |
| `good_sequence` | The highest release sequence marked good **under the committed release key version** (the chain tip's). Sequences are ordered within a release key version: section 19 | **Provenance only.** No signed bound. |
| Per slot: release sequence, manifest SHA-512, the root version it was admitted under, **the version of the root its kernel was built against** ("The anchor version of a slot" below), state (empty, placing, placed, trial, good) | What each slot holds | Provenance for the state; the slot's content is re-checked against its signed manifest (4.4) |
| Format version, generation, checksum | Which layout, which copy is newer, a torn copy | Not a security boundary |

So the earlier draft's "the stored root body" is gone. A stored 5,264-byte body has no signature and proves
nothing; a forged one with a higher version would have replaced the root keys. The chain is what is stored, and it
is checked every time.

**Size.** A root object is 10,043 bytes and a rotation object 20,086 (two envelopes of a 5,264-byte body). The
record keeps at most **8** rotations above its base, about 170 KiB with the base; a ninth is refused (see "The
cap" below).

*The rest of 4.1 is the one statement of the anchor version and of the base rule. Sections 4.3 to 4.6 and the
later sections refer to it and do not restate it. Earlier rounds' versions of these rules are in sections 12 to
16 as history; where they differ from this text, this text is the rule.*

#### The anchor version of a slot

The version of the root metadata that the slot's kernel was built against, which that kernel carries as its
compiled anchor.

- **Source.** The signed release manifest names it (rung 2a's `kernel_root_version`; built and reviewed, relays
  750 and 751). It is covered by both signatures.
- **Checked at admission** (2b.2), before anything is placed. The update is refused, each with its own reason, if
  the version is not that of a root on the record's chain or reached by the update's pending rotations, or if it
  is below the base.
- **In the record.** A slot's entry holds the anchor version of the release that is in it or is being put in it:
  - the `placing` write clears the slot's whole entry and then records the **incoming** release's anchor version,
    from the manifest admission has just verified. Nothing else about the incoming release is recorded yet;
  - the `placed` write records the manifest's SHA-512 and the rest, and requires the manifest's anchor version to
    equal the one recorded at `placing` (it is the same manifest; a difference refuses the write);
  - a slot in `placing`, `placed`, `trial` or `good` therefore always has an anchor version. Only an `empty` slot
    has none. There is no "unknown".
- **What the record's copy is for.** Only the base rule below, which has to be applied when the record is
  written, without reading the slots. It is never the authority for a boot decision: the boot check takes the
  value from the signed manifest in the slot (4.4).
- **Checked at boot.** `verify_bootable` refuses a manifest whose anchor version is not the running kernel's
  compiled anchor version (4.3, 4.6). The kernel never writes this field.

#### The base rule

**Invariant.** The base is a root on the record's chain, and **no slot that is not `empty` has an anchor version
below the base's version.** That covers a slot being written (`placing`) as well as one that can boot.

**The base moves in exactly one place: the `placing` write for slot X.** In that one record write:

1. clear X's whole entry;
2. record X's state `placing` and its anchor version, the incoming release's (above);
3. let *m* be the lowest anchor version among **all slots that are not `empty`, X included**;
4. if *m* is above the base's version and a root with version *m* is on the record's chain, the base becomes that
   root object and every rotation at or below it is dropped. Otherwise the base stays.

No other write moves the base: not `placed`, not `trial`, not `good`. The base never falls.

**Why X is in the minimum.** X is about to hold a release whose kernel carries anchor *v*. If the minimum ranged
only over the other slots, it could rise above *v* in this very write, and the release just admitted would be
refused at its first boot (4.6's "below the base" row). Worked through:

| Step | Slot A | Slot B | Base | Note |
|---|---|---|---|---|
| Start | `good`, anchor 5, running | `good`, anchor 3, the fallback | 3 | the lowest non-empty anchor |
| An update for B is admitted: anchor 3, no rotations | | | 3 | 3 is on the chain and not below the base |
| `placing` B, minimum over the others only (the rule as last written) | 5 | cleared | **5** | wrong: the base passed the incoming release's anchor |
| `placed` B | 5 | `placed`, anchor 3 | 5 | B is live below the base; its boot is refused; the fallback is lost |
| `placing` B, minimum over all non-empty slots, B's incoming 3 included (this rule) | 5 | `placing`, anchor 3 | **3** | min(5, 3) = 3: the base stays |
| `placed` B | 5 | `placed`, anchor 3 | 3 | the invariant holds; B boots |

And the case where the base should rise: A `good` at 5 and running, B `good` at 3, base 3; an update for B with
anchor 5. `placing` B: min(5, 5) = 5, above 3, and root 5 is on the chain, so the base becomes 5 and the rotations
up to it are dropped. Every non-empty slot is at 5. The invariant holds.

**Why the invariant survives every write.** At `placing`, admission has already refused an incoming anchor below
the old base, and the new base is at most the lowest non-empty anchor, so no non-empty slot is below it. `placed`
keeps X's anchor as recorded. `trial` and `good` change no anchor and no base. An `empty` slot has no anchor and
is not counted. A crash leaves the old record or the new one (4.5), each of which satisfies the invariant by
itself.

**If a `placing` slot is abandoned** (a crash or a failed copy), it stays `placing` with the incoming anchor. It
is never bootable, and it holds the base no higher than that anchor until the next `placing` write for it, which
clears it again. That is conservative: it can only keep the base lower.

**A pending anchor.** If the incoming release's anchor is reached only by the update's pending rotations, it is
not on the chain yet, so step 4 cannot move the base to it; the base stays. It can rise to that root in a later
`placing` write, after the release is marked good and its rotations have joined the chain (4.5).

**The first record, at a fresh install.** One write creates the record with: the slot `good`; its manifest's
SHA-512; its anchor version, from the verified manifest; the floors from that manifest; and **the base, the root
object at that anchor version**. The installer refuses a bundle whose manifest names an anchor version other than
the installer's own compiled anchor: it has that one root object and no rotations, so it can't supply any other.
(An installer and the system it installs come from one build.) The invariant holds from the first write.

#### A record always has a good slot

*Added 2026-12-07 (the PM's ruling after relay 783; it is rule 6 of the record's own rules in
`docs/THINK-2026-12-07-ot129-2b1-trust-record.md`).*

**The `placing` write for slot X is refused unless the other slot is `good`.** So no write clears the only slot
the device can boot, and every record has at least one `good` slot: the first record has one (below), and no
change takes the last one away. An update that arrives while the other slot is still `placing`, `placed` or on
`trial` waits until that slot is good or is placed again.

#### What the record keeps of a slot's epoch: nothing

The record has no per-slot policy epoch. When a slot is marked good, the writer passes the epoch of that slot's
manifest, read from the signed object (4.4), and the floor rises to it. The record can check only two lower
bounds on that value, and does: it is not below the old floor, and not below the new chain tip's own epoch.

#### The cap

A ninth rotation above the base is refused at admission, counting the rotations on the chain and the pending
ones together, whichever way that number was reached:
- one update carries more than eight rotations above the base; or
- rotations accumulate under a slot that is never retired. If a device keeps running slot A and every update
  goes into slot B, A's anchor holds the base while each update may add a rotation; the ninth is refused although
  no single update carried more than one.

The refusal names its reason and the slot whose anchor holds the base. The way out is to boot the newer slot and
let the next update overwrite the old one; that `placing` write is where the base can rise. Nothing is lost by
the refusal: the device stays as it was. In an update pattern that alternates slots the chain above the base
stays short. Eight is a first figure, chosen so a boot re-verifies at most sixteen signature pairs; the cost of
that on a slow machine is not measured (section 10), and whether eight is enough in practice is not established.

### 4.2 Who can write it

The floors are plain numbers. Nothing the kernel holds can authenticate them: it has no secret a userland process
lacks, and no TPM. So for the floors the guarantee is exactly "only the kernel writes this", and that has to be
built, not asserted.

**It is not built today, and the settings store is the wrong model.** `/neofs/.system/` is refused to a process
without `SystemStore` (`private_tree_check`, `kernel/src/arch/x86_64/syscall.rs:10336-10360` on `main` at
`a7fc92167`; its pure rule is `store_check`, `kernel/src/fs/private_tree_logic.rs:192-199`), but that capability
is minted for neo-init (`root_system_store_cap`, `kernel/src/sched/process.rs:1514-1519`) and the window manager
is the settings store's writer by design.
A record there could be rewritten or unlinked by userland. NeoFS has no per-caller ownership to fall back on
(`kernel/src/fs/neofs/inode.rs:418-419`).

**The plan: a kernel-private object in NeoFS.** J.c.'s decision 3(e) puts the counter on NeoFS, so the record stays
there, but as an object no file capability can reach:

- the refusal is on the **resolved object, not the path text**, so a rename, a second name or a parent rename
  can't go around it;
- it covers **every** userland path operation: open in any mode (reads too), create, write, truncate, unlink,
  rename into or out of, and listing its directory's entry for change;
- it applies **even to `SystemStore`**;
- the rule's pure decision is host-tested in 2b.1, beside `store_check`; **the mechanism at the object and one
  negative test per syscall, as `SystemStore`'s holder and as an ordinary process, are a kernel rung of their own,
  2b.1a** (section 7). Those tests need a real handle table, so they run under QEMU. **The record format is frozen
  after 2b.1a passes, not at 2b.1.**

**If NeoFS can't give that cleanly,** the fallback is a fixed, sealed region outside any filesystem, as
`NEO_LOG_v1` is (`kernel/src/drivers/block/write_guard_logic.rs:11`, `:55-62`): no path, so no capability can name it. That
departs from the wording of decision 3(e), so it goes to the PM before it is chosen.

**One writer, by construction.** The verification worker of section 3 is the only code that reads or writes the
record. That includes the first record of a fresh install: the installer in 2b.3 asks the worker to write it and
does not write it itself. Admission requests queue to it and one is in flight at a time, so a read, a decision and a write can't
interleave with another's, and no caller gets a verdict for a state that wasn't persisted. No new lock enters the
lock order beyond the queue's own.

### 4.3 Two different questions, two different checks

The 2a verifier answers "may this release be installed over what is here?" It refuses a sequence at or below the
installed one (`verify.rs:206-208`). At boot the question is "may this slot, admitted earlier, still run?" J.c.'s
decision keeps A/B fallback and same-epoch downgrade (`neo> rollback`), so the boot check must not refuse an older
sequence for being older.

| | Admit an update (before anything is placed) | Select or boot a slot |
|---|---|---|
| Signatures | both | both, re-checked from the signed manifest object kept in the slot (4.4), which must first match the record's hash of it |
| Root used | the current root advanced by the rotations that came with the update | a `good` slot: the current root. A `placed` or `trial` slot: the current root advanced by the pending rotations |
| Release key version, epoch | current for that root. The manifest's epoch **equals the root's**, and the root's is at or above the floor (decided 2026-12-13: the root sets the epoch, the release signer cannot raise it) | the same |
| Sequence | under the committed release key version: strictly above `good_sequence`. Under a higher one (reached by the rotations that came with the update): any sequence from 1. Under a lower one: refused | **not compared** |
| `min_installed_sequence` | under the committed release key version: met by `good_sequence`. On the release that crosses to a higher key version it **must be 0** (the installed sequence is in the old numbering); within the new version it works as before | **not checked**: it is a rule about the upgrade path, already applied at admission |
| Product, platform | checked | checked |
| Expiry | checked when the clock is confirmed | **not checked**: an installed release that has aged must still boot. Expiry is a freshness rule for admitting, not for running |
| The manifest object itself | the one being admitted; its SHA-512 goes into the record at `placed` | read from the slot; its SHA-512 must equal the record's for that slot (4.4) |
| Kernel root version | on the chain or reached by the pending rotations; not below the base (4.1) | must equal the running kernel's compiled anchor version (4.6) |
| Artifacts | each part's length and SHA-512 as it is copied, then read back | 4.4 |

The boot check is a second entry point in `signed-manifest-core`, `verify_bootable`. Its inputs are exactly:

- the root (4.6 decides which);
- the manifest object, as read from the slot;
- **the SHA-512 the record holds for this slot's manifest.** The function hashes the object and refuses a
  mismatch before anything else;
- the product and the platform, and the epoch floor;
- **the running kernel's compiled anchor version.** After the signatures verify, the function refuses a manifest
  whose kernel root version is not that value.

Both comparisons are inside the function, not left to its caller, so a caller cannot forget one. It **has no
sequence or clock parameter at all**, so the missing checks can't be re-enabled or mis-fed by a caller. It is a separate function with its own negative tests, not a
flag on `verify_release`, so the admission path can't be called in the weaker mode.

**Revocation is by epoch.** A release that must never run again is shut out by a root or release with a higher
`policy_epoch`. An older release under the same epoch stays a permitted fallback. This is the research's rule
(§7a.1): recovery "may choose an older permitted deployment but cannot roll back a revoked trust policy".

### 4.4 Artifacts at select and at boot

A valid signature on a manifest says nothing about the bytes in the slot. An interrupted write leaves the manifest
intact and the files torn. So:

- **The manifest first, at select and at boot.** The slot keeps the signed manifest object it was admitted with.
  It is read, hashed, and compared with the SHA-512 the record holds for that slot; a mismatch fails the slot.
  Without this a different, validly signed manifest could be put in its place: an older release with the same
  kernel root would pass every other boot check, since the boot check does not compare sequences (4.3). That
  would be a rollback past `good_sequence` that admission would have refused. The record's hash is what ties the
  slot to the one release that was admitted into it.
- **Which copy of a value is trusted.** Every value the boot check uses from the manifest (the kernel root
  version, the epoch, the artifact digests) is read from that signed, hash-matched object, never from the record.
  The record's own copy of the anchor version exists for one purpose: so the base rule (4.1) can be applied when
  the record is written, without reading the slots. It is never the authority for a boot decision.
- **At select** (before a slot can be tried): every artifact the manifest lists is read back and checked with
  `check_artifact`. A mismatch leaves the slot `placing`, which is never bootable.
- **At boot:** every artifact is checked against the manifest's digest **at the point the kernel reads it to use
  it**, hashing as it loads. A mismatch fails that slot. What happens next (the other slot) is S13's.
- **What can't be checked:** the kernel image that is doing the checking. The loader's own per-file hash from
  `limine.conf` is the only check on it, and it is not ours to sign. Section 1 already says the chain starts at the
  kernel.

Both steps are named in 2b.2's pure function and in 2b.4's boot step; they are not left to the installer's copy
loop.

### 4.5 When things move

**The floors and the current root move at "mark good", and not earlier. The base moves only in a `placing`
write, by the base rule in 4.1.**

- **The floors** rise to the manifest's epoch and sequence when its slot is marked good.
- **The root advances at mark good too**, not at admission. The earlier draft advanced it at admission ("delaying
  it helps nobody"); that was wrong. A rotation can change the release pair or raise the epoch, after which the
  running slot no longer verifies, and a power cut before the new release is good would leave nothing bootable.
  So rotations that arrive with an update are stored as **pending**, the candidate slot is checked against the
  root they lead to, and the old slot keeps verifying under the current root until the new one is good. Then the
  pending rotations join the chain.
- **What happens to the old slot then depends on what the rotation changed.** Its kernel still finds its anchor on
  the chain (the base is never above this slot's anchor, 4.1) and verifies forward to the new root. If the rotation changed the
  release pair or raised the epoch, the old slot's manifest no longer verifies under that root and the slot is
  not bootable: that is the revocation doing its job, after there is something else to boot. If it changed only
  the root pair, the old slot's manifest still verifies and **fallback to it still works**. In neither case is
  the old root trusted again.
- **A rotation with no release is refused**, and the device stays as it was. A rotation is accepted only together
  with a release admitted under the root it leads to. *(Changed 2026-12-07, the PM's ruling after relay 783. The
  earlier text stored such a rotation as pending. That was a state nothing needs: whoever can sign a rotation can
  sign a release under it, and with two slots the pending rotations belong to the one update in flight. The record
  has no way to store one: `Record::stage_rotations` always refuses, with `RotationWithoutRelease`.)*

**The cost, stated:** revocation takes effect on a device only when a newer release is marked good there. A release
key known to be compromised stays trusted on a device until then, and if the newer release can't boot, the device
stays on the old one. The alternative (move at admission) trades that for a device that may not boot at all. I
recommend accepting the latency; it is a policy choice and is listed in section 9.

**Order of record and action, per operation.** The record never claims more than has happened.

| Operation | Order |
|---|---|
| Fresh install (2b.3) | Verify the manifest; place and check every part; sync; **then** write the first record, whose contents 4.1 lists ("The first record"); sync; **and only then** make the target bootable (below). |
| Update (2b.4) | Record the slot `placing`: this retires the slot's old content before it is overwritten, and is the one write in which the base may move (4.1, "The base rule", for exactly what it records); place; read back and check (4.4); record `placed` with the pending rotations, the manifest's hash and the rest of the slot's entry (4.1); S13 selects it (`trial`); on "boot good", record `good`, the floors and the chain in **one** record write. |

**A fresh install that was cut short must not boot.** Until the first record exists there is no hash to hold the
slot to (4.4), and the "no readable record" row of 4.6 would trust the compiled anchor. So the order above ends
with "make the target bootable": whatever step lets firmware start the installed system (the boot entry, the
loader's configuration) comes after the first record is synced. A power cut before that leaves a disk that does
not start the installed kernel, and the installer is run again. **Not checked:** I have not read the installer's
write steps to see whether its present order already ends that way. If it does not, 2b.3 reorders it, or writes
an "install incomplete" mark first that the kernel refuses to boot past and that only the first record's write
clears. 2b.3's dispatch settles which, with a power-cut test at every step. The "no readable record" row is for
a device that had a record and lost it; it is not meant to cover this window, and with this order it does not
have to.

Every record write is: the new record to the copy not holding the current one, sync. A power cut leaves the old
state or the new one. The floors only rise, with one exception for the sequence floor (section 19: it is replaced when a release under a
higher release key version is marked good), so a lost write never loosens the device: it leaves it where it was.

### 4.6 The anchor, a newer kernel, and a missing record

*Revised again after relay 605: the earlier text let a newer compiled anchor become the trusted root on its own.*

The anchor is compiled into the kernel: the root metadata object the image was built against. **On a device that
has a record, the anchor is never a source of new trust. The trusted root changes only by a verified rotation.**
A kernel image is signed by the release pair; if its anchor could replace the device's root just by being newer,
the release key alone could replace the root pair, which is exactly what the root and release split exists to
prevent.

At boot the kernel looks for its anchor on the record's chain (the base, the rotations, then the pending
rotations):

| What the kernel finds | What it does |
|---|---|
| The anchor is on the chain, byte for byte the root at its version | The usual case, including a new kernel whose anchor is a root the device already rotated to, or one its own update's pending rotations lead to. The rotations above the anchor are re-verified from it. The trusted root is the chain's tip (or, for a `placed` or `trial` slot, the tip the pending rotations lead to). |
| The anchor's version is beyond everything the chain and the pending rotations reach | **Refused.** This kernel's root was not reached by rotation on this device. The slot fails its boot check, and is not marked good. What boots instead is S13's. |
| The anchor's version is on the chain but its bytes differ from the root there | **Refused**, the same way. It is a fork. |
| The anchor's version is not the kernel root version in this slot's signed manifest (the manifest object read from the slot and matched against the record's hash, 4.4; `verify_bootable` makes the comparison, 4.3) | **Refused.** The kernel in the slot is not the one the manifest describes, or was built against another root than the release says. The slot fails its boot check. |
| **The anchor's version is below the record's base** | **Refused.** The device has given up every slot built against a root that old (4.1), so this kernel is content the record retired: a stale slot, or a disk image put back. The anchor is **not** trusted: doing so would accept a root the device rotated away from. The slot fails its boot check. Recovery is below. |
| The chain's own rotations above the anchor don't all verify | The trusted root is **the highest root the rotations verifiably reach from the anchor**, in order, stopping at the first that fails. That is never below the anchor, and the anchor is never below the base (the row above). The floors are kept, admission of updates is off, and it is reported, until a recovery path repairs the chain. This is a root below the tip the record names, but no signature supports the part above it; someone who can write the record's bytes can already delete the record (the last row). |
| No readable record (both copies missing or torn) | The anchor, floors unknown, **admission of updates off**, the running deployment kept. With the store kernel-private (4.2), userland can't cause this; someone with the disk can, and that is the limit decision 3(e) accepts. |

**Recovery when a slot is refused.** What boots instead is S13's choice: the other slot, if it is `good` and
passes its own check. If no slot passes, the device does not boot a system; the way back is the installer, from
signed media, which verifies its bundle against its own anchor and writes a new record (2b.3). That replaces the
record's history, and it needs someone at the machine: the same limit as the missing-record row.

**Rollback is preserved, within the chain.** By the invariant of the base rule (4.1), no slot the record lists
as anything but `empty` has an anchor version below the base, and the boot check holds each kernel to its slot's
signed anchor version. So the "below the base" row cannot refuse a slot the device still counts on. It refuses
only content the record has already retired.

Three consequences:

- **An update whose kernel was built against a newer root must carry the rotations that lead to it.** They arrive
  as pending (4.5), so the new kernel finds its anchor on the chain at its first, trial boot. The release tooling
  checks this before it signs: a release whose kernel anchor isn't reached from the previous release's anchor by
  the rotations it ships is refused on the build host, so a mistake there is caught before it is signed. That
  check is a convenience for whoever cuts the release, and "the previous release" is its assumption about what
  devices run. No device relies on it: admission makes its own check against the device's own chain and base
  (4.1), and the base rule holds whatever the build host assumed.
- **A newer kernel never lowers a floor.** The floors are read from the record in every row above where the record
  is readable.
- **What this rule does not do, stated plainly.** Whoever holds the release key can sign a kernel that doesn't run
  this check at all. No rule inside a kernel protects against a kernel that isn't ours. What the rule guarantees is
  that *our* kernels never adopt a root that wasn't rotated to, so a wrong anchor in a build, or a release signed
  with a stolen release key around an otherwise honest kernel, doesn't quietly change who the root is. Recovery
  from a stolen release key is the offline root rotating it out, which is what the split is for.

**Test roots and the production root never mix.** Gate images are built against a test root whose seeds are in the
repo's fixtures. A product image built against the test root is refused by the build, the way
`refuse_guard_off_image` scans an image for a marker (`tools/xtask/src/main.rs:9154-9183`). The production root
key is J.c.'s to make, offline (decision 3(a)); nothing in this plan makes or holds it.

### 4.7 What 2b does not store

Slot priority, tries left and the one-shot boot entry are boot-assessment state (S13) and live where the loader can
act on them. `NEOTRUST1` records what is *permitted*; S13's state records what is *being tried*. Keeping them apart
means a tries-counter bug can't lower a trust floor.

## 5. The curve25519-dalek serial pin

**The problem (relay 577, item 4).** `ed25519-dalek` 2.2.0 and `curve25519-dalek` 4.1.3 are version-pinned, but the
arithmetic is not: on x86-64 the crate's build script picks its SIMD backend, and at run time it uses AVX2 or
AVX-512 when the CPU has them. Size, stack and timing then depend on the machine, and the gate runs on one machine.

**The pin.** Every image build sets `--cfg curve25519_dalek_backend="serial"`.

- **It lives in each image's own `.cargo/config.toml`**, in the `rustflags` array of every `[target.*]` section:
  the kernel's and the 19 userland images', for all three image targets. *(Changed in rung 2b.0, accepted by the
  PM after relay 775. The earlier text put it in one place in xtask.)*
- **Why not xtask.** `ci.yml` builds and lints images directly (`cd kernel && cargo clippy`, the product build,
  about forty neo-init and neo-arthur lines). An xtask-only pin would leave those builds without the flag, and
  check 1 below would stop them the day the kernel links the verifier. A cargo config is read by every build
  started in the image's directory.
- **What keeps twenty copies from drifting** is check 2 below.
- **What the pin does not reach:** a build started outside the image's directory (`--manifest-path` from the
  repository root) reads no image config. No checked-in build does that.

**The guard, so the pin can't silently fall off.** Two checks, both mechanical:

1. A compile-time check in `signed-manifest-core`: when built for an image target without the cfg, it is a
   `compile_error!`. The cfg comes in through the compiler flags, so the first-party crate sees the same value the
   dependency does. Host builds are exempt and say so.
2. A host test (`tools/xtask/src/serial_pin_tests.rs`) that walks the kernel and every userland crate that links
   a binary or has a cargo config, and fails if one has no config, or a `[target.*]` section without the pin
   inside its `rustflags` array. It is for the images that link curve25519 without linking our crate, and for
   images added later.

**A side effect that isn't mine to decide.** curve25519-dalek is already in images today through
`rustls-rustcrypto` in `libneo` (TLS, X25519). A global pin changes that code path too: it moves TLS key exchange
to the serial backend. That is the safer side (one path, the one the gate runs), but it is rung 1's code and a
small speed cost per handshake. Section 9 asks whether the pin is global or limited to images that link the
verifier.

**What the pin does not change:** the signed bytes, the verdicts, or the both-signatures rule.

## 6. `Secret`'s fill-in-place constructor

**The problem (relay 578, item 3, residual).** `Secret::from_bytes` takes its array by value
(`userland/pq-core/src/secret.rs:14`). The caller has to make the bytes somewhere first, and a moved array can
stay behind in a dead stack slot. Inside `pq-core` the keygen paths already avoid this with a crate-private
`zeroed()` and `as_mut()` (`mlkem768.rs:35-36`, `:58-59`; `mldsa87.rs:106-107`).

**The change.** One public constructor that hands the caller the secret's own storage to write into:
`Secret::fill_with(|bytes| …) -> Result<Secret<N>, E>`. The closure writes straight into the `Secret`; on an error
the partly written secret is dropped and wiped. Then:

- library code that makes a secret from bytes it reads or draws moves to it: `signed-manifest-core/src/sign.rs`
  (`generate`), `tools/neo-sign` (`split_seeds`), and `pq-core`'s own two `from_bytes` uses (`mlkem768.rs:64`,
  `:85`);
- `from_bytes` stays for known-answer tests, where the bytes are public test vectors, and a source guard fails any
  non-test use of it.

**What it does not fix, said plainly.** Rust may still move a `Secret` when it is returned or passed by value, and
that copy is not wiped. The constructor removes the copy we make ourselves; it can't remove the compiler's. Where a
secret is long-lived on a device, the answer is to keep it in one place behind a reference, and that is a rule for
the key service (the research's contract K), not for this constructor.

**It is small for 2b and matters more for rung 1.** A device that only verifies holds no secret at all. The device
code that will hold one is ML-KEM decapsulation in TLS. So this lands with 2b's first rung because the reviews put
it there, but its real consumer is rung 1 and the key service. `pq-core` is in #162, so the change waits for #162
to land.

## 7. The rungs of 2b

Scope is given in dependencies, cycles and gate cost, not in time.

| Rung | What | Depends on | Gate | Cycles, risk |
|---|---|---|---|---|
| **2b.0 Qualify for the image targets** | The serial pin and its two guards; `Secret::fill_with` and the migration; build the verify half of `signed-manifest-core` for the user target and the kernel target; measure size and stack on both; settle section 3 on the numbers | #162 and rung 2a landed | Touches build configuration, so `full-alone`. No new scenario. | 1 to 2; the kernel-target build is the unknown |
| **2b.1 The trust state, host only** | `NEOTRUST1`: format, byte oracle, two-copy selection, the monotonic rules, a power-cut model that cuts at every write | 2b.0's API | Host only | 1 to 2; mechanical |
| **2b.1a The kernel-private store** | The mechanism that refuses every userland operation on the record's object, at the resolved object and even to `SystemStore` (4.2); one negative QEMU test per syscall, as `SystemStore`'s holder and as an ordinary process; the record's format is frozen when this passes | 2b.1's pure rule | Kernel-touching (the filesystem and syscall paths): the PR's gate tier as `gate-plan` gives it, and an AAG. Not SMP-core unless the mechanism needs a lock. | 1 to 3; whether NeoFS can refuse at the object is the unknown |
| **2b.2 The admission decision, host only** | A pure function: anchor, trust state, manifest object, rotations, artifact digests, device identity, clock → admit with the next trust state, or refuse with a reason. `verify_bootable`. One negative test per gate in the research's list. The kill-switch regression. | 2b.1a (the frozen format) | Host only | 1 to 2 |
| **2b.3 Fresh-install admission, in the kernel** | The verification worker and its stack; the installer verifies the bundle's manifest against the compiled anchor before it writes anything, checks each part's SHA-512 as it copies, and asks the worker (the record's only writer, 4.2) to write the first `NEOTRUST1`. The BLAKE3 pin stays as a second check. | 2b.2; section 3 decided | Kernel-touching and SMP-core: `full-alone`, AAG with a cross-family lens, pitfall bank. New QEMU scenarios: unsigned, one signature, wrong root, wrong platform, damaged part, power cut. VM only, as the installer is. | 2 to 4; the worker hand-off is where the risk is |
| **2b.4 Update and boot admission** | Admit an update into the other slot; re-check at select and at boot; mark good raises the floors; recovery | **Not startable:** needs OT-51 slice 1 (slot B and the flip), S13 (tries and "boot good"), the UEFI variable writer, and S14's design | Kernel-touching, and a Zenbook run for the loader half | Unknown until S13 and S14 exist |

2b.0, 2b.1 and 2b.2 are no-QEMU-design work for most of their length and don't conflict with other lanes. **2b.1a
is the first kernel gate of this lane** (the kernel-private store); 2b.3 is the second, and the first that is
SMP-core.

**Two things 2b.3's dispatch must settle (relay 597, integration notes).**
- *How the signed manifest reaches the installer.* The installer's bundle has its own part table, `NEOINST1`
  (`kernel/src/install_bundle_logic.rs:2`); the signed release manifest is a `NEOSIG1` envelope. My proposal: the
  signed manifest becomes one more part of the bundle, and its artifact list names every other part, **the
  `NEOINST1` table included**, by name, length and SHA-512. Then nothing in the bundle is outside a signature. The
  dispatch fixes the exact mapping and gives it a byte oracle.
- *"Mark good" in 2b.3 is the end of a successful install, not a first boot.* A fresh install has one slot and no
  fallback; if the installed system doesn't boot, the installer is run again. That is a stated limit of 2b.3.

**`NEOTRUST1`'s format is frozen at 2b.1a**, when the kernel-private store passes its per-syscall negative tests,
not at 2b.1. 2b.2 and 2b.3 build on the frozen format. In 2b.3 the installer's first record goes through the
worker, the record's only writer (4.2).

**Kill-switch (I-2).** Two levels, both tested:
- **Build:** with the admission feature off, the kernel and the installer are what they are today, checked the way
  rung 0b checks `pq` (no change to any other crate's resolved features; the installer's behaviour byte for byte).
- **Run time:** "admission off" means no new update is admitted and the last verified deployment stays. It never
  means "accept without checking". There is no setting that skips a signature.

**Format rules (I-12).** `NEOTRUST1` gets a hand-laid oracle. Every artifact digest is SHA-512 from the manifest;
the installer's BLAKE3 pin and NeoFS's per-file BLAKE3 are integrity checks beside it, not replacements.

## 8. Prior art

No code is borrowed by this plan. The designs it leans on were read for rung 2a
(`docs/THINK-2026-12-05-ot129-2a-signed-manifest.md`, the survey table: TUF's root and targets roles and chained
rotation, MCUboot's security counter kept apart from the version, ChromeOS A/B counters) and for the robustness
survey's A3. Two designs I have **not** read at source and that 2b.1 and 2b.4 need before they are dispatched:
Android Verified Boot's rollback index (when it advances relative to a successful boot), and a TPM NV counter as
the later home of the floors. Each build rung's dispatch carries its own survey table with licences and commit
dates; this note claims none.

## 9. Decisions needed

Each has my recommendation. The first four are the PM's under the standing rule for OT-129's shape; I've marked
what I think is J.c.'s.

1. **Where the verifier runs (section 3).** Recommend the kernel, on a dedicated worker stack, subject to 2b.0's
   measurements. If the kernel-target size is the blocker, what size is too much?
2. **A ledger row.** No row covers boot or update integrity. The research says to reuse I-2, I-12 and I-15 and not
   to grow the ledger casually. I think the rule "nothing is placed, selected or marked good unless both signatures
   verify under the trusted root, and no floor is ever lowered" is cross-cutting and doesn't fit under those three:
   I-12 covers the bytes, I-2 the switch, neither the rule. **Recommend one new row for it, with its guard, in
   2b.3**, and the ledger's consolidation taken first if the page is full. This is a new invariant, so it may be
   J.c.'s.
3. **The serial pin's reach (section 5).** Recommend global, because one backend everywhere is what the gate can
   stand behind. It changes TLS's X25519 path, so rung 1's owner should agree.
4. **Who writes S14.** 2b.4 can't start without it, and the manifest and signer halves of S14 are now built by
   rung 2a. Recommend S14 is written as the slot, tries and security-counter design only, referring to 2a for the
   manifest, by whichever seat takes OT-51 slice 1. I can write the admission half of it.
5. **The BLAKE3 pin.** Recommend it stays in the installer beside the signatures until the update system ships,
   then is removed in a consolidation: it is a second check that costs nothing, and removing a check is a
   weakening that should be its own reviewed change.
6. **J.c.'s, not now:** the production root key ceremony (who, where, on what machine, and the `neo-sign` seed
   file's handling). Nothing before 2b.4 needs it; gate images use the test root.
7. **Revocation latency (4.5).** Recommend: the floors and the root move at mark good, and the latency is
   accepted and documented. The alternative can leave a device with nothing to boot.
8. **Where the record lives (4.2).** Recommend a kernel-private object in NeoFS, as decision 3(e) says, with the
   sealed raw region as the fallback only if NeoFS can't refuse userland at the object. The fallback changes the
   wording of J.c.'s decision, so it comes back to the PM first.

## 10. What this note has not established

- Whether the post-quantum crates build for the kernel target, and their size and stack there.
- Whether NeoFS can refuse userland access to a kernel-owned path today.
- Whether a kernel worker with its own larger stack fits the scheduler without a change to the thread slab
  (`STACK_SIZE` is a constant, and the one other size, 256 KiB, is behind a test feature at
  `kernel/src/sched/thread.rs:65`).
- How the loader half (S13) reports which slot booted, which the boot check needs.
- Timing of a verification on a slow machine. A dual verify on the A8-6410 is not measured; it runs once per
  install and once per boot, so it matters only if it is seconds.

## 11. Decided (the PM, 2026-12-06), and the order of work

The PM answered section 9 the same day. These are decisions now, not recommendations:

1. **The verifier runs in the kernel.** 2b.0 measures the kernel-target build, size and stack first; the size
   budget is set from that measurement.
2. **The admission rule is a new ledger row**: nothing is placed, selected or marked good unless both signatures
   verify under the trusted root, and no floor is ever lowered. It adds a guarantee and relaxes none. Its guard
   ships in the build that first enforces it, 2b.3, and the row goes into the ledger's due consolidation.
3. **The curve25519-dalek serial pin is global**, TLS's X25519 included.
4. **S14 is unassigned.** It belongs with OT-51 and the update system. **2b.4 is blocked on it**, and on OT-51
   slice 1 and S13.
5. **The installer's BLAKE3 pin stays** beside the signatures.
6. **The production root key ceremony goes to J.c. when 2b.4 comes up.**

**Order of work (the PM, 2026-12-06): rung 1, hybrid TLS, is built before any of this.** Nothing in this note is
built yet. Sections 4, 5 and 6 (the anti-rollback state, the serial pin, `Secret`'s fill-in-place constructor) stay
here as the plan for 2b.0 to 2b.3. Dexter reads this design as relay 597; its findings are folded in here before
2b.0 starts.

## 12. Changes after the design read (relay 597, Dexter, 2026-12-06)

The read passed the bounded verifier (with three conditions) and the independence of 2b.0 to 2b.3 from OT-51, S13
and S14. It failed two points; both were right.

| Finding | Change |
|---|---|
| 1b. The stored root body is not authenticated; a forged body replaces the root keys | 4.1: the record stores the signed rotation chain, re-verified from the compiled anchor at every boot. Bounded at 8 rotations. |
| 1c. "Kernel-written only" was asserted; `.system` is writable by the window manager | 4.2: a kernel-private NeoFS object, refused at the resolved object, for every operation, even to `SystemStore`; a negative test per syscall before the format is frozen. A sealed raw region as the fallback. The note now says the floors are protected by provenance only. |
| 1d. A newer anchor than the record's root was undefined | ~~4.6: the anchor becomes the root, the floors are kept, the device boots.~~ *Superseded by sections 13 and 14: a newer compiled anchor is refused unless it is on the record's chain or reached by the update's pending rotations.* |
| 1d. The read, plan and write were not serialized | 4.2: the verification worker is the only reader and writer; one request in flight. |
| 1d. The record-and-act order was stated two ways | 4.5: one table, per operation. |
| 1d. Revocation latency was not stated as a limit | 4.5, and decision 7 in section 9. |
| 2b. Advancing the root at admission can strand the device | 4.5: the root advances at mark good; rotations that come with an update are pending until then; 4.3 says which root each slot is checked against. |
| 2c. The boot check's inputs were undefined (`min_installed_sequence`, the clock) | 4.3: `verify_bootable` has no sequence or clock parameter; `min_installed_sequence` and expiry are admission rules only. |
| 2c. The boot check didn't check artifacts | 4.4: all of them at select; each as it is loaded at boot. |
| 3, conditions 1 to 3 | Section 3: a per-thread stack or a dedicated one, never the global size; a bounded copy and one request in flight; the size from the kernel-target measurement. |
| 4, integration notes | Section 7: how the signed manifest relates to `NEOINST1`; what "mark good" means in 2b.3. |

Not established by this revision: whether NeoFS can refuse userland at the resolved object; how long sixteen
signature-pair verifications take at boot on a slow machine; whether hashing each artifact as it loads is cheap
enough on the boot path. These join section 10.

## 13. Changes after the re-check (relay 605, Dexter, 2026-12-06)

The re-check closed the stored-root chain, the root-at-admission rule and the boot check's inputs. Two items
remained; both are changed here.

| Finding | Change |
|---|---|
| 4.6 trusted a newer compiled anchor without proving it was reached from the stored chain, so a release-key-signed kernel could replace the root pair | 4.6 rewritten: on a device with a record the anchor is never a source of new trust. It must be found on the record's chain or reached by the update's pending rotations, byte for byte, or the slot is refused. The record now also stores its base root object (4.1). The release tooling refuses a release whose kernel anchor isn't reached by the rotations it ships. The note says what the rule can't do against a kernel that isn't ours. |
| The kernel-private store's per-syscall tests had no kernel rung; 2b.1 is host only | A new rung, **2b.1a**, kernel-touching: the mechanism and the per-syscall negative tests under QEMU. The format is frozen there. 2b.2 depends on it. |
| The installer's first record write and "one writer" disagreed | 4.2 and section 7: the installer asks the worker to write it. |
| The `.system` guard's citation was stale | 4.2 cites `private_tree_check`, `store_check` and `root_system_store_cap` as Dexter found them on `main` at `a7fc92167`. I did not re-read those lines myself; they are his citations. |

## 14. Changes after the second re-check (relay 715, Dexter, 2026-12-07)

*Section 15 supersedes two things said below: the anchor version is no longer written by the kernel at its
first boot check, and there is no "unknown" anchor that holds the base. Sections 4.1 to 4.6 carry the current
text.*

The kernel rung (2b.1a) closed and 2b.0 is not blocked. One item was open, and two lines of section 7 still
contradicted section 13.

| Finding | Change |
|---|---|
| "The base advances at mark good" dropped the rotations below the new base, and 4.6 had no row for a kernel whose anchor is below the base (an older slot booted after a rotation was marked good). As written it either refused the old slot or trusted the pre-rotation root again. | **Decided: refuse, and keep rollback by not advancing the base under a live slot.** 4.6 has the row: an anchor below the base is refused and never trusted. 4.1's rule for the base is replaced: it may rise only to the lowest anchor among the slots still `placed`, `trial` or `good`, so it moves when a slot is retired, not when a release is marked good. Each slot's entry gains its kernel's anchor version, written by that kernel at its first boot check. 4.5 now says what happens to the old slot after a rotation: its kernel verifies forward from its anchor; whether its manifest still verifies depends on whether the release pair or epoch changed. 4.6 states the recovery path when a slot is refused. |
| The same class, milder: the damaged-chain row fell back to the anchor | It now trusts the highest root the rotations verifiably reach from the anchor, never the bare anchor when more is proven, and never anything below the base. |
| Section 7's 2b.3 row said the installer "writes the first `NEOTRUST1`" | It asks the worker to write it. |
| Section 7 called 2b.3 the first kernel gate | 2b.1a is the first kernel gate; 2b.3 is the first SMP-core one. |

**What this adds to the build, for 2b.1 and 2b.2.** The record's per-slot entry has one more field (the anchor
version, with "unknown"), which is part of the format 2b.1 lays out and 2b.1a freezes. 2b.1's monotonic rules gain
one: the base never rises above the lowest live slot's anchor, and never falls. 2b.2's negative tests gain: an
anchor below the base is refused; a slot with an unknown anchor holds the base; an update with more than eight
rotations above the running anchor is refused; a damaged chain trusts exactly the proven prefix.

**Not established.** That eight rotations is enough in practice. (The other open point here, where a slot's
anchor version comes from, is decided in section 15.)

## 15. Changes after the third re-check (relay 723, Dexter, 2026-12-07)

Closed by the re-check: 4.6's below-base row and its recovery path, the damaged-chain row, the section 7 lines.
2b.0 is not blocked. Open were the anchor-version field the base rule depends on, and one stale sentence.

| Finding | Change |
|---|---|
| The per-slot anchor version was a kernel's own report: unauthenticated, unknown until first boot, and not cleared when a slot's content was replaced | **It comes from the signed manifest** (4.1, "The anchor version"). Admission checks it is on the chain and not below the base. The record copies it at `placed` and clears it at `placing`. The boot check compares it with the compiled anchor (a new row in 4.6). The kernel never writes it, and "unknown" no longer exists. |
| A reported anchor below the base, or off the chain, was not handled | Both are refused at admission, before anything is placed, since the value is known then. |
| The first record's base was not pinned | It is the root at the manifest's anchor version, and the installer refuses a bundle whose manifest names another version than the installer's own anchor. |
| 4.5's opening sentence said everything moves at mark good | It now says what moves when: floors and current root at mark good; the base when a slot is retired. |

**What changes in rung 2a** (`claude/ot129-pq-2a-manifest`, `claude/ot129-pq-2a-signer`; not landed):

- **The release manifest body gains one 4-byte field**: the root version the release's kernel was built against,
  placed after the policy epoch. Every later offset in the fixed part moves by 4. The format string stays
  `NEOSIG1`: nothing has shipped in the old layout, so there is no second version to parse.
- **The hand-laid byte oracle is laid out again** for the new field, and the fixture files regenerated from it.
- **The verifier gains one rule**: the field is at least 1 and not above the version of the root the manifest is
  verified under. (Whether it is on the device's chain and above the base is 2b.2's check; rung 2a's verifier has
  no chain.)
- **`neo-sign release` gains a required argument** for it. The release tooling's forward check (4.6) reads the
  same value.
- **Review:** relays 586 and 587 cleared a layout this changes. A narrow re-check is needed, of exactly: the new
  field's place in the oracle, the one verifier rule and its negative tests, and the signer's argument.
  *(This understated it. The full change set, as built and reviewed in relays 750 and 751, also has
  `RELEASE_FIXED_LEN`, the literal offset probes, the regenerated fixture, the CLI reproduction and negatives, and
  the 2a plan; rung 2a's RETURN addendum lists each.)*

**What this adds to the build.** 2b.1: the per-slot entry holds the anchor version with no "unknown" state; the
tests `anchor_cleared_on_placing` and `base_rises_only_to_lowest_live_anchor_on_chain`. 2b.2: refusals for an
anchor version off the chain, below the base, and (boot) not equal to the compiled anchor. 2b.3:
`fresh_install_base_is_manifest_anchor`, and the installer's refusal of a bundle built against another root.

*(A closing paragraph here gave my reading that the boot check compares the kernel's anchor with the record's
copy of the anchor version. Relay 738 rejected that reading; section 16 and 4.4 now say the opposite.)*

## 16. Changes after the fourth re-read (relay 738, Dexter, 2026-12-07)

Accepted by the re-read: the manifest as the source of the anchor version, its lifecycle, and the three relay-723
sub-points. 2b.0 is not blocked. Changed here, before the 2b.1a format freeze:

| Finding | Change |
|---|---|
| My section-15 reading was wrong: the boot check must use the signed slot manifest, not the record's copy, which is the value an attacker would prefer we trusted | 4.4 says which copy is trusted: values come from the signed, hash-matched manifest object. The record's copy of the anchor version is only for applying the base rule at record-write time. |
| 4.4 never checked the manifest object against the record's hash, so a replayed signed manifest with the same kernel root would boot: a sequence rollback | 4.4: the manifest is read, hashed and compared with the record's hash, at select and at boot, before anything else. 4.3's table has the row. |
| 4.3's `verify_bootable` inputs did not include the new comparison | Its inputs are listed exactly, with the record's manifest hash and the kernel's compiled anchor version among them; both comparisons are inside the function. |
| The base-rise condition at `placing` was not stated | 4.1 has the step, in order, and says no other write moves the base. |
| 4.1 said the cap binds only when one update carries more than eight rotations | It also binds when rotations accumulate under a slot that is never retired. 4.1 says so, what the refusal reports, and the way out. |
| Section 12 row 1d still gave the old rule; 4.2 cited the write guard at its old path; 4.5 said "the base has not moved" | Row 1d marked superseded; the path is `kernel/src/drivers/block/`; 4.5 says the base is never above the slot's anchor. |

**What this adds to the build.** 2b.1: the `placing` step's three parts as one tested function, with
`base_stays_when_no_live_slot_remains` and `cap_refuses_ninth_rotation_under_a_pinned_base`. *(The first name is
retired: section 17 put the slot being placed into the minimum, and 4.1 now requires the other slot to be good,
so there is no "no live slot" case. Its place is taken by `base_does_not_rise_above_the_slot_being_placed` and by
the refusal's own test.)* 2b.2:
`verify_bootable` with the two new inputs; negatives `manifest_hash_mismatch_refused` (a validly signed older
manifest with the same kernel root) and `kernel_root_not_the_compiled_anchor_refused`.

**Rung 2a's change is built** (`claude/ot129-pq-2a-manifest`, `claude/ot129-pq-2a-signer`): the field, the rule,
the signer's argument, `RELEASE_FIXED_LEN`, the oracle, the offset probes, the fixtures, the CLI reproduction and
negatives, and the 2a plan. Its RETURN's addendum lists each site. The name in the code is `kernel_root_version`;
this note's "anchor version" is that field.

**Read by me, 4.1 to 4.6 together, after these edits.** I found and fixed one more thing while doing it: 4.3's
table said signatures are re-checked "from the stored manifest", which did not say where it is stored. It now
says the slot. I make no claim here beyond that; the previous round's closing claim of mine was wrong.

## 17. Changes after the final read (relay 751, Dexter, 2026-12-07)

Rung 2a's field is cleared as built (relays 750 and 751). The plan was not closed; three things were open, two of
them things section 16 said it had closed.

| Finding | Change |
|---|---|
| The base-rise step took its minimum over the *remaining* live slots only, so the `placing` write could raise the base above the release being placed, and 4.6's guarantee was false | The base rule is rewritten, once, in 4.1. The `placing` write records the incoming release's anchor version, and the minimum ranges over **every slot that is not `empty`, the one being placed included**. The invariant is stated, the reviewer's sequence is worked through in a table under both rules, and the reason the invariant survives each write is given. |
| The first record at a fresh install did not say what it holds | 4.1, "The first record": the slot `good`, its manifest hash, its anchor version, the floors and the base, in one write. |
| 4.1 carried the anchor section twice and still had the old accumulated-rotation paragraph; section 15 said "Nothing else in 2a moves" | 4.1's second half is rewritten from the top: one section for the anchor version, one for the base rule, one for the cap. Section 15's sentence is corrected in place. |
| (His 2d.) A fresh install cut short before its first record could boot through the "no readable record" row | 4.5: the target is made bootable only after the first record is synced. I have not read the installer's present order; 2b.3 settles how, and that is said. |

**How the duplicate got there.** My round-16 edit replaced a span of 4.1 by text positions and the two positions
were the wrong way round, so it inserted where it should have replaced. I did not re-read the section afterwards.

**What I did this time.** I worked the reviewer's sequence, and the opposite case where the base should rise,
through by hand before writing the rule; both are in 4.1. Then I read section 4 from 4.1 to 4.7 in order as it now
stands. Every statement about the base or the anchor version outside 4.1 now points to 4.1 and does not restate
it: 4.3's table row, 4.4's "which copy is trusted", 4.5's opening sentence and its two table rows, 4.6's rows and
its rollback paragraph. Sections 12 to 16 are history and say so at the top of 4.1's rule.

**What this adds to the build.** 2b.1: the `placing` write as one tested function over the whole record, with the
reviewer's sequence as a test (`base_does_not_rise_above_the_slot_being_placed`), the rising case, an abandoned
`placing` slot, a pending anchor, and the invariant checked after every write in the power-cut model. The `placed`
write's check that the anchor equals the one recorded at `placing`. 2b.3: the first record's fields, a boot of a
fresh install with the hash present, a negative with the hash changed, and a power cut before the first record
that must not boot the installed kernel.

**Two more edits, from reading 4.2 to 4.6 in full after the commit above.** I had told the PM I had read the
section end to end when I had only searched it for leftover phrases; I then read it, and changed two sentences:
the cap counts chain and pending rotations together (it did not say), and 4.6's note on the build host's forward
check now says the device does not rely on it (the reviewer had pointed out that it could be read against the
wrong release; with the base rule in 4.1 it no longer carries any weight on the device). I found nothing else that
disagrees with 4.1.

**Not established.** Whether the installer's present write order already makes the target bootable last. Whether
eight rotations is enough.

## 18. Changes after rungs 2b.0 and 2b.1 were built and read (relays 775, 783, 784; 2026-12-07)

| What the reviews and the PM's rulings said | Where it is now |
|---|---|
| The serial pin belongs in the images' cargo configs, not in xtask (rung 2b.0; accepted after relay 775) | Section 5 |
| A rotation with no release is refused, not stored (relay 783, choice 2; the PM kept the code) | 4.5 |
| A record always has a good slot; `placing` is refused unless the other slot is good (relay 783, choice 1) | 4.1, "A record always has a good slot" |
| The epoch is an argument from the signed manifest, not a record field (relay 783, choice 3) | 4.1, "What the record keeps of a slot's epoch" |
| Section 16's test name `base_stays_when_no_live_slot_remains` is stale (relay 783) | Section 16, retired there |
| The power-cut model's limits are obligations on the store (relays 783 and 784) | The layout note, section 5, on `claude/ot129-pq-2b-1`; rung 2b.1a carries them |

**Open, for the PM, before the format is frozen.** The prior-art read (the layout note, section 6) found that
`good_sequence` has no recovery from fast-forward: a holder of the release key can raise it so far that no honest
release is ever newer, and rotating that key out does not lower it. The recommendation there is that `good`
resets `good_sequence` to the newly good release's sequence when the chain moves to a root with a higher
`release_key_version`. **Closed 2026-12-13:** J.c. accepted it as relay 824 conditioned it, and it is built on
`claude/ot129-pq-2b-1`. Section 19 is the rule.


## 19. Sequence floors per release key version (accepted by J.c., 2026-12-13)

*Written 2026-12-13 after relay 824 (Jarvis) as a proposal. J.c. accepted it the same day, as the reviewer
conditioned it. It is built on `claude/ot129-pq-2b-1` (`signed-manifest-core`, `trust.rs` and `verify.rs`), and
section 4's tables now say the same (4.1's record table, 4.3's admission table, 4.5). The layout note's section
3a has the table of changes, the worked bytes and the tests. The wording below is the proposal's; read "would"
as "does".*

**The problem.** `good_sequence` only rises (4.5). A holder of the release key can sign a release with a sequence
near the top of the 64-bit range. Once a device marks it good, no honest release is ever above the floor, and the
root rotating that key out does not lower it: the device can never update again.

**The proposal.** Sequences are ordered within one release key version, not globally. The security order becomes
the pair (release key version, sequence). `good_sequence` means the floor of the **current committed** release key
version. When mark good moves the chain to a root with a strictly higher release key version, the floor becomes
that newly good release's own sequence, even if it is lower.

**Why it is safe, in the reviewer's terms.** A holder of only the old release key cannot make the root
authorisation the reset needs: a rotation needs both root pairs' signatures, consecutive root versions, and a
release-pair change that matches a higher key version (rung 2a's `advance`). A release is bound to the exact pair
and version its root authorises. The new pair must be fresh; re-authorising a compromised pair under a higher
version recovers nothing. Someone who controls one slot's artifacts cannot change the floor, the chain, a slot's
state or its recorded manifest hash.

**The three changes the reviewer requires beyond `good`** (relay 824, section 6):

1. **Admission must be able to reach the new release.** Today both the verifier and `placed` refuse a sequence at
   or below `good_sequence`, so a correct release under key version 2 at sequence 1 is refused while the floor is
   near the top. The comparison is made within the release key version the release is authenticated under. For a
   strictly newer version, any sequence from 1 is accepted, and the stored floor does not move until mark good.
2. **Rule 5 of the record compares within a version too.** Each live slot's sequence is compared with the floor
   only when the slot's admitted root has the committed chain tip's release key version. A candidate under a
   newer version is not held to the old floor. After a reset, the old good slot keeps its signed sequence; it is
   not rewritten, and it is not bootable under the new pair.
3. **`min_installed_sequence` gets a stated meaning across versions.** It is "this release may be applied over
   installed sequence N or later", and N is a sequence of the same release key version. Proposed rule: the
   release that crosses to a new key version must carry `min_installed_sequence` 0, and the verifier refuses a
   crossing release with any other value; within a version it works as today. 4.3's table row changes to say so.

**What `check_step` rule 2 would say.** The policy epoch never falls. With the release key version unchanged,
`good_sequence` never falls. It may fall in exactly one transition: a mark good that, in the same record, appends
the pending rotations to the chain, makes the trial slot good, and reaches a strictly higher release key version;
the new floor is that release's sequence, not zero. In that transition the base does not move and the other
slot's entry is unchanged. `check_step` checks this from the records' layout only. That the rotations are
authentic is the verifier's precondition, as it is for every change; `check_step` must not be read as
authenticating two version numbers.

**What stays as it is.** `policy_epoch`, the root version, the release key version, the minimum release key
version, the base and the generation only rise. A release key rotation does not undo a policy revocation.

**The byte layout needs nothing.** The committed root carries its release key version, and a slot's admitted root
version identifies its version. The meaning of the `good_sequence` field changes from "the highest sequence ever
marked good" to "the floor of the current committed release key version".

**A limit this does not remove, found in the same read.** The release signer can also fast-forward the **policy
epoch**. The verifier requires a manifest's epoch to be at least the root's and the floor, not equal to the
root's, and mark good stores the manifest's epoch. The reviewer signed an old-key release at the maximum epoch,
marked it good, and a legitimate release under key version 2 at epoch 2 was then refused. No root key was needed.
Keeping the epoch floor is right for revocation, so the reset above is not a full recovery: after such an attack
every later release must carry that maximum epoch and can never raise it. Closing this means either that only
the root may set the epoch (a manifest's epoch must equal its root's), or a root-authorised recovery of the
epoch. **That was a second decision, and the PM took the first option on 2026-12-13** (relay 847, item 9): a
manifest's epoch must equal its authenticated root's, through admission and mark-good, with no recovery path for
an already poisoned floor, because nothing is installed. It is built on `claude/ot129-pq-2b-1`; the layout note's
section 3b is the rule. What I had written: I recommend the first: the epoch is the revocation
counter, and the plan already says revocation is the root's act (4.3). It would change rung 2a's verifier rule
from "at least the root's" to "equal to the root's".

**A limit neither changes.** Whoever can write one copy of the trust record can already roll the record back, by
resealing an older record with a winning generation. That is the plan's limit for whoever has the disk (4.6).

**What the prior-art read supports, and what it does not** (relay 824, section 5). TUF and Uptane delete trusted
timestamp and snapshot metadata when those keys rotate. Neither says to reset an installed image's release
counter when its signing key rotates. So they support the idea of a counter that belongs to the key that signs
it; they are not a proof of this proposal. Android Verified Boot, read by the reviewer at source, advances its
stored floors only from slots that booted successfully, which supports moving at mark good; it has no rule for a
reset on key rotation.

## 20. Rung 2b.2: the admission decision as functions (2026-12-13)

Host only, stacked on `claude/ot129-pq-2b-1`; it does not need 2b.1a landed, because it uses the record's rules
and never the store. *The build was already made when this section was asked for (my report and the PM's go-ahead
crossed); it is at `claude/ot129-pq-2b-2`, `5772b7f92`. This section is the plan it must be held to; where the
build differs from it, the build is wrong.*

### 20.1 Three functions, and what each may know

| Function | The question (4.3, 4.6) | Inputs | It must not take |
|---|---|---|---|
| `admit` | May this update be placed over what is here? | The compiled anchor; the record, if readable; **which slot this kernel booted from, as a value only the boot check can make (20.2a)**; the admission switch; the manifest object; the rotations that came with it; the target slot; product and platform; the time, only if confirmed | Anything read from the slots; any flag that skips a check |
| `boot_root` | Which root does this kernel trust for this slot? | The compiled anchor; the record, if readable; the slot | The manifest; a clock |
| `BootRoot::running` | Which slot is running, for `admit`? | The `boot_root` result and the `verify_bootable` result for the same slot | Anything a caller could fill in by hand |
| `verify_bootable` | May this slot, admitted earlier, still run? | The root from `boot_root`; the manifest object as read from the slot; the record's SHA-512 of it; product and platform; the epoch floor; the compiled anchor version | A sequence, `min_installed_sequence`, a clock |

All three are pure: no disk, no clock, no setting is read inside them. They live in `signed-manifest-core`
(`no_std`, no `unsafe`). No primitive is written: signatures are rung 2a's, the hash is `sha2`'s SHA-512.

### 20.2 `admit`, in order

Each step refuses with its own reason; nothing is written by this function.

1. **The switch.** Off → refused (`Off::Disabled`), before anything is looked at. Off never means "accept".
2. **A record.** None readable → refused (`Off::NoRecord`): the floors are unknown (4.6, last row).
2a. **The running release is good, and the update is for the other slot** (added after relay 909):
   - the running slot is not a caller's word. It is a `Running` value, which only `BootRoot::running` makes,
     and only from a `boot_root` result and the `verify_bootable` result whose manifest hash it names. In a
     kernel that is: the slot the boot step loaded from, after its boot check passed;
   - what `BootRoot::running` trusts (the slot and the manifest hash in the `boot_root` result) is private and
     read-only, so it cannot be changed between `boot_root` and `running` (relay 924);
   - the record, **as it is now**, must hold that slot as `good`, with the same manifest hash the boot check
     matched → else admission is off (`Off::RunningNotGood`). A release that is `placed` or on `trial` admits
     nothing, whatever its anchor;
   - the update's target must be the other slot → else `TargetIsRunning`. A running release is never
     overwritten;
   - the compiled anchor's version must be the one the record holds for the running slot → else
     `NotTheRunningSlots`.
3. **The running kernel's anchor against the record** (4.6):
   - it verifies under its own root pair;
   - its version is not below the base → else `BelowBase`;
   - the record has a root at that version on its **committed** chain → else `NotReached` (a good slot's anchor
     is always committed; step 2a has already refused a slot that is not good);
   - that root is the anchor byte for byte → else `Fork`;
   - every rotation on the chain above it verifies, one step at a time → else admission is off
     (`Off::ChainDamaged`). The root reached is the **current root**.
4. **The update's rotations.** More than eight is refused before any is checked (it bounds the work). Each must
   verify as one step from the root before it (rung 2a's `advance`). The root they reach is the one the manifest
   is judged under.
5. **The manifest** (rung 2a's `verify_release`, unchanged), fed from the record: the committed release key
   version, `good_sequence`, the epoch floor. That gives 4.3's left column: both signatures; the release key the
   root names; the manifest's epoch equal to the root's and not below the floor; the sequence within its key
   version (section 19); `min_installed_sequence`; product and platform; expiry when the time is known; the
   kernel root version not above the root reached.
6. **The record's own rules, as a dry run:** `placing` (the other slot is good; the kernel root version is not
   below the base; the base may rise) and then `placed` (the exact cap after the base has moved; the root
   reached; the floor; the key version the update commits to). The manifest's SHA-512 goes in the slot's entry.

**Returns:** the verified release (its artifact checks are what the copy loop and the read-back use), the root,
and the two records to write, `placing` then `placed`. The caller writes `placing`, copies and reads back every
artifact, then writes `placed`. It never builds a record itself.

### 20.3 `boot_root`

4.6's table, row for row: no record → the anchor, floors unknown, admission off; an `empty` or `placing` slot →
refused; below the base, beyond the record, or a fork → refused; otherwise verify the rotations above the anchor
in order (the chain for a `good` slot; the chain and the pending rotations for a `placed` or `trial` slot), and
if one fails, the root is the highest reached before it and admission is off. **Admission is also reported off
for a slot that is `placed` or on `trial`** (`Off::RunningNotGood`), so `boot_root` and `admit` give the same
answer. It also hands back the record's
epoch floor and the record's SHA-512 for the slot's manifest, so the caller cannot take them from elsewhere.

### 20.4 `verify_bootable`

4.3's right column, in this order: the object's SHA-512 equals the record's, **before anything else, the stack
check included** (relay 909, item 3: the build had the stack check first; the build changes, not this line); role and
decoding; the release key; both signatures; the manifest's epoch equal to the root's and the root's not below the
floor; product and platform; the manifest's kernel root version equal to the compiled anchor version. Its return
type is its own (`BootableRelease`), so a boot check cannot be handed to code that wants an admission.

### 20.5 Tests the build owes

One refusal test per gate, each asserting the exact reason:

- both signatures (each slot damaged in turn), for `admit` and for `verify_bootable`;
- wrong key (signed by another pair under the trusted pair's identifier; and under its own); wrong role;
- wrong epoch; wrong platform; wrong product;
- replay (the installed sequence and below); `min_installed_sequence` not met;
- expiry with a confirmed time, and admitted without one;
- rotations: a skipped version, wrong order, a damaged signature, a kernel root the update does not reach, nine
  in one update, and the cap under a pinned base;
- the first release under a new release key from sequence 1, and refused if it names a release to apply over;
- revocation by epoch;
- the record's refusals surfacing: anchor version below the base; no good slot;
- the anchor: below the base, not reached, fork, not validly signed, reached only by pending rotations;
- a damaged chain: admission off, and `boot_root` gives exactly the proven prefix with the floors kept;
- `boot_root` for each slot state and with no record;
- boot: an older sequence and an aged release still run; `manifest_hash_mismatch_refused` (a validly signed older
  manifest with the same kernel root); `kernel_root_not_the_compiled_anchor_refused`;
- the run-time kill-switch: off refuses a valid update and a malformed one alike.

Every admitted case writes the two returned records through 2b.1's `check_step` and carries them to `good`.
Mutation controls: each rule removed in turn must fail a test, or be shown equivalent.

**Added after relay 909:**

- the reviewer's sequence: `fresh()`, admit `rel(7,0,3,1)` into A, `trial(A)`, run A, then an update for A and
  an update for B: both `Off::RunningNotGood`; and `boot_root` for the trial slot reports the same;
- a running release marked good after boot admits; a record whose running slot no longer holds the booted
  manifest's hash does not; the target being the running slot; the anchor not the running slot's;
- `Running` cannot be made from a `boot_root` of one slot and the boot check of another's manifest;
- the boot check with junk bytes and no stack at all answers `NotTheAdmittedManifest`;
- the boot check refuses a wrong product alone, with the platform right;
- the walk stops at the first rotation that fails and does not call the verifier again; a stack shortage in
  the walk is an error and not "damaged" (both on the walk's loop itself, with a counting verifier);
- a chain damaged in the middle: the root is the one before the damage, with later rotations present;
- **every** admitted case in the tests goes through `check_step` to `good`, not only some.

### 20.6 Standing rules

- **Kill-switch (I-2).** Run time: 20.2 step 1, tested. Build: nothing links these functions until 2b.3, whose
  feature-off check is byte for byte.
- **Byte oracle (I-12).** No new byte layout. The record's and the manifest's oracles are 2b.1's and 2a's.
- **Prior art.** No new source is used: the designs are those surveyed for 2a and in section 19 (TUF's root
  chain and roles, Android Verified Boot's floors moving only after a good boot).
- **Concurrency, I-14, drivers:** not touched; pure functions with no shared state.
- **Review wanted:** a code review and a security read from another model family, of the build against this
  section, with the standing "was anything weakened" item. Rung 2a's and 2b.1's tests are unchanged.

### 20.7 Not in this rung

The worker thread and its stack (2b.3), the installer's use (2b.3), the boot step and what boots instead (2b.4,
S13), the store (2b.1a), and the stack measurement of these functions on the kernel's verification stack (2b.3).
