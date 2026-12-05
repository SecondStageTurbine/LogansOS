<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Seat Q, OT-129 rung 0b, phase 2 — the primitives, qualified on the host (2026-12-04)

Dispatch: `Plans/DISPATCH-2026-12-04-seat-q-post-quantum-0b.md`. Plan: `Plans/RETURN-2026-12-04-seat-q-pq-0b-phase1-plan.md`.
Branch `claude/ot129-pq-0b-primitives`, PR #162. Host-only: no kernel file, no syscall, no image changes.

## What was built

| Dispatch item | Where | State |
|---|---|---|
| 1. The wrapper crate | `userland/pq-core` (`mlkem768`, `mldsa87`; feature `pq`, off by default) | Done |
| 2. Official known-answer tests | `third_party/acvp-vectors`, `tools/pq-logic-tests` (`kat_mlkem`, `kat_mldsa`, `negatives`) | Done: all 402 cases pass |
| 3. Independent byte oracle | `tools/pq-logic-tests/src/layout_oracle.rs` | Done, with the limit stated below |
| 4. Target build, code size, stack | `tools/pq-target-probe`, `tools/pq-logic-tests/src/stack.rs` | Built and linked for both targets; stack measured on the host, not on the target |
| 5. Cryptography inventory, first version | `userland/pq-core/crypto-inventory.json`, `tools/pq-logic-tests/src/inventory.rs` | Done |
| 6. Policy seam, first version | `userland/pq-core/src/suite.rs` | Done, no consumer yet |

## The interface

- `mlkem768::{keygen, encapsulation_key, encapsulate, check_encapsulation_key, decapsulate}` and
  `mldsa87::{keygen, verifying_key, sign, verify}`. Arguments and results are byte arrays, `Secret<N>` (wiped on
  drop, no `Clone`, no `PartialEq`, `Debug` prints no content) and one `Error` enum. No backend type appears.
- **Randomness** comes through the caller's `Entropy::fill`. Each operation draws once, exactly what its
  standard names (64, 32, 32, 32 bytes). A failing or short source gives `Error::Entropy` and no output.
  A hedged signature whose source fails is an error; it does not come back as the deterministic signature, and
  the wrapper also refuses a hedged signature that drew no randomness.
- **Private keys are seeds only** (64 bytes for ML-KEM, 32 for ML-DSA). The expanded encodings are not accepted:
  the backend's expanded ML-DSA key decoder does not validate its input and can panic on a malformed key.
- ML-DSA is the external pure interface with a context of up to 255 bytes. Pre-hash (HashML-DSA) is not offered.
- `suite`: a 4-byte tag (`version`, a reserved zero byte, a little-endian identifier) and five identifiers:
  Ed25519 `0x0101`, ML-DSA-87 `0x0102`, ML-KEM-768 `0x0201`, X25519 `0x0301`, X25519MLKEM768 `0x0302`. A reader
  refuses every other version, reserved byte, identifier and length. These numbers become permanent the first
  time a stored format uses them, so they want a look before rung 2a does.

## Evidence

**Official vectors.** NIST ACVP-Server at `c719d09b`, fetched raw with `curl`; raw and extracted SHA-256 pinned in
`extract.py`, the README and the test loader. 402 cases, every case in every selected group:

| Group | Cases | Run through |
|---|---:|---|
| ML-KEM key generation | 25 | pq-core (the 2400-byte expanded key compared through the backend) |
| ML-KEM encapsulation (both revisions) | 50 | pq-core |
| ML-KEM decapsulation, key as a seed (valid and altered ciphertexts) | 15 | pq-core |
| ML-KEM decapsulation, expanded key | 37 | the backend directly |
| ML-KEM encapsulation-key check | 20 | pq-core |
| ML-KEM decapsulation-key check (expanded) | 20 | the backend directly |
| ML-DSA key generation | 25 | pq-core (the 4896-byte expanded key compared through the backend) |
| ML-DSA signing, external pure, key as a seed, deterministic and hedged | 30 | pq-core |
| ML-DSA signing, external pure, expanded key | 60 | the backend signs, pq-core verifies |
| ML-DSA signing, internal interface | 90 | the backend directly |
| ML-DSA verification, external pure (valid; altered z, hint, commitment, message) | 15 | pq-core |
| ML-DSA verification, internal interface | 15 | the backend directly |

222 of the 402 run against the pinned backend directly, because they need an input pq-core refuses by design (an
expanded private key or the internal interface). They qualify the same arithmetic at the same pinned versions.

**Negatives.** Every wrong length for keys, ciphertexts and signatures; a 256-byte context; the wrong key, message
and context, including bytes moved across the context/message boundary; one changed bit in every byte of the
challenge hash and hint and a spread of the response; a non-reduced encapsulation-key coefficient at seven
positions; every single-byte change to a ciphertext (the secret changes, and it is never an error).

