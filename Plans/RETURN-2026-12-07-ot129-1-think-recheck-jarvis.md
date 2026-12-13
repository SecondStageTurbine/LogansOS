<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 716 — OT-129 rung 1 THINK re-check (Jarvis)

**Verdict: CLOSED for rung 1.2 as specified by §13.** The five relay-601 build-specification findings and the
fallible-X25519 entropy finding are answered. The group, offer order, fallback boundary, and refusal cases are
specified. Sections 4–6 retain several older formulations that should be marked superseded so implementers do not
read them as competing rules; listed below.

Reviewed `docs/THINK-2026-12-06-ot129-1-hybrid-tls.md` at `4643318c8528a1428d6e6601be76258e24b6886c` on
`origin/claude/ot129-pq-1-hybrid-tls`. This is the requested head; the plan commit is its parent. The relay-716
assignment is in `origin/main:Plans/RELAY-QUEUE.md`. The dispatch itself was fetched and read as instructed.

## 1. Relay-601 points

1. **X25519 validity and independent byte oracle — CLOSED (§13.1; layout/oracle in §§13 and 6).** The group rejects
   an all-zero X25519 secret in constant time on client completion, server completion, and the classical-share
   completion hook, before concatenation and specifically on the X25519 half. Exact zero-share negatives and a
   swapped-halves oracle mutation are named. The raw draft revision, SHA-256, 0x11ec wire group id, component
   ordering and lengths, 64-byte secret construction, and exclusion of pq-core's 0x0302 local id are pinned in
   §13. The existing §6 1.2 oracle uses external ACVP and RFC 7748 expected bytes, so expected serialization is not
   produced by the new group.

2. **Strict downgrade and feature-off policy — CLOSED (§13.3).** The complete feature/profile matrix says feature-off
   Strict returns `PolicyError::StrictUnavailable` before a connection object exists; with the feature on, Strict
   offers only X25519MLKEM768 and TLS 1.3. Browsing may negotiate classical only when the feature is on by offering
   X25519 separately alongside hybrid in the original ClientHello. There is no retry with weaker policy: after
   each named failure there is one attempt and no second ClientHello. Strict refuses a TLS-1.2-only peer and a
   classical HRR; early data is off and resumption performs a fresh hybrid exchange. These rules distinguish an
   allowed original Browsing offer from a forbidden fallback.

3. **Policy ownership and suite selection — CLOSED (§13.4).** Callers pass only `RecordLayer::Kernel` or
   `RecordLayer::UserSpace`; the seam owns the suite/version mapping and callers cannot pass an algorithm list.
   An empty intersection is an error. Seeded negative controls must show the source guard catches each forbidden
   local choice: provider construction, group/suite assignment, version list, verifier, and clock. The test server
   uses the seam.

4. **Byte-identical kill-switch capture — CLOSED (§13.5).** Both rustls provider randomness and X25519 key
   generation are controlled in the test-only harness. The frozen old implementation supplies committed baseline
   bytes; two old captures must agree, and both old and new captures must equal those bytes, without masking any
   field. The test-only hook is internal and no deterministic source enters product builds. Dependency/feature
   identity remains a separate tripwire.

5. **Independent peer acceptance — CLOSED (§13.6).** OpenSSL 3.5 is pinned by exact version and source hash and
   used to produce both client and server exchanges. Both complete recorded replays are required before 1.3 clears
   or 1.4 starts; replay tests never skip. A missing local OpenSSL binary skips only the live fixture creation
   notice, not acceptance. The prior passive-capture proposal is explicitly rejected as insufficient for a fresh
   authenticated exchange.

   **Entropy failure extension — CLOSED (§13.2).** The client ML-KEM seed, client X25519 private key, server
   X25519 private key, and server encapsulation randomness each have an isolated failure test requiring an error,
   with no panic, retry, key reuse, fixed key, or weaker group. With `tls-hybrid` enabled, standalone Browsing
   X25519 is also fallible and checks zero. The feature-off provider path retains its existing panic behavior,
   explicitly called out as a known classical-path defect.

## 2. Earlier wording to mark superseded

These are textual edits/annotations needed to keep the plan single-reading. Section 13 already declares precedence,
so they do not leave the implementation decision open.

