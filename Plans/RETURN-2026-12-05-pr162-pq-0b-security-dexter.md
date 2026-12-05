<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 524 — security read — PR #162 (OT-129 rung 0b, ML-KEM-768 and ML-DSA-87)

**MODEL:** DeepSeek. **This is the security read for PR #162; Dexter (DeepSeek), a different model family from
the Claude author, standing in for Muse.**

- **Reviewed head:** `167461d1f68875b4794f72986c7a9df56523be88` on `claude/ot129-pq-0b-primitives`, the head the
  dispatch names.
- **Dispatch:** `Plans/DISPATCH-2026-12-05-relays-523-524-pr162-pq-0b.md`, Section 524.
- **RETURN base:** `00ef696102fbb1592aa209565181415a1e737e63`, on the requested branch
  `codex/pr162-pq-0b-security-dexter`. All code line numbers below are the reviewed head's; the pinned-backend
  line numbers are the sources of the locked crate versions, not this branch.
- **Method:** read the code and tests at the head from the repo, then read the locked crate sources (`ml-kem`
  0.3.4, `ml-dsa` 0.1.2, `ctutils` 0.4.8, `hybrid-array` 0.4.15). Ran
  `cargo test -p pq-logic-tests --locked --offline`: **40 passed, 0 failed**. Did not run QEMU; the dispatch
  assigns the full-tier landing check elsewhere and I am not representing the PR's scenario passes as my own.
- **Overall: PASS on all five items for this host-only, feature-off rung; no security blocker found.** The
  residuals in the notes are for rung 2/rung 0a, not a reason to reject this PR: `pq` is off by default
  (`userland/pq-core/Cargo.toml:12-14`), no image enables it (`tools/pq-logic-tests/src/inventory.rs:293-318`),
  and the product closure is registry-only and checksum-pinned.

| # | Item | Verdict |
|---|---|---|
| 1 | Secret handling: zeroized on drop on every path, never logged, never in `Debug`, no non-zeroized copy | **PASS (narrow)** for pq-core's own seeds and shared secrets — note 1a records the backend residual |
| 2 | Constant time: no branch/index on secret in pq-core's own code; backend claims stated | **PASS (no wrapper regression)** — note 2a: no independent CT proof, backends unaudited |
| 3 | Decapsulation failure follows FIPS 203 implicit rejection | **PASS** — note 3a (wrong length is a documented API-length refusal) |
| 4 | Verification rejects every malformed signature/key without panicking; negatives cover it | **PASS** — note 4a (response coverage is sampled, not exhaustive) |
| 5 | Supply chain: pinned versions/checksums, nothing builds native code or fetches at build time | **PASS** — notes 5a/5b (manifest comment is looser than "exact"; `hazmat` is a docs-only feature) |

## 1. PASS (narrow) — pq-core's own secrets are zeroized, unlogged, and redacted; the pinned backend leaves some temporaries

**The wrapper's secret type is sound.** `Secret<N>` is a newtype with no `Clone`, no `PartialEq` and a `Debug`
that prints only the length (`userland/pq-core/src/secret.rs:6-42`). `Drop` calls `zeroize` on the array
(`secret.rs:32-36`), and `zeroize` writes through a volatile store plus a fence, so the wipe is not a dead store.
`as_mut` is `pub(crate)` (`:22-24`); only the crate can fill a secret in place. `as_bytes` is public and its doc
says every copy is key material (`:26-29`), and `from_bytes`'s doc pushes the caller's own copy back onto the
caller (`:12-16`).

**Every seed and shared secret pq-core returns is a `Secret`, and every error path drops it.**

