<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 486 — PR #139 seed-path code review — Jarvis

**Verdict: FAIL / changes requested.** The permanent jitter-health thresholds are unreachable through the collector, and the revised boot gate can silently reuse an old ISO after a failed build. Neither issue is exposed by the 21 passing host KATs.

Reviewed the repository code at **`3e5c599f72ce065ed750bfdbf6818ec45567c6ab`**, not the later main tree. Read the PR body, the THINK §4.1/§6, the seed policy, entropy collector, DRBG, global RNG, host KATs, feature wiring and boot script. RETURN branch starts at `origin/main` **`68f6ec7629afb573e9c19f8289895bae9f6286ec`**, as the dispatch requires. This is Section 486's code review; the independent security read is Section 487.

All `file:line` references below refer to the reviewed head unless explicitly stated otherwise.

## Section 486 checklist

| Item | Result | Enforcing code and evidence |
|---|---|---|
| RDRAND use and self-test | **PASS** | `kernel/src/rng/seed_logic.rs:122` decodes CPUID.01H:ECX[30]. Both callers guard execution: `kernel/src/rng/entropy.rs:62` and `:90`. `entropy.rs:168` uses `rdrand` followed by `setc`, without `preserves_flags`; `:176` accepts only `rdrand_word_ok`, whose predicate at `seed_logic.rs:159` requires CF=1 and a non-all-ones word. Ten retries per word, then failure. `seed_logic.rs:69`, `:70` and `:188` implement eight usable draws and at least five changing adjacent transitions out of seven, rejecting missing/all-ones draws. Four additional seed words must also succeed (`entropy.rs:98`); otherwise all RDRAND seed words are cleared (`:106`). |
| Jitter design, stuck/RCT/APT tests and entropy estimate | **FAIL** | The design port and local numerical thresholds check out, but collector integration prevents permanent failure at 180/479; see F1. Stuck derivatives are computed with wrapping subtraction at `seed_logic.rs:313`, two samples prime references (`:317`), and zero first/second/third derivatives are rejected (`:320`). RCT trips at 90 (`:340`), resets on a good sample (`:347`), and its isolated state machine can report permanent at 180 (`:334`). APT compares the full normalized delta, counts the first symbol, resets after 512 observations and trips at 459 (`:352`, `:368`, `:376`); its isolated permanent cutoff is 479 (`:362`). The source assumes **1/3 bit per accepted sample**, from upstream's minimum OSR=3, not an entropy measurement of this Rust loop (`seed_logic.rs:33`). It requires **963 good samples**, `(256+65)*3` (`:39`). See the qualification limit below. |
| Credit policy in one place | **PASS for the new/product path** | `seed_logic.rs:28` sets `RDRAND_CREDIT_PRE_ZEN_AMD = false`; `:146` applies it below family 17h; `:455` requires both a successful RDRAND status and that policy. `entropy.rs:142` calls the decision before returning a seed. On pre-Zen AMD, successful RDRAND words enter the hash (`:148`) but cannot satisfy credit. Every reseed calls the same collector (`drbg.rs:83`). The explicitly requested legacy kill-switch remains an exception: it credits RDRAND on these CPUs (`entropy.rs:54`), exactly as the PR body says. There is no runtime fallback from the new path into legacy. An unqualified, all-builds claim that no path credits pre-Zen RDRAND would be false; the feature-off construction deliberately does so. |
| Fail closed, including reseed | **PASS for rejected source statuses** | `seed_logic.rs:455` returns `Err` when neither source is credited. `entropy.rs:142` propagates that error before hashing/returning a seed. `drbg.rs:34` and `:83` call the same non-returning `fail_closed` at init and reseed. `drbg.rs:99` prints the stage and named reason, then panics; `seed_logic.rs:430` formats only statuses/counts/vendor/family, without seed material. Global publication follows successful initialization (`rng/mod.rs:53`); reseeding precedes generation (`drbg.rs:53`). Serial output reaches the progress console when enabled (`kernel/src/drivers/console/serial.rs:204`). This verifies enforcement of the credit verdict, not the physical entropy assumption. |
| Hand-written host KAT oracles | **PASS** | `tools/rng-logic-tests/src/lib.rs:23` mounts the actual pure kernel module. Raw A8-6410 words are literal inputs at `:33`; expected vendor/family/RDRAND are literal assertions at `:78`. Independently fetched InstLatx64 words match them. `:66` checks literal OSR, sample count and cutoff values, so subsequent loop bounds using those constants are not self-derived oracles. `:149` checks exact four/five-change boundaries; `:251`, `:267`, `:313` and `:367` use explicit expected failures/counts/strings. **Coverage limitation:** the permanent-RCT test keeps inserting into one `Health` after errors (`:264`), which production never does. It therefore does not cover F1. |
| Kill-switch construction | **PASS** | With `rng-jitter-seed` off, `entropy.rs:46` selects only `legacy`. `:65` collects four RDRAND words, copies their little-endian bytes, and XORs four timer samples at `:77`. `:208` preserves the previous two-TSC XOR and the `black_box(iterations)` operation. Compared with the merge-base construction, the functional changes are the CPUID guard and rejection/retry of all-ones. DRBG seed mixing is unchanged (`drbg.rs:109`, `:118`). Error diagnostics and the initialized banner change, but the successful construction is retained. |
| Witness excluded from product | **PASS** | `kernel/Cargo.toml:419` makes the witness imply `rng-jitter-seed`, which implies `kernel-rng` at `:415`, ensuring `rng/mod.rs` is compiled. Its `:20` conjunction emits the `compile_error!` at `:21` whenever witness and product coexist. The product-image feature list enables the real jitter path (`tools/xtask/src/main.rs:8527`). An actual kernel check of `product,rng-fail-closed-witness` failed with precisely that compile error. |
| Nothing weakened | **FAIL** | All five flagged allowances are individually justified, as detailed below. However, the new `build()` helper at `scripts/ci/rng-seed-boot.sh:34`, invoked through command substitution at `:47`, can hide a build failure and boot stale content; its cache also ignores source changes. See F2. The final explicit verdict does not prove which source revision the ISO contains. |

