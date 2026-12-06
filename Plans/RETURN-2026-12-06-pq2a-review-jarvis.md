<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 577 — OT-129 rung 2a manifest and host signer (Jarvis)

Dispatch: `Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`, Section 577.
Reviewed `922612e9778789f34c9742b952f47e1b37c39da4..c6fc6c0a2503154ba0685c4a903eeb3638cbc649`:
the four manifest commits through `6c6bde0eb5ec7fb81ae6d3c6c61aa90ebc41fe57`, then the signer commit.
All source line references below are at `c6fc6c0a2`. RETURN branch: `codex/pq2a-review-jarvis`,
based on `origin/main` at `5a1760909105fbec6b36468109a6fdfd2c3fdda9`.

**Verdict: FAIL.** One reproduced signer refusal gap (item 3). The hybrid verifier and wire contract pass.
Item 4 also cannot be signed off as an implemented 2b pin: it is explicitly deferred, and trying that pin
exposes a required inventory change. This is a future admission requirement, not an unsigned-acceptance finding.

RAG: `curl --max-time 5 http://127.0.0.1:8404/health` returned connection refused (exit 7).
Used direct source reads. Reviewed and tested the exact head in detached worktree
`/tmp/jarvis-pq2a-review-c6fc6c0a2`; the RETURN branch changes documentation only.

1. **PASS — byte layout and independent oracle.**
   `userland/signed-manifest-core/src/envelope.rs:102` reads the 16-byte header and the fixed
   Ed25519/tag/id/64-byte signature, then ML-DSA-87/tag/id/4627-byte signature section (4763 bytes).
   `envelope.rs:154` writes the matching layout; `envelope.rs:166` signs the 26-byte domain prefix,
   header bytes 8..16, and body. `envelope.rs:54` supplies the two role-specific ML-DSA contexts.
   `userland/signed-manifest-core/src/root.rs:34` and `release.rs:129` match THINK sections 3.3/3.4:
   5264-byte root bodies, 120-byte release prefixes, little-endian fixed-width fields, and ordered artifact entries.
   `userland/signed-manifest-core/src/keys.rs:39` implements the individual and pair identifiers as specified.
   The chain is applied explicitly with `advance`/`advance_all`, then `verify_release`, rather than passed as
   an argument to `verify_release`; the caller still gets no partially authenticated result.

   `tools/signed-manifest-tests/src/oracle.rs:11` imports fips204 and sha2, with no writer, reader, or pq-core
   imports. Root bodies are hand-laid at `oracle.rs:91`/`:107`, the release at `:122`, the signed message
   at `:154`, the envelope at `:169`, and the new-then-old rotation at `:240`. Tags and field bytes are literal;
   public keys/signatures come from OpenSSL fixtures and independent fips204 operations (`oracle.rs:31`,
   `:49`, `:57`). `tools/signed-manifest-tests/src/tests.rs:173` checks body encoders and decoders separately;
   `tests.rs:200` checks whole signed objects byte for byte; `tests.rs:248` verifies the independent objects.
   All pass locally.

2. **PASS — required signatures, fail-closed parsing, bounded byte reads.**
   `userland/signed-manifest-core/src/verify.rs:32` checks both identifiers; `:36` uses Ed25519
   `verify_strict`; `:43` performs ML-DSA-87 verification even when the Ed25519 result is false; `:52` combines
   all results with bitwise AND and returns one `BadSignature`. Rotation checks execute both root pairs
   at `verify.rs:124`, so four signatures are required. `verify.rs:131` checks consecutive root versions and
   monotonic counters; `:194` checks the authorised release pair/version; `:203` applies epoch, sequence,
   device and optional-clock expiry policy. `TrustedRoot` and `VerifiedRelease` have private inner fields.

   `userland/signed-manifest-core/src/wire.rs:17` bounds every read against remaining bytes before splitting;
   `wire.rs:53` refuses leftovers. `envelope.rs:113` caps body length at 64 KiB before taking it;
   `envelope.rs:118` requires exactly the two specified suites in order, with exact signature lengths.
   `envelope.rs:86` refuses trailing fields, and `verify.rs:112` consumes exactly two rotation envelopes.
   `release.rs:178` caps count at 256 before allocation/iteration. Name length is a bounded u8 and its bytes
   must exist before copying (`release.rs:185`); the stricter 1..64/name-alphabet rule is applied at `:225`
   before returning a manifest. `release.rs:174`, `:194`, `:213` reject wrong digest suites, leftovers,
   invalid counters/labels, duplicates and disorder. No input-derived unchecked offset or allocation size found.
   Signature-slot negatives (`tests.rs:306`), four-signature rotation negatives (`:520`), truncation/tag tests
   (`:894`), and canonical re-encoding mutations (`:1005`) all pass.

