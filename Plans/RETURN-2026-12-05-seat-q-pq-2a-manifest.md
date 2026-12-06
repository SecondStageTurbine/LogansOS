<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Seat Q, OT-129 rung 2a — the signed-manifest contract, built (2026-12-05)

Design: `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md`. Branch `claude/ot129-pq-2a-manifest`, PR #180,
**stacked on #162** (`167461d1f`, unchanged). Host-only: no kernel file, no syscall, no image changes.

## What was built

| Piece | Where |
|---|---|
| The contract: envelope, root metadata, release manifest, verifier, host signer (feature `sign`) | `userland/signed-manifest-core` |
| The hand-laid byte oracle, the tests, the fixture script | `tools/signed-manifest-tests` |
| SHA-512 in the algorithm registry (`0x0401`) | `userland/pq-core/src/suite.rs` |
| This crate's cryptography inventory | `userland/signed-manifest-core/crypto-inventory.json` |

It follows the THINK as written. Two things were settled while building:
- **A rotation object is two envelopes over the same body** (the new root's, then the old root's). Each envelope
  keeps the fixed two-signature section, so one verification routine serves every object.
- **Extra rules the verifier enforces,** all with tests: the root pair may not also be the release pair, whole or in
  part; a different release pair requires a higher release key version, and a higher version requires a different
  pair; a manifest's sequence starts at 1 and its "applies over" value is below it.

## Evidence

**Byte oracle.** `oracle.rs` lays out root metadata versions 1 and 2, a release manifest, the signed message and
the whole envelope as literal bytes, without using the crate under test. The public keys and signatures in it
come from other implementations: Ed25519 from OpenSSL 3.0.13 (`fixtures/ed25519.txt`, made by
`fixtures/make-fixtures.sh` from seeds in the test) and ML-DSA-87 from `fips204`.
- The encoder and the decoder are each checked against the hand-laid bodies.
- **Our signer's output equals the hand-laid objects byte for byte**: 10,043 bytes of root metadata, the release
  object, and the 20,086-byte rotation. So the layout, the key identifiers, the signed message, the Ed25519
  signature (against OpenSSL) and the ML-DSA-87 signature (against fips204) all agree.
- The fixture, made without our code, verifies with it.

**Negatives** (20 tests in the new crate, all passing):
- one changed bit in every byte of the header, body, tags, key identifiers and Ed25519 signature, and a spread of
  the ML-DSA-87 signature;
- for each signature slot: zeroed, by a foreign key, foreign with the right key's identifier, and the right key
  over a different body;
- roles: a root-role signature re-labelled as a release and the reverse; the root pair signing a release;
- policy: the same release again, an older one, too old to upgrade from, a lower policy epoch, another product or
  platform, expired by one second, no clock, no expiry;
- release keys: retired by a newer root, the wrong key version either way, a manifest below the root's epoch;
- the root chain: only the new root, only the old, the wrong order, one algorithm from each, a stranger's pair, one
  envelope, three, two bodies, a version gap, the same version, backwards, any counter going down;
