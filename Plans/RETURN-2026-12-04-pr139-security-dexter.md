<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — security read — PR #139 (the non-RDRAND seed path and the OT-122 fixes)

**This is the security read for PR #139, standing in for Muse (DeepSeek, Dexter).**

- **PR / branch / reviewed head:** #139, `claude/ot122-rng-seed-path` @
  `3e5c599f72ce065ed750bfdbf6818ec45567c6ab`. The head matches the dispatch; the dispatch names run
  `47415735945` (all green).
- **Checklist:** `Plans/DISPATCH-2026-12-04-relays-486-489-pr139-pr171.md`, Section 487.
- **Read at the head, from the repo, not from a summary:** `kernel/src/rng/entropy.rs`,
  `kernel/src/rng/seed_logic.rs`, `kernel/src/rng/drbg.rs`, `kernel/src/rng/mod.rs`,
  `kernel/src/rng/kat.rs`, `kernel/src/main.rs` (the init site), `kernel/src/arch/x86_64/syscall.rs`
  (SYS_GETRANDOM), `kernel/Cargo.toml` (features), `tools/xtask/src/main.rs` (the product-image feature
  list), `tools/rng-logic-tests/src/lib.rs`, `scripts/ci/rng-seed-boot.sh`, and the design in
  `docs/THINK-2026-12-04-lenovo-80e3-bringup.md` §4.1 and §6. The line numbers below are at that head.
- **Method:** traced every boot/reseed path to the seed and to the first `SYS_GETRANDOM` consumer, then
  exercised the pure health-test logic with a scratch host test (not committed to the PR) to confirm the
  item-2 input.
- **Overall: FAIL — one seed-predictability finding in item 2.** Item 3 passes on the shipping
  `rng-jitter-seed` path but has a kill-switch exception that fails the item as an absolute statement.
  Items 1, 4 and 5 pass on the shipping path.

| Item | Verdict |
|---|---|
| 1. Can the kernel believe it is seeded when it is not? (every path requires a credited source) | **PASS** (mechanically; the credit judgment is only as strong as item 2) |
| 2. Can an attacker who controls timing make jitter look healthy while predictable? | **FAIL** |
| 3. RDRAND on pre-Zen AMD is mixed, never credited, including resume/reseed | **PASS** on the shipping `rng-jitter-seed` path; **FAIL** as an absolute statement because of the kill-switch build |
| 4. The fail-closed message names the reason without printing secret/seed material | **PASS** |
| 5. Nothing a user process can do influences the seed or the health-test state | **PASS** for direct influence; a user can force reseed timing and add timing noise (same limitation as item 2) |

## Item 1 — every production path to a seed requires a credited source — PASS

**Boot to the first secret.** There is one init site and it runs before any user process:

1. `kernel/src/main.rs:749-752` calls `rng::init()` only under `kernel-rng`, after `mm::init` and after the
   fb progress console starts, and before the userland/proc work. There is no earlier `fill_random` or
   `SYS_GETRANDOM` consumer in the built kernel: the only `fill_random` call sites are the syscall path and
   the WiFi SNP nonce, both reachable only after boot.
2. In production (`not(neo-test)`), `rng::init()` constructs `Csprng::init()`
   (`kernel/src/rng/mod.rs:51-55`). The `neo-test` arm is the fixed `[0x42u8; 32]` seed
   (`kernel/src/rng/mod.rs:45-49`); it is a scenario feature, not in
   `PRODUCT_IMAGE_KERNEL_FEATURES` (`tools/xtask/src/main.rs:8459`, `8524-8527`), and `neo-test` requires
   exactly one scenario feature (`kernel/src/test_harness.rs:1885`). It is not a product path.
3. `Csprng::init()` calls `entropy::collect_entropy_32()`; any `Err` is handed to `fail_closed("init", f)`,
   which prints the named line and panics. There is no fallback to a constant or to an uncredited source:
   the `unwrap_or_else` arm is `fail_closed`, which panics (`kernel/src/rng/drbg.rs:32-37`, `99-106`).
4. On the product feature, `collect_entropy_32()` calls `seeded()` (`kernel/src/rng/entropy.rs:40-50`).
   `seeded()` ends with `seed_logic::seed_decision(inputs)?` (`kernel/src/rng/entropy.rs:142`). That
   function returns `Ok` only when `rdrand` is `RdrandStatus::Ok` **and** `rdrand_credited(&cpu)`, or when
   `jitter == JitterStatus::Ok` (`kernel/src/rng/seed_logic.rs:455-462`). RDRAND credit is the one policy
   function (`kernel/src/rng/seed_logic.rs:146-154`); jitter `Ok` is only returned after 963 good samples
   (`kernel/src/rng/entropy.rs:302-332`, `kernel/src/rng/seed_logic.rs:37-43`). There is no other credit
   path.
