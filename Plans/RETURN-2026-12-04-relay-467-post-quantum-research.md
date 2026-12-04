<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 467, OT-129 post-quantum research

## Relay 468 follow-up — sections 7a and 7b

[R] Completed the two additions in the updated dispatch, read with
`git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-04-relay-467-post-quantum-research.md`.
The original findings commit `a9bd7526b` did not contain either section. Kept
`codex/post-quantum-research-jarvis`, merged `origin/main` at `23c9a0c28` without rewriting the
previous pushed research, and added both sections to the existing
[findings file](../docs/RESEARCH-2026-12-04-post-quantum-FINDINGS.md). Worker folder:
`/home/logans/workers/jarvis`. This existing dispatch RETURN is updated rather than inventing another path.

[R] §7a addresses all six ideas: the userland policy authority and its callers; algorithm retirement,
stored-format version/algorithm-ID inventory and migration oracles; build/runtime crypto inventory and
Settings/CI behavior; compatible versus strict network grants; the attainable verified-boot chain and
its trust-start limitation; key lifetime/erasure; and userland key custody versus TPM/kernel custody.
Every idea has dependency depth, estimated cycles, gate cost, uncertainty and ledger impact/falsifiers.
The ledger already has 18 rows; P/K are proposals needing consolidation/review, not silently added rows.

[R] §7b verifies Windows, Apple and Linux claims against vendor/project sources, separates primitives,
protocol availability, defaults, pilots and future targets, and provides the requested lessons table.
Notable corrections: Linux v7.0 includes ML-DSA verification/module-signing options; RHEL already documents
PQ-signed RPMs; TCG now specifies PQ-capable TPMs, but no such firmware capability is verified on our
installed hardware. Windows pure-ML-KEM TLS GA timing, exact ADCS servicing KB, individual sign-in/
Kerberos/Wi-Fi shipment dates and owned-machine TPM capabilities remain explicitly unverified.

[R] Sources include raw Linux v7.0/OpenSSL3.5 tagged files (four acquisition hashes in the findings),
vendor release/rollout documentation, and repository format source bytes. No upstream implementation code
was copied into the tree; the prior-art candidate/licence table from relay 467 below remains applicable.
RAG health again returned connection refused; used direct reads and rg. No model identifiers or personal
details were added to the findings.

[R] Validation: SPDX and unique 7a/7b headings; six design subsections; 31 explicit repository file:line
references checked for existence and range; four raw source hashes checked against the downloads;
`git diff --check`; `scripts/check-monolithic-identity.sh` PASS;
`scripts/check-vendored-file-size.sh` PASS. Documentation-only scope: no code, dependency, test, budget,
timeout or guard changes. No target build, live interoperability, TPM probe, benchmark or CI/QEMU pass is
claimed. The pushed commit containing this RETURN is supplied in the relay reply.

## Original relay 467 return (preserved)

[R] Delivered [findings](../docs/RESEARCH-2026-12-04-post-quantum-FINDINGS.md) with all eight requested
sections on `codex/post-quantum-research-jarvis`, researched against
`a906cb733c9bba2bddc3967cef78afeec48a1ea7`. This is research only: no code, dependency, test, budget,
timeout, or guard changes. Policy choices are recommendations, not ratifications.

[R] RAG health request to `127.0.0.1:8404` failed with connection refused; used direct source reads and rg.
Raw NIST PDFs, potential-correction spreadsheets, twelve ACVP projection files and the inspected audit report
were fetched directly. Findings record acquisition hashes, candidate commit pins and qualified audit scope.

[R] Validation: checked SPDX, eight numbered sections, repository file/line existence, FIPS/ACVP artifact hashes,
selected vector lengths/decoded-byte checksums, and whitespace/diff scope. `scripts/check-monolithic-identity.sh` passed;
`scripts/check-vendored-file-size.sh` passed (no oversized vendor files); staged diff whitespace check passed. No algorithm implementation was tested, no cross-target build or performance measurement was performed,
and no CI/QEMU pass is claimed for this research-only dispatch.

[U] Main conclusions: qualify OT-122 entropy before production PQ claims; add hybrid TLS to both clients;
qualify a minimal maintained Rust KEM route against AWS-LC as an alternative; require both classical and PQ
signatures through the update trust chain; version short cryptographic formats; watch unfinished Wi-Fi and
firmware support. TLS group and composite signatures now have published RFCs; public-web/firmware deployment
is a separate constraint. See findings for the exact sources, costs, gates, falsifiers and decisions.