- structure: every rule of both bodies, wrong tags in either slot, every truncation length, trailing bytes;
- **one encoding per object:** 60,000 mutated inputs for each of the three decoders; whatever is accepted
  re-encodes to the same bytes (the test requires over 1,000 acceptances each, so it can't pass by rejecting all);
- splice: one release's body under another's signatures, and one artifact entry moved between releases.

**Target build.** `signed-manifest-core` builds for `x86_64-neoplutarch-user` and `x86_64-unknown-neoplutarch`.
Not done: a linked size figure and a stack figure for this crate; verification is one Ed25519 check plus the
ML-DSA-87 verification rung 0b measured (budget 160 KiB).

**Kill-switch.**
- Only `signed-manifest-tests` depends on `signed-manifest-core` (test). Signing is behind `sign`, off by default.
- `cargo tree --workspace -e all` for every other crate is byte-identical to #162's head (SHA-256 `6dcce6c5…`).
- `Cargo.lock` gains two entries, both ours. `ed25519-dalek` 2.2.0 and `sha2` 0.10.9 were already in it.
- Rung 0b's test that only its own test crate depends on `pq-core` is changed to name the two new crates. That is
  the deliberate change that test exists to force.

**Gate so far (local):** the new tests, `fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, and the
test-weakening guard ("clean"). CI runs on the PR; the result goes in a PR comment.

## What was weakened

Nothing. One assertion changed, as above, and it got stricter in what it names, not looser.

## For the PM

1. **Ed25519's closure has run-time CPU dispatch.** `curve25519-dalek` picks an AVX2 backend when the CPU has it,
   through `cpufeatures`. It falls back correctly on the older AMD machine, but it means two code paths, and the
   research asked for one portable path. It can be pinned to the serial backend with a build flag
   (`--cfg curve25519_dalek_backend="serial"`); that belongs with rung 2b's image build. pq-core's own closure has
   no such dispatch.
2. **`ed25519-dalek` 2.2.0, not 3.0.0.** 2.2.0 is in the lockfile already and adds nothing; 3.0.0 would add a
   second copy of the curve crate. Worth revisiting when the rest of the tree moves.
3. **The design choices in the THINK's section 6 still stand as recommendations** and are now in code: SHA-512
   digests, one manifest type, optional expiry, no recovery path for a lost root, seeds only, two signatures fixed.
   These bytes are permanent once an installed system carries a root. **A cross-family design read of the THINK
   and of `verify.rs` should happen before rung 2b builds on it.**
4. **This PR can't land before #162.** When #162 lands I re-stack onto `main` and re-gate.
5. Not built here, by design: where keys live, the key ceremony, the update download, A/B slots, the boot check,
   and the counter's storage (rung 2b and OT-121). The host signer is a library function, not yet a tool.

## Addendum, 2026-12-05: re-stacked onto #162's review fixes

#162 moved to `ee30f1bd0` (relays 523 and 524). This branch was replayed onto it (`git rebase --onto`), and takes
the new stack rule through:
- `TrustedRoot::anchor`, `advance`, `advance_all` and `verify_release` take the caller's `StackBounds` and return
  `Error::StackTooSmall`, before reading the object, when less than `verify::STACK_BYTES` (192 KiB) is left. It is
  its own error and is never reported as a bad signature. The signer takes the bounds too.
- A `SigningPair` now computes its public pair once, when it is made.
- Rung 0b's feature-unification test lists this rung's two crates among the post-quantum crates. With them
  included, the allow-list is unchanged: `ed25519-dalek` and `sha2` change no other crate's features.
- Tests: 21 here, 45 in `pq-logic-tests`, 3 in `pq-core`; workspace clippy clean.

## Addendum, 2026-12-06: the security read's item 3 (relay 578)

Dexter's read (`Plans/RETURN-2026-12-06-pq2a-security-dexter.md`) passed items 1, 2 and 4 and failed item 3
narrowly: the host signer left three plaintext copies of a seed unwiped. Fixed on `claude/ot129-pq-2a-signer`:

- **`neo-sign` reading a seed file.** `seed_file` reads exactly 64 bytes with `read_exact` into a
  `Zeroizing<[u8; 64]>`. There is no `Vec` any more. A longer file is detected by one more one-byte read, into a
  wiped buffer too.
- **`neo-sign keygen`.** The 64 entropy bytes are drawn into a `Zeroizing<[u8; 64]>`, which is wiped on every way
  out of the function, including the error returns.
- **`SigningPair::generate`.** Each 32-byte seed is drawn into a `Zeroizing<[u8; 32]>`. This adds `zeroize` to
  `signed-manifest-core` as an optional dependency that only the `sign` feature turns on; a device build links
  neither.

**Guards.** `tools/neo-sign/tests/cli.rs`: `every_plaintext_seed_buffer_is_wiped` reads the source of the five
functions that touch a seed and fails on a plain byte array, a `Vec`, or a whole-file read; I checked it fails when
`generate` goes back to a plain array. `a_seed_file_of_the_wrong_length_is_refused` covers 0, 63, 65 and 4096
bytes.

**Changed guard, not weakened:** `nothing_else_depends_on_the_contract` pinned the text `sign = []`. It now pins
`sign = ["dep:zeroize"]` and also asserts that the `zeroize` line is `optional = true`. The property it protects,
that signing is behind a feature that is off by default, is unchanged.

**What this does not cover.**
- `Secret::from_bytes` takes its array by value, so the compiler may leave a moved copy of a 32-byte seed in a
  dead stack slot. Closing that needs a fill-in-place constructor on `pq_core::Secret`, which is in #162; it is a
  rung 2b item, with the other "before `pq` goes into any image" requirements.
- The seed file is created mode 0600 on Unix only. On other systems it takes its directory's permissions; the
  tool's help text now says so. A real key ceremony runs it on Unix or sets the permissions itself.
- A source guard checks how the code is written, not what memory holds after the process exits.

## Addendum, 2026-12-06: the code review's items 3 and 4 (relay 577)

- **Item 3, fixed.** `neo-sign root --previous-seed … --root-version 1` used to exit 0 and write a rotation no
  device could apply. `root` now refuses `--previous-seed` with a root version below 2, before it reads a seed,
  signs or writes. Test: `a_rotation_to_version_one_is_refused_before_anything_is_written` (versions 1 and 0, a
  missing previous seed, and two controls: version 2 signs, a first root at version 1 signs). The tool's help now
  says which rotation rules it cannot check from a seed alone, and to run `verify --root OLD --rotation NEW`.
- **Item 4, deferred to 2b as accepted.** The serial-backend pin for `curve25519-dalek` is requirement 1 of the
  new section "Carried into rung 2b" in `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md`, with the other
  conditions the two reviews set.
- The source guard's last check was rewritten in the same commit: it now asserts a seed file is opened only in
  `seed_file`. The earlier form matched option-parsing lines by text and broke on this fix's refactor.
