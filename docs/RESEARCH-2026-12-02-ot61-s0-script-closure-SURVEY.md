<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-61 S0: Servo 0.8.0's layout + script closure, a measurement and a licence and freshness survey (2026-12-02)

S0 is the first rung of `docs/THINK-2026-12-02-ot61-script-in-the-page.md` (#122). The PL decided D1 (b) (move the
browser stack to Servo 0.8.0), D2 (a) (`intl` on) and D3 (a) (keep `neo-layout-dom` as the kill-switch's static DOM).
This document is S0's first half: what the 0.8.0 closure is, how it compares with 0.7.0's, and the licence and
freshness of every crate it adds to `third_party/`. The second half vendors the crates and builds them for
`x86_64-unknown-neoplutarch` in the closure CI job (L0's method).

## 1. Method

- **Closure.** A scratch crate whose only dependencies are `servo-layout = "=0.8.0"` and `servo-script = "=0.8.0"`,
  then `cargo generate-lockfile` and `cargo tree --target x86_64-unknown-linux-gnu -e normal,build`. Features are the
  crates' defaults: `webcrypto`, `webgl`, `webgpu`, `webxr`, `bluetooth`, `gamepad` and `js_jit` are all off. The same
  for `=0.7.0`. Linux is the stand-in target, as in L0. On ours the Linux-only crates drop out, so the real number is
  lower.
- **Already vendored.** A crate version counts as vendored if `third_party/ot61-browser/{vendor,patched}/`,
  `third_party/ot61-swgl/{vendor,patched}/` or `third_party/ot61-mozjs/patched/` holds that exact name and version.
- **Licence, release date, latest release.** The crates.io API (`/api/v1/crates/<name>/<version>` and
  `/api/v1/crates/<name>`), raw JSON, read 2026-12-02.
- **Repository last commit.** The head commit of each crate's repository, fetched 2026-12-02 with
  `git fetch --depth=1 --filter=tree:0 <repo> HEAD` (one commit object), with its committer date. All 121
  repositories answered. For a monorepo (Servo's, ICU4X's, the RustCrypto workspaces) the date is the monorepo's.

## 2. The numbers

| | 0.8.0 (D1's choice) | 0.7.0 |
|---|---|---|
| Crate versions in the closure (Linux) | **510** | 509 |
| Not in `third_party/` yet | **237** | 191 |
| … of which crates we have never vendored | 134 | 135 |
| … the rest: a newer version of a crate we have | 103 | 56 |
| `aws-lc-sys` / `aws-lc-rs` (C crypto, built with cmake) | **no** | yes |
| `mozjs` pin | `=0.26.13` (`mozjs_sys 153.6.0-1`) | `=0.26.4` (`mozjs_sys 153.3.0-1`) |
| Stylo | 0.23.0 | 0.22.0 (what #4 vendored) |

**Plus one, found by the probe's resolution:** `icu_casemap_data` 2.4.0 (Unicode-3.0). It is reached through our
patched `mozjs` (`third_party/ot61-mozjs`), whose `icu_casemap` 2.4.0 the crates.io `mozjs_sys` doesn't use, so the
Linux count above can't see it. It is in §4's table.

0.7.0 adds fewer crates only because our tree is 0.7.0-era. Its extra C library, and an engine two point releases
older than ours, are what D1 avoids.

## 3. Findings

1. **Licences: every one is on CLAUDE.md's vendoring list**, alone or as a choice: MIT, Apache-2.0 (also `WITH
   LLVM-exception`), MPL-2.0, BSD-3-Clause, ISC, Zlib, Unlicense-or-MIT and Unicode-3.0 (the ICU4X data). No GPL,
   LGPL or AGPL. Two need a note:
   - `ryu` 1.0.23 is `Apache-2.0 OR BSL-1.0`. We take Apache-2.0. BSL-1.0 is not on our list, so it is never the
     licence we rely on.
   - `servo-script-bindings` 0.8.0 is `MPL-2.0 AND BSD-3-Clause`: its WebIDL code generator carries a BSD-3-Clause
     part. Both are on the list, and both licence texts are kept when it is vendored.
2. **Correction (S1b, 2026-12-03): `intl` is ICU4C *and* ICU4X, so D2 does add C++.** `--with-intl-api` builds
   the in-tree ICU4C (`intl/icu/source`, 456 files, Unicode-3.0) and needs ICU's data file; see
   `third_party/ot61-mozjs/VENDORED.md`, "S1b: intl". The original text follows. ~~**`intl` is Rust, not C++.**~~ In SpiderMonkey 153.6, `intl` comes as ICU4X: `mozjs_icu_collator`,
   `mozjs_icu_normalizer` and the other `mozjs_*_glue` crates (153.6.0), over `icu_*` 2.1 (Unicode-3.0). D2 adds no
   C++ library. It does change `mozjs-sys`'s configure, and our `mozjs-sys` compiles the generator's frozen command
   lines (`third_party/ot61-mozjs/VENDORED.md`). So **D2 means a generator re-run** with `--enable-intl`: the
   generator CI job, then the drift check. That is the second half's longest step.
3. **A packaging pin to settle.** `servo-script` 0.8.0 pins `mozjs =0.26.13` (`mozjs_sys =153.6.0-1`). Our vendored
   copy is `mozjs` 0.26.14 / `mozjs_sys` 153.6.0-2 (servo/mozjs `138c9470`), the same engine (153.6.0), one packaging
   revision later. The second half either re-vendors `mozjs` at 0.26.13's commit and re-runs the generator there
   (it is re-run for D2 anyway), or replaces the pin through `[patch]` with our 0.26.14. The first keeps upstream's
   exact pairing, so it is the default. The RETURN reports the diff between the two revisions either way.
4. **No crypto.** `servo-script-webcrypto` is a required crate, but its algorithm crates (`aes`, `p256`, `rsa`,
   `ml-kem`, …) sit behind the `webcrypto` feature, which stays off. With defaults it brings in only `rand`, `uuid`
   and Servo's own derives. `sha2` 0.10.9 is in the closure through `content-security-policy`.
5. **Freshness: 226 of the 237 have a repository commit within two years.** Eleven don't (no commit since before
   2024-12-02). All are small and finished, and one never builds for us:

   | Crate | Version | Repository | Last commit | What it is |
   |---|---|---|---|---|
   | `swapper` | 0.1.0 | github.com/asajeffrey/swapper | `86569e4` 2017-11-08 | swaps two owned values in place; used by `servo-script` |
   | `buf-read-ext` | 0.4.0 | github.com/mikedilger/buf-read-ext | `61abb0b` 2020-07-10 | `BufRead` helpers; used by `servo-script` |
   | `cexpr` | 0.6.0 | github.com/jethrogb/rust-cexpr | `c7ccdfb` 2021-10-11 | C expression parser; build-time only, under `bindgen` |
   | `encoding_c_mem` | 0.2.6 | github.com/hsivonen/encoding_c_mem | `8772bd1` 2021-11-08 | `encoding_rs` memory FFI for C++; used by `mozjs_sys` |
   | `write16` | 1.0.0 | github.com/hsivonen/write16 | `e8ee154` 2022-07-18 | UTF-16 sink trait; used by `mozjs_icu_normalizer`, `mozjs_normalizer_glue` |
   | `arraystring` | 0.3.0 | github.com/paulocsanz/arraystring | `ebd7d8b` 2022-12-28 | fixed-capacity string; used by `mozjs_collator_glue` |
   | `scoped-tls` | 1.0.1 | github.com/alexcrichton/scoped-tls | `0b6f66a` 2023-01-17 | scoped thread-local values; used by `warp` (under `webdriver`) |
   | `x11-dl` | 2.21.0 | github.com/AltF02/x11-rs | `ff57a94` 2023-08-10 | X11 loader, **Linux only**, under `surfman`: drops out on our target |
   | `serde_urlencoded` | 0.7.1 | github.com/nox/serde_urlencoded | `0cca840` 2024-04-11 | form encoding; used by `warp` |
   | `strck` | 1.0.0 | github.com/QnnOkabayashi/strck | `b376e8a` 2024-09-18 | checked string newtypes; used by `diplomat_core`, inside the `diplomat` proc-macro (compile-time only) under `icu_capi` |
   | `mime` | 0.3.18 | github.com/hyperium/mime | `1ef137c` 2024-10-31 | MIME types; used by `servo-script`, `servo-net-traits`, Stylo and others |

   For each one we vendor, the PR names Seat D as the maintainer of our copy (the abandoned-project rule). None is
   on a security boundary on its own. `encoding_c_mem` is `unsafe` FFI under `mozjs_sys`, so the AAG's
   memory-safety lens should see it.

## 4. Every crate S0's survey covers (237, plus `icu_casemap_data` 2.4.0)

"Version move" means `third_party/` has an older version of the same crate. "Released" is that version's
publication. "Last commit" is the repository's head on 2026-12-02.

| Crate | Version | Licence | Released | Kind | Repository | Last commit |
|---|---|---|---|---|---|---|
| `addr2line` | 0.27.1 | Apache-2.0 OR MIT | 2026-08-01 | new | github.com/gimli-rs/addr2line | `90fb080` 2026-12-02 |
| `alloc-no-stdlib` | 3.0.0 | BSD-3-Clause | 2026-06-14 | version move | github.com/dropbox/rust-alloc-no-stdlib | `0a81fd6` 2026-06-14 |
| `allocator-api2` | 0.2.22 | MIT OR Apache-2.0 | 2026-11-26 | version move | github.com/zakarumych/allocator-api2 | `1644e70` 2025-12-11 |
| `anstream` | 1.0.1 | MIT OR Apache-2.0 | 2026-12-02 | new | github.com/rust-cli/anstyle | `88429fc` 2026-12-02 |
| `anstyle` | 1.0.15 | MIT OR Apache-2.0 | 2026-12-02 | new | github.com/rust-cli/anstyle | `88429fc` 2026-12-02 |
| `anstyle-parse` | 1.0.1 | MIT OR Apache-2.0 | 2026-12-02 | new | github.com/rust-cli/anstyle | `88429fc` 2026-12-02 |
| `anstyle-query` | 1.1.6 | MIT OR Apache-2.0 | 2026-12-02 | new | github.com/rust-cli/anstyle | `88429fc` 2026-12-02 |
| `arraystring` | 0.3.0 | MIT OR Apache-2.0 | 2019-01-21 | new | github.com/paulocsanz/arraystring | `ebd7d8b` 2022-12-28 |
| `arrayvec` | 0.7.9 | MIT OR Apache-2.0 | 2026-11-28 | version move | github.com/bluss/arrayvec | `f1a5753` 2026-11-28 |
| `atomic-waker` | 1.1.2 | Apache-2.0 OR MIT | 2023-09-25 | new | github.com/smol-rs/atomic-waker | `471d0cf` 2026-02-15 |
| `backtrace` | 0.3.77 | MIT OR Apache-2.0 | 2026-10-27 | new | github.com/rust-lang/backtrace-rs | `0ddbaba` 2026-11-16 |
| `bindgen` | 0.72.1 | BSD-3-Clause | 2025-08-31 | new | github.com/rust-lang/rust-bindgen | `a2f8322` 2026-11-23 |
| `brotli-decompressor` | 6.4.1 | BSD-3-Clause/MIT | 2026-11-29 | version move | github.com/dropbox/rust-brotli-decompressor | `426c339` 2026-11-29 |
| `buf-read-ext` | 0.4.0 | MIT OR Apache-2.0 | 2020-07-07 | new | github.com/mikedilger/buf-read-ext | `61abb0b` 2020-07-10 |
| `byteorder` | 1.5.1 | Unlicense OR MIT | 2026-12-01 | version move | github.com/BurntSushi/byteorder | `26fab70` 2026-12-01 |
| `bytes` | 1.12.2 | MIT | 2026-11-17 | version move | github.com/tokio-rs/bytes | `67edc2b` 2026-11-17 |
| `calendrical_calculations` | 0.2.4 | Apache-2.0 | 2026-04-01 | new | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `cbindgen` | 0.29.4 | MPL-2.0 | 2026-06-09 | new | github.com/mozilla/cbindgen | `2b757a2` 2026-08-22 |
| `cc` | 1.12.0 | MIT OR Apache-2.0 | 2026-11-27 | version move | github.com/rust-lang/cc-rs | `9d9031c` 2026-12-02 |
| `cexpr` | 0.6.0 | Apache-2.0/MIT | 2021-10-11 | new | github.com/jethrogb/rust-cexpr | `c7ccdfb` 2021-10-11 |
| `cfg_aliases` | 0.2.2 | MIT | 2026-07-16 | new | github.com/katharostech/cfg_aliases | `e069ce6` 2026-07-16 |
| `chardetng` | 1.0.0 | Apache-2.0 OR MIT | 2026-03-30 | new | github.com/hsivonen/chardetng | `4a53a99` 2026-03-30 |
| `chrono` | 0.4.45 | MIT OR Apache-2.0 | 2026-06-04 | new | github.com/chronotope/chrono | `6adaa52` 2026-08-03 |
| `clang-sys` | 1.9.1 | Apache-2.0 | 2026-07-29 | new | github.com/KyleMayes/clang-sys | `8452dcf` 2026-08-10 |
| `clap` | 4.6.10 | MIT OR Apache-2.0 | 2026-11-24 | new | github.com/clap-rs/clap | `275db34` 2026-11-30 |
| `clap_builder` | 4.6.10 | MIT OR Apache-2.0 | 2026-11-24 | new | github.com/clap-rs/clap | `275db34` 2026-11-30 |
| `clap_lex` | 1.1.2 | MIT OR Apache-2.0 | 2026-11-16 | new | github.com/clap-rs/clap | `275db34` 2026-11-30 |
| `colorchoice` | 1.0.6 | MIT OR Apache-2.0 | 2026-12-02 | new | github.com/rust-cli/anstyle | `88429fc` 2026-12-02 |
| `cookie` | 0.18.3 | MIT OR Apache-2.0 | 2026-11-23 | version move | github.com/rwf2/cookie-rs | `4854cbb` 2026-11-23 |
| `crc32fast` | 1.5.6 | MIT OR Apache-2.0 | 2026-11-24 | version move | github.com/srijs/rust-crc32fast | `cde6bff` 2026-12-02 |
| `diplomat` | 0.14.0 | MIT OR Apache-2.0 | 2025-10-27 | new | github.com/rust-diplomat/diplomat | `c758256` 2026-11-30 |
| `diplomat-runtime` | 0.14.0 | MIT OR Apache-2.0 | 2025-10-27 | new | github.com/rust-diplomat/diplomat | `c758256` 2026-11-30 |
| `diplomat_core` | 0.14.0 | MIT OR Apache-2.0 | 2025-10-27 | new | github.com/rust-diplomat/diplomat | `c758256` 2026-11-30 |
| `dlib` | 0.5.3 | MIT | 2026-02-26 | new | github.com/elinorbgr/dlib | `ab1a79f` 2026-02-25 |
| `encoding_c` | 0.9.8 | Apache-2.0 OR MIT | 2020-05-13 | new | github.com/hsivonen/encoding_c | `1ddae5d` 2026-09-11 |
| `encoding_c_mem` | 0.2.6 | Apache-2.0 OR MIT | 2020-05-13 | new | github.com/hsivonen/encoding_c_mem | `8772bd1` 2021-11-08 |
| `errno` | 0.3.15 | MIT OR Apache-2.0 | 2026-11-12 | new | github.com/lambda-fairy/rust-errno | `ab72d73` 2026-12-01 |
| `fft-convolver` | 0.4.0 | MIT | 2026-06-15 | new | github.com/neodsp/fft-convolver | `515cf6f` 2026-06-12 |
| `filetime` | 0.2.30 | MIT/Apache-2.0 | 2026-11-16 | new | github.com/alexcrichton/filetime | `13bf4e9` 2026-11-16 |
| `find-msvc-tools` | 0.1.16 | MIT OR Apache-2.0 | 2026-11-27 | version move | github.com/rust-lang/cc-rs | `9d9031c` 2026-12-02 |
| `fixedbitset` | 0.5.9 | MIT OR Apache-2.0 | 2026-11-08 | version move | github.com/petgraph/fixedbitset | `c2aa9b7` 2026-11-08 |
| `flate2` | 1.1.11 | MIT OR Apache-2.0 | 2026-11-06 | version move | github.com/rust-lang/flate2-rs | `94d6150` 2026-11-22 |
| `fontconfig-parser` | 0.5.8 | MIT | 2025-05-12 | new | github.com/Riey/fontconfig-parser | `b8a29fb` 2025-05-12 |
| `form_urlencoded` | 1.2.3 | MIT OR Apache-2.0 | 2026-11-20 | version move | github.com/servo/rust-url | `45ef453` 2026-11-30 |
| `freetype-sys` | 0.23.0 | MIT | 2024-10-20 | new | github.com/PistonDevelopers/freetype-sys | `7283f67` 2025-12-14 |
| `futures-channel` | 0.3.34 | MIT OR Apache-2.0 | 2026-08-11 | new | github.com/rust-lang/futures-rs | `831a78e` 2026-12-01 |
| `futures-core` | 0.3.34 | MIT OR Apache-2.0 | 2026-08-11 | new | github.com/rust-lang/futures-rs | `831a78e` 2026-12-01 |
| `futures-sink` | 0.3.34 | MIT OR Apache-2.0 | 2026-08-11 | new | github.com/rust-lang/futures-rs | `831a78e` 2026-12-01 |
| `futures-task` | 0.3.34 | MIT OR Apache-2.0 | 2026-08-11 | new | github.com/rust-lang/futures-rs | `831a78e` 2026-12-01 |
| `futures-util` | 0.3.34 | MIT OR Apache-2.0 | 2026-08-11 | new | github.com/rust-lang/futures-rs | `831a78e` 2026-12-01 |
| `gimli` | 0.34.0 | MIT OR Apache-2.0 | 2026-06-25 | new | github.com/gimli-rs/gimli | `d6ca5d8` 2026-12-02 |
| `h2` | 0.4.21 | MIT | 2026-11-24 | new | github.com/hyperium/h2 | `025dae2` 2026-11-30 |
| `hashbrown` | 0.16.1 | MIT OR Apache-2.0 | 2025-11-20 | version move | github.com/rust-lang/hashbrown | `f5c588a` 2026-11-28 |
| `hashbrown` | 0.17.2 | MIT OR Apache-2.0 | 2026-11-22 | version move | github.com/rust-lang/hashbrown | `f5c588a` 2026-11-28 |
| `hashlink` | 0.11.1 | MIT OR Apache-2.0 | 2026-06-05 | new | github.com/djc/hashlink | `c7aaa3c` 2026-09-07 |
| `http` | 1.6.0 | MIT OR Apache-2.0 | 2026-12-01 | version move | github.com/hyperium/http | `91b02a1` 2026-12-01 |
| `http-body-util` | 0.1.5 | MIT | 2026-08-12 | new | github.com/hyperium/http-body | `1fcaaff` 2026-11-13 |
| `httparse` | 1.10.1 | MIT OR Apache-2.0 | 2025-03-03 | new | github.com/seanmonstar/httparse | `a0fa552` 2026-06-30 |
| `hyper` | 1.13.0 | MIT | 2026-11-23 | version move | github.com/hyperium/hyper | `7132510` 2026-12-02 |
| `hyper-util` | 0.1.21 | MIT | 2026-09-24 | new | github.com/hyperium/hyper-util | `c8a7787` 2026-11-30 |
| `iana-time-zone` | 0.1.65 | MIT OR Apache-2.0 | 2026-01-28 | new | github.com/strawlab/iana-time-zone | `c6fe5ec` 2026-02-15 |
| `icu_calendar` | 2.1.1 | Unicode-3.0 | 2025-10-28 | new | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_calendar_data` | 2.1.1 | Unicode-3.0 | 2025-10-28 | new | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_capi` | 2.1.2 | Unicode-3.0 | 2026-02-09 | new | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_casemap` | 2.1.1 | Unicode-3.0 | 2025-10-28 | new | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_casemap_data` | 2.1.1 | Unicode-3.0 | 2025-10-28 | new | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_casemap_data` | 2.4.0 | Unicode-3.0 | 2026-10-22 | version move | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_collections` | 2.1.1 | Unicode-3.0 | 2025-10-28 | version move | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_locale` | 2.1.1 | Unicode-3.0 | 2025-10-28 | new | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_locale_data` | 2.1.2 | Unicode-3.0 | 2026-01-12 | new | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_normalizer` | 2.1.1 | Unicode-3.0 | 2025-10-28 | version move | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_normalizer_data` | 2.1.1 | Unicode-3.0 | 2025-10-28 | version move | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_properties` | 2.1.2 | Unicode-3.0 | 2025-12-09 | version move | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_properties_data` | 2.1.2 | Unicode-3.0 | 2025-12-09 | version move | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_provider_adapters` | 2.1.1 | Unicode-3.0 | 2025-10-28 | new | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_segmenter` | 2.1.2 | Unicode-3.0 | 2025-12-22 | version move | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_segmenter_data` | 2.1.1 | Unicode-3.0 | 2025-10-28 | version move | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_time` | 2.1.1 | Unicode-3.0 | 2025-10-28 | new | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `icu_time_data` | 2.1.1 | Unicode-3.0 | 2025-10-28 | new | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `idna_adapter` | 1.2.1 | Apache-2.0 OR MIT | 2025-05-08 | version move | github.com/hsivonen/idna_adapter | `1d9782f` 2026-04-27 |
| `image-webp` | 0.2.5 | MIT OR Apache-2.0 | 2026-12-02 | version move | github.com/image-rs/image-webp | `a822378` 2026-12-01 |
| `ipnet` | 2.12.3 | MIT OR Apache-2.0 | 2026-11-29 | new | github.com/krisprice/ipnet | `cbf2cda` 2026-11-30 |
| `is_terminal_polyfill` | 1.70.2 | MIT OR Apache-2.0 | 2025-10-21 | new | github.com/polyfill-rs/is_terminal_polyfill | `9ed4c24` 2025-10-21 |
| `itertools` | 0.13.0 | MIT OR Apache-2.0 | 2024-05-16 | version move | github.com/rust-itertools/itertools | `e8fbc6e` 2026-11-22 |
| `itoa` | 1.0.19 | MIT OR Apache-2.0 | 2026-11-09 | version move | github.com/dtolnay/itoa | `9339ca9` 2026-11-08 |
| `ixdtf` | 0.6.7 | Unicode-3.0 | 2026-10-22 | new | github.com/unicode-org/icu4x | `d8653c2` 2026-12-02 |
| `libloading` | 0.8.9 | ISC | 2025-09-21 | new | github.com/nagisa/rust_libloading | `617bf5f` 2026-11-13 |
| `libz-sys` | 1.1.33 | MIT OR Apache-2.0 | 2026-11-10 | version move | github.com/rust-lang/libz-sys | `b9ea746` 2026-12-02 |
| `linux-raw-sys` | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | 2025-12-23 | new | github.com/sunfishcode/linux-raw-sys | `3b15c17` 2026-03-30 |
| `mime` | 0.3.18 | MIT OR Apache-2.0 | 2026-11-05 | version move | github.com/hyperium/mime | `1ef137c` 2024-10-31 |
| `mime_guess` | 2.0.5 | MIT | 2024-06-29 | new | github.com/abonander/mime_guess | `90f3d09` 2025-09-09 |
| `mio` | 1.2.5 | MIT | 2026-11-13 | new | github.com/tokio-rs/mio | `101e5b7` 2026-11-13 |
| `mozjs` | 0.26.13 | MPL-2.0 | 2026-10-29 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `mozjs_collator_glue` | 153.6.0 | MPL-2.0 | 2026-10-28 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `mozjs_icu_collator` | 153.6.0 | Unicode-3.0 | 2026-10-28 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `mozjs_icu_collator_data` | 153.6.0 | Unicode-3.0 | 2026-10-28 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `mozjs_icu_collections` | 153.6.0 | Unicode-3.0 | 2026-10-28 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `mozjs_icu_normalizer` | 153.6.0 | Unicode-3.0 | 2026-10-28 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `mozjs_icu_normalizer_data` | 153.6.0 | Unicode-3.0 | 2026-10-28 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `mozjs_locale_glue` | 153.6.0 | MPL-2.0 | 2026-10-28 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `mozjs_normalizer_glue` | 153.6.0 | MPL-2.0 | 2026-10-28 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `mozjs_properties_glue` | 153.6.0 | MPL-2.0 | 2026-10-28 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `mozjs_sys` | 153.6.0-1 | MPL-2.0 | 2026-10-29 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `mozjs_unicode_bidi_ffi` | 153.6.0 | MPL-2.0 | 2026-10-28 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `mozjs_utf16_iter` | 153.6.0 | Apache-2.0 OR MIT | 2026-10-28 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `mozjs_utf8_iter` | 153.6.0 | Apache-2.0 OR MIT | 2026-10-28 | new | github.com/servo/mozjs | `411c6d5` 2026-11-26 |
| `multiversion` | 0.9.2 | MIT OR Apache-2.0 | 2026-10-22 | new | github.com/calebzulawski/multiversion | `8b73456` 2026-10-22 |
| `multiversion-macros` | 0.9.2 | MIT OR Apache-2.0 | 2026-10-22 | new | github.com/calebzulawski/multiversion | `8b73456` 2026-10-22 |
| `nom` | 8.0.0 | MIT | 2025-01-26 | version move | github.com/rust-bakery/nom | `51c3c4e` 2025-08-26 |
| `nom-language` | 0.1.0 | MIT | 2025-01-26 | new | github.com/rust-bakery/nom | `51c3c4e` 2025-08-26 |
| `nom-rfc8288` | 0.4.0 | MIT OR Apache-2.0 | 2025-08-12 | new | github.com/mishazharov/nom-rfc8288 | `bc54ff5` 2026-08-20 |
| `num_threads` | 0.1.8 | MIT OR Apache-2.0 | 2026-10-17 | new | github.com/jhpratt/num_threads | `3b59cc6` 2026-10-18 |
| `object` | 0.40.0 | Apache-2.0 OR MIT | 2026-08-01 | new | github.com/gimli-rs/object | `8df6481` 2026-11-27 |
| `pin-project` | 1.2.0 | Apache-2.0 OR MIT | 2026-11-19 | new | github.com/taiki-e/pin-project | `f02f9f8` 2026-11-28 |
| `pin-project-internal` | 1.2.0 | Apache-2.0 OR MIT | 2026-11-19 | new | github.com/taiki-e/pin-project | `f02f9f8` 2026-11-28 |
| `pin-project-lite` | 0.2.19 | Apache-2.0 OR MIT | 2026-12-02 | version move | github.com/taiki-e/pin-project-lite | `84b4841` 2026-12-02 |
| `postcard` | 1.2.0 | MIT OR Apache-2.0 | 2026-11-21 | version move | github.com/jamesmunns/postcard | `433518d` 2026-11-30 |
| `prettyplease` | 0.2.37 | MIT OR Apache-2.0 | 2025-08-19 | new | github.com/dtolnay/prettyplease | `49e5089` 2026-07-18 |
| `rand` | 0.10.4 | MIT OR Apache-2.0 | 2026-11-15 | version move | github.com/rust-random/rand | `c03e547` 2026-11-15 |
| `rand` | 0.8.8 | MIT OR Apache-2.0 | 2026-08-25 | version move | github.com/rust-random/rand | `c03e547` 2026-11-15 |
| `rand_core` | 0.6.4 | MIT OR Apache-2.0 | 2022-09-15 | version move | github.com/rust-lang-nursery/rand | `c03e547` 2026-11-15 |
| `regex` | 1.13.2 | MIT OR Apache-2.0 | 2026-11-18 | version move | github.com/rust-lang/regex | `fde4946` 2026-11-18 |
| `regex-automata` | 0.4.19 | MIT OR Apache-2.0 | 2026-11-18 | version move | github.com/rust-lang/regex | `fde4946` 2026-11-18 |
| `regex-syntax` | 0.8.12 | MIT OR Apache-2.0 | 2026-11-18 | version move | github.com/rust-lang/regex | `fde4946` 2026-11-18 |
| `roxmltree` | 0.20.0 | MIT OR Apache-2.0 | 2024-05-23 | version move | github.com/RazrFalcon/roxmltree | `6c9f2f6` 2026-11-14 |
| `rtsan-standalone` | 0.3.0 | Apache-2.0 | 2025-09-27 | new | github.com/realtime-sanitizer/rtsan-standalone-rs | `9aa5b7d` 2025-09-27 |
| `rtsan-standalone-macros` | 0.3.0 | Apache-2.0 | 2025-09-27 | new | github.com/realtime-sanitizer/rtsan-standalone-rs | `9aa5b7d` 2025-09-27 |
| `rtsan-standalone-sys` | 0.3.0 | Apache-2.0 | 2025-09-27 | new | github.com/realtime-sanitizer/rtsan-standalone-rs | `9aa5b7d` 2025-09-27 |
| `rustc-demangle` | 0.1.28 | MIT/Apache-2.0 | 2026-07-08 | new | github.com/rust-lang/rustc-demangle | `4023665` 2026-10-29 |
| `rustix` | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | 2026-10-27 | new | github.com/bytecodealliance/rustix | `2d70724` 2026-11-30 |
| `rustls` | 0.23.47 | Apache-2.0 OR ISC OR MIT | 2026-12-02 | version move | github.com/rustls/rustls | `f789a3f` 2026-12-02 |
| `rustls-pki-types` | 1.16.0 | MIT OR Apache-2.0 | 2026-11-10 | version move | github.com/rustls/pki-types | `26de75c` 2026-11-10 |
| `rustls-webpki` | 0.103.17 | ISC | 2026-11-12 | version move | github.com/rustls/webpki | `5f08220` 2026-11-30 |
| `ryu` | 1.0.23 | Apache-2.0 OR BSL-1.0 | 2026-02-08 | new | github.com/dtolnay/ryu | `75f9e70` 2026-08-05 |
| `scoped-tls` | 1.0.1 | MIT/Apache-2.0 | 2022-10-31 | new | github.com/alexcrichton/scoped-tls | `0b6f66a` 2023-01-17 |
| `selectors` | 0.42.0 | MPL-2.0 | 2026-11-02 | version move | github.com/servo/stylo | `aa6c7fb` 2026-11-30 |
| `serde_spanned` | 1.1.3 | MIT OR Apache-2.0 | 2026-11-06 | version move | github.com/toml-rs/toml | `bb7cf00` 2026-12-01 |
| `serde_urlencoded` | 0.7.1 | MIT/Apache-2.0 | 2022-01-17 | new | github.com/nox/serde_urlencoded | `0cca840` 2024-04-11 |
| `serde_with` | 3.25.0 | MIT OR Apache-2.0 | 2026-11-19 | version move | github.com/jonasbb/serde_with | `62772ab` 2026-11-21 |
| `serde_with_macros` | 3.25.0 | MIT OR Apache-2.0 | 2026-11-19 | version move | github.com/jonasbb/serde_with | `62772ab` 2026-11-21 |
| `servo-allocator` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-background-hang-monitor-api` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-base` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-canvas-traits` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-config` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-config-macro` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-constellation-traits` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-deny-public-fields` | 0.8.0 | MPL-2.0 | 2026-11-07 | new | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-dom-struct` | 0.8.0 | MPL-2.0 | 2026-11-07 | new | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-embedder-traits` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-fonts` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-fonts-traits` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-geometry` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-hyper-serde` | 0.8.0 | MIT OR Apache-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-jstraceable-derive` | 0.8.0 | MPL-2.0 | 2026-11-07 | new | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-layout` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-layout-api` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-malloc-size-of` | 0.8.0 | MIT OR Apache-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-media` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-media-audio` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-media-derive` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-media-player` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-media-streams` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-media-thread` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-media-traits` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-media-webrtc` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-metrics` | 0.8.0 | MPL-2.0 | 2026-11-07 | new | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-net-traits` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-paint-api` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-pixels` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-profile-traits` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-script` | 0.8.0 | MPL-2.0 | 2026-11-07 | new | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-script-bindings` | 0.8.0 | MPL-2.0 AND BSD-3-Clause | 2026-11-07 | new | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-script-traits` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-script-webcrypto` | 0.8.0 | MPL-2.0 | 2026-11-07 | new | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-storage-traits` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-timers` | 0.8.0 | MPL-2.0 | 2026-11-07 | new | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-tracing` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-url` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-webvtt` | 0.8.0 | MPL-2.0 | 2026-11-07 | new | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-webxr-api` | 0.8.0 | MPL-2.0 | 2026-11-07 | version move | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo-xpath` | 0.8.0 | MPL-2.0 | 2026-11-07 | new | github.com/servo/servo | `bac970f` 2026-12-02 |
| `servo_arc` | 0.6.0 | MIT OR Apache-2.0 | 2026-11-02 | version move | github.com/servo/stylo | `aa6c7fb` 2026-11-30 |
| `shlex` | 1.3.0 | MIT OR Apache-2.0 | 2024-01-22 | version move | github.com/comex/rust-shlex | `653936e` 2026-05-17 |
| `signal-hook-registry` | 1.4.8 | MIT OR Apache-2.0 | 2025-12-25 | new | github.com/vorner/signal-hook | `0a1de6b` 2026-10-31 |
| `slab` | 0.4.12 | MIT | 2026-01-31 | new | github.com/tokio-rs/slab | `0b67407` 2026-11-23 |
| `smallvec` | 1.16.6 | MIT OR Apache-2.0 | 2026-11-18 | version move | github.com/smallvec/smallvec | `f5f57e0` 2026-11-29 |
| `socket2` | 0.6.5 | MIT OR Apache-2.0 | 2026-07-13 | new | github.com/rust-lang/socket2 | `7934914` 2026-11-23 |
| `strck` | 1.0.0 | MIT | 2024-10-14 | new | github.com/QnnOkabayashi/strck | `b376e8a` 2024-09-18 |
| `stylo` | 0.23.0 | MPL-2.0 | 2026-11-02 | version move | github.com/servo/stylo | `aa6c7fb` 2026-11-30 |
| `stylo_atoms` | 0.23.0 | MPL-2.0 | 2026-11-02 | version move | github.com/servo/stylo | `aa6c7fb` 2026-11-30 |
| `stylo_derive` | 0.23.0 | MPL-2.0 | 2026-11-02 | version move | github.com/servo/stylo | `aa6c7fb` 2026-11-30 |
| `stylo_dom` | 0.23.0 | MPL-2.0 | 2026-11-02 | version move | github.com/servo/stylo | `aa6c7fb` 2026-11-30 |
| `stylo_malloc_size_of` | 0.23.0 | MIT OR Apache-2.0 | 2026-11-02 | version move | github.com/servo/stylo | `aa6c7fb` 2026-11-30 |
| `stylo_static_prefs` | 0.23.0 | MPL-2.0 | 2026-11-02 | version move | github.com/servo/stylo | `aa6c7fb` 2026-11-30 |
| `stylo_traits` | 0.23.0 | MPL-2.0 | 2026-11-02 | version move | github.com/servo/stylo | `aa6c7fb` 2026-11-30 |
| `surfman` | 0.14.0 | MIT OR Apache-2.0 OR MPL-2.0 | 2026-09-19 | new | github.com/servo/surfman | `5d424d9` 2026-11-30 |
| `svgtypes` | 0.16.2 | Apache-2.0 OR MIT | 2026-11-04 | version move | github.com/linebender/svgtypes | `723dad9` 2026-11-13 |
| `swapper` | 0.1.0 | MPL-2.0 | 2017-10-10 | new | github.com/asajeffrey/swapper | `86569e4` 2017-11-08 |
| `syn` | 3.0.10 | MIT OR Apache-2.0 | 2026-11-09 | version move | github.com/dtolnay/syn | `272a8e9` 2026-11-28 |
| `taffy` | 0.15.1 | MIT | 2026-10-25 | version move | github.com/DioxusLabs/taffy | `d0ab9cf` 2026-11-30 |
| `tar` | 0.4.46 | MIT OR Apache-2.0 | 2026-05-18 | new | github.com/composefs/tar-rs | `a7a9f7c` 2026-12-01 |
| `tempfile` | 3.27.0 | MIT OR Apache-2.0 | 2026-03-11 | new | github.com/Stebalien/tempfile | `57a1a34` 2026-11-21 |
| `to_shmem` | 0.7.0 | MPL-2.0 | 2026-11-02 | version move | github.com/servo/stylo | `aa6c7fb` 2026-11-30 |
| `to_shmem_derive` | 0.3.0 | MPL-2.0 | 2026-11-02 | version move | github.com/servo/stylo | `aa6c7fb` 2026-11-30 |
| `tokio-macros` | 2.7.2 | MIT | 2026-07-29 | new | github.com/tokio-rs/tokio | `d64421a` 2026-12-02 |
| `tokio-util` | 0.7.20 | MIT | 2026-10-09 | new | github.com/tokio-rs/tokio | `d64421a` 2026-12-02 |
| `toml` | 0.9.12+spec-1.1.0 | MIT OR Apache-2.0 | 2026-02-10 | new | github.com/toml-rs/toml | `bb7cf00` 2026-12-01 |
| `toml` | 1.2.3+spec-1.1.0 | MIT OR Apache-2.0 | 2026-11-25 | new | github.com/toml-rs/toml | `bb7cf00` 2026-12-01 |
| `toml_datetime` | 0.7.5+spec-1.1.0 | MIT OR Apache-2.0 | 2025-12-18 | new | github.com/toml-rs/toml | `bb7cf00` 2026-12-01 |
| `toml_datetime` | 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 | 2026-11-06 | new | github.com/toml-rs/toml | `bb7cf00` 2026-12-01 |
| `toml_edit` | 0.25.21+spec-1.1.0 | MIT OR Apache-2.0 | 2026-11-25 | new | github.com/toml-rs/toml | `bb7cf00` 2026-12-01 |
| `toml_parser` | 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 | 2026-11-25 | new | github.com/toml-rs/toml | `bb7cf00` 2026-12-01 |
| `toml_writer` | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 | 2026-11-04 | new | github.com/toml-rs/toml | `bb7cf00` 2026-12-01 |
| `tower-service` | 0.3.3 | MIT | 2024-08-13 | new | github.com/tower-rs/tower | `df06d70` 2026-06-22 |
| `tracing` | 0.1.44 | MIT | 2025-12-18 | new | github.com/tokio-rs/tracing | `8d4d4d6` 2026-11-12 |
| `tracing-core` | 0.1.36 | MIT | 2025-12-18 | new | github.com/tokio-rs/tracing | `8d4d4d6` 2026-11-12 |
| `trait-set` | 0.5.0 | MIT | 2026-08-30 | new | github.com/popzxc/trait-set | `926448b` 2026-08-30 |
| `try-lock` | 0.2.5 | MIT | 2023-12-07 | new | github.com/seanmonstar/try-lock | `4f5197e` 2026-01-20 |
| `unicase` | 2.10.0 | MIT OR Apache-2.0 | 2026-10-05 | new | github.com/seanmonstar/unicase | `1e739ff` 2026-10-05 |
| `url` | 2.5.9 | MIT OR Apache-2.0 | 2026-11-20 | version move | github.com/servo/rust-url | `45ef453` 2026-11-30 |
| `utf8parse` | 0.2.2 | Apache-2.0 OR MIT | 2024-06-08 | new | github.com/alacritty/vte | `d173475` 2026-12-02 |
| `uuid` | 1.29.3 | Apache-2.0 OR MIT | 2026-11-17 | version move | github.com/uuid-rs/uuid | `a6f3723` 2026-11-22 |
| `walkdir` | 2.5.1 | Unlicense/MIT | 2026-11-21 | version move | github.com/BurntSushi/walkdir | `c00aa73` 2026-11-20 |
| `want` | 0.3.2 | MIT | 2026-10-05 | new | github.com/seanmonstar/want | `322291c` 2026-10-05 |
| `warp` | 0.4.4 | MIT | 2026-11-13 | new | github.com/seanmonstar/warp | `677eec0` 2026-11-30 |
| `wayland-sys` | 0.31.11 | MIT | 2026-03-31 | new | github.com/smithay/wayland-rs | `6d60c31` 2026-11-12 |
| `webrender` | 0.70.1 | MPL-2.0 | 2026-10-29 | version move | github.com/servo/webrender | `e1c924e` 2025-10-07 |
| `winnow` | 0.7.15 | MIT | 2026-03-05 | version move | github.com/winnow-rs/winnow | `fd701d7` 2026-11-30 |
| `winnow` | 1.0.5 | MIT | 2026-11-05 | version move | github.com/winnow-rs/winnow | `fd701d7` 2026-11-30 |
| `write16` | 1.0.0 | Apache-2.0 OR MIT | 2022-07-18 | new | github.com/hsivonen/write16 | `e8ee154` 2022-07-18 |
| `wuff` | 0.2.10 | MIT | 2026-11-05 | version move | github.com/nicoburns/wuff | `0bb77cb` 2026-11-05 |
| `x11-dl` | 2.21.0 | MIT | 2023-01-18 | new | github.com/AltF02/x11-rs | `ff57a94` 2023-08-10 |
| `xattr` | 1.7.0 | MIT OR Apache-2.0 | 2026-10-28 | new | github.com/Stebalien/xattr | `b34c035` 2026-10-28 |
| `xml5ever` | 0.40.0 | MIT OR Apache-2.0 | 2026-09-11 | new | github.com/servo/html5ever | `492f52a` 2026-11-14 |
| `yeslogic-fontconfig-sys` | 6.0.2 | MIT | 2026-11-26 | new | github.com/yeslogic/fontconfig-rs | `6dc02cf` 2026-11-27 |
| `zeroize` | 1.9.2 | Apache-2.0 OR MIT | 2026-11-17 | version move | github.com/RustCrypto/utils | `35a6396` 2026-11-29 |
| `zune-core` | 0.5.4 | MIT OR Apache-2.0 OR Zlib | 2026-11-29 | version move | github.com/etemesi254/zune-image | `6a56517` 2026-12-03 |
