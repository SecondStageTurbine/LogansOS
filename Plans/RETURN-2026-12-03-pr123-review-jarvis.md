<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 420 — Jarvis review of #123 at `1179bf51`

Reviewed `claude/ot61-s0-script-closure` at `1179bf5140a1db30a9d9ff87c346013b3e7c20d7`.

1. **Licences — PASS.** `CLAUDE.md:930-934` permits the survey’s licence set. I read raw `Cargo.toml` and licence material for ten entries: `addr2line`, `anstream`, `bindgen`, `buf-read-ext`, `futures-channel`, `icu_calendar`, `libloading`, `nom-language`, `ryu`, and `servo-script-bindings`. Their declared licences match the survey; the upstream licence texts are present (for `nom-language`, in `licenses/`; `servo-script-bindings` carries the MPL headers and the full PLY BSD notice in its vendored source). The repository commit hashes and dates also match for the sample: `90fb080` (2026-12-02), `88429fc` (2026-12-02), `a2f8322` (2026-11-23), `61abb0b` (2020-07-10), `831a78e` (2026-12-01), `d8653c2` (2026-12-02), `617bf5f` (2026-11-13), `51c3c4e` (2025-08-26), `75f9e70` (2026-08-05), and `bac970f` (2026-12-02). The survey records the two qualifications at `docs/RESEARCH-2026-12-02-ot61-s0-script-closure-SURVEY.md:46-52`; the ten rows are in its §4 table.

2. **Patches — FAIL.** `third_party/ot61-browser/patched/servo-script-0.8.0/dom/navigator/navigatorinfo.rs:67-74` adds a `Platform()` implementation returning an empty `DOMString`. This is a change to Servo’s DOM-facing platform behavior. ADR-078 §2.1 (`docs/ADR-078-ot61-browser-c-ladder.md:22`) forbids forking DOM semantics and permits only narrow capability-sensitive provider seams. Concrete violating input: the `target_os = "neoplutarch"` `navigator.platform` arm. Separately, `third_party/ot61-browser/verify-patches.sh` reproduced every patch from its published original; the other changes match the PR’s described target, allocator, Stylo, output-directory, and WebDriver changes.

3. **WebDriver off — PASS.** Both 0.8.0 dependencies set `default-features = false` (`patched/servo-embedder-traits-0.8.0/Cargo.toml:139-144`; `patched/servo-script-0.8.0/Cargo.toml:464-469`). The raw `webdriver` manifest makes `server` the default and gates `tokio`/`warp` behind it (`vendor/webdriver-0.54.0/Cargo.toml:38-43,88-105`). The content process only needs the types; the server is not needed on this target (VENDORED.md:90-95; ADR-078 §2.1).

4. **Weak `__cxa_pure_virtual` — PASS.** `userland/neo-crt/src/lib.rs:598-606` marks the fallback weak and aborts. SpiderMonkey’s competing definition is hidden and calls `MOZ_CRASH` (`third_party/ot61-mozjs/vendor/mozjs-138c9470/mozjs-sys/mozjs/build/pure_virtual/pure_virtual.c:24-25`). The change affects symbol selection only in a link containing that SpiderMonkey definition; both implementations abort. No other competing definition appears in the existing source.

5. **Size check — PASS.** `scripts/check-vendored-file-size.sh:19-27` traverses all regular files below `third_party/` without pruning directories and fails on any file over the supplied limit. The workflow runs it with 50 MiB (`.github/workflows/ot61-closure.yml:80-83`). I ran the script at the default 50 MiB limit; it passed and found no oversized file.

6. **mozjs 0.26.13 → 0.26.14 — PASS.** Comparing the raw published crates from `static.crates.io`, the non-packaging changes are limited to `DescribeScriptedCaller`: the C++ buffer API becomes a callback, and the Rust wrapper collects the filename into a `String`. The `servo-script` call sites use `describe_scripted_caller(cx)` (`dom/console.rs`, `dom/bindings/error.rs`, `dom/security/csp.rs`), whose signature remains the same. The PR’s stated compatibility conclusion holds.

7. **`navigator.platform` — PASS.** The added `neoplutarch` implementation returns `DOMString::new()` (`patched/servo-script-0.8.0/dom/navigator/navigatorinfo.rs:67-74`). In that patch, this is the only change to the function; the other hunk disables WebDriver’s default server feature.

8. **Weakening — PASS.** I found no test, assertion, budget, timeout, blocking check, or guard weakened. The workflow change adds a blocking size check; the other workflow diff only adds its script to the path trigger. This follows `CLAUDE.md:958-965`.

9. **Unexpected deletion or machine residue — PASS.** No files are deleted outside the PR body’s named scope, and I found no local path, hostname, or personal identifier from the project machines in the new vendored tree. Vendored upstream attribution remains intact. One upstream fixture contains `/home/epage/...` paths (`vendor/winnow-1.0.4/examples/ndjson/example.ndjson`); these are upstream test data, not a path from our machines.

**Review result:** item 2 fails on the DOM-semantics boundary; items 1 and 3–9 pass.
