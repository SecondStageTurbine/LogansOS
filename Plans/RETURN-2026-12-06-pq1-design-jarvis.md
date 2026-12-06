<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 601 — OT-129 rung 1 design read (Jarvis)

**Verdict: FAIL as a build specification; the byte composition and independent-oracle approach pass.**
Resolve the feature-off Strict contract, suite ownership, independent-peer acceptance, and the inherited
X25519 validation/error behavior below. Rung 1.0's investigation can proceed; this is not image qualification.

Reviewed `docs/THINK-2026-12-06-ot129-1-hybrid-tls.md` at
`394088b2c827b71eff9e6f68e3f005dad9f6d9cf` on `origin/claude/ot129-pq-1-hybrid-tls`, using
`git show` as requested. All THINK line references below refer to that commit. The named dispatch was fetched
and read; its original sections are relays 576–578. Relay 601 at `origin/main:Plans/RELAY-QUEUE.md:440`
supplies this task and the explicit `codex/pq1-design-jarvis` / RETURN destination, matching the user's relay.
The RETURN branch is based on main `5eb155907609c431706e58caff6d24fc1bb849c2` after a final fetch.
The design branch advanced to `3eaaa67ce` during the read; this verdict covers the explicitly requested
`394088b2c` snapshot, not that later revision.

RAG: `http://127.0.0.1:8404/health` refused the connection. Continued with direct reads. No close-gate run
and no disk reclaim, as the dispatch requires for this docs-only return. Nothing in the proposed rung is
implemented by this return.

