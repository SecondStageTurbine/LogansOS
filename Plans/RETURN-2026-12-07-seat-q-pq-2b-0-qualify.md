<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-129 rung 2b.0, qualify the verifier for the image targets (Seat Q)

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

## How the worker gets its stack (the PM's direction, 2026-12-07), for the 2b.3 note

**Chosen: the mechanism the kernel's inference stack already uses**, not a per-thread stack size. One dedicated
stack, mapped once at boot, switched onto for the call. A per-thread stack-size knob would change thread creation
for every thread and is a much larger review; the PM ruled it out and I found no reason to argue.

What `kernel/src/mm/inference_stack.rs` gives, read from its module note and `inference_stack_logic.rs`:

| Property | The inference stack | What verification needs |
|---|---|---|
| Size | 256 KiB, with a 64 KiB unmapped guard below and 4 KiB above | 192 KiB (`STACK_BYTES`); the measured need is 92.6 KiB optimised, 155.7 KiB at worst |
| Mapping | once, at boot, global, before any user pmap, so nothing is mapped or unmapped at run time | the same |
| One caller at a time | a yielding lock (`BUSY`): a second caller yields, with a short interrupt window each round | the same; see below |
| Interrupts | the call runs with interrupts on; the caller's flag is restored | the same: a verify is long enough that it must not run with interrupts off |
| Overflow | the low guard turns it into `#DF`, reported and halted | the same, and `pq-core`'s entry check refuses before that with `StackTooSmall` |
| Evidence | a canary and a fill pattern per call, folded into a high-water mark the census prints | the same; this is where the in-kernel stack figure will come from |
| Kill | a thread in an inference syscall is marked and never reaped while it owns the stack (CP-65) | the same class of rule is needed for the verifier's caller |

**A second stack of the same kind, not the inference stack itself.** Reasons, each checkable:
- the inference stack exists only in builds with the inference feature, and admission must exist without it;
- a forward takes seconds and holds the stack for all of it; a boot-time check or an install would wait behind a
  generate;
- the two have different owners and different kill rules, and one `BUSY` lock for both would tie them together.
So 2b.3 makes the mechanism reusable (the pure layout logic already is a separate file) and gives verification its
own region: 192 KiB, with guards of the same sizes.

**What serialises two verifications on the one stack.** Two things, and both are needed:
1. the stack's own lock, as `BUSY`: only one thread is ever on the stack;
2. the plan's one-request queue (2b plan, section 4.2): the worker is the only code that reads or writes the trust
   record, and one request is in flight at a time, so a read, a decision and a write cannot interleave with
   another's.
The first protects the memory, the second protects the record. With a dedicated worker thread as the only caller,
the first is never contended; it stays, because "never contended" is a property of the callers and the lock makes
it a property of the stack.

