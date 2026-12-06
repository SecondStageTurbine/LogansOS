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

Three limits are stated up front, because the design can't remove them:

- **The chain starts at our kernel, not at the firmware.** Firmware and Limine have no post-quantum check. The
  kernel that runs the admission check was itself loaded unchecked by anything we sign. 2b protects what the running
  system installs and selects next; it does not prove the running kernel.
- **The anti-rollback state on NeoFS stops a remote attacker, not someone holding the disk**
  (`Plans/PLAN-2026-12-02-robustness-survey.md` A3; J.c.'s decision 3(e): "counter on NeoFS, TPM later"). A disk
  snapshot restore puts the old state back.
- **There is no update system yet.** The installer writes slot A only (`kernel/src/installer.rs:22-28`); slot B, the
  activation flip, tries counting and "boot good" are OT-51 slice 1 and survey steps S13 and S14, and no design for
  S13 or S14 exists on `main`. 2b can build and gate its own half without them, up to a named point (section 7).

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
- **Not measured yet, and it decides whether A stands:** whether `ml-dsa`, `sha3` and `curve25519-dalek` (serial)
  build for `kernel/x86_64-neoplutarch.json`, what they add to the kernel image, and the real stack on that target.
  Rung 0b measured the user target only. Section 7's first rung is that measurement. If the kernel build fails or
  the size is unacceptable, B is the fallback and section 9 asks the PM where the line is.

## 4. The anti-rollback state

### 4.1 What is stored

One record, **`NEOTRUST1`**, kernel-owned. It holds what the verifier takes on trust from its caller
(`verify.rs:153-161`, `:79-101`):

| Field | Meaning | Rule |
|---|---|---|
| Format version, record generation | Which layout; which copy is newer | I-12: a hand-laid byte oracle |
| Trusted root metadata (the 5,264-byte body) | The root the device has advanced to | Changes only by a verified rotation, version + 1 |
| `policy_epoch` floor | The highest epoch the device has accepted | Never lowered, by anything |
| `good_sequence` | The highest release sequence the device has marked good | Never lowered |
| Per slot: release sequence, manifest SHA-512, state (empty, placed, trial, good) | What each slot holds | Written only by admission and by "mark good" |
| Checksum | Detects a torn or damaged copy | Not a security boundary; the content is checked against the anchor (4.3) |

It is stored the way settings already are: **two copies with a generation, the valid one with the higher generation
wins, and a write goes only to the other copy** (`userland/settings-core/src/lib.rs:8-27`). The difference from
settings is the writer: only the kernel writes it, and no file capability reaches it. Whether NeoFS can already
refuse userland opens of a path is **not checked**; if it can't, that guard is part of the rung.

### 4.2 Two different questions, two different checks

The 2a verifier answers "may this release be installed over what is here?" It refuses a sequence at or below the
installed one (`verify.rs:206-208`). At boot the question is different: "may this slot, which was admitted earlier,
still run?" J.c.'s decision keeps A/B fallback and the survey keeps same-epoch downgrade allowed (`neo> rollback`),
so the boot check must not refuse an older sequence just for being older.

| When | Signatures | Key and epoch | Sequence |
|---|---|---|---|
| **Admit an update** (before anything is placed) | both, under the trusted root | release key version current; epoch at or above the floor | strictly above `good_sequence`; `min_installed_sequence` met |
| **Select or boot a slot** | both, re-checked from the stored manifest | the same | not compared |
| **Mark good** | already checked | raises the epoch floor to the manifest's | raises `good_sequence` to the manifest's |

So **revocation is by epoch, not by sequence.** A release that must never run again is shut out by publishing a root
or a release with a higher `policy_epoch`; once a device marks that release good, every slot signed under a lower
epoch fails the boot check. An older release under the same epoch stays a permitted fallback. This is the research's
rule: recovery "may choose an older permitted deployment but cannot roll back a revoked trust policy" (§7a.1).

The boot check needs a second entry point in `signed-manifest-core`, a `verify_bootable` that shares every check
with `verify_release` except the sequence comparison. It is a small, reviewed addition to the 2a crate with its own
negative tests, not a flag on the existing function, so the admission path can't be called in the weaker mode by
mistake.

### 4.3 When the floors move, and the anchor

- **The floors move at "mark good", not at placement.** If they moved when an update was placed, a bad update that
  never boots would lock the device out of its working slot. Until S13 defines "boot good", this rung's only caller
  is the fresh installer, which marks its one slot good at the end of a successful install.
- **The root moves at admission**, when a verified rotation is presented, because a rotation is authentic on its
  own and delaying it helps nobody.
- **Every write is: new record to the other copy, sync, then act.** A power cut leaves either the old state or the
  new one. The floors only rise, so a lost write never loosens the device: it leaves it where it was. The host model tests cut the power at every write.
- **The anchor is compiled into the kernel:** the root metadata object the image was built against. At boot the
  stored root must be the anchor or a later version reached from it; a stored root below the anchor's version is
  refused. **If the record is missing or both copies are damaged, the device falls back to the anchor with zero
  floors and admission of updates is switched off until a recovery path re-establishes the state.** That fails
  closed for new updates and keeps the running deployment, which is the research's kill-switch. It also means
  deleting the record lowers the floors to the anchor's: that is the disk-holder attack the decision already
  accepts, and the note says so here so nobody reads the record as tamper-proof.
- **Test roots and the production root never mix.** Gate images are built against a test root whose seeds are in
  the repo's fixtures. A product image built against the test root must be refused by the build, the way
  `refuse_guard_off_image` scans an image for a marker (`tools/xtask/src/main.rs:9154-9183`). The production root
  key itself is J.c.'s to make, offline (decision 3(a)); nothing in this plan makes or holds it.

### 4.4 What 2b does not store

Slot priority, tries left and the one-shot boot entry are boot-assessment state (S13) and live where the loader can
act on them. `NEOTRUST1` records what is *permitted*; S13's state records what is *being tried*. Keeping them apart
means a tries-counter bug can't lower a trust floor.

## 5. The curve25519-dalek serial pin

**The problem (relay 577, item 4).** `ed25519-dalek` 2.2.0 and `curve25519-dalek` 4.1.3 are version-pinned, but the
arithmetic is not: on x86-64 the crate's build script picks its SIMD backend, and at run time it uses AVX2 or
AVX-512 when the CPU has them. Size, stack and timing then depend on the machine, and the gate runs on one machine.

**The pin.** Every image build sets `--cfg curve25519_dalek_backend="serial"`.

- The kernel gets it in `kernel/.cargo/config.toml` (`[target.x86_64-neoplutarch] rustflags`).
- Each userland image has its own `.cargo/config.toml` with `[target.x86_64-neoplutarch-user] rustflags`; there are
  about two dozen. Writing the flag into each by hand would drift. xtask already appends flags for the kernel
  through `CARGO_TARGET_<TRIPLE>_RUSTFLAGS` (`tools/xtask/src/main.rs:11500-11510`); the plan is one place in xtask
  that does the same for every image build, plus the check below for builds that don't go through xtask.

**The guard, so the pin can't silently fall off.** Two checks, both mechanical:

1. A compile-time check in `signed-manifest-core`: when built for an image target without the cfg, it is a
   `compile_error!`. The cfg comes in through the compiler flags, so the first-party crate sees the same value the
   dependency does. Host builds are exempt and say so.
2. A test that reads every image's build configuration and fails if one lacks the flag, for the images that link
   curve25519 without linking our crate.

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
| **2b.2 The admission decision, host only** | A pure function: anchor, trust state, manifest object, rotations, artifact digests, device identity, clock → admit with the next trust state, or refuse with a reason. `verify_bootable`. One negative test per gate in the research's list. The kill-switch regression. | 2b.1 | Host only | 1 to 2 |
| **2b.3 Fresh-install admission, in the kernel** | The verification worker and its stack; the installer verifies the bundle's manifest against the compiled anchor before it writes anything, checks each part's SHA-512 as it copies, and writes the first `NEOTRUST1`. The BLAKE3 pin stays as a second check. | 2b.2; section 3 decided | Kernel-touching and SMP-core: `full-alone`, AAG with a cross-family lens, pitfall bank. New QEMU scenarios: unsigned, one signature, wrong root, wrong platform, damaged part, power cut. VM only, as the installer is. | 2 to 4; the worker hand-off is where the risk is |
| **2b.4 Update and boot admission** | Admit an update into the other slot; re-check at select and at boot; mark good raises the floors; recovery | **Not startable:** needs OT-51 slice 1 (slot B and the flip), S13 (tries and "boot good"), the UEFI variable writer, and S14's design | Kernel-touching, and a Zenbook run for the loader half | Unknown until S13 and S14 exist |

2b.0 to 2b.2 are no-QEMU-design work for most of their length and don't conflict with other lanes. 2b.3 is the
first kernel gate of this lane.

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
