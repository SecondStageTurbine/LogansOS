<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-129 rung 1, hybrid key exchange in TLS (plan for a design read)

**Seat Q, 2026-12-06.** Design only: nothing here is built. It plans the rung that offers `X25519MLKEM768` first in
both TLS client configurations, through one shared provider-and-policy function in `libneo`, with a strict profile
for endpoints we control, and leaves a seam for the certificate verifier and the validation clock, which are the
next rung and not this one.

Facts were read on `claude/ot129-pq-0b-primitives` at `922612e97` and on `origin/main`, and are cited by file and
line. Registry facts were read from the crates.io API on 2026-12-06 and from the crate sources in the local cargo
registry (exact bytes, not a rendered page). Where something is not measured or not read, the note says so.

## 1. What the decision asks for

`Plans/DECISION-2026-12-04-ot129-post-quantum.md`, decisions 1 and 2 and Seat D's note:

- the hybrid group **X25519 with ML-KEM-768, offered first**;
- a server without it is **allowed for general browsing and shown as classical**; a **strict profile** for endpoints
  we control requires hybrid, and refuses TLS 1.2; **never retry with post-quantum off after an error**;
- **one shared provider-and-policy function in `libneo`**, called by both configurations, so they can't drift;
- the **certificate verifier behind the same seam**, so a new certificate type is an addition, not a rewrite.

The research's gate for this rung (`docs/RESEARCH-2026-12-04-post-quantum-FINDINGS.md` §6, rung 1): an independent
hybrid peer, a classical-only peer, HelloRetryRequest, fragmentation and loss, a large chain, a malformed share, a
random-source failure, resumption, and a kill-switch that gives the old configuration bit for bit.

## 2. What exists

| Piece | Where | State |
|---|---|---|
| Configuration 1 | `userland/libneo/src/tls.rs:211-232` (`provider`, `client_config`) | TLS 1.3 only, one suite (ChaCha20-Poly1305), secrets extracted for the kernel's record layer. Key-exchange groups not set. |
| Configuration 2 | `userland/fetch-broker/src/tls.rs` (`config`) | The provider unmodified, TLS 1.3 and 1.2, record layer in user space. Groups not set. |
| The provider's groups | `rustls-rustcrypto` 0.0.2-alpha, `src/kx.rs:108` | `X25519, SecP256R1, SecP384R1`. No hybrid. |
| rustls | 0.23.47 in `Cargo.lock` | Knows the group's number (`src/msgs/enums.rs:257`, `X25519MLKEM768 => 0x11ec`) and has the hooks a hybrid group needs (`src/crypto/mod.rs:377-565`: `start`, `start_and_complete`, `usable_for_version`, `hybrid_component`, `complete_hybrid_component`). Its own hybrid group is only in the `aws_lc_rs` provider. |
| ML-KEM-768 | `userland/pq-core` (rung 0b, #162) | Qualified on the host and built for the user target; in no image. Stack budget 48 KiB (`mlkem768.rs:29`). |
| The validation clock | `libneo/src/tls.rs:46`, `fetch-broker/src/tls.rs` | Both use a fixed date, 2026-05-30. Each file has its own copy of the constant and of `FixedTime`. |
| Random bytes | `userland/libneo/src/lib.rs:94-134` | `getrandom` goes to the kernel's generator, and falls back to RDRAND when the kernel has none. |
| Userland main stack | `kernel/src/sched/process.rs:4477` | 64 KiB |
| Registry identifiers | `userland/pq-core/src/suite.rs` | `X25519 0x0301`, `X25519MLKEM768 0x0302` already assigned |

## 3. Prior art, and what is borrowed

| Candidate | Licence | Version and date (crates.io, read 2026-12-06) | What it does | Fit | Take |
|---|---|---|---|---|---|
| rustls's own hybrid group, `src/crypto/aws_lc_rs/pq/hybrid.rs` | Apache-2.0 OR ISC OR MIT | In rustls 0.23.47 (2026-12-02); 0.23.48 followed on 2026-12-03 | Composes a classical group and ML-KEM into one `SupportedKxGroup`, including the "send a classical share too" hooks | The composition is provider-neutral; its ML-KEM is AWS-LC, which decision 4 rules out as a drop-in (C toolchain, platform services) | **The design, and its shape as a reference.** Our group is written against the same trait, with `pq-core` and the provider's X25519 underneath. |
| `rustls-post-quantum` | Apache-2.0 OR ISC OR MIT | 0.2.4 (2025-09-23); 0.3.0-dev.2 (2026-07-27) | A thin crate over the same AWS-LC group | Same blocker | Nothing |
| `rustls-rustcrypto` 0.1.0-pre.0 | MIT OR Apache-2.0 | 2026-11-09; we pin 0.0.2-alpha (2024-04-24) | The provider we use, a newer pre-release | **Not inspected.** If it offers the hybrid group, that changes the plan (section 9, decision 1) | Read it first |
| `ml-kem` (RustCrypto) | Apache-2.0 OR MIT | =0.3.4, pinned and qualified in rung 0b | ML-KEM-768 | Already ours through `pq-core` | Used, not re-surveyed |

The alive/abandoned signal that matters: **the provider we pin is a two-year-old alpha** with one newer pre-release.
That is a standing risk this rung inherits and doesn't fix.

No code is copied. The hybrid group is about 150 lines of composition written here: it concatenates shares and
secrets in the order the specification gives. It is not a primitive: every primitive stays in `pq-core`'s backend
and the provider.

**Byte layout to state and test (I-12).** From the TLS group's specification (`draft-ietf-tls-ecdhe-mlkem`, as
rustls implements it at `aws_lc_rs/pq/mod.rs:14-21` and `hybrid.rs:163-164`): for X25519MLKEM768 the **ML-KEM part
comes first**. Client share = ML-KEM encapsulation key (1184) ‖ X25519 public key (32) = 1216 bytes. Server share =
ML-KEM ciphertext (1088) ‖ X25519 public key (32) = 1120 bytes. Shared secret = ML-KEM secret (32) ‖ X25519 secret
(32). **I have read this in rustls's source, not in the specification text.** The build rung fetches the draft raw
and checks the three lengths and the order against it before the oracle is written.

