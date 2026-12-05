<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 563: trust-store fact-check (Atlas)

**Verdict: FAIL — correct the research before treating it as a build specification.**
A small versioned store, a custom verifier, a confirmed clock and explicit owner
control remain reasonable directions. The proposed **current, complete, MPL-only
`certdata.txt` derivation is not established**: the source is an archived mirror,
the externally applied constraint is absent, and most root/date associations are
wrong. The released verifier hook works, but its name differs from the one cited.

Branch: `codex/trust-store-factcheck-atlas`.
Reviewed main: `9c517e73fdd17cbbf48682b56efa4e17f765376c`.
Reviewed file: `docs/RESEARCH-2026-12-05-trust-store-FINDINGS.md`, introduced by that
commit. All `L` references below are to that file at that commit, not to this RETURN.
Dispatches 559 and 563 read in full; all eight findings sections checked.
Sources retrieved 2026-12-05. Exact bytes came from `curl`/crate archives, with
object-aware parsing and direct source inspection; web rendering was not a byte
oracle. `http://127.0.0.1:8404/health` refused the connection; RAG was unavailable.
Direct file reads and exact symbol searches supplied local evidence.

## Checklist disposition

| Dispatch item | Result | Reason |
|---|---|---|
| 1 — §1, roots, trust bits, licences, releases | **FAIL** | Historical aggregate counts pass; current-source claim, most dated-root names, crate counts and crate/code licence labeling fail. |
| 2 — §2, change events | **FAIL** | CCADB snapshot and schedule-list counts pass; realized multi-year add/remove/distrust totals are missing, and the timeline inference is wrong. |
| 3 — §3, revocation | **FAIL** | CRL defaults pass; released rustls requests staples, an emergency list cannot simply become a CA-signed CRL, and browser behavior needs qualifications. |
| 4 — §4, constraints and distrust hook | **FAIL** | Constraint enforcement and callback feasibility pass; API/version, v1, cutoff/clock and identity claims need corrections. |
| 5 — §7, clock | **PASS with corrections** | Exact error and failing full handshakes verified; clock ABI exists. Feature conjunction, existing confirmation behavior and error presentation need precision. |
| 6 — §§5–6, authority and ladder | **FAIL** | Broad design fits; Settings authority, raw file rights, root expiry, caching, hermeticity and DAG claims do not. Units are correctly cycles/dependencies/gates. |
| 7 — §8, recommendation and falsifiers | **FAIL** | Falsifier 1 is already triggered; the release API works without a fork; traffic prevalence cannot falsify CA-compromise risk. |
| 8 — missing build requirements | **FAIL / additions required** | Complete policy inputs, bounded parsers, signature/hostname verification, update recovery, resumption invalidation and explicit residual risks are needed. |

## Evidence pins

These identify the exact sources used; a live URL is a dated snapshot, not a commit pin.