| Operation | Secret it owns | Evidence |
|---|---|---|
| ML-KEM key generation | 64-byte `d‖z` seed | `mlkem768.rs:30-37` — `zeroed()`, filled in place, returned |
| ML-KEM encapsulation | 32-byte `m`; 32-byte shared secret | `mlkem768.rs:51-63` — `m` is a `Secret`; the result is `Secret::from_bytes(k.into())` |
| ML-KEM decapsulation | 32-byte shared secret | `mlkem768.rs:77-84` — result wrapped in `Secret` |
| ML-DSA key generation | 32-byte `ξ` seed | `mldsa87.rs:51-58` — `zeroed()`, filled in place, returned |
| ML-DSA signing | the seed is borrowed; the per-signature `rnd` is backend-held | `mldsa87.rs:69-105` — `signing_key(seed)` clones the seed into the backend's zeroizing `SigningKey` |

The `?` on `entropy.fill` at `mlkem768.rs:34`, `mlkem768.rs:57` and `mldsa87.rs:55` returns early, and Rust
drops the already-created `Secret` (zeroizing it) on the way out. The same applies to the entropy error inside
`sign` (`mldsa87.rs:90-99`): `sk` is dropped at function exit and its `Drop` runs. I found no `unwrap`,
`expect`, `panic!`, or early `return` in production `pq-core` that can bypass a `Secret`'s drop; the only
`assert!`/`panic!`/`unwrap` in the crate are in the `suite` test module (`suite.rs:175-275`).

**No logging, no secret `Debug`.** There is no `println!`, `eprintln!`, `log::`, `dbg!`, `trace!` or similar in
`userland/pq-core/src`. `Secret` redacts (`secret.rs:38-42`), `Error`/`EntropyError` carry no key material
(`lib.rs:44-60`, `:63-65`), and the backend key types pq-core names are redacted too: `DecapsulationKey`'s
`Debug` shows only the encapsulation key (`ml-kem-0.3.4/src/decapsulation_key.rs:134-143`) and `SigningKey` /
`ExpandedSigningKey` use `finish_non_exhaustive` (`ml-dsa-0.1.2/src/signing.rs:155-159`, `:655-659`).

**No copy in pq-core's own code.** The 32-byte ML-KEM `m` is passed to the backend as `&B32` via the
reference-cast `From<&[u8; 32]> for &Array` (`mlkem768.rs:58`), and the seeds are passed as `&Seed` the same way
(`mlkem768.rs:87`, `mldsa87.rs:134`). Those conversions are pointer casts (`hybrid-array-0.4.15/src/lib.rs:767-774`),
not copies. `Secret::from_bytes` takes ownership of the backend's `SharedKey`; no extra `let k = ...` copy is
made in the wrapper.

**Note 1a — the literal "every path / no non-zeroized copy" is true for pq-core, not for the pinned backend's
stack temporaries.** The backends' `zeroize` features clean their key *types* on drop
(`ml-kem-0.3.4/src/decapsulation_key.rs:158-175`; `ml-dsa-0.1.2/src/signing.rs:225-234`, `:660-678`), but not
every secret local:

- **A 64-byte ML-KEM seed copy is made by `KeyInit::new` and not wiped.** `mlkem768::decapsulation_key` calls
  `DecapsulationKey768::new(seed_ref)` (`userland/pq-core/src/mlkem768.rs:86-89`); the backend's `new` is
  `Self::from_seed(*seed)` (`ml-kem-0.3.4/src/decapsulation_key.rs:233-235`), a by-value `Seed` copy.
  `from_seed` then calls `Array::split`, which moves the halves out under `ManuallyDrop`/`ptr::read` and leaves
  the original bytes in place (`hybrid-array-0.4.15/src/lib.rs:246-258`). So `mlkem768::keygen`,
  `mlkem768::encapsulation_key` and `mlkem768::decapsulate` each leave that copy on the stack. Concrete input:
  any `mlkem768::keygen(&mut Fixed::new(&[0u8; 64]))`, or any `decapsulate` call.
- **Backend intermediates are not wiped.** `ml-kem`'s `decapsulate` builds `mp`, `Kp`, `rp` and `Kbar` as
  locals (`ml-kem-0.3.4/src/decapsulation_key.rs:188-194`); `ml-dsa`'s rejection loop builds `rhopp`, `y`, `w`,
  `z`, `cs2`, `r0` and `ct0` (`ml-dsa-0.1.2/src/signing.rs:331-380`). None of these has a `zeroize` call. The
  `SharedKey` the wrapper receives is zeroized, but these earlier copies are not.

