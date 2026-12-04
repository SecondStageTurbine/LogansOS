<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH: Seat Q — post-quantum cryptography, rung 0b: qualify the primitives (OT-129) (2026-12-04)

**J.c. (2026-12-04):** *"Can we move to post-quantum cryptography?"* … *"go."* The decisions are taken:
`Plans/DECISION-2026-12-04-ot129-post-quantum.md`.

Seat Q has one lane: make ML-KEM-768 and ML-DSA-87 available to our userland as qualified, tested code, so the
TLS and signing rungs can build on them. **This rung is host-only: no kernel change, no QEMU gate.**

**Branch:** `claude/ot129-pq-0b-primitives`, from `origin/main`.

## Read first (`git fetch origin && git show origin/main:<path>`)
- `CLAUDE.md`. Read closely: the prior-art survey rule (licences, last commit dates, vendoring under
  `third_party/`), the byte-oracle rule and its corollary (exact bytes from the raw source, never a summarizing
  fetch), the kill-switch, "No human-labor time estimates", and the close-gate.
- `Plans/DECISION-2026-12-04-ot129-post-quantum.md`.
- `docs/RESEARCH-2026-12-04-post-quantum-FINDINGS.md`: §3 (the standards and sizes), §4 (the library survey and
  ranking, and the TLS backend finding), §5 (the test vectors and how to fetch them), §6 rung 0b, §7 (risks and
  falsifiers), §7a (the policy seam and the build-time inventory).
- `docs/OPEN-THREADS.md`: OT-129, OT-122 (the random source; Seat K owns it).

## Phase 1: a short plan, as a comment on a draft PR
- Which implementation you take for each algorithm, from the research's ranked candidates, re-checked today:
  licence, last commit date and SHA, `no_std` and allocator needs, how it gets randomness, and its constant-time
  claims. The research read these once; you verify them against the source before you depend on them.
- Whether you vendor or take a registry dependency, and what the closure adds to `Cargo.lock`.
- Anything in the decision record you think is wrong, with the evidence.

## Phase 2: build
1. **A small crate that wraps the chosen implementations** behind our own narrow interface: key generation,
   encapsulate and decapsulate for ML-KEM-768; key generation, sign and verify for ML-DSA-87. Callers never name a
   backend. Randomness is passed in by the caller, so nothing here reads a random source by itself, and a failing
   source is an error that propagates, never a fallback.
2. **Known-answer tests from the official vectors** (the research's §5 says where they live). Fetch them raw with
   `git` or `curl`, record the source URL and commit, and pin them as fixtures. Cover key generation, both
   directions of each operation, and the negative vectors (a modified ciphertext, a modified signature, a wrong
   key, wrong lengths).
3. **An independent byte oracle** for the encodings we will store or send: the public key, the ciphertext and the
   signature layouts, hand-laid from the standard, asserted against the code.
4. **The target build:** the crate builds for both of our userland targets with no `std`, and you report its code
   size and its peak stack use for each operation. The research flags stack size as a risk.
5. **The build-time cryptography inventory, first version** (§7a item 2): a generated, checked list of the
   algorithms and key sizes this crate adds, with a host test that fails when the crate's closure gains an
   algorithm the list doesn't name. Keep it small; later rungs extend it to the whole image.
6. **The policy seam, first version** (§7a item 1): the algorithm identifiers and the version field every later
   format will carry, as one small `no_std` module with its byte oracle. No consumer yet.

## What it must not do
- Nothing ships a secret from this crate in a product image yet. It is behind a feature that is off, and no image
  enables it. Rung 0a (the random source) must be qualified first.
- No change to the TLS provider or to any existing cryptography. That is rung 1.
- No hand-written cryptographic primitive. If no candidate qualifies, stop and report.
- No GPL, LGPL or AGPL code. Vendored code keeps its licence file and records its upstream commit.

## Gate
- Host tests, `fmt`, both clippies, SPDX, and `scripts/worker-close-gate.sh`. State what `gate-plan` says; a new
  workspace crate touches `Cargo.toml` and `Cargo.lock`, so expect the full tier on the PR run even though the
  code is host-only.
- **Kill-switch:** with the feature off, the product userland is unchanged. Show it.
- The prior-art table in the PR body.

## Review
Report the head, the run URL and the close-gate result as a PR comment. It gets a cross-family code review and a
security read (a DeepSeek reviewer, or a Codex reviewer on Daybreak Blue).

**After this rung:** rung 2a (the signed-manifest contract, host-only) is yours next; rung 1 (hybrid TLS) goes to
the seat that owns the network path.

**Disk reclaim:** you work in a cloud session, so there's nothing to reclaim on J.c.'s disk.
