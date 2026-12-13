<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 748 — CCP TRNG, additive-only re-check (OT-123)

**MODEL:** DeepSeek (high). This is the narrow re-check of relay 730's findings; Jarvis has the code re-check
(relay 747).

- **Reviewed head:** `a7b00b56d` on `claude/ot123-ccp-trng`, range `92c145631..a7b00b56d` (3 commits, 13 files,
  +638−219): `e4abe6049` (docs), `785d9e051` (PMCSR read and the pre-read line), `a7b00b56d` (the fix round).
- **Dispatch:** relay 748's line in `Plans/RELAY-QUEUE.md`. The path the line names,
  `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`, is the EHCI notice/E1 dispatch and contains no CCP
  task — the same mismatch relay 730 had. I used the queue line as the task.
- **RETURN base:** `2de3e729a` (`origin/main` at push; the review started on `785d46e2f`, and
  `785d46e2f..2de3e729a` is docs-only), on `deepseek/ccp-trng-entropy-recheck-dexter`.
- **RAG:** `http://127.0.0.1:8404/health` unreachable; grep/read only.
- **Ran:** `cargo test -p rng-logic-tests` — **46 passed, 0 failed**; `cargo test -p xtask
  no_product_root_reaches_a_neo_test_feature` — **1 passed**; `cargo check -p neoplutarch-kernel --target
  x86_64-unknown-none --no-default-features --features product,neo-test-rng-ccp-register-sim` — **refused by the
  guard, as intended**; `cargo check ... --features neo-test-rng-ccp-sim-late-fail` — **Finished (exit 0)**.
  No QEMU run: this is a docs-only RETURN and I make no scenario-pass claim of my own.

**Overall: 5 closed, 1 open (item 2, wording only).** F1 is closed: the base decision is main's line, first; the
CCP is drawn after it; an `Ok` draw's 41 words go in under their own tag; the 13-status KAT holds; and the hash
construction supports the "an adversary's chosen words cannot reduce the seed's entropy" claim under the standard
SHA-256 assumption.

| # | Check | Verdict |
|---|---|---|
| 1 | F1: base first and unchanged, then the CCP; `Ok` 41 words under their own tag; `seed_with_ccp_ok(base_ok, _) == base_ok` over all 13 statuses; the mixing construction's entropy claim | **Closed** — `entropy.rs:142`, `:149-154`, `:163-169`; `ccp_logic.rs:386-388`; KAT `tools/rng-logic-tests/src/lib.rs:908-941` |
| 2 | The word "credited" is gone, and nothing reports the CCP as the seed or counts its bits toward the 256 | **Open (comments only)** — `kernel/Cargo.toml:467` and `tools/xtask/src/main.rs:9557` still say "credited at reseeds". No code path counts CCP bits |
| 3 | The probe prints "mixed" only for an `Ok`, mixed draw; `rng_ccp_sim_late_fail` shows a start-up pass then failure retired, nothing mixed, not reported mixed | **Closed** — `ccp.rs:99-119`, `:184-186`; `test_harness.rs:51521-51533` |
| 4 | The simulator is in the `neo-test` family, the guard refuses it without `neo-test`, the product-root walk flags `test-*` too | **Closed** — `kernel/Cargo.toml:816-826`; `rng/mod.rs:33-36`; `product_features_tests.rs:99-105`; tested above |
| 5 | Notes 1a, 6a, 7a are corrected | **Closed** — THINK `:65-68` (1a), `:34` (6a), `:203-211` (7a); `Cargo.toml:816-819` and `test_harness.rs:51553-51554` |
| 6 | THINK §8's description of the unbuilt CCP-alone option is accurate and promises nothing more | **Closed** — THINK `:215-222` |

## 1. Closed — additive only, and the hash construction supports the entropy claim