If item 1 is read as covering the *whole stack* (pq-core plus the pinned backend), this is a narrow FAIL, and
the fix is either a wrapper-held `Seed` copy that is explicitly zeroized after `from_seed`, or a backend that
wipes its temporaries; it cannot be closed inside `pq-core`'s current calls for the ML-DSA intermediates. On the
code this PR owns, the item passes. I recommend **recording the residual for rung 2**, not bouncing a
host-only, feature-off rung: no image enables `pq`, and the risk requires a local memory disclosure to matter.

## 2. PASS (no wrapper regression) — pq-core adds no secret branch or index; the backends make no formal CT claim

**pq-core's own control flow never branches or indexes on secret data.** The only conditionals in the wrapper
are on public values:

- public key length and the FIPS 203 §7.2 modulus check before any entropy is drawn
  (`mlkem768.rs:67-69`, `:91-94`; the tests assert the entropy call count is 0 on a refused key at
  `negatives.rs:19-28`);
- the caller's `Hedge` choice, the public context length, and the byte count the random source supplied
  (`mldsa87.rs:75-77`, `:80-101`; `drawn` is a count, not secret bytes);
- the public signature/key/context lengths in `verify` (`mldsa87.rs:118-130`).

`Secret` has no `PartialEq` (`secret.rs:6-9`) and no `Clone`, so there is no accidental variable-time compare
or duplicate of a secret in the wrapper. The entropy adapter only adds a failed flag and a byte count
(`mldsa87.rs:140-187`); both are independent of the bytes the source returns.

**What the pinned backends claim.** `ml-kem` 0.3.4 and `ml-dsa` 0.1.2 both say plainly that they have never
been independently audited (`ml-kem-0.3.4/README.md:46`, `ml-dsa-0.1.2/README.md:29`); neither README makes a
formal constant-time claim. What they do have:

- `ml-kem` selects the implicit-rejection value with `ct_eq`/`ct_select` (`ml-kem-0.3.4/src/decapsulation_key.rs:188-194`)
  and compares keys with `CtEq` (`:146-156`); it does not use the comparison for the ciphertext decision in
  variable time.
- `ml-dsa` uses `ct_select` for `use_hint` (`ml-dsa-0.1.2/src/hint.rs:25-44`) and `CtEq` for key equality
  (`ml-dsa-0.1.2/src/signing.rs:217-223`). Its signing loop is inherently variable-time in the number of
  rejection-sampling attempts (`ml-dsa-0.1.2/src/signing.rs:331-380`); that is FIPS 204's construction, not
  something the wrapper introduces. Verification's `==` on `c_tilde` (`ml-dsa-0.1.2/src/verifying.rs:132`) is
  on public data.
