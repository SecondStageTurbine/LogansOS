<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-129 rung 2b.0, qualify the verifier for the image targets (Seat Q), in progress

Branch `claude/ot129-pq-2b-0`, stacked on `claude/ot129-pq-2a-signer` @ `c5edbbf3b` (re-stacked 2026-12-07 after rung 2a gained the kernel root version field). Branch-only under landing
mode: no PR, no CI run. The plan is `docs/THINK-2026-12-06-ot129-2b-signed-admission.md` on
`claude/ot129-pq-2b-think` (sections 3, 5, 6 and 7).

## First result: the verifier builds for both image targets

This was the unknown the plan's section 3 named as deciding whether option A (verify in the kernel) stands.

| Target | Command | Result |
|---|---|---|
| `kernel/x86_64-neoplutarch.json` | `cargo build -p signed-manifest-core --release --target <json> -Zbuild-std=core,compiler_builtins,alloc -Zbuild-std-features=compiler-builtins-mem -Zjson-target-spec`, with `RUSTFLAGS='--cfg curve25519_dalek_backend="serial"'` | builds |
| `userland/x86_64-neoplutarch-user.json` | the same | builds |

So `ml-dsa`, `sha3`, `sha2`, `ed25519-dalek` and `curve25519-dalek` (serial backend) all compile for the kernel
target, with the default features of `signed-manifest-core` (verify only; `sign` off).

## Second result: what the verifier adds to a linked image, about 90 KiB

A probe outside the workspace: a `no_std` static library with one exported function that anchors a root, applies
one rotation, verifies a release and checks one artifact (everything a device does), built with the kernel's
release settings (`lto = true`, `codegen-units = 1`, `panic = "abort"`, `opt-level = 3`) and the serial backend,
against this repo's `Cargo.lock`. The baseline is the same library with the function replaced by one that only
allocates. Sizes are `size -t` over the archive (text includes read-only data).

| Target | Baseline | With the verifier | Added |
|---|---|---|---|
| `kernel/x86_64-neoplutarch.json` | 120,550 | 212,619 | **92,069 bytes** |
| `userland/x86_64-neoplutarch-user.json` | 120,492 | 212,541 | **92,049 bytes** |

No data or bss is added (16 and 4 bytes either way): the verifier has no static state.

How far to trust the number:
- It is the code reachable from the one function after link-time optimisation, which is what an image would keep.
  A real link may share some `core` routines the image already has, so the true cost may be a little lower.
- It includes ML-DSA-87 verification, SHA-3, SHA-512, Ed25519 `verify_strict` on the serial backend, and the
  envelope and manifest decoders. It does not include signing (`sign` is off).
- The probe is not in the repo. Its source is short and is reproduced in this branch's history only as this
  description; if the number is to be a tracked budget, the probe should become an xtask step. Not done.

**On section 3's question** (does option A, verifying in the kernel, stand): on size, yes by my reading. About
90 KiB of code and no static data is small beside the kernel image. The PM named no limit, so this is the number
for that decision, not the decision.

## Third result: stack on the kernel target, 92.6 KiB at the high-water mark

The same probe, built for each image target as a static library, linked into a small host program and run on a
1 MiB stack filled with a marker byte; the deepest byte overwritten is the high-water mark. The kernel target is
x86-64 code with no operating-system dependency, so it runs on the host as it is. The inputs are the fixture's
real signed objects (`tools/signed-manifest-tests/examples/dump-fixture.rs`, added on this branch, writes them).

| Target | What ran | Result | Stack used |
|---|---|---|---|
| `kernel/x86_64-neoplutarch.json` | anchor the root; verify the release under it; check the kernel artifact; apply the rotation (four ML-DSA-87 and four Ed25519 verifications in all) | every step accepted | **94,792 bytes (92.6 KiB)**, the same on three runs |
| `userland/x86_64-neoplutarch-user.json` | the same | every step accepted | 94,792 bytes (92.6 KiB) |
| kernel target, one byte of the release changed | the same | refused at the release (`rc=3`) | 94,792 bytes |

So the verifier's code for the kernel target not only builds: it verifies the real fixture and refuses a changed
one.

Against the constants: `signed_manifest_core::STACK_BYTES` is 192 KiB (ML-DSA-87's 160 KiB verify bound plus two
16 KiB margins), about twice this measurement. **The plan's worker stack of `STACK_BYTES` plus a guard page is
enough on this evidence, with that margin.** I do not propose lowering the constant from one measurement.