**Base first, unchanged.** The tip's `seeded()` still runs `seed_logic::seed_decision(inputs)?;`
(`kernel/src/rng/entropy.rs:142`), the exact line `main` has. The diff against `main` adds only the CCP block
*after* it (`entropy.rs:149-154`). If the base decision returns `Err`, the `?` leaves `seeded()` before the CCP is
drawn, so no CCP status is even read on a failed base. The rule is restated in
`ccp_logic::seed_with_ccp_ok` (`kernel/src/rng/ccp_logic.rs:386-388`), which is `base_ok` and ignores the status.

**41 words under their own tag, only on `Ok`.** `WORDS_PER_SEED = 41` (`ccp_logic.rs:104-106`);
`draw_for_seed` fills the array only when the draw is `Ok` (`ccp.rs:155-180`), and `entropy.rs:153` keeps the
words only when `ccp_words_mixed(ccp)` is true (only `Ok`, `ccp_logic.rs:391-393`). The hash then appends
`b"ccp v3 trng"` before the 41 words (`entropy.rs:163-169`), after the jitter digest and the RDRAND words. The tag
gives the CCP material its own domain, and a failed draw contributes neither the tag nor any word.

**The 13-status KAT.** `every_status()` lists `Ok`, `Disabled`, `Absent`, `DecodeOff`, `NoBar`, `BarTooSmall`,
`NoClock`, `NotD0`, `QueuesDisabled`, `AllOnes`, `NotReady`, an intermittent `Failed(Rct)`, and a permanent
`Failed(Apt)` — 13 (`tools/rng-logic-tests/src/lib.rs:908-930`). `the_ccp_never_makes_a_failed_base_proceed`
asserts `!seed_with_ccp_ok(false, s)` and `seed_with_ccp_ok(true, s)` for every one (`:932-941`). The suite ran 46
tests, all green. The function is the policy table, not the enforcement path; the enforcement is the `?` at
`entropy.rs:142`, which is why the KAT and the path agree.

**Does the construction support "an adversary's chosen words cannot reduce the seed's entropy"?** Yes, under the
standard assumption that SHA-256 behaves as a random oracle / PRF. The output is
`SHA-256("LogansOS rng seed v1" || jitter_digest || rd_words || "ccp v3 trng" || ccp_words)`. The base material is
absorbed first, then a fixed distinct tag, then the chosen suffix; the suffix is appended, never XORed over or
substituted for a base byte. Fix the base prefix `P` and let the adversary choose `S(P)`; the output is
`H(P || tag || S(P))`, which for a random oracle is uniformly distributed for each `P`. The adversary knowing the
other inputs is the worst case: if it knows `P` exactly, there is no entropy left in `P` to reduce; if `P` is
unknown to it, `S` cannot depend on `P`. So the suffix cannot lower the min-entropy of the output below the
prefix's, except with negligible probability. This is an "append chosen data to a hashed prefix" construction, not
a formal extractor proof, and it does not *increase* entropy; it also does not make a failed base proceed, because
the early `?` returns before the draw. The `(256 + 65)` in the `WORDS_PER_SEED` comment is now only a sizing
story for the 41 words, not a credit (THINK `:69-72` says so); it is harmless but slightly stale.
`entropy.rs:156` ("only credited ones were counted") is also a base-source comment that now sits directly below
the CCP block; it refers to `seed_decision`, not to the CCP.

## 2. Open (comments only) — "credited" still appears in two CCP descriptions

The behavior is right: no code path reports the CCP as *the* seed or counts its 41 words as 328 bits toward a
256-bit requirement. `ccp_logic.rs:82` says "it credits nothing"; THINK `:70` and `:222` say the same; the probe's
counter is `MIXED_RESEEDS` and the line is "mixed into the seed" (`ccp.rs:73`, `:99-119`, `:184-186`).

The word is not gone, though. Two comments still describe the CCP as a credited source:

- `kernel/Cargo.toml:466-467`: "the AMD CCP v3 TRNG (1022:1537) **as a credited source at reseeds**, behind SP
  800-90B health tests on its words."