- `ctutils` 0.4.8 supplies the CT primitives. It claims guaranteed constant-time equality/selection on
  x86_64/aarch64 via `cmov` asm, with a best-effort portable fallback (`ctutils-0.4.8/README.md:37-39`), and it
  is itself unaudited (`:48-56`). The pinned 0.4.8 is **not** affected by the past non-constant-time mask /
  `u128` advisory: RUSTSEC-2026-0385 is patched at `>=0.4.4`
  (https://rustsec.org/advisories/RUSTSEC-2026-0385.html), and `ctutils-0.4.8/CHANGELOG.md` records the 0.4.4
  fix plus the later 0.4.5–0.4.8 hardening.

**The wrapper does not undo any of it.** It never compares secrets, never uses a secret as an index, and passes
secret inputs by reference. The one thing the wrapper does add is the exactly-32-byte random draw check
(`mldsa87.rs:94-99`), which is a byte count.

**Note 2a — this is code inspection, not timing evidence.** The PR's own RETURN says timing evidence on real
hardware is still open, and I did not run a timing harness. The `ctutils` guarantee is platform-specific; the
userland targets are x86_64, but the backends are unaudited and ML-DSA's rejection loop is variable-time by
design. That is a rung-2 qualification item, not a wrapper defect.

## 3. PASS — a right-length bad ciphertext is implicit rejection, not an error

`mlkem768::decapsulate` accepts exactly `CIPHERTEXT_LEN` bytes and maps only a wrong length to
`Error::InvalidLength` (`userland/pq-core/src/mlkem768.rs:77-84`, the length check at `:81`). For a right-length
ciphertext the backend derives both the real key and the implicit-rejection value and selects one with
`ct_select` (`ml-kem-0.3.4/src/decapsulation_key.rs:188-194`); it returns a `SharedKey` with no `Result`, so
there is no error to distinguish. The doc comment says exactly that (`mlkem768.rs:71-76`).

The tests pin it from three directions:

- the NIST `tr1` group that mixes valid and altered ciphertexts and expects the implicit-rejection `k` —
  `kat_mlkem.rs:63-89`, which also asserts the group contains more than one `reason`;
- every single-byte change to a ciphertext changes the secret and is never an error — `negatives.rs:64-75`; a
  wrong private key gives a different secret, deterministically — `negatives.rs:46-62`;
- pq-core's altered-ciphertext value equals `fips203`'s for 200 rounds — `differential.rs:49-63`.

All passed in the run above.

**Note 3a — wrong-length input is a distinct API error, by design.** FIPS 203's `ML-KEM.Decaps` input is a
fixed-length ciphertext, so a wrong-length byte string is a protocol/API error, not a decapsulation oracle. The
doc at `mlkem768.rs:71-76` says only a wrong length is an error, and `negatives.rs:34-41` pins it. A caller that
must not expose the distinction should validate length before decapsulation; the wrapper cannot hide it without
changing the return type.

## 4. PASS — malformed signatures and keys are refused without a panic path

`mldsa87::verify` checks the verifying-key length, the signature length and the context length, then decodes the
signature and the key and maps every failure to `InvalidLength`, `ContextTooLong` or `InvalidSignature`
(`userland/pq-core/src/mldsa87.rs:112-131`). The backend's `Signature::decode` is total: `Hint::bit_unpack`
returns `None` for a non-monotonic cut, a cut past `ω`, non-zero padding or non-increasing positions
(`ml-dsa-0.1.2/src/hint.rs:128-161`), and `Signature::decode` returns `None` for a response coefficient outside
`‖z‖∞ < γ1 − β` (`ml-dsa-0.1.2/src/lib.rs:115-130`). `VerifyingKey::decode` has no failure mode for a
correct-length key (`ml-dsa-0.1.2/src/verifying.rs:168-177`); a wrong length is refused before it is called.
I found no panic path in the wrapper or the decoding path.

The negatives cover the classes:

- wrong key/signature lengths and a 256-byte context, with the 255-byte boundary accepted —
  `negatives.rs:77-121`;
- the wrong key, message and context (including bytes moved across the context/message boundary) and a
  bit-flipped verifying key — `negatives.rs:123-154`;
- every byte of the challenge hash and the hint, plus a spread of the response, over 500 altered signatures —
  `negatives.rs:156-183`;
- hand-laid signature faults: response at the range limit, non-zero hint padding, a cut past `ω`, cuts going
  down, repeated and unordered positions — `layout_oracle.rs:284-374`;
- the NIST verification group with modified response, hint, commitment and message — `kat_mldsa.rs:175-222`.

All passed in the run above.

**Note 4a — the response coverage is sampled, not every byte.** `negatives.rs:164-167` checks all 64 challenge
bytes and every 37th byte of the 4480-byte response (plus the last), not all 4480 bytes. The NIST modified-`z`
case and the range oracle cover the class, and the decoder is a total function by inspection; I would not call
this a gap, but it is not an exhaustive byte-by-byte proof of the response.

## 5. PASS — registry-only, checksum-pinned, no native build, no build-time fetch in pq-core's closure

**Versions and checksums.** `Cargo.lock` pins `ml-kem 0.3.4` (checksum `84ca78b66f46…`) and `ml-dsa 0.1.2`
(checksum `6f6d49c3f3f0…`) and every transitive crate in the closure; all are `registry+https://…` sources with
a checksum, and the path packages `pq-core`/`pq-logic-tests` have none, as expected (`Cargo.lock:1303-1337`). The manifest pins the two primitives exactly (`=0.3.4`, `=0.1.2`, `userland/pq-core/Cargo.toml:16-22`).
The inventory test compares the resolved `cargo tree` closure and a `Cargo.lock` walk against the inventory in
both directions (`tools/pq-logic-tests/src/inventory.rs:140-159`), and it passed. `cargo test --locked` also
passed, so the lock matches the manifest.

**No native build, no build-time fetch.** The linked closure is the RustCrypto tree plus `sha3`/`shake`/`kem`/
`signature`/`rand_core`/`zeroize`/`hybrid-array`/`ctutils`/`cmov`/`typenum`/`num-traits`/`cfg-if`. I checked
every linked crate's manifest: none declares `links`, and none is a `-sys`/`cc`/`bindgen`/`cmake`/`pkg-config`
wrapper. The only build script in the closure is `num-traits 0.2.19`; its `build.rs` calls
`autocfg::emit_expression_cfg` (a rustc language-feature probe) and does not fetch or compile native code.
`autocfg` is recorded as lockfile-only with that reason in `crypto-inventory.json` (`"build script of
num-traits"`). `cmov` uses inline `asm!` (`cmov-0.5.4/src/backends/x86.rs:16,33`), compiled as Rust, not a
build script. The dev-only comparator `fips203`/`fips204` 0.5.0 has no build script and is not in `pq-core`'s
closure; the other test-tool build scripts (`serde_json`, `generic-array`, etc.) are dev-only and link nothing
into `pq-core` or an image. The lockfile adds 25 packages and changes no existing package's version (the
removed lines are dependency-string disambiguations, e.g. `"digest"` → `"digest 0.10.7"`).

