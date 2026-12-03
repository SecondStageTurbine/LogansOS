<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Return: Relay 433 — #128 OT-61 S1b cross-family review

Reviewed head: `2296108b7d0aa96c799e2afda8eadcc56c95c463` (base `810fd3880e8e19ba2da8bee6a27c450e2babd727`).

## Findings

1. **PASS — ICU provenance.** `third_party/ot61-mozjs/vendor/mozjs-138c9470/mozjs-sys/mozjs/intl/icu/GIT-INFO:1` names commit `21d1eb0f306e1141c10931e914dfc038c06121da`. The provenance and Unicode-3.0 licence are recorded in `third_party/ot61-mozjs/VENDORED.md:173-177`. I fetched that upstream commit and compared Git blob IDs and paths: all 5,014 files under the vendored `source/data` and `source/tools` match byte for byte; the additional file is the recorded licence.

2. **PASS — filtered data build.** `third_party/ot61-mozjs/generator/icu-data-filter.json:235-242` includes `en` and `en_US`; root is retained by ICU's locale filter. The generator uses that filter in a network-isolated namespace and records the output size (`.github/workflows/ot61-mozjs-generate.yml:103-147`). The frozen `third_party/ot61-mozjs/generated/icu/icudt78l.dat` is 3,427,680 bytes. Generator run 47127147524 completed successfully.

3. **PASS — patch 0007.** `third_party/ot61-mozjs/patches/0007-neoplutarch-intl-source-choices.patch:10,19,28,41` takes the WASI branches for the timezone symbols and stdio data mapping; lines 53-66 make `ReadTimeZoneLink` return the empty-result case. The patch is limited to these target branches. The linked-data path uses `.incbin`; `fopen` refuses with `ENOENT` (`userland/neo-crt/c/neo_posix.c:53-58`), so the stdio fallback cannot open an external data file.

4. **PASS — neo-crt additions.** Both `private_typeinfo.cpp` and `typeinfo.cpp` match their LLVM 18.1.8 upstream raw files byte for byte. `userland/neo-crt/build.rs:229-278` compiles just those RTTI objects with `-frtti`, filtering consumer `-fno-rtti`; `userland/neo-crt/src/lib.rs:656-662` aborts for `__cxa_bad_cast` and `__cxa_bad_typeid`. `gettimeofday` converts the monotonic elapsed duration to seconds and microseconds (`userland/neo-crt/src/lib.rs:331-347`). `fseek` and `ftell` return `-1` with `ESPIPE` (`userland/neo-crt/c/neo_posix.c:75-90`).

5. **FAIL — oracle discriminator for the data asset.** The expected values in `userland/mozjs-smoke/src/smoke.rs:123-150` are appropriate for the stated English cases, but the checks do not distinguish the required filtered blob from another valid same-version ICU blob. Concrete counterexample: substitute Firefox's full ICU 78.3 `icudt78l.dat` (12,879,600 bytes) for the filtered blob; it contains the same English data for the checked `en-US`/`en` number, collation, date, and plural cases, so checks 40–43 still pass. There is no runtime hash, size, or filter-specific sentinel. The checks do fail if Intl is unavailable, but do not enforce the requested wrong-data-file failure.

   The dispatch-listed QEMU run 47138504262 is cancelled as an aggregate (three QEMU shards succeeded and one was cancelled). The full-tier run 47165704249 is still in progress; its build checks have passed, but I do not treat the full tier as complete.

6. **PASS — intl feature and crate closure.** `third_party/ot61-mozjs/patched/mozjs-sys/build.rs:91-93` panics if `CARGO_FEATURE_INTL` is absent. `userland/mozjs-smoke/Cargo.lock` has zero crates.io registry sources; its manifest patch table resolves the intl closure to S0's vendored copies or stubs.

7. **PASS — script-page assertion.** `userland/script-closure-probe/src/script_page.rs:84-109` has a const assertion that `EXPECTED` contains `<script>` immediately followed by `SCRIPT` and `</script>`.

8. **PASS — no weakening found.** I found no weakened test, assert, timeout, budget, or guard in the reviewed changes. The closure workflow change adds binary-size reporting; `tools/size-budget.toml` is unchanged.

9. **PASS — prior art and traps.** The PR description and `third_party/ot61-mozjs/VENDORED.md:163-238` record ICU/ICU4X and libc++abi licence and freshness information, the small-crate licences and pins, and Seat D as maintainer for abandoned `arraystring` and `strck`. The PR body contains T1-T10 with a discriminator for each.

## Review outcome

One requested oracle property is not enforced: a valid full ICU data file can replace the filtered file without failing the current four checks. The full-tier run remains in progress.
