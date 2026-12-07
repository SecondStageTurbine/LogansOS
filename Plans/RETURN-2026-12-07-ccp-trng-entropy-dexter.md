<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 730 — entropy read — OT-123 Phase 2, the AMD CCP v3 TRNG as a credited seed source

**MODEL:** DeepSeek. **This is the entropy read; Jarvis has the code read (relay 729).**

- **Reviewed head:** `92c145631` on `claude/ot123-ccp-trng`, range `e270bd8d9..92c145631` (five commits, 13 files,
  +1259-2), exactly the SHA the relay names. The branch tip at review time is `e4abe6049` (`92c145631..e4abe6049` is
  docs-only: `docs/THINK-2026-12-07-ccp-trng.md` +69-3, no code). All line numbers below are `92c145631`'s; where the
  tip changes a claim I say so.
- **Dispatch:** relay 730's text in `Plans/RELAY-QUEUE.md:568`; the path the relay names,
  `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`, is the EHCI 579-581 dispatch and does not contain
  relay 730. I used the relay-queue line as the task. No PR exists (branch-only under landing mode).
- **RETURN base:** `e9e2d3e9d92f7710f07ca4870f0ef5fa75d8383d` (`origin/main` at push; the review started on
  `aed8bbb219ae05096e2d42386f3b6ab354736102`, and `aed8bbb21..e9e2d3e9d` is docs-only), on
  `deepseek/ccp-trng-entropy-dexter`.
- **Method:** RAG health check failed (`http://127.0.0.1:8404/health` unreachable), so grep/read only. Ran
  `cargo test -p rng-logic-tests`: **42 passed, 0 failed** (16 new CCP KATs), and
  `cargo test -p xtask no_product_root_reaches_a_neo_test_feature`: **1 passed**. No QEMU run: this is a docs-only
  RETURN and I am not claiming any scenario's pass as mine.
- **Overall: FAIL (entropy).** The implementation matches the THINK and the KATs are good, but the THINK's
  "mixed with jitter and never used alone" premise is false in the code: when the base sources fail and the CCP draw
  is `Ok`, the CCP alone seeds the DRBG (`entropy.rs:152-157`, `ccp_logic.rs:310-312`). The load-bearing assumption
  is `H = 8 bits / 32-bit word` (`ccp_logic.rs:75-79`), which is explicitly a design parameter, not a measurement.
  A deterministic counter or any pseudorandom pattern passes RCT and APT, is credited, and gives the seed no
  entropy; if the true `H` is below 8, the CCP-alone seed is below 256 bits. The same `H` is also the basis of the
  health-test cutoffs, so a lower true `H` makes both the credit and the tests wrong in the same direction.
  Separately, the probe's `joined the seed` line is printed after the forced reseed without checking that the
  forced reseed actually credited the CCP (`ccp.rs:73-79`). Items 1, 5, 6 and 7 pass with notes.

| # | Check | Verdict |
|---|---|---|
| 1 | RCT 5/9, APT 16/25, window 512 follow SP 800-90B §4.4 at H=8 and the stated false-positive rates | **PASS** — recomputed; the KATs restate the formulas. Note 1a: the exact test distribution (base + 511) would give 17/26; 16/25 is one step *more* sensitive, not weaker |
| 2 | 41 words for 256+65 bits at 8 bits/word; is 8 defensible; what if the true figure is far lower | **FAIL as a trust claim** — 41×8 = 328 is arithmetic-correct, but 8 is a policy assumption, and the CCP can be the only credited source. If `H_true = 1`, the seed has 41 bits, not 256 |
| 3 | A failing/stuck/all-zero/all-ones/adversarial source cannot reduce the other sources' entropy and cannot make a reseed proceed with too little | **FAIL on the second half** — hash mixing does protect the other sources (PASS), but `seed_with_ccp_ok(false, Ok)` is true: a counter that passes RCT/APT makes a reseed proceed with no real entropy. Exact condition stated below |
| 4 | Retirement is permanent for the boot and reported; an intermittent failure withholds only that draw | **FAIL (reporting)** — the state machine is correct (`ccp_logic.rs:127-130`, `ccp.rs:118-120`), but the probe can print `joined the seed` after a forced reseed that failed/retired the source. No scenario covers that path |
| 5 | The simulated source cannot be built into a product image | **PASS today, guard hole** — no product root reaches it; but `test-rng-ccp-sim` is not a `neo-test*` name, the product test only scans `neo-test*`, and the `compile_error!` only fires with the `product` feature, which image A does not set |
| 6 | Prior-art licence and date claims; nothing copied from the GPL Linux ccp driver | **PASS** — Linux v6.12 `adc218676eef`, 2024-11-17 is correct and GPL-2.0-only; FreeBSD snapshot `ba5f4f4a9ee3`, 2026-12-06 and BSD-2-Clause are correct; no GPL code copied. Note 6a: FreeBSD binds 5a/5b, not "5a only" |
| 7 | What QEMU cannot show (no CCP) and what the 80E3 boot must show | **PASS with limits** — absent/sim prove the policy, not the register or the entropy; the 80E3 must show the `rng: ccp startup ... -> ok` / `ccp=ok` / `joined ... 1` lines, and still cannot prove H=8. Note 7a: the QEMU sim does not enable `lapic-timer`, so it exercises the spin backstop, not the 100 µs TSC wait |