5. Only after that check does `seeded()` hash the domain tag, the jitter digest and the four RDRAND words
   (`kernel/src/rng/entropy.rs:145-151`), and `Csprng::init()` mixes and installs the DRBG
   (`kernel/src/rng/drbg.rs:35-36`).

**First secret.** The first consumer is `SYS_GETRANDOM` through `sys_getrandom_impl`
(`kernel/src/arch/x86_64/syscall.rs:6283-6310`), which calls `fill_random`. If `KERNEL_RNG` is still
`None`, `fill_random` returns `ENOMEM` and the syscall returns the error before copying anything
(`kernel/src/rng/mod.rs:80-85`; `kernel/src/arch/x86_64/syscall.rs:6307-6309`). The userland wrapper does
not turn that into weaker bytes: it falls back to direct RDRAND only on `ENOSYS`, not on `ENOMEM`
(`userland/libneo/src/lib.rs:106-112`).

**Every reseed.** `fill_bytes` checks the call/block thresholds before each fill, and `reseed()` calls the
same `collect_entropy_32()`; any `Err` is `fail_closed("reseed", f)` — a named panic, not a fallback
(`kernel/src/rng/drbg.rs:51-55`, `80-94`). The DRBG never silently reuses the old state after a failed
reseed.

**Conclusion.** Mechanically, every production path to a seed passes through `seed_decision`, and no path
falls back to an uncredited source. PASS on the code-path question. The open question is whether what the
code *calls* credited is actually unpredictable; that is item 2, and it fails there.

## Item 2 — a controlled timing environment can make the jitter source healthy but predictable — FAIL

**What the code assumes.** The jitter source uses `OSR = 3`, i.e. an assumed **1/3 bit of entropy per
sample**, taken from jitterentropy's minimum oversampling rate; it collects `(256 + 65) * 3 = 963` good
samples (a 65-bit safety factor over the 256-bit target) after 1,024 discarded start-up samples
(`kernel/src/rng/seed_logic.rs:33-43`; the host KAT restates the constants at
`tools/rng-logic-tests/src/lib.rs:15-19`). The 1/3 figure is an assumption, not a measurement: the code has
no entropy estimator and no independent source of randomness in this path.

**What the health tests do.** `Health::insert` (`kernel/src/rng/seed_logic.rs:311-382`) runs:

- a **stuck test** on the delta and its second and third derivatives: any zero derivative is
  `Sample::Stuck` (`:312-324`);
- the **RCT** on those stuck samples: intermittent at 90, permanent at 180 (`:329-348`;
  constants `:45-48`);
- the **APT** over a 512-sample window: a value reaching 459 (intermittent) or 479 (permanent) trips it
  (`:350-380`; constants `:50-56`).

The collection loop also computes a start-up GCD; a timer that never moves is `NoTimer`, and a fixed-step
timer normalizes to a constant stream, which the stuck test/RCT then rejects
(`kernel/src/rng/entropy.rs:274-283`, `294-315`).

**What they catch.** A frozen timer, a constant delta, an arithmetic progression, long runs of stuck
samples, and a single value that dominates about 90% or more of an APT window. Those are exactly the
gross-failure modes a health test is for.

**What they do not catch.** They are fault detectors, not an entropy source. In particular they do not
catch:

- a **balanced periodic sequence**. A two-value cycle has no zero derivative, no RCT run, and only 50% of
  every APT window. A three-value cycle is the same at ~33%. The tests are silent.
- any **deterministic but varying** sequence: if the attacker knows the next delta, the sequence can be
  crafted to look statistically healthy while carrying no min-entropy.
- a **biased but sub-APT** distribution: the APT trips at about 89.6% dominance in a 512 window; a source
  with, say, 80% one value and 20% spread passes the APT and the RCT.
- an **adversarial RDTSC**: a VM host can trap and emulate `rdtsc`, so it can hand the kernel any delta
  stream it wants. A CPU frequency lock or a noisy neighbour can reduce the real variability without
  producing the specific stuck/dominance signatures the tests look for.

**Concrete input (the fail).** Feed `Health::insert` the normalized delta stream

```text
1000, 1001, 1000, 1001, 1000, 1001, ...
```

for a full 1,024-sample start-up and then the 963 collection samples. After the two priming samples,
every sample is `Sample::Good`: `rct_max = 0` (nothing is stuck) and `apt_max = 256` (each value is
half the 512 window), both far below their cutoffs. I exercised exactly that stream through this head's
`Health` in a scratch host test (not committed to the PR); it printed
`good=963 rct_max=0 apt_max=256 stuck=0` and passed. `jitter::collect` would therefore return
`JitterStatus::Ok` and hash 963 values the attacker chose (`kernel/src/rng/entropy.rs:302-332`).