**Byte oracle.** Bit-packing, the ML-KEM encapsulation key, the ML-DSA verification key and the signature are
decoded by code written in the test crate from FIPS 203 and FIPS 204, pinned by hand-laid bytes, then run over the
official values and over pq-core's output. It checks field offsets and sizes, that `ρ` sits where the standard
puts it (recomputed from the seed with SHA3-512 and SHAKE256), coefficient ranges, and the canonical hint
encoding; hand-made faults (response at the range limit, non-zero hint padding, a cut past ω, cuts going down,
repeated and unordered positions) are each refused by pq-core. A hand-laid ML-KEM key (coefficient i is
5i + 1 mod q) is accepted. **Limit:** a layout check cannot recompute a lattice value by hand. The complete
expected bytes of whole keys, ciphertexts and signatures are the NIST vectors, which neither we nor the
backend's authors produced. The ciphertext has no range to check (every 10-bit and 4-bit value is valid), so its
layout evidence is its size arithmetic plus the vectors.

**Differential.** pq-core against fips203/fips204 0.5.0: 200 ML-KEM rounds (keys, ciphertexts, secrets, and the
implicit-rejection value for an altered ciphertext) and 60 ML-DSA rounds (keys, hedged and deterministic
signatures byte for byte, cross-verification, the same refusal of a changed bit). No disagreement.
The plan named libcrux as the comparator; its lockfile closure brings bindgen, clang-sys and about thirty more
entries, so the smaller pair is used. Its Keccak is from the same family as the backend's (an older major
version), so the differential test's independence is in the lattice arithmetic, not the hash.

**Target build and code size.** `tools/pq-target-probe` links every operation into a freestanding executable.
Release, LTO, `nightly-2026-04-16`; identical on `x86_64-neoplutarch-user` and `x86_64-unknown-neoplutarch`:

| Linked | Text and read-only data, bytes |
|---|---:|
| Scaffolding only | 150 |
| ML-KEM-768 | 35,645 |
| ML-DSA-87 | 72,271 |
| Both (they share Keccak and the lattice support) | 104,541 |

**Stack, measured on an x86-64 host** by filling the thread's unused stack with a marker and reading how deep
each operation wrote. The test fails if a figure exceeds the constant pq-core publishes.

| Operation | Test build (closure optimised), bytes | Release, bytes | Published budget |
|---|---:|---:|---:|
| ML-KEM-768 keygen | 37,774 | 29,015 | 48 KiB |
| ML-KEM-768 encapsulate | 29,086 | 31,815 | 48 KiB |
| ML-KEM-768 decapsulate | 31,774 | 36,231 | 48 KiB |
| ML-DSA-87 keygen | 209,358 | 219,351 | 320 KiB |
| ML-DSA-87 sign (from the seed) | 224,792 | 214,903 | 320 KiB |
| ML-DSA-87 verify | 77,714 | 106,150 | 160 KiB |

- ML-KEM-768 fits the 64 KiB userland main stack. ML-DSA-87 does not, for any operation.
- **Not done:** a measurement on the userland targets themselves. That needs the code to run under the OS, which
  is a QEMU scenario and outside a host-only rung. The host figures use the same compiler and architecture; the
  first consumer should re-measure in its own scenario.
- Verification through the wrapper is 76 to 104 KiB, more than the plan's "about 70". Rung 2b's loader should
  budget 160 KiB.