**Note 5a — the "Exact pins" comment is looser than it reads.** `ml-kem` and `ml-dsa` are `=`, but
`rand_core = "0.10"` and `zeroize = "1.8"` are caret ranges (`userland/pq-core/Cargo.toml:16-22`). The
`Cargo.lock` pins the resolved `rand_core 0.10.1` and `zeroize 1.8.2`, and the inventory test fails on a
version change, so the *build* is pinned; but a `cargo update` could move them within the ranges without a
manifest edit. Either make them `=` or change the comment from "Exact pins" to "Locked in `Cargo.lock`". Not a
security fail on the reviewed tree.

**Note 5b — `hazmat` is enabled but is a docs-only feature.** `ml-kem`'s `hazmat` feature is in the product
feature set (`userland/pq-core/Cargo.toml:19`), but the feature only un-hides the docs for
`encapsulate_deterministic` (`ml-kem-0.3.4/Cargo.toml:59`, `src/encapsulation_key.rs:43`); the function is
already public. The wrapper calls it only after drawing 32 fresh bytes from the caller's `Entropy`
(`mlkem768.rs:56-59`) and does not expose a deterministic-encapsulation API. No additional reachable surface.

## What I ran

- `cargo test -p pq-logic-tests --locked --offline` at the reviewed head: **40 passed, 0 failed** (KATs,
  negatives, layout oracle, differential, entropy, inventory, stack).
- `cargo tree -p pq-core --features pq -e normal --locked --offline`, and a manifest check of every linked
  crate for `links`/`build.rs`; `Cargo.lock` checksum walk.
- No QEMU. I am not claiming the PR's gate run as my own.

## Recommendation

This PR is safe to land as a host-only, feature-off rung. Before rung 2 turns `pq` on, record the backend
zeroization residual (note 1a) and the absence of timing evidence (note 2a) as qualification items: either
zeroize a wrapper-held `Seed` copy around `ml-kem`'s `from_seed`, or pin a backend that wipes its temporaries,
and get hardware timing evidence for the decapsulation/signing paths. Neither is a reason to hold this PR.