## 4. The design

### 4.1 One function, one policy type

A new module in `libneo` (working name `tls_policy`) owns everything that is a choice:

```
pub enum Profile { Browsing, Strict }

pub struct Policy { profile, … }          // what a caller asks for
pub fn provider(policy) -> Arc<CryptoProvider>     // groups and suites, in order
pub fn versions(policy) -> &[&SupportedProtocolVersion]
pub fn verifier(policy, roots) -> Arc<dyn ServerCertVerifier>   // the seam for the next rung
pub fn clock(policy) -> Arc<dyn TimeProvider>                   // the seam for the next rung
pub fn describe(negotiated) -> Negotiated { group, hybrid: bool, version, suite }
```

*This table is for a build with `tls-hybrid` on. With it off, Strict builds nothing
(`PolicyError::StrictUnavailable`, before any connection object exists) and Browsing offers the provider's
classical groups only. With it on, Browsing also sends a standalone X25519 key share beside the hybrid one.
Section 13.3 has the full table and is the specification.*

| | `Browsing` | `Strict` |
|---|---|---|
| Groups, in order | X25519MLKEM768, X25519, P-256, P-384 | X25519MLKEM768 only |
| Versions | 1.3, and 1.2 where the caller's record layer has it | 1.3 only |
| A classical-only server | Connects; `Negotiated.hybrid` is false and the caller shows it | The handshake fails with a distinct error, before any application byte is sent |
| Retry with a weaker policy | **Never, in either profile.** No function takes a failed connection and returns a weaker one. |