## F1 — P2: permanent health failures cannot be reached through collection

**Location:** `kernel/src/rng/entropy.rs:288`, `:294`, `:311`, `:323`; corresponding thresholds at `kernel/src/rng/seed_logic.rs:334` and `:362`.

On the first RCT/APT intermittent error, startup or collection immediately breaks. The next attempt constructs a completely new `Health`, clearing counters, the APT window and derivative references. A single insertion increments a counter by at most one, so neither 180 nor 479 can be reached before the earlier 90/459 return discards that state. Consequently, the collector's `f.permanent()` branch at `entropy.rs:325` is unreachable for these failures. State is also recreated at every later collection/reseed.

**Concrete input:** on AMD family 16h with RDRAND absent, provide a moving timer whose every delta is 7. A temporary host adapter replaced only CPU discovery and TSC reads in the reviewed collector, retaining collection, health logic and SHA-256. It returned:

```text
gcd=7 samples=0 stuck=90 rct_max=90 apt_max=89 attempts=3
no credited entropy source: jitter=FAIL rct count=90 rdrand=absent cpu=amd family=0x16
```

It consumed 1,301 timestamp reads: one initial read, 1,024 calibration deltas, then three separate runs of two priming deltas plus 90 stuck samples. The source never reaches the claimed permanent threshold. A second input, nine deltas of 5 followed by one increasing distinct delta, repeatedly produced `apt count=459`, `attempts=3`, never `apt-permanent count=479`.

These inputs still fail closed when jitter is the only credited source; this is not evidence of an uncredited fallback. It is a failure of the specified permanent-health behavior and diagnostics. Preserve escalation state across recovery or finish testing while withholding failed output, and add a collector-level test that uses the actual retry path. The isolated KAT at `tools/rng-logic-tests/src/lib.rs:261` cannot substitute for that test.