## 1. PASS — the cutoffs are the §4.4 formulas, and 16/25 is conservative for the test as implemented

**RCT.** `C = 1 + ceil(-log2 α / H)` gives `1 + ceil(30/8) = 5` and `1 + ceil(60/8) = 9`
(`ccp_logic.rs:81-85`). The actual probability of a run of 5 identical 8-bit-min-entropy words is at most
`2^(-8·4) = 2^-32 ≤ 2^-30`; the permanent run is `2^-64 ≤ 2^-60`. The code fails at `run >= C`
(`ccp_logic.rs:215-231`), which is the standard's "count >= C" test.

**APT.** `C = 1 + CRITBINOM(512, 2^-8, 1-α)` gives 16 and 25 (`ccp_logic.rs:87-92`).
I recomputed the binomial tails: `P(Bin(512, 1/256) >= 16) = 2^-31.218 <= 2^-30`, and
`P(... >= 25) = 2^-62.181 <= 2^-60`; the previous integer (15 / 24) is above α in each case. The window is 512 and
the code counts the base word once plus the next 511 words (`ccp_logic.rs:234-265`), which is §4.4.2's non-binary
window. The KATs recompute both formulas rather than restating the constants (`tools/rng-logic-tests/src/lib.rs:575`
`rct_cutoffs_follow_the_formula`, `:598` `apt_cutoffs_follow_the_formula`); changing a constant or `H` makes them
fail.