- `tools/xtask/src/main.rs:9554-9559`: "the AMD CCP v3 TRNG **credited at reseeds**, where the machine has one
  (the Lenovo 80E3's 00:08.0); absent elsewhere."

**Concrete case:** read `kernel/Cargo.toml`'s `rng-ccp-trng` entry or the image feature table in
`tools/xtask/src/main.rs`; both say the CCP is credited at reseeds, which is exactly the old count-toward-256
framing the PM's ruling removed. The fix-round commit message's "'credited' is now 'mixed in' throughout" is
therefore false at these two lines. Fix: "mixed into reseeds" in both.

**Related, outside the branch's diff:** `docs/THINK-2026-12-04-lenovo-80e3-bringup.md:470` still says the seed
rests on the jitter source "(and the CCP TRNG once it is wired in)". Under additive-only the CCP never carries the
seed, so that parent-THINK sentence is stale too; it is on `main`, not one of notes 1a/6a/7a, and does not affect
the new THINK's correctness.

## 3. Closed — the "mixed" report is gated on an `Ok`, mixed draw; the late-fail scenario proves the failed case

`probe()` snapshots `MIXED_RESEEDS` (`ccp.rs:99`), forces one reseed (`:100`), then prints "mixed into the seed"
only when `after > before` **and** `live == CcpStatus::Ok` (`:101-112`); otherwise it prints "NOT mixed at its first
reseed: ccp=… (retired)" (`:113-119`). `MIXED_RESEEDS` is incremented only from `note_mixed()` (`:184-186`), which
is called only after an `Ok` draw's words were hashed (`entropy.rs:163-169`). A failed or intermittent draw leaves
the counter unchanged. The `live == Ok` guard makes the report safe in the other direction: a concurrent mix from
another reseed cannot make a failed forced draw print "mixed".

The new scenario is wired: feature `neo-test-rng-ccp-sim-late-fail` (`kernel/Cargo.toml:819`, `:826`), the
simulated register (`ccp.rs:288-318`) returns good words for the start-up test's 1024 words and then 0 forever, and
`rng_ccp::run()` asserts `probed == "ok"`, `live == "not-ready zeros=12"`, `mixed_after == 0`, and
`reported == false` (`test_harness.rs:51454-51468`, `:51521-51533`). The source is retired by the probe's forced
reseed, nothing is mixed, and the probe does not claim it was. The feature compiles (`cargo check ... late-fail`,
exit 0). I did not run the QEMU scenario; the code path is the one above, and the scenario's assertions are the
three properties the relay asks for.

## 4. Closed — the simulator is in the `neo-test` family, the guard keys on `neo-test`, and the walk sees `test-*`

The three scenario features are `neo-test-rng-ccp-sim`, `-stuck`, `-late-fail`, each building `neo-test` and
`lapic-timer` (`kernel/Cargo.toml:816-819`), and the register-sim features are
`neo-test-rng-ccp-register-sim*` (`:824-826`). The guard is keyed on `neo-test`, not `product`:
`#[cfg(all(feature = "neo-test-rng-ccp-register-sim", not(feature = "neo-test")))] compile_error!(...)`
(`kernel/src/rng/mod.rs:30-36`). I confirmed it fires: a `cargo check` with
`product,neo-test-rng-ccp-register-sim` failed at that message, so no image feature set can build the simulator.

The product-root walk's filter is now `f.starts_with("neo-test") || f.starts_with("test-")`
(`tools/xtask/src/product_features_tests.rs:99-105`), and `no_product_root_reaches_a_neo_test_feature` passes on
the real `kernel/Cargo.toml` for `product`, `default`, and image A. The old `test-rng-ccp-sim*` features are gone
(`kernel/Cargo.toml` diff removes them). One coverage note: the hand-written walk test
(`product_features_tests.rs:145-164`) still exercises only a `neo-test-leak`, so the new `test-` arm has no direct
unit test; the real walk passes, but a future edit that drops the `test-` arm would not fail that hand-written
test. This is a note, not a fail of the item.

## 5. Closed — notes 1a, 6a and 7a are corrected

- **Note 1a:** THINK `:65-68` now states the exact base-inclusive cutoffs (17/26) against NIST's 16/25, calls
  16/25 the conservative side, and gives the false-positive rates 2⁻²⁸·²¹ and 2⁻⁵⁸·⁵³. That matches relay 730's
  note.
- **Note 6a:** THINK `:34` now says FreeBSD binds "CCP-5a and 5b (`0x1456`, `0x1468`, `0x15df`; `ccp.c:77-79`)",
  not "5a only"; the three IDs and the "not our v3 `0x1537`" conclusion are right.
- **Note 7a:** THINK `:203` says all four scenarios build the LAPIC timer, and each feature does
  (`kernel/Cargo.toml:816-819`). `retry_wait` has no spin fallback: with no rate it skips the wait
  (`ccp.rs:201-216`), and the probe refuses the source with `no-clock` (`ccp.rs:87`). `rng_ccp_sim` fails if
  `tsc_hz() == 0` and requires at least `(1024 + 2*41)/3 = 368` timed waits (`test_harness.rs:51534-51554`), which
  is the 368 the THINK cites for the start-up plus two 41-word draws.

## 6. Closed — THINK §8 describes the unbuilt CCP-alone option accurately and promises nothing more

THINK `:215-222` ("Open for J.c. (not built)") says the CCP-alone reseed is rejected for now, would be a seed-policy
change, and, if J.c. wants the availability, needs "a measured or conservative lower-bound H for this part (a
raw-word capture from the 80E3 and an SP 800-90B assessment), not the 8-bit design parameter." That is exactly the
work item, and the section says it is not built. The second bullet keeps `H = 8` as a design parameter that sizes
the tests and the words drawn and "credits nothing". Nothing there promises a measurement, a date, or a behavior
that exists.

