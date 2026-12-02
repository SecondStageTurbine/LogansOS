<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# LogansOS robustness survey and integration plan (proposal, 2026-12-02)

**Status:** APPROVED by J.c. 2026-12-02, with two rulings: 0BSD is allowed (now in CLAUDE.md's allowlist), and the trust store is generated from Mozilla `certdata.txt` (S10). The update-lane decisions in §6 item 3 were taken as recommended the same day (OT-121). Steps S16–S22 (hard checks against corner-cutting, after a field report J.c. shared) were approved and added the same day.
**Scope (J.c.):** testing and verification; crash safety and recovery; signed updates and rollback; network and parser
hardening. The pasted template's Django/Python/PostgreSQL stack doesn't apply, so the survey uses ours: Rust, mostly
`no_std`, an MPL-2.0 tree. Vendored code must be MIT, Apache-2.0, BSD, ISC, zlib, MPL-2.0, Unicode-3.0 or CC0, and
GPL/LGPL/AGPL code is read for principle only (CLAUDE.md).
**Method:** four research passes, one per area, against `origin/main` `af41a2ee`. Every license was read from the
candidate's own LICENSE files and manifest in a shallow clone, never from a description. Last commits come from
`git log`, and releases from the crates.io API. No downloaded code was run. The PM re-checked the claims the plan rests
on: the three top RustSec advisories against the lockfiles, the DNS bug, the Creusot and `webpki-roots` licenses, and
the Limine pin. The full per-area findings, with 90 candidate rows, are in the appendix.

## 1. The short answer

1. **There are real defects to fix now, before anything is adopted.** CI has no advisory check, and our lockfiles carry
   live advisories. The ones that matter, all confirmed by the PM against the advisory files:
   - **rustls 0.23.40** in libneo (the OS's TLS): RUSTSEC-2026-0285, fixed in 0.23.45.
   - **rustls-webpki 0.103.13:** RUSTSEC-2026-0382, fixed in 0.103.16.
   - **url 2.5.8** in the browser: RUSTSEC-2026-0592 (a page can overflow the stack), fixed in 2.5.9.

   There is also a DNS bug: `read_name` (`kernel/src/net/dns.rs:527-537`) counts every label against its 16-slot
   pointer-loop guard, so legal names with 16 or more labels are refused.
2. **The biggest robustness gap is untested untrusted input in ring 0.** The kernel's network parsers (TCP, IPv4/6,
   NDP, ICMPv6, ARP, DHCP, DNS) are hand-written, never fuzzed, and their `#[cfg(test)]` tests never run in CI, because
   host tests exclude the kernel.
3. **The second biggest is concurrency checking.** The SMP scheduler and futex code can't be reached by loom, shuttle
   or Miri today. Every race we've found came from review or from QEMU hooks, never from exploring interleavings.
4. **NeoFS's crash safety is already strong** (copy-on-write, sealed triple superblock, power cut at every write and
   flush). What's missing is around it:
   - torn and corrupted blocks in the tests;
   - a panic record that survives a reboot;
   - a reset watchdog;
   - boot counting with fallback.
5. **For updates, the pieces exist but no Rust client fits.** The pieces are Ed25519 (`ed25519-dalek`, already in our
   lockfile), TUF's security model and ChromeOS-style A/B slot counters. The TUF clients need std and async, so the
   manifest is ours, with a byte oracle. Five decisions are yours (§6).
6. **Most of the value is in tools and techniques, not vendored code.** Almost nothing here asks for a large new
   dependency in the OS image.

## 2. Features broken into components

| Area | Component | Today | Gap |
|---|---|---|---|
| Testing | Property tests | none | proptest or bolero for the governance and capability logic crates |
| | Coverage-guided fuzzing | blind mutational fuzzer for 4 decoders (`tools/image-decode-fuzz`); AML fuzzer, by hand only | cargo-fuzz for decoders and all untested parsers |
| | UB / `unsafe` checks | none | Miri over the `#[path]` logic crates |
| | Concurrency model checking | thread stress on `TicketMutex`, one-interleaving QEMU hooks | loom/shuttle, after extracting the SMP hand-offs into host-testable logic |
| | Coverage and test quality | none | cargo-llvm-cov report; periodic cargo-mutants |
| | Proof | none | a Kani pilot on small bounded functions (optional) |
| Crash safety | FS crash-consistency | strong (CoW, BLAKE3, cut tests, negative controls) | torn sectors, bit flips, misdirected writes; hostile-image fuzzing of mount |
| | Panic capture | linear bare-metal log sink, stops when full | a fixed-slot, sealed panic record read on next boot |
| | Watchdog | overlay only | reset watchdog (TCO/WDAT) and NMI lockup detector: custom |
| | Bad-boot recovery | none (CMOS 0x7E boot count is test-only) | boot counter + "boot good" + fallback (shared with updates) |
| | Service restart | none | restart threshold and backoff in the init/WM supervisor |
| | Block-I/O liveness | OT-104 open (a killed process can wedge virtio-blk) | fix first: recovery leans on it |
| Updates | Signature | BLAKE3 hash compiled into the kernel (`kernel/src/installer.rs:61-62`) | Ed25519 verify in-OS; signer on a build host |
| | Metadata | none | TUF-model manifest (roles, threshold, monotonic versions), our binary format with a byte oracle |
| | Slots | ESP slots A/B preallocated (`tools/xtask/src/esp_template.rs:36-43`); no counters | priority / tries / successful per slot |
| | Boot control | Limine v8.6.0 (`Dockerfile:77`): no boot counting, no one-shot entry | Limine ≥11.4 one-shot + a UEFI variable writer, or kernel-side counting |
| | Anti-rollback | none | security counter, separate from the version |
| | Deltas | none | defer; whole files, optional zstd |
| Network & parsers | Advisory checking | none in CI | `cargo audit` / `cargo deny` over all 15 lockfiles |
| | TLS provider | `rustls-rustcrypto` 0.0.2-alpha | 0.1.0-pre.0 (active again) + a differential test against a ring-provider peer |
| | Trust store (OT-111) | none loaded | generated from Mozilla `certdata.txt` |
| | Kernel net parsers | hand-written, unfuzzed | host harness + differential oracles (smoltcp `wire`, hickory-proto, dhcproto) |
| | Fonts | `ttf-parser` (RUSTSEC-2026-0192, unmaintained) | `skrifa` / `read-fonts` |
| | Images | `png` (std only), `zune-jpeg` rc | `zune-png` for the OS target; re-vendor `zune-jpeg`; seed corpora |
| | HTML | html5ever vendored | html5lib-tests at html5ever's pinned commit (closes OT-116) |

## 3. Recommended candidates

The full tables are in the appendix. These are the ones the plan uses, with the license read from the file named.

