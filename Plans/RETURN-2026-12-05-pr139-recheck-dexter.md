<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 499, #139 seed-path security re-check (Dexter)

**This is the security read for #139.**

- **Reviewed head:** `claude/ot122-rng-seed-path` @
  `7a967c845996a243f484d388cf3181b3dc95e6d0` (`7a967c84`).
- **Fix range:** `24d98b20..7a967c84` (one commit, 7 files, +391/−86).
- **Dispatch:** `Plans/DISPATCH-2026-12-05-relays-498-503-seat-k-rechecks.md`, Section 499.
- **Reviewer:** Dexter (DeepSeek); the cross-family security read for Claude-authored code,
  standing in for Muse per relay 487. This is a review only: no file on the PR branch was changed.
- **Worktree:** `/home/logans/workers/dexter` (this RETURN's branch). The PR head was read in a
  detached review worktree, `/tmp/d499-head`, created from that tree; nothing from it was committed.
- **Read at the head, from the repo:** `docs/THINK-2026-12-04-lenovo-80e3-bringup.md` §4.1,
  `kernel/src/rng/seed_logic.rs`, `kernel/src/rng/entropy.rs`, `kernel/src/rng/drbg.rs`,
  `kernel/src/rng/mod.rs`, `tools/rng-logic-tests/src/lib.rs`, `kernel/src/test_harness.rs`, and
  the product feature list in `tools/xtask/src/main.rs`.
- **Evidence:** the 26 host KATs pass at the head (`cargo test -p rng-logic-tests`: 26 passed,
  0 failed), including the five collector KATs added for F1. CI run
  [`47455350089`](https://github.com/SecondStageTurbine/LogansOS/actions/runs/47455350089) is on
  exactly `7a967c84` and was **in progress** when this was written: `Host Tests, Format & Lint`,
  `Build Checks`, `Product kernel boot`, `Production RNG seed boot` and the decoder fuzz are green;
  the four QEMU shards were still running. The PM checks the run before landing, per the dispatch.

## Verdict

| Item | Status |
|---|---|
| 1. THINK §4.1 items 8 and 9 state the hostile-hypervisor exclusion and the kill-switch RDRAND credit | **PASS** |
| 2. With F1 fixed, a stuck/biased source ends the collection instead of retrying without limit; no seed without a credited source | **PASS** |

The fix does what the dispatch asks. Item 8 records the hostile-timing/hypervisor limit as an explicit
threat-model exclusion, and item 9 records the kill-switch build's pre-Zen RDRAND credit as an accepted
exception. The collector now carries one `Health` across its retries, so the RCT/APT permanent cutoffs
(180/479) are reachable, and the credited-source test is still applied before any seed is built. The
residual `1,2,1,2,…` timing stream still passes the health tests; that is exactly the limitation item 8
documents, not a regression in this range.

## Item 1 — the threat-model statements are in THINK §4.1 items 8 and 9 — PASS

**The hostile hypervisor is stated as out of scope.** `docs/THINK-2026-12-04-lenovo-80e3-bringup.md:374-382`
(item 8) says an attacker who controls the CPU timing environment can make jitter look healthy while
predictable, names a hostile hypervisor presenting a scripted TSC as the main case, and says the health
tests catch stuck and heavily biased timers, not a well-designed deterministic one. It gives
`1,2,1,2,…` as a stream that passes, then says **"This is outside the threat model"** (`:378`), with the
correct reason: a hypervisor that controls timing can also read the seed and DRBG state from guest
memory, so no in-guest entropy source protects against it. It also records the bare-metal case (the
80E3's timing is the CPU's own) and that the 1/3-bit-per-sample figure is a design floor to measure
before long-term post-quantum secrets (`:380-382`).

**The kill-switch credit is stated as an accepted exception.** `:383-386` (item 9) says that with
`rng-jitter-seed` off the seed comes from RDRAND as it did before OT-122, now with the CPUID check and
the all-ones rejection, accepted by the PM on 2026-12-04, and that the product image builds the new
path, which never credits RDRAND below family 17h.

**The code matches both statements.**

- The kill-switch path is `entropy.rs:54-80`: it returns `Absent` when `cpu.rdrand` is false
  (`:62-64`), draws through `rdrand_u64()` (`:162-181`), which rejects `CF=0` and all-ones via
  `rdrand_word_ok` (`seed_logic.rs:159-161`, called at `entropy.rs:176`), and then returns RDRAND
  material without consulting `rdrand_credited` — i.e. it credits pre-Zen AMD, as item 9 says.
- The product path enables `rng-jitter-seed` (`tools/xtask/src/main.rs:8586`), and `seeded()` still
  applies `seed_decision` (`entropy.rs:142`) and hashes the jitter digest plus the four RDRAND words
  (`:145-151`); `rdrand_credited` is false below AMD family 17h (`seed_logic.rs:28`, `:146-154`), so
  the product path does not credit pre-Zen RDRAND.
- Item 8's `1,2,1,2,…` example follows from the health code: after the two priming deltas, such a
  stream has non-zero first, second and third derivatives (so no `Sample::Stuck`), no RCT run, and
  each value is half the APT window, so `Health::insert` returns `Good` throughout
  (`seed_logic.rs:313-324`, `:329-348`, `:350-388`). That is the stated limitation, not a claim the
  tests disprove.

No wording in either item overclaims: item 8 does not say the seed is unpredictable on bare metal, and
item 9 does not say the kill-switch is under the new policy.

## Item 2 — F1 is fixed; a bad source ends the collection; no seed without a credited source — PASS

**One health state per collection, so the permanent cutoffs are reachable.** `collect_jitter` creates a
single `Health` (`kernel/src/rng/seed_logic.rs:446`) and reuses it for all attempts of the collection
(`:448`). An intermittent failure is recorded in `failed` (`:457-463`, `:479-485`) but the attempt's
later samples are still fed to `health.insert` (`:476`); only their absorption into the conditioner is
withheld (`if failed.is_none()` at `:471`, so no `Absorb::Raw` after a failure). Testing therefore
continues on the same counters, and a source that stays bad reaches the permanent RCT cutoff
(`:334`, 180) or APT cutoff (`:367`, 479). A permanent failure returns `JitterStatus::Failed` at once
and ends the collection (`:493-495`).

**It cannot retry without limit.** The attempt loop is `1..=MAX_ATTEMPTS` with `MAX_ATTEMPTS = 3`
(`:60`, `:448`), and each attempt's collection is bounded by `SAMPLE_BUDGET = 8 × 963 = 7704` samples
(`:64`, `:468`). The final verdict is `Ok` only when that attempt had `failed == None` and collected
`SAMPLES_PER_SEED = 963` good samples (`:496-500`); a failed attempt can never take the `Ok` branch.
If the budget runs out first it returns `Starved` (`:498`, `:516`), and if all attempts fail it returns
the last failure (`:497`, `:502`).

**The KATs drive exactly the claimed cases** (`tools/rng-logic-tests/src/lib.rs`):

- `a_stuck_source_reaches_the_permanent_rct_cutoff_through_the_collector` (`:469-484`): every delta 7
  gives RCT `permanent: true, count: 180`, `attempts == 1`, `rct_max == 180` — the old per-attempt
  `Health` stopped at 90 and never reached it.
- `a_biased_source_reaches_the_permanent_apt_cutoff_through_the_collector` (`:487-501`): 19-in-20
  repeated deltas give APT `permanent: true, count: 479`, `attempts == 1`.
- `nine_in_ten_bias_stays_intermittent_and_never_credits` (`:504-520`): about 461/512 is past the
  intermittent 459 and short of the permanent 479, so every attempt fails intermittently; the result
  is `Failed(..)` after `MAX_ATTEMPTS` (3) with nothing credited. This is the correct terminal
  behaviour, not an unbounded retry: the APT's permanent cutoff is calibrated for a higher dominance
  than 9-in-10, so the attempt budget is what ends this one.
- `a_source_that_recovers_is_credited_on_a_later_attempt` (`:523-539`): the first attempt's output is
  withheld; the second is credited. `raws == stats.samples` confirms the second attempt absorbed all
  its collection samples, and `Absorb::Begin` resets the hash at each attempt (`entropy.rs:267-271`),
  so the retained digest holds only the second attempt's deltas.
- `a_healthy_source_is_credited_first_time` (`:542-548`): one attempt, one hash, 963 raw samples.

All 26 KATs pass locally at `7a967c84`.

**No seed without a credited source.** The chain is unchanged and still ordered correctly:

- `Csprng::init()` calls `entropy::collect_entropy_32()` and `fail_closed("init", f)` on `Err`
  (`kernel/src/rng/drbg.rs:32-37`); `reseed()` does the same with `"reseed"` (`:81-94`). `fail_closed`
  prints the named reason and panics (`:99-106`).
- In the product path, `seeded()` calls `seed_logic::seed_decision(inputs)?` at
  `kernel/src/rng/entropy.rs:142`, **before** building the hash at `:145-151`. An `Err` propagates out
  of `collect_entropy_32()` to `fail_closed`, so no 32-byte seed is returned.
- `seed_decision` returns `Ok` only for `rdrand == Ok && rdrand_credited(&cpu)`, or
  `jitter == JitterStatus::Ok` (`kernel/src/rng/seed_logic.rs:575-583`). The jitter collector returns
  `Ok` only after a failure-free attempt with the full 963 credited samples (above), and the RDRAND
  credit on AMD below family 17h is `false` (`:28`, `:146-154`). A pre-Zen AMD with RDRAND but a bad
  jitter source therefore fails closed, and the host KAT pins that exact named reason
  (`tools/rng-logic-tests/src/lib.rs:357-371`).
- **Nothing carries across reseeds:** `Health` is local to one `collect_jitter` call
  (`seed_logic.rs:446`), and `collect_entropy_32()` is entered afresh for each boot seed and each
  reseed (`entropy.rs:40-50`, `:115`), so a reseed cannot inherit a previous collection's counters.
  A permanent failure has already panicked the DRBG before a later reseed could occur.
- The `neo-test` fixed seed is a scenario path, not a product path: it is the `#[cfg(feature =
  "neo-test")]` arm (`kernel/src/rng/mod.rs:45-49`), `neo-test` requires exactly one scenario feature
  (`kernel/src/test_harness.rs:1894`), and it is absent from `PRODUCT_IMAGE_KERNEL_FEATURES`
  (`tools/xtask/src/main.rs:8518`, whose RNG entries are `kernel-rng`/`rng-jitter-seed` at `:8583`/`:8586`).

**Nothing in the fix range changes the credit policy or the fail-closed verdict.** The range touches
`seed_logic.rs`'s health-test/collector code and `entropy.rs`'s `jitter` module, plus the THINK, the
seed-boot scripts and the KATs; `git diff 24d98b20 7a967c84 -- kernel/src/rng/seed_logic.rs` has no
change to `RDRAND_CREDIT_PRE_ZEN_AMD`, `rdrand_credited` or `seed_decision`. The diff is a
correctness fix to how the existing tests are driven, not a relaxation of what counts as credited.

## Residual notes (not failures of the two items)

- **The `1,2,1,2,…` case is still credited as jitter.** As item 8 says, the health tests are fault
  detectors, not an entropy proof; a well-designed deterministic stream passes them. The PM/PL has
  accepted that as outside the threat model, so it is a documented residual risk. If the threat model
  ever moves to include a hostile hypervisor or an adversarial frequency-lock attacker, this code
  still does not meet it; the remedy is an independent credited source (the CCP TRNG, wired into the
  first-boot path), not a stronger statistical test.
- **The prior F3 (userland `ENOSYS` RDRAND fallback) is untouched by this range.** No `userland/` file
  is in `24d98b20..7a967c84`, so `userland/libneo/src/lib.rs`'s direct-RDRAND fallback remains as
  reported. It is not a kernel-seed path and does not affect item 2; it stays a follow-up for the
  product feature question.
- **Scope:** this is a code-level security read. I did not re-run the QEMU gate; the PR run above was
  in progress, and the PM checks it before landing per the dispatch.