- **§4.1 profile table:** mark the feature-independent Strict row (“Groups … X25519MLKEM768 only”; “A classical-only
  server … handshake fails”) as applying only when `tls-hybrid` is on. For feature-off Strict, §13.3's
  `StrictUnavailable` before connection construction controls. The Browsing feature-on group list also differs:
  §13.3 explicitly offers the standalone X25519 group and key share alongside hybrid.
- **§4.1 suite paragraph:** strike/replace “The suite list is a parameter of the policy function, set by the
  caller's record layer” only if read as caller-selected suites. §13.4 says callers pass a record-layer capability;
  `tls_policy` maps that capability to suites and versions, and callers cannot pass suites.
- **§4.2 client-start/server-side bullets:** annotate the provider's X25519 start as superseded. §13.2 requires
  both X25519 private-key draws to use the fallible `Entropy` path, including server completion; the older
  description only explicitly mentions the ML-KEM seed. The §4.2 claim that the `pq-core` adapter fails rather
  than falls back remains valid but is not the complete four-draw rule.
- **§4.2 “The classical share alongside” bullet:** annotate its Strict wording as feature-on only. Under
  feature-off Strict there is no offer at all (§13.3); with the feature on, Browsing gets the extra X25519 share,
  while Strict has no classical group configured.
- **§4.2 random-source bullet:** mark “the handshake fails” as requiring the §13.2 fallible X25519 path as well
  as the ML-KEM adapter. The existing provider path panics on its X25519 draw; §13.2 explicitly preserves that
  behavior only for feature-off builds.
- **§6 rung 1.1 row:** strike “both profiles' classical behaviour” and qualify the old-ClientHello equivalence
  claim as Browsing with `tls-hybrid` off only. Feature-off Strict refuses; §13.3 says exactly this.
- **§6 rung 1.2 row:** replace/annotate “classical-only in both profiles” as a successful-handshake scenario.
  A classical-only server is accepted in Browsing when the feature is on, but refused in Strict; with the feature
  off Strict refuses policy construction. Also append the §13.1 zero-X25519 negatives, §13.2 four isolated entropy
  failures, and §13.3 matrix/one-attempt/HRR/TLS-1.2/early-data/resumption cases to the row's test summary. Section
  13 makes these part of 1.2 even though the compact row does not enumerate them.
- **§6 “Kill-switch — Build” bullet:** qualify “both ClientHellos are byte-identical to today's” as the
  feature-off Browsing baseline only, as §13.3 expressly limits it and §13.5 defines the exact byte test.
- **§6 independent-peer recommendation and §9 decision 2:** mark the optional/skippable peer and transcript
  alternative as superseded. §13.6 requires both pinned OpenSSL client and server replay fixtures to clear 1.3;
  a missing binary cannot clear that gate.

The remaining older statements in §§4–6 do not conflict with §13: in particular the fixed clock/verifier seam,
TLS 1.3-only hybrid group, byte ordering, and image qualification prerequisites remain in force.

## 3. Build specificity

**CLOSED (§13.1–13.6).** Rung 1.2 has one specified group: TLS `X25519MLKEM768` (`0x11ec`), composed from
`pq-core` ML-KEM-768 and X25519. The client share is `ek[1184] || X25519_public[32]`; the server share is
`ciphertext[1088] || X25519_public[32]`; TLS receives `ML-KEM_secret[32] || X25519_secret[32]`. There is no
prefix/hash/XOR within that input. The local `pq-core` identifier is not put on the wire.

The fallback rule is closed: no error-triggered retry or weaker second ClientHello; only Browsing with the feature
enabled offers a classical alternative in its first ClientHello. Strict with the feature enabled offers hybrid
only; Strict with the feature disabled is unavailable before connection creation. The listed refused inputs include
wrong share lengths, invalid encapsulation key, zero X25519 half on all completion paths, each failed entropy draw,
classical-only HRR or TLS-1.2-only peer under Strict, and any induced handshake failure followed by a retry.
Rung 1.2 is host-only and keeps the feature off in images. No group, fallback, or refusal decision remains open for
that rung.

The OpenSSL 3.5 source hash is to be recorded by fixture generation; it is an execution artifact specified by
§13.6, not an unresolved design choice.