**Note 1a (not a fail).** §4.4.2's actual count is `B = 1 + Binom(511, 2^-H)`, while NIST's Excel formula (and the
code's KAT) uses `Binom(512, ...)`. With the base counted, the exact α cutoffs are 17 and 26; the code's 16/25
trip one sample earlier. Their actual false-positive rates are `2^-28.207` and `2^-58.532`, still negligible, and
the direction is conservative (more failures, never fewer). If "the stated α" is read exactly, use 17/26; if the
NIST formula is the authority, 16/25 is right. I would not bounce the branch on this.

## 2. FAIL as a trust claim — 8 bits/word is an assumption, and the CCP can be the only credited source

The arithmetic is right: `WORDS_PER_SEED = ceil((256 + 65)/8) = 41` (`ccp_logic.rs:97-99`), and 41×8 = 328 ≥ 321.
The KAT checks both the 41 and the boundary (`tools/rng-logic-tests/src/lib.rs:618`).

What is not established is `H = 8`. The comment says it plainly: AMD publishes no figure, Linux credits it fully,
and it is "a design parameter, not a measurement" (`ccp_logic.rs:75-79`; THINK §8, `docs/THINK-2026-12-07-ccp-trng.md:121-122`).
Linux's `default_quality = 1024` is not evidence about this part either; it is the hwrng core's default when a
driver sets no quality (`drivers/char/hw_random/core.c:46`, verified at v6.12). The survey's own line "Linux
credits it fully" is a description of Linux, not a measurement.

**This matters because the CCP can be alone.** `entropy.rs:148-158` draws 41 words and calls
`seed_with_ccp_ok(base.is_ok(), ccp)`; `ccp_logic.rs:310-312` returns `base_ok || ccp == Ok`. If jitter fails and
RDRAND is not credited, `base_ok` is false, and a successful 41-word draw is the seed. On the 80E3 (AMD family
16h), `RDRAND_CREDIT_PRE_ZEN_AMD = false` (`seed_logic.rs:28`) and `rdrand_credited` returns false below family
17h (`seed_logic.rs:146-153`), so the 80E3 is exactly the machine where a jitter failure leaves the CCP alone.

At `H = 8` the seed has 328 bits and this is fine on paper. If the true figure is far lower, the seed has `41·H_true`
bits: 164 bits at H=4, 82 at H=2, 41 at H=1. The 65-bit margin only protects the 8-bit assumption; it is not a
measurement margin. The health tests do not rescue this: a deterministic counter that increments every read has no
RCT repeat, no APT bias, no zero and no all-ones, passes the 1024-word start-up test, and is credited as 328 bits.
That is not a hypothetical adversarial pattern; it is the simplest "source that produces values but no entropy"
failure, and the tests are designed for stuck/biased gross failures, not for it.

**What is defensible.** 8 bits/word is a defensible *policy parameter* only if the PL explicitly accepts it as a
lower-bound assumption for this part, and if the "CCP alone" path is understood as a security/availability trade.
It is not a defensible *claim* that the seed always has 256 bits. The THINK's "mixed with jitter and never used
alone" is the claim to correct: on the 80E3, a jitter failure makes it used alone.

## 3. FAIL on "cannot make a reseed proceed with too little" — the exact condition, and why hash mixing does not save it

**The mixing half passes.** The seed is `SHA-256("LogansOS rng seed v1" || jitter_digest || rd_words ||
"ccp v3 trng" || ccp_words)` (`entropy.rs:161-173`). It is a hash with a distinct domain tag, not XOR and not a
replacement. A failing, zero, all-ones or stuck CCP contributes nothing because `ccp_words` is `None` unless the
draw is `Ok` (`entropy.rs:157`; `draw` returns before `keep` on any failure, `ccp_logic.rs:284-304`). In a
random-oracle model an adversarially chosen suffix cannot reduce the entropy of the jitter/rdrand prefix. This
part is sound.

**The reseed half fails.** `seed_with_ccp_ok(false, Ok)` is `true` (`ccp_logic.rs:310-312`), and
`entropy.rs:153-157` proceeds when that is true. The exact condition is:

> `base_ok == false` (jitter not `Ok`, and RDRAND not present/credited/self-tested) **and** the CCP draw returns
> `CcpStatus::Ok` after 41 health-passing words.

Then the 41 words are hashed with zeroed jitter/RDRAND material and the reseed proceeds. On the 80E3 that is a
jitter failure plus a healthy-looking CCP. At H=8 it is 328 bits, acceptable. At any lower true H it is not, and
the counter example in §2 shows the health tests cannot tell the difference between 328 bits and 0 bits. So the
answer to "can it make a reseed proceed that would otherwise have failed closed with too little?" is **yes**; the
design intends it (THINK §3, lines 59-62), and it is acceptable only under a trusted-hardware model with a proven
`H ≥ 8` for this part. Nothing in the code or survey proves that.

**Suggested resolution (one of):**
- require `base_ok` for a reseed and keep the CCP as an additional mixed source (loses the availability benefit,
  but the seed never depends on the unmeasured source alone); or
- replace the constant with a measured/lower-bound `H` and set `WORDS_PER_SEED = ceil(321/H)` and the cutoffs from
  the same `H` (then the "CCP alone" path can stand on evidence); or
- keep the policy but record it as an explicit PL-accepted risk with a much more conservative `H`, and add a
  test that `seed_with_ccp_ok(false, Ok)` is the intended behavior (currently the KAT only asserts it,
  `tools/rng-logic-tests/src/lib.rs:863`, without saying what it means).

## 4. FAIL (reporting) — retirement is correct; the `joined the seed` line is not

The state machine is right. `CcpStatus::retired` retires everything except `Ok` and an intermittent `Failed`
(`ccp_logic.rs:127-130`); `draw_for_seed` returns early once retired (`ccp.rs:118-120`); an intermittent failure
stores the status, withholds that draw's words (`entropy.rs:157`), and leaves the source for the next reseed; a
permanent failure, `NotReady` or `AllOnes` is stored and permanent for the boot. The KAT covers the status table
(`tools/rng-logic-tests/src/lib.rs:837`) and the draw's zero/all-ones behavior (`:766`).

The report is wrong. `probe()` first checks the *start-up* status, then calls `reseed_now()`, then prints
`joined the seed` with the credited-reseed counter (`ccp.rs:73-79`). If the forced 41-word draw fails (intermittent
RCT/APT, 12 zeros, all-ones), `draw_for_seed` logs `rng: ccp=<verdict> (at reseed)` (`ccp.rs:133-139`), sets the
source to `Failed`/`NotReady`/`AllOnes`, and may retire it; `probe` still prints

`rng: ccp joined the seed (reseeds crediting it: 0)`.

**Concrete input:** a test build whose simulated `TRNG_OUT` returns good words for the 1024-word start-up test and
then returns 0 for the next 12 reads (or one constant word for the next 5). Startup publishes `Ok`, the forced
reseed returns `NotReady`/`Failed`, and the probe prints `joined ... 0` even though the source never joined the
seed and is now retired. The current scenarios do not cover this: `rng_ccp_sim` always succeeds at the forced draw
(`test_harness.rs:51511-51515`) and `rng_ccp_sim_stuck` fails before publication (`:51500-51506`). The 80E3
runbook's expected line `joined ... 1` (`docs/runbook-baremetal-lenovo-80e3.md:122-124, 144`) would be a false
discriminator on exactly the failure it is there to name.

**Fix:** compare `CREDITED_RESEEDS` before/after the forced reseed, or make `reseed_now` return the post-draw
status; print `joined` only if the counter advanced and the live status is `Ok`, otherwise print the failure/retired
line. Add the start-up-passes-then-fails simulation above to the scenario list.

## 5. PASS today — no product root reaches the simulator; the guard has a hole for a future edit

The `compile_error!` refuses `test-rng-ccp-sim` beside `product` (`kernel/src/rng/mod.rs:30-33`), and the three
scenario features are `neo-test-rng-ccp-*` (`kernel/Cargo.toml:818-820`); no product root enables them today. The
product-feature walk checks the `product` root, `default`, and image A's root (default + `PRODUCT_IMAGE_KERNEL_FEATURES`
+ `boot-time`) and finds no `neo-test*` feature (`tools/xtask/src/product_features_tests.rs:104-135`), and the
`rng-ccp-trng` entry added to the image list is a real feature (`tools/xtask/src/main.rs:9547-9550`).

