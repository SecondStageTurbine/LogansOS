<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-129 rung 1.1 review (Chad, 2026-12-06)

**Branch reviewed:** `claude/ot129-pq-1-hybrid-tls`, range `3eaaa67ce..7a5794bc9`.
**Review branch:** `codex/pq1-1-review-chad`.

## Results

1. **PASS — Policy owns the TLS choices; source guard present.** The policy module owns the provider/groups and suites, versions, clock, roots and client verifier path: `userland/libneo/src/tls_policy.rs:104-117,120-132,139-154,156-180`. The libneo client and server route choices through it (`userland/libneo/src/tls.rs:197-222`); broker configuration delegates to `tls_policy::client_config` (`userland/fetch-broker/src/tls.rs:89-94`). The source guard explicitly scans both TLS files for local provider, suite, group, version, verifier and clock construction and requires the policy call (`tools/tls-policy-tests/src/tests.rs:220-259`). The guard is string based, but it covers the currently used construction forms.

2. **PASS — Fixed clock and verifier moved unchanged.** The old client configs used the fixed epoch value `1_780_185_600` and `with_root_certificates(...).with_no_client_auth()` (`3eaaa67ce:userland/libneo/src/tls.rs:217-230`; broker: `3eaaa67ce:userland/fetch-broker/src/tls.rs:106-120`). Those same choices now live in the policy at `userland/libneo/src/tls_policy.rs:139-154,167-180`; the test asserts the fixed date (`tools/tls-policy-tests/src/tests.rs:170-172`). Rustls's default WebPKI verifier remains the verifier selected by `with_root_certificates`; the policy documents this seam at `tls_policy.rs:156-163`.

3. **PASS — Strict refuses to build and has no classical fallback.** `provider` returns `StrictUnavailable` for Strict before returning any provider (`userland/libneo/src/tls_policy.rs:111-117`), and `client_config` propagates that error (`:167-176`). The test checks both record layers and both provider/config entry points (`tools/tls-policy-tests/src/tests.rs:188-205`). No retry or fallback path was added.

4. **PASS — ClientHello comparison is structural and covers policy-selected fields.** The `Hello` value retains record and legacy versions, session-id length, cipher suites, compression, all non-random extension bodies, and key-share groups and lengths (`tools/tls-policy-tests/src/hello.rs:18-30,94-129`). Sorting extension entries handles rustls's randomized extension order; the random, session-id contents and key-share bytes are excluded because rustls randomizes them (`hello.rs:4-9,121-129`). The old/new configurations are compared at `tests.rs:78-89`.

5. **FAIL — One of Seat Q's named mutation checks is absent from the committed test.** Reversing provider group order is exercised and detected (`tools/tls-policy-tests/src/tests.rs:132-140`). ALPN is retained in each extension body by the parser (`tools/tls-policy-tests/src/hello.rs:107-120`), so an old/new mismatch in ALPN would make the structural equality fail; however, no ALPN mutation is performed or asserted in the committed tests. The test only checks the current ALPN value (`tests.rs:174-177`). Seat Q's RETURN says changing ALPN in `tls_policy` made the comparison fail, but that experiment is not reproducible from this branch's test source. Add an ALPN mutation/regression assertion to make that claim durable.

6. **PASS — No weakening found.** The range moves TLS construction into the policy and adds host tests; no existing gate, budget, timeout or prior test was loosened in the diff. The only TLS configuration behavior intentionally retained is libneo secret extraction, now set after policy construction (`userland/libneo/src/tls.rs:200-205`); the test confirms policy config leaves it off by default (`tools/tls-policy-tests/src/tests.rs:174-177`).

## Overall

**FAIL (one review item):** the production comparison would detect an ALPN change, but the RETURN's named ALPN mutation check is absent from the committed tests. The group-order mutation is present. I inspected the code and diff; I did not execute the host or target test commands.

## Dispatch note

The fetched `origin/main:Plans/DISPATCH-2026-12-06-relays-576-578-pr191-pq2a.md` lists relays 576–578 and does not contain relay 604 or this branch/path. This RETURN follows the relay 604 details supplied in the task message.