| Candidate | License (verified) | Last commit | Role | Ships in the OS? |
|---|---|---|---|---|
| `cargo-audit` (rustsec) / `cargo-deny` | Apache-2.0 OR MIT / MIT OR Apache-2.0 | `7f5731f` 2026-12-01 / `a3bae08` 2026-11-27 | CI advisory and license check | No, CI only |
| Miri (rustup component) | MIT OR Apache-2.0 | on our nightly-2026-04-16 | UB checks on logic crates | No |
| `proptest` | MIT OR Apache-2.0 | `70cf37d` 2026-10-10 | property tests | No (dev-dependency) |
| `loom` | MIT | `d450c26` 2026-11-30 | concurrency model checking | No (dev-dependency) |
| `cargo-fuzz` / `libfuzzer-sys` | MIT OR Apache-2.0 / (MIT OR Apache-2.0) AND NCSA | `bf2fc66` 2026-07-20 / `719e4ef` 2026-06-04 | coverage-guided fuzzing | No |
| smoltcp (`wire` as an oracle) | 0BSD | `7de3776` 2026-11-24 | differential oracle for our parsers | No (test only) |
| zune-image fuzz corpus / `zune-png` | MIT OR Apache-2.0 OR Zlib | `220ce39` 2026-12-01 | seeds; no_std PNG path | `zune-png` would |
| `rustls-rustcrypto` 0.1.0-pre.0 | MIT OR Apache-2.0 | `69e7716` 2026-11-09 | TLS provider upgrade | Yes (already does, older) |
| Mozilla `certdata.txt` | MPL-2.0 (file header) | nss `32bc0c7` | trust-store source | Yes (generated data) |
| `skrifa` / `read-fonts` (fontations) | MIT OR Apache-2.0 | `a36b88b` 2026-12-01 | font parser | Yes (replaces ttf-parser) |
| `ed25519-dalek` 2.2 | BSD-3-Clause (`ed25519-dalek/Cargo.toml`) | `d0d2dd7` 2026-11-29 (curve25519-dalek repo) | update signature verify | Yes (already in the lockfile) |
| littlefs, sequential-storage, Hubris, Tock, redb | BSD-3-Clause / MIT OR Apache-2.0 / MPL-2.0 (each in A2's table) | 2026; per-repo SHAs in A2 | test techniques and designs only | No code |

**Rejected or limited:**
- **Creusot:** LGPL-2.1-or-later (`creusot-std/Cargo.toml:6`), and its contracts need that crate linked.
- **sled:** std-only, mid-rewrite, and its crash tests don't model power loss.
- **tough / rust-tuf:** std and async only, so the design is borrowed but no code.
- **CrashMonkey (2022), ALICE (2018), panic-persist (2021):** abandoned.
- **RAUC, SWUpdate, OSTree, systemd, Linux pstore:** GPL/LGPL, read for principle only.
- **libafl_qemu:** builds GPL-2.0 QEMU, so CI use only, never vendored.

## 4. How much can be reused

The template asks for a reuse estimate. Measured by components in §2, not by effort:

| Area | Taken as-is (tools, crates, corpora) | Borrowed design, our code | Ours from scratch |
|---|---|---|---|
| Testing | Miri, proptest, loom, cargo-fuzz, llvm-cov, mutants, the corpora | — | the atomic shim, host models of scheduler/futex/wait_any, per-parser fuzz harnesses |
| Crash safety | — | torn-write model (littlefs, sequential-storage), corruption fuzzing (ekv, redb), panic record (Hubris epitaph, pstore principle), restart policy (Tock, Hubris), boot assessment (systemd principle) | polled panic-path write (a real driver job on the Zenbook's USB stick), TCO/WDAT watchdog, NMI lockup detector |
| Updates | `ed25519-dalek` (already present), `ruzstd` later | TUF security model, ChromeOS slot counters, MCUboot security counter | the binary manifest and its byte oracle, the signer tool, the UEFI variable writer or kernel-side counter |
| Network & parsers | `cargo-audit`, version bumps, `rustls-rustcrypto` 0.1, `skrifa`, `zune-png`, corpora, html5lib-tests, smoltcp/hickory/dhcproto as test oracles | certdata generator (cross-checked against `webpki-roots`) | the network-parser host harness, splitting `dns`/`dhcpv4`/`tcp` parse logic into `*_logic.rs`, the DNS fix |

The tools and test data cover most of the **testing** and **network** areas outright. **Crash safety** and **updates**
are mostly borrowed designs implemented in our code, because nothing that exists fits a `no_std` x86 kernel.

## 5. Risks and flags

| Kind | What | Where it bites |
|---|---|---|
| Security, live | rustls 0.23.40 (RUSTSEC-2026-0285 and three more); rustls-webpki 0.103.13 (-0382); url 2.5.8 (-0592) | libneo TLS; the browser's URL parsing |
| Security, possible | crypto-bigint 0.5.5 timing (-0387), via p256; reachability not verified | ECDHE/ECDSA, kernel SAE |
| Security, design | the ring-0 network parsers are unfuzzed | any LAN peer |
| Security, design | the TLS provider is a pre-release ("do not use in production") and its pairing with rustls is unfuzzed upstream | every HTTPS fetch |
| Unmaintained | ttf-parser (-0192), paste, unic-*, bincode 1, chrono (informational, mostly in the Servo closure) | font parsing (ttf-parser) |
| License decisions | smoltcp is **0BSD** (already a dependency); `webpki-roots` is **CDLA-Permissive-2.0** (the PM confirmed it in the crate's LICENSE); graviola/aws-lc offer **MIT-0** | none of the three is on CLAUDE.md's allowlist |
| Toolchain | Kani, Prusti, Verus each pin a different nightly from ours | proof pilots must compile on both |
| Boot path | a Limine 8 → 12 upgrade touches every boot scenario | needs the 4-shard gate plus a Zenbook run |
| Ordering | OT-104 (a killed process can wedge virtio-blk) | must be fixed before a watchdog or restart design relies on block I/O |
| Key management | the update signing root, if lost or leaked | all future updates |

## 6. Decisions only J.c. can make

1. **Approve this plan,** or trim it.
2. **Licenses:**
   - add **0BSD** to the allowlist (smoltcp is already in use);
   - add **CDLA-Permissive-2.0**, or have the trust store generated from `certdata.txt` instead (recommended);
   - MIT-0 isn't needed.
3. **The update lane (OT-121). DECIDED 2026-12-02, as recommended:** (a) J.c. holds an offline root key that signs a replaceable release key; (b) 3 tries, good = desktop or login reached with NeoFS mounted; (c) Limine ≥11.4 plus a UEFI-variable writer; (d) binary manifest; (e) counter on NeoFS, TPM later. The options were:
   - (a) the signing root: who holds it, the threshold, offline storage, rotation;
   - (b) the slot model and the health check;
   - (c) a Limine upgrade plus a UEFI variable writer, or kernel-side boot counting;
   - (d) TUF JSON or our own binary manifest (recommended: binary, with a byte oracle);
   - (e) where the rollback counter lives (NeoFS now, TPM later).
4. **The trust store (OT-111):** the `certdata.txt` generator is the recommendation.

## 7. Integration plan

Ordered by dependency. Each step is its own PR, through the normal gate and cross-family review. Kernel-touching steps
take the 4-shard QEMU gate, and SMP-core steps need the cross-family lens. Nothing starts before approval.

| Step | What | Touches | Tests and gate | Needs |
|---|---|---|---|---|
| **S1** | `cargo audit` CI job over all 15 lockfiles, non-blocking first | `.github/workflows/ci.yml` | the job lists today's advisories; becomes blocking once S2 lands | approval |
| **S2** | Bump rustls ≥0.23.47, rustls-webpki ≥0.103.17, heapless 0.9.4, anyhow; url 2.5.9 and libz-sys 1.1.33 in the browser closures (re-vendor, `vendor-verify`) | lockfiles, `third_party/ot61-browser` | host tests, the HTTPS-fetch and browser QEMU scenarios, the 4-shard gate; S1 shows the hits gone | S1 |
| **S3** | Fix DNS `read_name`: count labels and pointer hops separately | `kernel/src/net/dns.rs` | KATs: 16-label and 127-label names accepted, a pointer loop still refused; the 4-shard gate | approval |
| **S4** | Network-parser host harness: split parse logic into `*_logic.rs` where needed, run the kernel's parser tests on the host, add fuzz targets with smoltcp/hickory/dhcproto as differential oracles | `kernel/src/net/*`, a new `tools/net-parse-fuzz` | the existing parser tests run in CI; a fuzz job in the full tier; any divergence is a finding | S3 |
| **S5** | Coverage-guided fuzzing: a nightly cargo-fuzz job over the 4 decoders, seeded from zune-image and image-png corpora plus PngSuite; wire `acpi-aml-fuzz` into the full tier | `tools/image-decode-fuzz`, CI | a seeded run with no crashes; corpora pinned by commit | approval |
| **S6** | Miri over the `#[path]` logic crates; proptest on the governance and capability logic | dev-dependencies, CI | Miri clean, or findings filed; property tests next to the KATs | approval |
| **S7** | NeoFS host model: torn sector prefixes, bit flips, misdirected writes; hostile-image fuzzing of mount (must return `Err`, never panic or loop) | `tools/neofs-commit-logic-tests` | every injected fault is rejected and falls back; negative controls stay armed | approval |
| **S8** | Fix OT-104 (the virtio-blk `io_gate` leak) | kernel block layer | its own scenario; the 4-shard gate; cross-family review | approval |
| **S9** | TLS: `rustls-rustcrypto` 0.1.0-pre.0, with a host differential test against a ring-provider peer, plus the rustls fuzz corpus run with our provider | `userland/libneo` | handshake and record round-trips match; the HTTPS QEMU scenarios | S2 |
| **S10** | Trust store from `certdata.txt`: an xtask generator honouring trust and distrust records, cross-checked against `webpki-roots` | `tools/xtask`, libneo | generator KAT; anchor-list diff is empty; byte oracle for the generated table | decision 4 |
| **S11** | Fonts: `neo-text` from ttf-parser to `skrifa`/`read-fonts` | `userland/neo-text` | the existing layout and glyph oracles stay byte-identical | approval |
| **S12** | Images: `zune-png` for the OS target, fuzzed differentially against `png`; re-vendor `zune-jpeg` past the rc | `third_party`, decoders | decoder KATs; differential fuzz; the 4-shard gate | S5 |
| **S13** | A THINK for the panic record and boot assessment (fixed sealed slots beside `NEO_LOG_v1`, read and cleared on next boot; tries counter + "boot good"), then the build | kernel panic path, OT-100 area | THINK first; a QEMU panic-and-reboot scenario that finds the record; a Zenbook run, with the blind-hardware discriminator section | S8, decision 3(c) |
| **S14** | A THINK for the update lane: Ed25519 (`verify_strict`), the binary manifest with a byte oracle, slot counters, the security counter | design only until decided | THINK reviewed cross-family | decision 3 |
| **S15** | SMP concurrency checking: extract the scheduler/futex/`wait_any` hand-off state machines into `*_logic.rs` behind a core-or-loom atomic shim, then loom/shuttle models | `kernel/src/sched/*` | loom exhausts the extracted models; behaviour unchanged (the full gate); cross-family AAG; the pitfall-bank consultation | approval; after S6 |
| **S16** | **Test-weakening guard:** on each PR, a script flags new `#[ignore]`, removed or loosened asserts, raised timeouts or budgets, new `continue-on-error`, `\|\| true` and new `#[allow(...)]`. Each must be named, with its reason, in a `Weakened:` section of the PR body, or the check fails | a new `scripts/check-test-weakening.sh`, CI | host KATs: a sample diff per pattern is flagged; one named in the PR body passes; an unrelated diff is clean | approval (2026-12-02) |
| **S17** | **Review checklist line:** every cross-family review relay asks "did this change weaken any test, budget, timeout or guard? List each, pass or fail" | `CLAUDE.md` (the review-routing rule), every new relay | **Done 2026-12-02:** in CLAUDE.md; the next relay carries it | approval (2026-12-02) |
| **S18** | **Instruction-count performance budgets:** `iai-callgrind` (under Valgrind, on the host) for the NeoFS commit model, the decoders, the DNS and net parsers and `neo-edit-core`, against committed baselines, failing above a margin. Counts, not time, because hosted runners vary | dev-dependencies, a CI job | a deliberate slowdown in one function fails the job; the baseline update is a reviewed commit | S16 |
| **S19** | **QEMU scenario time drift:** the batch report already collects every scenario's time; flag one whose time grows past a threshold against the last green landing | `batch-report` | a scenario made slower on purpose is flagged; normal noise is not | approval |
| **S20** | **Design rules as checks:** one script per rule that can be grepped or parsed, in Build Checks beside the identity check. First: saves never use `ftruncate` plus `write`; no governance lock on an ISR path (I-14a); every new `unsafe` has a `SAFETY:` comment (clippy's `undocumented_unsafe_blocks`, ratcheted so only new code must comply) | `scripts/`, CI | each check has a negative control that it catches | S16 |
| **S21** | **Unused dependencies:** `cargo-machete` over the first-party workspaces | CI | today's findings fixed or allow-listed with a reason | approval |
| **S22** | **The relay box says when it's broken:** a daily `selftest` on the M710q (Codex and DeepSeek each answer a one-line prompt) that reports a failure instead of failing silently. The expired Codex login went unnoticed for weeks | the private repo's `scripts/m910q/ops.sh` and its workflow (this session can't push there, so a seat with access does it) | a logged-out engine produces a visible report | approval |
| Later | Service restart policy; TCO/NMI watchdogs; cargo-llvm-cov and cargo-mutants reports (cargo-mutants first: it finds tests that stay green when the code is broken); a Kani pilot; deltas | | | |

**Cost in our terms:**
- S1–S3, S5–S7 and S11 are each one build-and-gate cycle and can run in parallel. Of these, S2 and S3 touch the kernel
  or the QEMU scenarios, so they take the 4-shard gate; the rest are host-only.
- S4 and S15 are many-cycle and uncertain: splitting logic out of the kernel without changing behaviour is the hard
  part.
- S13 and S14 start as design work, and S13 ends in a blind-hardware run.

## Appendix: the four area reports

Each was written by a separate research pass and is reproduced as written. Licenses and dates in them were read from
the cloned files and crates.io. The PM re-checked the items quoted in §1, §3 and §5.
## A1. Testing and verification

Survey date 2026-12-02. LogansOS checkout `/home/user/logansos` at `7f7094a9` (2026-12-02). Pinned toolchain `nightly-2026-04-16` (`rust-toolchain.toml:10`).
Method: each candidate shallow-cloned into `scratchpad/survey-testing/<name>`; LICENSE files and `Cargo.toml` `license` fields read directly; last commit is `git log -1` of the default branch; release data from the crates.io API (`/api/v1/crates/<name>/<version>`, `created_at`). No downloaded code was built or run. "Not verified" means that I did not check it from a primary source.

### 1. What we already have

| Tool / technique | Where | Notes |
|---|---|---|
| In-house deterministic mutational fuzzer (no libFuzzer, no AFL) | `tools/image-decode-fuzz/` (workspace member `Cargo.toml:78`); CI job `decoder-fuzz`, `.github/workflows/ci.yml:1154-1211` | Four targets (`inflate-zlib`, `inflate-raw`, `png`, `jpeg`), 60 s each, `--seed 234`, `timeout --signal=KILL` hang backstop, crash inputs uploaded as an artifact. Full tier only, and it gates the verdict (`ci.yml:1647`, `:1674`). Its README says why it is not `cargo-fuzz`: `cargo-fuzz` "is not installed and needs the libFuzzer/sanitizer toolchain" (`tools/image-decode-fuzz/README.md`, "Why not cargo-fuzz?"). It is **not coverage-guided**: it is a blind xorshift mutation over a KAT seed corpus, with a capped counting allocator. |
| In-house AML fuzzer | `tools/acpi-aml-grade/src/bin/acpi-aml-fuzz.rs:1-19` (workspace member `Cargo.toml:61`) | Corpus-seeded, deterministic, multi-process with a hang timeout. **Not in CI** (no `acpi-aml-fuzz` in `ci.yml`); it runs by hand (`docs/RESEARCH-2026-10-23-acpi-aml-fix2-FINDINGS.md:54,80`). |
| Host KAT / logic crates | ~50 `tools/*-logic-tests` crates `#[path]`-mount kernel/userland `*_logic.rs` (e.g. `tools/cap-graph-logic-tests/src/lib.rs:7,10`, `tools/pipe-logic-tests/src/lib.rs:12`, `tools/slab-magazine-tests/src/lib.rs:258`) | Run by `cargo test --workspace --exclude neoplutarch-kernel` (`ci.yml:1016-1017`). These are example-based tests; there is no property-based generation. |
| Thread stress tests on real kernel primitives | `tools/cap-graph-logic-tests/src/lib.rs:382-395` (`ticket_mutex_excludes`, 4 std threads x 20k on the real `kernel/src/sync/ticket_mutex.rs`); `tools/mem-account-logic-tests/src/tests.rs:228,398` (`thread::scope`) | They run on whatever interleavings the OS scheduler happens to produce. There is no model checking and no controlled scheduling. |
| In-kernel deterministic race hooks | `docs/concurrency-pitfalls.md:4070-4085` (CP for `cap_graph_revoke`: `SYS_TEST_CAP_GRAPH_RACE`, a two-CPU barrier leg) | Each hook places one chosen interleaving, gated in QEMU. That covers a single interleaving per hook, not the whole interleaving space. |
| Shard-partition coverage gate | `ci.yml:1069-1075` (`xtask shard-coverage 4`) | This checks that the test partition is complete. It does not measure code coverage. |
| **Not used anywhere in first-party code:** proptest, quickcheck, arbitrary, bolero, cargo-fuzz/libfuzzer-sys, afl, loom, shuttle, Miri, Kani, Prusti, Creusot, Verus, cargo-mutants, cargo-llvm-cov, nextest, sanitizers | `Cargo.lock` has no entry for any of these crates. The only matches in the tree are inside vendored third-party manifests (`third_party/ot61-swgl/vendor/*`, `third_party/{png,zune-jpeg,miniz_oxide}` `cfg(fuzzing)` lints) | Miri and Verus appear only as research notes (`docs/research/ALTIMIT-real-world-implementation.md:153,253`, the Asterinas OSTD reference). |

The host CI already installs `llvm-tools-preview` (`ci.yml` decoder-fuzz step, `rust-toolchain.toml:11`). The pinned nightly's manifest (`static.rust-lang.org/dist/2026-04-16/channel-rust-nightly.toml`) lists **`miri-preview` available** for `x86_64-unknown-linux-gnu`, along with `rustc-dev` and `llvm-tools-preview` (1.97.0-nightly e8e4541ff).

### 2. Candidates

| Candidate | License (verified) | Last commit | Latest release | no_std fit | What it catches for us | Verdict |
|---|---|---|---|---|---|---|
| **Miri** (rust-lang/miri) | MIT OR Apache-2.0: `LICENSE-MIT`, `LICENSE-APACHE`, `Cargo.toml:3` | `2f7679f` 2026-12-02 | rustup component; `miri-preview` is present for the pinned `nightly-2026-04-16` | Runs host `cargo test` builds. It cannot run inline asm or FFI ("no access to most platform-specific APIs or FFI", README:70), so only `#[path]`-mounted pure logic qualifies | UB in the `unsafe` blocks of the logic crates (`slab-magazine-tests` 13 `unsafe`, `ntls-logic-tests` 12, `net-rx-logic-tests` 7, `atrium-logic-tests/shared_pixels_kats.rs`, `boot-time-logic-tests`); data races and some weak-memory effects in `TicketMutex` through the existing thread tests (README:18; `-Zmiri-many-seeds`, README:212) | **Adopt first.** Zero new dependencies, already on our toolchain. Add an opt-in `cargo miri test -p <crate>` CI job for the listed crates. Miri is slow, and the README itself says to use loom for complicated atomics (README:76-79). |
| **proptest** (proptest-rs/proptest) | MIT OR Apache-2.0: `LICENSE-MIT`, `LICENSE-APACHE`, `proptest/Cargo.toml:5` | `70cf37d` 2026-10-10 | 1.12.0 (2026-10-10), MSRV 1.88 | dev-dep on host test crates. It also has `no_std`/`alloc` features (`proptest/Cargo.toml` `[features]`), but we don't need them | Invariants over generated inputs and op sequences: `cap_graph_logic` (revoke closure), `reservation_logic`/`arena_logic`/`commit_slot_logic`, `pipe_logic`, `xhci_ring_logic` index wrap, `mem-account`, the slab `Magazine`, neofs tree/dir ops. Shrinking gives minimal counterexamples | **Adopt.** Preferred over quickcheck because it is more active and its strategies compose. It pulls `rand`, `regex-syntax`, `bit-set`, `num-traits`, `rusty-fork` (default `fork` feature). The fixed-seed and persistence files need a CI policy. |
| **cargo-fuzz + libfuzzer-sys** (rust-fuzz) | cargo-fuzz: MIT OR Apache-2.0 (`LICENSE-*`, `Cargo.toml:8`). libfuzzer-sys: `(MIT OR Apache-2.0) AND NCSA` (`Cargo.toml:5`; NCSA covers the bundled LLVM libFuzzer, and it is OSI-permissive) | cargo-fuzz `bf2fc66` 2026-07-20; libfuzzer `719e4ef` 2026-06-04 | cargo-fuzz 0.13.2 (2026-06-09); libfuzzer-sys 0.4.13 (2026-06-04) | Host-only harness; needs nightly plus a sanitizer-capable Linux/macOS x86_64 or aarch64 host (cargo-fuzz README:13-14). We already have nightly | **Coverage-guided** parser fuzzing that the current harness lacks: `usb_parse.rs` (`parse_configuration_set`:84, `parse_notification`:319), `gguf_logic.rs` (`parse_gguf`:357, q4_k/q8_0 blocks), `acpi/dmar_logic.rs`, the mt7601u `rx_logic`/`eeprom_logic`, `net/wpa`, `limine_file_logic`, `vocab_bin_logic`, vendored `fatfs`, the AML interpreter | **Adopt for parsers**, alongside (not instead of) the deterministic CI guardrail. Run time-boxed campaigns in a nightly-only job and replay the crash corpus as regular tests. ASan needs `-Zbuild-std`-compatible std on the pinned nightly (not verified). |
| **bolero** (camshaft/bolero) | MIT: `LICENSE` (MIT text), `lib/bolero/Cargo.toml:9`, `lib/bolero-generator/Cargo.toml:9` | `968b6b3` 2026-11-09 | 0.13.7 (2026-10-03), MSRV 1.68 | host; `default = ["std"]` | One harness that runs as a property test under `cargo test`, as libFuzzer/AFL/honggfuzz, and as a Kani proof (`lib/bolero-{libfuzzer,afl,honggfuzz,kani}`) | **Strong alternative** to separate proptest + cargo-fuzz harnesses for the parser crates. It has one maintainer-led org (camshaft) and is smaller than proptest. Pick it if we want fuzz and Kani from the same harness. |
| **arbitrary** (rust-fuzz/arbitrary) | MIT OR Apache-2.0: `LICENSE-*`, `Cargo.toml:17` | `9807b59` 2026-10-06 | 1.5.0 (2026-10-06) | std (no `#![no_std]` in `src/lib.rs`); host only | Structured fuzz inputs (op sequences for cap-graph/pipe/neofs) from raw bytes | Comes as a dependency of cargo-fuzz/bolero. Use `derive` where structure matters. |
| **AFL.rs** (rust-fuzz/afl.rs) | Apache-2.0: `LICENSE`, `afl/Cargo.toml:5`. The bundled AFL++ license was not verified | `066b9e6` 2026-11-27 | afl 0.19.0 (2026-11-27) | host | Same targets as libFuzzer, using a different mutator | **Skip** unless libFuzzer stalls. A second engine costs extra CI for little gain. |
| **loom** (tokio-rs/loom) | MIT: `LICENSE`, `Cargo.toml:11` | `d450c26` 2026-11-30 | 0.7.3 (2026-11-08), MSRV 1.73 | host; you swap `core::sync::atomic` for `loom::sync::atomic` under `cfg(loom)` (README:65). Deps: `generator`, `scoped-tls`, `tracing`, `tracing-subscriber` | **Exhaustive** interleaving and C11-memory-model exploration of small primitives: `kernel/src/sync/ticket_mutex.rs` (uses `core::sync::atomic::AtomicU32`, line 18), the slab `Magazine` (`AtomicBool`, `slab.rs:47`), `irqsafe_mutex`/`switch_mutex`, `wait_any_logic.rs` (65 lines), the TLB-shootdown/mailbox publish protocols named in the CP bank | **Adopt for the primitives.** The custom work is a `kernel/src/sync/atomic.rs` shim that re-exports core or loom atomics by cfg, so the `#[path]`-mounted file is the shipped code. State explosion limits it to small models; the 3056-line `scheduler.rs` and 542-line `futex.rs` are out of reach as they stand. |
| **shuttle** (awslabs/shuttle) | Apache-2.0: `LICENSE`, `NOTICE`, `shuttle/Cargo.toml:5` | `83de06f` 2026-12-01 | 0.9.11 (2026-12-02) | host; replaces `std::sync`/`std::thread` imports (README:47). Deps include `corosensei`, `rand 0.8`, `bitvec`, `tracing` | Randomized PCT scheduling with deterministic replay (README:8-9, 41-42). It scales to larger models than loom, at the cost of soundness: no exhaustive guarantee and no weak-memory model | **Adopt second, for larger concurrency models** (a host model of futex wait/wake + wait_any, cap-graph revoke-vs-grant). Pair it with loom for the small primitives. |
| **Kani** (model-checking/kani) | MIT OR Apache-2.0: `LICENSE-*`, `Cargo.toml:12`. The license of CBMC (its backend) was not verified | `02261a0` 2026-11-30 | kani-verifier 0.68.0 (2026-09-16) | host; ships **its own toolchain** `nightly-2026-11-23` (`rust-toolchain.toml`), not ours | Bounded proofs of absence of panic/overflow/OOB, plus user assertions, on small pure functions: ring index math (`xhci_ring_logic`), `usb_parse` length arithmetic, `dmar_logic`, `gguf_logic` header bounds, `commit_slot_logic`. README:9 targets unsafe-code verification | **Pilot** on 3-5 parser and arithmetic functions. Risk: the `#[path]`-mounted code must also compile on Kani's nightly, which is about 7 months newer than ours. It needs a separate CI job and install. |
| **cargo-llvm-cov** (taiki-e) | Apache-2.0 OR MIT: `LICENSE-*`, `Cargo.toml:7` | `ccb4af3` 2026-12-01 | 0.9.2 (2026-11-20), MSRV 1.87 | Host test builds. Branch coverage and doctests need nightly (README:11,14). Kernel/QEMU coverage needs a custom `no_std` profiler-runtime dump (custom work) | Measures which `*_logic.rs` paths the KATs miss, and fuzz corpus coverage | **Adopt as a report** (non-blocking) for the host workspace. It uses the `llvm-tools-preview` we already install. |
| **cargo-mutants** (sourcefrog) | MIT: `LICENSE`, `Cargo.toml:6` | `6c720ae` 2026-10-19 | 27.1.0 (2026-06-02), MSRV 1.88 | host tests (`cargo test` or nextest, README:30) | Logic in the KAT crates whose mutation no test notices, e.g. weak assertions in the governance logic crates (`reservation_logic`, `evict_policy`, `admission_policy`) | **Periodic** run (scoped with `--file`/`-p`, sharded). A full workspace run is too costly per PR. |
| **cargo-nextest** | MIT OR Apache-2.0: `LICENSE-*`, `Cargo.toml:18` | `30a5ce3` 2026-11-29 | 0.9.152 (2026-11-13), MSRV 1.91 | host runner | It catches nothing new. It gives process-per-test isolation (useful with the global allocator guards and process-wide registries like `ntls`'s "one test, because the key registry is process-wide"), retries, and JUnit output | Optional. It is a speed and isolation aid. |
| **cargo-careful** (RalfJung) | MIT OR Apache-2.0: `LICENSE-*`, `Cargo.toml:6` | `133ff58` 2026-10-02 | 0.4.10 (2026-04-01) | host; nightly (rebuilds std with debug assertions; not verified against our pin) | std-side precondition checks (`slice::from_raw_parts` alignment, `ptr::copy_nonoverlapping` overlap) in the unsafe logic crates, at native speed | **Cheap add** next to Miri. |
| **Sanitizers** (rustc `-Zsanitizer=address/thread/memory`) | Part of rustc/compiler-rt; the license file was not re-read here | n/a | in nightly | Host only; TSan and MSan need `-Zbuild-std` (not verified against our pin) | ASan on fuzz targets and unsafe logic crates; TSan on the thread stress tests (`ticket_mutex_excludes`, mem-account `thread::scope`) | Use through cargo-fuzz (ASan is its default). TSan is optional; Miri covers most of the same ground for us. |
| **LibAFL / libafl_qemu** (AFLplusplus/LibAFL) | MIT OR Apache-2.0: `LICENSE-MIT`, `LICENSE-APACHE`, `Cargo.toml:73` | `ce3823d` 2026-11-16 | libafl 0.16.1 / libafl_qemu 0.16.1 (2026-08-11) | The framework has a `no_std` mode, and `libafl_qemu` has QEMU **system mode** (README:14,19,23). libafl_qemu builds QEMU, which is GPL-2.0 upstream (not checked in this clone); that is fine as a dev-only CI tool and must never be vendored | Coverage-guided fuzzing of the **real kernel** in QEMU: the syscall ABI, the user-copy paths (`arch/x86_64/user_copy.rs`), and drivers driven from guest userland | **Later, high custom work.** We would need a guest agent, snapshot hooks, and coverage export. This is the only candidate that reaches the non-mounted kernel code. |
| **syzkaller** (google/syzkaller) | Apache-2.0: `LICENSE` | `3589172` 2026-12-01 | Go, no crate | Requires a `sys/<os>` port (existing ports: linux, fuchsia, *BSD, windows, trusty, darwin under `sys/`) and an executor | Syscall-sequence fuzzing of the whole kernel | **Not now.** Porting it is a large, deep program, and LibAFL fits our Rust/QEMU stack better. |
| **quickcheck** (BurntSushi) | Unlicense OR MIT: `COPYING`, `LICENSE-MIT`, `Cargo.toml:12` | `eb00091` 2026-04-02 | 1.1.0 (2026-02-10) | host | Same class as proptest | Skip in favour of proptest: weaker shrinking and slower activity. |
| **Verus** (verus-lang/verus) | MIT: `LICENSE`, `source/vstd/Cargo.toml:10` | `c012fb0` 2026-12-01 | vstd 0.0.0-2026-11-29-0413 | Own Rust dialect plus its own toolchain `1.100.0` (`rust-toolchain.toml`) | Full functional proofs (the Asterinas OSTD direction, `docs/research/ALTIMIT-...:153,253`) of a small `unsafe` core, e.g. the frame allocator or the ring buffer | **Research track only.** Proof code is written in a dialect beside ours, so it is a large, uncertain lane. |
| **Prusti** (viperproject/prusti-dev) | MPL-2.0 (`LICENSE`; some files Apache/MIT, tests CC0); `prusti-contracts/prusti-contracts/Cargo.toml:6` MPL-2.0 | `682edd0` 2026-11-27 | prusti-contracts 0.3.7 (2026-11-23) | Own nightly `nightly-2026-08-15`, plus the Viper backend (JVM; not verified) | Contract proofs on safe code | **Skip**: Kani and Verus cover the same ground with less infrastructure. |
| **Creusot** (creusot-rs/creusot) | **LGPL-2.1-or-later**: `LICENSE`, `creusot-std/Cargo.toml:6` | `df225cf` 2026-12-02 | creusot-std 0.16.0 (2026-12-02) | Own nightly `nightly-2026-10-26` plus Why3 | Deductive proofs | **Reject.** Contracts require linking `creusot-std` (LGPL), and LGPL code is never allowed in our tree. A dev-only CLI is allowed in principle, but the annotations depend on that crate. |

### 3. Ranking and gaps

**Top picks, in order:**
1. **Miri** on the unsafe `#[path]` logic crates and the existing thread tests. It is free (already on our nightly) and adds no dependencies.
2. **proptest** (or **bolero**, if we want one harness for property tests, fuzzing and Kani) for the governance and capability logic crates.
3. **loom** for `ticket_mutex`, the slab `Magazine` and `wait_any_logic`, after an atomic-shim refactor. **shuttle** is the companion for bigger host models.
4. **cargo-fuzz/libfuzzer-sys**, coverage-guided, for the untested kernel parsers (USB descriptors, GGUF, DMAR, mt7601u RX/EEPROM, WPA, Limine file, fatfs). Also wire the existing `acpi-aml-fuzz` into the full tier.
5. **cargo-llvm-cov** report, then a periodic **cargo-mutants** run, to find where the KATs are thin.
6. **Kani** pilot on a few bounded parser and ring-math functions.

**Already covered:** blind mutational fuzzing of the four image/inflate decoders (CI, full tier); manual AML fuzzing; example-based KATs on about 50 logic crates; OS-scheduled thread stress on `TicketMutex`; one-interleaving-per-hook QEMU race tests.

**Biggest gap:** systematic concurrency checking. The SMP core (`kernel/src/sched/scheduler.rs` 3056 lines, `futex.rs` 542, `thread.rs`) is **not host-mounted**, so loom, shuttle and Miri cannot reach it today. The CP bank's races (CP-35 UAF and others) were found by cross-model review and in-QEMU hooks, not by exploring interleavings. Closing this needs custom work: extract the scheduler/futex hand-off state machines into `*_logic.rs` behind an atomic shim, then model-check them. The second gap is that **no fuzzing is coverage-guided**, and the kernel parsers other than the image decoders have no fuzzing at all.

**Still custom work in every case:** the `cfg(loom)`/shuttle atomic shim; host models of scheduler/futex/wait_any; fuzz harnesses per parser; any in-kernel coverage (a `no_std` LLVM profiler dump over the serial/NVMe sink); and a LibAFL QEMU system-mode harness if we ever fuzz the live syscall ABI.

**Flags:** Creusot is LGPL, so reject it. libafl_qemu builds GPL-2.0 QEMU, which is acceptable for dev/CI only and must not be vendored. Kani, Prusti, Creusot and Verus each pin their **own** toolchain (Kani `nightly-2026-11-23`, Prusti `nightly-2026-08-15`, Creusot `nightly-2026-10-26`, Verus `1.100.0`), all different from our `nightly-2026-04-16`, so mounted code must compile on both. quickcheck is the least active pick (last commit 2026-04-02), but it is not abandoned. None of the candidates is archived (archived status not checkable: the GitHub REST API is blocked). No security concern was found from the sources read.
## A2. Crash safety and recovery

Surveyed 2026-12-02 against LogansOS `7f7094a9`. Every license was read from the cloned repo's LICENSE file and Cargo.toml.
Every "last commit" is `git log -1` of a `--depth 1` clone. Releases come from the crates.io API. GitLab (redox-os.org)
was blocked, so Redox was read from its GitHub mirrors. No downloaded code was built or run.

### 1. What LogansOS already has

**NeoFS crash consistency (strong).**
- **Format.** NeoFS is copy-on-write. It keeps three superblock copies, at 0, 1 MiB and 64 MiB
  (`kernel/src/fs/neofs/format.rs:26`). A superblock carries a BLAKE3 checksum over bytes 0..480 (`format.rs:318-319`),
  a `generation` (`format.rs:47`), the root-inode BLAKE3 and the free-map BLAKE3. Each inode is checksummed at bytes
  224..256 (`format.rs:340-341`), and each file carries a content hash. The spec is
  `docs/specs/neofs-format.md` §3.2–3.5.
- **Mount.** Mount scans every present copy. For each one it validates the root, the directory, every child's content
  (Model files excepted, `mount.rs:511`) and the free map against the live set. It then takes the highest valid
  generation (`kernel/src/fs/neofs/mount.rs:395-476`).
- **Commit order** (`kernel/src/fs/neofs/commit_logic.rs:1-22`, `next_drain_step` at `:66`) has two rules:
  - **Barrier:** a FLUSH comes before any superblock write.
  - **Deferred reuse:** a freed block is not reused until every on-media copy is at least the freeing generation.
- **Flush required.** A writable mount refuses a device that can't flush (`NeoFsError::NoDurableFlush`, `mod.rs:57`).

**Host crash model (strong).** `tools/neofs-commit-logic-tests` models a disk with a volatile write-back cache.
- **Cuts.** Power is cut before every write and every flush. Every subset of the unflushed writes is landed:
  exhaustively up to 12 pending writes, sampled beyond that (`tests.rs:16,57`). Failed flushes are covered too.
- **Negative controls.** These show the barrier and deferred reuse are both load-bearing:
  `the_single_flush_order_loses_the_volume` and `freeing_superseded_versions_without_deferred_reuse_loses_the_volume`
  (`tests.rs:194,236`).
- **Gap.** The model lands "each write whole" (`model.rs:7`). It never tears a block, corrupts a sector or misdirects a
  write.

**QEMU cut scenarios** (`tools/xtask/src/main.rs`):
- the NeoFS cut and recovery scenarios: `phase3_neofs_crash_mid_overwrite_recovery`, `…_crash_mid_create_recovery` and
  `…_superblock_rotation_recovery` (`:7173-7192`);
- `neofs_large_write`, which stops before commit and is then checked on the host by `neofs-inspect.py` and
  `neofs-mkfs verify` (`:7415`, `:20113`);
- the directory-operation stop-before-publish (`kernel/src/fs/neofs/mod.rs:105`);
- `login_cut` and `login_settings_cut` (`main.rs:4088-4105`).

The login cuts use a block-layer op counter (`kernel/src/drivers/block/mod.rs:1136-1170` →
`test_harness.rs:43309`). They cut after each write and flush, including after the *first sector* of a multi-sector run,
which is a torn 4 KiB block (`tools/xtask/src/login_scenarios.rs:1046-1049`).

The cut ends with a debug-exit, so QEMU's host-side cache still lands every completed write. Volatile-cache reordering is
therefore covered only by the host model.

**Disk log sink `NEO_LOG_v1`.**
- **Layout.** A linear 16 MiB region at 256 MiB, with a header sealed by BLAKE3 (v3)
  (`kernel/src/log/block_sink.rs:19-25`). Each flush writes the payload, rewrites the header, then flushes the device
  (`:259-297`).
- **No ring.** Once the region is full the sink *degrades* and stops writing (`:261-270`).
- **On panic.** It makes one bounded attempt, `panic_flush`, and only in `fb-progress-console` builds
  (`kernel/src/panic.rs:52-53`).
- **Durable boot log.** OT-100 R4 plans one as a NeoFS file written by a kthread
  (`docs/THINK-2026-11-10-ot100-usb-persistence.md:513`). That path can't record a panic, because it needs the FS, the
  allocator and its locks.

**Write guard.** `kernel/src/drivers/block/write_guard_logic.rs:1-29`. A device is written only inside an extent that a
sealed marker claims, outside any MBR or GPT allocation. Any persistent panic area must be a guard-armed extent.

**Panic.** `kernel/src/panic.rs`:
- It prints to serial, and the first-panic screen latch (`PANIC_CPU` CAS, `drivers/fb/progress.rs:132-157`) takes over
  the screen.
- It then halts forever. There's no backtrace (grep found no unwinder or frame walk) and no automatic restart.
- The kernel uses `panic-strategy: abort` (`kernel/x86_64-neoplutarch.json:12`).
- Ring-3 faults kill only the faulting process (`kernel/src/user_fault_logic.rs:1-12`).
- ADR-022 defers Theseus-style cell swap.

**Watchdog.** `kernel/src/watchdog.rs` (`freeze-watchdog`) is a *diagnostic overlay* drawn from an AP. It never resets
the machine. There's no hardware watchdog: grep for iTCO/TCO/WDAT found nothing.

**Bad-boot recovery.** Boot counting exists only as a test fixture: CMOS NVRAM index 0x7E for the OT-90 restart
scenarios (`test_harness.rs:43017`). The product has no boot-attempt counter and no fallback entry. Limine's `CONFIG.md`
has no boot-counting feature (grep for tries, count and fallback came up empty).

**Scrub.** There's no online scrub. Content is verified at mount and on read (`inode.rs:2289-2306`, rechecked by
`neofs_read_recheck`). Model files skip mount verification.

**Related open threads.**
- **OT-100:** the persistence area. R3 (#110) is in flight; R4 is the boot log.
- **OT-101:** `entries` is a spinning lock held across device reads. #115 was red when paused.
- **OT-104:** the virtio-blk `io_gate` guard leaks when a process is killed in its completion park, and the device
  wedges.

OT-104 is a recovery bug in its own right: a killed process permanently wedges a block device.

### 2. Candidates

| Candidate | License (verified) | Last commit | Latest release | Fit | What it strengthens | Verdict |
|---|---|---|---|---|---|---|
| **littlefs** (C) + **littlefs2** (Rust wrapper) — github.com/littlefs-project/littlefs, github.com/trussed-dev/littlefs2 | littlefs: BSD-3-Clause (`LICENSE.md`); littlefs2: MIT OR Apache-2.0 (`LICENSE-*`, Cargo `Apache-2.0 OR MIT`) | littlefs `6cb4e86` 2026-03-24; littlefs2 `f9a154a` 2026-08-08 | littlefs2 0.8.1 (2026-08-08) | Low as code: C via `littlefs2-sys` (cc/bindgen, needs a C cross toolchain for our target). The power-loss test design fits well | NeoFS host crash model | **Borrow the test technique.** `bd/lfs_emubd.h:48-51` has an `OOO` power-loss mode (blocks land out of order) and `PROGNOOP`/`ERASENOOP` bad-block modes. `runners/test_runner.c:677,1406` offer cycle, linear and exhaustive power-loss sweeps. `DESIGN.md` metadata pairs (two-block logs with CRC) are a design reference. Don't vendor |
| **sequential-storage** — github.com/tweedegolf/sequential-storage | MIT OR Apache-2.0 (`LICENCE-*`, Cargo) | `c4dd569` 2026-11-29 | 8.0.2 (2026-10-01) | `no_std`, async (`embedded-storage-async`), NOR-flash KV store and queue; CRC per item header and data; corruption repair | A fixed-slot panic record / boot counter store; the host model | **Borrow the technique.** `src/mock_flash.rs:31,102-109` uses `bytes_until_shutoff`, a byte-granular power cut that yields torn writes. Fuzz targets: `map`, `queue`, `random-flash`. The crate is NOR-flash shaped (erase-before-write) and async, not a block device: don't vendor |
| **ekv** — github.com/embassy-rs/ekv | MIT OR Apache-2.0 (`LICENSE-*`, Cargo) | `4134521` 2026-10-19 | 1.0.0 (2024-11-12) | `no_std`, async, needs `embassy-sync`/`heapless`; NOR pages; atomic multi-key transactions; README: "corrupted… image cannot cause crashes, panics or infinite loops, only `Err(Corrupted)`" | NeoFS mount hardening | **Borrow the technique.** Its fuzz target (`fuzz/fuzz_targets/read.rs`) feeds a hostile image and requires that it never panics. We have no equivalent for `parse_superblock`/`parse_inode`/mount. Don't vendor (embassy dependencies, flash model) |
| **redb** — github.com/cberner/redb | MIT OR Apache-2.0 (`LICENSE-*`, Cargo) | `ead5c45` 2026-12-01 | 5.0.0 (2026-11-18) | Now `no_std`+`alloc` with a pluggable `StorageBackend` (README §no_std). CoW B-tree, two commit slots, XXH3-128 Merkle checksums | NeoFS commit protocol design; corruption fuzzing | **Borrow the design.** In `docs/design.md:339-375`, "1PC+C" makes a commit cost one fsync. A torn commit is caught by Merkle checksum plus txn-id and rolled back to the *other* slot. redb notes XXH3 is attackable; NeoFS's BLAKE3 Merkle avoids that. Caveat: our `the_single_flush_order_loses_the_volume` fails because NeoFS writes *all three* copies at the new generation. 1PC only works if one copy is kept at the old generation (A/B slots). `fuzz/fuzz_targets/fuzz_corruption.rs` is a model for corrupted-image fuzzing. Its crash fuzzer injects I/O errors (`crash_after_ops`), not cache loss (`fuzz_redb.rs:91`), so it's weaker than ours there |
| **RedoxFS** — github.com/redox-os/redoxfs (mirror) | MIT (`LICENSE`; Cargo `license-file`) | `c2d3d04` 2026-11-28 | 0.9.1 (2026-07-01; crates.io license shows "non-standard" because of `license-file`) | `no_std` option, CoW, 256-entry header ring with generations (`src/header.rs:10`, `filesystem.rs:51-62`), seahash per block pointer (`block.rs:198`) | NeoFS superblock rotation | **Reference only.** It's our design's closest Rust sibling. Its header *ring* gives deeper rollback than our three copies. Its hash is non-cryptographic, and I found no power-cut tests in `src/tests.rs`. Nothing to vendor |
| **sled** — github.com/spacejam/sled | MIT OR Apache-2.0 | `e449d17` 2026-04-04 | 0.34.7 stable (2024-10-11); 1.0.0-alpha.124 | `std` only; README: "out of sync with … a large in-progress rewrite", "sled is beta" | — | **Reject.** Its crash tests (`tests/test_crash_recovery.rs`) kill child processes, which leaves the OS page cache intact. That doesn't model power loss |
| **CrashMonkey + ACE** — github.com/utsaslab/crashmonkey | Repo `LICENSE` Apache-2.0, but the kernel modules declare `MODULE_LICENSE("GPL")` (`code/disk_wrapper.c:18`, `cow_brd.c:535`) | `27ca57f` 2022-10-01 (**abandoned**, 4+ yrs) | none | Linux-only harness | NeoFS dir-ops testing | **Design and technique only.** Take B³ (bounded black-box): ACE (`ace/ace.py`) enumerates every workload of N ops (seq-1 = 328 workloads, README:84) and checks state after each persistence point. Build our own generator over F0's ops into the host model and the QEMU cut harness. Copy no code (GPL modules) |
| **ALICE** — github.com/madthanu/alice | MIT for files outside `alice-strace/` (`LICENSE.md`); the `alice-strace` subtree is strace-derived and its license was not verified | `6afda21` 2018-02-12 (**abandoned**) | none | Python, Linux-strace based | Userland apps on NeoFS (settings, vault, login) | **Technique only.** It records a syscall trace, then explores the crash states an abstract persistence model allows. That fits OT-66/OT-88-style "old or new record" app checks |
| **Hubris** — github.com/oxidecomputer/hubris | MPL-2.0 (`LICENSE.txt`; file headers) | `e9e49f0` 2026-12-02 | none (not on crates.io) | Oxide's OS for ARM-M microcontrollers; its fault-handling design and license fit | Panic record; service restart policy | **Borrow the design** (vendoring is license-compatible, but the code is ARM-specific). (a) `sys/kern/src/fail.rs`: `KERNEL_HAS_FAILED` plus a fixed `KERNEL_EPITAPH` byte buffer filled by `die()`. That's a minimal, allocation-free panic record (debugger-read, not persisted). (b) `task/jefe/src/main.rs:44-80` is the supervisor: Restart/Hold disposition, `MIN_RUN_TIME` 50 ticks (caps restarts at 20 Hz), and a `MIN_RESTART_DELAY` window that lets a dump agent capture state before restart. (c) Generation-numbered task IDs make IPC to a restarted peer fail visibly (`doc/ipc.adoc:453-466`). (d) `task/dump-agent` handles task dumps |
| **Humility** — github.com/oxidecomputer/humility | MPL-2.0 (`LICENSE`) | `e0f42c9` 2026-12-02 | not checked (not a crate we'd link) | Host-side debugger/dump reader | `neo-extract-log` / NeoFS inspect tooling | **Reference** for a host tool that decodes a panic record and a dump from a disk image |
| **Tock** — github.com/tock/tock | MIT OR Apache-2.0 (`LICENSE-*`; SPDX in files) | `b72e4a4` 2026-12-01 | kernel not on crates.io; `tickv` 2.0.0 (2025-01-14) | `no_std` kernel | Process fault policy; watchdog seam | **Borrow the design.** `kernel/src/process_policies.rs:22` has the `ProcessFaultPolicy` trait. Implementations are Panic, Stop, Restart and `ThresholdRestartFaultPolicy` (`capsules/system/src/process_policies.rs:16-80`), the per-service "N restarts then stop" we lack. `kernel/src/platform/watchdog.rs` is a `WatchDog` trait with `setup`/`tickle`/`suspend`/`resume`, tickled from the kernel loop and suspended across sleep: the right seam for an x86 TCO. Skip TicKV: its README contradicts itself on power-loss robustness (`libraries/tickv/README.md:18` vs `:42-49`) |
| **Theseus** — github.com/theseus-os/Theseus | MIT (`LICENSE-MIT`) | `1fbfe56` 2024-09-22 (**~2.2 yrs, borderline abandoned**) | none | Needs unwinding (`kernel/unwind`, `catch_unwind`); we're `panic=abort` | Fault recovery (ADR-022) | **Reference only.** `fault_log` (a fault list kept since boot) is a cheap idea to take. Cell swap stays deferred per ADR-022 |
| **Redox kernel** — github.com/redox-os/kernel (mirror) | MIT (`LICENSE`) | `8d5f775` 2026-11-27 | n/a | x86_64 Rust kernel | Panic diagnostics | **Borrow the design** (MIT, so vendoring a small piece is allowed). `src/panic.rs:79-158` walks frame pointers (≤64 frames) and resolves symbols from the kernel's own ELF `.symtab`/`.strtab`, plus a user stack trace. We'd need `-C force-frame-pointers=yes` (not set today) |
| **panic-persist** — github.com/jamesmunns/panic-persist | MIT OR Apache-2.0 (`LICENSE-*`, Cargo) | `b7ab571` 2021-09-17 (**abandoned**) | 0.3.0 (2021-09-17) | Depends on `cortex-m` | Panic record | **Design only:** a reserved RAM section with a header and message, read on next boot (`src/lib.rs:1-25`). Not verified: whether PC/UEFI firmware preserves RAM across a warm reset on the Zenbook, or on any of our targets. Don't rely on it without a test |
| **embedded-storage** — github.com/rust-embedded-community/embedded-storage | MIT OR Apache-2.0 (`LICENSE-*`) | `9ef1276` 2026-09-20 | 0.3.2 (2026-09-20) | NOR-flash traits only | — | **Not needed.** It's the trait layer under ekv and sequential-storage; our block API already exists |
| **Linux pstore/ramoops, efi-pstore, iTCO_wdt, softlockup/NMI watchdog; systemd boot assessment** | GPL-2.0 (Linux), LGPL-2.1 (systemd); not cloned | — | — | — | Panic store, hardware watchdog, boot counting | **Read for principle only; never copy.** pstore: fixed-size records in a reserved backend, written from panic context, read and cleared next boot. iTCO: a PCH TCO timer. NMI hard-lockup: a per-CPU heartbeat checked from NMI. systemd: tries-left/tries-done counter in the boot entry name, a "boot blessed" mark by a late userland service, fallback otherwise. Whether the Zenbook's platform exposes a TCO or an ACPI WDAT table is **not verified** |

### 3. Recommendations

**Top picks.** All of these are design or technique borrowing; nothing below needs vendored code.
1. **Torn and corrupted writes in the host model** (`tools/neofs-commit-logic-tests`). Take littlefs's `OOO`/`PROGNOOP`
   and sequential-storage's `bytes_until_shutoff`. Land a *prefix of sectors* of a block, a block with a flipped bit,
   and a write to the wrong LBA. NeoFS's BLAKE3 validation should reject all three and fall back. Today that's untested
   because the model writes whole blocks.
2. **Hostile-image fuzzing of mount** (ekv / redb `fuzz_corruption` style). The parsers and `select_superblock` must
   return `Err`, never panic or loop, on any image. That matters most on the OT-100 stick, which other machines can
   write.
3. **A pstore-like panic record, Hubris epitaph shape** (new, custom).
   - **Region.** A fixed region beside `NEO_LOG_v1`, sealed so the write guard arms it. Records are a fixed slot: magic,
     boot id, CPU, a truncated message and a Redox-style frame-pointer backtrace, BLAKE3-sealed. Use 2 or more A/B slots
     so a torn panic write never erases the previous record.
   - **Panic path.** Write it with no allocation and no locks, as one bounded *polled* attempt like `panic_flush`. The
     next boot reads it, reports it, then clears it.
   - **Risk.** On the Zenbook the area is a USB stick behind xHCI, and a polled xHCI/MSC write in panic context is a real
     driver project. Discriminator: panic while holding the MSC lock.
4. **Boot assessment** (systemd principle, custom code). Keep a tries-left counter in the OT-100 area or the ESP. A late
   userland "boot good" step blesses the boot. Otherwise, after N tries, fall back to the previous image or a safe mode.
   CMOS 0x7E is test-only today.
5. **Service restart policy.** Add Tock-style `ThresholdRestart` with Hubris `MIN_RUN_TIME` backoff to the init/WM
   supervisor, plus generation-tagged handles so peers see the restart.

**Already well covered.** CoW and the commit barrier, deferred reuse, cache-loss crash enumeration with negative
controls, multi-copy superblock selection, cryptographic checksums end to end, app-level cut tests (login, settings),
and the write guard.

**Biggest gaps.**
1. No panic record survives a reboot except via the bare-metal log sink. The sink is linear and stops when full.
2. No hardware or lockup watchdog that resets the machine; the overlay only shows state.
3. No boot-attempt fallback.
4. No online scrub. Mount validation is total, which won't scale to large volumes. A background scrub kthread that walks
   the live set and reports `ContentHashMismatch` could replace part of it.
5. No torn-write or hostile-image coverage in the host model.
6. OT-104: a killed process can wedge a block device. That's recovery-critical and should be fixed before any watchdog
   or restart design leans on block I/O.

**Still needs custom work.** The panic-context polled write path, the x86 TCO/WDAT driver (platform support not
verified), the NMI lockup detector, and the boot counter. No Rust prior art fits our x86 kernel for any of these.

**Flags.**
- **Abandoned:** CrashMonkey (2022), ALICE (2018), panic-persist (2021), Theseus (2024-09).
- **License traps:** CrashMonkey's GPL kernel modules under an Apache repo license; the unverified `alice-strace`
  subtree; Linux and systemd are GPL/LGPL, so principle only.
- **Security:** redb's 1PC+C relies on non-cryptographic XXH3. If we adopt the single-flush idea, keep BLAKE3 and A/B
  slots.
## A3. Signed updates and rollback

Prior-art survey for the 1.0 L3 lane (OT-121 / OT-51). Checked 2026-12-02 against `logansos` `origin/main` `7f7094a9`.
Every license below comes from the cloned repository's own LICENSE/COPYING file and Cargo.toml. Dates are the repo
tip (`git log -1 --format='%h %cs'` on a depth-1 clone). Release data comes from crates.io or `git ls-remote --tags`.
Anything I could not reach says **not verified**.

### 1. What LogansOS already has

**The plan, and what is still open**
- `docs/OPEN-THREADS.md:110`, OT-121: L3 is DEFERRED and "needs J.c.'s signing-root decision". The decisions column
  says: "J.c.: the signing root (L3)".
- `docs/THINK-2026-10-30-playbook-gap-map.md:90-94`: the L3 scope is A/B slots or NeoFS-generation snapshots, a boot
  counter with automatic rollback, and signed bundles. It depends on installer R5 and on the signing root. The
  survey list it gives is RAUC, SWUpdate, Mender, ChromeOS/Android A/B and TUF. Decision 2 at `:134` is "the update
  signing root and slot model".
- `docs/OPEN-THREADS.md:49` and `docs/THINK-2026-07-10-ot51-update-rollback-model.md` (OT-51 design):
  - a deployment is `{kernel + userland modules + base config}`;
  - an update is written beside the running one, verified as data, and activated by an atomic Limine
    `default_entry` flip (`:38-43`);
  - slice 1 is whole-image A/B and slice 2 is the verified base (`:124-131`);
  - config survives a rollback and keeps its own history (PL-ratified, OT-50).
  - **Missing from it:** a signature scheme, a metadata format, boot counting, and anti-rollback.
- `docs/THINK-2026-10-27-ot87-installer.md:715-813`, the installer's reconciliation with OT-51 (option (a), chosen
  at `:728`):
  - NeoFS is the authority (`/deploy/A/`) and the ESP holds a derived boot copy, `\slot\A\` and `\slot\B\`.
  - Activation follows this order: verify in NeoFS, copy into the inactive slot, flush, read back, flip
    `default_entry` with one single-sector write (the commit point), flush (`:736-760`).
  - Signature and verified-base logic run over the NeoFS deployment, not the ESP (`:800`).
  - Secure Boot is deferred because Limine is not signed for the MS UEFI CA (`:919-925`).
- The slots are built:
  - `tools/xtask/src/esp_template.rs:36-43` defines `SLOT_FILES` (kernel 72 MiB plus four 44 MiB modules, 248 MiB
    per slot) and `SLOTS = ["A","B"]`. The `default_entry: 1` template is at `:52`, and `LIMINE_CONF_BYTES` is 64 KiB
    (`:31`).
  - `tools/xtask/src/install_bundle.rs:170` is `check_slot_sizes`.
  - The installer writes slot A only. Slot B is preallocated and not yet listed in `limine.conf`.
- **Today's trust model is a compiled-in hash pin, not a signature.** `kernel/src/installer.rs:61-62` holds
  `PIN = option_env!("LOGANSOS_INSTALL_BUNDLE_BLAKE3")`, and the check is at `:136-139`. That model cannot work for
  an update, because the running kernel cannot have the next release's hash compiled into it. A signature is the
  missing piece.
- NeoFS already keeps a per-file BLAKE3 content hash (`kernel/src/fs/neofs/inode.rs:579,2044-2059,2347`).

**Boot path**
- `Dockerfile:77` pins Limine `v8.6.0-binary`. `boot/limine.conf` has `timeout: 0` and `default_entry: 1`.
- Limine v8.6.0 `CONFIG.md` (read from the `v8.6.0` tag) has:
  - an optional `path#<blake2b>` hash on each file, and `hash_mismatch_panic`;
  - config-hash enrollment (`limine enroll-config`).
  - **It has no boot counting.** Its ChangeLog never mentions tries or boot counts.
- Boot Loader Interface entry control (`LoaderEntryOneShot`/`LoaderEntryDefault`) arrived in Limine **11.4.0**. It
  was extended in 12.7.0 and 12.9.0, and the current release is v12.11.3, 2026-11-28 (`limine/ChangeLog:1114-1123,
  603-607,522`).
- There is no UEFI runtime-variable writer in the kernel (grep for `SetVariable`/`runtime_services`: none). There
  is no TPM, boot counter or rollback counter (grep: none).

**Crypto already in the tree.** All of it comes from crates.io through `Cargo.lock`. `third_party/` holds no crypto;
it holds `acpi-loganfy, fatfs, miniz_oxide, ot61-*, png, unicode-ucd-17, vt100, vte, zune-*`.
- **Kernel** (`kernel/Cargo.toml`):
  - always on: `blake3` 1.8.5 (`:48`) and `chacha20poly1305` 0.10.1 (`:55`);
  - optional, under `wifi`/`kernel-rng` (`:71-78,374,409`): `sha2` 0.10.9, `hmac` 0.12.1, `pbkdf2`, `p256` 0.13.2
    and `hkdf` 0.12.4, plus `aes`, `ccm`, `cmac`, `sha1` and `chacha20`.
- **Userland TLS:** `libneo` (`userland/libneo/Cargo.toml:25-26`) and `fetch-broker` (`:40`) use `rustls` 0.23.40
  with `rustls-rustcrypto` 0.0.2-alpha.
  - That crate pulls `ed25519-dalek` **2.2.0** (with `curve25519-dalek` 4.1.3, `ed25519` 2.2.3, `signature` 2.2.0
    and `sha2` 0.10.9), `x25519-dalek` 2.0.1, `p256`/`p384`/`ecdsa`, `rsa` 0.9.10, and `aes-gcm`/`chacha20poly1305`.
  - `rustls-webpki` also pulls `ring` 0.17.14.
- **Elsewhere:** `vault-core` uses `argon2` 0.5.3 (BLAKE2), and `xtask` uses `blake3` and `sha2`.
- **So an Ed25519 verifier is already in `Cargo.lock`:** `ed25519-dalek` 2.2.0, in userland only, not in the kernel.

### 2. Candidates

**Metadata and trust model**
- **TUF specification.** `github.com/theupdateframework/specification`.
  - License: Community Specification License 1.0 (`LICENSE.md`). Tip `e2bc7d8` 2026-10-16, spec v1.0.37.
  - What it gives us:
    - four roles (root, targets, snapshot, timestamp; `tuf-spec.md:295-346`);
    - threshold signatures;
    - version numbers that only rise, giving rollback detection (`:189`, `:1346-1350`);
    - expiry against freeze attacks (`:178`), and fast-forward and mix-and-match defenses (`:168,185`);
    - root rotation by chaining N → N+1 (`:1310`).
  - **Role: design** (the security model to copy). Its expiry checks assume a trusted clock. Ours is the CMOS RTC
    read as local time (OT-85, `docs/OPEN-THREADS.md:80`), which anyone can set, so freeze protection offline is
    best-effort.
- **Uptane standard.** `github.com/uptane/uptane-standard`.
  - License: Community Specification License 1.0. Tip `a02f9ca` 2026-07-23; latest release 2.1.0 (README).
  - It adds a Director repository (per-device instructions) beside the Image repository (`uptane-standard.md:563-577`),
    plus "partial verification" for constrained devices (`:803`).
  - **Role: design only.** It is built for fleets with online directors. The one idea worth taking: a device reports
    its installed versions in a signed manifest. That would help a future fleet lane, not 1.0.
- **`tough`** (AWS TUF). `github.com/awslabs/tough`.
  - License: MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`, `tough/Cargo.toml`). Tip `98d8eb8` 2026-07-10;
    crates.io 0.24.0, 2026-07-10, 3.3M downloads.
  - Stack: **std only and async.** It needs tokio, futures, reqwest, `aws-lc-rs` (C/asm), serde_json and tempfile.
    No `no_std` in `lib.rs`.
  - The repo also holds `tuftool` (a CLI that builds repos and signs) and `olpc-cjson` 0.1.4 (MIT/Apache, std::io,
    497 lines). olpc-cjson is the canonical-JSON serializer TUF signatures are computed over.
  - Security: 0.20.0 (2025-03-27) fixed five GHSAs (`GHSA-5vmp-m5v2-hx47`, `-v4wr-j3w6-mxqc`, `-j8x2-777p-23fc`,
    `-76g3-38jv-wxh4`, `-q6r9-r9pw-4cf7`) plus a duplicate-keyid check and an expiry-time fix
    (`tough/CHANGELOG.md:60-64`). Earlier fixes were for openssl and chrono.
  - **Role: host signer/repo tool only** (tuftool), if we adopt TUF JSON. It cannot run in the OS.
- **`rust-tuf`** (crate `tuf`). `github.com/theupdateframework/rust-tuf`.
  - License: MIT/Apache-2.0 (`LICENSE-*`, `tuf/Cargo.toml`). Tip `219ca7d` 2026-08-24.
  - Releases: crates.io stable is 0.2.0 (2017). The newest is `0.3.0-beta14` (2025-10-20); the repo is at
    `0.3.0-beta15`, which is not on crates.io.
  - Stack: std and async (futures-io, http, chrono, `ring`).
  - **Role: design reference only.** It is perpetually beta and std.

**Signature crates (the in-OS verifier must be no_std + alloc)**
- **`ed25519-dalek`.** `github.com/dalek-cryptography/curve25519-dalek` (`ed25519-dalek/` subdir).
  - License: BSD-3-Clause (`ed25519-dalek/LICENSE`, Cargo.toml). Monorepo tip `d0d2dd7` 2026-11-29.
  - Releases: 3.0.0 on 2026-07-06 (MSRV 1.85, `sha2` 0.11, `curve25519-dalek` 5). We already lock 2.2.0.
  - Stack: `#![no_std]` (`src/lib.rs:242`) with optional `alloc`. `#![forbid(unsafe)]` in this crate; the
    backends are in curve25519-dalek.
  - Features: `verify_strict` (`src/verifying.rs:368`, weak-key forgery protection) and Ed25519ph.
  - Security: no audit note in the repo. Its README documents its validation criteria (`README.md:133+`).
  - **Role: in-OS verifier and host signer.** 2.2.0 reuses the `sha2` 0.10 already in the tree. 3.0 would add
    `sha2` 0.11 and curve25519-dalek 5 beside it.
- **`ed25519-compact`.** `github.com/jedisct1/rust-ed25519-compact`.
  - License: MIT (`LICENSE`). Tip `f7bc140` 2026-11-26; crates.io 2.6.1, 2026-11-07.
  - Stack: `cfg_attr(not(feature="std"), no_std)` (`src/lib.rs:98`). It has no required dependencies; `getrandom`,
    `ct-codecs` and `ed25519` are optional.
  - It rejects small-order R (`src/ed25519.rs:268`) and has a `self-verify` option against fault attacks.
  - **Role: an alternative verifier** if we want minimum code size and no curve25519-dalek in the kernel.
- **`salty`.** `github.com/ycrypto/salty`.
  - License: Apache-2.0 OR MIT. Tip `c7d3975` 2026-03-23; crates.io 0.3.0 (2023-10-21).
  - Stack: `#![no_std]`, aimed at Cortex-M.
  - **Role: not needed.** It is slower-moving and its target is embedded.
- **`minisign-verify`.** `github.com/jedisct1/rust-minisign-verify`.
  - License: MIT. Tip `aa7736f` 2026-11-26; crates.io 0.3.0, 2026-09-25, 25.5M downloads.
  - Stack: zero dependencies but **std** (`std::io` in `src/crypto/cryptoutil.rs:11`, `std::ops` in
    `curve25519.rs`). It carries its own Ed25519, BLAKE2b and SHA-512, about 2.9k lines.
  - Its verify checks S<L and rejects an identity key (`src/crypto/ed25519.rs`).
  - **Role: format reference.** We could adopt the minisign file format (Ed25519 over a BLAKE2b-512 prehash, plus a
    signed "trusted comment"). A no_std port is possible under MIT, but we already have a better Ed25519 in the lock.
- **`minisign`.** `github.com/jedisct1/rust-minisign`.
  - License: MIT. Tip `2a159a7` 2026-11-26; crates.io 0.10.0, 2026-09-25.
  - Stack: std, with `scrypt` for password-encrypted secret keys.
  - **Role: host signer option** (key generation, encrypted key at rest, signing). The `minisign` C CLI interoperates
    with it.
- **`sigstore-rs`.** `github.com/sigstore/sigstore-rs`.
  - License: Apache-2.0. Tip `7aea22a` 2026-11-22; crates.io 0.15.1, 2026-11-22.
  - Stack: std, heavy (async, chrono, ecdsa with std, and others). It verifies Fulcio certificates, Rekor
    transparency-log inclusion and OIDC identities.
  - **Role: not for 1.0.** It needs online Sigstore infrastructure and identity providers, which conflicts with a
    sovereign, offline root. A later option: publish release signatures to a transparency log from the host.

**Slot, boot-count and rollback systems**
- **MCUboot.** `github.com/mcu-tools/mcuboot`.
  - License: Apache-2.0 (`LICENSE`, `NOTICE`). Tip `fb9bda5` 2026-12-02; release v2.5.0 (tag).
  - Design points (C, `docs/design.md`):
    - swap or overwrite modes, and direct-xip "equal slots": boot the newest valid slot and erase an invalid one
      (`:375-393`);
    - test-then-confirm revert (`:508`);
    - an image trailer that resumes after power loss (`:538+`);
    - **downgrade prevention** (`:1424-1460`), with a security counter in a signed TLV, kept separately from the
      version number (it does not have to rise every release) and stored in trusted non-volatile storage;
    - `IMAGE_TLV_ED25519` (`:115`).
  - Security: release notes list GHSA-gcxh-546h-phg4 (`docs/release-notes.md:1162`).
  - **Role: design** (the direct-xip and confirm model, and the separate security counter). The code is
    flash-specific.
- **`embassy-boot`.** `github.com/embassy-rs/embassy` (`embassy-boot/`).
  - License: MIT OR Apache-2.0 (root `LICENSE-*`, crate Cargo.toml). Repo tip `922b124` 2026-12-02; crates.io
    0.7.0, 2026-03-20.
  - Stack: `#![no_std]`. Its partitions are BOOTLOADER, ACTIVE, DFU and STATE. The state magics are
    `BOOT 0xD0 / SWAP 0xF0 / REVERT 0xC0` (`src/lib.rs:34-37`): trial boot, `mark_booted`, and revert.
  - It verifies the DFU signature before swapping, through `embassy-crypto` Ed25519 (`src/boot_loader.rs:169-182`).
  - It is tied to `embedded-storage` NOR-flash traits, and `embassy-crypto` depends on a git-pinned `unitrait`.
  - **Role: design reference** for a small, power-fail-safe state machine with fuzz and power-fail tests
    (`embassy-boot/fuzz`). Vendoring it is not worth it: we boot through Limine from FAT, not from flash.
- **systemd Automatic Boot Assessment.** `github.com/systemd/systemd` (`docs/AUTOMATIC_BOOT_ASSESSMENT.md`,
  `src/bless-boot/`).
  - License: LGPL-2.1-or-later for these files (SPDX in the doc front matter and the `.c` files). Tip `3b23715`
    2026-12-02; release v262 (v263-rc1 tagged).
  - Design: entry filenames carry `+LEFT-DONE` counters. The loader decrements the counter and prefers entries with
    tries left. `boot-complete.target` lets `bless-boot` mark an entry good (`:13-90`).
  - **Role: design only (LGPL, never copied).**
- **ChromeOS vboot.** `github.com/coreboot/vboot` (the googlesource origin returned 403 through the proxy).
  - License: BSD-3-style (Chromium OS Authors, `LICENSE`). Tip `34493ab` 2026-12-02.
  - Design:
    - GPT attribute bits hold the slot state: priority, tries (max 15), successful, and an error counter
      (`firmware/lib/cgptlib/include/cgptlib_internal.h:35-46`);
    - firmware picks the highest priority that is successful or has tries left;
    - kernel rollback versions live in TPM-backed secdata (`firmware/2lib/include/2secdata.h:83`).
  - **Role: design.** It is the clearest priority/tries/successful encoding.
- **Android A/B (update_engine, IBootControl).** **Not verified**: the `android.googlesource.com` clone returned 403,
  and the GitHub `aosp-mirror` repos were unavailable. Do not rely on memory of its slot-metadata or payload format
  until it is fetched.
- **Fuchsia OTA.** **Not verified**: the source was unreachable here.
- **RAUC.** `github.com/rauc/rauc`.
  - License: **LGPL-2.1-or-later** (`COPYING`, `README.rst:292-300`). Tip `1e6ff0d` 2026-11-30; release v1.15.2.
  - Design:
    - bundles are signed with CMS and are dm-verity "verity" bundles (`docs/advanced.rst:450,758`);
    - slots are marked with `status mark-good/mark-bad` (`docs/basic.rst:301`);
    - bootchooser keeps `remaining_attempts` and `priority` per slot (`docs/integration.rst:848-952`).
  - **Role: design only.**
- **SWUpdate.** `github.com/sbabic/swupdate`.
  - License: **GPL-2.0-only** (`COPYING`; 23 of the `core/*.c` files carry `SPDX GPL-2.0-only`). Tip `2dcdc87`
    2026-12-02; release 2026.05.2.
  - **Role: design only.** Its value (signed `sw-description`, handler model) is covered by RAUC and Mender.
- **Mender client.** `github.com/mendersoftware/mender`.
  - License: Apache-2.0 (`LICENSE`: "All content… Apache License v2, unless indicated otherwise"). Tip `6267775`
    2026-12-02; release 5.2.1.
  - It is C++ and server-coupled. Its `support/modules/rootfs-image` drives A/B through bootloader-env
    `upgrade_available`/bootcount.
  - **Role: design** (the commit-after-health-check flow). The code is not portable to us.
- **OSTree.** `github.com/ostreedev/ostree`.
  - License: **LGPL-2.0-or-later** (`COPYING`; source SPDX `LGPL-2.0+`). Tip `7317776` 2026-12-01; release v2026.7.
  - OT-51 is already grounded in it (`THINK-2026-07-10-ot51…:30`). **Role: design only.**
- **bootc.** `github.com/containers/bootc`.
  - License: MIT OR Apache-2.0. Tip `15f9f67` 2026-12-02; release v1.17.5.
  - It is std Rust over ostree and container images. **Role: design** (an image-based update as one transactional
    unit). The code is Linux-bound.

**Delta updates**
- **`bsdiff` (bsdiff-rs).** `github.com/space-wizards/bsdiff-rs`.
  - License: BSD-2-Clause (`LICENSE`, Colin Percival lineage). Tip `5486a14` 2025-06-04; crates.io 0.2.1,
    2025-03-31.
  - Stack: std (`std::io` in `src/patch.rs:30`), but the patcher is 131 lines with no dependencies, so a no_std port
    is small. It does no compression of its own.
  - **Role: optional in-OS patch applier** (a port), with the diff run on the host.
- **`qbsdiff`.** `github.com/hucsmn/qbsdiff`.
  - License: MIT. Tip `8a0de53` 2025-08-25; crates.io 1.4.4, 2025-08-24.
  - Stack: std, with rayon, bzip2 and suffix_array. Its patch format is bsdiff-4 compatible (README:9,65).
  - **Role: host differ**, if we choose bsdiff-4 patches.
- **`bidiff`.** `github.com/divvun/bidiff`.
  - License: Apache-2.0 OR MIT. Tip `1447c61` 2026-11-11 (2.0.0-dev); crates.io 1.0.0 dates from **2020-09-09**.
  - Stack: std (`src/lib.rs:19-33`), with optional zstd (C) and rayon.
  - **Role: not chosen.** The published release is stale.
- **`ruzstd`.** `github.com/KillingSpark/zstd-rs`.
  - License: MIT. Tip `881ce5d` 2026-11-17; crates.io 0.9.1, 2026-10-11, 87M downloads.
  - Stack: `#![no_std]` + alloc (`ruzstd/src/lib.rs:14`). It is a complete pure-Rust decoder, about 1.4–3.5× slower
    than C (`Readme.md:16-29`). The encoder supports only "Fastest".
  - Dictionaries: the decoder takes formatted dictionaries (`decoding/dictionary.rs:45`, magic `37 A4 30 EC`), and
    the `Dictionary` fields are public. Whether raw-content `zstd --patch-from` deltas, which need a long window,
    decode correctly is **not verified**.
  - **Role: in-OS decompressor** for compressed whole-file updates, and possibly the delta path later.

### 3. Comparison

| Candidate | License (verified) | Last commit | Latest release | no_std fit | Role for us | Verdict |
|---|---|---|---|---|---|---|
| TUF spec | Community Spec 1.0 | e2bc7d8 2026-10-16 | v1.0.37 | n/a | Trust model: roles, thresholds, versions, expiry, root rotation | **Adopt the semantics** |
| Uptane | Community Spec 1.0 | a02f9ca 2026-07-23 | 2.1.0 | n/a | Fleet/director ideas | Design, post-1.0 |
| tough / tuftool | MIT OR Apache-2.0 | 98d8eb8 2026-07-10 | 0.24.0 (2026-07-10) | No (tokio, aws-lc-rs) | Host repo tool, if TUF JSON | Host-only option |
| rust-tuf (`tuf`) | MIT/Apache-2.0 | 219ca7d 2026-08-24 | 0.3.0-beta14 (beta) | No | none | Reject |
| ed25519-dalek | BSD-3-Clause | d0d2dd7 2026-11-29 | 3.0.0 (2026-07-06); 2.2.0 in our lock | **Yes** (`no_std`, opt. alloc) | In-OS verifier + host signer | **Adopt** (2.2.x first) |
| ed25519-compact | MIT | f7bc140 2026-11-26 | 2.6.1 (2026-11-07) | **Yes** (no deps) | Lean alternative verifier | Fallback |
| salty | Apache-2.0 OR MIT | c7d3975 2026-03-23 | 0.3.0 (2023) | Yes | none | Not needed |
| minisign-verify | MIT | aa7736f 2026-11-26 | 0.3.0 (2026-09-25) | No (std::io) | Format reference | Design/format |
| minisign | MIT | 2a159a7 2026-11-26 | 0.10.0 (2026-09-25) | No | Host key and signing tool | Host option |
| sigstore-rs | Apache-2.0 | 7aea22a 2026-11-22 | 0.15.1 (2026-11-22) | No | Online transparency/identity | Not for 1.0 |
| MCUboot | Apache-2.0 | fb9bda5 2026-12-02 | v2.5.0 | C, flash | Confirm/revert + security counter | Design |
| embassy-boot | MIT OR Apache-2.0 | 922b124 2026-12-02 | 0.7.0 (2026-03-20) | Yes, NOR-flash traits | State-machine + power-fail tests | Design |
| systemd boot assessment | LGPL-2.1+ | 3b23715 2026-12-02 | v262 | n/a | `+LEFT-DONE` tries, bless | Design only (LGPL) |
| ChromeOS vboot | BSD-3-style | 34493ab 2026-12-02 | n/a (mirror) | C | priority/tries/successful; TPM rollback versions | **Design model for slots** |
| Android A/B | not verified | not verified | not verified | — | — | Fetch before citing |
| Fuchsia OTA | not verified | not verified | not verified | — | — | Fetch before citing |
| RAUC | LGPL-2.1+ | 1e6ff0d 2026-11-30 | v1.15.2 | C/GLib | Bundle + slot-status design | Design only (LGPL) |
| SWUpdate | GPL-2.0-only | 2dcdc87 2026-12-02 | 2026.05.2 | C | — | Design only (GPL) |
| Mender client | Apache-2.0 | 6267775 2026-12-02 | 5.2.1 | C++ | Commit-after-health flow | Design |
| OSTree | LGPL-2.0+ | 7317776 2026-12-01 | v2026.7 | C | Deployment model (in OT-51) | Design only (LGPL) |
| bootc | MIT OR Apache-2.0 | 15f9f67 2026-12-02 | v1.17.5 | No (Linux) | Image-as-transaction | Design |
| Limine (our loader) | BSD-2-Clause (`COPYING`) | 7166c86 2026-11-28 | v12.11.3; we pin v8.6.0 | n/a | `#blake2b` path hashes, config enroll; BLI one-shot in ≥11.4.0 | **Use its features** |
| bsdiff (bsdiff-rs) | BSD-2-Clause | 5486a14 2025-06-04 | 0.2.1 (2025-03-31) | No, 131-line patcher portable | In-OS patch apply (port) | Later, optional |
| qbsdiff | MIT | 8a0de53 2025-08-25 | 1.4.4 (2025-08-24) | No | Host differ (bsdiff-4) | Later, host |
| bidiff | Apache-2.0 OR MIT | 1447c61 2026-11-11 | 1.0.0 (2020) | No | — | Reject (stale release) |
| ruzstd | MIT | 881ce5d 2026-11-17 | 0.9.1 (2026-10-11) | **Yes** (`no_std`+alloc) | In-OS decompression | **Adopt** when compressing |

### 4. Recommendation

**The pieces**
1. **Signature: Ed25519 with `ed25519-dalek` 2.2.x and `verify_strict`.**
   - The verifier runs in-OS and needs no_std + alloc. The signer is a host xtask subcommand on the same crate.
   - The crate is already in `Cargo.lock` (userland), it is BSD-3, and staying on 2.2 reuses `sha2` 0.10.
   - Moving to 3.0 later is a separate bump.
   - Keep `ed25519-compact` (MIT, no dependencies) as the fallback, in case the verifier must sit in the kernel at
     minimum size.
2. **Metadata: TUF semantics on a LogansOS binary manifest, with a byte oracle.** Ship these TUF properties:
   - an offline **root** key set with a threshold, rotated by a chained root N → N+1, each version signed by the old
     and the new threshold;
   - a **release (targets) key**, signed by root;
   - monotonic **version** fields, refused if lower than the stored one;
   - per-file **length + BLAKE3** (matching NeoFS's existing content hash);
   - expiry checked against the RTC as best effort only.

   Leave out snapshot/timestamp for 1.0. Their freeze protection needs a trusted clock and an online timestamp key.
   Add them when an update server exists.

   Why not TUF JSON: no no_std TUF client exists (tough and rust-tuf are std/async), so a JSON verifier would need a
   ported canonical-JSON serializer (`olpc-cjson` is std::io). That is more parser surface in the trust path. A fixed
   binary manifest also falls under the format/ABI byte-oracle rule (CLAUDE.md). If J.c. wants interop with tuftool,
   the alternative is real TUF JSON plus a ported olpc-cjson.
3. **Slots and rollback: ChromeOS-style per-slot state, on the existing ESP slots.**
   - Each slot gets a record `{priority, tries_left, successful, security_counter}`, kept in NeoFS and mirrored into
     the one-sector commit the installer already defines (`ot87-installer.md:752`).
   - An update follows these steps:
     1. verify the manifest in NeoFS;
     2. copy into the inactive slot, flush, read back;
     3. write `limine.conf` entries with `#<blake2b>` per file. Limine v8.6.0 then catches a torn copy. It panics
        rather than falling back, so this checks integrity only;
     4. set the new slot to tries=N and successful=0;
     5. flip.
   - The new system marks itself good after a health check (embassy-boot `mark_booted`, systemd `bless-boot`,
     Mender commit).
   - **Gap: Limine has no boot counting.** There are two ways to close it:
     - **(i)** Upgrade Limine to ≥11.4.0 and use `LoaderEntryOneShot` for the trial boot, keeping `default_entry`
       on the old slot until the system marks itself good. This needs a UEFI runtime `SetVariable` path in the
       kernel, which does not exist today. Bonus: a hang or panic falls back to the old slot on the next power
       cycle with no code from us.
     - **(ii)** Keep v8.6.0 and have the new kernel decrement tries itself very early, reverting `default_entry`
       when tries reach 0. This is weaker: a kernel that dies before that point cannot revert itself, so a person
       would have to pick the entry at the menu, and `timeout: 0` hides the menu today.

     Recommend (i).
4. **Anti-rollback:**
   - Keep an MCUboot-style **security counter**, separate from the version, so that a same-epoch downgrade (for
     example a user's `neo> rollback`) stays allowed.
   - Store it in NeoFS for 1.0. That stops a remote attacker but not someone with the disk. Moving it to TPM NV or
     another tamper-resistant store is a later lane.
5. **Deltas: defer.**
   - A deployment is 127.5 MiB unstripped. The kernel strips to about 7.1 MiB (`ot87-installer.md:781,789`).
   - First ship whole-file updates, optionally compressed with zstd and decoded in-OS by `ruzstd` (MIT, no_std).
   - Deltas would come later: bsdiff-4 patches from `qbsdiff` on the host and a no_std port of the 131-line
     `bsdiff-rs` patcher (BSD-2) in the OS.

**Reusable or custom**
- **Reused:**
  - `ed25519-dalek` (or `ed25519-compact`), `blake3` and `ruzstd`;
  - Limine's hash and enroll features;
  - the installer's slot writer and single-sector commit (built).
- **Custom:**
  - the manifest format with its byte oracle;
  - the root-rotation and version logic (from the TUF spec §5 workflow);
  - the slot-state record and blessing;
  - the EFI variable writer (option i);
  - the host signing tool.
- **Never copied:** RAUC, SWUpdate, systemd, OSTree.

**Risks**
- **Signing-key custody.** One offline root, or a threshold across devices or people? Losing root means no updates
  can be signed. Leaking it means anyone can push one.
- **Clock-dependent expiry** on an RTC anyone can set.
- **The ESP copy is not authenticated by Limine** unless Secure Boot and `enroll-config` are on, and Secure Boot is
  deferred. Until then, an attacker who can write the ESP can still swap the boot copy. Verification protects the
  update channel, not physical access.
- **The Limine upgrade (8.6 to 12.x)** touches every boot scenario, so it takes the 4-shard QEMU gate and a Zenbook
  run.
- **Android/Fuchsia were not verified.** Fetch them before any dispatch cites them.

**Needs J.c.'s decision** (recorded as his in OT-121 and the gap map, decision 2):
- (a) the **signing root**: who holds the root key or keys, the threshold, offline storage, and the rotation and
  revocation policy;
- (b) the **slot model**: confirm ESP A/B with a NeoFS authority (installer option (a)), the tries count N, and the
  health check that marks a boot good;
- (c) the **Limine upgrade** to ≥11.4.0 plus an EFI variable writer (option i), versus kernel-side counting
  (option ii);
- (d) **TUF JSON interop versus a binary manifest**;
- (e) where the **anti-rollback counter** lives (NeoFS now, TPM later).
## A4. Network and parser hardening

Survey date 2026-12-02. Repo state: `/home/user/logansos` @ `7f7094a9` (2026-12-02). All licences were read from
LICENSE files and `Cargo.toml` in fresh shallow clones under
a scratch directory (not kept). Release data comes
from the crates.io API. RustSec data comes from `rustsec/advisory-db` @ `9f3c50a` (2026-12-02). No downloaded code was
built or run.

### 1. What we have today

| Surface | What it is | Where (file:line) | Testing today |
|---|---|---|---|
| TCP/IP | **Our own stack.** `tcp.rs` is described as a "Hand-rolled TCP foundation" (2015 lines). It sits beside our own `ipv4`, `ipv6`, `arp`, `ndp`, `icmpv6` and `rx` modules. smoltcp 0.13.1 is linked, but only through a thin `phy::Device` adapter used by one smoke scenario. | `kernel/src/net/tcp.rs:2`; `kernel/src/net/smoltcp_wrap.rs:2`; `kernel/Cargo.toml:52` (smoltcp, `medium-ethernet`,`proto-ipv6`,`socket-raw`); used only at `kernel/src/test_harness.rs:41464` (`neo-test-phase4-virtio-net-smoltcp-wrap-smoke`, `kernel/Cargo.toml:2090`) | QEMU scenarios. Host KATs cover only `rx_logic`/`egress_logic` (`tools/net-rx-logic-tests/src/lib.rs:6,9`), `if_status_logic`, `identity_logic` and `rtl8125_logic`. **The parsers' `#[cfg(test)]` blocks** (dns 3, dhcpv4 1, tcp 4, ipv4 1, ndp 2, arp 1; ipv6/icmpv6 0) **are not run by CI.** `cargo test --workspace --exclude neoplutarch-kernel` (`.github/workflows/ci.yml:1017`, `scripts/worker-close-gate.sh:82`) skips the kernel, and I found no other step that runs them. |
| DHCPv4 | Our own: "Minimal DHCPv4 state machine" | `kernel/src/net/dhcpv4.rs:2`; `parse_message` `:417` | Same gap as above. No fuzzing. |
| DNS | Our own: "Hand-rolled RFC 1035 stub resolver". It has no truncation/TCP fallback (OT-111 FM-5-1). | `kernel/src/net/dns.rs:2`; `parse_response` `:416`; `read_name` `:524` | One loop test (`compression_loop_is_rejected`), not run in CI. Spot read: the 16-slot `visited` array counts **every label as well as every pointer hop** (`dns.rs:527-537`). A legal name with 16 or more labels is therefore rejected. The parser is loop-safe but has a functional cap, and forward pointers are accepted. |
| WPA/802.11 | Our own EAPOL/SAE/CCMP/BIP code on RustCrypto primitives | `kernel/src/net/wpa/*.rs`, `kernel/src/net/wifi/mlme_logic.rs` | Host KATs via `#[path]` (`tools/ai-ops-tests/src/lib.rs:119,160`). Not fuzzed. |
| kTLS record layer | Our own TLS 1.3 record framing, **ChaCha20-Poly1305 only** (OT-111 FM-5-3) | `kernel/src/net/tls_record.rs:2-5` | 4 unit tests, kernel-side (not run in CI) |
| TLS handshake | `rustls` 0.23 + `rustls-rustcrypto` **0.0.2-alpha** (no_std, `custom-provider`) | `userland/libneo/Cargo.toml:25-26`, `userland/fetch-broker/Cargo.toml:39-40` (+`tls12`). Locked versions: root `Cargo.lock` rustls **0.23.40** / webpki 0.103.13 (libneo); `userland/fetch-broker/Cargo.lock` rustls **0.23.46** / webpki 0.103.16 | The broker trusts **only the test root**: `fetch-broker/src/main.rs:55` → `libneo/src/tls.rs:27` `PHASE4_TEST_ROOTS`. There is no public CA store (OT-111 FM-5-4). |
| inflate/zlib | Vendored `miniz_oxide` 0.9.1 @ `7fc2dd45` (MIT/Zlib/Apache, used as MIT) | `third_party/miniz_oxide/VENDORED.md`; host-only consumer | KATs in `tools/miniz-oxide-logic-tests`; fuzzed (below) |
| PNG | Vendored `png` 0.18.1 @ `b2f10c6a` (= upstream HEAD). **Needs std, so it is host-only** and is never enabled for the OS target. | `third_party/png/VENDORED.md:26`; `userland/libneo/Cargo.toml:33,77` | KATs + fuzz |
| JPEG | Vendored `zune-jpeg` **0.5.16-rc3** @ `2f9086b0` (dev branch, a pre-release) + `zune-core`, `default-features=false` | `third_party/zune-jpeg/VENDORED.md` | KATs + fuzz. Upstream `dev` now has ≥20 zune-jpeg/zune-core commits past our base, including `7fb8416 fix(jpeg): reject scans out of progression in strict mode` and `9fa5ad7 fix(jpeg): bad ICC chunk numbering drops the profile`. |
| Decoder fuzz | **In-tree, coverage-blind mutational fuzzer**, not cargo-fuzz/libFuzzer. 60 s per target, seed 234, four targets, full tier only. | `.github/workflows/ci.yml:1154-1211`; rationale at `tools/image-decode-fuzz/src/lib.rs:8-14`; mutator `:376`; seeds = 2 zlib streams + 6 PngSuite `basn*` + 3 JPEGs (`lib.rs:204-226`) | Guards: panic=abort, timeout(1), an allocation-cap allocator. No coverage feedback, so 60 s of blind mutation reaches little depth. |
| Fonts (our text stack) | `ttf-parser` 0.25 (`no-std-float`, `opentype-layout`) | `userland/neo-text/Cargo.toml:21`; `neo-text/src/font.rs:59` `Face::parse` | Oracles in `scripts/fonts/` (freetype/harfbuzz/area). Not fuzzed. **Upstream declared unmaintained** (RUSTSEC-2026-0192). |
| Fonts/HTML/CSS (browser) | Servo closure: html5ever 0.40.1, cssparser 0.38, selectors 0.41, stylo 0.22, read-fonts/skrifa (3 versions each), **fontsan (C++ OTS) + harfbuzz-sys + freetype-sys**, `image` 0.25.10 (png, zune-jpeg 0.5.15, gif) | `userland/layout-smoke/Cargo.lock`, `userland/neo-layout-dom/Cargo.lock`; OTS/HarfBuzz noted at `userland/neo-crt/src/lib.rs:226` | No html5lib/WPT fixtures (OT-116 open) |
| Supply chain | `xtask vendor-verify` checks `third_party/*/vendor` against `.cargo-checksum.json` | `.github/workflows/ci.yml:1080-1081`; `tools/xtask/src/main.rs:10937` | **No cargo-audit or cargo-deny in any workflow** (grep of `.github/workflows/` finds neither). That is why every hit below went unnoticed. |

There are 15 first-party lockfiles: root `Cargo.lock`, `tools/{aarch64-virtio-barrier-lane,bench-harness,inference-latency-bench}`
and `userland/{stylo-smoke,servo-closure-smoke,browser-app,neo-layout-dom,cxx-runtime-smoke,mozjs-smoke,webrender-smoke,
swgl-smoke,std-real-smoke,fetch-broker,layout-smoke}`. The upstream lockfiles inside `third_party/ot61-*` were not
scanned.

### 2. RustSec hits on our lockfiles

Method: a scratch script parsed each first-party lockfile and matched it against every advisory's `patched`/`unaffected`
ranges, skipping withdrawn advisories. It does **not** apply `[affected.functions]`/arch filters, which is why the
reachability column exists. Reachability is my reading of the code and advisory text. I did not run an exploit.

| Advisory | Crate @ ours | Kind | Lockfile(s) | Fixed in | Reachable for us? |
|---|---|---|---|---|---|
| RUSTSEC-2026-0285 | rustls 0.23.40 | vuln: TLS 1.3 handshake msgs accepted across key change | root (libneo) | ≥0.23.45 | Yes, for libneo's TLS path; the transcript stays authenticated. **Bump.** The broker's 0.23.46 is fixed. |
| RUSTSEC-2026-0349 | rustls 0.23.40 | vuln: unauthenticated ServerHello downgrades later PQ key exchange | root | ≥0.23.46 | Low: we have no X25519MLKEM768 provider. Bump anyway. |
| RUSTSEC-2026-0346 / -0348 | rustls 0.23.40 | Debug leaks secrets / Brotli 1 GiB alloc | root | ≥0.23.46 | 0348 needs the `brotli` feature (off). 0346 applies if session values are ever `{:?}`-logged. |
| RUSTSEC-2026-0382 | rustls-webpki 0.103.13 (root) and 0.102.8 (root + broker) | vuln: distrusted emSign intermediates accepted | root, fetch-broker | ≥0.103.16 | The 0.103.13 copy is rustls's path validator: **bump**, though it matters only once we load a public CA store. The 0.102.8 copy is pulled by rustls-rustcrypto 0.0.2-alpha **only for `webpki::alg_id` constants** (`src/verify/{rsa,ecdsa,eddsa}.rs`), so the advisory can't be reached through it. It still fails any audit tool. |
| RUSTSEC-2026-0049 / -0098 / -0099 / -0104 | rustls-webpki 0.102.8 | CRL matching, name constraints ×2, CRL-parse panic | root, fetch-broker | ≥0.103.10–.13 | Not reachable: this copy supplies only `alg_id`, as above. It disappears with rustls-rustcrypto 0.1.0-pre.0. |
| RUSTSEC-2023-0071 | rsa 0.9.10 | Marvin timing attack | root, fetch-broker | ≥0.10.0 | A client verifying RSA signatures uses only the public key, so not reachable today. It disappears with rustls-rustcrypto 0.1 (rsa 0.10). |
| RUSTSEC-2026-0387 | crypto-bigint 0.5.5 | vuln: non-constant-time ops | root, fetch-broker | ≥0.7.6 | **Possibly** reachable via `elliptic-curve`/`p256` scalar arithmetic in ECDHE/ECDSA (kernel SAE uses p256 too). Not verified. It disappears with the RustCrypto 0.14 stack that rustls-rustcrypto 0.1 uses. |
| RUSTSEC-2026-0620 | curve25519-dalek 4.1.3 | AVX-512 backend miscomputes scalar mult | root, fetch-broker | ≥5.1.0 | 4.0–4.1.3 is affected on nightly builds running on AVX512IFMA+VL CPUs, and **we build on nightly**. x25519 (x-only) is unaffected; ed25519 verify "may be affected". The Zenbook (Lunar Lake) has no AVX-512, but `-cpu max` QEMU may. Low. |
| RUSTSEC-2026-0574…0582 (9) | heapless 0.9.3 | unsound (various APIs) | root (via smoltcp) | ≥0.9.4 | smoltcp is used by one smoke test only. `cargo update -p heapless`. |
| RUSTSEC-2026-0592 | url 2.5.8 | vuln: stack overflow in `Url::origin()` on nested `blob:` | layout-smoke, neo-layout-dom, stylo-smoke | ≥2.5.9 | **Yes**: the browser parses page-supplied URLs. Bump (it is pinned `=2.5.8` in `layout-smoke/Cargo.toml`). |
| RUSTSEC-2026-0544 | libz-sys 1.1.31 | vuln: zlib heap overflow in non-blocking `gzwrite` | layout-smoke, mozjs-smoke, neo-layout-dom | ≥1.1.33 | Only through the gz* file-write API, so unlikely reachable. Bump anyway: it is C. |
| RUSTSEC-2026-0594 | cookie 0.16.2, 0.18.2 | private-cookie nonce reuse after fork | layout-smoke, neo-layout-dom | ≥0.18.3 | Not reachable: no fork, and private cookies are not used. |
| RUSTSEC-2026-0190 | anyhow 1.0.102 | unsound `downcast_mut` | root (wit-bindgen build tooling) | ≥1.0.103 | Build-time only |
| RUSTSEC-2026-0192 | ttf-parser 0.25.1 | **unmaintained** | root (neo-text) | none; the advisory names `skrifa` | Yes: this is our font parser |
| RUSTSEC-2024-0436 | paste 1.0.15 | unmaintained | root, fetch-broker, neo-layout-dom | none | Proc-macro, informational |
| RUSTSEC-2025-0075/0080/0081/0098/0100 | unic-* 0.9.0 | unmaintained | layout-smoke, neo-layout-dom | none | Servo closure, informational |
| RUSTSEC-2025-0141 / 2026-0543 | bincode 1.3.3 / chrono 0.4.45 | unmaintained | layout-smoke, neo-layout-dom, webrender-smoke | none | Servo closure, informational |

There are no hits on the vendored codecs (miniz_oxide 0.9.1, png 0.18.1, zune-jpeg 0.5.16-rc3, zune-core), on fatfs or
acpi, or on smoltcp itself. The advisory DB has **no entry for rustls-rustcrypto**. The "unmaintained" concern in OT-111
comes from its README ("DO NOT USE THIS IN PRODUCTION") and its 2024 alpha, not from a RustSec notice.

### 3. Candidates

| Candidate | License (verified) | Last commit | Latest release | no_std fit | Role for us | Verdict |
|---|---|---|---|---|---|---|
| **cargo-audit** (rustsec/rustsec) | Apache-2.0 OR MIT (`cargo-audit/Cargo.toml`) | `7f5731f` 2026-12-01 | 0.23.0 (2026-11-10) | dev tool | CI: `cargo audit -f <lock>` for each of the 15 lockfiles. It reads the lockfile only and builds nothing. | **Adopt now** |
| **cargo-deny** (EmbarkStudios) | MIT OR Apache-2.0 (`Cargo.toml`, LICENSE-MIT/-APACHE) | `a3bae08` 2026-11-27 | 0.22.2 (2026-11-27), MSRV 1.95 | dev tool | CI: advisories plus **licence allowlist enforcement** (our MPL-compatible list) and bans/duplicates. It would flag 0BSD and CDLA-Permissive-2.0 below. | **Adopt** (alongside or instead of cargo-audit). Needs `cargo metadata` to resolve the target-only manifests (not verified here). |
| rustls (stable 0.23 line) | Apache-2.0 OR ISC OR MIT (`rustls/Cargo.toml`; LICENSE-APACHE/-ISC/-MIT) | `f789a3f` 2026-12-02 | 0.23.47 (2026-12-02); 0.24.0-dev.3 | `#![no_std]` + alloc | Keep; bump the root lock to ≥0.23.46. It has 7 cargo-fuzz targets (`fuzz/fuzzers/{client,server,deframer,fragment,message,persist,server_name}.rs`) + a 512-file corpus, and an **OSS-Fuzz project** (`projects/rustls`). OSS-Fuzz builds it with its default provider, **not rustcrypto**, so our provider combination is unfuzzed. | **Keep, bump.** On 0.24, providers move to separate crates and selection becomes mandatory (README:62-67), which means another migration. |
| **rustls-rustcrypto** | MIT OR Apache-2.0 (LICENSE-MIT/-APACHE, Cargo.toml) | `69e7716` 2026-11-09 | **0.1.0-pre.0 (2026-11-09)**; ours is 0.0.2-alpha (2024-04-24) | no_std+alloc (`validation/consumer-no_std` exists) | Our provider. 0.1.0-pre.0 moves to rsa 0.10, p256/p384 0.14, aes-gcm 0.11, x25519/ed25519-dalek 3, and drops the rustls-webpki 0.102 dep. That clears RUSTSEC-2023-0071, -2026-0387, the five 0.102.8 hits and (if dalek 3 pulls curve25519-dalek ≥5.1, not verified) -0620. It provides AES-GCM, which closes FM-5-3 on the userland side. README still says "DO NOT USE THIS IN PRODUCTION". It has no fuzz targets and is not in OSS-Fuzz. New dep: `getrandom 0.4` with `sys_rng`, and our custom-target backend is unverified. | **Upgrade to 0.1.0-pre.x now.** Maintenance has resumed, so it is no longer abandoned, but it is still a pre-release. Pair it with a different-provider differential (below). |
| graviola / rustls-graviola | Apache-2.0 OR ISC OR MIT-0 (`graviola/Cargo.toml`, LICENSE). **MIT-0 is not on our list**; we would take Apache-2.0 or ISC. | `246ae10` 2026-11-10 | graviola 0.4.5 (2026-11-10); rustls-graviola 0.4.0 | **std** (`is_x86_feature_detected!`, `low/x86_64/cpu.rs:131-135`); x86_64 needs AES/AVX2/ADX/BMI2/PCLMULQDQ (README:44) | A formally-verified-asm provider (s2n-bignum heritage) for the std-port userland only. Fuzz dir: `aead`, `kx`, `sha2`. | **Later candidate** for a std fetch-broker; not a no_std drop-in. |
| ring | Apache-2.0 AND ISC (`Cargo.toml`; LICENSE, LICENSE-BoringSSL, LICENSE-other-bits) | `b287c58` 2026-11-07 | 0.17.14 (2025-03-11) | no_std, but C/asm via `cc` (needs clang for our target, which we already have for mozjs/neo-crt) | Already in our locks as a resolved webpki dep. It is in OSS-Fuzz (`projects/ring`). It could be a **differential-test peer** for rustls-rustcrypto on the host. README: "It is an experiment." | Host differential peer; no change to the product path |
| aws-lc-rs | ISC AND (Apache-2.0 OR ISC); aws-lc-sys adds MIT, BSD-3-Clause, MIT-0 terms (`aws-lc-sys/Cargo.toml`) | `8b99798` 2026-12-02 | 1.19.0 (2026-10-28) | std + CMake C build | rustls's recommended provider | **Reject** for the OS: std, a large C build, MIT-0 terms |
| webpki-roots | **CDLA-Permissive-2.0** (`webpki-roots/Cargo.toml`, LICENSE-CCADB). The data comes from CCADB. | `7c51952` 2026-11-25 | 1.0.12 (2026-11-10) | `#![no_std]` | Turnkey `TrustAnchor` set for FM-5-4 | **Needs a PL licence decision.** CDLA-Permissive-2.0 is a data licence and is not on the allowlist. |
| **Mozilla `certdata.txt`** (nss-dev/nss `lib/ckfw/builtins/certdata.txt`) | **MPL-2.0** (file header lines 2-4) | `32bc0c7` 2026-12-02 | (NSS releases) | data | Build our own trust-anchor table with an xtask generator, raw-fetched per the byte-oracle rule. It holds 167 certificate objects. The generator **must honour the trust objects** (`CKA_TRUST_SERVER_AUTH`, distrust-after); webpki-roots does this for us. | **Preferred for FM-5-4** if CDLA is not approved. Add a KAT comparing it to webpki-roots' set as a cross-check. |
| smoltcp | **0BSD** (LICENSE-0BSD.txt, Cargo.toml). Public-domain-equivalent, but not literally on our allowlist. | `7de3776` 2026-11-24 | 0.14.0 (2026-08-17), MSRV 1.91; ours 0.13.1 | no_std (`lib.rs` cfg_attr) | Mature no_std TCP/IP + DHCPv4 + DNS sockets. Fuzz targets: `packet_parser`, `iface`, `dhcp_header`, ieee802154, sixlowpan, plus a 10-file corpus. Not in OSS-Fuzz. | **Do not replace our stack wholesale**, given the deep kernel wiring and fault containment. **Borrow:** use its wire-format parsers (`smoltcp::wire::{Ipv4Packet,TcpPacket,DhcpPacket,DnsPacket…}`) as a **differential oracle** in a host harness against our `ipv4`/`tcp`/`dhcpv4` parsers, and use its fuzz corpus as seeds. Ask the PL to add 0BSD to the allowlist, or to confirm it covers a crates.io dep. |
| hickory-proto | MIT OR Apache-2.0 (workspace `Cargo.toml`) | `6a39fbd` 2026-12-02 | 0.26.4 (2026-11-24) | `#![no_std]` (`crates/proto/src/lib.rs`) + alloc; deps data-encoding, ipnet, rand | Full DNS message parse/encode, including truncation and TCP framing (FM-5-1). Fuzz: `message`, `preserve_rdata`, `zone_file`; **OSS-Fuzz project** (`projects/trust-dns`). | **Strong candidate** to replace `dns.rs` message parsing in userland (the resolver belongs in the fetch broker anyway). In the kernel it is heavy, so use it at least as a host differential oracle. |
| simple-dns | MIT (LICENSE, `simple-dns/Cargo.toml`) | `9a59bb8` 2026-11-24 | 0.13.1 (2026-11-16) | no_std (cfg_attr) | Small DNS packet parser; fuzz target `packet_parse` | **Lightweight alternative** to hickory if kernel-side parsing stays |
| domain (NLnet Labs) | BSD-3-Clause (LICENSE, Cargo.toml) | `a658831` 2026-11-27 | 0.13.1 (2026-11-27) | `#![no_std]` | A comprehensive DNS library from the NSD/Unbound team. No `fuzz/` dir found at top level. | Viable. Heavier than simple-dns; second to hickory on fuzzing. |
| dhcproto | MIT (LICENSE, Cargo.toml) | `6194561` 2026-11-23 | 0.15.0 (2026-05-19) | no_std (`cfg_attr(not(test))`) | DHCPv4/v6 message codec. No fuzz dir. | Differential oracle for `dhcpv4::parse_message` (smoltcp's `DhcpPacket` + `dhcp_header` fuzz target is the better-fuzzed one) |
| miniz_oxide | MIT/Zlib/Apache (already verified in VENDORED.md) | `b28c237` 2026-11-02 (1 commit past ours: bounded compression) | 0.9.1 | no_std+alloc | Already vendored. Upstream has 5 fuzz targets (`fuzz_high`, `inflate_nonwrapping`, `roundtrip`, `roundtrip_zlib`, `via_flate2`) and an **OSS-Fuzz project**. | **Keep.** Well covered upstream. |
| zune-inflate | MIT OR Apache-2.0 OR Zlib | `220ce39` 2026-12-01 (monorepo) | 0.2.54 (2023-04-30); the repo copy says 0.2.0 (unreleased rewrite?) | no_std | Alternative inflater; fuzz targets `decode_buffer`, `decode_zlib`, `roundtrip*` | Not needed. Use it as a **differential inflater** in the fuzz harness. |
| png (image-rs) | MIT OR Apache-2.0 | `b2f10c6` 2026-09-23 (= ours) | 0.18.1 | **std-only** | Already vendored (host). Fuzz: `decode`, `buf_independent`, `roundtrip`; **1216-file `fuzz/corpus`**, full PngSuite (`tests/pngsuite`, licence: "Permission to use, copy, modify and distribute… without fee", © W. van Schaik); OSS-Fuzz (`projects/image-png`) | Keep for the host. **Borrow its corpus and PngSuite** as seeds. |
| **zune-png** | MIT OR Apache-2.0 OR Zlib (`crates/zune-png/Cargo.toml`) | `220ce39` 2026-12-01 | 0.5.2 (2026-03-11) | **no_std + alloc** (`std` is a feature) | The only path to **PNG on the no_std OS target** today, since `png` needs std. Fuzz dir present. Shares `zune-core` with our vendored jpeg. | **Adopt** for the OS-target PNG decoder. Differential-test it against `png` on the host. |
| zune-jpeg | MIT OR Apache-2.0 OR Zlib | `220ce39` 2026-12-01 | 0.5.15 stable / 0.5.16-rc3 (ours; HEAD is rc4) | no_std+alloc | Already vendored. Fuzz targets `decode_apis`, `decode_buffer`, `decode_incremental`, `fuzz_idct`. Not in OSS-Fuzz directly (`image-rs` OSS-Fuzz covers it indirectly). | Keep. **Re-vendor** past `7fb8416`/`9fa5ad7`, or pin to a stable release rather than an rc. |
| **zune-image `fuzz-corpus/`** | Repo licence MIT/Apache/Zlib; no per-file provenance notice ("Thanks to Shnatsel for providing the corpus") | `220ce39` | n/a | data | 726 inflate + 1837 jpeg + 837 png adversarial files | **Borrow as seeds** for `image-decode-fuzz` (test data, not shipped) |
| jpeg-decoder | MIT OR Apache-2.0 | `eb2d7c0` 2025-06-21 | 0.3.2 (2025-06-21) | std | `image` dropped it for zune-jpeg | Reject. Stale. |
| **skrifa / read-fonts** (fontations) | MIT OR Apache-2.0 (workspace Cargo.toml, LICENSE-MIT/-APACHE) | `a36b88b` 2026-12-01 | skrifa 0.50.0, read-fonts 0.47.0 (2026-11-10) | no_std (cfg_attr) | Replace `ttf-parser` in `neo-text` (the RustSec-named successor). Servo already links it (3 versions each in the browser locks). 11 fuzz targets (charmap, outline, color, name, type1…), `font-test-data/`, **OSS-Fuzz project** (`projects/fontations`). | **Adopt.** Migrate `neo-text` off ttf-parser. |
| ttf-parser | MIT OR Apache-2.0 | `0c72912` 2026-08-06 | 0.25.1 (2024-11-29) | no_std | Ours today. It has an OSS-Fuzz project, but upstream says unmaintained (RUSTSEC-2026-0192). | Replace with skrifa |
| html5ever | MIT OR Apache-2.0 | `492f52a` 2026-11-14 | 0.40.1 (= ours) | std | Already in the browser closure. Fuzz `fuzz_document_parse`; OSS-Fuzz `projects/servo` also fuzzes xml5ever, cssparser and url. | Keep |
| **html5lib-tests** | MIT (LICENSE) | `c5495c5` 2026-11-05 | n/a | data | The OT-116 fixture set. html5ever pins it as a submodule at `f994590`. HEAD carries `tokenizer/`, `serializer/`, `encoding/`; **`tree-construction/` is not at HEAD**, so use the pinned commit. | **Borrow** (raw `git`), closes OT-116 |
| WPT | BSD-3-Clause (LICENSE.md) | `d7c0a00` 2026-12-02 | n/a | data | CSS/HTML conformance subsets | Borrow selectively, later |
| cargo-fuzz | MIT OR Apache-2.0 | `bf2fc66` 2026-07-20 | 0.13.2 (2026-06-09) | dev tool (libFuzzer: Apache-2.0 WITH LLVM-exception; not verified here) | Coverage-guided fuzzing on the pinned nightly (`-Zsanitizer=address`) | **Adopt for a scheduled/nightly job.** Keep the in-tree harness as the fast deterministic merge check. |

### 4. Recommendation

**Top picks, in order of value per effort**

1. **Add `cargo audit` (or `cargo deny check advisories licenses`) to CI over all 15 lockfiles.** It is a GitHub-hosted
   job and uses no QEMU runner. The sweep above found 34 distinct advisories on our locks (25 vulnerability or unsound, 9 unmaintained), none of them visible to CI
   today. Then run `cargo update` on the root lock: rustls 0.23.40→≥0.23.47, rustls-webpki→≥0.103.17, heapless→0.9.4,
   anyhow→≥1.0.103. Bump `url` to ≥2.5.9 and `libz-sys` to ≥1.1.33 in the browser closures.
2. **Upgrade `rustls-rustcrypto` 0.0.2-alpha → 0.1.0-pre.0.** This answers the OT-111 "unmaintained" question: the
   project is active again, and the upgrade removes the rsa/crypto-bigint/webpki-0.102 hits and adds AES-GCM.
   Mitigate the pre-release status with a **host differential test** that does handshake and record round-trips
   against a ring-provider rustls peer, plus the rustls fuzz corpus run with our provider. Nobody upstream fuzzes
   that combination.
3. **FM-5-4 trust store: generate from Mozilla `certdata.txt` (MPL-2.0)** with an xtask generator and a KAT
   cross-checked against webpki-roots' anchor list. Use `webpki-roots` directly only if the PL adds
   CDLA-Permissive-2.0 to the allowlist.
4. **Font parsing: migrate `neo-text` from ttf-parser to skrifa/read-fonts.** It is unmaintained upstream, the
   successor is already in our browser closure, and it is OSS-Fuzz-covered.
5. **Make the decoder fuzz meaningful.** Seed it from zune-image `fuzz-corpus/` (3400 files) and image-png
   `fuzz/corpus` + PngSuite. Add a nightly `cargo fuzz` (coverage-guided) job over the same targets. Add zune-png as
   the no_std OS-target PNG path and fuzz it differentially against `png`.

**Already well covered:** inflate (miniz_oxide: upstream fuzz + OSS-Fuzz + our harness), PNG on the host
(image-png + OSS-Fuzz), html5ever/cssparser/url (OSS-Fuzz `servo`), the rustls state machine itself (OSS-Fuzz), and
vendored-crate integrity (`vendor-verify`).

**Biggest risks in the untrusted-input surface today**

- **The kernel network parsers** (`tcp.rs`, `ipv4.rs`, `ipv6.rs`, `ndp.rs`, `icmpv6.rs`, `arp.rs`, `dhcpv4.rs`,
  `dns.rs`) are hand-rolled, run **in ring 0**, are never fuzzed, and their unit tests don't run in CI. A parse bug
  there is a kernel compromise from the LAN. This is the largest gap.
- The TLS provider is a pre-release, explicitly "not for production", and its combination with rustls is unfuzzed.
- libneo's rustls 0.23.40 carries a live protocol-conformance advisory (RUSTSEC-2026-0285).
- The browser's C/C++ parsers (OTS/fontsan, HarfBuzz, FreeType, zlib via libz-sys, SpiderMonkey) are memory-unsafe
  and have no harness here. Upstream OSS-Fuzz covers them only in their native builds, not on our neo-crt port.

**What still needs custom work**

- A host **network-parser fuzz harness** in the existing `image-decode-fuzz` style. Pull the kernel-free parse
  functions in via `#[path]`, as `net-rx-logic-tests` already does; this may first need `dns`/`dhcpv4`/`tcp`
  parse logic split into `*_logic.rs`. Use **smoltcp `wire` + hickory-proto/simple-dns + dhcproto as differential
  oracles**, and smoltcp's corpus as seeds. Also run the existing kernel `#[cfg(test)]` parser tests on the host
  (they are dead weight today).
- DNS: a truncation→TCP path (FM-5-1). Fix the `read_name` cap so labels and pointer hops are counted separately
  (`dns.rs:527-537`).
- An AES-GCM record path in `kernel/src/net/tls_record.rs` (FM-5-3), if kTLS stays in the kernel.
- Licence decisions for the PL: **0BSD** (smoltcp, already a dep), **CDLA-Permissive-2.0** (webpki-roots), and
  **MIT-0** (offered by graviola/aws-lc; avoidable by choosing Apache/ISC).

Not verified: the reachability of crypto-bigint 0.5 in our p256 paths, curve25519-dalek's version under
rustls-rustcrypto 0.1, getrandom 0.4 `sys_rng` on our target, cargo-deny's handling of the target-only manifests, and
the libFuzzer runtime licence.
