<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-129 rung 2a — the signed-manifest contract (2026-12-05)

Seat Q. This is the plan for rung 2a, written before any code, for the PM and a cross-family design read.
Sources: `Plans/DECISION-2026-12-04-ot129-post-quantum.md` (decision 3 and the evening update),
`docs/RESEARCH-2026-12-04-post-quantum-FINDINGS.md` §6 rung 2a and §7a, OT-121's update-lane decisions
(`docs/OPEN-THREADS.md`, J.c., 2026-12-02), `Plans/PLAN-2026-12-02-robustness-survey.md` (step S14 and its
prior-art table). Branch `claude/ot129-pq-2a-manifest`, stacked on #162 (`167461d1f`). Host-only.

## 1. What this rung is, and is not

It is **the contract**: the exact bytes of two signed objects, the rules a verifier applies to them, a `no_std`
crate that encodes, decodes and verifies them, and the tests that pin all of it. It decides what a signature
covers, so that rung 2b (admission at install and boot) only has to call it.

It is not: the signer's key ceremony, where keys are stored, the update download, A/B slots, the boot check, or
the anti-rollback counter's storage. Those are 2b and OT-121. Nothing here is linked into an image.

Already decided, and taken as fixed:
- Ed25519 **and** ML-DSA-87, both required (decision 3). There is no mode with one.
- An offline root key authorises a separate, replaceable release key (OT-121 (a)).
- Our own binary manifest with a byte oracle, not TUF JSON (OT-121 (d)).
- A monotonic counter against rollback, kept on NeoFS for now (OT-121 (e)).

## 2. Prior art

The robustness survey already covered this ground on 2026-12-02; the rows below are the ones this rung uses,
re-checked today (crates.io API and `git ls-remote`).