3. **FAIL — [P2] the CLI signs a version-1 rotation that no trusted root can apply.**
   `tools/neo-sign/src/main.rs:279` checks only the root body's standalone rules. At `main.rs:282`,
   presence of `--previous-seed` selects `sign_rotation` without checking that root version is greater than 1.
   `userland/signed-manifest-core/src/root.rs:64` permits version 1; `sign.rs:110` emits the two envelopes.
   But `verify.rs:131` requires the incoming version to equal the current root's version plus one, and
   `root.rs:64` forbids a current root version of zero. Therefore this output can never be a valid rotation.
   Nor can the entire object be an anchor: `Envelope::decode` refuses its second envelope as trailing bytes.

   Concrete local reproduction, using test-only 64-byte seeds: root A = 32 bytes of 0x11 followed by
   32 of 0x12; root B = 32 of 0x31 followed by 32 of 0x32; release = 32 of 0x21 followed by 32 of 0x22.
   Derive `release.pub` with `neo-sign public`. Make `root-v1.bin` using root A, version 1, policy epoch 1,
   release key version 1 and minimum release key version 1. Make a valid `release.bin` with the release seed,
   those same epoch/key values, sequence 1, applies-over 0, product `logansos`, platform `x86_64-uefi`,
   version `0.1.0.0`, created 0, and artifact `kernel:kernel:kernel` containing the bytes `kernel`.

   ```sh
   neo-sign root --seed root-b.seed --previous-seed root-a.seed \
     --out bad-rotation.bin --root-version 1 --release-public release.pub \
     --policy-epoch 1 --release-key-version 1 --min-release-key-version 1
   # Actual: exit 0, writes 20,086 bytes. Expected: reject before signing/writing.
   neo-sign verify --root root-v1.bin --rotation bad-rotation.bin \
     --manifest release.bin --product logansos --platform x86_64-uefi \
     --installed-sequence 0 --policy-epoch 1 --now 0
   # Actual: exit 1, "bad-rotation.bin: refused (RootChain)".
   ```

   Control: omitting the rotation verifies successfully; signing the same rotation with only
   `--root-version 2` changed also verifies successfully. Reproduced with the exact-head executable.
   Reject `--previous-seed` with version 1 and add a CLI negative. For validation of contextual rotation
   rules (epoch/version decreases, release-pair changes), the signer would additionally need the previous
   trusted metadata; a previous seed alone supplies no such state. Device-specific release policy likewise
   remains the verifier's responsibility. The low-level `sign` API intentionally signs uninterpreted bodies
   (`sign.rs:76`); the concrete failure here is in the user-facing root command.

   Otherwise the signer matches the verifier: root bodies round-trip through the decoder (`main.rs:281`),
   release bodies pass the common encoder checks (`main.rs:393`), artifacts are hashed and sorted
   (`main.rs:365`, `:376`), and both signature slots are always generated (`sign.rs:91`). All five existing
   CLI tests pass, including fixture-byte equality, hedged signing and malformed-input refusal.

