<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 578 — OT-129 rung 2a security read (signed manifest and signer)

**MODEL:** DeepSeek (Dexter), high. **This is the security read for OT-129 rung 2a; Dexter, a different model
family from the Claude author, standing in for Muse**, as the dispatch and the PL's 2026-12-04 stand-in rule say.

- **Reviewed branches / ranges:**
  - `claude/ot129-pq-2a-manifest` @ `6c6bde0eb`, range `922612e97..6c6bde0eb` (4 commits);
  - `claude/ot129-pq-2a-signer` @ `c6fc6c0a2`, range `6c6bde0eb..c6fc6c0a2` (1 commit, `tools/neo-sign`).
- **Dispatch:** `Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`, Section 578, read with
  `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`.
- **Design / evidence read:** `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md` and
  `Plans/RETURN-2026-12-05-seat-q-pq-2a-manifest.md`, both at the signer head.
- **RETURN base:** `54972d4f5df74616c23710ba8003d53ad6eb64a5` (`origin/main`), on the requested branch
  `codex/pq2a-security-dexter`. All line numbers below are the reviewed heads' (the verifier is byte-identical
  between the two heads: `verify.rs` SHA-256 `0792f945…` at both).
- **Method:** read the code and tests at the head; read the locked crate sources for the zeroization claims
  (`ml-dsa` 0.1.2, `ed25519-dalek` 2.2.0). No QEMU, and no close-gate run: the dispatch calls this a docs-only
  RETURN. I am not claiming the PR's gate run as my own.
- **RAG:** `http://127.0.0.1:8404/health` was unreachable in this session; fell back to `git show` + grep/read.
  Not a blocker.

| # | Item | Verdict |
|---|---|---|
| 1 | No manifest that fails either signature is accepted, including by downgrade | **PASS** |
| 2 | Replay and rollback | **PASS for the rule; the anti-rollback state is 2b, stated plainly below** |
| 3 | Signer key handling: never written outside the file, never logged, zeroized after use | **FAIL (narrow, host signer)** — the `Secret`/backend keys are wiped; the tool's plaintext input copies are not |
| 4 | Verifier has no panics, unbounded allocations or timing branches on secret data | **PASS** |

