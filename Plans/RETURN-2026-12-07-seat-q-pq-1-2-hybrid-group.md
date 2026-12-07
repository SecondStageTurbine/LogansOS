<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-129 rung 1.2, the hybrid TLS group (Seat Q), in progress

Branch `claude/ot129-pq-1-2-hybrid`, stacked on `claude/ot129-pq-1-hybrid-tls` (rung 1.1). Host only; branch-only
under landing mode: no PR, no CI run. Built to the plan's section 13
(`docs/THINK-2026-12-06-ot129-1-hybrid-tls.md`). Jarvis re-read that section after this was started (relay 716,
`Plans/RETURN-2026-12-07-ot129-1-think-recheck-jarvis.md`): closed on all five points, a build specification as
written. The code in this range has not been reviewed.

Close-gate (`scripts/worker-close-gate.sh`, `CLOSE_GATE_DOCKER=env`: the session toolchain, not the CI image) on
`dea110717`, the one code commit of this rung, rebased on `origin/main` @ `b7bdf446b`: satisfied, host side;
self-stat 29 files changed, 3613 insertions, 76 deletions (rung 1.1 and 1.2 together). The commit after it changes
only this file. Before the rebase and squash that commit was `fbbc42dff`, and the first cut was four commits
ending `3c7306449`.

## What is built

- `userland/libneo/src/tls_hybrid.rs`, behind libneo's new feature `tls-hybrid` (off by default, on in no image).
  `HybridGroup` is X25519MLKEM768 (`0x11ec`); `X25519Group` is X25519 with a fallible random source and the zero
  check. It composes `pq-core`'s ML-KEM-768 and `x25519-dalek`'s X25519. No primitive is written.
- `tls_policy` with the feature on: Browsing offers X25519MLKEM768, X25519 (ours), P-256, P-384; Strict offers
  X25519MLKEM768 only, TLS 1.3 only, and lists only TLS 1.3 suites. With the feature off it is rung 1.1.
- `tls_policy::key_exchange` labels a finished handshake `Hybrid` or `Classical` (plan 4.3). No caller uses it yet.
- `tools/tls-hybrid-tests`, 38 tests.

## Evidence

| Plan item | Test | Result |
|---|---|---|
| Layout oracle (shares and secret) | ACVP ML-KEM vectors (file hashes pinned) and RFC 7748 X25519 vectors laid side by side; client share, server share, both secrets, the classical share alone | pass |
| Mutations of the layout | no zero check; secret halves swapped; client share halves swapped | each fails the suite (1, 4 and 3 tests) |
| 13.1 zero X25519 result | `u = 0` and `u = 1` on five paths: hybrid server, hybrid client, classical completion, X25519 client, X25519 server | refused |
| 13.2 each draw fails alone | client seed, client X25519 key, server encapsulation, server X25519 key, classical key; nothing drawn after a failure; a later start does not reuse a key | error, no panic |
| 13.2 in a handshake | scripted failure of draw 1 and of draw 2, both profiles | `FailedToGetRandomBytes`, zero ClientHellos, no further draw |
| 13.3 the matrix | groups, key shares, versions and suites read from the ClientHello, both profiles and both record layers; the classical share equals the hybrid share's X25519 key | pass |
| Hybrid handshake | Browsing and Strict against a server built from the seam | X25519MLKEM768, TLS 1.3, one ClientHello |
| Classical server, Browsing | the provider's own groups | X25519, no retry request, one ClientHello |
| Classical server, Strict | same server | refused, one ClientHello |
| TLS 1.2-only server | Browsing (user space) connects with TLS 1.2; Strict is refused with one ClientHello | pass |
| Spoiled server share | one bit flipped in the ServerHello's share, both profiles | handshake fails, one ClientHello |
| Wrong lengths, invalid encapsulation key | ACVP's invalid-key cases | refused before any draw |

Run here: `cargo test -p tls-hybrid-tests` 38 passed; `tls-policy-tests` 9 passed with `tls12` and 9 without;
`pq-logic-tests inventory` 8 passed; clippy `-D warnings` on the test crate and on libneo with the feature on and
off. The close-gate script has not been run on this branch yet.

## Found while building

**rustls lists TLS 1.2 suites in a TLS 1.3-only ClientHello.** With versions set to 1.3 alone, the user-space
Strict hello still listed six TLS 1.2 suites. A 1.2 server is still refused (tested), so it was not a downgrade,
but it is not "TLS 1.3 only" on the wire. `tls_policy` now drops non-1.3 suites under Strict. Browsing is
unchanged, so rung 1.1's byte baseline is unaffected.

## A guard changed, declared

`pq_is_off_by_default_and_nothing_else_enables_it` (rung 0b) pinned `pq-logic-tests` as pq-core's only dependent.
libneo now depends on it optionally. The test names libneo and the new test crate, and adds three checks: libneo's
dependency is `optional`; only `tls-hybrid` turns it on; no manifest under `userland/`, `kernel/` or `tools/`
turns that feature on. Rung 2a's branch changes the same test for `signed-manifest-core`; whichever lands second
merges the two lists.

No test was deleted or ignored and no budget or timeout was raised.

## Added after the first cut (the items this RETURN first listed as not done)

| Item | Test | Result |
|---|---|---|
| A retry request for a classical group under Strict | A HelloRetryRequest built by hand (RFC 8446 4.1.4) asking for X25519, P-256 and P-384 | refused, one ClientHello |
| Control for that | The same hand-built message asking Browsing for P-256, which it offers without a share | obeyed: a second ClientHello. So the refusals are about the group, not a malformed message. |
| Certificate error | The server's certificate is for another name, both profiles | `InvalidCertificate`, one ClientHello |
| A server that never answers | The waiting client run 25 times with no input | one ClientHello and nothing after it. The time limit itself is the transport's. |
| Resumption | Two connections from one client configuration to one server configuration, both profiles | each is a full handshake on X25519MLKEM768: this build keeps no session store, so nothing is resumed |
| 13.4 source guard | Already had a seeded negative for each forbidden thing (rung 1.1). Two more added: naming `tls_hybrid`, and calling `shape_with` | caught |
| libneo's inventory with the feature on | The packages `tls-hybrid` adds to libneo's closure, by name and version, pinned in a test | 16 packages, all from `pq-core`'s closure; X25519, `subtle` and `zeroize` were linked already |

`cargo test -p tls-hybrid-tests`: 38 passed.

## Deferred, with the reason

- **Returning the hybrid-or-classical label to callers.** `tls_policy::key_exchange` exists and is tested, but
  `libneo::tls` and the broker do not return it. Doing so changes code every image links with the feature off, so
  it is not a host-only change. It goes with rung 1.4, or a small PR of its own when landing mode lifts.
- **Resumption when a session store exists.** Nothing resumes today, so there is nothing to test beyond that. If a
  store is ever added, "a resumed Strict session does a fresh hybrid exchange" needs its test then.
- **`ml-dsa` is in libneo's closure with the feature on** although TLS uses only ML-KEM, because `pq-core`'s one
  `pq` feature turns on both. Splitting that feature is a change to rung 0b's crate; it is noted, not done.

## Limits

- The X25519 vectors come from `x25519-dalek`'s test file, the crate under test's own repository. They check
  where bytes go, not the curve arithmetic. The RFC text itself was not reachable from this seat.
- `x25519-dalek`'s function takes the private key by value, so a copy of it is left on the stack unwiped. That is
  inside the residual J.c. accepted for per-connection key-exchange secrets (plan 12.3); it is named here so the
  inventory can carry it.
- Every handshake here is our client against our own server. The independent peer is rung 1.3.
