<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-129 rung 2b.0, qualify the verifier for the image targets (Seat Q), in progress

Branch `claude/ot129-pq-2b-0`, stacked on `claude/ot129-pq-2a-signer` @ `f68911c1a`. Branch-only under landing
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

## What this does not show

- **Stack on the kernel target.** Not measured. It needs the code to run on that target with a stack probe; the
  plan requires the worker's stack size to come from that measurement, not from the user-target constant.
- **That the build is right, not just that it compiles.** No test ran on either target.
- The builds ran outside the kernel's and the images' own build configuration, so they do not yet show the pin
  reaching a real image build.

## Still to do in 2b.0

- The kernel-target stack measurement, and the decision in section 3 on both numbers.
- The serial pin in xtask for every image build, and its two guards (section 5).
- `Secret::fill_with` and the migration off `from_bytes` (section 6).
- How the worker gets its stack: a per-thread stack size or one dedicated static stack (section 3).
- Whether the size probe becomes a tracked xtask step.
