<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 750 — OT-129 rung 2a kernel root version re-check (Jarvis)

Dispatch: `Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md`, relay 577,
with relay 750's queue-line scope and branch/RETURN names. Read the signer branch's final
addendum in `Plans/RETURN-2026-12-05-seat-q-pq-2a-manifest.md:142` first.

**Verdict: PASS on all seven requested items.** No failure input found.
Reviewed manifest range `46633e86d..832d71da6` (exactly one commit, head
`832d71da6c6a4c6fddfce78ffbb5870f92e9a86d`) and signer commit
`c5edbbf3b9a8adb1794da2951a2172451afc7678` on its re-stacked predecessor.
Source references below are at that signer head. Review/test worktree:
`/tmp/jarvis-750-c5edbbf3b`. RETURN branch: `codex/ot129-2a-root-version-jarvis`,
based on `origin/main` at `968cfc5b1274967c572bb3e7e529693babe3846a`.
RAG health returned connection refused (curl exit 7); used direct source reads.

One row per changed item in the seat's addendum:

| Changed item | Result | Evidence and finding |
|---|---|---|
| Body layout (item 1) | PASS | `userland/signed-manifest-core/src/release.rs:11` gives epoch at 36, the new LE u32 at 40, then sequence at 44. Encoder `release.rs:145` and decoder `release.rs:173` agree. All subsequent fixed fields move by four; audited offsets below. |
| `RELEASE_FIXED_LEN` (item 1) | PASS | `release.rs:45` is 124; `tools/signed-manifest-tests/src/tests.rs:187` asserts 124 and the exact fixture length. Previously 120. |
| Self-rule (item 2) | PASS | `release.rs:230` rejects zero as `Malformed`, on both encoding and decoding (`release.rs:140`, `:221`). `tests.rs:542` asserts the encoder's exact error. `tests.rs:893` changes only body byte 40 to zero, re-signs correctly, and requires exactly `Malformed`, with an unchanged-body acceptance control at `:890`. This cannot pass merely because the signature is invalid. |
| Verifier rule (item 2) | PASS | `userland/signed-manifest-core/src/verify.rs:210` rejects a value above the trusted root as `KernelRoot`, after both signatures at `:200`. `tests.rs:539` requires that error for 2 and u32::MAX under root 1; `:557` requires it for 3 under rotated root 2. Controls accept 1 under root 1 and 1/2 under root 2. Correctly re-signed body probes at `:898` and `:903` require `KernelRoot` for 2 and 0x01000001 under root 1, isolating both the rule and the high byte. |
| Hand-laid oracle (item 3) | PASS | `tools/signed-manifest-tests/src/oracle.rs:122` constructs bytes literally; imports at `:13` use fips204/sha2, with no contract encoder/decoder or pq-core. Checked every slice against the table independently, including integer values and artifact hashes (details below). Encoder and decoder comparisons at `tests.rs:189` and `:191` both pass. The author's one-person/one-sitting provenance limit at the addendum's `:164` remains; separate implementation does not establish separate authorship. |
| Literal offset probes (item 4) | PASS | `tests.rs:891` through `:950`: sequence 40→44; product 64→68, padding 71→75; digest tag 114→118 and 117→121; count 118→122; kind 120→124; name 122→126. Every original value, expected error, and control is retained. New probes at 40 and 43 add coverage. CLI tamper byte also moves 60→64 at `tools/neo-sign/tests/cli.rs:297`, retaining its position in the body sequence. No assertion was loosened, removed or ignored. |
| Fixtures (item 5) | PASS | Comparing `46633e86d` with the head gives exactly one replaced line in `tools/signed-manifest-tests/fixtures/ed25519.txt:7`, `signature.release.by_release_1`. Root signatures at lines 6, 8 and 9, all public keys and the header are byte-identical. Independently re-signed all four oracle messages with OpenSSL 3.0.13; every signature equals the committed fixture. |
| Signer (item 6) | PASS | `tools/neo-sign/src/main.rs:425` obtains the field through `options.number`, which calls `required` (`main.rs:131`, `:136`); no default. Common encoding at `:438` rejects zero before signing/writing. The release command does not take trusted root metadata, so above-root rejection is correctly in `verify`, not an invented local signing rule. |
| CLI reproduction (item 5) | PASS | `tools/neo-sign/tests/cli.rs:122` supplies the new argument. `it_reproduces_the_hand_laid_fixture` still compares complete bytes for root v1 (`:178`), release (`:184`) and the two-envelope rotation (`:211`), then verifies artifacts. Passed at the exact reviewed head. |
| Negative tests (items 2 and 6) | PASS | Contract negatives and controls above pass. `cli.rs:236` removes precisely the argument/value pair, requires exit 1 with its option name, and asserts no release file; then signs value 2 and requires `verify` to exit 1 with `KernelRoot` under root 1, with a value-1 success control. `cli.rs:441` tests zero with the manifest-rule diagnostic and `:442` tests nonnumeric `one`. `fails` at `:36` checks exit code and diagnostic. `tests.rs:561` changes the field without re-signing and requires `BadSignature`; both algorithms cover that same message (`verify.rs:34`, `:39`, `:46`). |
| Plan (items 1 and 7) | PASS | `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md:114` adds the field; `:126` states the sole new 124-byte layout and its pre-shipping status; `:147` adds the root-version policy. Leaving `NEOSIG1`, envelope version 1 and the signing prefix unchanged (`envelope.rs:31`, `:45`) is safe under the stated condition that no old-layout system shipped and there is only one supported layout. This is an incompatible pre-release format edit, not backward compatibility: old encoders/readers must be replaced together; shipping both under this version would be unsafe. No dual-layout fallback was added. |