- `libneo::tls::client_config` and `fetch-broker`'s `config` both become: build from `tls_policy`, then add what is
  theirs alone (secret extraction for the kernel offload; the broker's 1.2 record layer). Neither names a group, a
  suite or a version itself. **A source guard fails the build's tests if either file names one.**
- `libneo`'s single suite (ChaCha20-Poly1305) stays: the kernel's record layer carries only that. ~~The suite list is
  a parameter of the policy function, set by the caller's record layer~~ *Superseded by 13.4: a caller passes only
  its record-layer capability; `tls_policy` maps that to suites and versions, and a caller cannot pass a suite.*
- The duplicated `FIXED_TIME_2026_05_30` and `FixedTime` move behind `tls_policy::clock`, unchanged in value. The
  next rung replaces the body of that one function and of `verifier`; nothing in this rung changes what time or
  which roots a certificate is checked against.

### 4.2 The hybrid group

One `SupportedKxGroup` in `libneo`, behind a new `libneo` feature (working name `tls-hybrid`) that turns on
`pq-core/pq`:

- **Client start:** draw an ML-KEM seed and an X25519 key from the same random source; the share is the
  encapsulation key then the X25519 public key. *Per 13.2 the X25519 key is drawn by the group itself through the
  fallible source, not by the provider's X25519 `start`, which panics when the source fails. The same holds for
  the server's X25519 key. There are four draws, and each can fail alone.*
- **Client complete:** split the server's share at 1088; decapsulate; X25519; the secret is the two secrets in
  order. A share of any other length is refused. ML-KEM decapsulation never fails on a well-sized ciphertext (it
  returns the rejection secret), so a tampered ciphertext shows up as a failed handshake MAC, which is the
  specification's behaviour.
- **Server side** (`start_and_complete`): check the encapsulation key (`pq-core::mlkem768::
  check_encapsulation_key`), encapsulate, X25519. `libneo` has a test server (`serve_https_once`), so this side is
  built and tested too.
- **Usable for TLS 1.3 only** (`usable_for_version`), as the specification requires.
- **The classical share alongside.** rustls can send an X25519 share in the same ClientHello, reusing the hybrid's
  X25519 key (`hybrid_component`). That saves a round trip with a classical-only server in `Browsing`. In `Strict`
  it is off: nothing classical is offered. *This is with `tls-hybrid` on. With it off, Strict offers nothing at all
  (13.3).*
- **Random-source failure is an error, never a fallback.** The `pq-core` `Entropy` adapter over `getrandom` returns
  the failure; the handshake fails. *That is true of the whole handshake only with 13.2's fallible X25519 draws as
  well. The provider's own X25519 draw panics; 13.2 keeps that only for builds with the feature off.* (The RDRAND fallback in `libneo` when the kernel has no generator is existing
  behaviour and is OT-122's, not changed here.)
- **Secrets:** the ML-KEM seed is a `pq-core::Secret`, wiped on drop; the combined secret goes straight into
  rustls's `SharedSecret`, which wipes its own.

### 4.3 What the caller sees

`Negotiated` is returned with the connection. The broker records it per connection so the browser's diagnostics can
show "classical" (decision 2's label). **Where it is shown in the product is not this rung:** this rung makes the
fact available and tests that it is right; the Settings or page-info view is its consumer's.

The strict profile has no user today: we have no update service endpoint yet. It is built and tested against the
test server so the first endpoint we control starts strict.

## 5. What can stop this going into an image

Rung 1 is the first rung that links `pq-core` into an image. Four requirements were recorded for that moment
(`Plans/DECISION-2026-12-04-ot129-post-quantum.md`, "Requirements before `pq` goes into any image"). They bind here,
and two of them are not small:

| Requirement | Where it stands | What this rung does |
|---|---|---|
| **Stack.** | ML-KEM's budget is 48 KiB. The handshake runs inside rustls's frames, on a 64 KiB main stack in most processes. `mlkem768` has no stack check of its own (only ML-DSA does). **Whether a hybrid handshake fits is not measured.** | Measure the whole handshake's stack on the user target, both configurations, before anything else is built on it. If it doesn't fit: run the handshake on a thread with a stack made for it, or raise the stack of processes that do TLS. Either is a change outside `libneo` and is decided on the number. |
| **Secret temporaries.** | The backend wipes its key types but not every secret local in decapsulation (relay 524). | Not fixable in the wrapper. Either a vendored, patched `ml-kem` under `third_party/` (a maintained fork we then own), or accepted as a named residual for key exchange, where the secret is per-connection. Section 9, decision 3. |
| **Constant time.** | No independent evidence for the backend. | A timing test on the host and on the target for decapsulation with valid and altered ciphertexts (a statistical test, fixed against random inputs). It can show a leak; it can't prove there is none, and the note in the RETURN will say that. Whether that evidence is enough is decision 3 too. |
| **The random source** (rung 0a, OT-122) | Seat K's lane | A dependency, not work here. |

A fifth, from rung 2a's review: curve25519-dalek picks its backend at build and run time. X25519 in TLS has always
gone through it. **The PM decided on 2026-12-06 that the serial pin is global, TLS's X25519 included.** It is built
in 2b.0, not here (the same day's order of work), so this rung's stack and timing figures are taken again when it
lands.

**So the rung is in two halves.** The first is host-side and target-build work that needs none of the above
decided. The second puts it in an image and waits on the stack number and on decision 3.

## 6. The rungs

| Rung | What | Depends on | Gate | Cycles, risk |
|---|---|---|---|---|
| **1.0 Read and measure** | Read `rustls-rustcrypto` 0.1.0-pre.0 for a hybrid group. Fetch the group's specification raw and check section 3's layout. Measure a full handshake's stack on the user target with a spike that is thrown away. | #162 landed (or stacked on it) | None; a short RETURN | 1; decides the shape of the rest |
| **1.1 The policy seam, no hybrid yet** | `tls_policy` with ~~both profiles' classical behaviour~~ *Browsing's classical behaviour; Strict refuses with the feature off (13.3)*; both configurations call it; the clock and verifier behind it, unchanged; the source guard. **Kill-switch proof: the ClientHello each configuration sends says the same before and after** *(Browsing with `tls-hybrid` off only; 13.5 makes it a byte comparison)*. (As built: rustls shuffles extension order and draws the random, session id and key share itself, so the test compares every chosen field, not raw bytes. See the rung's RETURN.) | 1.0 | `libneo` is in images, so the quick tier with the existing TLS scenarios (`phase4_https_fetch` and the broker's) | 1 to 2; mechanical |
| **1.2 The hybrid group, host only** | The group behind `tls-hybrid`; a hand-laid byte oracle for both shares and the secret, built from the ACVP ML-KEM vectors already in `third_party/acvp-vectors` and RFC 7748's X25519 vectors (fetched raw); negatives (wrong lengths, an encapsulation key that fails its check, random-source failure); handshakes against the test server: hybrid, ~~classical-only in both profiles~~ *a classical-only server (accepted in Browsing, refused in Strict)*, HelloRetryRequest, resumption. *Section 13 adds to this rung: the zero-X25519 negatives (13.1); the four isolated random-source failures (13.2); the offer matrix, one attempt after each induced failure, a retry request and a TLS 1.2-only server under Strict, early data off, resumption (13.3).* Inventory: the algorithms `libneo` links with the feature on, declared and checked, as rung 0b does for `pq-core`. | 1.1 | Host only, feature off in every image | 2 to 3 |
| **1.3 An independent peer** | A handshake against an implementation that shares no code with ours. See below. | 1.2 | Host only | 1 to 2; the tooling is the unknown |
| **1.4 Into the images** | Turn the feature on for the images that do TLS; the stack fix if 1.0 needs one; QEMU scenarios: hybrid fetch, classical server labelled classical, strict refusal, a fragmented ClientHello; the size delta per image | 1.3; the stack number; decision 3; rung 0a | Kernel untouched unless the stack fix needs it, so quick tier per PR and a shared full batch; `full-alone` if the process stack changes | 2 to 4 |

**The independent peer (1.3).** A handshake between our client and our own test server proves they agree with each
other, not that either is right; this is the byte-oracle rule applied to a protocol. Options, none checked on this
machine yet:

- OpenSSL 3.5 or later as the server (`openssl s_server`), built on the host for the test. The host has 3.0.13,
  which has no ML-KEM.
- rustls with its `aws_lc_rs` provider as a dev-only peer. It needs a C toolchain and adds a large dev-dependency
  closure to the lockfile; rung 0b turned down a comparator for that reason.
- A captured handshake from a public server that offers the group, replayed from a file. Hermetic once captured,
  but it tests only our side's parsing of one transcript.

~~Recommendation: the OpenSSL server in a host test that is skipped with a visible notice when the binary is absent,
plus one captured transcript committed as a fixture so the gate stays hermetic.~~ *Superseded by 13.6: rung 1.3 is
cleared only by two recorded exchanges with a pinned OpenSSL 3.5 build, one as our client and one as our server,
replayed in the gate. A missing binary skips only the live test; it cannot clear the rung.* A live connection to a public server
is an acceptance check for the RETURN, never a gate scenario (the hermeticity rule).

**Kill-switch (I-2).** Two levels:
- **Build:** with `tls-hybrid` off, `libneo` and the broker resolve the same dependencies and features as before
  (the rung 0b tripwire, extended to `libneo`), and both ClientHellos are byte-identical to today's *(the
  feature-off Browsing baseline only: 13.3 and 13.5)*.
- **Policy:** there is no setting that turns hybrid off for a strict endpoint. For browsing, the switch is the
  feature; a runtime "classical only" toggle is not built, because it would be the downgrade lever decision 2
  forbids.

**Weakening check, said in advance.** The ClientHello grows by about 1.2 KiB, to about 1.4 KiB for a short server
name (section 11), which is at the edge of one TCP segment; a longer name goes over. Any
test or budget this trips (a size budget on an image, a packet-count assertion, a timeout in a TLS scenario) is
listed in the PR body with its reason, not adjusted quietly.

## 7. The seam for the next rung (trust store and clock)

`docs/RESEARCH-2026-12-05-trust-store-FINDINGS.md` proposes a versioned root store, a custom certificate verifier
with a date callback, and a confirmed clock; its fact-check (relay 563,
`Plans/RETURN-2026-12-05-trust-store-factcheck-atlas.md`) **failed five of six sections** and says to correct the
research before it is a build specification. What survives the fact-check is the direction: a custom verifier, a
confirmed clock, explicit owner control. So this rung commits to no detail of that design. It leaves exactly two
functions, `tls_policy::verifier` and `tls_policy::clock`, each with one implementation that is today's behaviour
moved, and these properties for the next rung to rely on:

- both configurations get their verifier and their clock from those two functions and from nowhere else (the same
  source guard as for groups);
- the verifier is passed as `Arc<dyn ServerCertVerifier>`, so a verifier that knows distrust dates, constraints or a
  new certificate type is a new implementation of the trait, not a change to either configuration;
- `Negotiated` has room for what the verifier learns (which root, whether the clock was confirmed) without a
  format change, because it is an in-memory struct and not a stored one.

This rung does **not** change the fixed 2026-05-30 date, the roots, or revocation.

## 8. Fault containment and invariants

- **I-14:** no driver, no DMA, no interrupt path. Not applicable; stated so the reviewer doesn't look for it.
- **I-12:** the two shares and the secret get a hand-laid oracle (1.2).
- **I-2:** section 6's kill-switch.
- **The research's contract P** (a policy floor can't be lowered by an untrusted caller, peer, error or rollback):
  this rung is its first real consumer. In TLS it means: a peer can't move a strict connection to classical (strict
  offers nothing else), an error can't (no retry path exists), and a caller can't weaken a profile it was handed
  (a `Policy` is made only by `tls_policy`, and `Strict` has no setters). Whether P becomes a ledger row is the same
  question 2b's plan raises; the guards above exist either way.