**The hole:** `test-rng-ccp-sim` starts with `test-`, not `neo-test-`, so the walk's filter
(`product_features_tests.rs:99-101`) does not see it; and the `compile_error!` keys on the `product` feature, but
image A's kernel is `default` + the image list, not `product` (`tools/xtask/src/main.rs:9629-9650`). Concrete input:
add `"test-rng-ccp-sim"` to `PRODUCT_IMAGE_KERNEL_FEATURES` (`tools/xtask/src/main.rs:9547-9550`); `cargo xtask
image-kernel-build` would compile the simulator into the image, the `product` compile_error would not fire, and
`no_product_root_reaches_a_neo_test_feature` would still pass. The change does not do that, so the item passes as
written, but the guard is weaker than the claim. Fix by extending `test_features` to `test-`/`neo-test-` or by
renaming the simulator features to `neo-test-*`.

## 6. PASS — prior art: licences and dates verified; no GPL code copied

Verified against the sources, not the THINK:

- **Linux:** `v6.12` peels to `adc218676eef25575469234709c2d87185ca223a`, author date 2024-11-17; all five cited
  files are `SPDX-License-Identifier: GPL-2.0-only`. The offsets are real: `ccp-dev.h:35` (`TRNG_RETRIES 10`),
  `:41` (`Q_MASK_REG 0x000`), `:42` (`TRNG_OUT_REG 0x00c`); `ccp-dev.c:506-531` (the zero retry); `sp-pci.c:460`
  (`bar = 2`), `:524` (`1022:1537`); `ccp-dev-v3.c:380` (Q_MASK read), `:434` (no queues → `-EIO`), `:489`
  (`ccp_register_rng`); `hw_random/core.c:46` (`default_quality = 1024`). The THINK's "read for principle and
  offsets only; no code copied" (`docs/THINK-2026-12-07-ccp-trng.md:14-24`) matches the Rust: the register
  constants and the retry policy are facts, and the implementation is original host-tested logic, not the GPL C.