On the target A8-6410 (AMD family 16h), `rdrand_credited()` is false
(`kernel/src/rng/seed_logic.rs:28`, `146-154`), so the RDRAND words are mixed but **not counted**
(`kernel/src/rng/entropy.rs:142-151`; `kernel/src/rng/seed_logic.rs:455-462`). The seed is then
`SHA-256("LogansOS rng seed v1" || SHA-256("LogansOS jitter v1" || the 963 chosen deltas) || rd_words)`.
An attacker who controls the clock knows every input and can compute the seed; the uncredited RDRAND words
do not rescue the security argument, because the policy itself says pre-Zen RDRAND is not trusted (and a
VM host can emulate that too). This is the **first boot seed on the A8**, not only a reseed: the AMD CCP
TRNG is explicitly a follow-up that joins at reseed (`docs/THINK-2026-12-04-lenovo-80e3-bringup.md:435-436`),
so the first secret rests on jitter alone.

**Verdict: FAIL** as the dispatch asks the question. If the project's threat model deliberately excludes a
hostile timing environment (a malicious VM host, an adversarial noisy neighbour, a frequency-lock
attacker), then this is a documented residual risk rather than a defect; but the dispatch names that
threat, and the code cannot meet it. The health tests do not and cannot prove unpredictability. The
remedy is not a stronger statistical test alone (no test proves entropy); it is to require an independent
credited source before crediting jitter alone on these CPUs, or to record the threat-model exclusion
explicitly.

## Item 3 — RDRAND on pre-Zen AMD is mixed and never credited — PASS on the shipping path; FAIL as an absolute claim

**Shipping `rng-jitter-seed` path (the product image): PASS.**

- The policy is one constant and one function: `RDRAND_CREDIT_PRE_ZEN_AMD = false`
  (`kernel/src/rng/seed_logic.rs:28`) and `rdrand_credited()` returns it for AMD families below 17h
  (`kernel/src/rng/seed_logic.rs:146-154`). No other code decides credit.
- `seeded()` still hashes the four RDRAND words (`kernel/src/rng/entropy.rs:145-151`), so pre-Zen RDRAND
  is genuinely **mixed in**, but `seed_decision()` counts it only when `rdrand_credited()` says so
  (`kernel/src/rng/seed_logic.rs:455-462`). If jitter fails on an A8, `seed_decision` returns `Err` even
  with `rdrand=ok`; the fail-closed string says `not-credited` (`kernel/src/rng/seed_logic.rs:447-449`),
  and the host KAT pins that exact case (`tools/rng-logic-tests/src/lib.rs:356-371`).
- **After a resume / on a reseed:** `collect_entropy_32()` calls `cpu_info()` fresh every time
  (`kernel/src/rng/entropy.rs:28-41`), so a reseed cannot reuse a stale credit. `rdrand_word_ok` rejects
  `CF=0` and all-ones on every draw (`kernel/src/rng/seed_logic.rs:159-161`), and the retry loop is
  `kernel/src/rng/entropy.rs:162-181`. A resume without a reseed keeps the already-credited DRBG state;
  a resume followed by a reseed re-reads the CPUID and re-applies the policy. PASS.

**Kill-switch build (`rng-jitter-seed` off): the absolute claim is false.** `legacy()` draws four RDRAND
words, XORs four timer samples, and returns `Ok` without any `seed_decision` or credit check
(`kernel/src/rng/entropy.rs:53-80`). On a pre-Zen AMD with RDRAND present and not all-ones, that build
seeds from RDRAND and credits it. The PR body says this deliberately: the kill-switch is the previous
construction, with RDRAND credited everywhere. The product image turns `rng-jitter-seed` on
(`tools/xtask/src/main.rs:8524-8527`), so the shipping path passes; but if item 3 is meant to hold for
every build, the kill-switch build is a **FAIL** and should be either documented as an explicit exception
or gated off on pre-Zen AMD. Do not let the product-path pass hide the exception.

