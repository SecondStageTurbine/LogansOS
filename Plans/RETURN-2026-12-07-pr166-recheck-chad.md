<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 568 narrow re-check, #166 B-9 property-testing pilot (Chad)

Reviewed head: `97e0a7f65` (`origin/claude/b9-property-tests-pilot`), rebased onto `origin/main` in four commits.
Return branch: `codex/pr166-recheck-chad`.
Dispatch read: `Plans/DISPATCH-2026-12-06-relay-636-m1d-m1e-m1h-workingset.md` as requested; the #166 checklist is
Section 568 of `Plans/DISPATCH-2026-12-06-relays-565-567-pr182-pr183.md`.
RAG: not used; direct git/file inspection was sufficient.

## Verdict

| Check | Status |
|---|---|
| 1 — pilot directory removed and no active build/CI references | **PASS** |
| 2 — diff restricted to the lockfile and the two crates; dev-only `proptest`; no shipped path change | **PASS** |
| 3 — relay-568 property evidence remains intact after cleanup | **PASS** |
| 4 — no weakened tests; lockfile scope | **PASS** |
| 5 — ignored `action_log_core::verify` overflow regression | **PASS** |

## Checklist

### 1 — PASS: `tools/b9-property-pilot/` is gone from the committed tree.

`git ls-tree -r --name-only HEAD` contains no `tools/b9-property-pilot/` path. A tracked-tree search has no
`b9-property-pilot` match in `Cargo.toml`, `Cargo.lock`, `.github`, `userland`, or `tools`. The workspace members remain
the normal crates (`Cargo.toml:4-30`), and there is no pilot entry in the lockfile or CI. The old path appears only in
historical Plans prose, including the prior FAIL record; it is not an active build reference.

### 2 — PASS: the rebase has the exact allowed production diff and keeps `proptest` dev-only.

`git diff --name-status origin/main...HEAD` lists only:

- `Cargo.lock`
- `userland/action-log-core/Cargo.toml`, `src/lib.rs`, `src/properties.rs`
- `userland/arthur-view-core/Cargo.toml`, `src/lib.rs`, `src/properties.rs`

Both manifests put `proptest` under `[dev-dependencies]`, disable default features, and request only `alloc` and
`no_std` (`userland/action-log-core/Cargo.toml:11-16`; `userland/arthur-view-core/Cargo.toml:10-15`). The feature
trees for both packages show only `proptest feature "alloc"` and `proptest feature "no_std"` under dev-dependencies.
The lockfile records the dependency from each affected crate (`Cargo.lock:52-57`, `:189-193`) and the expected
`proptest` transitive packages (`Cargo.lock:1925-1938`).

The only lib changes are test-gated `std` and property-module declarations (`userland/action-log-core/src/lib.rs:292-298`;
`userland/arthur-view-core/src/lib.rs:269-275`); no shipped code path changes.

### 3 — PASS: cleanup is complete and the standing properties remain meaningful.

The former standalone APK1/F2 harness is deleted at `97e0a7f65`, while the adopted AVM2/NAL1 properties remain beside
their crates. They still assert round trips and canonical, in-bounds acceptance (`userland/action-log-core/src/properties.rs:402-426`;
`userland/arthur-view-core/src/properties.rs:348-365`), use fixed seeds and shrinkable strategies
(`userland/action-log-core/src/properties.rs:561-575`; `userland/arthur-view-core/src/properties.rs:424-439`), and the
re-run passed all non-ignored properties.

### 4 — PASS: no existing test was weakened and the lockfile scope is unchanged.

The diff adds property modules and test-only wiring but does not modify existing test modules or CI. The lockfile diff
adds only the two crate dependency edges and `proptest` plus `core_detect`, `rand_xorshift`, and `unarray`
(`Cargo.lock:56`, `:192`, `:458`, `:1925-1938`, `:2012-2020`, `:2639-2644`); no `ephyra` entry or unrelated package
version change is present.

### 5 — PASS: the ignored overflow regression remains present and correctly documented.

The ignored test still builds the `u64::MAX` rotation-marker case and checks the expected 128-byte log
(`userland/action-log-core/src/properties.rs:588-621`). The underlying overflow remains at `head.records += 1`
(`userland/action-log-core/src/lib.rs:286`), so the test is intentionally ignored pending its separate fix. The test
suite run passed with exactly 19 passed and 1 ignored in `action-log-core`, and 12 passed in `arthur-view-core`.