- **Concurrency:** none added. If 1.0 forces a handshake thread, that rung consults the pitfall bank.

## 9. Decisions needed

1. **Compose the group ourselves, or move to `rustls-rustcrypto` 0.1.0-pre.0 if it has one?** I recommend composing
   it, unless 1.0 finds the newer provider has a hybrid group *and* its ML-KEM is the backend rung 0b qualified.
   Moving a two-year-old alpha provider to a pre-release in the same rung changes every TLS primitive at once, which
   is a re-qualification of its own.
2. **The independent peer:** OpenSSL 3.5+ on the host plus a committed transcript (recommended), or the AWS-LC
   provider as a dev-dependency. *Decided and then tightened: see section 12 item 2 and 13.6 (both replay fixtures
   are required).*
3. **The backend's unwiped temporaries and constant-time evidence, for key exchange.** Recommend: timing evidence
   on our hardware is required before 1.4; the unwiped temporaries are accepted as a named residual for
   per-connection key-exchange secrets, and a patched vendored backend is required before any *long-lived* ML-KEM
   key exists (none is planned). This relaxes a recorded requirement for one use, so it may be J.c.'s.
4. **Where "classical" is shown.** This rung makes the fact available. Recommend the page-info view and the broker's
   log as the first two consumers, as their owners' work.
