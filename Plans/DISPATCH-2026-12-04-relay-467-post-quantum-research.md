<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — relay 467 (Jarvis): post-quantum cryptography, research (OT-129, research only, no code)

MODEL: GPT-6.1-Sol. EFFORT: high. This is a research job across our whole tree, the standards and the Rust crypto
libraries. It needs exact reading of specifications, licences and audit reports.

WORKTREE: your own worker folder (never another coder's, never the repo root).
BRANCH:   `codex/post-quantum-research-jarvis` (`git fetch origin && git checkout -B codex/post-quantum-research-jarvis origin/main`)
READ:     `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-04-relay-467-post-quantum-research.md`

## Why
J.c. (2026-12-04): *"Can we move to post-quantum cryptography?"* and, to the PM's plan, *"go."* The OS is meant to
be the most advanced of its kind, so its key exchange and its signatures should hold against a quantum computer.
The threat that is live today is "record now, decrypt later" on network traffic. A forged signature only matters
once such a computer exists, but a verifying key baked into installed systems is hard to change afterwards.

## Deliver
`docs/RESEARCH-2026-12-04-post-quantum-FINDINGS.md`, first line `<!-- SPDX-License-Identifier: CC-BY-4.0 -->`, with
these sections.

### 1. Inventory: every place we use asymmetric cryptography
Search the tree (kernel, userland, tools, `third_party/`, the browser closure) and list each use, with `file:line`:
- key exchange and key agreement (TLS, WPA, anything else);
- signatures made or verified (updates, images, manifests, boot, packages, certificates);
- anything that stores or wraps a key with a public-key scheme.

For each, give the algorithm, the library and its version, whether it's in a product image today or only planned,
and who the other party is (a web server, our own update server, nobody).

### 2. Inventory: symmetric cryptography and hashing
List each cipher, MAC, hash, KDF and password hash in use, with its key or output size and `file:line`: the vault
(`docs/ADR-075-cap-bounded-password-vault.md`), WPA (`docs/ADR-051-phase-7.5-wpa-crypto.md`), NeoFS, the action
log, the RNG. Say which already meet a 256-bit key or 128-bit post-quantum security level, and which don't (a
128-bit key, a truncated tag, a short hash).

### 3. The standards, exactly
- ML-KEM (FIPS 203), ML-DSA (FIPS 204), SLH-DSA (FIPS 205): parameter sets, key, ciphertext and signature sizes,
  and the security level of each. Take the numbers from the published standards, fetched raw, not from a summary.
- Hybrid key exchange in TLS 1.3: the named group in use (X25519 with ML-KEM-768), its code point, its status as a
  standard, and which servers and clients deploy it.
- Hybrid and composite signatures: what exists as a standard or a stable draft, and what is still moving.
- Post-quantum state for WPA3, for X.509 certificates and for UEFI Secure Boot. Say plainly where nothing exists.

### 4. Library survey (the prior-art rule: licence and last commit date for each)
One row per candidate, with licence, last commit date and SHA, `no_std` support, whether it builds for our userland
target, constant-time claims, and any independent audit (who, when, what version):
- the TLS library we use, and its crypto backends: which backend provides the hybrid group, what that backend needs
  to build (a C compiler, assembly, an allocator, an operating-system random source), and whether the backend we
  build with today can provide it;
- pure-Rust ML-KEM and ML-DSA implementations (the RustCrypto crates, `libcrux`, `pqcrypto`, others you find);
- anything already in our tree: `Cargo.lock` names ML-KEM and ML-DSA crates behind a browser feature that is off.
  Say what pulls them in and whether they could be reused.

Rank them for our use. Code may be vendored only under the licences `CLAUDE.md` lists.

### 5. Known-answer tests
Where the official test vectors live (NIST ACVP, the standards' own examples), how to fetch them raw, and which
vectors a byte oracle for each algorithm should pin. Exact bytes come from the raw source.

### 6. A build ladder, in dependency order
Propose rungs, each with its gate and its kill-switch. Expected shape, to confirm or change:
1. hybrid key exchange in TLS, offered first, falling back to the classical group when the server doesn't have it;
2. update and image signing with a classical and a post-quantum signature, both required, designed in before the
   update system ships;
3. whatever §2 found too short;
4. the things with no standard yet, as a watch list.

For each rung give the cost in our units: dependency depth, expected build-gate-diagnose cycles, gate cost, and
the uncertainty. No calendar or person-time estimates.

### 7. Risks and what would prove this wrong
- Size and speed: handshake size, signature and key sizes, effect on the image size budget and on boot.
- The random source: these algorithms need good randomness; say what our RNG path guarantees (OT-122).
- Side channels on the machines we own.
- For each main recommendation, name the test or the finding that would falsify it.

### 8. Decisions for J.c.
The few choices that are his, each with a recommendation and its cost: for example the security level
(ML-KEM-768 or 1024), whether a server without the hybrid group is still allowed, and which signature pair signs
updates.

## Rules
- Research only: no code, no dependency changes.
- Use the project's semantic search for "where is X done" questions if it is up; if not, note it and use grep.
- Mark every claim as read in the source, taken from a summary, or unverified.
- No names or personal details. No model identifiers in the document.

## RETURN
Commit the findings file on your branch, push, and reply with the commit SHA.