1. **Composition and independent oracle — PASS for byte layout and oracle design; FAIL for the planned
   delegation of X25519 validity checks.** THINK §3, `docs/THINK-2026-12-06-ot129-1-hybrid-tls.md:57`;
   §4.2, same file `:102`; rung 1.2, same file `:156`.

   I fetched and read the raw [ECDHE-MLKEM draft -05](https://www.ietf.org/archive/id/draft-ietf-tls-ecdhe-mlkem-05.txt),
   §§4.1–4.3. The raw file's SHA-256 is
   `56e71ec9ebb07d649ba7b9af17b9386156f273de93dcdeb6f27bd534c2aca3c2`.
   Its layout agrees with the THINK:

   | Value | Exact construction | Length |
   |---|---|---:|
   | Client key_exchange | ML-KEM-768 encapsulation key, then X25519 public key | 1184 + 32 = 1216 |
   | Server key_exchange | ML-KEM-768 ciphertext, then X25519 public key | 1088 + 32 = 1120 |
   | Input shared secret for the TLS key schedule | ML-KEM shared secret, then X25519 shared secret | 32 + 32 = 64 |

   There is no extra length prefix, intermediate hash, or XOR inside that 64-byte secret. TLS consumes it
   through its existing key schedule. The group's TLS identifier is `0x11ec`; pq-core's `0x0302` inventory
   identifier must not go on the TLS wire. The draft has since become [RFC 10024](https://www.rfc-editor.org/rfc/rfc10024.html),
   whose §§4.1–4.3 retain these layouts; pin an actual revision rather than an unversioned draft URL.

   Independently read the pinned **rustls 0.23.47** crate source:
   `src/crypto/aws_lc_rs/pq/mod.rs:14` sets `post_quantum_first: true` (`:22`) and the component lengths
   (`:59`); `src/crypto/aws_lc_rs/pq/hybrid.rs:36` composes the server output, `:106` the client's result,
   and `:199` concatenates in that order. `:92` confines the hybrid to TLS 1.3. This matches the THINK,
   including client/server asymmetry. These are crate-relative source references, not repository paths.

   The hand-laid oracle is independent **as planned**: use NIST ACVP's expected `ek`, `c`, and `k`, and
   RFC 7748's expected public keys and shared secret, to lay out all three expected buffers without invoking
   the new group's splitter/concatenator or asking our client and server to generate the expected result.
   For an executable full exchange, choose compatible ACVP seed/encapsulation inputs and drive them
   deterministically; unrelated vectors can still test serialization separately. Retain expected bytes from
   the external vectors. A mutation swapping either component must fail. This qualifies the proposed oracle
   structure, not nonexistent oracle code.

   **Concrete failure in the reused component:** THINK §3 `:54` and §4.2 `:104` delegate X25519 to the
   provider, but **rustls-rustcrypto 0.0.2-alpha**, `src/kx.rs:29`, checks only the peer's 32-byte length,
   performs DH, and returns its bytes without rejecting an all-zero result. Rustls's `SharedSecret`
   constructor (`src/crypto/mod.rs:645`) does not add that check. A server share `valid_ciphertext[1088] ||
   00[32]`, or a client share `valid_ek[1184] || 00[32]`, therefore yields a zero classical component under
   the proposed delegation. This violates the draft's §4.3 rejection rule even though the total share length
   is correct. It removes the classical contribution; it does not alone demonstrate a certificate-authentication
   bypass. Add constant-time all-zero rejection before concatenation on both sides, also covering the separate
   classical-completion hook, with these exact negative inputs. Merely checking the combined 64 bytes for zero
   would miss the case because its ML-KEM half need not be zero.

2. **No error-driven or Strict downgrade — FAIL for the feature-off/rung 1.1 contract; PASS for the intended
   enabled handshake policy.** THINK §4.1, `docs/THINK-2026-12-06-ot129-1-hybrid-tls.md:81`; §4.2 `:112`;
   §6 `:155`, `:175`; §8 `:210`.

   With hybrid enabled, a Strict provider containing only the hybrid group and TLS 1.3 cannot negotiate
   X25519 or TLS 1.2. The Browsing path legitimately allows a classical group in the original handshake;
   that is not retry-after-failure. Rustls 0.23.47 `src/client/hs.rs:301` adds the classical component's share
   only when that group is also configured separately (`:305`). The proposed Strict group list prevents it.
   Preserve the no-reconnect rule for malformed shares, bad Finished, certificate errors, timeouts, and entropy
   errors; an HRR requesting an unoffered classical group must be rejected rather than changing profiles.

   **Concrete unresolved input:** build without `tls-hybrid`, ask for `Strict`, connect to a correctly certified
   TLS 1.3/X25519-only server. Rung 1.1 promises both profiles' classical behavior while §4.1 promises Strict
   never connects classically. The build kill-switch restores the classical configuration but specifies no
   Strict construction error. Those promises cannot both apply to this input. Specify that feature-off Strict
   returns an explicit unsupported-policy error before network/application I/O (or make that configuration
   unavailable at compile time). Restrict the old-ClientHello equivalence promise to Browsing. Test this
   feature/profile matrix, plus TLS-1.2-only and classical-HRR peers, and count connection attempts after an
   induced failure: one, with no weaker second ClientHello. Keep early data disabled for Strict and cover
   resumption with a fresh hybrid exchange; the generic word "resumption" is not evidence of those checks.

3. **Policy seam owns groups, suites, versions, verifier and clock, with source guard — FAIL on suite
   ownership; PASS on the proposed location of the other four choices.** THINK §4.1,
   `docs/THINK-2026-12-06-ot129-1-hybrid-tls.md:68`, `:88`, `:91`; §7 `:193`.

   Central group lists, versions, `Arc<dyn ServerCertVerifier>`, and `Arc<dyn TimeProvider>` are the right seam.
   Moving both fixed clocks and today's verifier behavior there preserves the next rung's replacement point.
   Kernel offload and broker record layers legitimately have different capabilities.

   **Concrete ownership counterexample:** the caller supplies
   `rustls_rustcrypto::provider().cipher_suites` as the suite-list parameter described at `:91`, including
   AES-GCM for kernel offload. It names no individual suite, group, or version, so the stated name-based
   source guard at `:90` need not reject it. The caller still chooses the suite policy, and the kernel path
   currently supports only ChaCha20-Poly1305. Current code confirms the constraint:
   `userland/libneo/src/tls.rs:211` selects that one suite; broker `userland/fetch-broker/src/tls.rs:113`
   takes the provider defaults.

   Replace caller-supplied algorithm lists with a finite record-layer capability such as `KernelOffload`
   versus `UserSpace`; the seam maps that to suites and supported versions, intersected with the profile's
   floor. Reject an empty intersection. The source guard should also reject direct provider construction,
   group/suite assignment, version selection, verifier replacement, and clock construction in both consumers,
   with seeded negative controls for each. Keep intentional server-fixture configuration within the seam or
   explicitly scoped by the guard; `libneo/src/tls.rs:234` also currently names a version and uses the clock.
   This is a bounded ownership rule, not a request for a general Rust alias-analysis checker.

4. **Rung 1.1 byte-identical ClientHellos are testable — PASS, with an explicit harness requirement.**
   THINK §6, `docs/THINK-2026-12-06-ot129-1-hybrid-tls.md:155`, `:175`.

   Compare each consumer against its own pre-refactor Browsing baseline, with the feature off. Pin rustls,
   provider and features, SNI, ALPN, roots, clock, transport mode and empty session cache. Reset a deterministic
   entropy stream before each capture. Compare the complete emitted ClientHello bytes and length, including
   key shares, session ID, random, suites, versions and extension order; do not mask the changing fields.
   Preserve the baseline bytes before doing the refactor so the new implementation cannot generate both sides
   of the equality assertion. Check dependency/feature identity separately; equal hellos cannot prove it.

   **Critical harness detail:** replacing only `CryptoProvider.secure_random` is insufficient. Rustls uses
   that source for the session ID, extension-order seed and ClientHello random (`src/client/hs.rs:119`,
   `:127`, `:132`); rustls-rustcrypto's X25519 `start` independently calls `rand_core::OsRng`
   (`src/kx.rs:17`). Control that path too through a host-only entropy hook, or a test-only group wrapper
   that preserves the real X25519 implementation while injecting its private-key bytes. Repeated baseline
   captures must first agree with each other. No deterministic entropy hook may enter product builds.
   This is a feasible test; it has not been run by this design read. Point 2 resolves the incompatible
   feature-off Strict promise.

5. **Independent-peer plan — FAIL as an acceptance gate; OpenSSL is a sound implementation choice.**
   THINK §6, `docs/THINK-2026-12-06-ot129-1-hybrid-tls.md:157`, `:160`, `:171`; §9 `:223`.

   [OpenSSL 3.5's group documentation](https://docs.openssl.org/3.5/man3/SSL_CTX_set1_curves/)
   confirms X25519MLKEM768 support. A local OpenSSL server shares neither our RustCrypto primitives nor our
   composition code. Use a pinned version/build and fixture certificate valid at our fixed clock, force
   `-tls1_3 -groups X25519MLKEM768`, verify the negotiated group, complete Finished, and exchange application
   data. This is feasible with [s_server's documented options](https://docs.openssl.org/3.5/man1/openssl-s_server/).
   Exercise our server against an independent client too, since §4.2 explicitly builds that role.

   **Concrete failing gate environment:** this host has OpenSSL **3.0.13**, matching the THINK's limitation.
   With no 3.5+ binary installed, the proposed test visibly skips, leaving only a captured public transcript.
   That is not independent handshake acceptance. A capture made for ClientHello A cannot complete a fresh
   ClientHello B: the ML-KEM ciphertext targets A's key, traffic keys differ, and transcript authentication
   binds A's bytes. [TLS 1.3 §§4.4.3–4.4.4](https://www.rfc-editor.org/rfc/rfc8446.html#section-4.4.3)
   requires transcript signature and Finished verification. The THINK correctly calls the capture a parsing
   check; it cannot replace the independent-peer rung when OpenSSL skips.

   Require a recorded successful independent exchange before clearing 1.3/entering 1.4. A missing peer can
   be a visible local-development skip, but must leave that acceptance outstanding. A pinned, locally running
   OpenSSL fixture is hermetic without a live public service. If replay is also wanted as a full-handshake
   fixture, capture it with our deterministic test client and retain its test-only seed/random stream,
   exact ClientHello, chain/clock and expected result; also prove a changed client share fails. A public
   passive capture without the client's secret state remains useful only for its stated parsing scope.

Additional integration finding: **FAIL the blanket entropy-error claim if the pinned X25519 start is reused
unchanged.** THINK §4.2 `docs/THINK-2026-12-06-ot129-1-hybrid-tls.md:115` makes only pq-core's entropy
adapter fallible. rustls-rustcrypto `src/kx.rs:17` calls `EphemeralSecret::random_from_rng(OsRng)`;
x25519-dalek 2.0.1 `src/x25519.rs:94` calls `fill_bytes`, and rand_core 0.6.4 `src/os.rs:61` panics on
failure. Concrete input: let the earlier ClientHello/ML-KEM randomness succeed, then fail the 32-byte
X25519 private-key draw. This panics rather than returning the planned handshake error. Specify fallible
entropy for both primitives and server encapsulation, with failure injected at each draw; no reuse, fixed
key, weaker retry, or process-wide panic. This is an availability/error-contract defect, not evidence of a
current weaker retry path.

Source integrity: inspected cached crate files were compared byte-for-byte to their `.crate` archives;
archive SHA-256 values match the reviewed branch's Cargo.lock: rustls 0.23.47
`4ac0e747c10d93d873fd4c50b26ef47ad92d1bfb48f6922003bb514070f6e88c`, rustls-rustcrypto 0.0.2-alpha
`f12052947763ab8515f753315357599e9b0b4dab3b8ba15f30f725fe6d025557`.

Weakening check: reviewed commit adds only this THINK. No test, budget, timeout or guard was changed.
The image dependencies in §5/§6 (whole-handshake target stack measurement, qualified entropy, timing evidence,
and an explicit decision on unwiped backend temporaries) remain prerequisites. This review does not approve
relaxing them or claim that host vector checks qualify an image.
