<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# The public trust store, and how it stays current

**Status:** section 1 of 8 delivered; sections 2-8 follow.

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

<!-- APPEND-HERE -->
