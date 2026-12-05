<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Seat Q, OT-129 rung 0b, phase 1 — the plan and its evidence (2026-12-04)

Dispatch: `Plans/DISPATCH-2026-12-04-seat-q-post-quantum-0b.md`. Base: `origin/main` at `79a728cd8`.
Branch: `claude/ot129-pq-0b-primitives`. No code is added by this commit; it records what was checked today and
what phase 2 will build. Everything marked **measured** was run in this session on the repository's pinned
toolchain (`nightly-2026-04-16`).

## 1. The choice

| Algorithm | Shipping backend | Role of the others |
|---|---|---|
| ML-KEM-768 | **RustCrypto `ml-kem` 0.3.4** | `libcrux-ml-kem` 0.0.12 as a dev-only differential comparator (host tests only) |
| ML-DSA-87 | **RustCrypto `ml-dsa` 0.1.2** | `libcrux-ml-dsa` 0.0.12 as a dev-only differential comparator (host tests only) |

The official ACVP vectors are the oracle. The comparator is a second, independently written implementation (its
own Keccak, its own arithmetic) run against random inputs; it never ships.

**This departs from the research's ranking in one place:** it put libcrux first for ML-KEM. Reasons, all checked
today:
- libcrux's closure is not minimal with every optional feature off: `libcrux-platform` depends on `libc`, and
  `libcrux-traits` on `rand`, unconditionally, and proc-macro crates join the build. The RustCrypto closure has no
  `libc`, no `rand`, no `getrandom` and no proc-macro.
- The libcrux crate archives ship **no licence file** (the manifest says Apache-2.0). The survey rule wants the
  upstream licence text kept; every crate in the RustCrypto closure ships both licence files.
- `unsafe` in the primitive crates: `ml-kem` 0, `ml-dsa` 0, `module-lattice` 0; `libcrux-ml-kem` 102 occurrences,
  `libcrux-ml-dsa` 70 (SIMD back ends included in the count).
- One family for both algorithms shares `module-lattice`, `shake` and `keccak`, so the inventory is shorter.
- libcrux's formal-verification work is the argument for it. Its own documents limit that claim (incomplete proof
  table, no claim about compiled code), and using it as the comparator still gets us its independence.

Stack use does not separate the candidates for ML-KEM (section 3). It does favour libcrux for ML-DSA signing if
`alloc` were unavailable; our userland has an allocator, and with `alloc` on the two are level.

## 2. Prior-art table, re-checked 2026-12-04

Upstream heads were read with `git ls-remote`; all six equal the research's pins, so nothing moved since it was
written. Versions, dates and licences are from the crates.io API and the downloaded crate archives
(`.cargo_vcs_info.json`, `Cargo.toml`, licence files, `README.md`, `CHANGELOG.md`), not a summarizing fetch.

| Candidate | Licence | Release / crate commit | Repo head today | `no_std`, allocator | Randomness | Constant-time claim, audit | Take |
|---|---|---|---|---|---|---|---|
| RustCrypto `ml-kem` 0.3.4 | Apache-2.0 OR MIT | 2026-10-31, `6855b16a6cca` | `b26db85a9b44` (2026-11-17) | `no_std`; `alloc` optional | Caller: `from_seed(d‖z)`, `encapsulate_deterministic(m)` | `ctutils`/`cmov` selection; 0.3.3 removed secret-indexed lookups, 0.3.4 hardened reduction. **README: never independently audited** | **Code, as a registry dependency** |
| RustCrypto `ml-dsa` 0.1.2 | Apache-2.0 OR MIT | 2026-10-31, `25e6bf946725` | `69d25bc5ba2f` (2026-12-03) | `no_std`; `alloc` moves the large values to the heap | Caller: `from_seed(ξ)`; signing takes an RNG object we supply | 0.1.2 "fixed constant time issues"; rejection loop returns an error, bound 9362 attempts (the corrected minimum is 821). **README: never independently audited** | **Code, as a registry dependency** |
| `libcrux-ml-kem` 0.0.12 | Apache-2.0 (manifest only; no licence file in the archive) | 2026-11-19, `24330863b3d1` | `1d6a3ddd667d` (2026-12-03) | `no_std` with `std` off; pulls `libc`, `rand` | Caller passes byte arrays | Source-level secret-independence claim; compiled code excluded by its own README; no independent audit located | Dev-only comparator |
| `libcrux-ml-dsa` 0.0.12 | Apache-2.0 (same caveat) | 2026-11-19, `24330863b3d1` | same | same | Caller passes byte arrays | Maintainer "verified" badge; no independent audit located | Dev-only comparator |
| `fips203` 0.5.0 | MIT OR Apache-2.0 | 2026-10-23, `5564559d13ac` | `3a35e31ac19f` (2026-11-20) | `no_std`, no allocator | Caller RNG (`rand_core` 0.6) or seeds | README claim plus dudect; no audit | Nothing (fallback if a gate fails) |
| `fips204` 0.5.0 | MIT OR Apache-2.0 | 2026-10-23, `66129c49273f` | `a465e122b2a1` (2026-11-20) | `no_std`, no allocator | Caller RNG or seed | Constant time within one attempt; no audit | Nothing (fallback) |
| `pqcrypto-*`, AWS-LC | — | — | — | — | — | — | Rejected by the research (unmaintained; needs C, `std` and OS services). Not re-opened. |