5. **TLS 1.2 in the broker.** It stays for browsing (most of the web still needs it for some sites) and is refused
   under `Strict`. Recommend no change to that here; the research's rung 3b (cipher policy) is where it is revisited.

## 10. What this note has not established

- The stack a hybrid handshake needs on the user target.
- Whether `rustls-rustcrypto` 0.1.0-pre.0 has a hybrid group.
- The group's layout from the specification's own text (read so far only as rustls implements it).
- Whether OpenSSL 3.5+ can be built or installed on the gate's hosts.
- The size each image grows by.
- How servers and middleboxes on the real web treat a two-segment ClientHello from our stack. The research has no
  measured figure either.

## 11. First results of rung 1.0 (2026-12-06, same day)

Three of 1.0's four items were tried before the design read, because none depends on a decision.

**1. `rustls-rustcrypto` 0.1.0-pre.0 has no hybrid group.** The crate archive was fetched from the registry and
searched: no ML-KEM dependency and no `X25519MLKEM768` in `Cargo.toml` or `src/`. Its dependencies are a full step
on from ours (`x25519-dalek` 3, `ed25519-dalek` 3, `sha2` 0.11, `getrandom` 0.4). So decision 1 has only one
answer today: **compose the group ourselves**, and moving the provider is a separate, larger change.