**Overall:** the manifest contract itself has no security blocker in items 1, 2 and 4. Item 3 is a host-signer
hygiene defect in `tools/neo-sign` (and one in `sign.rs`'s host-only `generate`), not a verifier flaw and not in
any image. It is fixable in the tool; the recommendation is to fix it before a real key ceremony, or record it as
a 2b key-ceremony item if the PM lands this rung as-is.

## 1. PASS — both signatures are mandatory, and there is no downgrade path

**The layout is fixed, not optional.** `Envelope::read` reads exactly: magic, envelope version, role, reserved,
body length, body, Ed25519 tag + key id + 64-byte signature, ML-DSA-87 tag + key id + 4627-byte signature
(`userland/signed-manifest-core/src/envelope.rs:102-132`). `Envelope::decode` then calls `Reader::finish`, so
trailing bytes are refused (`envelope.rs:86-91`, `wire.rs:52-59`). There is no signature-count field, no optional
signature slot and no second envelope version: a single-signature object is a truncation, and every truncation is
refused (`tools/signed-manifest-tests/src/tests.rs:957-971`).

**The tags are exact, not prefix-matched.** `expect_tag` decodes the 4-byte `SuiteTag` (which itself checks the
registry version, the reserved byte and a known algorithm) and then compares the algorithm
(`envelope.rs:175-183`; `userland/pq-core/src/suite.rs:151-166`). A different algorithm id, a different registry
version or a nonzero reserved byte is `Unsupported`; the wrong algorithm in either slot is `Unsupported` too
(tests `tests.rs:928-955`). An older envelope version is `Unsupported` (`envelope.rs:106-108`; test
`tests.rs:904-913`). The digest suite tag in a release body is required to be SHA-512
(`userland/signed-manifest-core/src/release.rs:174-177`).

**Both signatures are always checked against the authorised pair, and the result is one error.**
`check_signatures` computes `ids_match` with a bitwise `&`, computes the Ed25519 result with `verify_strict`, and
computes the ML-DSA-87 result, then accepts only for `ids_match & ed25519_ok & mldsa87_ok`
(`userland/signed-manifest-core/src/verify.rs:32-56`). It does not short-circuit on the first signature, and it
returns one `BadSignature` whether a key id or a signature failed (`verify.rs:52-56`). `verify_release` binds the
release pair id and key version to the trusted root first (`verify.rs:193-200`); `TrustedRoot::anchor` and
`advance` use the same routine (`verify.rs:92-101`, `:124-126`).

**The signed bytes cover what matters.** Both algorithms sign
`"LogansOS signed object v1\0"` ‖ header bytes 8..16 (envelope version, role, reserved, body length) ‖ body
(`envelope.rs:164-173`). The magic is fixed and checked; the role is both checked and signed; the body length is
signed. ML-DSA-87 additionally uses the role context (`envelope.rs:54-61`, `verify.rs:43-50`). Ed25519 is
verified with `verify_strict` (`verify.rs:36-42`). Key ids are the first 32 bytes of SHA-512(suite tag ‖ public
key), and each is compared to the trusted pair (`keys.rs:20-54`, `verify.rs:32-33`).

**The tests pin the negative classes.** `one_valid_signature_is_never_enough` covers zeroed, foreign-key,
forged-id and wrong-body signatures in each slot (`tests.rs:303-359`); `roles_are_separate` covers relabelling
and the root pair signing a release (`tests.rs:361-398`); `any_altered_byte_is_refused` flips a byte in every
dense byte and a spread of the ML-DSA signature (`tests.rs:273-294`); `envelope_rules` covers version, role,
reserved, trailing byte, tags, unknown algorithm and every truncation (`tests.rs:894-971`). I found no accepted
object with a missing, malformed or downgraded signature.

## 2. PASS for the rule — the anti-rollback *state* is 2b, stated plainly

**What rung 2a implements.** `verify_release` refuses a sequence at or below the installed one:
`manifest.sequence <= device.installed_sequence` → `Error::Rollback`
(`userland/signed-manifest-core/src/verify.rs:206-208`). That rejects replaying the same release and any older
one, and `device.installed_sequence < manifest.min_installed_sequence` → `Error::TooOldToUpgrade`
(`verify.rs:209-211`). `policy_epoch` may not go below the device's or the trusted root's
(`verify.rs:203-205`). The root chain moves only by `root_version + 1`, with policy epoch, release key version and
minimum release key version non-decreasing, and a release-pair change exactly when the release key version rises
(`verify.rs:128-140`). `TrustedRoot::advance` requires both the new root's pair and the old root's pair, each with
both algorithms (`verify.rs:110-126`). A root rotation replayed to a device already at its version is refused by
the `+ 1` rule; a rotation with a gap or out of order is refused by `advance_all` applying each step in sequence
(`verify.rs:144-151`).

**What rung 2a deliberately leaves to 2b.** The checks above are only as good as the `installed_sequence` and
`policy_epoch` the caller passes in, and the trusted root the caller holds. This rung does **not** store the
monotonic counter, the installed sequence or the trusted root. The THINK says so in §1 ("It is not: the signer's
key ceremony, where keys are stored, the update download, A/B slots, the boot check, or the anti-rollback
counter's storage. Those are 2b and OT-121."), in §3.5, and in §7 ("It says nothing about a device whose trusted
root was replaced on disk … or about a counter restored from a disk snapshot"). Seat Q's RETURN repeats it under
"What was not built here". So:

- If 2b passes `Device { installed_sequence: 0, .. }` to a device that has actually installed a newer release, an
  older, validly signed manifest with `sequence = 1` is accepted as a fresh install. Concrete input:
  `neo-sign verify --root root.bin --manifest old.bin --product logansos --platform x86_64-uefi
  --installed-sequence 0 --policy-epoch 1` returns `ok` for an old sequence-1 manifest. That is the intended
  fresh-device behaviour; it is not device-level rollback protection.
- Restoring the counter from a disk snapshot, or re-anchoring to an older root, is outside this rung by design
  (THINK §7). The hardware-monotonicity caveat is the research's and remains for 2b/OT-121.

**Expiry is optional by design, and that is a 2b decision.** `verify_release` takes `now: Option<u64>`, and when
`now` is `None` it skips the expiry check (`verify.rs:215-220`). The tests pin both sides: an expired manifest is
`Expired` with a clock, and accepted with no clock (`tests.rs:440-447`). Early boot may have no trustworthy clock,
so this is the THINK's §3.5/§6 choice; 2b must pass a clock wherever expiry is meant to be enforced, or an expired
manifest remains acceptable.

**Two 2b API hazards, not 2a defects.** `TrustedRoot::anchor` accepts any self-consistent root object and says
plainly that the trust comes from where the bytes came from (`verify.rs:83-101`). 2b must call it only with
compiled-in or already-admitted image bytes, never with network/update bytes, or an attacker supplies their own
root pair and any manifest verifies. Likewise `verify_release` does not take the root chain; the caller must call
`advance_all` on the chain before it (`verify.rs:144-151`), or a stale `TrustedRoot` accepts a manifest under an
old root. These are deliberate capabilities for 2b; note them in the 2b admission code.

## 3. FAIL (narrow) — the key types are wiped, but `neo-sign` leaves plaintext copies of the seed

**What is right.** `Secret<N>` has no `Clone`, no `PartialEq`, a redacted `Debug`, and a `Drop` that calls
`zeroize` (`userland/pq-core/src/secret.rs:6-42`). `SigningPair` stores only `Secret<32>` values and a public
pair (`userland/signed-manifest-core/src/sign.rs:27-31`); the ML-DSA signing seed is borrowed, and `ed25519-dalek`
is built with its `zeroize` feature (`userland/signed-manifest-core/Cargo.toml:19`) while `ml-dsa` is built with
`zeroize` (`userland/pq-core/Cargo.toml:19`). The locked sources implement `Drop`/`ZeroizeOnDrop` for the Ed25519
`SigningKey` (`ed25519-dalek-2.2.0/src/signing.rs:658-666`) and for the ML-DSA `SigningKey` and
`ExpandedSigningKey` (`ml-dsa-0.1.2/src/signing.rs:225-234`, `:660-678`). The tool never logs a seed, never prints
one, and writes the seed only to `--out-seed` via `write_private`
(`tools/neo-sign/src/main.rs:169-181`, `:246`). Its errors print paths and error enums, not key bytes
(`main.rs:201-213`, `:64-71`). The seed file is created `0600` on Unix (`main.rs:174-178`); the test checks that
(`tools/neo-sign/tests/cli.rs:290-298`).

**What is wrong — three plaintext copies survive the command.**

- **`keygen` keeps the 64 entropy bytes on the stack.** `let mut seeds = [0u8; 64]` is filled from the entropy
  source, then copied into the two `Secret`s and written to the seed file; it is never zeroized before the
  function returns (`tools/neo-sign/src/main.rs:236-246`). Concrete input: `neo-sign keygen --out-seed k.seed
  --out-public k.pub --entropy e64`; after the command, a core dump or swap of the process can contain the seed
  from `keygen`'s frame.
- **`signing_pair` keeps both the `Vec` and the stack copy.** `read(path)` loads the whole seed file into a
  `Vec<u8>`; `try_into` copies it into `[u8; 64]`; only the two `Secret` copies are wiped on drop. The `Vec` is
  dropped without zeroing its buffer, and the 64-byte `seeds` array is never zeroized
  (`tools/neo-sign/src/main.rs:201-206`). Concrete input: `neo-sign root --seed k.seed --release-public r.pub
  --out root.bin --root-version 1 --policy-epoch 1 --release-key-version 1 --min-release-key-version 1` (or any
  `release`/`public`/`verify` command with `--seed`). The seed is recoverable from the freed heap/allocation and
  from `signing_pair`'s stack frame after the command.
- **`SigningPair::generate` keeps its 32-byte temporary.** `let mut bytes = [0u8; 32]` is filled, copied into a
  `Secret`, and never zeroized; the next loop iteration overwrites it with the next seed, and the last one remains
  (`userland/signed-manifest-core/src/sign.rs:57-63`). This is the host `sign` feature, used by the tool's tests
  (`tools/signed-manifest-tests/src/tests.rs:1209-1215`), and it is the same shape as `keygen`.

**Why this is a fail, and how narrow.** The property under test is "secret keys … zeroized after use." The
`Secret` and the two backends satisfy it; the tool's own input copies do not, so the process does not satisfy it
end-to-end. The risk needs a local memory disclosure (core dump, swap, same-user `ptrace`, hibernation) to matter,
and the tool is host-only: `signed-manifest-core` is in no image (`lib.rs:26`, `Cargo.toml:8-14`) and the signer
is a build-host tool. That is why this is narrow, not a blocker for the manifest contract; it is still a real
hygiene defect in the thing that handles the root and release seeds, and it is cheap to fix.

**Fix shape (small).** Read the seed file into a `[u8; 64]` with `read_exact` (drop the `Vec`), or wrap the `Vec`
in `zeroize::Zeroizing`; call `zeroize()` on the `seeds` array after `SigningPair::from_seeds`; in `keygen`,
`zeroize()` `seeds` after `write_private`; in `generate`, `zeroize()` `bytes` after each copy. `zeroize` is
already in the workspace through `pq-core`. Also note that `write_private`'s "readable by its owner only" is true
only on Unix: on Windows the `mode(0o600)` is compiled out and the file inherits the parent directory's ACL
(`main.rs:169-178`). If the signer is to run on Windows for a real ceremony, set a restrictive ACL or document
the tool as Unix-only.

**What I am not saying:** no seed is written outside the seed file (the signed object and public file contain
only public data), and nothing is logged. Those parts of item 3 pass. The fail is only the zeroization of the
three plaintext copies.

## 4. PASS — no panic, no unbounded allocation, no secret-dependent branch in the verifier

**No panics from manifest bytes.** The crate is `#![no_std]` + `alloc` and `#![forbid(unsafe_code)]`
(`userland/signed-manifest-core/src/lib.rs:28-29`). Every read goes through `Reader::take`, which checks
`self.bytes.len() < len` before `split_at` (`wire.rs:17-24`); `array::<N>` copies exactly N bytes from that
checked slice (`wire.rs:26-30`). The envelope caps `body_len` at 64 KiB before taking it (`envelope.rs:41`,
`:113-116`). The release decoder caps `count` at 256 before `Vec::with_capacity`, caps names at 64 in
`check()` and uses the same checked reader (`release.rs:35-36`, `:178-193`, `:225-232`); the root body is fixed
size (`root.rs:21`, `:45-58`); `PublicPair::decode` copies a fixed 2592 bytes (`keys.rs:61-66`). `ArtifactCheck`
uses `checked_add` (`verify.rs:262-272`). `ReleaseManifest::decode` and `RootMetadata::decode` call
`reader.finish`, so trailing bytes are refused (`release.rs:194`, `root.rs:55`). The `expect`s on key material
are after an exact-length check (`main.rs:207-209`, `:226-230`), not on manifest bytes (the thread-spawn
`expect` at `main.rs:59` is not on manifest data); `check_label` uses `unwrap_or(LABEL_LEN)`, which is total
(`release.rs:116-123`). The truncation tests assert no panic for every release prefix and a spread of root
prefixes (`tests.rs:957-971`).

**No unbounded allocation from manifest bytes.** The body is capped at 64 KiB (`envelope.rs:41`, `:113-116`); the
largest thing the verifier allocates is `signed_message`'s `Vec` (prefix + 8 + body, so ≤ 64 KiB + 34 bytes;
`envelope.rs:166-173`) and the release artifact `Vec` (count ≤ 256; the decoder may allocate a name of up to 255
bytes before `check` rejects it, but the total is bounded by the 64 KiB body; `release.rs:178-193`). The root pair
is two fixed 2592-byte boxes (`keys.rs:61-66`). There is no
length, count or offset used before it is bounded, and there is no allocation proportional to an arbitrary
attacker length.

**No timing branch on secret data.** The verifier holds no secret key: it verifies with the public root/release
pairs. Both signature checks are always computed, `ids_match` is a bitwise `&`, and the failure is one
`BadSignature` (`verify.rs:32-56`). Ed25519 verification uses `verify_strict`; ML-DSA verification uses the
public key. The `WrongRole`/`Malformed`/`UntrustedReleaseKey` returns before the signature are on public data
(role, body structure, key id/version). I found no branch or index on secret key material reachable from a
manifest or rotation object. The `decode_prefix` slice `&bytes[bytes.len() - reader.remaining()..]` is safe
because `remaining()` is always ≤ `bytes.len()` (`envelope.rs:95-100`).

## What I ran

- `git fetch origin`; `git show origin/main:Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`.
- Read the two heads, the THINK and Seat Q's RETURN; extracted the signer head tree for line-accurate reading;
  read the locked `ml-dsa` 0.1.2 and `ed25519-dalek` 2.2.0 sources for the `zeroize` claims.
- No `cargo test` and no close-gate run: this dispatch is a docs-only security read, and I am not claiming the
  PR's gate. The verifier logic is small enough to read exhaustively; the tests cited above are the branch's own.

## Recommendation

- **Items 1, 2 and 4: no blocker.** The contract rejects a manifest with either signature missing, malformed,
  downgraded or re-paired; the verifier is bounded and panic-free; the rollback rule is present.
- **Item 2 is not device-level anti-rollback until 2b.** Record the counter/installed-sequence/trusted-root
  storage and the `now = None` expiry choice as 2b/OT-121 items, and make 2b call `advance_all` before
  `verify_release` and `anchor` only on image bytes.
- **Item 3: fix before a real key ceremony.** The `Secret`/backend zeroization is sound; the three plaintext
  copies in `tools/neo-sign/src/main.rs:236-246`, `:201-206` and `userland/signed-manifest-core/src/sign.rs:57-63`
  should be zeroized, and the Windows permission claim corrected. If the PM prefers to land the contract without
  touching the host tool, record this as a 2b key-ceremony blocker rather than a 2a contract blocker.
