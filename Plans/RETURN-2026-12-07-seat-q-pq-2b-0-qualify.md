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

## What this does not show

- **Size.** The crates are generic and are only turned into code where they are used, so the library files hold
  almost none (`size` reports zero text for each). The image cost needs a small linked probe per target that
  calls the verifier. Not built yet.
- **Stack on the kernel target.** Not measured; the plan requires the worker's stack size to come from that
  measurement, not from the user-target constant.
- **That the build is right, not just that it compiles.** No test ran on either target.
- The build ran outside the kernel's and the images' own build configuration (a plain `cargo build` with the
  flags above), so it does not yet show the pin reaching a real image build.

## Still to do in 2b.0

- The linked size and stack probes for both targets, and the decision in section 3 on those numbers.
- The serial pin in xtask for every image build, and its two guards (section 5).
- `Secret::fill_with` and the migration off `from_bytes` (section 6).
- How the worker gets its stack: a per-thread stack size or one dedicated static stack (section 3).
