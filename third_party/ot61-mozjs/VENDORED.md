<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# `ot61-mozjs`: SpiderMonkey, as Servo packages it (OT-61 C3c-1)

The JavaScript engine for the browser: **SpiderMonkey 153.6.0** in Servo's packaging, `servo/mozjs`. That is
`mozjs-sys`, the C++ engine with its build tree and `bindgen` bindings, and `mozjs`, the safe Rust layer Servo's
`script` is written against.

The rung's design and the PM's decisions are in `docs/THINK-2026-10-31-ot61-c3c-spidermonkey.md` (#10): one realm,
one thread, interpreter only, and build option (c).

## Provenance

| | |
|---|---|
| Upstream | `https://github.com/servo/mozjs` |
| Commit | `138c9470151b8dcbb335f249cb83f9404857baf9` (2026-11-01) |
| Crate versions | `mozjs_sys` 153.6.0-2; engine 153.6.0 (`mozjs-sys/mozjs/config/milestone.txt`) |
| Fetched | `git clone --depth 1 --filter=blob:none`, then `git ls-files` copied with `tar` (no summarizing fetch) |
| Maintainer of our copy | Seat D. It moves with `mozjs` releases, and each move re-runs the §2.2 licence table and the generator. |

## Layout

- `vendor/mozjs-138c9470/` is upstream at that commit, **unmodified**, minus the paths below. Nothing in it is
  edited. The SPDX check skips `third_party/*/vendor/*` for that reason.
- `patches/` holds our changes, applied in order onto a copy at generation time, never to `vendor/`:
  - `0001-mfbt-drop-function2.patch` deletes `mfbt/MoveOnlyFunction.h` and its two `mfbt/moz.build` export lines.
    `third_party/function2` is under the Boost Software License 1.0, which is not on CLAUDE.md's vendoring list,
    so it isn't vendored. mozbuild checks that every exported file exists, so the export has to go too. Nothing
    in `js/src`, `mfbt` or `mozglue` includes `MoveOnlyFunction.h` (THINK §2.2).
  - `0002-configure-neoplutarch-target.patch` teaches configure our triple, `x86_64-unknown-neoplutarch` (THINK
    trap T6). `config.sub` passes it through, `split_triplet` maps it to kernel and OS `NeoPlutarch`, and the
    kernel's preprocessor check is `__neoplutarch__`. Like WASI, it is accepted only for `--enable-project=js`.
  - `0003-neoplutarch-source-choices.patch`: where upstream picks code with `__wasi__`, our target takes WASI's
    branch only where the POSIX one needs something neo-crt doesn't have:
    - `mmap`: GC chunks, ArrayBuffers, `TaggedAnonymousMemory`, executable memory, `MmapFaultHandler`;
    - `getpid`: assertions, the base profiler;
    - `tzset`: `DateTime`, two testing functions;
    - signals: `WasmSignalHandlers` and the eager signal handlers in `Runtime.cpp`;
    - the native-stack base (no `pthread_getattr_np`): the stack-limit cluster in `StackLimits.h`,
      `NativeStackLimits.h`, `RootingAPI.h`, `NativeStack.cpp`, `jsapi.cpp`, `FrontendContext` and `JSContext.cpp`;
    - `arc4random_buf` for `RandomNum`.

    Everything else (atomics, `ThreadLocal`, mutexes, condition variables, and since C3c-2 the helper
    thread pool) stays POSIX. `Poison.cpp` gets its own
    small `__neoplutarch__` branch, because WASI's calls a wasm builtin.
  - `0004-jsglue-neoplutarch.patch`: `mozjs-sys/src/jsglue.cpp` (the Rust glue, compiled outside SpiderMonkey's own
    build) picks `<malloc.h>` and `malloc_usable_size` by platform. Our target joins the Linux/WASI branch, since
    musl has the header and neo-crt defines the function.
  - `0005-mozalloc-no-abort-override.patch`: `memory/mozalloc/mozalloc_abort.cpp` defines `abort()` on Unix, to
    route it to `mozalloc_abort`. neo-crt defines `abort()` and the program links it statically, so the two collide
    (the C3c-1 smoke's first link: `duplicate symbol: abort`). Our target leaves the override out;
    `mozalloc_abort` itself is unchanged.
  - `0006-neoplutarch-disable-extra-threads.patch` (C3c-2): `vm/Runtime.cpp` exports
    `js::DisableExtraThreads()` as the C symbol `neo_js_disable_extra_threads`, only for our target. It is the
    helper-thread kill-switch: called before the first `JSRuntime`, the process runs as C3c-1 did, with no helper
    thread pool (`mozjs_smoke_single`). A C symbol needs no bindings change.
- `generator/neo-cc` (and `neo-c++`, a symlink) is the compiler the generator gives configure for our target:
  neo-crt's own compile line (clang for `x86_64-unknown-none-elf` over musl's and libc++'s headers) with
  `__neoplutarch__` predefined. configure's test programs link against a stub that defines exactly the symbols in
  `generator/neo-crt-symbols.txt`: neo-crt's, plus Rust's `compiler_builtins`. So a function check passes only
  for a function a LogansOS binary really has.
- Nothing builds from this tree yet. The CI generator job (option (c), next) runs `configure` here with the network
  off, on the CI runners only (J.c., 2026-10-29), and commits its frozen outputs. The product build then runs `cc`
  over those outputs. No other build reads this tree, and the default kernel, image and userland are unchanged.

## Also vendored: `vendor/encoding_c_mem-0.2.6/`

`mfbt/Latin1.h` includes `encoding_rs_mem.h`, the C header of the `encoding_c_mem` crate (`mozjs-sys/Cargo.toml`:
`encoding_c_mem = "0.2.6"`). `mozjs-sys`'s `build.rs` puts the crate's `include/` on the compile line, and the generator
does the same. The crate is also what links those functions in, so the product build needs its Rust side too.

| | |
|---|---|
| Upstream | `https://github.com/hsivonen/encoding_c_mem`, crates.io `encoding_c_mem` 0.2.6 |
| Fetched | `https://static.crates.io/crates/encoding_c_mem/encoding_c_mem-0.2.6.crate`, sha256 `3a80a16821fe8c7cab96e0c67b57cd7090e021e9615e6ce6ab0cf866c44ed1f0`, unpacked unmodified. A `.cargo-checksum.json` in cargo-vendor's format (each file's sha256, plus the `.crate`'s) is added, so `xtask vendor-verify` checks the copy. |
| Licence | Apache-2.0 OR MIT (`LICENSE-APACHE`, `LICENSE-MIT`, `COPYRIGHT`) |
| Freshness | 0.2.6 (2020-05-13) is the latest release. It's a small, finished binding by `encoding_rs`'s author, and Firefox still links it. Seat D maintains our copy. |

## `mozjs-extracted-crates/` is vendored too

The first version of this copy left `mozjs-extracted-crates/` out as release tooling. That was wrong:
`mozjs_normalizer_glue` is a required dependency of `mozjs-sys` (`String.prototype.normalize`), and the ICU4X crates
it uses live there. It is now copied unmodified: 204 files, each checked against upstream's index.
- **Licences:** MPL-2.0 (the `*_glue` crates and `unicode_bidi_ffi`), Unicode-3.0 (`icu_*`), Apache-2.0 OR MIT
  (`utf8_iter`, `utf16_iter`).
- **Built for C3c-1:** only `normalizer_glue` and what it uses (`icu_normalizer` and its data, `icu_collections`,
  `utf16_iter`). The rest are intl-only.

The glue headers upstream's `build.rs` writes with cbindgen are in `generator/include/`: `normalizer_glue.h`, and
since S1b (intl) `collator_glue.h`, `properties_glue.h`, `locale_glue.h` and `unicode_bidi_ffi_generated.h`. The
generator writes all five with cbindgen 0.29.4, network off, before configure, and fails if a committed one differs
(comments and blank lines aside). `unicode_bidi_ffi`'s `cbindgen.toml` parses the `unicode-bidi` crate, so its header
is made from a copy of the crate whose dependencies resolve, offline, to `third_party/ot61-browser/vendor/`.

## libc++ with localization

SpiderMonkey's headers and irregexp use `<ostream>`/`<sstream>`/`<iomanip>`, so it needs neo-crt's libc++ with
localization. That came with #88 (C3a THINK §10, on main at `491a24f2`), so `neo-cc` uses neo-crt's own
`__config_site`; the generator's temporary copy with localization turned on is gone.

## The frozen outputs: `generated/`

This is what the product build reads instead of running `configure`: option (c), THINK #10 §6. CI writes it
(`generator/freeze.py`) after `configure` and `make export` for `x86_64-unknown-neoplutarch`, with the network off.
Every generator run freezes the outputs afresh, diffs them against this copy, and fails on any difference. A change
to the vendored tree, the patches, `neo-cc` or neo-crt's symbols therefore has to come with a matching `generated/`.
- **`compile_commands.json`:** one entry per object. There are 548 since S1b (167 before intl): 93 unified files, the
  sources no unified file includes (the same set `make` compiled in the probe), and ICU's data, assembled from
  `icu_data_hashed.S`, whose entry is make's own recipe. Each entry carries its directory, source and compiler
  arguments.
- **`obj/`:** the generated headers and unified sources, 109 files (96 before intl). Among them are `js-confdefs.h`, `js-config.h`,
  `selfhosted.out.h` and the `jit/*Generated.h` tables.
- **`dist_include.txt`:** the 639 links of `dist/include` (396 before intl), as `name -> source`.
- **`icu/icudt78l.dat`** (S1b): ICU's data, filtered to root and en (1,537,008 bytes, sha256
  `74f666359387226264b16717af6aabf05140d02a5e0d6ce9e478053b82a0aa95`); "S1b: intl" below says how it is built.
- **`bindings/`:** bindgen's `jsapi.rs` and `gluebindings.rs` for our target. The generator's bindgen step makes them
  by running upstream `mozjs-sys`'s own `build_bindings`, with libclang from the runner's `clang` and `neo-cc`'s target
  flags. The step fails if `jsapi.rs` lacks `wasiRecursionDepth` (trap B1).
- **`patched/`:** the 32 files patches 0001–0007 change, whole and as patched, at their paths under the vendored
  crate root. `patched/deleted.txt` names the one file they delete (`MoveOnlyFunction.h`). The product build lays
  these over the vendored tree instead of running `git apply`. The drift check proves they equal vendor plus
  patches.
- **`glue_commands.json`:** upstream `mozjs-sys`'s own compiles of `src/jsapi.cpp` and `src/jsglue.cpp`, with the flags
  its `get_common_cc` chose. The bindgen step records them through `neo-cc` (`NEO_CC_LOG`), so the product build never
  re-derives them. Their sources are `@CRATES@/mozjs-sys/src/…`, `@CRATES@` being the patched copy's crate root.
- **`system_wrappers.txt`:** the 1,061 names in `dist/system_wrappers`. Each wrapper is the same four lines
  (`#pragma GCC system_header`, `visibility push(default)`, `#include_next`, `visibility pop`).

Paths are `@SRC@` (the patched source root), `@OBJ@`, `@REPO@` and `@CRATES@` (the patched copy's crate root). The current copy is from run 47186106148 at
`a7522876` (S1b: intl on, ICU's data filtered in every tree): a gzip'd tar with sha256
`d2d36962e411d63cfcf376bb25a961b7ce30bf842959bdcb35609f2d21eb1a9b`, taken from
the job log. Against the copy before it (run 47124485982 at `beccae00`, whose filter left the main locale tree
whole) exactly two files changed: `icu/icudt78l.dat` (3,427,680 to 1,537,008 bytes) and the hash-stamped
`icu_data_hashed.S`. The copy before those (no intl) was run 42541535589 at `3fc087fb`. The first copy was run 42518384967. Moving from the runner's clang 21 to the pinned 19 changed exactly two files: clang 19 rejects `-Wno-character-conversion`, so configure dropped it from all 167 compile entries, and `jsapi.rs` changed with libclang. That is the drift the pin now prevents.

## The product build's crates: `patched/`

`patched/mozjs`, `patched/mozjs-sys` and `patched/normalizer_glue` are what the product build compiles
(`docs/THINK-2026-11-08-ot61-c3c1-product-build.md` §2). Each holds only a manifest, and `mozjs-sys` also a
std-only `build.rs`. Their `[lib] path` is the vendored crate's own `src/lib.rs`, so the sources are upstream's,
unchanged (with `generated/patched/` laid over the C++ in `mozjs-sys`'s build). The manifests drop the
build-dependencies (cc, bindgen, cbindgen, walkdir, flate2, tar) and the optional dependencies of the features the
frozen configuration can't build. `generator/check_patched_crates.py`, run by the generator job, holds them to that.

`mozjs-sys`'s `build.rs` compiles `generated/compile_commands.json` and `generated/glue_commands.json` through
`generator/neo-cc` with the pinned clang, archives the objects with that clang's `llvm-ar`, and includes the frozen
bindings. It runs no Python, configure, make, bindgen, cbindgen, and no network.

## Crates new for the product build's closure

`userland/mozjs-smoke` resolves every crate through `[patch.crates-io]` to a vendored copy: #81's
`third_party/ot61-browser/vendor/` (including `libz-sys` 1.1.31 with its bundled zlib, `pkg-config` and `vcpkg`) and
its patched `libc` (`ot61-browser/patched/libc-0.2.191`, which gives our target `off_t`, `size_t` and the other types
`libz-sys` and `mozjs` use), `third_party/ot61-swgl/vendor/` (neo-crt's `cc` and its helpers), or these, which no
other closure had. Each is the crates.io release as `cargo vendor` wrote it, with its `.cargo-checksum.json`, so
`xtask vendor-verify` covers it. A sweep for GPL/LGPL text in them found none.

| Crate | Version | Licence | Why |
|---|---|---|---|
| `encoding_c` | 0.9.8 | Apache-2.0 OR MIT | `mozjs-sys`'s encoding FFI |
| `icu_casemap` | 2.4.0 | Unicode-3.0 | ICU4X, through the normalizer |
| `multiversion`, `multiversion-macros` | 0.9.2 | MIT OR Apache-2.0 | `encoding_rs`'s SIMD dispatch |
| `write16` | 1.0.0 | Apache-2.0 OR MIT | `normalizer_glue` |

## S1b: intl

D2 (a), the PL's decision on the script-in-the-page THINK: SpiderMonkey's `intl` is on. In this mozjs that is
**ICU4C as well as ICU4X**: `--with-intl-api` builds the in-tree ICU4C (`intl/icu/source`, Firefox's trimmed source
list: 202 `common` and 254 `i18n` files, Unicode-3.0) beside the ICU4X crates. S0's survey said "D2 adds no C++";
that was wrong, and this section is the correction.

**ICU's data, filtered.** ICU4C reads its data from `icudt78l.dat`, linked into the binary by
`config/external/icu/data/icu_data.S` (`.incbin`). Firefox's prebuilt file (12,879,600 bytes, every locale) is left
out of the vendor copy, as before. Instead (the PM's condition, 2026-12-03):
- `vendor/icu-21d1eb0f/icu4c/` holds ICU's own `source/data` (the data sources, `.txt`) and `source/tools` (`genrb`,
  `icupkg` and the rest), and its `LICENSE`, unmodified from ICU's commit `21d1eb0f306e1141c10931e914dfc038c06121da`
  (`maint/maint-78`, 2026-03-16, ICU 78.3 with CLDR 48.2): the commit `intl/icu/GIT-INFO` names, so data and code are
  one release. Fetched with `git` (sparse checkout of those paths), 5,015 files, 105 MB (17 MiB gzipped). Licence:
  Unicode-3.0 (`LICENSE`); a sweep for GPL text found none.
- The generator job builds ICU's tools for the runner from mozjs's `intl/icu/source` plus that copy, and runs ICU's
  data build with `ICU_DATA_FILTER_FILE=generator/icu-data-filter.json`: Firefox's `intl/icu/data_filter.json`, plus a
  locale filter for `en` and `en_US` (root is always kept), and without two of Firefox's tree overrides, so those trees follow the locale filter
  too: `rbnf_tree` (ja and zh) and `locales_tree` (every locale but `en_US_POSIX`). A tree's `featureFilters` entry
  replaces the locale filter for that tree, so with `locales_tree` kept the main tree held all 988 locale files
  (the PM, on the cross-family review of #128: check 44 now proves the filter is in force). Network off. mozjs drops ICU's autoconf helpers and test tree, so in the job's
  own copy configure runs mozjs's `build/autoconf/config.sub` and `config.guess`, the `test/` makefile templates are
  empty, and `test/testdata/rules.mk` is written empty (with `--disable-tests` nothing builds there).
- The result is `generated/icu/icudt78l.dat`, frozen with the rest of `generated/`, so the drift check covers it.
  `freeze.py` adds `icu_data_hashed.S`'s compile entry (make's own recipe; the clangd database lacks assembly) and
  points its `ICU_DATA_FILE` at the frozen copy.

**neo-crt, for ICU4C** (`third_party/ot61-crt/VENDORED.md`): libc++abi's RTTI ABI (Firefox builds ICU with `-frtti`),
`gettimeofday`, and `fseek`/`ftell` refusals. Patch `0007-neoplutarch-intl-source-choices.patch` gives our target
WASI's branches for ICU's `tzset`/`tzname`/`timezone` and its data mapping (stdio, not `mmap`), and makes
`ReadTimeZoneLink` (SpiderMonkey's `TZ`-path resolver) return no time zone: there is no `readlink` and no zoneinfo.

**The product build's crates.** `patched/` gains `collator_glue`, `properties_glue`, `locale_glue` and
`unicode_bidi_ffi`, made like `normalizer_glue` (manifest only, `build = false`, the header frozen in
`generator/include/`). `patched/mozjs-sys` has upstream's `intl` feature and dependencies again, and its `build.rs`
now fails if `intl` is **off**: the frozen set is configured with it.

**Crates intl adds to the closure** (`userland/mozjs-smoke`'s lockfile). `icu_capi` 2.1.2 pins ICU4X 2.1 with `~`
requirements while the rest of the closure is on 2.4, so the 2.1 copies sit beside the 2.4 ones under their own
`[patch]` keys. None is vendored here: S0 already vendored every one of them, unchanged from crates.io, in
`third_party/ot61-browser/vendor/`, and mozjs-smoke's `[patch]`
table points at those copies. The licence, release and freshness columns are S0's survey's
(`docs/RESEARCH-2026-12-02-ot61-s0-script-closure-SURVEY.md` §4), re-read from each crate's own manifest.
`arraystring` (last commit 2022-12-28) and `strck` (2024-09-18) fall under the abandoned-project rule: **Seat D
maintains our copies.**

| Crate | Version | Licence | Released | Upstream, last commit (S0's survey) |
|---|---|---|---|---|
| `arraystring` | 0.3.0 | MIT OR Apache-2.0 | 2019-01-21 | github.com/paulocsanz/arraystring `ebd7d8b` 2022-12-28 |
| `arrayvec` | 0.7.9 | MIT OR Apache-2.0 | 2026-11-28 | github.com/bluss/arrayvec `f1a5753` 2026-11-28 |
| `calendrical_calculations` | 0.2.4 | Apache-2.0 | 2026-04-01 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `diplomat` | 0.14.0 | MIT OR Apache-2.0 | 2025-10-27 | github.com/rust-diplomat/diplomat `c758256` 2026-11-30 |
| `diplomat-runtime` | 0.14.0 | MIT OR Apache-2.0 | 2025-10-27 | github.com/rust-diplomat/diplomat `c758256` 2026-11-30 |
| `diplomat_core` | 0.14.0 | MIT OR Apache-2.0 | 2025-10-27 | github.com/rust-diplomat/diplomat `c758256` 2026-11-30 |
| `icu_calendar` | 2.1.1 | Unicode-3.0 | 2025-10-28 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_calendar_data` | 2.1.1 | Unicode-3.0 | 2025-10-28 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_capi` | 2.1.2 | Unicode-3.0 | 2026-02-09 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_casemap` | 2.1.1 | Unicode-3.0 | 2025-10-28 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_casemap_data` | 2.1.1 | Unicode-3.0 | 2025-10-28 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_collections` | 2.1.1 | Unicode-3.0 | 2025-10-28 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_locale` | 2.1.1 | Unicode-3.0 | 2025-10-28 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_locale_data` | 2.1.2 | Unicode-3.0 | 2026-01-12 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_properties` | 2.1.2 | Unicode-3.0 | 2025-12-09 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_properties_data` | 2.1.2 | Unicode-3.0 | 2025-12-09 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_provider_adapters` | 2.1.1 | Unicode-3.0 | 2025-10-28 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_segmenter` | 2.1.2 | Unicode-3.0 | 2025-12-22 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_segmenter_data` | 2.1.1 | Unicode-3.0 | 2025-10-28 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_time` | 2.1.1 | Unicode-3.0 | 2025-10-28 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `icu_time_data` | 2.1.1 | Unicode-3.0 | 2025-10-28 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `ixdtf` | 0.6.7 | Unicode-3.0 | 2026-10-22 | github.com/unicode-org/icu4x `d8653c2` 2026-12-02 |
| `strck` | 1.0.0 | MIT | 2024-10-14 | github.com/QnnOkabayashi/strck `b376e8a` 2024-09-18 |

**Not vendored here.** `icu_capi` 2.1.2 names `icu_collator` 2.1.2, `icu_datetime` 2.1.1, `icu_decimal` 2.1.1,
`icu_experimental` 0.4.0, `icu_list` 2.1.1, `icu_normalizer` 2.1.1 and `icu_plurals` 2.1.1 only as optional
dependencies of features mozjs-sys leaves off, so no LogansOS build compiles them (`cargo tree -i` on mozjs-smoke
prints nothing for them). The lockfile still names them. They resolve to S0's copies in `ot61-browser/`: six stubs in
`stubs/`, and the real `icu_normalizer` 2.1.1 and `icu_normalizer_data` 2.1.1 in `vendor/`. That keeps out about
75 MB of published sources (`icu_experimental_data` alone is 47 MB).

## Left out of the copy

| Path | Why |
|---|---|
| `mozjs-sys/mozjs/third_party/function2/` | BSL-1.0, not on the vendoring list; reached only through `MoveOnlyFunction.h` (patch 0001) |
| `mozjs-sys/mozjs/js/src/zydis/` | The x86 disassembler, built only with `JS_JITSPEW` (`js/src/moz.build:351`); C3c-1 has no JIT |
| `mozjs-sys/mozjs/third_party/gemmology/`, `third_party/xsimd/` | wasm intgemm only (`ENABLE_WASM_MOZ_INTGEMM`); wasm is off |
| `mozjs-sys/mozjs/nsprpub/` | Standalone JS doesn't build NSPR unless `--enable-nspr-build` |
| `.gitattributes` (the repository's own) | Git metadata. It sets `text=auto eol=lf`, but upstream stores four files with CRLF in its own index. Our `vendor/.gitattributes` (`* -text`) keeps every blob byte-identical to upstream's |
| `android-build`, `Cross.toml`, `shell.nix`, `publish_crates_io.py`, `PULL_REQUEST_TEMPLATE.md` | Upstream's release and CI tooling |
| GPL- and LGPL-licensed files (Dexter's #10 design read, then a sweep of the whole copy): `third_party/python/yamllint` (GPL-3.0), `third_party/python/pylru` (GPL-2.0+), `python/mozbuild/mozbuild/action/tooltool.py` (GPL-2.0), `js/src/util/make_unicode.py` and `js/src/devtools/rootAnalysis/run_complete` (GPL-3.0), `third_party/python/setuptools/setuptools/_vendor/autocommand` and its `autocommand-2.2.2.dist-info` (LGPL-3.0; the dist-info's `LICENSE` and `METADATA` carry the text), ICU's unused autoconf files `intl/icu/source/config.sub`, `config.guess`, `aclocal.m4` (GPL with the autoconf exception), and two PGO benchmark pages, `build/pgo/js-input/3d-thingy.html` and `sunspider/date-format-xparb.html` (LGPL-2.1; PGO is off). A final sweep of every file type finds no other GPL/LGPL grant. `build/pgo/blueprint/` is dual MIT/GPL and is taken as MIT; `test_ccachestats.py` only quotes GPL text as test data | CLAUDE.md: GPL/LGPL code is never copied. None is on the generator's path: mach's site files list `yamllint` and `pylru` as `.pth` entries, which Python skips when the directory is absent, and `tooltool` and `autocommand` serve commands we never run |
| 11 binaries: setuptools' Windows launchers (`*.exe`), `config/external/icu/data/icudt78l.dat` (Firefox's full ICU data; S1b builds a filtered one, "S1b: intl"), `config/tests/test.manifest.jar`, and `python/mozperftest/mozperftest/tests/fetched_artifact.zip` | Executables or data we don't run or link |

**Kept, and flagged for the PM:** `build/autoconf/config.sub` and `config.guess` are GPL-3.0 **with the autoconf
exception**, which permits them in a configure system under any licence. configure runs them on the CI runners to
canonicalise the host triple, and patch 0002 passes ours straight through. They are never compiled or linked, and
nothing in the product reads them. If the exception isn't enough, the fallback is a small patch: mozbuild
canonicalises both triples in Python and drops the two scripts.
`js/src/vtune/` and `mozglue/baseprofiler/core/vtune/ittnotify.h` are dual BSD/GPLv2 (Intel's notice). They're taken
as BSD, and they aren't compiled without `--enable-vtune`.

**Also kept, and flagged:** three pure-Python wheels (`pip`, `setuptools`, `wheel`, all `py3-none-any`) under
`mozjs-sys/mozjs/third_party/python/_venv/wheels/`. mach uses them to make its virtualenv without the network. They
run only in the generator job, never in the product build. If the generator works without them, they go.

## Licences of what links (C3c-1)

All licences were read from the files in the clone. The THINK's §2.2 is the full table.

| Directory | Licence |
|---|---|
| `js/src`, `js/public`, `mfbt`, `mozglue/misc` | MPL-2.0, except `js/src/dtoa.c` (next row) |
| `js/src/dtoa.c` | David M. Gay's dtoa / Lucent permissive notice (the file's header). On CLAUDE.md's list since J.c.'s ruling of 2026-11-08. Compiled through `js/src/util/DoubleToString.cpp:70` |
| `mfbt/double-conversion`, `js/src/irregexp` | BSD-3-Clause, the V8 authors (`LICENSE`, `LICENSE.v8`) |
| `modules/fdlibm` | BSD-2-Clause style, The FreeBSD Project (`modules/fdlibm/src/LICENSE`) |
| `third_party/fmt` | MIT (`third_party/fmt/LICENSE`) |
| zlib | headers only here (zlib licence); the code is the `libz-sys` copy L0 already vendors |

The generator-time trees (`python/`, `third_party/python/`, `build/`, `testing/`) carry MPL-2.0 and each Python
package's own licence. They are never linked.
