<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DECISION: OT-129, post-quantum cryptography (2026-12-04)

**Who decided:** the PM, on J.c.'s standing rule of 2026-12-04 (*"don't ask me, just go with the
recommendations"*, `CLAUDE.md`). Each choice below is the research's recommendation
(`docs/RESEARCH-2026-12-04-post-quantum-FINDINGS.md` §8) unless it says otherwise. J.c. can change any of them;
nothing here is built yet.

| # | Question | Decision | Why |
|---|---|---|---|
| 1 | Key exchange on the network | **The hybrid group X25519 with ML-KEM-768**, offered first. | It is the group the web and the other operating systems deploy, so it is the one that interoperates. |
| 2 | A server without the hybrid group | **Allowed for general browsing, and shown as classical** in diagnostics and policy. A strict profile for endpoints we control (our update service, anything sensitive) requires hybrid. **Never retry with post-quantum off after an error.** | Most of the web is still classical. A retry would let anyone on the network force the weaker choice. |
| 3 | Signatures on updates, images and app bundles | **Ed25519 and ML-DSA-87, both required**, over one canonical versioned manifest, from the root metadata down through key rotation and recovery. | **This departs from the research's default (ML-DSA-65).** The research lists ML-DSA-87 as the conservative alternative at a cost of about 1.3 KiB more signature and 0.6 KiB more key. The verifying key is baked into installed systems and is the hardest thing to change later, there is no interoperability constraint on our own format, and J.c.'s rule for a close call is to take what holds up longest. |
| 4 | Where the algorithms come from | **Qualify small, maintained pure-Rust implementations** (the research's ranked candidates), with the official test vectors, an independent byte oracle, a target build and timing evidence, before anything ships. Compare the C-library backend as a route, not as a presumed drop-in. | Our TLS provider can't supply the hybrid group today, and the backend that can needs a C toolchain and platform services our userland doesn't have. No candidate has an audit of our exact closure, so qualification is the gate. |
| 5 | The action log and recovery credentials | **Version both formats. The action log becomes authenticated audit evidence**, with a trusted checkpoint, not only corruption evidence. New recovery secrets carry at least 256 random bits. NeoFS's checksums stay as they are. | J.c. already ruled that Arthur's records are append-only and kernel-enforced. A log an attacker can rewrite undetected doesn't meet that. A filesystem-wide hash migration isn't justified for checksums. |
| 6 | A third, hash-based signature (SLH-DSA) | **Not required for routine updates.** Kept as a measured option for the offline root and recovery. | It guards against a flaw in the lattice family, but its signatures are about 30 KiB and a third required signature is a new cross-cutting rule. |

## How the OS is shaped for it (the research's §7a)
| Idea | Decision |
|---|---|
| Algorithms as policy, chosen in one place | **Build the policy seam now**, with the first consumer (TLS). Every stored format gets an algorithm identifier and a version. One rule against downgrade: an authenticated policy epoch that no untrusted caller, peer, error or rollback can lower. |
| A cryptography inventory | **Build-time inventory now**, checked in CI: an undeclared algorithm fails the gate. The Settings view comes later. |
| Classical connections | As decision 2: prefer hybrid, allow classical for browsing, label it, strict where we control the endpoint. |
| Signatures from boot | **Design signed admission now, build it before the update system ships.** We state the trust start honestly: the firmware's own boot check has no post-quantum mode, so our chain starts at our loader. |
| Key lifetime and erasure | Handled with each consumer, not as its own build. |
| Holding private keys | **A userland key service** that signs and decrypts on request and never exports a key, bounded by capabilities like the vault. A TPM is optional and later. Keys don't live in the kernel long-term. |

**Ledger:** the research proposes two contracts, P (the policy floor can't be lowered) and K (keys aren't
exportable, and authority ends on lock or revoke). The ledger has 18 rows and is due a consolidation, so the first
build states whether P and K fit under existing rows (I-12, I-15, I-2) or need rows of their own, with guards.

## Order of work
1. **0a, the random source** (OT-122, Seat K's #139). Nothing post-quantum ships a secret before it is qualified.
2. **0b, qualify the primitives** (host only, no QEMU gate): a new seat, now.
3. **1, hybrid TLS**, and **2a, the signed-manifest contract** (host only), after 0b. They don't depend on each other.
4. **2b, signed admission** with the update system; **3a**, the versioned local formats.
5. **4, the watch list:** Wi-Fi, public certificates and firmware have no deployable post-quantum mode yet.

## What we don't claim
A post-quantum key exchange is not post-quantum authentication: web certificates stay classical until the public
roots change. A post-quantum check in our loader over classical firmware is not a post-quantum boot chain.

## Note for rung 1 (from Seat D, 2026-12-04)
There are two TLS client configurations today, built from the same crates:
- `userland/libneo/src/tls.rs` (`provider`, `client_config`): TLS 1.3 only, one cipher suite, with secret
  extraction for the kernel's record-layer offload;
- `userland/fetch-broker/src/tls.rs` (`config`): the browser's network path, the provider unmodified, TLS 1.3 and
  1.2, the record layer in user space.

Neither sets its key-exchange groups, so neither offers a hybrid group. `fetch-broker` depends on `libneo`, so
rung 1 puts one shared provider-and-policy function in `libneo` and has both configurations call it. That is the
"algorithms chosen in one place" seam, and it stops the two from drifting apart. The decision's strict profile
also means TLS 1.2 is refused wherever hybrid is required.

## Update, 2026-12-04 evening: authentication is no longer the part that can wait
J.c. sent Cloudflare's announcement (read from the page, blog.cloudflare.com/project-quantum-leap, fetched raw):
- It moved its "fully post-quantum" date from 2029 to **2027**. The stated reason is AI-accelerated research into
  breaking classical cryptography, and a joint statement the day before from the NSA, CISA and the Office of the
  National Cyber Director that industry should upgrade "expeditiously".
- 73% of human connections to its network already use post-quantum key exchange. Those connections still prove
  identity with classical certificates.
- Its plan for certificates is Merkle Tree Certificates: a pilot with Chrome is done, and it plans to issue the
  first ones in early 2027.

What changes for us:
1. **Signing moves up.** The research and this record treated signatures as the less urgent half ("a forged
   signature only matters once such a computer exists"). The people closest to the problem have stopped saying
   that. Rung 2a (the signed-manifest contract) starts as soon as rung 0b gives it a signature primitive, in
   parallel with rung 1, not after it. The choice of ML-DSA-87 for our own signatures stands.
2. **The watch list gets a date.** Post-quantum web certificates were listed as "no deployable mode yet". Merkle
   Tree Certificates may reach real servers during 2027. Rung 1's design keeps the certificate verifier behind the
   same policy seam as the key exchange, so a new certificate type is an addition, not a rewrite. A research relay
   on the certificate format follows when its specification is stable.
3. **Nothing here changes the hybrid choice** for key exchange.

## Requirements before `pq` goes into any image (from the reviews of #162, 2026-12-05)
Recorded by Seat Q from relay 524 (Dexter, the security read) and relay 523 (Jarvis). Rung 0b is host-only and
passed; these bind the first rung that links `pq-core` into an image.
1. **Secret temporaries.** The pinned backends wipe their key types on drop but not every secret local: `ml-kem`'s
   by-value seed copy and its decapsulation intermediates, and `ml-dsa`'s signing-loop values. `pq-core` wipes
   what it holds; the rest needs a backend that wipes them or a patched vendored copy.
2. **Constant time.** There is no independent constant-time evidence for the backends, and they are unaudited.
   Timing evidence on our hardware, or an audited backend, comes first.
3. **Stack.** ML-DSA-87 needs 320 KiB of stack to generate keys or sign and 160 KiB to verify. `pq-core` refuses
   with an error when the caller's stack bounds show less. The caller must take those bounds from the kernel's
   description of its own thread.
4. **The random source** (rung 0a) is qualified, as already required above.

## J.c.'s decision, 2026-12-06: unwiped backend scratch values in per-connection key exchange
The qualified ML-KEM backend leaves some of its own temporaries unwiped. **Accepted as a named residual for
per-connection key-exchange secrets only** (rung 1's hybrid group), which are discarded when the connection closes.
Conditions:
- constant-time evidence for the key exchange is still required before rung 1.4 puts it in images;
- long-lived secrets (signing keys, the vault, recovery) keep the full wipe rule, with no exception;
- the residual is named in rung 1's PR body and in the cryptography inventory;
- revisited when the backend wipes its temporaries, or when we patch it.

