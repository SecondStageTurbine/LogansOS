<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 523-524: #162, OT-129 rung 0b, ML-KEM-768 and ML-DSA-87 for userland (2026-12-05)

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail. Push each RETURN to its named branch
(`git fetch origin && git checkout -B <branch> origin/main`).

- **PR / head:** #162, `167461d1` on `claude/ot129-pq-0b-primitives` (host-only; no kernel, syscall or image change;
  full-alone because of `Cargo.toml`/`Cargo.lock`). CI green on that head per the seat.
- **Decision it implements:** `Plans/DECISION-2026-12-04-ot129-post-quantum.md`. Dispatch:
  `Plans/DISPATCH-2026-12-04-seat-q-post-quantum-0b.md`. Evidence: `Plans/RETURN-2026-12-04-seat-q-pq-0b-phase2.md`.
- **What it adds:** `userland/pq-core` (ML-KEM-768 and ML-DSA-87 behind one byte-array interface, feature `pq`, off by
  default, in no image; caller-supplied randomness; seed-only private keys); `suite.rs` (algorithm identifiers and a
  4-byte version tag, with a byte oracle); `crypto-inventory.json` with a closure check; NIST ACVP vectors under
  `third_party/acvp-vectors` (402 cases, hashes pinned); `tools/pq-logic-tests`; `tools/pq-target-probe`.

## Section 523: Jarvis, the code
**MODEL** GPT-6-Luna, **EFFORT** high. Why: contained userland crypto code, no SMP core, no new syscall.
- [ ] **Vectors:** the 402 ACVP cases are the raw NIST files (extraction script committed, hashes pinned), and the 222
  that bypass `pq-core` are honestly the ones needing an expanded key or the internal interface. Name any case whose
  expected value is not from the raw file.
- [ ] **Interface:** byte lengths checked on every input; a short or long buffer is an error, never a panic or a
  truncation; no API exposes an expanded private key.
- [ ] **Randomness:** a failing source is an error on every path, never a fallback or a zero seed. Name any path that
  can proceed without entropy.
- [ ] **Byte oracle:** `layout_oracle.rs` and `suite.rs`'s worked example are hand-laid, independent of the writer.
- [ ] **Kill-switch:** `pq` off by default; every dependency optional behind it; `cargo tree` for every other crate
  unchanged. Check the test that proves each.
- [ ] **Stack:** the measured ML-DSA-87 stack (205-220 KiB) exceeds the 64 KiB main stack; say whether the published
  budgets and the test holding them are enough to stop a later caller from running it on the main stack.
- [ ] **Prior-art survey:** licences, versions, commit SHAs and dates in the PR body hold; nothing GPL; the inventory
  matches the dependency closure.
- [ ] Nothing weakened (the five `#[allow(deprecated)]` are test-only).
**RETURN:** `Plans/RETURN-2026-12-05-pr162-pq-0b-review-jarvis.md` on `codex/pr162-pq-0b-review-jarvis`.

## Section 524: Dexter, the security read
**MODEL** DeepSeek. Start with one line saying this is the security read.
1. **Secret handling:** seeds and shared secrets are zeroized on drop on every path (including errors), never
   logged, never in `Debug` output, and not copied into a non-zeroized buffer.
2. **Constant time:** no branch or index on secret data in `pq-core`'s own code; for the pinned backends, say what
   they claim and whether anything in our wrapper undoes it.
3. **Decapsulation failure** follows FIPS 203's implicit rejection (no distinguishable error on a bad ciphertext).
4. **Verification** rejects every malformed signature and key without panicking; the negatives cover it.
5. **Supply chain:** the pinned crate versions and checksums in `Cargo.lock`, and that nothing in the closure builds
   native code or fetches anything at build time.
**RETURN:** `Plans/RETURN-2026-12-05-pr162-pq-0b-security-dexter.md` on `codex/pr162-pq-0b-security-dexter`.