**Adjacent observation (not this PR's kernel path, but the same policy is not universal).**
`userland/libneo/src/lib.rs:100-130` falls back to direct RDRAND when `SYS_GETRANDOM` returns `ENOSYS`
(i.e. a build without `kernel-rng`). That fallback has no CPUID check and no all-ones rejection, and it
credits RDRAND on pre-Zen AMD. It does not influence the kernel seed and the product image has
`kernel-rng`, but it is a second path where the policy is not enforced; worth a follow-up if any shipped
image can omit `kernel-rng`.

## Item 4 — the fail-closed message names the reason without printing secret or seed material — PASS

`fail_closed()` prints `f.reason()` to the serial/progress console and then panics with the same reason
(`kernel/src/rng/drbg.rs:99-106`). `FailReason` formats only: the jitter status (`disabled`, `no-timer`,
`FAIL <test> count=<n>`, `FAIL starved good=<n> of <n>`, `ok`), the RDRAND status (`absent`,
`draw-failed`, `repeats(changes=<n>)`, `ok`, plus `not-credited`), and the CPU vendor/family
(`kernel/src/rng/seed_logic.rs:430-452`). It prints no raw delta, no RDRAND word, no jitter digest and no
seed byte. The diagnostic line before the decision prints `gcd`, sample counts, `stuck`, `rct_max`,
`apt_max` and `attempts` (`kernel/src/rng/entropy.rs:123-141`); those are health/timing metadata, and the
`gcd` is computed from the discarded start-up samples, not from the hashed seed inputs. No secret or seed
material is in the fail-closed line. PASS.

## Item 5 — nothing a user process can do influences the seed or the health-test state — PASS for direct influence

- The RNG is a kernel-private static: `KERNEL_RNG` is written only by `rng::init()` and read by
  `fill_random()` (`kernel/src/rng/mod.rs:38`, `45-55`, `67-86`). There is no userland handle, no
  user-controlled seed parameter and no path from a syscall argument to `collect_entropy_32()`.
- `SYS_GETRANDOM` passes only the user buffer and length to `fill_random` (`kernel/src/arch/x86_64/syscall.rs:6283-6310`);
  `fill_random` reads the DRBG and never mutates the entropy inputs.
- The health state is a local `Health` inside `jitter::collect()` (`kernel/src/rng/entropy.rs:288`); it is
  not global, not shared, and not reachable from a syscall. A user cannot read it or reset it.
- A user **can** force a reseed by making enough `getrandom` calls (10,000 generate calls or 2^20 blocks;
  `kernel/src/rng/drbg.rs:15-20`, `51-55`), so it can choose **when** the kernel collects fresh entropy.
  It cannot choose the inputs. A user can also add timing noise (cache pressure, interrupts) on the CPU
  running the collection; that is the same hostile-timing limitation as item 2, not a separate seed
  control. PASS on the item as written (no direct influence), with that timing caveat.

## Limitations

- Read at `3e5c599f`; I did not re-run the four-shard QEMU gate or the full CI. The dispatch names run
  `47415735945` as green; this read is the code at the head plus the host health-test logic.
- The item-2 scratch test exercises `seed_logic::Health` at the head, not `jitter::collect` end-to-end. The
  attack's premise is that the timing source can deliver the sequence; a VM host that traps/emulates
  `rdtsc` can, and the frequency-lock/noisy-neighbour variants reduce the real variability without
  producing the stuck/dominance signatures. The end-to-end QEMU cases do not cover that adversarial input.

## Findings and recommendation

**F1 (high, blocks a security PASS): the jitter source can be healthy and predictable under a controlled
clock.** Item 2's two-value-cycle input passes every health test and is fully known to the attacker; on
AMD family 16h RDRAND is not credited, so jitter is the only credited source at the first boot seed and at
every reseed until the CCP TRNG is wired. **Recommendation:** either (a) record an explicit threat-model exclusion for a
hostile VM host / adversarial noisy neighbour / CPU-frequency-lock attacker and bank this as a residual
risk, or (b) require an independent credited source before crediting jitter alone on these CPUs (wire the
CCP TRNG into the first-boot path, not only reseed, or add another credited hardware source), and only
then call the seed path security-complete. A statistical add-on can raise the cost of a crafted sequence
but cannot turn a fault detector into an entropy proof.

**F2 (configuration, document or gate): the kill-switch build credits pre-Zen RDRAND.** `legacy()` is the
previous construction by design (`kernel/src/rng/entropy.rs:53-80`), but the PR's absolute sentence "never
credited" is not true for `rng-jitter-seed` off. The product image is on the passing side; record the
exception on the PR/decision, or gate `legacy()` off on pre-Zen AMD if the kill-switch must also obey the
policy.

**F3 (adjacent, follow-up): the userland `ENOSYS` fallback bypasses the policy.** `userland/libneo/src/lib.rs:100-130`
uses direct RDRAND without the CPUID check or the all-ones rejection. Not a kernel-seed path and not in the
product feature set, but it is the same class of pre-Zen RDRAND trust and should be either routed through
the kernel or brought under the same policy.

**Security sign-off: not given while F1 is open.** If the PM/PL records the threat-model exclusion, F1
becomes a documented residual risk; F2 and F3 should still be recorded as follow-ups. The code is
otherwise careful about fail-closed behavior: the named panic, the single credit function, and the
boot/reseed re-read of CPUID are all in the right shape — the problem is what the credit function is
willing to trust, not a missing branch.