## Findings in one line each

1. **F1 closed:** base decision is `main`'s line first (`entropy.rs:142`), the CCP is drawn only after it
   (`:149-154`), `Ok` words are hashed under `b"ccp v3 trng"` (`:163-169`), the 13-status KAT holds
   (`rng-logic-tests/src/lib.rs:908-941`), and the append-then-hash construction supports the entropy claim under
   SHA-256's PRF/random-oracle assumption.
2. **Item 2 open (comments only):** `kernel/Cargo.toml:467` and `tools/xtask/src/main.rs:9557` still call the CCP
   "credited at reseeds"; no code path counts its bits. Change both to "mixed into reseeds".
3. **Item 3 closed:** the probe's "mixed" line requires `after > before && live == Ok` (`ccp.rs:99-119`), and
   `rng_ccp_sim_late_fail` asserts retired, no mix, not reported mixed (`test_harness.rs:51521-51533`).
4. **Item 4 closed:** `neo-test-rng-ccp-register-sim*` names, the `not(neo-test)` `compile_error!`
   (`rng/mod.rs:33-36`), and the `test-*` walk filter (`product_features_tests.rs:99-105`); the guard was exercised
   and the xtask test passes.
5. **Item 5 closed:** notes 1a/6a/7a are corrected as above.
6. **Item 6 closed:** §8's unbuilt option names the raw-word capture and SP 800-90B assessment and claims nothing
   more.

## Pass/fail summary

**5 of 6 closed; item 2 open on wording only.** The additive-only policy is implemented as ruled: the base
decision is unchanged and first, the CCP is a post-decision additive hash input, no CCP status can rescue a failed
base, the 13-status KAT proves the table, the probe no longer claims a failed draw joined, the late-fail scenario
covers the start-up-pass-then-fail case, the simulator is in the `neo-test` family and refused without it, the
product walk sees `test-*`, notes 1a/6a/7a are corrected, and THINK §8 is honest about the unbuilt option. The only
open item is two stale "credited" comments at `kernel/Cargo.toml:467` and `tools/xtask/src/main.rs:9557`; the code
and the new THINK say "mixed in" and credit nothing.
