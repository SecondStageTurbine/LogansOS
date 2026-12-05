<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 563: fact-check of the trust-store research (Atlas, GPT-6.1-Sol, high)

MODEL: GPT-6.1-Sol, EFFORT: high. A cross-family check (Codex against Qwen) of research whose recommendation decides
how LogansOS verifies every real TLS server; licence, date and verifier claims must be exact.

BRANCH: `codex/trust-store-factcheck-atlas` (`git fetch origin && git checkout -B codex/trust-store-factcheck-atlas origin/main`).
RETURN: `Plans/RETURN-2026-12-05-trust-store-factcheck-atlas.md`.

Read with:
```
git fetch origin
git show origin/main:Plans/DISPATCH-2026-12-05-relay-563-trust-store-factcheck.md
git show origin/main:docs/RESEARCH-2026-12-05-trust-store-FINDINGS.md
git show origin/main:Plans/DISPATCH-2026-12-05-relay-559-public-trust-store-research.md   # what was asked
```

The document is Prometheus's (local Qwen) answer to relay 559: which root list, keeping it current with no updater,
revocation, distrust dates and name constraints, owner control, a ladder, the validation clock, and a recommendation
(derive from Mozilla's `certdata.txt` under MPL-2.0, a small versioned store, a custom `ServerCertVerifier` over
webpki that enforces distrust-after dates, TLS failing closed until the realtime clock is confirmed, a store expiry,
owner roots, and revocation deferred). Pull exact data, licences and code from the raw sources (Mozilla's
`certdata.txt`, CCADB, the rustls/webpki/webpki-roots repositories at a pinned commit), never a summarizing fetch.
RAG: `http://127.0.0.1:8404/health`; if it's down, note it.

## Checklist (pass/fail with the document's line and your source; a correction for every fail)

1. §1: the counts, trust bits and distrust-after facts for Mozilla's store; `certdata.txt`'s licence; `webpki-roots`'
   and `webpki-root-certs`' code and data licences (CDLA-Permissive-2.0 or otherwise) and their latest release and
   commit.
2. §2: the add/remove/distrust event counts are right and sourced.
3. §3: what rustls and webpki support for OCSP, stapling and CRLs today, and what browsers actually enforce.
4. §4: webpki's name-constraint handling and any built-in distrust; whether `PathBuilder::with_path_verification` (or
   the real API name) exists in the pinned version and can reject an end entity by its `notBefore` against the
   anchor's date, as §8.1 item 3 claims.
5. §7: rustls's behaviour when `TimeProvider` returns `None` (the error name and that the handshake fails); the
   LogansOS clock calls cited exist on main and mean what the document says.
6. §5 and §6: the owner-control and ladder designs fit our capability model; cost is in cycles and gates, not
   calendar time.
7. §8: the recommendation follows from the evidence, and its falsifiers are real tests.
8. Anything a trust-store build needs that the document misses.

RETURN is docs-only: no close-gate run and no disk reclaim.