| Source | Licence | Version / head | What we take |
|---|---|---|---|
| TUF (the specification) | n/a (a specification) | read for its model | The design: separate roles, a root that authorises other keys, a new root signed by the old root and by itself, monotonic versions, expiry. No code: its clients (`tough`, `rust-tuf`) need `std` and async. |
| `ed25519-dalek` | BSD-3-Clause | 2.2.0 is in our lockfile; 3.0.0 released 2026-07-06; repo head `015e476fa92a` | Code, registry dependency: `verify_strict` (rejects small-order keys and non-canonical signatures). Which of the two versions is decided in phase 2 by which adds fewer lockfile entries next to pq-core's closure; both are maintained. |
| `sha2` (RustCrypto) | MIT OR Apache-2.0 | 0.10.9 in our lockfile; 0.11.3 released 2026-11-30; repo head `13ef79150e1b` | Code, registry dependency: SHA-512 for content digests and key identifiers. |
| `pq-core` (rung 0b, #162) | ours | `167461d1f` | ML-DSA-87 verification and, for the host signer, signing. |
| ChromeOS A/B counters, MCUboot's security counter | n/a | the survey's reading | Nothing in this rung; they shape 2b. |

No GPL code is read for more than its principle. Nothing is filed upstream.

## 3. The design

### 3.1 One envelope, two bodies

Both signed objects use the same outer layout. All integers are little-endian and fixed-width. There are no
optional fields, no padding and no trailing bytes: **every valid object has exactly one encoding**, and the
decoder refuses anything that would re-encode differently.

| Offset | Size | Field |
|---|---|---|
| 0 | 8 | magic `NEOSIG1\0` |
| 8 | 2 | envelope version, 1 |
| 10 | 1 | role: 1 root metadata, 2 release manifest |
| 11 | 1 | reserved, 0 |
| 12 | 4 | body length `n` |
| 16 | `n` | body (section 3.3 or 3.4) |
| 16+n | 4 | suite tag for Ed25519 (`01 00 01 01`) |
| 20+n | 32 | key identifier of the Ed25519 key |
| 52+n | 64 | Ed25519 signature |
| 116+n | 4 | suite tag for ML-DSA-87 (`01 00 02 01`) |
| 120+n | 32 | key identifier of the ML-DSA-87 key |
| 152+n | 4627 | ML-DSA-87 signature |

The signature section is a fixed 4763 bytes in this version: exactly two signatures, in this order. A different
count, order or algorithm is a different envelope version, never a tolerated variation. The suite tags are
rung 0b's (`suite.rs`); this rung adds one identifier to that registry, `0x0401` for SHA-512.

### 3.2 What each signature covers

Both algorithms sign the same message:

`"LogansOS signed object v1\0"` ‖ bytes 8 to 16 of the envelope (version, role, reserved, body length) ‖ body

- The fixed prefix separates these signatures from any other use of the same keys.
- The role is inside the signed bytes, so a release manifest can't be presented as root metadata or the reverse.
- ML-DSA-87 additionally gets the FIPS 204 context string `LogansOS/root` or `LogansOS/release`.
- Ed25519 is verified with `verify_strict`.
- **A key identifier** is the first 32 bytes of SHA-512(suite tag ‖ public key). The body names the identifier
  of the *pair* it must be signed by (below), so one signature can't be re-paired with a different partner key.
- Both signatures are always checked, and the result does not say which one failed.

### 3.3 Root metadata body (role 1)

It answers: which keys are the root, and which keys may sign releases.

| Size | Field |
|---|---|
| 4 | root version, starts at 1, rises by exactly 1 per rotation |
| 4 | policy epoch (never decreases) |
| 32 + 2592 | the root pair: Ed25519 public key, ML-DSA-87 public key |
| 4 | release key version (never decreases) |
| 32 + 2592 | the release pair: Ed25519 public key, ML-DSA-87 public key |
| 4 | lowest release key version still accepted |

Rules:
- Root metadata version `v` is valid if it is signed by **both keys of the root pair it names**, and, for
  `v > 1`, also by both keys of the root pair in version `v − 1` (TUF's rule). So a rotation object carries two
  envelopes over the same body; the encoding is the new-root envelope followed by the old-root envelope.
- A device holds one trusted root (compiled in at first, then the newest it has verified). It accepts a chain
  `v+1, v+2, …` only in order, each step verified against the one before.
- Because every step needs both algorithms under the old root, breaking Ed25519 alone can't replace the
  ML-DSA key, and the reverse.
- The release pair is authorised as a pair. A release key is retired by publishing root metadata with a higher
  "lowest release key version".

### 3.4 Release manifest body (role 2)

It answers: exactly which bytes make up this release, for which product, and where it sits in the order.

| Size | Field |
|---|---|
| 32 | identifier of the release pair that must sign this (SHA-512 over both key identifiers, first 32 bytes) |
| 4 | release key version |
| 4 | policy epoch |
| 4 | kernel root version: the version of the root metadata this release's kernel was built against (its compiled anchor), from 1. *Added 2026-12-07 for rung 2b; see the note below the table.* |
| 8 | sequence number (the anti-rollback counter) |
| 8 | lowest installed sequence this release may be applied over |
| 16 | product, ASCII, zero-padded (`logansos`) |
| 16 | platform, ASCII, zero-padded (`x86_64-uefi`) |
| 2+2+2+4 | version: major, minor, patch, build |
| 8 | created, seconds since the Unix epoch |
| 8 | expires, seconds since the Unix epoch, 0 for none |
| 4 | digest suite tag (SHA-512) |
| 2 | artifact count, 1 to 256 |
| per artifact | kind (1) ‖ name length (1) ‖ name (1 to 64 bytes, `a-z 0-9 . _ -`) ‖ length (8) ‖ SHA-512 digest (64) |

- **The kernel root version** was added before anything shipped in this format, so there is one layout, still
  `NEOSIG1` envelope version 1; the fixed part is 124 bytes (it was 120) and every field after the policy epoch
  moved by 4. Rung 2b needs it: the device's trust record keeps, per slot, which root that slot's kernel carries as
  its anchor, and that value has to be signed and known before the kernel ever boots
  (`docs/THINK-2026-12-06-ot129-2b-signed-admission.md`, sections 4.1 and 15). The verifier's rule here is small:
  the field is at least 1 and not above the version of the root the manifest is verified under (`Error::KernelRoot`).
  Whether it is on a device's chain and not below its base is rung 2b's check; this verifier holds one root.
- Artifacts are in strictly ascending order of (kind, name); a duplicate or misordered entry is refused.
- Kinds in this version: 1 boot image, 2 kernel, 3 system volume, 4 application bundle, 5 model. An unknown kind
  is refused, not skipped.
- The digest is over the artifact's exact bytes as delivered, and the length is checked before hashing.
  SHA-512, not the tree's BLAKE3-256, because the research asks for a digest with more than 128 bits of collision
  resistance against a quantum search under a signature meant to last.

### 3.5 What the verifier checks

`verify_release(trusted_root, root_chain, manifest, installed, now)` returns the verified manifest or one error.
In order: every length and reserved byte; the root chain, step by step; the release pair and its version
against the newest root; both signatures on the manifest; then policy:
- policy epoch not below the installed one;
- sequence strictly above the installed one, and the installed one not below the manifest's "lowest installed";
- the kernel root version not above the trusted root's version;
- product and platform equal to the device's;
- not expired, when the caller has a clock (`now` is optional: early boot may not have one, and says so).

`check_artifact(verified_manifest, kind, name, bytes)` then checks one artifact's length and digest.
The verifier never reports a partially verified manifest, and has no "accept unsigned" path. ML-DSA-87
verification needs a 160 KiB stack (rung 0b). Every verifying function takes the caller's stack bounds and
refuses, with an error of its own, when too little is left (added after relay 523).

### 3.6 The crate

`userland/signed-manifest-core`, `no_std` + `alloc`, in no image. Encoding and verification always; signing
behind a `sign` feature used only by a host tool (`tools/neo-sign`, minimal: make a key pair from supplied
randomness, sign a body, print an object). It depends on `pq-core` with `pq` on, so rung 0b's test that only the
test crate depends on `pq-core` is changed, deliberately, to name this crate too.

## 4. Tests

1. **Byte oracle.** A root metadata object and a release manifest laid out by hand in the test (every field's
   bytes written literally, offsets asserted), checked against the encoder and the decoder separately.
2. **Signatures from independent implementations.** The fixture's Ed25519 signature is made with the host's
   OpenSSL (3.0, which has Ed25519) and its ML-DSA-87 signature with fips204 (rung 0b's comparator), not with
   the code under test. The fixture's key seeds are in the test, so anyone can regenerate it.
3. **Negatives,** each a named test: either signature missing, altered, or swapped with a valid signature by a
   different key; one valid signature plus one for another body; a signature from the root pair on a release
   manifest and the reverse; a release manifest re-labelled as root metadata; wrong key identifier; wrong pair
   identifier; lower sequence, equal sequence, lower policy epoch, lower release key version, a retired release
   key; a kernel root version of zero, or above the trusted root's version (under the first root and under a
   rotated one), and the field changed in a signed object; wrong product or platform; expired; a root chain with a gap, out of order, or a step signed only by the
   new root, or only by the old one, or by one algorithm of each; artifact misordered, duplicated, with an
   unknown kind, a bad name, a wrong length, a wrong digest; every truncation length; trailing bytes; a
   non-zero reserved byte; an unknown envelope version or suite tag.
4. **Canonical form:** decode then encode gives the same bytes for every accepted object; a randomised
   mutation run never yields an accepted object that re-encodes differently.
5. **Splice:** artifacts and signatures from two valid releases can't be combined into a third.
6. **Inventory:** this crate's own `crypto-inventory.json` (it adds Ed25519 and SHA-512), checked the same way
   as rung 0b's.
7. **Kill-switch:** in no image; every other crate's dependency tree unchanged, shown as in rung 0b.

## 5. Scope in the units we use

Depth 3: the primitive (#162) → the encoding → the verifier's policy. No kernel change, no QEMU scenario of its
own; `gate-plan` will say `full-alone` because the workspace manifest and lockfile change. Expected two to three
build-and-gate cycles. The uncertain part is the root-rotation rules and their negatives, not the byte layout.
This rung stacks on #162: it re-stacks onto `main` once #162 lands, and its own PR waits for that.

## 6. Choices I made that the PM may want to change

Each is my recommendation; none is J.c.'s to decide under the standing rule, and none is built yet.
1. **SHA-512 for content digests** (research §6), adding identifier `0x0401` to the registry.
2. **One manifest type for images and application bundles** (decision 3 says one canonical manifest). It covers
   bundles *we* release. Signing by other developers is a different trust question (OT-44) and is not designed
   here.
3. **Expiry is in the format and optional to enforce,** because early boot may have no trustworthy clock. Rung
   2b decides where it is enforced.
4. **A rotation needs both the old and the new root, in both algorithms.** There is no recovery path if the
   root pair is lost: that is the offline key's job, and decision 6 keeps a hash-based signature as a later
   option for exactly that.
5. **Seeds, not expanded keys,** for the signer, as in rung 0b.
6. **The fixed two-signature section.** Adding a third algorithm later is a new envelope version, which is the
   point: the reader can never be talked into accepting fewer.

## 7. What it does not claim

A verified manifest says the bytes are the ones the release key signed, in an order the device has not seen
reversed. It says nothing about a device whose trusted root was replaced on disk, about firmware below our
loader, or about a counter restored from a disk snapshot (the research's hardware-monotonicity caveat).

## Carried into rung 2b: requirements the reviews of this rung set (2026-12-06)

Rung 2b (admission at install and boot) is the first rung that links this crate into an image. Its plan starts
with these; each is a condition of that rung, not an option.

1. **Pin curve25519-dalek's serial backend in every image build** (relay 577, item 4; accepted as deferred from
   2a, required in 2b). Version pins don't pin the arithmetic: `curve25519-dalek` 4.1.3 picks SIMD on x86-64 at
   build time and AVX2 or AVX-512 at run time. The image build sets `--cfg curve25519_dalek_backend="serial"`,
   and a build check fails an image whose build emitted any other backend. Size, stack and timing are measured on
   that backend only. The signed bytes don't depend on the backend.
2. **A fill-in-place constructor on `pq_core::Secret`** (relay 578, item 3, residual). `Secret::from_bytes` takes
   its array by value, so a moved copy of a seed can stay in a dead stack slot. Device code that ever holds a
   secret fills it in place.
3. **The anti-rollback state** (relay 578, item 2): where `installed_sequence`, `policy_epoch` and the trusted
   root are stored, and what protects them. The verifier's rules are only as good as those inputs.
4. **Target size and stack figures for `signed-manifest-core`**, measured the way rung 0b measured `pq-core`, and
   the caller's stack bounds taken from the real thread.
5. **The rung 0b list** in `Plans/DECISION-2026-12-04-ot129-post-quantum.md` ("Requirements before `pq` goes
   into any image") applies as well.
6. **The signer checks a rotation only as far as a seed allows** (relay 577, item 3). `neo-sign` refuses a
   rotation to version 1 and checks a root body's standalone rules. The rules that depend on the trusted root are
   the verifier's; a release process runs `neo-sign verify --root OLD --rotation NEW` before it publishes one.