Limits of this number:
- It is an optimised build (the kernel's release settings). **Gate kernels are built in the dev profile.** The
  workspace optimises the post-quantum crates in dev for the user target for exactly this reason (rung 0b); whether
  the kernel's dev build does the same for these crates, and what an unoptimised `signed-manifest-core` costs on
  top, is not measured. It must be before 2b.3 runs a verification in a gate kernel.
- It is one input. ML-DSA verification's stack does not depend on the message, but a larger manifest or a longer
  rotation chain was not tried.
- It ran on the host CPU, not under the kernel: no interrupt frames were pushed onto this stack. A kernel worker
  stack also carries whatever an interrupt taken during verification pushes; that is the margin's job.

## The probe is in the repo: `tools/pq-probe/measure.sh`

Both measurements are now one documented command, so anyone can re-run them: `tools/pq-probe/measure.sh` (and
`PROFILE=dev tools/pq-probe/measure.sh`). It builds `tools/pq-probe` (a `no_std` static library, excluded from
the workspace) for the kernel and user targets against the repo's `Cargo.lock`, sizes it with and without the
verifier, links it into `harness.c` and runs it on a marked 1 MiB stack with the fixture's real signed objects
and with a tampered copy. Its output on this head:

| Target, profile | Added text | Stack, fixture accepted | Stack, tampered release refused |
|---|---|---|---|
| kernel, release | 92,096 bytes | 94,792 (92.6 KiB) | 94,792 |
| user, release | 92,076 | 94,792 (92.6 KiB) | 94,792 |
| kernel, **dev** | 1,068,682 | **159,464 (155.7 KiB)** | 158,664 |
| user, dev | 1,077,756 | 159,432 (155.7 KiB) | 158,632 |

(The release size differs by 27 bytes from the first run above because the probe's steps were reordered.)

**The dev row is a worst case, not what a gate kernel does.** The probe has its own workspace, so the repo's
`[profile.dev.package.*]` overrides, which optimise `pq-core`, `ml-dsa`, `sha3` and the rest in dev builds, do
not apply to it: this row is every crate unoptimised. A gate kernel sits between the two rows. I did not
reproduce the overrides in the probe, so the exact gate-kernel figure is still not measured; it is bounded above
by 155.7 KiB.

## The stack a caller actually has, and what follows

| Where a verification could be called from | Stack there | Enough for 92.6 to 155.7 KiB? |
|---|---|---|
| Any kernel thread, including a syscall on behalf of a process and the installer's path | 32 KiB (`kernel/src/sched/thread.rs:58`, `STACK_SIZE`) | **No, by a factor of three to five** |
| The same in the one build that raises it (`neo-test-arthur-real-brain-boot`) | 256 KiB | yes, but that is one test build's setting, not something to rely on |
| The boot thread before the scheduler | not read: I did not find where its size is set | unknown |

So **no caller's own stack can run a verification**, at boot or in the admission path. That is what the plan
already says (section 3: one dedicated worker with its own stack); the measurement confirms it is a requirement
and not a preference, and gives the size:

- `signed_manifest_core::STACK_BYTES` = 192 KiB. Against the optimised figure that is 99 KiB of margin; against
  the fully unoptimised one, 36 KiB.
- `pq-core`'s own entry check refuses to start a verification with less than 176 KiB remaining (its 160 KiB bound
  plus the verifier's 16 KiB margin), so a worker stack smaller than that fails closed with `StackTooSmall`, not
  with an overflow.
- **Proposed for 2b.3:** the worker's stack is `STACK_BYTES` (192 KiB) plus a guard page, and the boot-time check
  runs on that worker too, not on the boot thread. The kernel already has a precedent for a dedicated large stack
  with a recorded high-water mark (the inference stack; `kernel/src/mm/mod.rs` prints
  `inference_stack_high_water`). The worker should record its high-water mark the same way, so the first gate run
  gives the real in-kernel number, interrupts included.

## What this does not show

- **The exact gate-kernel stack** (dev profile with the workspace's overrides, in the kernel, with interrupt
  frames). Bounded above by 155.7 KiB here; the worker's own high-water mark will give it.
- **The boot thread's stack size.**
- **That an image build gets the serial backend.** The script sets the flag by hand.

## Still to do in 2b.0

- (Done: the dev-profile bound. Section 3's decision is the PM's: verification is in the kernel, 2026-12-07.)
- The serial pin in xtask for every image build, and its two guards (section 5).
- `Secret::fill_with` and the migration off `from_bytes` (section 6).
- How the worker gets its stack: a per-thread stack size or one dedicated static stack (section 3).
- (Done: the probes are `tools/pq-probe/measure.sh`. Not an xtask step and not run by CI.)