[R] Prior-art table copied from findings §4; [R]/[U] meanings and limitations are the same as in that document:

| [R] Candidate / inspected version | Licence | Last commit UTC / SHA | no_std / target-build answer | Constant-time claims / independent audit |
|---|---|---|---|---|
| [rustls 0.23.47 used; main 0.24-dev](https://github.com/rustls/rustls/tree/110253bf3ece7646a9cf9624b9df37bdde62a465) | Apache-2.0 OR ISC OR MIT | 2026-12-04T14:40:18Z; `110253bf3ece7646a9cf9624b9df37bdde62a465` | Yes with alloc and custom provider. Existing 0.23 integration is in our sources; latest main target build [U]. | Protocol code delegates timing-sensitive primitives. Cure53 report 2020-06-15 covers rustls 0.16.0 or newer and ring/webpki; not a 0.23.47/PQ/provider audit. |
| [0.0.2-alpha used; main 0.1.0-pre.0](https://github.com/RustCrypto/rustls-rustcrypto/tree/69e771683955d7b32c96b11908e9a9b00f0d51fe) | MIT OR Apache-2.0 | 2026-11-09T19:47:10Z; `69e771683955d7b32c96b11908e9a9b00f0d51fe` | Yes, alloc required; current integration exists. No hybrid in used or inspected main KX list. | README warns against production use. Independent provider audit [U] not located; no claim inherited from rustls audit. |
| [ring 0.17.14 used transitively](https://github.com/briansmith/ring/tree/b287c58f1dc2764e98c7c48583c2726ded52e6c7) | ISC / Apache-2.0 / retained per-file notices | 2026-11-07T20:56:22Z; `b287c58f1dc2764e98c7c48583c2726ded52e6c7` | no_std+alloc modes, C/assembly and supported platform glue. No ML-KEM group. Browser stub is unusable as crypto. | Constant-time design/implementation claims require architecture review. Cure53 2020 secondary scope includes ring; exact ring revision not named in inspected report, current version coverage [U]. |
| [aws-lc-rs main 1.19.0](https://github.com/aws/aws-lc-rs/tree/b4606001f381ac3a344f0ba189e443b9dcd0a733) | ISC AND (Apache-2.0 OR ISC) | 2026-12-03T02:01:19Z; `b4606001f381ac3a344f0ba189e443b9dcd0a733` | No: inspected src/lib.rs explicitly requires std. C backend, alloc and OS/CRT randomness; neither custom user target is demonstrated. | AWS-LC crypto, stable APIs do not make target integration audited. Independent report with version/scope [U] not established; FIPS module status is not an audit of our build. |
| [AWS-LC C backend](https://github.com/aws/aws-lc/tree/4eecb79328b6dcd58f7b824c44bf332c8acbe5c1) | Apache-2.0 / ISC / retained component notices | 2026-12-04T04:48:01Z; `4eecb79328b6dcd58f7b824c44bf332c8acbe5c1` | C library, no Rust no_std guarantee. Cross C/assembly, CRT/allocator, entropy hook and platform support required; target [U]. | Source includes constant-time/verified components, not whole-library/whole-OS proof. Exact-version independent PQ audit [U] not established. |
| [ml-kem 0.3.4; browser pin 0.3.3](https://github.com/RustCrypto/KEMs/tree/b26db85a9b44e532a0167333ce34743b6886e22c) | Apache-2.0 OR MIT | 2026-11-17T17:13:22Z; `b26db85a9b44e532a0167333ce34743b6886e22c` | Yes, default alloc in manifest; fixed-size mode possible. Caller RNG; Rust 1.87. Likely portable [U], actual target build unverified. | ctutils/checkct, recent timing/reduction/zeroize hardening. README explicitly says never independently audited. No auditor/date/version to report. |
| [ml-dsa 0.1.2; browser pin 0.1.1](https://github.com/RustCrypto/signatures/tree/69d25bc5ba2f1512104e0341e1155801af28d053) | Apache-2.0 OR MIT | 2026-12-03T20:29:11Z; `69d25bc5ba2f1512104e0341e1155801af28d053` | Yes; disable default getrandom/PKCS8 when unnecessary, inject RNG. Alloc reduces large stack temporaries. Target [U]. | ctutils/checkct and signing rejection handling. README explicitly says never independently audited. 0.1.2 fixes constant-time issues, so do not reuse 0.1.1 unchanged. |
| [slh-dsa 0.2.0](https://github.com/RustCrypto/signatures/tree/69d25bc5ba2f1512104e0341e1155801af28d053) | Apache-2.0 OR MIT | 2026-12-03T20:29:11Z; `69d25bc5ba2f1512104e0341e1155801af28d053` | no_std design; default alloc/PKCS8; caller RNG. Target [U]. | README audit warning; no independent audit claimed. Hash-based arithmetic is not itself evidence of timing resistance. |
| [libcrux-ml-kem 0.0.12 main](https://github.com/celabshq/libcrux/tree/1d6a3ddd667d23fba8980c86a3eef177aa01e929) | Apache-2.0 (workspace manifest) | 2026-12-03T09:46:43Z; `1d6a3ddd667d23fba8980c86a3eef177aa01e929` | Yes, default enables std; disable std/select mlkem768, caller-randomness APIs avoid OS RNG. Pure Rust portable/SIMD; target [U]. | Source secret-independence claim; top README explicitly excludes compiled-binary side-channel verification. Proof table has incomplete cells; no independent exact-version audit located [U]. |
| [libcrux-ml-dsa 0.0.12 main](https://github.com/celabshq/libcrux/tree/1d6a3ddd667d23fba8980c86a3eef177aa01e929) | Apache-2.0 (workspace manifest) | 2026-12-03T09:46:43Z; `1d6a3ddd667d23fba8980c86a3eef177aa01e929` | std default can be disabled; select mldsa65, caller randomness; portable/SIMD and large fixed data. Target [U]. | Verified badge is a maintainer claim, not independent audit. No detailed ML-DSA proof-status file at attempted path; binary timing and independent exact-version audit [U]. |
| [pqcrypto-mlkem 0.1.1 main](https://github.com/rustpq/pqcrypto/tree/c848e392c78c4352a87e2504bd1a6f29419ba3bb) | MIT OR Apache-2.0 wrapper; PQClean per-algorithm notices | 2026-09-16T07:14:28Z; `c848e392c78c4352a87e2504bd1a6f29419ba3bb` | Rust no_std wrapper with C PQClean, alloc; default std/AVX2/NEON; getrandom bridge may panic over FFI. Target [U]. | PQClean constant-time checks are useful, not a commissioned audit. No exact-wrapper audit located [U]. README says UNMAINTAINED, no security fixes; reject for new product use. |
| [pqcrypto-mldsa 0.1.2 main](https://github.com/rustpq/pqcrypto/tree/c848e392c78c4352a87e2504bd1a6f29419ba3bb) | MIT OR Apache-2.0 wrapper; PQClean per-algorithm notices | 2026-09-16T07:14:28Z; `c848e392c78c4352a87e2504bd1a6f29419ba3bb` | Same C build/RNG/alloc issues as mlkem; target [U]. | Same unmaintained warning and unverified independent-audit status; do not select. |
| [fips203 0.5.0](https://github.com/integritychain/fips203/tree/3a35e31ac19f12898875f2669d8bc1873206be40) | MIT OR Apache-2.0 | 2026-11-20T18:34:57Z; `3a35e31ac19f12898875f2669d8bc1873206be40` | no_std, no alloc; disable default-rng, inject rand_core 0.6 RNG. Rust 1.85. Target [U]. | README claims no secret branches except public-seed expansion, source review + dudect; compiler/CPU excluded. No commissioned independent audit located [U]. |
| [fips204 0.5.0](https://github.com/integritychain/fips204/tree/a465e122b2a1f2f71b4f7bf824419f11bdfa66ce) | MIT OR Apache-2.0 | 2026-11-20T18:34:37Z; `a465e122b2a1f2f71b4f7bf824419f11bdfa66ce` | no_std, no alloc; disable default-rng/select parameter set, caller RNG. Rust 1.85. Target [U]. | Claims constant time within an attempt, variable rejection attempts. No commissioned independent audit located [U]. |


[R] Only the findings and this RETURN are staged for delivery. The pre-existing unrelated untracked cache
is excluded. The RETURN commit SHA is supplied in the relay reply; this file does not attempt to embed its own SHA.