| ID | Primary source / pin | Observation |
|---|---|---|
| M | [Archived gecko certdata](https://raw.githubusercontent.com/mozilla/gecko-dev/bc977a80f4fcf465681209d431c9dfe549f224cf/security/nss/lib/ckfw/builtins/certdata.txt) | File commit `bc977a80f4fcf465681209d431c9dfe549f224cf`, 2025-07-07. MPL-2.0 header. |
| F | [Current Firefox certdata](https://raw.githubusercontent.com/mozilla-firefox/firefox/3b9fb2f9da7aca14f092375a815b3194d58f7607/security/nss/lib/ckfw/builtins/certdata.txt) | Firefox repository HEAD `3b9fb2f9da7aca14f092375a815b3194d58f7607` at retrieval; pin is a repository snapshot, not a claim that this commit changed the file. |
| G | [gecko-dev repository metadata](https://api.github.com/repos/mozilla/gecko-dev) | `archived: true`; description says superseded by `mozilla-firefox/firefox`; last pushed 2025-07-09. |
| C | [Raw CCADB CSV](https://ccadb.my.salesforce-sites.com/mozilla/IncludedCACertificateReportPEMCSV), [data usage terms](https://www.ccadb.org/rootstores/usage) | CSV snapshot SHA-256 below; data terms name CDLA-Permissive-2.0. |
| W | [webpki-roots repository](https://github.com/rustls/webpki-roots/tree/7c519524794b4dda37463b33d81faf64f573e1d1) | HEAD `7c519524794b4dda37463b33d81faf64f573e1d1`, 2026-11-25T11:51:50Z. Read README, both generated libraries, both Cargo manifests and generator source. |
| WR | [webpki-roots 1.0.12 archive](https://static.crates.io/crates/webpki-roots/webpki-roots-1.0.12.crate), [webpki-root-certs 1.0.12 archive](https://static.crates.io/crates/webpki-root-certs/webpki-root-certs-1.0.12.crate) | Both `.cargo_vcs_info.json` files pin release commit `b5d2438fce188490ae60193c187a3b0b02f61d54`. |
| P16 | [Released webpki 0.103.16 API](https://raw.githubusercontent.com/rustls/webpki/8ecdcc76f56b68fda67a6adf7976f5eed5006a4c/src/end_entity.rs) | Fetch-broker lockfile's version; VCS pin from the vendored crate. |
| P17 | [Released webpki 0.103.17 path code](https://raw.githubusercontent.com/rustls/webpki/7d4f8d83cc13d3f4169ef774aebb6319a376e000/src/verify_cert.rs), [API](https://raw.githubusercontent.com/rustls/webpki/7d4f8d83cc13d3f4169ef774aebb6319a376e000/src/end_entity.rs), [anchor extraction](https://raw.githubusercontent.com/rustls/webpki/7d4f8d83cc13d3f4169ef774aebb6319a376e000/src/trust_anchor.rs) | Root-workspace lockfile's version; VCS pin from the vendored crate. |
| PM | [webpki main path builder](https://raw.githubusercontent.com/rustls/webpki/5f08220152eed49c77a7a8549b97f31bd3628846/src/verify_cert.rs) | HEAD `5f08220152eed49c77a7a8549b97f31bd3628846`, 2026-11-30T19:12:46Z. Different API from P16/P17. |
| R46 | [rustls 0.23.46 verifier](https://raw.githubusercontent.com/rustls/rustls/f04804fa13341a9b1dc02b5d1dd8a746f2c4b7fb/rustls/src/webpki/server_verifier.rs), [trait](https://raw.githubusercontent.com/rustls/rustls/f04804fa13341a9b1dc02b5d1dd8a746f2c4b7fb/rustls/src/verify.rs) | Fetch-broker locked version, VCS pin `f04804fa13341a9b1dc02b5d1dd8a746f2c4b7fb`. |
| R47 | [rustls 0.23.47 verifier](https://raw.githubusercontent.com/rustls/rustls/76ecf30768bd596064caa9277664ac7f2682d2a0/rustls/src/webpki/server_verifier.rs) | Root-workspace locked version, VCS pin `76ecf30768bd596064caa9277664ac7f2682d2a0`. |
| RM | [rustls main verifier](https://raw.githubusercontent.com/rustls/rustls/1a35084b8b47ec0a5fb8b9575fcef90d8ec09059/rustls/src/webpki/server_verifier.rs) | HEAD `1a35084b8b47ec0a5fb8b9575fcef90d8ec09059`, 2026-12-04T18:14:52Z. Different trait from R46/R47. |
| D | [Mozilla additional trust changes, raw](https://wiki.mozilla.org/CA/Additional_Trust_Changes?action=raw), [lifecycle lists, raw](https://wiki.mozilla.org/CA/Root_CA_Lifecycles?action=raw) | Dated, hashed snapshots below. |
| MP | [Mozilla policy](https://raw.githubusercontent.com/mozilla/pkipolicy/bb613bb30b8d85706bac7ecdd877d19b50efe4e7/rootstore/policy.md) | `bb613bb30b8d85706bac7ecdd877d19b50efe4e7`, §§7.4–7.5. |
| B | [Firefox verification](https://raw.githubusercontent.com/mozilla-firefox/firefox/3b9fb2f9da7aca14f092375a815b3194d58f7607/security/certverifier/NSSCertDBTrustDomain.cpp), [verifier](https://raw.githubusercontent.com/mozilla-firefox/firefox/3b9fb2f9da7aca14f092375a815b3194d58f7607/security/certverifier/CertVerifier.cpp), [preferences](https://raw.githubusercontent.com/mozilla-firefox/firefox/3b9fb2f9da7aca14f092375a815b3194d58f7607/modules/libpref/init/StaticPrefList.yaml) | Same Firefox snapshot F; cutoff comparison, CRLite, OCSP and OneCRL read directly. |
| RV | [CRLite README](https://raw.githubusercontent.com/mozilla/crlite/eb3b488875466f47d57dce10bc7a5fe1cce297e3/README.md), [Chrome CRLSets](https://www.chromium.org/Home/chromium-security/crlsets/), [Let's Encrypt retirement](https://letsencrypt.org/2024/12/05/ending-ocsp/) | CRLite pin `eb3b488875466f47d57dce10bc7a5fe1cce297e3`, 2026-11-30. Other pages retrieved raw with curl. |
| BR | [CA/B Forum requirements](https://raw.githubusercontent.com/cabforum/servercert/516bc788f226cd5fdd93db03c5970d9131fb13bb/docs/BR.md) | `516bc788f226cd5fdd93db03c5970d9131fb13bb`, §6.3.2. |
| PV | [Platform verifier README](https://raw.githubusercontent.com/rustls/rustls-platform-verifier/0c2b41714a59d9117412db98d8b6031d2735393b/README.md), [target selection](https://raw.githubusercontent.com/rustls/rustls-platform-verifier/0c2b41714a59d9117412db98d8b6031d2735393b/rustls-platform-verifier/src/verification/mod.rs) | HEAD `0c2b41714a59d9117412db98d8b6031d2735393b`, 2026-12-03T11:47:40Z. |

Releases were checked against the raw crates.io API and the actual release archives:
`webpki-roots` 1.0.12 was published **2026-11-10T21:08:56.515281Z**;
`webpki-root-certs` 1.0.12 **2026-11-10T21:09:05.937402Z**. Thus the document's
release date and HEAD commit/date pass; a HEAD commit is not the release commit.

## 1. §1 — root data and licences

| Finding / document lines | Result, evidence and required correction |
|---|---|
| L69–79: 176 certificates, 176 trust objects, 143 TLS delegators, 174 server-date attributes, 10 dated / 164 false | **PASS for M only.** Counted actual object attributes, excluding comments. Two certificate objects have no such attribute. |
| L56–70, L115–119, L294–298: this is the authoritative/current Mozilla snapshot | **FAIL.** G is archived. F has **167 certificate objects, 167 trust objects, 113 TLS delegators**, and **166** server-date attributes (**7 dated, 159 false**). Correction: use a maintained NSS/Firefox source pinned at an accepted release, label M as historical, and never infer current policy from its last-change date. F and the separately fetched CCADB report are distinct snapshots; do not force their counts to agree. |
| L81–97: ten root/date associations | **FAIL.** Only four listed associations match M. Replace the whole table with the object-bound table below; carry identity by certificate hash, not by neighboring comments. |
| L99–107: leaf Valid-From cutoff | **PASS with exact boundary.** D describes it; B `IsDistrustedCertificateChain` parses leaf validity and accepts `endEntityNotBefore <= distrustAfterTime`. Later issuance is rejected. Validity, revocation, trust-bit removal and other policy can still reject an earlier leaf. |
| L109–113, L228–247, L1294–1299: all constraints are in certdata / DER loses all three properties | **FAIL.** D explicitly says not all restrictions are encoded there. Kamu SM's certificate in M has **no nameConstraints extension** (DER decoded with OpenSSL); C supplies `*.tr`. A DER certificate can contain embedded constraints, and a correctly TLS-filtered DER bundle preserves that selection implicitly. Correction: distinguish embedded constraints, externally applied constraints, purpose filtering and lost cutoff metadata. Add a licensed, pinned external-policy input. |
| L56–67: MPL-2.0 file notice | **PASS.** M header is MPL-2.0. This does not establish that copying CCADB's extra metadata is MPL-only. C's data usage terms are CDLA-Permissive-2.0. |
| L127–133, L160–163, L298: 114 anchors/certificates in 1.0.12 | **FAIL.** WR contains **112** `TrustAnchor` entries and **112** full certificates. W has the same counts. Correction: 112 in both tables and comparisons. The 143-vs-114 explanation also mixes a 2025 snapshot with a 2026 snapshot. |
| L130–131, L165–173: code vs data licence | **PARTIAL PASS / FAIL as labeled.** Both published crate manifests declare **CDLA-Permissive-2.0**, and their generated Rust data is covered by that package/data licence. **MIT OR Apache-2.0 applies to `webpki-ccadb` tooling**, not an independent MIT licence for the generated `webpki-root-certs` library. Correction: label generated packages CDLA; label generator code MIT OR Apache-2.0. The internal allow-list in `CLAUDE.md:1001` does omit CDLA; an approval decision remains necessary for this path. |
| L138–158: Websites filter, 398-day retention, denylist, emitted constraints | **PASS with precision.** W `CertificateMetadata::trusted_for_tls` uses the generator's current UTC **date**, not validation time; external constraints are encoded for anchors. `EXCLUDED_FINGERPRINTS` exists but is **empty at W**. Correction: do not claim that a nonempty denylist explains the measured difference. Generation-time grace is not enforcement of leaf issuance cutoffs. |
| L175–202: native/platform option | **PASS on rejection as a LogansOS solution; FAIL on universal fallback.** PV uses platform APIs on supported targets; Linux uses webpki/native roots and WASM uses webpki roots. Target selection is conditional, not an automatic port to an arbitrary `no_std` OS. It requires `std`; Linux/WASM fallback offers no CRLs; Android revocation is conditional and leaf-only. Correct these qualifications. Native 0.8.5 / 2026-10-13 / HEAD `43b49578c7f06481959fa71a51f8a812e7eea93b` (2026-11-25), and platform 0.7.1 / 2026-09-24 / PV HEAD/date all match raw metadata. Their stated code licences match. |

Correct replacement for M's dated certificate objects (not the current F list):

| `CKA_LABEL` | Decoded `CKA_NSS_SERVER_DISTRUST_AFTER` |
|---|---|
| Entrust.net Premium 2048 Secure Server CA | `241130235959Z` |
| Entrust Root Certification Authority | `241130235959Z` |
| ePKI Root Certification Authority | `250415235959Z` |
| AffirmTrust Commercial | `241130235959Z` |
| AffirmTrust Networking | `241130235959Z` |
| AffirmTrust Premium | `241130235959Z` |
| AffirmTrust Premium ECC | `241130235959Z` |
| Entrust Root Certification Authority - G2 | `241130235959Z` |
| Entrust Root Certification Authority - EC1 | `241130235959Z` |
| GLOBALTRUST 2020 | `240630000000Z` |

There are **eight**, not seven, `241130235959Z` values in M. GlobalSign Root CA,
Baltimore, Certigna, Starfield Services G2, IdenTrust Public Sector Root CA 1 and
GlobalSign Root E46 are not the corresponding dated objects asserted at L84–93.

For a maintained-source comparison, F's seven dated objects are Entrust.net Premium
2048 (`241130235959Z`), Izenpe.com (`260415235959Z`), DigiCert Trusted Root G4
(`260914235959Z`), Entrust G2 and EC1 (`241130235959Z` each), emSign G1
(`261116235959Z`), and Firmaprofesional CIF A62634068 (`260806070100Z`). Preserve
**seconds**, not just a calendar day; CCADB's date-only field cannot reproduce every
one of those timestamps. These are findings about F, not an instruction to ship
unreviewed repository HEAD.

## 2. §2 — changes, staleness and updates

| Finding / document lines | Result, evidence and required correction |
|---|---|
| L294–307: CCADB totals and purpose split | **PASS.** C has **167 rows: 82 Websites, 53 Email, 30 Websites;Email, 2 All Trust Bits Turned Off**; Websites total **112**. Seven populated TLS-date fields occur at the five distinct dates stated. Four dated rows are **email-only**, so seven dates is not seven currently TLS-enabled roots. |
| L305–307: one-purpose policy | **PASS.** MP §7.5 says new roots after March 15, 2025 get one purpose; existing roots must transition **prior to December 31, 2028**. Preserve that boundary rather than an inclusive end-of-day interpretation. |
| L309–327: lifecycle schedule; 14 in 2026 and 19 in 2027 | **PASS for table cardinalities and published transition schedule.** D's raw lifecycle sections have 14 and 19 distinct 64-hex certificate hashes. **FAIL as 14 actual immediate trust-bit removals exactly on April 15.** The 2026 list includes Izenpe explicitly as distrust-after; actual NSS check-ins/releases are separate events. Correction: label list entries, trust-bit changes, cutoff settings and physical removals separately. |
| L329–334: ten Symantec-family removals in NSS 3.60; seven 2024-11-30 cutoffs | **PASS** for ten 2020 removals, directly enumerated in D. **FAIL** for seven cutoffs: M has eight. Correct the number and root associations. |
| L289–342: count additions/removals/distrust over the last few years | **FAIL / not delivered.** Three snapshots, one old incident and two schedule lists are not realized per-year event counts; additions are not counted at all. Correction: enumerate certificate-hash-level changes between pinned upstream revisions/releases, count additions, physical removals, purpose-bit changes and new/changed cutoffs separately, with dates and provenance. Do not subtract snapshot totals to infer churn or state that scheduled retirements dominate incidents without that census. This fact-check does not invent the missing annual totals. |
| L336–342: mid-2026 image already misses April 2026 changes; one-year-old example | **FAIL.** Mid-2026 to late-2026 is less than one year and a mid-2026 snapshot can already include April changes. A snapshot that carries a future cutoff can enforce it without another update. Correction: specify the exact source revision, image date and validation date; distinguish unknown future policy, known scheduled policy and omitted enforcement. |
| L365–441: signed independent store, version, expiry, side-load | **PASS as a proposed direction**, not a complete TUF implementation. The OT-129 decision supports ML-DSA-87/signed admission. Correction to sufficiency: authenticated persistent rollback state, atomic installation/recovery, key rotation/recovery and an offline refresh path are still required (§8 additions below). A previous-hash field does not prevent an attacker restoring the entire old state. |
| L406–424: browser and offline-system analogies | **PARTIAL PASS.** RV supports pushed CRLSets and the crate's redeployment warning. **FAIL as a universal “browsers do not depend on OS roots” statement:** platform, browser version and enterprise/local-root integration matter. The embedded/offline prevalence assertion is not measured. Correction: scope examples to documented platforms/configurations and label the generalization unverified. |

## 3. §3 — revocation

| Finding / document lines | Result, evidence and required correction |
|---|---|
| L478–494: Let's Encrypt retirement; 200/100/47-day schedule | **PASS.** RV's CA announcement supports the stated 2025 milestones; BR §6.3.2 supplies the three effective dates and maxima. These are issuance-policy maxima, not a cryptographic guarantee that compromised/misbehaving CAs will comply. |
| L504–517: supplied DER CRLs, append behavior, whole-chain default, unknown deny, expiry ignored | **PASS** for R46/R47 `ServerCertVerifierBuilder`. No CRLs means no CRL checking; `Chain` excludes the trust anchor. `enforce_revocation_expiration()` is needed for freshness enforcement. The library does not download CRLs. |
| L518–524, L547: rustls does not request staples, `request_ocsp_response() -> false`, stapling unsupported | **FAIL for the shipped releases.** R46/R47 `client/hs.rs:233` includes `CertificateStatusRequest::build_ocsp()`; their `ServerCertVerifier` trait has no `request_ocsp_response` method. They transport staples to `verify_server_cert`; the stock verifier logs but does not validate them. **PASS only for RM's newer trait/default.** Correction: distinguish TLS transport, application/custom-verifier validation and default verifier behavior, and name the exact version. No built-in live OCSP, CRLite, OneCRL or AIA download pipeline is established. |
| L528–540: browsers no longer contact CAs | **PASS in the limited Chrome wording:** online checks are generally absent, with policy exceptions (RV). **FAIL as the following blanket conclusion.** B defaults CRLite to enforcement, but retains OCSP for EV/configuration cases, processes staples and defaults Must-Staple on. B also checks OneCRL. Correction: “Firefox enforces CRLite where covered and retains other checks; Chrome generally uses CRLSets; enforcement depends on platform/preferences/data freshness.” CRLite is not guaranteed complete coverage, and intermediate preloading is availability data, not revocation. |
| L471, L546, L561: live OCSP costs one request on every connection | **FAIL as an exact cost.** OCSP responses can be cached and staples avoid a client request; cost depends on freshness/chain/cache policy. Correction: describe potentially blocking requests on cache misses, without an invented fixed per-connection count. |
| L571–574: OS emergency list can be encoded as a CRL and enforced by rustls | **FAIL without the CA signing keys.** P17 `crl/mod.rs:148–160` verifies the CRL against the certificate issuer's key and checks cRLSign. An OS update-signing key cannot sign arbitrary issuers' CRLs. Correction: ship authentic issuer-signed CRLs, or implement a separately authenticated application denylist keyed by issuer identity plus serial / SPKI / certificate hash as appropriate. Check the selected path, not merely every untrusted extra certificate the peer supplied. |
| L559–580: defer broad revocation, disclose residual risk | **PASS as an explicit product proposal**, requiring acceptance of the risk. **FAIL** if 90/47-day issuance is presented as a guarantee or a substitute for revocation; a stale denylist cannot establish current good status. Correction: use the applicable 200-day issuance maximum today, identify legacy/private-CA exceptions, and keep “not checked” distinct from “good.” |

## 4. §4 — verifier, constraints and dates

| Finding / document lines | Result, evidence and required correction |
|---|---|
| L614–620: name constraints enforced and budgeted | **PASS** for supported name forms in P16/P17: anchor/path constraints are evaluated; comparison exhaustion returns `MaximumNameConstraintComparisonsExceeded`. **FAIL** on “v1 embedded constraints”: v1 certificates have no extensions. `anchor_from_trusted_cert` copies constraints from parsed v3 certificates; the v1 fallback sets `name_constraints: None`. Correct that sentence. |
| L625–640: eight built-in distrusted SPKIs; no date table | **PASS.** P17's `DISTRUSTED_SPKIS` has eight eMudhra SPKIs. It checks path certificates **and matching anchors**, returns `CertDistrusted`, and has no public per-anchor cutoff table. Preserve the distinction between static key distrust and issuance cutoffs. |
| L657–680, L741–749, L1304–1308: `PathBuilder::with_path_verification` in the intended version | **FAIL as a released/deployed API name, PASS as feasibility.** PM has that API; P16/P17 do not export `PathBuilder`. The released public API is `EndEntityCert::verify_for_usage(..., verify_path: Option<&dyn Fn(&VerifiedPath<'_>) -> Result<(), Error>>)`. The callback can reject an otherwise valid candidate and allow path search to continue. `VerifiedPath::anchor()` is available. Use that API without upgrading/forking just to obtain a renamed builder. |
| L677–680: leaf notBefore can come from original DER | **PASS, with work still required.** P17 `Cert.validity` is private; there is no public notBefore getter. Parse the supplied leaf DER with a bounded reviewed parser and capture the UTC value in the callback. The callback is callable from a custom rustls verifier; see executed proof below. This is not a proof that an unspecified “small reader” is correct. |
| L693–697, L727–729: Mozilla policy is inherently SPKI-keyed; “root can have several SPKIs” | **FAIL as asserted provenance.** M attaches attributes to certificate objects. B finds the exact built-in root certificate and its attribute. Static webpki key distrust does not prove that every per-root policy may be merged by key. The same key can appear in several certificates with the **same** SPKI. Correction: retain certificate identity, subject, purpose and constraints; explicitly define conservative handling for same-key aliases/cross-signs. Hash full canonical DER SubjectPublicKeyInfo, not inconsistently tagged bytes: P17 anchor SPKI bytes omit the outer sequence, whereas `spki_for_anchor` reconstructs it. |
| L719–726: GeneralizedTime-style example and cutoff crossing midnight invalidates an existing leaf | **FAIL.** `241130235959Z` is a two-digit-year UTCTime encoding. Compare parsed UTC instants. An issuance cutoff compares **leaf notBefore to policy cutoff**, not current time to cutoff. A pre-cutoff leaf does not become disallowed merely because midnight passes. Correction: apply issuance policy on each verification; use current time separately for chain validity, store expiry and applicable policy-effective dates. |

The no-fork feasibility test **passed** using the actual fixture certificate
(`notBefore=2026-05-30T23:33:19Z`, independently decoded with OpenSSL). A host program
called the released API against its real ECDSA-signed chain with cutoff values one
second before, equal to, and one second after that issuance time. Outcomes were
reject, accept, accept; the callback ran three times and saw the expected anchor.
It used a captured independently decoded timestamp; it did **not** claim to test a
production DER validity parser, alias policy or alternative-path handling.

The critical call, compiled and executed for both P16 and P17, was:

```rust
let policy = |path: &webpki::VerifiedPath<'_>| {
    assert_eq!(path.anchor().subject_public_key_info,
               roots[0].subject_public_key_info);
    if leaf_not_before > cutoff {
        Err(webpki::Error::CertDistrusted)
    } else {
        Ok(())
    }
};
let result = ee.verify_for_usage(
    &[webpki::ring::ECDSA_P256_SHA256], &roots, &[], now,
    webpki::KeyUsage::server_auth(), None, Some(&policy),
);
```

This used ring on the **host solely as an independent signature-checking backend**;
it neither selects a new target provider nor changes repository dependencies.

## 5. §5 — owner's control and capability fit

| Finding / document lines | Result, evidence and required correction |
|---|---|
| L769–799: base / owner / local distrust separation; roots outside vault | **PASS as design.** Public trust material needs integrity/authority, not the vault's secret-handling API. `docs/ADR-075-cap-bounded-password-vault.md:14–20,48–50` supports the stated boundary. Keep owner roots and local deny overrides across base-store updates. Protect the directory from ordinary file-write authority too. |
| L798–805, L909–914: Settings can simply hold a file/directory cap with READ/ADD/REMOVE rights | **FAIL as an account of the existing model.** `docs/THINK-2026-10-29-ot88-app-model.md:344,603–606` explicitly gives Settings **no directory cap**; `:565–580` routes structured changes through the WM. `userland/libneo/src/lib.rs:848` and `kernel/src/sched/file_cap_logic.rs` have file READ/WRITE/LOOKUP/etc., not certificate ADD/REMOVE semantics. Correction: a scoped trust-management service/channel, with the WM or broker retaining writable storage caps and checking each verb after trusted confirmation. Treat `TrustStoreCap` as a proposed service authority, not a kernel type already present or ordinary file derivation alone. No new kernel primitive is necessarily required, but that is an implementation design to prove. |
| L823–849: WM-owned confirmation and NAL1 logging | **PASS as a reusable boundary**, supported by `docs/THINK-2026-12-04-arthur-acts.md:595–643`. **FAIL if possession of a writable file cap is claimed to force confirmation.** A compromised holder could write directly. Correction: retain writes in the trusted service; bind confirmation to parsed DER hash, scope, purpose, operation and current generation; enforce the decision at commit. Existing NAL1 does not already implement these proposed event schemas. |
| L850–851, L876–878: no cached trusted decision beyond an open connection; next handshake reflects removal | **FAIL without an invalidation design.** R46/R47 client builders default to resumption; TLS tickets/PSKs can avoid a fresh certificate-verifier call. Reused configs/anchor sets can also stay stale. Correction: immutable per-handshake store generations; rebuild verifier/configs and invalidate resumption on relevant policy changes, or disable resumption initially. Define what happens to already-open connections. |
| L883–886: removing a compromised CA; expired private root automatically rejected | **PASS** that removing the only trusted anchor can retire its whole hierarchy. **FAIL** that webpki automatically applies the root certificate's validity. P17 anchor extraction discards root validity; trust anchors are validation inputs, not ordinary path certificates. Correction: define and explicitly enforce owner-root expiry policy if desired; leaf/intermediate expiry alone does not implement it. Revoking one private leaf without retiring its CA is a different case. |
| L871–872: all root-list read access is nonsensitive | **FAIL as an absolute.** Public vendor roots are public; private CA names, local distrusts, connection explanations and audit records can reveal home/enterprise topology and browsing. Correction: distinguish public base metadata from owner state/connection history and grant READ accordingly. |

## 6. §6 — ladder and cost

**PASS** at L931–937 and the cycle/gate columns: the units are dependencies,
iteration cycles, verification gates and uncertainty, not calendar labour estimates.
No elapsed-human-time estimate needs translating.

**FAIL** on these specifics:

- **L946–956:** the generator's uncertainty is not low until policy completeness and
  provenance/licensing are resolved. Correction: make the missing applied constraint
  and current-source reconciliation the first host discriminator; attach independent
  source hashes and a field-by-field oracle rather than only parser round trips.
- **L962–966:** a real public host in the QEMU fixture violates `CLAUDE.md:527–540`
  (no live-internet gate dependency); fixed-time minimal TLS is not production-safe.
  Correction: captured/static certificate-chain fixtures and a local TLS peer for CI;
  a live-host probe is separate evidence. Do not enable production public TLS until
  clock, cutoffs, constraints, purpose filtering and hostname/signature checks land.
- **L983–991, L1002, L1018, L1053, L1070, L1083–1091:** the claimed dependency depths
  are not the declared longest paths, and “3 independent of 4” contradicts the claimed
  critical chain `3 -> 4`. Rung 2 depends on rung 1 in one paragraph but is assigned
  depth 1 in the table; rung 6 depends on rung 3 but is assigned the same depth.
  Correction: draw one acyclic prerequisite graph, state which prerequisites are
  integration-only, then compute depth as `1 + max(prerequisite depth)` (roots 0).
  Clock work can start independently; owner UI need not wait for signed updates.
- **L1065–1074:** a list checked “before the handshake” cannot generally know the
  verified chain yet. Correction: receive the peer chain, build a candidate, check
  policy in the verification callback, then authenticate the handshake. Include list
  freshness, issuer identity and alternate-path cases in the gate.

The proposed cycle numbers are estimates, not verified measurements. Keep that
label. The research's host/QEMU/hardware distinctions are useful; hardware proof
remains necessary before claiming a trusted clock works on the target.

## 7. §7 — validation clock

| Finding / document lines | Result, evidence and required correction |
|---|---|
| L1108–1120: both fixed clocks, name/value disagreement | **PASS.** Both named files contain `1_780_185_600`; independent epoch conversion yields **2026-05-31T00:00:00Z**. Both production helpers still instantiate FixedTime on reviewed main. |
| L1134–1145, L1223–1228: `None` becomes `FailedToGetCurrentTime` and aborts | **PASS for full client certificate handshakes.** R46 `client/client_conn.rs:471–475`, `client/tls13.rs:1187` and `client/tls12.rs:880` propagate that exact error. Executed in-memory client/server handshakes with a `TimeProvider` returning None failed with that variant for both TLS 1.2 and 1.3, on R46 and R47. No build-time fallback is justified. |
| L1151–1170: RTC seed, offset, status, write-once and errors | **PASS with feature correction.** `kernel/src/arch/x86_64/rtc.rs:53–110`, `rtc_logic.rs:257–275` and `syscall.rs:8546–8585` implement the behavior. Confirm requires **both `rtc-offset` and `atrium-compositor-g1`**, not just rtc-offset; otherwise it is ENOSYS. Status depends on rtc-offset. No seed yields EAGAIN; repeated confirm EALREADY; range EINVAL; missing authority EPERM. `userland/libneo/src/lib.rs:2519–2536` exposes both wrappers. Read status before realtime, as the release/acquire publication contract requires. |
| L1172–1189: who confirms, fallback reading, no network time | **PASS as present code**, not merely a THINK: `userland/neo-init/src/desktop_session.rs:10490–10538` resolves persisted zone/RTC settings; `:10667–10716` handles explicit setup confirmation. `realtime_base_ns` is zero on fallback and realtime adds monotonic. Exact source/file search found no implemented network time client; terminal `NTP1` is unrelated. |
| L1196–1209, L1263–1268: invalid RTC and no absolute setter | **PASS for this ABI.** Confirmation refuses an unseeded RTC; the offset is bounded to ±86400 seconds and is not an absolute set-time operation. A seeded, wrong-year RTC can still be marked confirmed, so plausibility policy remains necessary. Headless confirmation would require a deliberately provisioned authority/path; current authority is not a general “any owner process” permission. |
| L1214–1216, L1239–1243: owner's manual confirmation is always the trust source | **FAIL as literal existing behavior.** The WM can automatically confirm persisted settings at startup. The bit confirms UTC interpretation, not independent clock accuracy, authentication or a fresh human review. Correction: label this trust assumption, distinguish setup preview from automatic reuse, and test wrong-but-plausible RTC values. |
| L1227–1228: UI can already show a dedicated “set clock” error | **FAIL if read as built behavior.** Current TLS adapters collapse several rustls errors into generic wrappers; there is no demonstrated dedicated UI mapping. Correction: carry an explicit clock-untrusted result through both helpers/broker protocol and test the UI. Keep fixed-time availability test-only and make that cfg fail production checks. |

A cold client with no clock cannot reuse a stored ticket in these rustls versions:
`client/hs.rs` checks time before accepting a cached session and otherwise falls
back to a full handshake, which then fails. This does **not** eliminate the policy
invalidation requirement when time is available and roots change (§5).

## 8. §8 — recommendation, falsifiers and missing build contract

**FAIL as written at L1290–1333 and L1410–1421.** Keep the general architecture,
but replace the assertions that a standalone certdata generator is complete and
that unreleased API names describe today's target stack. The corrected immediate
sequence is: establish maintained, pinned, licensed **data plus external policy**;
implement a complete bounded verifier using the released callback and reviewed
validity parsing; require confirmed/plausible realtime; integrate both TLS callers;
then enable public roots. Store expiry/owner management/update recovery are product
contracts to specify, not properties conferred by a root bundle.

| Falsifier / document lines | Check and correction |
|---|---|
| 1, L1339–1344: missing applied constraint would disprove MPL-only completeness | **Already triggered:** Kamu SM's `*.tr` is absent from M's DER and present in C/D. Treat the result as a present blocker, not a future uncertainty. The test must compare metadata against the same source epoch and include non-DER restrictions, not just certificate sets. |
| 2, L1346–1351: date callback may need a fork | **Feasibility passes:** executed released API proof above. Correct the method name. Still require bounded validity parsing, equality/±1-second tests, alternate valid paths, same-key aliases and malformed DER; the spike is not a production verifier. |
| 3, L1353–1357: target RTC/confirmation | **Real hardware test.** Status and confirm must be read on the target with feature/authority evidence; host success cannot establish it. Include invalid/unseeded RTC, missing compositor authority, ENOSYS and wrong-but-plausible time. No hardware claim made here. |
| 4, L1359–1363: old store and recovery | **Real availability/usability test**, but inability to refresh is not evidence that accepting known-bad chains is safe. Specify an offline signed refresh and an explicit, scoped, auditable expiry override; it must not silently disable identity/signature/date checks. |
| 5, L1365–1368: signing/admission unavailable | **Real dependency check.** OT-129 2b is a dependency, not proof that key rotation, protected rollback state or recovery exist. Specify them and test forged/truncated/replayed store files and key rotation. |
| 6, L1370–1373: needed site is distrusted | **Not a correctness falsifier by itself.** A correct policy may reject it. Replace the mutable real-site oracle with a deterministic chain requiring an explicitly distrusted key/cutoff, plus an owner-flow usability test if an exception is product policy. |
| 7, L1375–1378: private-root flow | **Real usability/security test.** Observe scoped import and removal; also test a compromised Settings client cannot skip or replace the confirmed DER/scope. |
| 8, L1380–1383: removed roots absent from top-site chains means year-old store is safe | **FAIL as security falsifier.** An attacker can mint a victim certificate under a compromised still-trusted CA even if honest top sites never use that CA. The 14/19 list counts are not a prevalence measurement. Correction: show stale policy accepts a malicious but validly signed fixture chain while current policy rejects it; assess compatibility separately. |
| 9, L1385–1388: confirm write-once | **Already established in code**, not an unknown: another successful confirm is EALREADY. Test recovery/UI preview explicitly. Never silently reinterpret a confirmed realtime basis after only a display-zone change. |

### Additional requirements before a trust-store build

These are build-contract additions, not implementation work performed in this relay.

1. **Complete source manifest and policy provenance.** Pin the maintained NSS/Firefox
   release, raw file hash, external constraints, incident/block policy and generator
   version. Pin the evaluation date rather than using the build host's clock.
   Reconcile certificate hashes/purposes/dates across snapshots; unknown fields or
   constraints must stop generation. Preserve full-second cutoff values. Resolve
   licensing for each copied input and ship notices/source obligations; generated
   format conversion does not erase the input's terms.
2. **A bounded format and parser contract.** Fix byte order, lengths, maximum roots,
   maximum certificate/constraint bytes, duplicate/alias merge policy, purpose masks,
   unknown versions, integer overflows and canonical signature coverage. Parse both
   X.509 time encodings, including the UTCTime century rule. Use independent byte
   oracles and malformed-input tests. Bound allocations and path/policy comparisons
   for hostile peer chains and owner imports.
3. **A complete custom verifier.** Chain validation and cutoff checking are not the
   whole rustls trait. Check the requested DNS/IP identity, serverAuth usage,
   algorithm policy and TLS 1.2/1.3 handshake signatures, including
   `verify_tls12_signature`, `verify_tls13_signature` and advertised signature schemes.
   Call the real cryptographic helpers; never return success assertions alone. A DNS
   permitted subtree is not automatically an exact-host allow-list or an IP-address
   restriction: specify/enforce private-root scope semantics and test apex,
   descendants, unrelated SANs, IP SANs, excluded constraints and unsupported names.
4. **Consistent trust snapshots and cache invalidation.** Apply base+owner+deny policy
   coherently per handshake; a local deny must not be bypassed by reimporting the same
   identity through another source. Define alias/cross-sign precedence explicitly.
   Version/invalidate reusable configs, session tickets/PSKs and explanation caches.
   Decide whether in-flight handshakes/open connections continue after removal.
5. **Atomic signed updates and rollback recovery.** Authenticate every load, including
   disk state after restart. Persist a last-accepted version/epoch under the proper
   authority; bound epochs to authorized key transitions; recover from torn writes
   without trusting an attacker-selected old copy. State limits under whole-disk
   restore and image rollback. Include offline update/import when TLS/store expiry
   blocks network refresh, signing-key rotation/revocation and recovery. Signatures
   prove origin, not freshness after compromised signing authority or frozen updates.
6. **Clock/freshness policy and clear errors.** State plausibility bounds, RTC trust,
   missing-feature behavior, absolute-time repair and suspend/drift implications;
   distinguish clock-untrusted, store-stale, unknown issuer, cutoff, scope and revoked.
   Define warning/refusal thresholds and who can override which failure, with a
   durable log. Expiry alone cannot convey an emergency distrust learned after build.
7. **Hermetic gate and negative cases.** Use local peers/pinned chains; test both
   libneo and fetch-broker, full and resumed TLS, both protocol versions where enabled,
   exact cutoff boundaries, owner root expiry policy, missing CRLs/expired CRLs,
   wrong hostname, invalid handshake signature and trust-changing updates. Negative
   certificates must fail for the intended reason. A live website is supplemental
   field evidence, not a CI oracle.
8. **Explicit coverage statement.** A Mozilla-derived root store plus webpki is not
   Firefox's entire verifier: it does not automatically supply CT policy, the full
   dynamic incident/revocation feed or intermediate preloading. State which are
   deferred and the resulting acceptance gap. Root-removal dates, issuance cutoffs,
   certificate expiry and revocation are distinct policies.

## Reproduction and validation record

Raw inputs were stored under `/tmp/relay563` during this check; none are committed as
new vendored inputs. Snapshot hashes make changes to unversioned endpoints visible:

| Input | Bytes | SHA-256 |
|---|---:|---|
| M certdata | 1,403,601 | `579f336ace2e5717b8ecc06002ce0cce96f70623d188e1999c34b0f77696d3e9` |
| F certdata | 1,338,990 | `6d177e33ab54b338edfee24dc3868585833636716a320a725137ab4a15927292` |
| CCADB CSV | 459,315 | `af0661619a7263bd07eb7bfac6fd91d60e9b51ddb93afa121023fa73485a9c94` |
| Raw lifecycle wiki | 8,999 | `3b939f9d76c8e22b83bad74301358922194507b03437429e676583ac968607a5` |
| Raw additional-trust wiki | 8,312 | `4cf63203c5fb8aef744b8c8d148d4bc4cd43c2e37881b20ae03f9c16eed2b60d` |
| webpki-roots 1.0.12 archive | 200,391 | `7265c9301c16a8711c992c2d8da90ee77ef54b1ed51482d6dfeb00dc756b1297` |
| webpki-root-certs 1.0.12 archive | 137,381 | `293198dcebfb821155b5092ab94b5a82ff180eddd7241df3bd6e66a4ffd1a585` |

Counting method: split NSS objects at actual `^CKA_CLASS ` records; associate each
`CKA_LABEL`, `CKA_VALUE` and server-date attribute **within its own certificate
object**; decode only `MULTILINE_OCTAL` through its terminating `END`; count trusted
server attributes only in trust objects. Parse CCADB with a CSV reader (quoted
multiline PEM fields prohibit line counting), count each trust-bit category, and
select nonempty cutoff/constraint fields. Count the generated `TrustAnchor {` /
`CertificateDer::from_slice` entries in each unpacked release `src/lib.rs`. Count
64-hex hashes within each named lifecycle section, excluding the other year.

Host spikes: `/tmp/relay563/spike16` and `/tmp/relay563/spike17`, target output
in `/tmp/relay563/spike-target`. Run `cargo run --manifest-path
/tmp/relay563/spike16/Cargo.toml --target-dir /tmp/relay563/spike-target --quiet`
and the corresponding spike17 command. Each temporary manifest patches crates.io
webpki to the pinned local version so rustls uses the same version being tested. It used the repository's real phase4 DER root,
leaf and PKCS#8 fixture, real ECDSA verification, and an in-memory rustls peer.
Ran the proof with fetch-broker's **R46/P16** pair and root-workspace's **R47/P17**
pair; each printed:

```text
PASS: TLSv1_3 full handshake fails with FailedToGetCurrentTime
PASS: TLSv1_2 full handshake fails with FailedToGetCurrentTime
PASS: released verify_for_usage callback rejects after cutoff, accepts equality/before; three callbacks
```

Limitations: no target clock/hardware boot, no production parser implementation,
no live-site acceptance claim, and no completed multi-year event census. Those gaps
are explicitly failed or deferred above, not reported as verified. No changes to
the findings or code/dependencies; this RETURN is the only intended tracked change.
Per relay 563, **no close-gate run and no disk reclaim**.