**2. The handshake's stack, on the host.** A throwaway spike (not in the repo) ran a rustls 0.23.47 client
handshake with the pinned provider and `pq-core` against an in-process server, on a painted thread stack, in a
release build on this x86-64 host, using `libneo`'s test certificate and fixed date:

| Client configuration | Stack high-water | Group negotiated | First flight |
|---|---|---|---|
| Classical, one suite (the `libneo` shape) | 13,978 bytes (13.7 KiB) | X25519 | 214 bytes |
| Hybrid, one suite | 45,370 bytes (44.3 KiB) | X25519MLKEM768 | 1,400 bytes |
| Classical, all suites (the broker's shape, 1.3 only) | 13,978 bytes | X25519 | 230 bytes |
| Hybrid, all suites | 45,370 bytes | X25519MLKEM768 | 1,416 bytes |

What this does and doesn't show:
- **The hybrid handshake costs about 31 KiB more stack than the classical one**, and the whole client handshake,
  certificate check included, peaked at 44.3 KiB.
- On a 64 KiB main stack that leaves about 19 KiB for everything the caller already has on its stack when it
  starts the handshake. **That is a thin margin, and it is a host number:** the user target has its own flags and
  the images' own optimisation levels, and `libneo`'s unbuffered connection is a different call path from the
  buffered one the spike used. The target measurement in 1.4 is still required; the host number says the stack fix
  (a handshake thread, or a larger stack for processes that do TLS) should be planned for, not hoped away.
- The hybrid handshake completed against a server built from the same code. That is self-agreement and proves
  nothing about the bytes; rung 1.3 is the independent peer.
- The spike's group was about 40 lines, which supports the size estimate in section 3.

**3. The specification's text could not be fetched from here.** `www.ietf.org`, `datatracker.ietf.org` and
`www.rfc-editor.org` are refused by this environment's network policy (the proxy answers 403 to the connection).
So the layout in section 3 is still "as rustls implements it". Two ways forward, for the PM:
- the hosts are added to this seat's environment (one approval by J.c.); or
- another seat or the PM fetches `draft-ietf-tls-ecdhe-mlkem` and RFC 7748 raw and commits them under
  `third_party/`, the way the ACVP vectors were.
For X25519's test vectors there is a raw source already on disk: `x25519-dalek` 2.0.1's own test file in the cargo
registry carries RFC 7748's vectors. I'd still rather read the RFC itself for an oracle.

**4. Not done:** the stack on the user target.

## 12. Decided (the PM, 2026-12-06)

The PM answered section 9; Jarvis reads this design as relay 601.

1. **Compose the group ourselves.** The condition was "unless `rustls-rustcrypto` 0.1.0-pre.0 already has it on our
   qualified backend"; section 11 found it has no hybrid group and no ML-KEM dependency.
2. **The independent peer is OpenSSL 3.5+ on the host plus a committed transcript.** The gate stays hermetic: the
   transcript is what the gate checks.
3. **J.c. decided** (recorded in `Plans/DECISION-2026-12-04-ot129-post-quantum.md`): the backend's unwiped
   temporaries are accepted as a **named residual for per-connection key-exchange secrets only**. Timing evidence is
   still required before 1.4. Long-lived secrets keep the full rule. The residual is named in the PR body and in the
   inventory.
4. This rung makes "classical" available; its consumers show it.
5. TLS 1.2 stays for browsing and is refused under Strict.

Rung 1.1 was built the same day (`Plans/RETURN-2026-12-06-seat-q-pq-1-1-tls-policy.md`). Rung 1.2 waits for relay
601 and for the group's specification text (section 11, item 3).

## 13. Changes after the design read (relay 601, Jarvis, 2026-12-06)

Jarvis read the plan at `394088b2c` (`Plans/RETURN-2026-12-06-pq1-design-jarvis.md`). The byte layout and the
oracle design passed; he read the layout in the specification's raw text, which I could not fetch. Five points
failed as a build specification. All five are accepted. **Where this section and sections 4 to 6 differ, this
section is the specification.**

**The layout is now confirmed from the specification, by him, not by me.** He fetched
`draft-ietf-tls-ecdhe-mlkem-05` raw (SHA-256 `56e71ec9ebb07d649ba7b9af17b9386156f273de93dcdeb6f27bd534c2aca3c2`),
§§4.1 to 4.3: client share = encapsulation key then X25519 key, 1216 bytes; server share = ciphertext then X25519
key, 1120 bytes; the secret given to TLS = ML-KEM secret then X25519 secret, 64 bytes, with no length prefix, hash
or XOR inside it. The TLS group number is `0x11ec`. **`pq-core`'s registry identifier `0x0302` is ours and never
goes on the TLS wire.** He reports the draft has been published as an RFC; I have not seen it, so the oracle pins
the draft revision and hash above until the raw file is committed under `third_party/`.

### 13.1 X25519's validity checks are ours (point 1)

The provider's X25519 checks only that the peer's share is 32 bytes (`rustls-rustcrypto` 0.0.2-alpha,
`src/kx.rs:29`). A share of 32 zero bytes gives an all-zero X25519 secret, which silently removes the classical
half; the specification requires that to be refused. So the composition does not delegate this:

- after the X25519 operation and **before** concatenation, the 32-byte X25519 secret is compared with zero **in
  constant time** and the handshake fails if it is zero;
- on both sides (client `complete`, server `start_and_complete`) **and** in the hook that completes the classical
  share alone (`complete_hybrid_component`);
- the check is on the X25519 half, not on the 64 bytes together, since the ML-KEM half is not zero;
- negatives, exactly: a server share `valid ciphertext ‖ 00×32`, a client share `valid encapsulation key ‖ 00×32`,
  and the classical-only completion with `00×32`. A mutation that swaps the two halves must also fail the oracle.

### 13.2 Every random draw can fail, and none panics (point 5)

The provider's X25519 key generation draws through `rand_core` 0.6's `OsRng`, which **panics** if the random source
fails (`x25519-dalek` 2.0.1 `src/x25519.rs:94`; `rand_core` 0.6.4 `src/os.rs:61`). So the hybrid group cannot reuse
the provider's X25519 `start`. Instead:

- the group draws the X25519 private key itself, through the same fallible `Entropy` the ML-KEM seed uses, and
  calls `x25519-dalek` for the arithmetic (already in the lockfile; a direct dependency of `libneo` behind
  `tls-hybrid`). No primitive is written here;
- the four draws are: the client's ML-KEM seed, the client's X25519 key, the server's X25519 key, and the server's
  encapsulation randomness. **Each has a test that fails that draw and only that draw**, and asserts an error
  result: no panic, no retry, no reuse of an earlier key, no fixed key, no weaker group;
- **with `tls-hybrid` on, the standalone X25519 group offered for browsing is this fallible one too**, with the
  zero check. With the feature off, the provider's X25519 is unchanged, panic included: that is today's behaviour
  and the kill-switch keeps it. It is named in the RETURN as a known defect of the classical path.

### 13.3 Exactly what is sent, per feature and profile (point 2)

| `tls-hybrid` | Profile | Groups offered (`supported_groups`, in order) | Key shares sent | Versions |
|---|---|---|---|---|
| off | Browsing | X25519, P-256, P-384 | X25519 | as the record layer allows |
| off | Strict | **none: `PolicyError::StrictUnavailable`, returned before any connection object exists** | none | none |
| on | Browsing | X25519MLKEM768, X25519, P-256, P-384 | X25519MLKEM768 **and** X25519. rustls adds the classical share itself (`src/client/hs.rs:301-305`) because X25519 is also configured; it reuses the hybrid's X25519 key. | as the record layer allows |
| on | Strict | X25519MLKEM768 only | X25519MLKEM768 only: no classical group is configured, so rustls adds no second share | 1.3 only |

- **The "same hello as before" promise is for Browsing with the feature off, and only that.** Rung 1.1 built it so
  (strict refuses), and the plan's earlier "both profiles' classical behaviour" was wrong.
- **Tests, added to 1.2:** this whole matrix, read from the ClientHello; a TLS-1.2-only server and a server that
  answers with a HelloRetryRequest for a classical group, both under Strict, each refused; **a count of connection
  attempts after an induced failure (malformed share, bad Finished, certificate error, timeout, random-source
  failure): one, with no second ClientHello**; early data off under Strict; a resumed session under Strict does a
  fresh hybrid exchange.

### 13.4 The seam owns suites too (point 3)

The plan's "the suite list is a parameter set by the caller" let a caller pick suites without naming one. As
built in 1.1, a caller passes only a **record-layer capability**, `RecordLayer::Kernel` or
`RecordLayer::UserSpace`, and `tls_policy` maps it to suites and versions. A caller cannot pass a suite, a group
or a version. Still to add:

- an empty intersection of the record layer's suites and the profile's floor is an error, not an empty offer;
- the source guard gets **a seeded negative control for each thing it forbids** (a provider built in place, a
  group or suite assignment, a version list, a verifier, a clock): each is planted in a copy of the source and the
  guard must fail on it. This is added to 1.1's test with this revision;
- the test server in `libneo::tls` builds from the seam as well (done in 1.1).

### 13.5 The ClientHello comparison is of the bytes (point 4 of the read)

Rung 1.1's first test compared fields and dropped the random ones. Jarvis showed a byte comparison is feasible,
and it is the stronger test, so 1.1's test is rebuilt:

- the random source is fixed for the whole capture: rustls takes its random, session id and extension-order seed
  from the provider's `secure_random`, and X25519's key comes from a separate draw, so **both** are replaced, the
  second by a test-only group that injects the private key and uses the real X25519 arithmetic;
- the hook for this is an internal function of `tls_policy` that takes the base provider as an argument. It is not
  exported from `libneo`; the test crate reaches it because it compiles the module by path. No deterministic
  random source exists in any product build;
- the baseline is **committed bytes**, captured from the frozen copy of the old code, so the new code can't
  produce both sides. The test asserts three things: two captures of the old code agree with each other; the old
  code equals the committed bytes; the new code equals the committed bytes. Nothing is masked;
- dependency and feature identity is a separate test (the rung 0b tripwire), since equal hellos can't show it.

### 13.6 The independent peer (point 5 of the read)

A passive capture of someone else's handshake can't complete a new one: the ciphertext is for another key and the
transcript is bound to other bytes. So:

- **A pinned OpenSSL 3.5 build** (exact version and source hash recorded) is used **only to make fixtures**. The
  gate's hosts have 3.0.13 and are not changed.
- **Client fixture:** our client, with a recorded test-only random stream, handshakes with `openssl s_server
  -tls1_3 -groups X25519MLKEM768` over a fixture certificate valid at the fixed clock. Every byte both ways is
  recorded. **The gate replays it:** the same random stream gives the same ClientHello, the server's recorded
  flights are fed in, and our client must verify the certificate and the Finished and decrypt the recorded
  application data. A second replay with one byte of our key share changed must fail.
- **Server fixture:** the same in the other direction, `openssl s_client` against our test server with a recorded
  random stream, replayed into our server.
- **Acceptance:** rung 1.3 is not cleared, and 1.4 not entered, without both recorded exchanges. A developer
  without the 3.5 build sees the live test skipped with a notice; the replay tests never skip.
- Whether OpenSSL 3.5 can be built in this seat's container is not yet tried.

### 13.7 Order

1.1's test is rebuilt to 13.5 now. 1.2 follows 13.1 to 13.4. Nothing else in sections 1 to 12 changes.