Independent byte accounting (item 3): added lengths directly from the layout table and
inspected the literal slices, without using the encoder to decide the expected bytes.
A separate Python audit parsed those literal slices and checked the offsets, LE values,
labels, tags, and SHA-512 artifact digests. The pair ID is the existing independent
OpenSSL/fips204-derived 32-byte identifier (`oracle.rs:123`), unchanged by this edit.

| Body offset | Size | Literal meaning checked |
|---|---|---|
| 0 | 32 | Release pair identifier |
| 32, 36, 40 | 4 each | Key version 1, epoch 1, kernel root version 1 (`01 00 00 00` each) |
| 44, 52 | 8 each | Sequence 7, minimum installed sequence 3 |
| 60, 76 | 16 each | `logansos` plus eight zeros; `x86_64-uefi` plus five zeros |
| 92, 94, 96, 98 | 2, 2, 2, 4 | Version 0.1.2, build 345 (`59 01 00 00`) |
| 102, 110 | 8 each | Created 1,800,000,000 (`00 d2 49 6b 00 00 00 00`); expires 1,900,000,000 (`00 b3 3f 71 00 00 00 00`) |
| 118, 122 | 4, 2 | SHA-512 tag `01 00 01 04`; count `02 00` |
| 124, 126, 134, 142 | 2, 8, 8, 64 | Kind/name-length `01 08`; `boot.iso`; length 16; SHA-512 of `boot image bytes` |
| 206, 208, 214, 222 | 2, 6, 8, 64 | Kind/name-length `02 06`; `kernel`; length 6; SHA-512 of `kernel` |
| 286 | — | End of body; 124 + 82 + 80 = 286 |

The exported oracle signing message also has exactly a 286-byte body after its 34-byte
prefix/header contribution, with value 1 at body offset 40. OpenSSL signatures were
reproduced from these exported messages without rewriting the committed fixture.

**Item 7 — PASS: nothing unrelated changed; relay 577/586 passes still hold.**
Ran exactly:

```text
git range-diff 46633e86d..f68911c1a 832d71da6..c5edbbf3b
1: ffec735d4 = 1: 5091d566d  host signer
2: e5f585e76 = 2: 7cb60b6b5  seed wiping
3: f68911c1a = 3: 77f52441b  rotation-v1 refusal / carried 2b requirements
-: --------- > 4: c5edbbf3b  required kernel root version
```

All three earlier patches are unchanged in content. Manifest delta touches only the seven
expected files (THINK, fixture, oracle, contract tests, error enum, release, verify); signer
delta touches only its main, CLI tests and the addendum. The aggregate old-tip/new-tip
diff has exactly those ten files. Envelope/signature code, dependencies, lockfile, root
layout and inventory/feature guards are unchanged.

Relay 577's hybrid/fail-closed and bounded-resource findings remain valid:
`verify.rs:52` still requires both signatures and `envelope.rs:41` still bounds bodies.
Its numerical release bound increases by exactly four bytes: at most
`124 + 256 * (1 + 1 + 64 + 8 + 64) = 35,452` body bytes, or 40,231 envelope bytes.
No new allocation, recursion or input-dependent stack growth is introduced.
The host-only dependency guard at `tools/signed-manifest-tests/src/inventory.rs:169`
still passes. Relay 586's rotation-v1 refusal remains before seed I/O (`main.rs:303`),
and its regression passes (`cli.rs:573`). The serial-backend requirement remains mandatory
in THINK `:219`, with target size/stack measurements at `:229`. These remain deferred 2b
admission requirements, not claims that 2a implements or measures an image build. Device
chain membership and the anchor's minimum/base checks remain 2b work (`verify.rs:207`).

Validation at the exact signer head, repository-pinned nightly:

- `cargo test --locked -p signed-manifest-tests -p neo-sign -p pq-logic-tests -p pq-core`:
  **PASS**, 22 + 9 + 45 + 3 = 79 tests; zero failed/ignored.
- Independent literal-byte audit, exact fixture-line comparison, and four OpenSSL 3.0.13
  signature reproductions: **PASS**.
- Both reviewed deltas and the RETURN: `git diff --check` **PASS**.

Documentation-only RETURN. No close-gate run or disk reclaim, per dispatch.