- **FreeBSD:** `main` `ba5f4f4a9ee3628812e7f6b673dd2c4c99a7140c`, 2026-12-06; `sys/crypto/ccp/ccp.c` is
  `BSD-2-Clause` and has the `random_source` `"AMD CCP TRNG"` (`:82-86`) registered on `VERSION_CAP_TRNG`
  (`:197-200`). It does not bind `1537`; its ID table is `1456`, `1468`, `15df` (`:77-79`).
- **Note 6a:** the THINK's "Binds CCP-5a (`0x1456`) only" (`docs/THINK-2026-12-07-ccp-trng.md:31`) is inaccurate:
  it also binds `1468` (CCP-5b) and `15df` (CCP-5a). The conclusion ("not our v3 part") is unaffected.

No GPL text or code appears in the added files; the only shared text is the offset/retry description and the
standard's formulas, which are facts/ideas.

## 7. PASS with limits — QEMU proves the policy, not the CCP; the 80E3 proves behavior, not H

QEMU has no `1022:1537`, so `rng_ccp_absent` can only prove the absent path. The simulated scenarios prove the
policy after the register read: startup, the 12-zero/all-ones policy, health failures, publication, the forced
reseed, credit, and the second reseed (`kernel/src/test_harness.rs:51450-51458`). They cannot prove the BAR/offset
layout, the Q_MASK semantics, the TRNG's real ready timing, or the 8-bit assumption.

**What the 80E3 must show** (`docs/runbook-baremetal-lenovo-80e3.md:122-124, 144`):
`rng: ccp startup qmr=0x… words=1024 rct_max=… apt_max=… -> ok`, `rng: ccp=ok`, and
`rng: ccp joined the seed (reseeds crediting it: 1)`; a later failure must show `rng: ccp=<verdict> (at reseed)`.
The photo is evidence of behavior. It is **not** evidence of 256 bits: a counter or a low-entropy source produces
the same `ok` line. If the CCP is to be trusted alone, the 80E3 run needs a raw-word capture and an SP 800-90B
entropy assessment (or an explicit, conservative lower bound), not just the health-test pass.

**Note 7a (test-coverage):** the QEMU scenarios are built with `neo-test` + the scenario feature
(`tools/xtask/src/main.rs:10076-10089`); they do not enable `lapic-timer`, so `retry_wait` takes the
`hz = 0` backstop branch (`ccp.rs:157-177`). The `rng_ccp_sim` test's comment "the timed retry wait ran"
(`test_harness.rs:51517-51518`) and THINK §5's QEMU claim are therefore not true of the QEMU build; the 100 µs TSC
wait is exercised only on the 80E3 (product image has `lapic-timer`, `tools/xtask/src/main.rs:9491`) or if the
scenario enables `lapic-timer`. The zero-retry policy is still covered; the *timed* path is not.

## Findings in one line each

1. **F1 (blocking, entropy):** the CCP-alone reseed path is real (`entropy.rs:152-157`, `ccp_logic.rs:310-312`);
   `H=8` is unmeasured (`ccp_logic.rs:75-79`), and a counter passes RCT/APT. Fix: require base, measure H, or
   accept as an explicit risk with a conservative H.
2. **F2 (blocking, reporting):** `probe` prints `joined the seed` after a failed/retiring forced reseed
   (`ccp.rs:73-79`); no scenario covers it. Fix: check the counter/live status, add the failing-after-startup sim.
3. **F3 (note):** the APT cutoffs 16/25 follow NIST's formula but the exact base-inclusive test would use 17/26;
   current is conservative.
4. **F4 (note):** `test-rng-ccp-sim` is outside the `neo-test*` product-feature walk and the `product` compile_error;
   no current image enables it, but an image-list edit would slip through.
5. **F5 (note):** the THINK says FreeBSD binds "CCP-5a only"; it binds 5a/5b.
6. **F6 (note):** QEMU does not exercise the timed retry wait (no `lapic-timer` in the scenario build); the 80E3
   does. Correct the THINK/test comment or enable the feature.

## Pass/fail summary

**FAIL** overall, on F1 (entropy trust) and F2 (false `joined` report); **PASS** on the cutoffs (with the 1a
nuance), the hash-mixing property, the retirement state machine, the current simulator guard, the prior-art
licence/date/no-copy read, and the stated QEMU/80E3 limits. The code is a clean implementation of the THINK; the
THINK's trust claim is the part that does not survive an entropy read.