- The dev profile now optimises the closure (`[profile.dev.package.*]`, as for the vault's Argon2): unoptimised,
  ML-KEM needs about 80 KiB.

**Inventory.** `crypto-inventory.json` names 11 algorithms (2 offered, 5 internal hashes, 4 present in the
backend's source and not instantiated), 19 linked crates with exact versions, and 15 lockfile-only crates with
the reason each is not linked. The test resolves the closure two ways (`cargo tree`, and a walk of `Cargo.lock`)
and fails on any difference in either direction; a negative fixture shows an added crate and a moved version are
both reported.

**Kill-switch.**
- `pq` is off by default and every dependency of pq-core is optional behind it (asserted by a test).
- No workspace crate other than the test crate depends on pq-core (asserted by a test; rung 1 will have to change
  that assertion deliberately).
- The resolved dependency tree of every other workspace crate (`cargo tree --workspace -e all`, 1471 lines, the
  two new crates excluded) is byte-identical before and after: SHA-256 `6dcce6c5…d57926d` on `origin/main`
  `1fd0270ce` and on this branch.
- `Cargo.lock` gains 25 entries. Its 43 changed lines are existing dependents now writing `"digest 0.10.7"`
  where they wrote `"digest"`, because a second version exists; no existing package changes version.

**One thing the gate caught.** The first close-gate run failed `cargo clippy --workspace`: the test crate's
`sha2` came with its default `std` feature, and in a workspace-wide build Cargo unifies features, so `std`
reached `crypto-common`, which the kernel also links. Fixed by taking `sha2` without default features. The
product builds were never affected (they build one crate at a time), but it is the trap to remember when rung 1
adds dependencies: a test-only dependency can change a workspace-wide build.

## Gate

See the PR comment for the head, the close-gate result and the run URL. `gate-plan` says `tier=full-alone`
(reasons: `Cargo.lock`, `Cargo.toml`).

## What was weakened

Nothing. No test, budget, timeout or guard was removed, loosened or bypassed. The test-weakening guard lists
five item-level `#[allow(deprecated)]` in `kat_mlkem.rs` and `kat_mldsa.rs` as notices: the backend deprecates
its expanded-key encodings, and the official vectors that carry an expanded key need them. The one change outside the new
crates is additive: workspace members, an exclude, and dev-profile optimisation for the new closure only.

## For the PM to decide or pass on

1. **The NIST notice.** The vectors' licence is NIST's software notice (public service, keep the notice, say what
   you changed, acknowledge NIST; not subject to copyright in the United States). It is not on the allow-list in
   `CLAUDE.md` by name. The files are test data, used by host tests only and shipped in no image; the notice is
   kept in `third_party/acvp-vectors/LICENSE-NIST.md`. If that is not acceptable, the fallback is to fetch the
   vectors at test time, which breaks the hermetic rule, so I recommend keeping them.
2. **The identifier registry** in `suite.rs` wants a second pair of eyes before rung 2a writes it into a format.
3. **ML-DSA needs a thread with a 320 KiB stack** (160 KiB to verify) wherever it runs. Rung 2a's contract and
   rung 2b's loader should say so.
4. **Still open before anything ships a secret:** rung 0a (the random source), the security read this dispatch
   names, and timing evidence on real hardware. This rung tested function and layout, not side channels. Neither
   backend has an independent audit.
5. Fixture size: 8.4 MB of JSON under `third_party/acvp-vectors`.

## Addendum, 2026-12-05: the two review findings and the security read's residuals

Reviews at `167461d1f`: relay 523 (Jarvis, code) 6 pass, 2 fail; relay 524 (Dexter, security) pass on all five,
with residuals. This addendum supersedes the sections above where they differ.

**Finding 1, the kill-switch had no regression test. Fixed, and my earlier claim is corrected.**
- New test `the_pq_crates_change_no_other_crates_features` (`tools/pq-logic-tests/src/inventory.rs`): it resolves
  every package's features for the workspace with and without the post-quantum crates and fails on any difference
  that is not listed with its reason. A negative fixture shows a leaked feature is reported. Run against the first
  phase-2 head, it reports the `sha2` `std` leak the close-gate caught.
- **Correction.** The byte-identical `cargo tree` above was taken with the post-quantum crates excluded. That is
  what a product build gets (one crate at a time), and it still holds. A workspace-wide build (host tests, clippy)
  is different: two shared crates gain one additive feature each, `typenum` (`const-generics`, from the backends'
  array type) and `subtle` (`const-generics`, from the test-only comparator). Both only add trait
  implementations. They are the test's allow-list; anything else fails it.

**Finding 2, nothing stopped ML-DSA-87 running on too small a stack. Fixed in the interface.**
- Every `mldsa87` operation now takes the calling thread's `StackBounds` and returns `Error::StackTooSmall`,
  before drawing randomness or computing anything, when less than its budget is left (320 KiB to generate keys or
  sign, 160 KiB to verify). There is no way to call the module without the bounds.
- The check runs in a small frame and the work in a separate non-inlined function. A release build first folded
  them together, which made the check count the worker's own frame; the split fixed that, and the tests run in
  both profiles.
- Tests: refusal at 0, 4 KiB, 64 KiB and just under the verify budget, with no randomness drawn; enough to verify
  is not enough to sign; a real 128 KiB thread gets the error and ends normally instead of overflowing.
- **Limit:** the check is only as good as the bounds the caller supplies. The intended source is the kernel's
  description of the current thread (its lowest stack address); a caller that passes another thread's bounds
  defeats it. ML-KEM-768 is unchanged: it fits the main stack and has no check.

**Security read, done now:** `mlkem768` hands the backend a seed copy it owns and wipes it afterwards (note 1a).
This is best effort; the compiler may still give the backend a temporary of its own. The manifest comment about
pins now says which dependencies are exact and which are held by the lockfile (note 5a).

**Security read, carried forward as requirements before `pq` goes into any image** (also recorded in
`Plans/DECISION-2026-12-04-ot129-post-quantum.md`):
1. The backends do not wipe their temporaries: `ml-kem`'s decapsulation locals and seed copy, and `ml-dsa`'s
   signing-loop values. Closing it needs a backend that wipes them, or a patched vendored copy.
2. There is no independent constant-time evidence. The backends are unaudited and make no formal claim.

**Figures after the fixes:** code size 35,725 bytes (ML-KEM-768), 72,511 (ML-DSA-87), 104,861 (both); stack
figures unchanged. Tests: 45 in `pq-logic-tests`, 3 in `pq-core`.