**Open for 2b.3, not decided here:** whether the caller switches onto the stack itself (as inference does, inside
its own syscall) or hands the request to a worker thread that lives on it. The plan says a worker; the inference
mechanism is the first shape. They differ in who can be killed and when, so 2b.3's note must pick one and give the
kill rule (CP-65's class, and CP-114's from #115 if the caller parks while it waits).

## The boot thread's stack

The kernel makes no stack-size request of the bootloader: its Limine requests are the base revision, framebuffer,
HHDM, memory maps, modules, executable address and MP (`kernel/src/main.rs:157-185`, `arch/x86_64/smp.rs:27`), and
`boot/limine.conf` and the linker script set no stack. The boot thread runs on the stack Limine supplies
(`kernel/src/sched/thread.rs:5`, `:131`). So its size is **Limine's default, which the kernel does not control**.
From my memory of the Limine protocol that default is 64 KiB; **I have not checked it against the pinned Limine
(v8.6.0) here**, which is a binary release with no source in this container. Either way it is far below a
verify's need, and under the accepted design nothing verifies on it. If a known boot stack is wanted, the fix is
one `StackSizeRequest` in `main.rs`; that is not part of this rung.

## `Secret`'s fill-in-place constructors, and the migration (plan section 6)

- `pq_core::Secret::fill_with(|bytes| …) -> Result<Secret<N>, E>`: the closure writes straight into the secret's
  own storage; on an error the partly written secret is dropped, which wipes it.
- `Secret::copy_from(&[u8; N])`: the same for a caller that already holds the bytes in a buffer it will wipe.
  **This is a second constructor; the plan named one.** `fill_with` with an error type that cannot occur did the
  same job less readably at the three call sites that copy, so I added it. It is five lines and has its own test.
- `Secret::from_bytes` stays, documented as for known-answer tests only.

Migrated (every non-test use of `from_bytes` in the lane):

| Site | Before | After |
|---|---|---|
| `signed-manifest-core/src/sign.rs`, `generate` | drew each seed into a `Zeroizing` array, then `from_bytes(*bytes)` | `Secret::<32>::fill_with(|seed| entropy.fill(seed))`: no second buffer exists |
| `tools/neo-sign/src/main.rs`, `split_seeds` | `from_bytes(slice.try_into())` | `Secret::copy_from(…)` from the caller's wiping buffer |
| `pq-core/src/mlkem768.rs`, `encapsulate` and `decapsulate` | `from_bytes(k.into())` | `Secret::copy_from(k.as_ref())`. The backend's own `k` is still not ours to wipe. |

**Consequences, declared:**
- `signed-manifest-core` no longer uses `zeroize` itself, so its optional `zeroize` dependency and
  `sign = ["dep:zeroize"]` are removed; `sign = []` again. The inventory test that pinned the dependency line now
  pins its absence. This reverses the change rung 2a's seed-wiping fix made to that test, for the reason that
  fix existed: there is no longer a buffer to wipe.
- `every_plaintext_seed_buffer_is_wiped` (neo-sign's source guard) no longer accepts `Secret::from_bytes(` as a
  wrapper, asserts neither source uses it, and asserts `generate` draws through `fill_with` and holds no array.
  One old assertion (that `generate` contains a `Zeroizing` buffer) is replaced by its opposite.
- New in `pq-logic-tests` (`secret.rs`): the constructors' behaviour, and a source guard over `pq-core`,
  `signed-manifest-core` and `neo-sign` that fails on any `Secret::from_bytes(`.

What it does not fix, as the plan says: the compiler may still move a `Secret` when it is returned or passed by
value. And rung 1.2's `tls_hybrid` is on another branch and is not migrated here; it builds its ML-KEM secrets
through `pq-core`, so it gets the `mlkem768` change when the branches meet, and its own X25519 key is a
`Zeroizing` array written in place already.

Run: `pq-logic-tests` 49 passed (was 45), `signed-manifest-tests` 22, `neo-sign` 9; workspace clippy
`-D warnings` clean; `tools/pq-probe/measure.sh` gives the same size and stack as before.

## The serial pin and its two guards (plan section 5)

**The pin.** Every image's `.cargo/config.toml` now has, in each `[target.*]` rustflags list:

```
"--cfg", 'curve25519_dalek_backend="serial"',
```

That is 20 files: the kernel's and the 19 userland images', covering all three image targets
(`x86_64-neoplutarch`, `x86_64-neoplutarch-user`, `x86_64-unknown-neoplutarch`). It is global, TLS's X25519
included (the PM's decision 3).

**A change from the plan, and why.** Section 5 said "one place in xtask". I put the flag in the config files
instead. `ci.yml` builds and lints images directly, without xtask (`cd kernel && cargo clippy`, `cargo build
--features product`, about forty `cd userland/neo-init && cargo clippy` lines). With an xtask-only pin those builds
would run without the flag, and guard 1 would stop them the day the kernel links the verifier. A config file is
read by every build of its image. The plan's worry was that twenty hand-written copies drift; guard 2 is what
stops that.

**Guard 1, compile time.** `signed-manifest-core/src/lib.rs` has a `compile_error!` for `target_os = "none"` or
`"neoplutarch"` without the cfg. Host builds are exempt and the comment says so. The crate's `Cargo.toml` declares
the two cfg values so the host lint stays quiet.

**Guard 2, a host test.** `tools/xtask/src/serial_pin_tests.rs` (runs in `cargo test --workspace`). *Rewritten
after relay 775 (Jarvis), which failed the first version on two points; both are fixed and each has a control.*
- `every_image_pins_the_serial_backend` walks the kernel and **every userland crate that links a binary or has a
  cargo config of its own**, not the configs that happen to exist. For each it requires a `.cargo/config.toml`,
  at least one `[target.*]` section, and the pin **inside the `rustflags` array** of every such section (the two
  elements, adjacent, in order). It names the crate and the section. A crate with a binary and no config is
  reported, not skipped.
- `the_pin_under_another_key_is_not_the_pin`: the reviewer's case (the pin's text under `rustdocflags`, with
  `rustflags` empty), the same spread over lines, with no `rustflags` key, after the array has closed, the two
  elements apart or swapped, and a key that only starts with `rustflags`. Each is reported.
- `an_image_without_a_config_is_reported_not_skipped`: the reviewer's other case, on the rule and on a scratch
  crate on disk (`src/main.rs`, and a `[[bin]]` manifest).
- `a_config_without_the_pin_is_reported`: the first version's controls, kept.
- **On the real tree, by hand, then reverted:** with neo-shell's pin moved under `rustdocflags`, and a new
  `userland/zz-new-image` with a `src/main.rs` and no config, the walk fails and names both.

**Third version, after relay 809 (Jarvis), items 1 and 2.** The second version still matched line text: a table
header with a trailing comment (`[target.y] # comment`) hid an unpinned target, and `[[bin]] # comment` hid a
declared binary. The guard now **parses** every cargo config and manifest as TOML, so a table or a `bin` array is
found however it is spelled. A config that does not parse is reported.
- The parser is the `toml` crate, 0.8, as a **test-only** dependency of xtask (`default-features = false`,
  `parse`). It adds five crates to the lockfile: `toml`, `toml_edit`, `toml_datetime`, `serde_spanned` (MIT OR
  Apache-2.0) and `winnow` (MIT). No image and no shipped tool links them.
- New tests: `a_table_is_found_however_its_header_is_spelled` (his input; a spaced header, a quoted key, a
  sub-table, a dotted key, an inline table; the same spellings pinned; cargo's one-string `rustflags`; a config
  that is not TOML) and `a_binary_is_found_however_its_manifest_declares_it` (his manifest; a spaced `[[ bin ]]`;
  an inline `bin` array; an unparseable manifest counts as an image; `[[bin]]` inside a string does not; his
  crate on disk with only a manifest and `image.rs`).
- **On the real tree, by hand, then reverted:** his two inputs exactly. `[target.relay809_unpinned] # valid TOML
  comment` appended to neo-shell's config, and `userland/zz-relay809-commented-bin` with his manifest. The walk
  fails and names both.
- **Still as before:** the walk covers the kernel and the immediate crate directories under `userland/`. He
  enumerated nested manifests too and found no current image outside that set.

**What neither guard covers (relay 775, item 1).** A build started outside the image's directory, for example
`cargo build --manifest-path userland/fetch-broker/Cargo.toml --target …` from the repository root, does not read
the image's cargo config, so it gets no pin and can select the vector backend. No checked-in CI, xtask or product
build does that. For a crate that links the verifier, guard 1 stops such a build. For one that links curve25519
only through TLS, nothing does.

**`tools/pq-probe/measure.sh` now fails on a wrong verdict** (relay 775, item 5). It used `|| true` on both harness
runs. Now the fixture must exit 0 and the tampered release must not. Control, by hand: with the tampering step
removed, the script prints "the tampered release was ACCEPTED" and exits 1.

**What I ran.**

| Check | Result |
|---|---|
| Guard 1 fires: `tools/pq-probe` with `--features verify` for the user target, no flag | `error: signed-manifest-core: this image is built without ...` |
| The same build with the flag | builds |
| Control: `userland/fetch-broker` built with the old config, `cargo build -v` | `curve25519_dalek` compiled with `curve25519_dalek_backend="simd"` (its build script's choice on x86-64) |
| `userland/fetch-broker` with the pin | compiled with `"serial"` only |
| xtask's extra kernel flags still apply: `CARGO_TARGET_X86_64_NEOPLUTARCH_RUSTFLAGS=-Zub-checks=no cargo config get` in `kernel/` | the list has the pin, the link arguments and the extra flag |
| `cd kernel && cargo clippy -Zjson-target-spec -- -D warnings` | clean |
| `cd userland/neo-init && cargo build -Zjson-target-spec --bin neo-init` | builds |
| `cargo fmt --all --check`; clippy `-D warnings` on xtask, signed-manifest-core, its tests and neo-sign | clean |
| `signed-manifest-tests` 22, `neo-sign` 9, `pq-logic-tests` 49, the two new xtask tests | pass |

**What the control does not show.** The fetch broker's linked binary has no `backend::vector` symbols with or
without the pin. TLS uses X25519, which is the Montgomery ladder, and that only uses the serial field code; the
vector backend is for Edwards points, which is Ed25519 verification, and no image links that yet. So today the pin
changes what `curve25519-dalek` is compiled as in every image, and changes no code an image runs. It starts to
matter at 2b.3, which is what it is for.

**Not run.** No QEMU scenario and no full `cargo test --workspace`; the close-gate waits for the rebase. Every image
rebuilds once because its flags changed. The branch touches build configuration, so as a PR it is `full-alone`.

## What this does not show

- **The exact gate-kernel stack** (dev profile with the workspace's overrides, in the kernel, with interrupt
  frames). Bounded above by 155.7 KiB here; the worker's own high-water mark will give it.
- **The boot thread's stack size as a checked number** (above: Limine's default, 64 KiB from memory, unverified).
- **A symbol-level difference in a shipped image** from the pin (above: none exists until an image links Ed25519).

## Still to do in 2b.0

- (Done: the dev-profile bound. Section 3's decision is the PM's: verification is in the kernel, 2026-12-07.)
- (Done: the serial pin, in every image's cargo config, and its two guards.)
- Rebase onto `main` and the close-gate, when rung 2a's branches may be rebased.
- (Done: `Secret::fill_with`, `copy_from` and the migration.)
- (Decided: the inference stack's mechanism, a second instance. The caller-or-worker shape is 2b.3's.)
- (Done: the probes are `tools/pq-probe/measure.sh`. Not an xtask step and not run by CI.)
