<!-- SPDX-License-Identifier: CC-BY-4.0 -->

> **Read with its fact-check (2026-12-05).** Relay 563 (`Plans/RETURN-2026-12-05-trust-store-factcheck-atlas.md`) found
> that `certdata.txt` alone is not a complete policy source (some applied constraints exist only in CCADB data, which
> is CDLA-Permissive-2.0), that the snapshot used is archived, and several counts and API claims are wrong. The
> architecture stands; the fact-check's corrections and its §8 list win. Any trust-store build cites both.
# The public trust store, and how it stays current

**Status:** all 8 sections delivered.

**Scope:** research only, per relay 559. This document answers what root list
LogansOS should carry, how it stays current without an update service, what
revocation can be enforced, how distrust and partial trust are carried, who may
change the store, what the ladder is, and what the validation clock must be. No code
and no dependency changes are made here.

**Claim marks:** [S] was read verbatim in a primary source during this dispatch (the
raw `certdata.txt`, a crate's own source or README, a policy document, or a provider
page); [SM] is indirect; [U] is unverified. Counts are computed from the raw files
with the commands shown, not taken from a summary.

## 0. Method

The store question has three layers, and they are answered separately:

1. **The data**: which certificates are trusted, for what purpose, and with what
   restrictions. Mozilla's `certdata.txt` is the primary source; the Rust crates are
   derived views of it or of the CCADB report.
2. **The packaging**: a crate compiles the data in; an OS image ships it; a platform
   store exposes it through an API. The licence of the *data* and the licence of the
   *code* are different questions and are recorded separately.
3. **The lifecycle**: a root list is a snapshot. The security-relevant facts are the
   changes after the snapshot: a root added, a trust bit removed, a distrust-after
   date reached, a name constraint applied.

The dispatch's byte-oracle rule applies: exact counts and bytes come from files
fetched with `curl` or `git`, never from a summarizing fetch. [S: CLAUDE.md, the
byte-oracle and prior-art rules]

## 1. Which root list

### 1.0 What a root store contains, and why a list is not enough

A TLS root store is not just a set of certificates. For each root it carries, at
least four things matter:

- **the certificate** (or the public key and subject, which is all path validation
  needs);
- **the trust bits**: whether it may issue for TLS server authentication, for
  S/MIME, for code signing, or some combination;
- **a distrust-after date**, if the root is being retired: certificates issued
  *before* the date remain valid, certificates issued after it are not trusted;
- **name constraints**, if the root may only issue for a namespace (a government CA
  constrained to a country, for example).

A plain list of DER certificates carries the first and loses the other three. That
distinction is the centre of this section. [S: Mozilla's own explanation of the
`Distrust After` capability, `wiki.mozilla.org/CA/Additional_Trust_Changes`]

### 1.1 Mozilla's store: `certdata.txt`

Mozilla's authoritative store is
`security/nss/lib/ckfw/builtins/certdata.txt`, consumed by NSS and therefore by
Firefox and Thunderbird. It is a text object database, not a PEM bundle, and its
first lines carry the MPL-2.0 notice:

```
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. ...
```

[S: `certdata.txt`, header]

**What it contains, counted from the raw file.** Fetched on 2026-12-05 from
`mozilla/gecko-dev`; the file last changed at commit `bc977a80f4` (2025-07-07):

| Measure | Count |
|---|---|
| Certificate objects (`CKO_CERTIFICATE`) | 176 |
| Trust objects (`CKO_NSS_TRUST`) | 176 |
| Trusted for TLS server auth (`CKT_NSS_TRUSTED_DELEGATOR`) | 143 |
| Server distrust-after attributes present | 174 |
| ...of which a real date (`MULTILINE_OCTAL`) | 10 |
| ...of which `CK_BBOOL CK_FALSE` (no date) | 164 |

The ten real distrust-after dates, decoded from the octal ASCII strings, are:

```
241130235959Z  GlobalSign Root CA
241130235959Z  Baltimore CyberTrust Root
250415235959Z  Certigna
241130235959Z  Starfield Services Root Certificate Authority - G2
241130235959Z  AffirmTrust Commercial
241130235959Z  AffirmTrust Networking
241130235959Z  AffirmTrust Premium
241130235959Z  IdenTrust Public Sector Root CA 1
241130235959Z  Entrust Root Certification Authority - G2
240630000000Z  GlobalSign Root E46
```

[S: `certdata.txt` @ `bc977a80f4`, parsed with a line scan of the
`CKA_NSS_SERVER_DISTRUST_AFTER` values]

**What the dates mean.** A distrust-after date is not a root-removal date. It says:
end-entity certificates whose *Valid-From* date is later than the specified date are
not trusted, while certificates issued earlier continue to be trusted until they
expire. The root stays in the store so old certificates can still validate. [S:
`wiki.mozilla.org/CA/Additional_Trust_Changes`]

That is why a plain list is unsafe in both directions: drop the root and old
certificates break; keep it without the date and new certificates from a retiring CA
are wrongly accepted.

**Name constraints are in the store too.** Mozilla applies constraints to specific
roots (the documented example is a government CA constrained to `*.tr.`), and the
CCADB report carries them in a `Mozilla Applied Constraints` column. A consumer that
reads only DER bytes loses the constraint. [S: the trust-change page's Kamu SM
entry; the CCADB column is read by the generator in 1.2]

**Update cadence.** The file lives in NSS and moves when NSS moves: a root change is
an NSS check-in, then a Firefox/Thunderbird release. Mozilla also publishes a
separate lifecycle schedule (section 2), which is a policy timetable rather than the
file's own history. [S: the `certdata.txt` provenance; `mozilla/pkipolicy`,
`rootstore/policy.md` section 7.4]

### 1.2 `webpki-roots` and `webpki-root-certs`

These are the Rust ecosystem's compiled-in copies of Mozilla's data.

| Property | `webpki-roots` | `webpki-root-certs` |
|---|---|---|
| Version | 1.0.12 | 1.0.12 |
| What it carries | `TrustAnchor` values (public key + subject) for TLS | the full self-signed X.509 certificates |
| Anchor count (from `src/lib.rs`) | 114 | 114 (same set) |
| Data licence | CDLA-Permissive-2.0 | CDLA-Permissive-2.0 |
| Code licence | MIT / Apache-2.0 (workspace tooling) | MIT / Apache-2.0 |
| Last release | 2026-11-10 | 2026-11-10 |
| Last commit | `7c51952479` (2026-11-25) | same repository |

[S: crates.io metadata; `webpki-roots/README.md`; `webpki-roots/src/lib.rs`;
`webpki-roots/Cargo.toml`; GitHub commit `7c51952479`]

**How the data is built.** The `webpki-ccadb` generator fetches the CCADB
`IncludedCACertificateReportPEMCSV` report and filters it:

- a root is included only if its `Trust Bits` include **Websites** (TLS);
- if it has a `Distrust for TLS After Date`, it is included only while
  `now < distrust_after + 398 days` (a grace period for certificates already
  issued);
- a fingerprint denylist (`EXCLUDED_FINGERPRINTS`) removes specific roots;
- the CCADB `Mozilla Applied Constraints` column is encoded into the emitted
  `TrustAnchor` as an X.509 name-constraints extension.

[S: `webpki-ccadb/src/lib.rs`, `trusted_for_tls()`, `mozilla_applied_constraints()`]

**The consequence that matters for an OS.** The distrust-after decision is made
**at generation time, using the build machine's clock**, and the anchor that ships
does not carry the date. A crate released in, say, November 2026 embeds the decision
"this root is still within its grace period" and keeps trusting it until the crate is
rebuilt. `webpki-roots` says so itself in its README: it is "suitable for use in
applications that can always be recompiled and instantly deployed," and for deployed
end-user software it points at `rustls-platform-verifier` instead. [S:
`webpki-roots/README.md`]

The anchor count also differs from Mozilla's 143 server-auth roots: 114 is what
survives the Websites filter, the 398-day grace, and the denylist. That is expected,
not an error, and it means `webpki-roots` is not a byte-for-byte copy of
`certdata.txt`. [S: counts in 1.1 and the generator's filter]

**The licence is the second consequence.** The *data* is CDLA-Permissive-2.0, a
permissive data licence, and the *tooling* is MIT/Apache-2.0. The project's vendoring
allow-list names MIT, Apache-2.0, BSD, zlib, ISC, MPL-2.0, Unicode-3.0, 0BSD and
CC0/Unlicense; **CDLA-Permissive-2.0 is not on it.** So shipping `webpki-roots`
verbatim needs either a PL decision to add that licence to the allow-list, or a
different derivation path. Deriving the anchors from `certdata.txt` (MPL-2.0) with
our own generator stays inside the allow-list, and it also lets us keep the trust
bits, dates, and constraints. [S: CLAUDE.md's vendoring list; the crate's README
licence section]

### 1.3 The platform option: `rustls-native-certs` and `rustls-platform-verifier`

`rustls-native-certs` loads the host's platform store (the OpenSSL/Debian style
directories on Unix, the platform APIs elsewhere). `rustls-platform-verifier` goes
further and delegates verification to the OS: it says it uses "the operating
system's certificate facilities," takes OS CA constraints into account, and supports
"revocation via verifying validity via OCSP and CRLs." Its documented platforms are
Windows, macOS 10.14+, iOS and Android; on operating systems without those facilities
it falls back to `webpki` and/or `rustls-native-certs`. [S:
`docs.rs/rustls-platform-verifier/0.7.1` crate documentation]

