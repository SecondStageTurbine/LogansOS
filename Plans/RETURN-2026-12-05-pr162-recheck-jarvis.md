<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 545 / PR #162 narrow re-check — Jarvis

Reviewed `922612e9778789f34c9742b952f47e1b37c39da4`, as requested, against the two relay-523 FAILs in `Plans/RETURN-2026-12-05-pr162-pq-0b-review-jarvis.md`. The diff from `c25e61b9` is empty for `userland/pq-core` and `tools/pq-logic-tests`. All code references below are at the reviewed head. No other relay-523 items or relay-524 security findings are re-adjudicated here.

## 1. Kill-switch regression guard incomplete — CLOSED / PASS

`pq` remains off by default and all four dependencies remain optional and gated by it (`userland/pq-core/Cargo.toml:12-24`); the existing default/optional/dependent checks remain at `tools/pq-logic-tests/src/inventory.rs:293-321`.

The missing automated feature comparison now exists: `resolved_features` runs locked workspace `cargo tree` with and without the two PQ crates and records package/version/features (`tools/pq-logic-tests/src/inventory.rs:326-355`). The regression test compares the results and rejects differences outside its exact allow-list (`:384-408`); the negative fixture checks that a shared `sha2` feature leak is reported (`:414-431`).

This closes the missing regression-guard finding, with a correction to the earlier equivalence claim: a workspace build including PQ tests is **not byte-identical**. It adds `subtle/const-generics` and `typenum/const-generics`, explicitly documented and pinned by the assertion (`:396-406`; `Plans/RETURN-2026-12-04-seat-q-pq-0b-phase2.md:166-175`). This is a comparison of current resolutions with/without PQ, not a historical baseline for arbitrary unrelated workspace edits.

## 2. ML-DSA stack budget not enforced on callers — CLOSED / PASS for this host-only rung

Every public ML-DSA operation now requires `StackBounds` and checks remaining stack: keygen at `userland/pq-core/src/mldsa87.rs:101-108`, verifying-key derivation at `:113-118`, signing at `:133-144`, and verification at `:188-202`. `require` returns `StackTooSmall` below the budget (`:67-78`); the budgets remain 320 KiB for keygen/sign and 160 KiB for verify (`:28-36`). Large workers are private and non-inlined, so their frames are entered after the check (`:124-125,147-153,205-211`).

The tests cover refusal with a declared 64 KiB remaining stack, zero entropy consumption on refusal, and the distinction between verification and signing budgets (`tools/pq-logic-tests/src/stack.rs:144-191`). A real 128 KiB thread returns errors normally (`:198-224`), and the measurement test holds the published budgets (`:107-136`). Measured here: key derivation 219,351 bytes, signing 214,903 bytes, verification 106,134 bytes.

The enforcement has an explicit caller contract: bounds must describe the current thread (`userland/pq-core/src/mldsa87.rs:43-64`). These public constructors accept caller-supplied values; this is not independent discovery or authentication of mapped stack memory. Wrong bounds can defeat the check, as the implementation report acknowledges (`Plans/RETURN-2026-12-04-seat-q-pq-0b-phase2.md:186-188`). A product caller still needs to obtain truthful current-thread bounds. The original advisory-only API gap is closed; no image integration is certified here.

## Validation

Executed in an isolated worktree at the exact reviewed head:

- `cargo test -p pq-logic-tests --release inventory:: -- --nocapture` — 7 passed.
- `cargo test -p pq-logic-tests --release stack:: -- --nocapture` — 5 passed.
- Mutation check: temporarily enabled `sha2/std` in `tools/pq-logic-tests/Cargo.toml`; the actual workspace comparison failed (exit 101) on `sha2 v0.10.9|oid -> oid,std` and additional `crypto-common`/`digest` changes. Restored the manifest afterward.

Both original FAILs are closed within the stated scope and contracts.