None of the candidates is abandoned: every one has a release within the last two months.
**No candidate has an independent audit of the code we would ship.** Qualification here is the tests below; the
security read the dispatch names is still required before anything ships a secret.

Shipping closure (all Apache-2.0 OR MIT, both licence files in every archive): `ml-kem`, `ml-dsa`,
`module-lattice`, `hybrid-array`, `ctutils`, `cmov`, `crypto-common` 0.2, `kem`, `sha3` 0.12, `shake`, `digest`
0.11, `keccak` 0.2, `sponge-cursor`, `signature` 3, plus `rand_core` 0.10.1, `typenum`, `num-traits`, `cfg-if`
and `zeroize`, which `Cargo.lock` already has. **Fourteen new lockfile entries** for the shipping side. On x86-64
the closure has no run-time CPU-feature dispatch (`keccak`'s only detected back end is aarch64 SHA-3), so the
older AMD machine runs the same code as every other machine. `cmov` uses the CMOV instruction through inline
assembly on x86-64.

**Vendor or registry:** registry, pinned with `=` versions and the lockfile checksums. That is how the tree
already takes its cryptography (`argon2`, `chacha20poly1305`, `ed25519-dalek`), we carry no patch, and vendoring
nineteen crates would add a large diff nobody reviews. `NOTICE` gains the attribution. If the PM prefers
`third_party/`, it is a mechanical change.

## 3. Measured: target build and stack

**Target build (measured).** A probe library depending on each candidate with default features off built for
both `userland/x86_64-neoplutarch-user.json` and `userland/x86_64-unknown-neoplutarch.json`
(`-Zbuild-std=core,alloc`), for the RustCrypto pair and for libcrux plus fips203/fips204. Phase 2 repeats this
with a linked binary and reports code size.

**Stack (measured on the host, x86-64).** Each operation ran on a thread whose stack was bisected to the
smallest size that completes, in 4 KiB steps. A thread that does nothing needs 7 KiB, so subtract about that.
Sign includes expanding the key from its seed. Figures are KiB.

| Build | Backend | KEM keygen | encap | decap | DSA-87 keygen | sign | verify |
|---|---|---:|---:|---:|---:|---:|---:|
| release | RustCrypto, `alloc` on | 43 | 39 | 39 | 187 | 179 | 75 |
| release | RustCrypto, `alloc` off | 39 | 43 | 47 | 571 | 443 | 239 |
| release | libcrux portable | 31 | 35 | 39 | 119 | 191 | 107 |
| release | fips203 / fips204 | 31 | 31 | 35 | 307 | 311 | 231 |
| opt-level 0 | RustCrypto, `alloc` on | 83 | 83 | 83 | 339 | 343 | 155 |
| opt-level 0 | libcrux portable | 99 | 127 | 159 | 375 | 427 | 267 |

The userland main stack is 64 KiB (`kernel/src/sched/process.rs`, `USER_STACK_SIZE`). So:
1. **ML-DSA-87 does not fit the default stack with any candidate, in any build.** This is a property of the
   algorithm's size at this level, not of one library. A consumer runs signing and verification on a thread it
   creates with a larger stack (`SYS_THREAD_CREATE` takes a size). The crate will export the required stack per
   operation as constants, with a test that fails if a measurement exceeds them. **This matters for rung 2b:**
   the loader that verifies an update needs about 70 KiB of stack for one ML-DSA-87 verification, or more in a
   debug build.
2. **ML-KEM-768 fits in a release build and not at opt-level 0.** The tree already handles this for the vault's
   Argon2 with `[profile.dev.package.*] opt-level = 3`; phase 2 adds the same lines for the new closure.
3. Phase 2 re-measures on the userland targets; these host figures are the planning numbers.

## 4. Test vectors

Fetched raw with `curl` from `usnistgov/ACVP-Server` at `c719d09ba78c58c8a2083f0967c23fafb2e088bc` (still the
head today). The SHA-256 of all seven ML-KEM and ML-DSA `internalProjection.json` files equals the research's
table. They total 36 MB, so the fixtures are the ML-KEM-768 and ML-DSA-87 test groups copied out unchanged by a
committed script, with the raw-file hashes and the fixture hashes pinned in the test.

| File | Groups used (parameter set 768 or 87) | Cases |
|---|---|---:|
| ML-KEM-keyGen | tg 2 | 25 |
| ML-KEM-encapDecap | tg 2 encapsulation; tg 5 decapsulation; tg 9, 10 key checks | 55 |
| ML-KEM-encapDecap tr1 | tg 8 encapsulation; tg 3, 4 decapsulation (seed and expanded key); tg 11, 14 key checks | 87 |
| ML-DSA-keyGen | tg 3 | 25 |
| ML-DSA-sigGen and tr1 | external pure, deterministic and hedged: tg 5, 17; tr1 tg 9, 11, 33, 35. Internal interface: tg 12, 24; tr1 tg 22, 24, 46, 48 | 180 |
| ML-DSA-sigVer | tg 5 external pure; tg 12 internal | 30 |

Every case in those groups runs, not a selected few. Not covered, because our interface does not offer them: the
pre-hash variant (HashML-DSA) and the external-μ interface. The research's pinned case numbers were for
ML-DSA-65; the groups above are the ML-DSA-87 equivalents in the same files.

## 5. What phase 2 builds

1. **`userland/pq-core`**, `no_std` + `alloc`, feature `pq` off by default; with it off the crate is empty and
   pulls no dependency. Interface: `mlkem768::{keygen, encapsulate, decapsulate}` and
   `mldsa87::{keygen, sign, verify}` over fixed-size byte arrays and our own error type. No backend type appears
   in a signature.
2. **Randomness** comes in through one trait the caller implements, `fill(&mut [u8]) -> Result<(), E>`. An error
   returns before any output exists; there is no default source and no fallback. Tests: a source that fails on
   the first call and one that fails part-way.
3. **KATs** as in section 4, plus negatives: altered ciphertext (implicit rejection gives the vector's secret,
   never an error that tells them apart), altered signature, wrong key, wrong context, every wrong length, a
   non-canonical encapsulation key, a signature with out-of-order or repeated hint positions.
4. **Byte oracle**, hand-laid from FIPS 203 and FIPS 204 with only a host Keccak for the hashes: the
   encapsulation key (12-bit packing of `t̂`, then `ρ`), the ciphertext (10-bit and 4-bit compressed parts), the
   verification key (`ρ`, then 10-bit `t1`) and the signature (`c̃`, 20-bit `z`, the hint encoding), asserted
   against the crate's output byte for byte.
5. **Differential test** against libcrux on a few hundred seeded inputs per operation.
6. **Target build** for both targets with the feature on; code size and stack per operation reported.
7. **Inventory, first version:** a checked-in list (algorithm, parameter set, key and output sizes, crate,
   version) and a host test that resolves the crate's dependency closure and fails on any crate the list does
   not classify.
8. **Policy seam, first version:** the algorithm identifiers and the format version field as a small `no_std`
   module with its own byte oracle.
9. **Kill-switch:** no image enables `pq`; the product userland's dependency closure and binaries are shown
   unchanged with the feature off.

Depth: one crate, no kernel change. Expected two to three build-and-gate cycles; the uncertain parts are the
hand-laid oracle for the signature's hint encoding and the on-target stack figures. Gate: host tests, `fmt`, both
clippies, SPDX, `scripts/worker-close-gate.sh`; `gate-plan` is expected to say `full-alone` because the
workspace manifest and lockfile change.

## 6. Points for the PM on the decision record

1. **ML-KEM backend:** RustCrypto instead of libcrux (section 1). Say so if libcrux should ship instead; the
   wrapper hides the backend, so the switch stays cheap.
2. **Stack:** the decision record and rung 2b should carry the ML-DSA-87 stack requirement (section 3). It does
   not argue against ML-DSA-87; it needs a thread with a sized stack wherever a signature is made or checked.
3. **Nothing else in the decision record is contradicted by today's evidence.**

## 7. Update, 2026-12-04 evening (from the decision record's last two sections)

- **ML-DSA-87 is qualified with the same priority as ML-KEM-768.** Phase 2 builds and tests both halves together;
  the signature half is not deferred. Rung 2a (the signed-manifest contract) starts as soon as this rung gives it
  a qualified signature primitive, without waiting for rung 1.
- **For rung 1, not this rung:** there are two TLS client configurations, `userland/libneo/src/tls.rs`
  (`provider`, `client_config`: TLS 1.3 only, one cipher suite, secrets extracted for the kernel's record
  offload) and `userland/fetch-broker/src/tls.rs` (`config`: TLS 1.3 and 1.2, record layer in user space).
  Neither sets its key-exchange groups. Rung 1 puts one shared provider-and-policy function in `libneo` for both.
  What this rung owes it: `pq-core`'s ML-KEM interface takes and returns plain fixed-size byte arrays, so that
  function can wrap it as a key-exchange group without naming the backend.