4. **FAIL to confirm an implemented 2b backend pin — explicit deferred work.**
   `userland/signed-manifest-core/Cargo.toml:19` pins ed25519-dalek 2.2.0, and the inventory pins
   curve25519-dalek 4.1.3 (`crypto-inventory.json:84`), but version pins do not pin the arithmetic backend.
   `Plans/RETURN-2026-12-05-seat-q-pq-2a-manifest.md:71` explicitly assigns
   `--cfg curve25519_dalek_backend="serial"` to 2b's image build. Neither this range nor the inspected
   main build wiring implements that flag. I can confirm the assignment to 2b, not its completion.

   The cached 4.1.3 source confirms the mechanism: `curve25519-dalek-4.1.3/build.rs:53` defaults x86-64
   to SIMD; `src/backend/mod.rs:55` selects AVX512 IFMA/VL on suitable nightly builds, otherwise AVX2 when
   available, otherwise serial. The exact-head default host build emits
   `cargo:rustc-cfg=curve25519_dalek_backend="simd"`. This affects implementation paths, size and stack/timing
   qualification, not the signed bytes or the requirement for both signatures. No image links the crate yet
   (`tools/signed-manifest-tests/src/inventory.rs:169`), so this is acceptable host-only debt, not target proof.

   Concrete pin trial from the exact-head worktree:

   ```sh
   RUSTFLAGS='--cfg curve25519_dalek_backend="serial"' \
     CARGO_TARGET_DIR=/tmp/jarvis-pq2a-review-c6fc6c0a2/target-serial \
     cargo test --locked -p signed-manifest-tests -p neo-sign
   ```

   The build emits backend `serial`. All 5 CLI tests and 20 of 21 manifest tests pass; the exact-closure
   inventory test fails at `tools/signed-manifest-tests/src/inventory.rs:79`: curve25519-dalek-derive,
   proc-macro2, quote, syn and unicode-ident are listed but no longer linked. That is an honest guard,
   not a crypto failure. Before 2b admission, pin serial in the actual target dependency build, qualify and
   record that target closure, and keep the inventory test exact for the selected build profile.

5. **PASS — no manifest-driven unbounded stack or retained object size found; measurements still absent.**
   `envelope.rs:41` caps an envelope body at 65,536 bytes; the actual accepted release body is at most
   `120 + 256 * (1 + 1 + 64 + 8 + 64) = 35,448` bytes (`release.rs:33`, `:178`, `:225`). A signed release
   is consequently at most 40,227 bytes, a root is 10,043 bytes, and a rotation is 20,086 bytes.
   Parser allocations are capped by body/count/u8-name bounds, including malformed bodies before final
   name validation. Signed messages are heap vectors (`envelope.rs:166`), not input-sized stack arrays.
   Public key storage is fixed-size boxed data (`keys.rs:27`). Signature checks and root-chain advancement
   are sequential (`verify.rs:124`, `:145`), with no recursion or retention of every chain step. A caller can
   supply arbitrarily many rotations/artifact bytes, so work scales with supplied input; it does not grow
   the stack or accumulate all artifacts' contents. `verify.rs:262` streams hashing with checked byte counts.

   `verify.rs:61` checks remaining stack against the primitive's 160 KiB plus a 16 KiB margin; the public
   recommended budget is 192 KiB at `verify.rs:74`. These margins are estimates, not a measured target
   high-water mark. The small-stack test passes (`tests.rs:1233`), but host tests on a large stack cannot
   establish target stack usage. The author's missing linked-size/stack measurements are explicit at
   `Plans/RETURN-2026-12-05-seat-q-pq-2a-manifest.md:51`; require them for the pinned 2b target build.

Additional standing checks: **PASS — no unexplained weakening found.** The pq-core dependent allowlist
expands exactly to the three new crates, and the feature-unification exclusion list names them explicitly
(`tools/pq-logic-tests/src/inventory.rs:319`, `:333`); the feature-change guard still runs. SHA-512 is an
additive suite-registry entry, with the exhaustive unknown-ID expectations updated accordingly
(`userland/pq-core/src/suite.rs:253`). No test is ignored or deleted; no timeout, budget or signature guard
is relaxed. The THINK's prior-art table is present (`docs/THINK-2026-12-05-ot129-2a-signed-manifest.md:29`),
with licence/version and design-versus-code distinctions. The package versions/inventory are locally checked;
this review does not claim a fresh upstream-maintenance audit.

Validation on the exact reviewed head, using the repository-pinned nightly:

- `cargo test --locked -p signed-manifest-tests -p neo-sign`: PASS, 21 + 5 tests.
- `cargo test --locked -p pq-logic-tests -p pq-core`: PASS, 45 + 3 tests, including inventory/feature guards.
- Serial-backend trial above: 25 passed, 1 inventory failure as detailed in item 4.
- Version-1 rotation reproduction and version-2 control: confirmed as detailed in item 3.
- RETURN-only `git diff --check`: PASS. No close-gate run or disk reclaim, per dispatch.