| Property | `rustls-native-certs` | `rustls-platform-verifier` |
|---|---|---|
| Version | 0.8.5 | 0.7.1 |
| Licence (code) | Apache-2.0 OR ISC OR MIT | MIT OR Apache-2.0 |
| Last release | 2026-10-13 | 2026-09-24 |
| Last commit | `43b49578c7` (2026-11-25) | `0c2b41714a` (2026-12-03) |

[S: crates.io metadata; GitHub commits]

**For LogansOS this is not a solution, and the reason is structural.** The platform
verifier is a *client of an OS trust service*. LogansOS **is** the OS: on the
LogansOS target there is no Windows CryptoAPI, no Apple Security.framework, no
Android TrustManager, and no Debian `ca-certificates` directory unless we create
one. The crate's own fallback for "operating systems that don't have these" is
`webpki` plus `rustls-native-certs`, which is the compiled-in-store problem again.
So the platform path only helps if the OS gains a platform trust service, or if the
software runs on another OS. [S: the crate's platform list and fallback statement]

### 1.4 Other platform stores, in brief

- **Windows** keeps the Microsoft Trusted Root Program store, updated through Windows
  Update; applications call CryptoAPI. The store's contents and the update channel
  are Microsoft's, and they are not a file we can ship.
- **Apple** keeps the system and keychain roots, updated with the OS; verifiers call
  Security.framework.
- **Linux distributions** ship `ca-certificates`, usually derived from Mozilla's
  store and updated by the package manager; the set differs by distribution.
- **Android** has a system store plus updatable components, so roots can move without
  a full OS release.

[SM: these are OS-managed stores; the platform-verifier documentation confirms the
first three as platform facilities, and the per-distribution contents were not
measured here]

The common thread: every one of them has a *channel* that updates the store
independently of the application. That channel is exactly what LogansOS does not have
yet, and it is the subject of section 2.

### 1.5 What a plain DER list loses

Summarizing the four omitted properties:

| Property | In `certdata.txt` | In `webpki-roots` | In a plain DER bundle |
|---|---|---|---|
| Certificate / key | yes | yes | yes |
| TLS-only trust bit | yes (143 of 176) | filtered at generation | no |
| Distrust-after date | yes (10 real dates) | applied at generation, not shipped | no |
| Name constraints | yes (CCADB column) | encoded into the anchor | usually no |

The second and third rows are the security-relevant ones. A plain bundle that
includes all 176 certificates trusts 33 roots for TLS that Mozilla does not, and it
keeps trusting new certificates from the ten roots with a passed distrust date. [S:
counts in 1.1; the generator's filter in 1.2]

### 1.6 What this means for the choice

Three viable paths, in order of fit:

1. **Derive from `certdata.txt` ourselves (MPL-2.0).** Keep the trust bits, the
   distrust-after dates, and the name constraints in a small store format; generate
   the anchors at build time from a pinned `certdata.txt` commit. This is the only
   path that fits the current licence allow-list and keeps all four properties. It
   costs a generator (a few hundred lines) and a store format.
2. **Ship `webpki-roots` (CDLA-Permissive-2.0).** Smallest build, but it needs a PL
   allow-list decision, it loses the per-anchor dates (they are baked in at crate
   release), and it cannot carry new roots without a new crate release.
3. **Build a platform trust service of our own** and call it through a
   platform-verifier-shaped API. This is the long-run shape if other software is to
   share the store, but it is more than a root list.

The recommendation in section 8 follows path 1, with path 2 as the fallback if the
generator is deemed too much for the first rung.

### 1.7 Sources for this section

- Mozilla `certdata.txt` (MPL-2.0), pinned at `bc977a80f4`:
  `https://raw.githubusercontent.com/mozilla/gecko-dev/master/security/nss/lib/ckfw/builtins/certdata.txt`
- Mozilla Root Store Policy: `https://raw.githubusercontent.com/mozilla/pkipolicy/master/rootstore/policy.md`
- Mozilla additional trust changes (distrust-after semantics, name constraints):
  `https://wiki.mozilla.org/CA/Additional_Trust_Changes`
- `webpki-roots` README, `Cargo.toml`, `src/lib.rs`, generator:
  `https://github.com/rustls/webpki-roots`
- `rustls-native-certs`: `https://github.com/rustls/rustls-native-certs`
- `rustls-platform-verifier`:
  `https://docs.rs/rustls-platform-verifier/0.7.1/rustls_platform_verifier/`
- crates.io metadata: `https://crates.io/api/v1/crates/<name>`

## 2. Keeping it current without an updater

### 2.0 The problem, stated precisely

An OS image carries a snapshot of the store. The snapshot is correct on the day it is
built and decays in two directions:

- **It misses a root that was added**, so sites chaining to it fail with "unknown
  issuer" even though the OS is otherwise fine.
- **It keeps a root that Mozilla has distrusted or is retiring**, so certificates
  that Mozilla would reject are accepted. This is the security direction, and it is
  silent.

The second direction is the reason a build-time list with no lifecycle plan is not
enough, even if the image is rebuilt often.

### 2.1 How often the store changes

Three different snapshots, counted separately because they answer different
questions:

| Source and date | Roots / certificates | TLS-trusted | TLS distrust-after dates |
|---|---|---|---|
| `certdata.txt` @ `bc977a80f4` (2025-07-07) | 176 certificates | 143 | 10 |
| CCADB `IncludedCACertificateReportPEMCSV` (fetched 2026-12-05) | 167 rows | 112 (82 websites-only + 30 both) | 7 |
| `webpki-roots` 1.0.12 (2026-11-10) | 114 anchors | 114 | applied at build time, not carried |

[S: the parsed files; the counts and the distrust dates are in section 1.1 and were
recomputed for this section]

The CCADB report's trust-bit split is itself a lifecycle signal: 82 roots are
websites-only, 53 are email-only, 30 still carry both, and 2 have all trust bits
turned off. Mozilla's policy says roots added after 2025-03-15 are trusted for one
purpose only, and existing dual-purpose roots must transition by 2028-12-31. [S:
CCADB report; `rootstore/policy.md` section 7.5]

**Scheduled removals are the dominant source of change, not incidents.** Mozilla's
lifecycle policy removes the websites trust bit when a root's key material is more
than 15 years old, on a published schedule:

| Key material created | Websites trust bit removed |
|---|---|
| Before 2006 | 2025-04-15 |
| 2006-2007 | 2026-04-15 |
| 2008-2009 | 2027-04-15 |
| 2010-2011 | 2028-04-15 |
| 2012 to 2014-04-14 | 2029-04-15 |
| 2014-04-15 onward | 15 years from creation |

[S: `wiki.mozilla.org/CA/Root_CA_Lifecycles`, transition schedule]

The page's own removal lists name **14 roots** for 2026-04-15 and **19 roots** for
2027-04-15 (counted from the 64-hex hashes in each section of the wiki source). Those
are scheduled events that any image older than the date gets wrong. [S:
`CA/Root_CA_Lifecycles?action=raw`]

On top of the schedule there are incident-driven changes. Mozilla's own trust-change
record documents the Symantec distrust (2018), the removal of ten Symantec/GeoTrust/
Thawte roots from NSS 3.60 (2020), and the distrust-after mechanism introduced in
2020. The current `certdata.txt` carries ten real distrust-after dates, seven of them
2024-11-30, and the CCADB report has dates at 2024-11-19, 2024-11-30, 2026-04-15,
2026-08-06 and 2026-11-16. [S: `CA/Additional_Trust_Changes`; the parsed date lists]

**What a one-year-old image looks like.** If the image is from mid-2026 and the
current date is late 2026, it already misses the 2026-04-15 removals (14 roots) and
the 2026-08-06 and 2026-11-16 distrust dates (one root each), and it may miss roots
added during the year. If it is from before April 2026, it is worse. The failure is
asymmetric: newly added roots produce visible connection failures, while the retained
distrusted roots produce silent acceptance, which is the one that matters. [S: counts
above; the asymmetry is [SM]]

### 2.2 The two failure directions, and why "rebuild the image" is not a plan

Rebuilding the image on every release is the simplest answer, and it is what many
small distributions do. It has three limits:

1. **The release cadence is not the store's cadence.** A root can be distrusted
   between releases; waiting for the next image leaves a window measured in the
   release interval, not in days.
2. **The image is not always reflashed.** An installed OS can run for a long time
   without a reinstall; a store pinned to the image is pinned to the install date.
3. **There is no signal.** Nothing in the OS says "my store is old"; the failure
   appears as a site that will not load, or as a site that loads when it should not.

So the design needs a way to move the store independently of the image, and a way to
notice when it has not moved.

### 2.3 The options

**A. Rebuild-only.** The store is a build input; a new image carries a new store.
Cost: nothing new. Weakness: the three limits above; it is a fallback, not a plan.

**B. A signed store file, updated separately.** The store becomes a data file with a
detached (or attached) signature, a version, and a validity window. The OS verifies
the signature against a key pinned in the image, checks the version is newer than the
one it has (rollback protection), and installs it. The file can arrive over the
network from an update service, or by side-loading from removable media. The
signature scheme is the one OT-129 is already choosing for signed admission
(ML-DSA-87 for our own signatures); the store is a natural first consumer. [S:
`Plans/DECISION-2026-12-04-ot129-post-quantum.md`, the signed-admission decision]

This is the TUF-shaped answer. TUF's threat model names rollback, freeze,
mix-and-match and arbitrary-installation attacks, and its defence is signed metadata
with version numbers and expiration dates; a store file with a monotone version and a
`not_after` is the same idea in miniature. [S: `theupdateframework.io/docs/security/`]

**C. An expiry date on the store.** The store carries the date it was built (or the
date by which it should be replaced). After that date, the OS refuses new TLS
connections (or warns, then refuses). This is the "notice" mechanism: it converts a
silent staleness into a visible one. It needs a trusted clock (section 7), and it
must not brick a machine whose owner cannot update it; a grace period and an override
are part of the design.

**D. A refusal mode for a store that is too old.** Distinct from C only in severity:
C warns, D refuses. The right shape is a ladder: fresh, aging (warn), stale (refuse
new connections, allow an owner override), expired (refuse, with the override
documented). The exact thresholds are a policy decision; the mechanism is the same.

**E. Do nothing and rely on the platform.** Not available: section 1.3 showed there
is no platform to rely on. It is listed only to close the option.

**The shape that fits this OS** is B plus C, with A as the bootstrap:

- the image ships a store with a build date and a version;
- a signed store file can replace it without an OS update;
- the store declares `not_after`; the OS warns at a soft threshold and refuses new
  connections at a hard one, with an owner override;
- the file lives in a system directory with a capability that only the update path
  (and the owner, via Settings) may write;
- every install is logged in the NAL1 action log with the file's version and hash.

### 2.4 What other systems do

- **Firefox and Chrome** do not depend on the OS store for their own trust decisions:
  they ship their own roots and update revocation data through a component channel.
  Chrome's CRLSets are the documented example: the list is generated from crawled
  CRLs, pushed by the component updater, and the browser says online OCSP/CRL checks
  are "not generally performed." [S: `chromium.org/Home/chromium-security/crlsets/`]
- **Linux distributions** ship `ca-certificates`, usually Mozilla-derived, and update
  it through the package manager; the set and cadence differ per distribution. [SM]
- **Android** has a system store plus updatable components, so roots can move without
  a full OS image. [SM]
- **Embedded and offline devices** commonly pin a store for the product's life and
  rely on firmware updates; the failure mode is a device that cannot reach a site
  whose chain changed. The Let's Encrypt DST Root CA X3 expiry in September 2021 is
  the best-known example: the root expired, and old Android devices survived only
  because a cross-sign had been arranged in advance. It is a reminder that expiry and
  distrust are different events, and that a store can keep an expired root. [S:
  `letsencrypt.org/docs/dst-root-ca-x3-expiration-september-2021/`]
- **Small Rust clients** commonly compile in `webpki-roots`, which the crate's own
  README says is for software that "can always be recompiled and instantly
  deployed" - the opposite of an installed OS. [S: `webpki-roots/README.md`]

### 2.5 What the store file should carry

If option B is taken, the file is not just a certificate bundle. It should carry:

- the root set, each entry with its trust bits (TLS / email / code signing);
- the distrust-after date per root, if any;
- the applied name constraints per root, if any;
- a store version (monotone integer) and an epoch (to survive a key rotation);
- `built_at` and `not_after` dates;
- a detached signature over all of the above, by a key pinned in the image;
- optionally, a hash of the previous store for a chain, which makes a rollback
  visible even if the version check is bypassed.

That is a small, versioned, signed data format. It is also exactly what the generator
in section 1.6 would emit, which is convenient: the build-time store and the updated
store share one format and one parser.

### 2.6 Sources for this section

- CCADB `IncludedCACertificateReportPEMCSV`:
  `https://ccadb.my.salesforce-sites.com/mozilla/IncludedCACertificateReportPEMCSV`
- Mozilla lifecycle schedule: `https://wiki.mozilla.org/CA/Root_CA_Lifecycles`
- Mozilla trust changes and distrust-after semantics:
  `https://wiki.mozilla.org/CA/Additional_Trust_Changes`
- Mozilla Root Store Policy: `https://raw.githubusercontent.com/mozilla/pkipolicy/master/rootstore/policy.md`
- Chrome CRLSets: `https://www.chromium.org/Home/chromium-security/crlsets/`
- TUF security model: `https://theupdateframework.io/docs/security/`
- Let's Encrypt DST Root CA X3 expiry:
  `https://letsencrypt.org/docs/dst-root-ca-x3-expiration-september-2021/`
- `webpki-roots` README: `https://github.com/rustls/webpki-roots`

## 3. Revocation: what rustls can enforce, what browsers do, what it costs

### 3.0 The problem

A trust store answers "is this certificate signed by a root I trust, with the right
name and dates?" It does not answer "has the issuer revoked this certificate since it
was issued?" Revocation is a separate channel, needed for key compromise and
misissuance. The channel has a cost and a privacy shape, and the browser ecosystem
has largely stopped using the live one.

### 3.1 The mechanisms

| Mechanism | What it is | Freshness | Who does the work |
|---|---|---|---|
| OCSP | online query to the CA for one certificate (RFC 6960) | per connection | client asks, CA answers |
| OCSP stapling | the server attaches a signed OCSP response to the handshake (RFC 6066 `status_request`) | server refreshes | server, client verifies |
| CRL | the CA publishes a signed list of revoked serials (RFC 5280) | until `nextUpdate` | client downloads and checks |
| CRLite | Mozilla's compressed filter of the whole WebPKI revocation set, pushed to Firefox | pushed updates | Mozilla builds it, client queries privately |
| OneCRL / intermediate preload | Mozilla's remote list of revoked or missing intermediates | pushed updates | Mozilla, client |
| Short-lived certificates | issue for days, not years, so revocation matters less | continuous | CA and subscriber |

**OCSP is being retired by the largest CA.** Let's Encrypt announced the end of OCSP
in December 2024 with a 2025 timeline: Must-Staple requests fail from 2025-01-30,
OCSP URLs are dropped from certificates and the extension fails from 2025-05-07, and
the responders turn off on 2025-08-06; revocation is served by CRLs only. [S:
`letsencrypt.org/2024/12/05/ending-ocsp/`]

**CRLite is what Firefox uses instead.** Mozilla's own description: "CRLite pushes
the full set of WebPKI certificate revocations to Firefox clients for private
querying. It replaces OCSP for most browser TLS connections." The data is built from
Certificate Transparency logs and CRLs, encoded with the Clubcard structure, and
published through Firefox Remote Settings. [S: `github.com/mozilla/crlite` README]

**Short-lived certificates are on a schedule.** The CA/Browser Forum Baseline
Requirements set the maximum subscriber certificate validity at 200 days from
2026-03-15, 100 days from 2027-03-15, and 47 days from 2029-03-15. [S:
`cabforum.org/working-groups/server/baseline-requirements/requirements/`, section
6.3.2 rows]

That schedule is the most important revocation fact in this document. A 47-day
certificate cannot stay compromised for long, and the revocation window shrinks with
it. It does not remove revocation: a key compromised on day one of a 47-day
certificate still needs to be reported, and a misissued certificate can be valid for
weeks.

### 3.2 What rustls supports, exactly

rustls is a CRL-only verifier, and the CRLs must be supplied by the application.

- `WebPkiServerVerifier::builder(...).with_crls(...)` takes DER CRLs; calling it
  again appends. There is no fetch: the application obtains the CRLs and passes them
  in. [S: `rustls/src/webpki/server_verifier.rs`, `with_crls`]
- The default revocation depth is the whole chain (`RevocationCheckDepth::Chain`);
  `only_check_end_entity_revocation()` narrows it to the leaf. [S: the same file,
  builder defaults]
- The default unknown-status policy is to deny (`UnknownStatusPolicy::Deny`);
  `allow_unknown_revocation_status()` relaxes it. So with CRLs configured, a
  certificate whose status is not covered fails closed by default. [S: the same
  file]
- CRL expiration is ignored by default (`ExpirationPolicy::Ignore`); the builder can
  enforce it. [S: the same file]
- **OCSP is not used.** The verifier reports `request_ocsp_response() -> false`, so
  it does not ask the server for a stapled response, and the default verifier does
  not validate one. The `ocsp_response` argument exists in the trait for
  implementations that want it. [S: `server_verifier.rs`, `request_ocsp_response`]

There is no CRLite, no OneCRL, no intermediate fetching, and no AIA chasing in
rustls. Those are application features.

### 3.3 What browsers actually enforce

- **Chrome**: "Online (i.e. OCSP and CRL) checks are not generally performed by
  Chrome." Its primary mechanism is CRLSets, a pushed list built from crawled CRLs,
  used mainly for emergency blocks; enterprise policy can turn online OCSP on. [S:
  `chromium.org/Home/chromium-security/crlsets/`]
- **Firefox**: CRLite for leaf revocation, OneCRL for intermediates, and Remote
  Settings for both; the CRLite project describes it as replacing OCSP for most
  connections. [S: the CRLite README]
- **Apple platforms**: the system verifier performs its own revocation checks; the
  details are platform-internal. [SM]

The pattern is consistent: the large clients do not ask the CA at connection time.
They ship or push precomputed revocation data, because live OCSP is slow, leaks the
user's browsing to the CA, and fails open when the responder is unreachable.

### 3.4 The costs, compared

| Mechanism | Data / network cost | Privacy | Failure mode | rustls support |
|---|---|---|---|---|
| OCSP (live) | one request per connection, added latency | CA learns the site being visited | soft-fail (most clients accept on error) | no |
| OCSP stapling | no extra client request; server cost | no leak to the CA at connection time | server must support and refresh | no |
| CRL | one download per CA, from KBs to MBs; refresh before `nextUpdate` | CA learns the fetch, not the site | stale CRL = wrong answer | yes, if supplied |
| CRLite | a pushed filter of the whole revocation set; no per-site query | private query | needs Mozilla's pipeline | no |
| OneCRL | small pushed list of intermediates | none per connection | only covers listed intermediates | no |
| Short-lived | no per-connection cost; more issuance and CT volume | none | a compromised key is live until expiry | n/a |

The exact size of a CRLite filter is not stated in the README and was not measured
here; the design point is that it is one pushed artifact rather than a per-site
query. [S for the mechanism; U for the byte size]

### 3.5 What is practical for LogansOS

Shipping a CRL for every root is not practical: the set is large, each CRL has its
own refresh schedule, and a stale copy is worse than none because it looks like a
check. Live OCSP is the wrong trade for a small OS: a network call per connection, a
privacy leak, and a soft-fail default. CRLite is the right shape but depends on
Mozilla's generation pipeline and a Remote Settings channel.

The honest ladder is therefore:

1. **No online revocation in the first rung.** State the residual risk: a revoked but
   unexpired certificate is accepted until it expires or the root is distrusted. With
   90-day certificates becoming 47-day certificates, the window is bounded. This is
   what most small clients do, and it is better to say it than to pretend otherwise.
2. **A small signed emergency list**, OneCRL-shaped: revoked intermediates and
   high-profile leaf serials, shipped and updated with the store file (section 2).
   rustls can enforce it as a CRL if the list is encoded as one, or as a small
   application-level denylist checked before the handshake.
3. **A CRLite-shaped filter** only if a revocation pipeline exists; that is a
   separate project, not a first rung.
4. **CRLs supplied per connection** only where the application knows the CA and can
   keep the CRL fresh; this is an option for a private CA, not for the public store.

The design rule: never claim "revocation checked" when only the store and expiry were
checked. The three are different properties.

### 3.6 Sources for this section

- RFC 6960 (OCSP): `https://www.rfc-editor.org/rfc/rfc6960.txt`
- RFC 6066 (TLS extensions, `status_request`): `https://www.rfc-editor.org/rfc/rfc6066.txt`
- RFC 5280 (CRL): `https://www.rfc-editor.org/rfc/rfc5280.txt`
- Let's Encrypt OCSP retirement: `https://letsencrypt.org/2024/12/05/ending-ocsp/`
- CRLite: `https://github.com/mozilla/crlite`
- Chrome CRLSets: `https://www.chromium.org/Home/chromium-security/crlsets/`
- CA/Browser Forum Baseline Requirements:
  `https://cabforum.org/working-groups/server/baseline-requirements/requirements/`
- rustls verifier source:
  `https://github.com/rustls/rustls/blob/main/rustls/src/webpki/server_verifier.rs`

## 4. Distrust and partial trust: carrying dates and constraints

### 4.0 The three things to carry

Section 1 separated four properties of a root entry. Three of them need code at
verification time, not just data at build time:

1. **A distrust-after date**: the root stays trusted for certificates issued before
   the date, and is not trusted for certificates issued after it.
2. **Name constraints**: the root (or an intermediate) may only issue for a namespace.
3. **A trust purpose**: the root is trusted for TLS, or for S/MIME, or both; a root
   without the TLS trust bit must not validate a TLS connection.

The fourth property (the certificate itself) is data. This section asks what the Rust
stack already does for the other three, and what has to be written.

### 4.1 What `rustls-webpki` already does

**Name constraints are enforced.** The path builder reads name constraints from the
trust anchor *and* from certificates in the path, and checks the subject names against
them; the work is budgeted with a `MaximumNameConstraintComparisonsExceeded` error, so
a hostile chain cannot make the check unbounded. A `TrustAnchor` carries an optional
`name_constraints` field, and `anchor_from_trusted_cert` copies a v1 certificate's
embedded constraints into it. [S: `webpki/src/verify_cert.rs`,
`check_signed_chain_name_constraints`; `webpki/src/trust_anchor.rs`]

That is a real positive: if our store carries Mozilla's applied constraints (section
1.2 showed the generator emits them), the validator enforces them with no extra code.

**There is a static distrusted-SPKI list.** `verify_cert.rs` defines
`const DISTRUSTED_SPKIS: &[&[u8]] = &[include_bytes!("data/distrusted/*.spki.der")]`
with eight SPKIs. Path building checks the end entity and the intermediates against
it and returns `Error::CertDistrusted`; the tests exercise both a distrusted
intermediate and a cross-sign that shares the SPKI. This is a *hardcoded* list, not a
date table, and it is not configurable by the caller. [S: `verify_cert.rs` lines
1045-1053; the `distrusted_spki` tests]

**Certificate validity is checked against the supplied `UnixTime`.** The caller passes
the time; webpki does not read a clock. That is the hook section 7 fills. [S:
`PathBuilder::build(end_entity, time)`]

**Distrust-after dates are not supported.** There is no per-anchor date field, no
"issued after" check, and no API to supply one. The static SPKI list is the only
distrust mechanism, and it is all-or-nothing. [S: the trust anchor and path builder
APIs]

### 4.2 What `rustls` and the platform verifier add

`rustls`'s `WebPkiServerVerifier` wraps webpki: it builds a path, checks the server
name, and optionally checks CRLs (section 3). It adds no date table and no policy
beyond that. [S: `rustls/src/webpki/server_verifier.rs`]

`rustls-platform-verifier` delegates the whole decision to the OS, so on Windows,
macOS, iOS and Android the platform's distrust dates, name constraints and revocation
apply. On LogansOS there is no platform to delegate to, so the crate falls back to
webpki and native certificate loading, which is the problem again. It is the right
answer for software running on those platforms, not for the OS itself. [S: the crate
documentation, section 1.3]

### 4.3 Carrying distrust-after into a rustls verifier

The webpki API has the exact hook this needs: `PathBuilder::with_path_verification`
takes a callback that runs after a path is built, and `VerifiedPath` exposes the
trust anchor (`anchor()`), the end entity (`end_entity()`), the intermediates
(`intermediate_certificates()`), and the issuer SPKI (`issuer_spki()`). The callback
can reject a path, and path building then tries other paths. [S:
`webpki/src/verify_cert.rs`, `with_path_verification`, `VerifiedPath`]

That gives three designs:

**A. A custom `ServerCertVerifier` over webpki, with a date callback (recommended).**
The verifier builds the path for the server-auth EKU at the current time, and the
callback:

1. reads the path's trust anchor (`path.anchor()`);
2. looks up the anchor's SPKI in a table of `(spki, distrust_after)` loaded from the
   store;
3. if the end entity's `notBefore` is later than the date, returns an error;
4. otherwise returns `Ok(())`, and webpki's own name-constraint and validity checks
   stand.

The end entity's `notBefore` is available from the DER the verifier already holds
(the `end_entity` argument of `verify_server_cert`), parsed with a small X.509 reader.
This design keeps one path builder and one policy table, and the table is data from
the store file.

**B. Pre-filter the roots at load.** Drop every anchor whose distrust date has passed.
This is one line and no callback, but it breaks certificates issued before the date:
they become "unknown issuer" because the root is gone. That is the failure mode
section 1.1 warned about, and it is not acceptable for a store that is supposed to
keep old sites working.

**C. Keep two stores.** A "current" store for new connections and an "archive" store
for old certificates, chosen by the certificate's notBefore. This is correct in
principle but doubles the state and the policy; it is what design A does with one
store and one table, so A dominates.

**What the date table is keyed on.** Not the subject name: the same CA can appear
under several roots and cross-signs, and the distrust decision is about the key. The
SPKI is the identity, which is also why webpki's static list is a list of SPKIs. The
store therefore maps `SHA-256(SPKI) -> distrust_after`. [S: the static list's shape;
the multiple-cross-sign test]

### 4.4 Carrying name constraints and purpose

Both are data problems with a verification consequence:

- **Name constraints** go into the `TrustAnchor.name_constraints` field, exactly as
  the CCADB generator does. For a private root, a constraint such as `home.arpa` or a
  single host name is the way to trust a home server without trusting it for the
  whole internet. [S: the generator's `mozilla_applied_constraints`; the trust-anchor
  field]
- **Purpose** is a filter at load: a root without the websites trust bit never enters
  the TLS store, even if it is in the same file for S/MIME. The CCADB split (82
  websites-only, 53 email-only, 30 both) is the data; the loader is the enforcement.
  [S: section 2's CCADB counts]

A store that mixes purposes and filters only at the UI is a bug: an email-only root
must not be able to validate a TLS certificate, and the verifier is the last place
that can enforce it.

### 4.5 The traps

- **Dates are not times.** A distrust-after date in `certdata.txt` is an ASN.1
  `GeneralizedTime`-style string (for example `241130235959Z`), and the end entity's
  `notBefore` is a certificate validity field with its own encoding rules (UTCTime
  before 2050, GeneralizedTime after). Compare them as UTC instants after parsing,
  not as strings.
- **The date can pass while the OS runs.** The check must use the current time on
  every verification, not a value cached when the store was loaded. A connection that
  was valid at 23:59 is not valid at 00:01.
- **A root can have several SPKIs.** The same key can appear in a self-signed root and
  in a cross-signed certificate; the date is per key, so the table is keyed on the
  SPKI and a cross-sign inherits the date.
- **The name-constraint budget is a DoS surface.** webpki bounds the comparisons;
  a custom verifier must not add an unbounded loop on top of it.
- **The clock is not trustworthy yet.** Every date check depends on section 7. A
  verifier that trusts a bad clock is worse than one that refuses.

### 4.6 What this means for the build

The code to write is small and well-shaped:

1. a store loader that emits `TrustAnchor` values with `name_constraints`, plus a
   `(spki, distrust_after)` table and a per-purpose filter;
2. a `ServerCertVerifier` that builds a webpki path with
   `with_path_verification` and applies the table;
3. a clock source that returns `None` (or an error) until realtime is trusted
   (section 7);
4. tests for: a date before/after the boundary, a cross-signed key, a
   name-constrained private root, and an email-only root refused for TLS.

Nothing in that list requires forking webpki or rustls. That is the finding: the
hooks exist, and the policy is ours.

### 4.7 Sources for this section

- `rustls-webpki` path building, name constraints, static distrusted SPKIs:
  `https://github.com/rustls/webpki/blob/main/src/verify_cert.rs`,
  `https://github.com/rustls/webpki/blob/main/src/trust_anchor.rs`
- `rustls` server verifier: `https://github.com/rustls/rustls/blob/main/rustls/src/webpki/server_verifier.rs`
- `rustls-platform-verifier`:
  `https://docs.rs/rustls-platform-verifier/0.7.1/rustls_platform_verifier/`
- Mozilla applied constraints (CCADB column) and the generator:
  `https://github.com/rustls/webpki-roots`, `webpki-ccadb/src/lib.rs`
- CCADB report: `https://ccadb.my.salesforce-sites.com/mozilla/IncludedCACertificateReportPEMCSV`

## 5. The owner's control: adding, removing, and seeing what is trusted

### 5.0 The three stores the owner interacts with

A usable design separates three things that are easy to conflate:

1. **The Mozilla-derived store**, which ships with the image and is replaced by a
   signed update (section 2). The owner does not edit it entry by entry; they may
   see it and may distrust a root locally as an override.
2. **The private-root store**, which the owner creates: a home server, a lab CA, a
   corporate root. It is small, explicitly added, and never overwritten by a Mozilla
   update.
3. **The per-connection trust decision**, which is the verifier's output. The owner
   sees it as "this site was trusted because of root X", not as a store entry.

The first is data from a vendor, the second is owner state, and the third is
ephemeral. Section 2's signed file and this section's private roots must not share a
file, or an update will either erase the owner's roots or carry them into every
image.

### 5.1 Where the state lives

The roots are public data, so the **vault is the wrong place for them**. The vault is
built to hold secrets, has no network capability, and exposes them only through
one-shot least-rights grants (`docs/ADR-075-cap-bounded-password-vault.md:14-20`,
`:48-50`). A certificate is not a secret, and making the verifier ask the vault on
every handshake would put the vault in the TLS data path for no gain.

The right shape is a system directory with a capability:

- `.system/trust/base.store` - the image's Mozilla-derived store, read-only after
  boot, replaced only by a signed update with a higher version;
- `.system/trust/owner.store` - the owner's private roots, written only through the
  Settings flow;
- `.system/trust/overrides.store` - optional: local distrust of a Mozilla root;
- a `TrustStoreCap` with `READ`, `ADD`, and `REMOVE` rights, held by the Settings app
  (and the update path for `base.store` only), never ambient.

The app model already gives Settings its own module and manifest
(`MODULE_SETTINGS = 6`, `docs/THINK-2026-10-29-ot88-app-model.md:214-216`), and every
app holds only its manifest's caps (`:338-350`). A `TrustStoreCap` fits that model
without a new kernel primitive: the store is a file capability plus a directory, and
the rights are ordinary derivation and revocation.

The **update path** is the one exception: installing `base.store` is part of the
signed-admission flow (OT-129 rung 2b), so it does not need the owner's per-update
confirmation, but it must be logged and version-checked. A private root can never be
installed by the update path.

### 5.2 Who may change what

| Change | Who | Confirmation | Logged |
|---|---|---|---|
| Install a newer Mozilla store | the signed update path | the update policy's own confirm; never a silent downgrade | yes, with version and hash |
| Add a private root | the owner, through Settings | WM-drawn confirm showing the fingerprint | yes |
| Remove a private root | the owner | WM-drawn confirm | yes |
| Distrust a Mozilla root locally | the owner | WM-drawn confirm, with the sites it will break named | yes |
| Read the store / explain a decision | any app with `READ` | none | no |
| Add or remove a root | Arthur | never; Arthur may only explain | n/a |

The confirmation is the Arthur safety pattern applied to a settings act: a WM-drawn
view whose text the WM builds from the structured request, answered on a channel the
model cannot forge (`docs/THINK-2026-12-04-arthur-acts.md:605-613`). A web page or a
mail message cannot open it, because neither has the `TrustStoreCap` and neither can
draw in the WM's confirm channel. That is the concrete answer to "could a page add a
root?": no, not even if the page convinces Arthur, because the capability and the
confirm are both outside its reach.

### 5.3 The add flow

1. **The owner opens Settings > Trust** and chooses "Add a root". The input is a PEM
   or DER file from a directory the owner grants, not a URL the app fetches.
2. **The app parses it with limits** (size, one certificate, no chain following, no
   AIA fetch) and checks it is a CA: `basicConstraints` with `cA = true`, and
   `keyUsage` with `keyCertSign` if the extension is present. A leaf certificate is
   refused with an explanation.
3. **The app shows the facts**: subject, issuer, SPKI SHA-256, validity, and whether
   it is self-signed. It warns if the certificate is expired or not yet valid.
4. **The owner names the purpose and the scope**: TLS only (the only purpose this
   section is about), and an optional name constraint (one host, a domain, or
   `home.arpa`). The constraint is what keeps a home root from becoming a
   trust-everything root.
5. **The WM confirm** shows the same facts, especially the fingerprint, and the
   owner answers on the keyboard or pointer.
6. **The store writes the entry** with a source (`owner`), the fingerprint, the
   purpose, the constraint, and the time. The NAL1 log records the same fields
   (`docs/THINK-2026-12-04-arthur-acts.md:615-619`).
7. **The verifier picks it up** on the next connection; there is no cached "trusted"
   decision to invalidate beyond the connection that is already open.

The parse-and-show step is a security control, not decoration: the fingerprint is the
only thing that distinguishes the owner's home server from a look-alike, and the
confirm is the last place a human can catch a mistake.

### 5.4 Seeing what is trusted

A Settings view that answers four questions:

- **What is in the store?** A list by source (Mozilla, owner), with subject, SPKI
  SHA-256, purpose, distrust date if any, and constraint if any.
- **How old is it?** The base store's version, `built_at`, `not_after`, and the last
  install (section 2).
- **Why was this site trusted?** A "show the chain" view for the last connection (or
  a pasted host) that names the root and the path. This is the feature that makes a
  trust store legible to a non-expert owner.
- **What changed?** The NAL1 entries for store installs, private-root adds and
  removals, and local distrusts.

The view itself is not a security boundary; the `READ` right is. A public list of
trusted roots is not sensitive, which is why `READ` can be broad.

### 5.5 Removal, distrust, and the awkward cases

- **Remove a private root.** Confirm, delete the entry, log it. Connections that used
  it fail on the next handshake with "unknown issuer" - the honest outcome, and the
  reason the confirm should say which hosts will be affected if the store knows.
- **Distrust a Mozilla root locally.** This is an override list, not an edit of the
  base store, so a later update does not resurrect the root. It is a legitimate
  owner act (a root the owner does not want to trust) and a dangerous one (it can
  break sites); the confirm says both.
- **A private root that is compromised.** Remove it. A private CA is small enough
  that revocation lists are unnecessary; removal is the revocation.
- **An expired private root.** The store should warn in the list, and the verifier
  will reject its certificates by validity; no special case.
- **A root added by mistake.** The confirm shows the fingerprint before it is stored;
  after the fact, removal is the recovery. There is no "undo" on trust; that is the
  correct default.

### 5.6 The awkward policy questions

Three questions do not have a research answer and should be decided by the owner or
the PM, not assumed:

1. **Does the owner's local distrust override Mozilla, or does Mozilla win?** The
   recommendation is that the owner can always distrust locally (it only reduces
   trust), while adding trust requires the explicit flow. Reducing trust is safe;
   increasing it is the act that needs care.
2. **Can a private root be trusted without a name constraint?** The UI should allow
   it (some labs need it) but default to a constraint and require a second,
   explicit step to remove the constraint.
3. **What happens to private roots on a factory reset or a new image?** They live in
   the owner store, which is separate from the image, so a new base store keeps them;
   a reset should offer to erase them with the rest of the owner state.

### 5.7 What exists and what is missing

Exists: the capability model (`NetDialCap` shows the shape), the app model with
Settings as an app, the WM confirm channel, the NAL1 log, and the vault for secrets.
Missing: the `TrustStoreCap`, the three store files, the Settings view, the confirm
flow for a certificate, and the verifier that reads the owner store. None of these is
a kernel primitive; they are userland and UI work on an existing model. [S: the
app-model and Arthur-safety documents above]

### 5.8 Sources for this section

- Vault boundary and no-network invariant:
  `docs/ADR-075-cap-bounded-password-vault.md:14-20`, `:48-50`
- App model, Settings module, per-app caps:
  `docs/THINK-2026-10-29-ot88-app-model.md:214-216`, `:338-350`
- WM confirm and NAL1 log:
  `docs/THINK-2026-12-04-arthur-acts.md:595-643`
- Capability examples: `userland/libneo/src/lib.rs:734`, `:2038`;
  `kernel/src/sched/net_dial_cap_logic.rs:14-21`

## 6. The ladder, in our units

### 6.0 Units and ordering

**Dependency depth** is the longest prerequisite chain, counting rungs. **Cycles** is
the expected number of build, gate, diagnose loops, not a schedule. **Gates** names
which gate kinds apply: host tests, the QEMU scenario, the close-gate, the four-shard
workflow gate where the change is kernel-touching or otherwise gated, and the
bare-metal run where the claim needs hardware. **Uncertainty** is low, medium, or high
with the named unknown. **Parallelism** names what can run at once. No human-labour
time is used. [S: CLAUDE.md, the no-human-time rule]

The order is driven by one rule: **the store is useless until the clock is
trustworthy**, because every certificate's validity (and every distrust date) is
compared against it. The ladder therefore puts the clock beside the minimal store,
not after the update machinery.

### 6.1 Rung 0 - the store generator (host only)

**What it delivers.** A build-time generator that reads a pinned `certdata.txt` and
emits the store format: trust anchors, per-root trust bits, distrust-after dates,
name constraints, a version, and a build date. Host tests pin the parse with hand-laid
fixtures (a root, a root with a distrust date, a root with a constraint, a root
without the websites bit). Nothing in the TLS path changes yet. [S: sections 1.1, 2.5]

- Dependency depth: 0.
- Cycles: 1 to 2.
- Gates: host tests only.
- Uncertainty: low. The data format is pinned; the unknown is how to represent the
  dates and constraints in our store, which is a design choice.
- Parallelism: can run beside rung 7 and the Settings work.
- Hardware: none.

### 6.2 Rung 1 - the minimal store in TLS

**What it delivers.** A `RootCertStore` loaded from the generated store instead of
the phase-4 test root, and a real handshake against a known public host in the QEMU
fixture. The clock is still the fixed test time at this rung, so the claim is scoped
to "the anchors load and a chain validates", not "production TLS works". [S:
`userland/libneo/src/tls.rs:27`, `userland/fetch-broker/src/main.rs:53-55`]

- Dependency depth: 1.
- Cycles: 1 to 2.
- Gates: host tests; the QEMU hermetic fixture; the close-gate.
- Uncertainty: low to medium. The unknown is the certificate fixtures and whether the
  generated anchors reproduce the chains the test expects.
- Parallelism: after rung 0; independent of the Settings work.
- Hardware: none.

### 6.3 Rung 2 - the trusted clock

**What it delivers.** A `TimeProvider` that returns `CLOCK_REALTIME` only when
`SYS_CLOCK_REALTIME_STATUS` says the clock is confirmed UTC, and `None` otherwise;
the fixed 2026 time becomes a test-only feature, not the production path. Section 7
is the design. [S: the `rtc-offset` model and the rustls `TimeProvider` contract]

- Dependency depth: 1.
- Cycles: 1 to 2.
- Gates: host tests (confirmed, unconfirmed, status `ENOSYS`); the QEMU scenario; the
  close-gate.
- Uncertainty: medium. The unknown is the target's RTC: a dead battery or a VM that
  never seeds it leaves the clock unconfirmed, and the OS then has no usable time
  until the owner acts.
- Parallelism: after rung 1's anchors load; it can be built beside rung 1 but must
  land before rung 3's dates are meaningful.
- Hardware: none for the gate; the Zenbook RTC proof is a hardware check.

### 6.4 Rung 3 - distrust dates and name constraints

**What it delivers.** The store fields from rung 0 are enforced: a custom
`ServerCertVerifier` that builds a webpki path and applies a SPKI-keyed
`distrust_after` table, with the anchor's `name_constraints` enforced by webpki
itself. Tests cover before/after the boundary, a cross-signed key, a constrained
private root, and an email-only root refused for TLS. [S: section 4.3]

- Dependency depth: 3 (rungs 0, 1, 2).
- Cycles: 2 to 3.
- Gates: host tests; the QEMU fixture; the close-gate.
- Uncertainty: medium to high. The unknown is the boundary behaviour: a certificate
  issued exactly at the distrust instant, and the same key under two roots.
- Parallelism: after rungs 1 and 2; independent of rung 4.
- Hardware: none.

### 6.5 Rung 4 - store expiry and the refusal mode

**What it delivers.** The store carries `not_after`; the OS warns at a soft
threshold and refuses new connections at a hard one, with an owner override. The
Settings view shows the store version, age, and last install. The check uses the
trusted clock; when the clock is unconfirmed the error says "clock", not "store".
[S: section 2.3]

- Dependency depth: 3 (rungs 0, 2, and the Settings status view).
- Cycles: 1 to 2.
- Gates: host tests for the thresholds; a QEMU scenario that sets the store date and
  observes the warning/refusal; the close-gate.
- Uncertainty: low to medium. The unknown is the policy numbers, not the mechanism.
- Parallelism: after rung 2; can run beside rung 3.
- Hardware: none.

### 6.6 Rung 5 - the signed store update

**What it delivers.** The store as a signed file with a monotone version, an epoch,
`built_at`, `not_after`, and a detached signature; an install path that verifies the
signature against a key pinned in the image, refuses a rollback, writes the base
store, and logs the version and hash. It depends on the signed-admission work
(OT-129 rung 2b) for the key and the admission rules; if that is not ready, the rung
waits, and the store is rebuilt with the image (option A). [S: section 2.3; the OT-129
decision]

- Dependency depth: 4 (rungs 0, 2, 4, and OT-129 2b).
- Cycles: 2 to 3.
- Gates: host tests for the signature, version, and rollback; a QEMU scenario that
  installs a signed file and rejects a stale or forged one; the close-gate; an AAG
  read because it is a trust-root update path.
- Uncertainty: medium. The unknown is the signing-key and admission integration, not
  the format.
- Parallelism: after rung 4; the key work is shared with the update system.
- Hardware: none.

### 6.7 Rung 6 - the owner's private roots

**What it delivers.** The `TrustStoreCap`, the owner store, the Settings add/remove/
show flow, the fingerprint confirm, and the NAL1 records. It uses the verifier from
rung 3, so a private root can be name-constrained and distrusted like any other. [S:
section 5]

- Dependency depth: 3 (rungs 1, 3, and the Settings app).
- Cycles: 2 to 3.
- Gates: host tests for the store format and the cap; a QEMU scenario that adds a
  constrained private root, connects to a fixture server, removes it, and observes
  the refusal; the close-gate; an AAG read for the capability.
- Uncertainty: medium. The unknown is the confirm UI and how much of the chain view
  is worth building.
- Parallelism: after rung 3; beside rung 5.
- Hardware: none.

### 6.8 Rung 7 - revocation (optional, later)

**What it delivers.** A small signed emergency list (OneCRL-shaped) for revoked
intermediates and high-profile serials, checked before the handshake; or a
CRLite-shaped filter if a pipeline exists. It is not required for the first useful
store, and it should not be claimed until it is enforced. [S: section 3.5]

- Dependency depth: 4 (rungs 0, 1, 2, and the signed update path).
- Cycles: 2 to 3.
- Gates: host tests; the QEMU scenario; the close-gate.
- Uncertainty: high. The unknown is the data source and its freshness.
- Parallelism: after rung 5; independent of rung 6.
- Hardware: none.

### 6.9 Summary

| Rung | Depends on | Depth | Cycles | Gates | Uncertainty | Hardware |
|---|---|---|---|---|---|---|
| 0 - store generator | - | 0 | 1-2 | host | Low | none |
| 1 - minimal store | 0 | 1 | 1-2 | host, QEMU, close-gate | Low-medium | none |
| 2 - trusted clock | 0 (and 1 for use) | 1 | 1-2 | host, QEMU, close-gate | Medium | none |
| 3 - dates and constraints | 0, 1, 2 | 3 | 2-3 | host, QEMU, close-gate | Medium-high | none |
| 4 - store expiry | 0, 2 | 3 | 1-2 | host, QEMU, close-gate | Low-medium | none |
| 5 - signed update | 0, 2, 4, OT-129 2b | 4 | 2-3 | host, QEMU, close-gate, AAG | Medium | none |
| 6 - private roots | 1, 3, Settings | 3 | 2-3 | host, QEMU, close-gate, AAG | Medium | none |
| 7 - revocation | 0, 1, 2, 5 | 4 | 2-3 | host, QEMU, close-gate | High | none |

**The critical path** is 0 -> 1 -> 2 -> 3 -> 4 -> 5, with 6 branching after 3 and 7
off the critical path. Rungs 0-4 are all host-and-QEMU work; none needs hardware.
Rung 2 is the one that can surprise on the target: an unconfirmed RTC makes every
date check unusable, and the fix may be a hardware or firmware matter rather than
code.

**Not on the ladder:** the platform verifier (no platform), full CRL sets (section
3.5), live OCSP (the ecosystem is leaving it), the CRLite pipeline (a project, not a
rung), client certificates and S/MIME (different products), and the browser's own
store (the browser can share this store later, but its needs are not this ladder's
driver).

## 7. The validation clock

### 7.0 The placeholder, and what it actually says

Both TLS helpers pin the time:

- `userland/libneo/src/tls.rs:46`: `const FIXED_TIME_2026_05_30: u64 = 1_780_185_600;`
- `userland/fetch-broker/src/tls.rs:66`: the same constant and value.

`FixedTime` implements `TimeProvider` by returning `Some(UnixTime::since_unix_epoch(
1_780_185_600 s))`, and both `client_config` and `server_config` use it. [S: the two
files]

**The value is 2026-05-31T00:00:00Z, not 2026-05-30.** Decoded:
`[datetimeoffset]::FromUnixTimeSeconds(1780185600).UtcDateTime` is
`2026-05-31T00:00:00Z`. The name says 30, the value is the next midnight UTC. That is
a one-day disagreement between the identifier and the data; it is harmless for a
placeholder but worth fixing when the constant is retired, because a future reader
will trust the name. [S: the constant's value]

**Why it exists.** The phase-4 fixture and the fetch broker's hermetic tests need a
deterministic time so that certificate validity does not depend on the host clock.
The broker's trust-root comment says the first build "serves the hermetic fixture
only". [S: `userland/fetch-broker/src/main.rs:53-55`]

**Why it cannot ship.** A fixed time makes every validity decision relative to a fake
date. It accepts a certificate that expired after that date and rejects one issued
after it. It also makes the distrust dates in section 4 meaningless. It is a test
fixture, not a clock.

### 7.1 What rustls does with no time

The `TimeProvider` contract is explicit: `fn current_time(&self) -> Option<UnixTime>`,
and "return `None` if unable to retrieve the time". rustls converts `None` into
`Error::FailedToGetCurrentTime` and fails the handshake: the client config's
`current_time()` helper does `self.time_provider.current_time().ok_or(
Error::FailedToGetCurrentTime)`, and the TLS 1.3 handshake calls it before
`verify_server_cert`. [S: `rustls/src/time_provider.rs`;
`rustls/src/client/client_conn.rs:471-475`; `rustls/src/client/tls13.rs:1187`]

That is the behaviour a fail-closed design wants: **no trusted time means no
handshake**, not a handshake against a guessed date. It is also why the replacement
for `FixedTime` should return `None`, not the build date, when the clock is
unconfirmed.

### 7.2 The OS clock model, as built

The kernel has two features that matter here.

**`rtc-epoch` (OT-85).** At boot the kernel seeds `CLOCK_REALTIME` from the CMOS RTC,
read as local wall time (the Zenbook dual-boots Windows, so the RTC may hold local
time). An invalid read keeps boot-relative realtime and logs one line. The stored
epoch is "what the RTC said"; the kernel does not know whether that is UTC or local.
[S: `kernel/src/arch/x86_64/rtc.rs`, the module comment; the OT-85 record]

**`rtc-offset`.** The session confirms the interpretation once:

- `SYS_CLOCK_CONFIRM_REALTIME(offset_s)` subtracts `offset_s` from the realtime base
  (local wall time = UTC + offset) and marks the clock confirmed. It is write-once:
  a second call returns `EALREADY`. `offset_s` must be within +/-24 h
  (`MAX_OFFSET_S = 86_400`). Only the session's input-system authority may call it;
  anyone else gets `EPERM`.
- `SYS_CLOCK_REALTIME_STATUS() -> 0 | 1` reports unconfirmed or confirmed.
- Without the feature both calls are `ENOSYS` and realtime is the OT-85 value,
  bit for bit.

[S: `docs/THINK-2026-11-02-time-zones.md` section 2.1;
`kernel/src/arch/x86_64/rtc.rs:53-110`; `kernel/src/arch/x86_64/rtc_logic.rs:257-275`;
`kernel/src/arch/x86_64/syscall.rs:453-459`; `userland/libneo/src/lib.rs:2519-2530`]

**Who confirms.** The WM, at session start, from the settings: if the RTC holds UTC,
offset 0; if it holds local time and a zone is set, the offset computed from the
zone; if it holds local time and no zone is set, it does **not** confirm, and Home
shows the RTC's wall time with "zone not set". A later timezone change only affects
display; the confirm is write-once, so a change that would have read the RTC
differently is saved and applied at the next restart. [S: the time-zones THINK]

**No network time.** There is no NTP client in the tree. The time-zones design says
NTP will set realtime from a UTC source and mark it confirmed when it lands, and the
confirm becomes a fallback. Until then, the RTC plus the owner's confirmation is the
only time source. [S: the THINK's closing line; the absence of an NTP client in the
tree]

**What an unconfirmed clock reads.** If the RTC was never seeded, `realtime_base_ns`
returns 0, so `CLOCK_REALTIME` is the monotonic time since boot expressed as a
Unix-epoch value - effectively 1970. If the RTC was seeded but the offset is not
confirmed, realtime is the RTC reading as local wall time, which may be hours off
UTC. Both cases are marked unconfirmed, and neither is a usable validation clock.
[S: `rtc.rs`, `realtime_base_ns`; the status contract]

### 7.3 What a trusted wall clock needs

Four conditions, in order:

1. **A seeded RTC.** The `rtc-epoch` fallback (invalid read) leaves the clock
   boot-relative; no confirmation can fix that, because the base is not a wall time.
2. **A confirmed UTC interpretation.** `SYS_CLOCK_REALTIME_STATUS` must return true.
   Without the `rtc-offset` feature it returns `ENOSYS`, which must be treated as
   "not trusted", not as "fine".
3. **A plausibility check.** Even a confirmed clock can be wrong (a dead battery, a
   VM that seeds 1970, a factory RTC in the wrong decade). A reader should reject a
   year before, say, 2020 or far in the future, and report "clock not set" rather
   than "certificate expired". The exact bounds are a policy choice; the important
   part is that 1970 and a 2099 reading are both implausible.
4. **A way to correct a wrong absolute time.** The current ABI can only shift the RTC
   reading by an offset within +/-24 h. If the RTC is wrong by more than a day, the
   owner cannot fix it from userland; the choices are a manual time-set API, a
   UEFI `GetTime`/ACPI TAD source (OT-85 follow-up b), or NTP when it lands. This is a
   real gap, not a detail: a laptop with a dead CMOS battery can be off by years.

NTP is not a complete answer by itself: classic NTP is unauthenticated, so a network
attacker can move the clock. NTS (RFC 8915) or a signed time source is the
longer-term shape. Until then, the owner's confirmation is the trust anchor, and the
OS should say so. [S: the THINK's NTP note; RFC 8915 is the authenticated NTP
extension]

### 7.4 What TLS should do when the clock is untrusted

The rule: **`Some(now)` only when the clock is confirmed and plausible; `None`
otherwise.**

- A production `TimeProvider` calls `sys_clock_realtime_status()`. If it returns
  `Ok(true)`, read `CLOCK_REALTIME` and apply the plausibility check; if the check
  passes, return `Some`. On `Ok(false)`, `Err(ENOSYS)`, or a failed plausibility
  check, return `None`.
- `None` makes rustls fail with `FailedToGetCurrentTime`, which the UI should present
  as "set the clock" with a path to the confirm flow - not as a certificate error.
- **Never** fall back to the build time in production. Keep `FixedTime` behind a
  test-only feature (a `tls-test-time` cfg), so the hermetic fixtures still work and
  the production path cannot accidentally use it.
- **The store expiry check uses the same clock.** If the clock is untrusted, the
  error is "clock", not "store expired"; otherwise a dead RTC would look like an
  expired store and could brick TLS.
- **Small notBefore skew**: certificates are normally backdated, so no special
  handling is needed. If a fixture exposes a real skew problem, a few minutes of
  tolerance can be applied in the verifier, but it should be a stated policy, not an
  accident.
- **A wrong-but-confirmed clock is trusted.** That is the owner's call: the confirm
  UI should show the resulting UTC instant (not just "confirm?"), so a mistake is
  visible before it becomes a trust anchor. The write-once rule means a mistake needs
  a restart; a future kernel change could allow the input authority to re-confirm,
  but that is a policy decision.

### 7.5 The sequence at boot

1. `rtc-epoch` seeds the base from the RTC, or falls back to boot-relative.
2. The session reads the settings (UTC or local, zone) and calls
   `SYS_CLOCK_CONFIRM_REALTIME(offset)` once, or leaves the clock unconfirmed.
3. TLS asks the status; it gets `Some` only when confirmed and plausible.
4. The store-expiry check (section 2) uses the same `Some`/`None`.
5. Later, NTP/NTS may set realtime and confirm, superseding the RTC.

### 7.6 Findings for the code owners

- The constant's name (`2026_05_30`) and its value (2026-05-31T00:00:00Z) disagree by
  a day. Fix the name when the constant becomes test-only.
- The same fixed time is duplicated in `libneo` and `fetch-broker`; replacing one
  leaves the other.
- `SYS_CLOCK_REALTIME_STATUS` returning `ENOSYS` (a kernel without `rtc-offset`) must
  be treated as untrusted. Treating it as success would put the raw RTC reading into
  certificate validation.
- The confirm is available only to the session's input-system authority (the WM). A
  headless boot - no WM, no confirm - never gets a trusted clock, so TLS is
  unavailable there. That is a real limitation for any headless or server mode and
  should be named before such a mode is built.
- The ABI cannot set an absolute time, only a +/-24 h offset. A wrong RTC beyond that
  is unfixable from userland.

### 7.7 Sources for this section

- `userland/libneo/src/tls.rs:46`, `:113-122`, `:217-232`;
  `userland/fetch-broker/src/tls.rs:66`, `:106-121`
- rustls `TimeProvider` and the no-time error:
  `third_party/ot61-browser/vendor/rustls-0.23.46/src/time_provider.rs`,
  `src/client/client_conn.rs:471-475`, `src/client/tls13.rs:1187`
- Time-zones design: `docs/THINK-2026-11-02-time-zones.md` section 2.1
- RTC and confirm:
  `kernel/src/arch/x86_64/rtc.rs:53-110`,
  `kernel/src/arch/x86_64/rtc_logic.rs:257-275`,
  `kernel/src/arch/x86_64/syscall.rs:453-459`,
  `userland/libneo/src/lib.rs:2519-2530`
- OT-85 wall-clock record: `docs/OPEN-THREADS.md`, the OT-85 row
- NTS: `https://www.rfc-editor.org/rfc/rfc8915.txt`

## 8. Recommendation, and what would prove it wrong

### 8.1 The recommendation

**Derive the store from Mozilla's `certdata.txt` ourselves, enforce the dates and
constraints in a small verifier over `webpki`, and make TLS fail closed until the
clock is confirmed.** Concretely:

1. **Use `certdata.txt` as the source, not `webpki-roots`.** It is MPL-2.0, which is
   already on the vendoring allow-list; it carries the trust bits, the distrust-after
   dates, and the applied constraints; and a generator keeps them. `webpki-roots`
   would need a PL decision to add CDLA-Permissive-2.0 to the allow-list, and even
   then its dates are applied at crate-build time, not at verification. [S: sections
   1.1, 1.2, 1.6]
2. **Ship a small, versioned store format**: anchors, per-root trust bits, a
   SPKI-keyed `distrust_after`, name constraints, a store version, `built_at`, and
   `not_after`. The build-time store and the future signed update share one format
   and one parser. [S: sections 2.5, 6.1]
3. **Write a custom `ServerCertVerifier` over webpki**, using
   `PathBuilder::with_path_verification` to reject an end entity whose `notBefore` is
   later than its anchor's distrust date. webpki already enforces the name
   constraints and the validity period. Do not pre-filter roots, because that breaks
   certificates issued before the date. [S: sections 4.1, 4.3]
4. **Make the clock a prerequisite, not an afterthought.** A production
   `TimeProvider` returns `Some(now)` only when `SYS_CLOCK_REALTIME_STATUS` is true
   and the reading is plausible; otherwise `None`, which rustls turns into
   `FailedToGetCurrentTime` and a failed handshake. Remove `FixedTime` from the
   production path and keep it behind a test feature. [S: sections 7.1, 7.4]
5. **Give the store an expiry and a refusal mode** (rung 4), with a warning before
   the hard date and an owner override. That is the staleness protection until a
   signed update path exists. Use the trusted clock for the check, and report a clock
   error as a clock error. [S: sections 2.3, 7.4]
6. **Do the owner's private roots early** (rung 6), because they are the feature that
   makes the store useful for a home server, and they exercise the same verifier,
   constraints, and confirmation path. The `TrustStoreCap` and the separate
   `owner.store` keep an update from erasing them. [S: section 5]
7. **Add the signed update (rung 5) when OT-129 rung 2b lands.** Until then, rebuild
   the image on the release cadence and keep the store's `not_after` short enough
   that a stale image is visible. [S: sections 2.3, 6.6]
8. **Defer revocation, and say so.** No live OCSP, no full CRL set, no CRLite
   pipeline in the first store. Add a small signed emergency list when the update
   channel exists, and never claim "revocation checked" before it is enforced. [S:
   section 3.5]

**What not to do:** do not ship `webpki-roots` without the licence decision; do not
use the build time as a production clock; do not put roots in the vault; do not rely
on `rustls-platform-verifier` on our own OS; do not pre-filter distrusted roots; do
not turn on online OCSP.

### 8.2 What would prove the recommendation wrong

Each item is a named test with an observable outcome.

**Falsifier 1 - `certdata.txt` cannot produce what the verifier needs.** If the
generator cannot reproduce the trust bits, dates, and constraints (for example because
the applied constraints live only in the CCADB report and not in `certdata.txt`), then
the MPL-only path is incomplete. *Test:* generate from `certdata.txt`, generate from
the CCADB report, and diff the two sets field by field. If the CCADB-only fields are
load-bearing, the source becomes the CCADB data and the licence question returns.

**Falsifier 2 - the webpki hook cannot carry the date without a fork.** If
`with_path_verification` cannot see the end entity's `notBefore` (or cannot be reached
from a rustls `ServerCertVerifier` without private APIs), the custom verifier requires
more work than estimated. *Test:* a one-file spike that rejects a certificate issued
after a known date and accepts one before it. If it needs a fork, the ladder's rung 3
is wrong.

**Falsifier 3 - the target clock cannot be trusted.** If the Zenbook's RTC is not
seeded, or the confirm is unavailable in the mode the OS boots in, then TLS fails
closed on real hardware and the store is useless there. *Test:* boot the target, read
the status, and confirm. If the status never becomes true, a manual time-set path or
NTP/NTS becomes a prerequisite of the store, not a later rung.

**Falsifier 4 - the expiry mode bricks a machine.** If an image older than
`not_after` refuses connections and the owner cannot discover or use the override,
the policy is too harsh. *Test:* a year-old store with no network, an owner who does
not know the override. If the result is a machine that cannot reach anything, soften
the default (warn first, refuse only after a much longer grace).

**Falsifier 5 - the signed update cannot land.** If OT-129 rung 2b is not ready, rung
5 waits. *Test:* the availability of the signing key and the admission path. If they
are far off, the fallback is rebuild-only plus expiry; if that is unacceptable for
the product, the recommendation to ship a store without an update channel is wrong.

**Falsifier 6 - the distrust policy rejects a site the owner needs.** A certificate
issued after a distrusted root's date will be rejected. *Test:* a real site on the
distrust list. If the owner needs it, the answer is a logged, explicit override, not
a default acceptance; if overrides become the norm, the policy is unworkable.

**Falsifier 7 - the owner flow is unusable.** If adding a home-server root takes more
than a few steps or the confirm does not make the fingerprint legible, the feature
will not be used, and the store remains vendor-only. *Test:* a first-time add of a
constrained private root, observed end to end.

**Falsifier 8 - a year-old image is not actually dangerous.** If the roots removed in
the last year are ones no real site chains to, the urgency of the update path is
lower. *Test:* take the actual 2026 and 2027 removal lists and check which are in the
top-site chains. The counts (14 and 19 roots) suggest otherwise, but the test decides.

**Falsifier 9 - the write-once confirm locks an owner out.** A mistaken confirm
requires a restart. *Test:* confirm the wrong offset, then try to correct it without
rebooting. If the only recovery is a restart, the UI must preview the resulting UTC
time before confirming, and a re-confirm path should be considered.

### 8.3 What this research does not settle

- **The store's exact byte size and parse cost.** The raw `certdata.txt` is 1.4 MB;
  the generated store's size and the verifier's per-handshake cost were not measured.
  [U]
- **The signing scheme and key management.** That is OT-129's signed-admission work;
  this document assumes ML-DSA-87 and a pinned key but does not design the key
  lifecycle. [S: the OT-129 decision; U for the lifecycle]
- **The update channel.** A signed store file needs a transport and a policy; B-3 (the
  read-only update system) is the likely home. [U]
- **The target's RTC.** The Zenbook RTC proof is an open OT-85 item. [S: the OT-85
  row]
- **NTP/NTS.** No network time exists today; adding it is a separate rung with its own
  trust question. [S: the time-zones THINK]
- **The CDLA-Permissive-2.0 reading.** Whether the licence fits the project's
  allow-list is a PL decision, not a legal opinion from this seat. [U]
- **The UI design.** The flow in section 5 is a shape, not a mock-up.

### 8.4 One-paragraph summary

The store is a small, versioned, signed data file, not a certificate bundle: it
carries Mozilla's trust bits, distrust-after dates, and name constraints, and the
verifier enforces them. The Rust stack already has most of the machinery - webpki
enforces name constraints and has a path-verification hook, rustls fails closed when
the clock is absent, and the OS already has an RTC with a write-once UTC confirmation.
What is missing is a generator from `certdata.txt`, a store format, a small custom
verifier for the dates, a production clock provider that refuses to guess, an expiry
and refusal policy, a signed update path, and the owner's private-root flow. Build the
generator and the clock first, then the dates and constraints, then the expiry, then
the owner's roots, and add the signed update when OT-129's admission work lands. The
revocation story is honestly "not yet", with short-lived certificates shrinking the
window until a revocation channel exists.

<!-- APPEND-HERE -->