The referenced [upstream health implementation](https://raw.githubusercontent.com/smuellerDD/jitterentropy-library/fbbe36ed459a9f4eeb6caecfe66efe581a638fba/src/jitterentropy-health.c) retains/duplicates escalation state rather than unconditionally starting at zero after an intermittent failure. Its RCT/APT constants and derivative checks otherwise agree with the values inspected here. Its APT mask is all ones in the [internal header](https://raw.githubusercontent.com/smuellerDD/jitterentropy-library/fbbe36ed459a9f4eeb6caecfe66efe581a638fba/src/jitterentropy-internal.h), so using the full normalized delta here does not omit a required low-bit mask.

## Entropy accounting and the design-port assessment

The local code documents the assumed H=1/3 and credits 963 accepted samples as 321 input bits before SHA-256 conditioning. A successful first attempt takes at least **3,011 deltas**: 1,024 untested GCD-calibration deltas (`entropy.rs:277`), 1,024 startup deltas (`:293`, of which the first two only prime), then at least 963 collection deltas (`:302`). Only collection deltas enter that attempt's hash; every collection delta is hashed, but only `Sample::Good` increases credit. A collection attempt has a 7,704-delta budget and there are at most three attempts (`seed_logic.rs:60`, `:64`).

The stuck test, zero-based stuck-run RCT and first-symbol APT read as a small independent Rust implementation of the stated algorithms. I found no copied implementation block or distinctive copied prose in the reviewed code. Shared thresholds, derivative arithmetic and standard test names support the stated design/constants reuse; source inspection cannot establish provenance conclusively. The survey's BSD/GPL choice does not itself prove copying or resolve provenance.

The upstream OSR floor is not a measured lower bound for this different memory loop, compiler configuration and target. Health tests use an assessed entropy estimate; they do not establish it. [SP 800-90B §4.4 and §4.5](https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-90B.pdf) distinguish the approved tests from justified developer-defined alternatives. The RCT here is the jitter design's stuck-verdict variant, not a literal implementation of NIST's equal-raw-symbol pseudocode. Its zero-based cutoff convention explains the stated 90/180 values, as described in the [upstream health header](https://raw.githubusercontent.com/smuellerDD/jitterentropy-library/fbbe36ed459a9f4eeb6caecfe66efe581a638fba/src/jitterentropy-health.h).

**Qualification limit:** the same adapter, on family 16h without RDRAND, fed the known alternating delta stream `1,2,1,2,...` throughout calibration, startup and collection. It returned `jitter=ok gcd=1 samples=963 stuck=0 rct_max=0 apt_max=256 attempts=1` and a reproducible synthetic seed. That is an expected limitation of these tests, not a claim that ordinary hardware produces this stream or that the standard requires detecting every deterministic sequence. Passing these KATs/health tests does not qualify the platform's H=1/3 assumption. This RETURN does not certify rung 0a for shipping post-quantum secrets without source-specific entropy evidence and the independent security read.

## F2 — P1: the boot gate can conceal a build failure and test an old image

**Location:** `scripts/ci/rng-seed-boot.sh:35` through `:40`, called at `:47`.

`iso=$(build "$features")` executes `build()` in command substitution. In normal Bash, `errexit` is cleared there unless `inherit_errexit`/POSIX mode is explicitly enabled; this script enables neither. A failing `cargo xtask iso` can therefore be followed by a successful copy of an existing `boot/neoplutarch.iso`, and the final `echo` makes the helper return success. Even `cp` failure is followed by `echo`. Also, an existing feature-named ISO skips the build entirely, with no revision/source identity check. An earlier successful run can thus make a later broken revision appear tested.

**Concrete input and observed result:** extracted the exact `build()` function from this head into an isolated temporary directory, supplied an existing `boot/neoplutarch.iso` containing `STALE ISO FROM EARLIER BUILD`, left the feature cache absent, and made `cargo()` return 17:

```bash
set -euo pipefail
shopt -u inherit_errexit
out=target/rng-seed-boot
mkdir -p "$out"
cargo() { return 17; }
# Define the unchanged build() from scripts/ci/rng-seed-boot.sh:34 here.
iso=$(build kernel-rng,rng-jitter-seed)
echo "build_status=$? iso=$iso"
cat "$iso"
```

```text
build_status=0 iso=target/rng-seed-boot/kernel-rng_rng-jitter-seed.iso
STALE ISO FROM EARLIER BUILD
outer_status=0
```

The final greps at `:59`–`:79` can reject incorrect log contents, but cannot distinguish an old passing kernel of the same feature set. For example, keep valid cached images for the other cases, remove the seed-max cache, leave an older seed-max ISO in `boot/`, and fail the new build: this helper supplies the old passing image. Previously, the top-level `cargo xtask iso` was under the parent shell's `set -e` and stopped the gate on failure.

Require explicit error propagation from both build and copy, and build the current sources or validate cache identity against the complete build inputs. Preserve the five cases and their final nonzero failure verdict.

## The five guard allowances

| Flag | Assessment |
|---|---|
| `scripts/ci/rng-seed-boot.sh:75`, `kill ... || true` | Justified cleanup: QEMU may already have exited; does not set a passing verdict. |
| `scripts/ci/rng-seed-boot.sh:76`, `wait ... || true` | Justified cleanup: deliberately terminated QEMU normally returns nonzero; its exit is not the boot oracle. |
| `scripts/ci/rng-seed-boot.sh:82`, diagnostic `grep ... || true` | Justified output: missing diagnostics must still reach the explicit failing verdict. |
| `scripts/ci/rng-seed-boot.sh:87`, diagnostic `cat ... || true` | Justified failure reporting: an unreadable log must not prevent reporting the already failed case. |
| `tools/rng-logic-tests/src/lib.rs:21`, `#![allow(dead_code)]` | Justified for mounting a kernel module with items unused by the host crate. It does not suppress assertions, panic or errors. It is crate-wide, so its literal scope also includes tests, but only the unused-code lint is suppressed. |

The verdict greps remain active at script `:59`–`:79`; failures accumulate at `:84`; `:98` returns nonzero for a failed aggregate. The allowances themselves do not hide a verdict failure. F2 is a separate new way to bypass testing the current build.

## Validation and limits

- `cargo test -p rng-logic-tests`: **21 passed**, none failed or ignored.
- `cargo clippy -p rng-logic-tests --all-targets -- -D warnings`: **passed**.
- From `kernel/`, `cargo check -Zjson-target-spec --features rng-jitter-seed`, `--features kernel-rng`, and `--features rng-fail-closed-witness`: **all passed**, with existing kernel unused-code warnings.
- From `kernel/`, `cargo check -Zjson-target-spec --features product,rng-fail-closed-witness`: **failed as required**, exit 101, with the witness/product compile error at `rng/mod.rs:21` and no other reported compilation error.
- `bash -n scripts/ci/rng-seed-boot.sh`: **passed**. Exact-helper failure injection reproduced F2. The temporary CPU/TSC adapter reproduced F1 and the predictable-stream qualification limitation; these are host experiments, not bare-metal or QEMU boot claims.
- Fetched the [raw InstLatx64 CPUID dump at `17be9a9`](https://raw.githubusercontent.com/InstLatx64/InstLatx64/17be9a9/AuthenticAMD/AuthenticAMD0730F01_K16_Beema_CPUID.txt) and the referenced upstream health source/headers to check the independent input words, cutoffs and design comparison.
- The five QEMU boots were **not rerun**: this worker has no `qemu-system-x86_64`. The PR's green run `47415735945` is reported evidence, not a substitute for the two reproductions above.

Reseed still holds the existing `KERNEL_RNG` spinlock (`rng/mod.rs:80`) while collecting. Collection is bounded by at most 27,208 noise-loop deltas per call (1,024 calibration plus three times 1,024 startup + 7,704 collection); each noise loop performs 64–191 volatile accesses. No new lock order appears, but the PR body's millisecond estimate and SMP latency acceptability were not measured on this worker. The existing DRBG comment mentions 60 seconds, while implementation triggers remain call/block counters (`drbg.rs:53`); that discrepancy predates this PR.

**Requested disposition:** fix F1 and F2, add integration coverage for recovery escalation and failed ISO builds, then recheck the changed head. Product entropy qualification remains conditional on evidence for the actual source and the separate security review.
