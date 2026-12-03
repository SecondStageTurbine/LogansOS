<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #127 S2b browser-closure advisory bumps review

Reviewed head: `claude/s2b-url-libz` at `3353fd36757cd44d9a1037ed2e76b67f87472ba2`.
Raw advisory source: `RustSec/advisory-db` git checkout at `181bf75f2fc981102dbe7e47bd398bf2048cb57d`.

## Checklist

1. **PASS — The advisories are fixed.** The raw advisory tree marks `libz-sys` fixed at `>= 1.1.33` (RUSTSEC-2026-0544) and `url` fixed at `>= 2.5.9` (RUSTSEC-2026-0592). Every changed first-party lockfile now resolves these packages at or above those versions: `layout-smoke` lock lines 1105 and 3275, `mozjs-smoke` line 141, `neo-layout-dom` line 5048, and `stylo-smoke` line 982. The corresponding pin/path changes are in [layout-smoke/Cargo.toml](userland/layout-smoke/Cargo.toml:37), [mozjs-smoke/Cargo.toml](userland/mozjs-smoke/Cargo.toml:83), [neo-layout-dom/Cargo.toml](userland/neo-layout-dom/Cargo.toml:36), [neo-static-page/Cargo.toml](userland/neo-static-page/Cargo.toml:40), and [stylo-smoke/Cargo.toml](userland/stylo-smoke/Cargo.toml:32).

2. **PASS — No closure is missed.** I checked all 11 first-party `userland/*/Cargo.lock` files on `main`, excluding vendored crates' own locks. The only lockfiles containing `url` or `libz-sys` below the fixed versions were `layout-smoke`, `mozjs-smoke`, `neo-layout-dom`, and `stylo-smoke`; all four are updated in this PR. All four now also have `form_urlencoded` 1.2.3 where present. Evidence: those lockfile locations above; the updated path-table entries are `layout-smoke/Cargo.toml:144,199,406`, `mozjs-smoke/Cargo.toml:83`, and `stylo-smoke/Cargo.toml:66,161`.

   Other advisory matches in first-party locks, from the same raw advisory tree:
   - RUSTSEC-2023-0071 `rsa`: locked 0.9.10, patched `>= 0.10.0` (`userland/fetch-broker/Cargo.lock:658-659`).
   - RUSTSEC-2026-0387 `crypto-bigint`: locked 0.5.5, patched `>= 0.7.6` (`userland/fetch-broker/Cargo.lock:134-135`).
   - RUSTSEC-2026-0594 `cookie`: locked 0.16.2 and 0.18.2, patched `>= 0.18.3` (`userland/layout-smoke/Cargo.lock:204-213`; also `neo-layout-dom/Cargo.lock:442-453`). The advisory's affected functions are `PrivateJar::add` and `add_original` on `>=0.14.0,<0.18.3`; exploitation also requires the documented Unix fork/thread conditions.
   - RUSTSEC-2026-0620 `curve25519-dalek`: locked 4.1.3, patched `>= 5.1.0` (`userland/fetch-broker/Cargo.lock:165-166`). The advisory affects x86_64 AVX-512 backend use; other listed backends are unaffected.

   RUSTSEC-2026-0418 for `libz-sys` is already fixed by 1.1.31 (`>=1.1.31`); RUSTSEC-2026-0260 for `arrayref` explicitly marks `<=0.3.9` unaffected. The raw tree also has informational unmaintained advisories for locked `chrono` (RUSTSEC-2026-0543, no patched version), `bincode` (RUSTSEC-2025-0141, no patched version), and `paste` (RUSTSEC-2024-0436, no patched version).

3. **PASS — The vendored trees are the published crates.** I fetched the six published crate archives directly from `static.crates.io` and compared the extracted `url-2.5.9`, `libz-sys-1.1.33`, and `form_urlencoded-1.2.3` trees against `third_party/ot61-browser/vendor/`. Each tree matched byte-for-byte apart from Cargo's generated `.cargo-checksum.json` metadata. The archive SHA-256 values for `url` and `form_urlencoded` match their lockfile checksums (`f00cd2407bb42c0ef17be88d4cf020f5cceffd121665bac9b8b9493a369b3b1a` and `afa489199eaffb1211795df1c6236ce1ad0d41a6fa45250add73e3b02420f06e`). The changed `[patch.crates-io]` entries point to those vendored paths: `layout-smoke/Cargo.toml:144,199,406`, `mozjs-smoke/Cargo.toml:83`, and `stylo-smoke/Cargo.toml:66,161`.

4. **PASS — Behaviour changes.** I compared the raw crates.io sources for `url` 2.5.8→2.5.9, `libz-sys` 1.1.31→1.1.33 (including its bundled zlib), and `form_urlencoded` 1.2.2→1.2.3. Rust API signatures and default features are unchanged. `url` fixes recursive origin computation for nested `blob:` URLs: non-http/https/file inner URLs now produce an opaque origin, avoiding unbounded recursion and stack overflow. `libz-sys` keeps the same Rust API and `libc`/`stock-zlib` defaults; its bundled zlib advances from 1.3.2 to 1.4, including the `gz_vacate()` overflow fix behind RUSTSEC-2026-0544 and upstream deflate/stream-validation fixes. `form_urlencoded::Serializer::for_suffix` now clamps a start position beyond the target length instead of panicking; its default features are unchanged.

5. **PASS — Nothing else changed.** The PR diff is limited to the nine named `Cargo.toml` and `Cargo.lock` files, and the only edits are version pins, vendored patch paths, and matching lock entries/checksums. No new dependency or license change is present. `git diff --check` is clean. Relevant manifests retain their license declarations, e.g. `layout-smoke/Cargo.toml:12`, `mozjs-smoke/Cargo.toml:16`, `neo-layout-dom/Cargo.toml:11`, and `stylo-smoke/Cargo.toml:12`.

6. **PASS — Nothing weakened.** No test, budget, timeout, or guard files changed; the full diff is confined to dependency manifests and lockfiles (as in checklist 5).

7. **FAIL — Gate evidence is incomplete.** CI run `47103116762` completed green on exactly the reviewed head `3353fd36757cd44d9a1037ed2e76b67f87472ba2`, but its only QEMU job is `QEMU smoke (quick tier)`. It does not provide the required full tier with all four QEMU shards. The workflow defines the four-shard full tier separately from the one-job quick tier (`.github/workflows/ci.yml:139-144`). Required evidence: a green full-tier run on this exact head with all four QEMU shard jobs.

## Review notes

The local RAG health endpoint at `127.0.0.1:8404/health` was unavailable; this review used direct source reads and the raw advisory database git tree as directed.
