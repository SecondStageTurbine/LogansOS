<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 498 — PR #139 re-check — Jarvis

**Verdict: PASS.** F1 and F2 from relay 486 are fixed at
`7a967c845996a243f484d388cf3181b3dc95e6d0`. No verdict enforcement was weakened
in the reviewed fix range `24d98b20..7a967c84`.

Reviewed the repository code at that exact head in a detached worktree, the
previous RETURN (`Plans/RETURN-2026-12-04-pr139-seed-review-jarvis.md`), and the
PR body's “Review fixes” section. This is the narrow Section 498 re-check of
my earlier findings. RETURN branch `codex/pr139-recheck-jarvis` starts at
`origin/main` `4d012ec0157f3b032bce345ca2ca07831b83ccda`, as dispatched.
All code references below are at the reviewed PR head.

## Section 498 checklist

| Item | Result | Enforcing code and evidence |
|---|---|---|
| F1: one health state per collection; intermittent failures withhold output while testing continues to permanent cutoffs | **PASS** | `kernel/src/rng/seed_logic.rs:446` constructs `Health` before the attempt loop at `:448`. Startup records an intermittent failure and continues (`:456`–`:463`); collection continues to its budget after an intermittent failure (`:468`), retaining the failed-attempt latch (`:480`). Only a failure-free attempt with sufficient good samples returns `Ok` (`:496`–`:499`). Permanent failures immediately return `Failed` (`:493`–`:494`). RCT 180 is enforced at `:334`; APT 479 at `:367`. Production calls this same host-tested collector (`kernel/src/rng/entropy.rs:264`), so these thresholds are reachable through the real collection path. |
| F1: APT window advances past intermittent cutoff | **PASS** | `kernel/src/rng/seed_logic.rs:363` records the pending APT failure instead of returning early. Observation count advances at `:379` and the window resets at `:380`–`:381` before the error returns at `:383`–`:384`. The 9-in-10 collector KAT (`tools/rng-logic-tests/src/lib.rs:504`) stays intermittent through all three attempts and never credits; the stronger 19-in-20 input (`:487`) reaches permanent APT 479 in attempt 1. |
| F1: nothing carries across reseeds; failed output discarded | **PASS** | `kernel/src/rng/seed_logic.rs:434` and `:446` allocate fresh statistics and health state on every call; no static health state exists. `kernel/src/rng/entropy.rs:260`–`:264` allocates fresh timer-loop memory, position, timestamp and conditioner state per collection. `Absorb::Begin` replaces the attempt's hash (`:267`–`:270`), and only `JitterStatus::Ok` returns its digest; all other statuses return zero bytes (`:279`–`:281`). Init and reseed call the same entropy entry point (`kernel/src/rng/drbg.rs:34`, `:83`). The recovery KAT (`tools/rng-logic-tests/src/lib.rs:523`) requires attempt 2 and verifies that its absorbed-delta count equals its own collection count. |
| F2: fresh builds and stale ISO deletion | **PASS** | `scripts/ci/rng-seed-boot.sh:46` deletes both the feature ISO and `boot/neoplutarch.iso`; `:47` builds, `:48` copies, and `:49` requires a nonempty image. The unconditional loop at `:51`–`:53` calls `build` directly under `set -euo pipefail` (`:22`), so build/copy failures stop the job. Three fresh feature images serve all five CPU/expectation cases (`:108`–`:112`); there is no cache-hit skip. |
| F2: every passing boot must carry this run's build identity | **PASS** | `scripts/ci/rng-seed-boot.sh:40`–`:42` supplies a per-run, per-feature ID, exported to cargo as `NEO_BUILD_ID` at `:47`. `tools/xtask/src/main.rs:11494`–`:11501` preserves a caller-supplied ID. `kernel/build.rs:19` reruns on ID changes, and `kernel/src/main.rs:661`–`:662` prints the embedded ID. Each otherwise-passing case is changed to FAIL when its banner lacks the exact expected ID (`scripts/ci/rng-seed-boot.sh:90`–`:92`), including fail-closed cases. |
| F2: fake cargo/QEMU self-test rejects old script, accepts fixed script | **PASS** | `scripts/ci/rng-seed-boot-selftest.sh:50`–`:61` injects build exit 17 with stale ISOs present and requires a failed job, no QEMU launch and removal of the stale case ISO. `:64`–`:73` injects a successful build but the wrong boot ID and requires an explicit identity failure. Executed against both revisions; results below. CI runs this self-test before the real boots (`.github/workflows/ci.yml:811`). |
| Nothing weakened in the fix range | **PASS** | All five boot cases and their source-status assertions remain at `scripts/ci/rng-seed-boot.sh:108`–`:112`; final aggregate failure remains enforced at `:114`–`:115`. The identity check adds a failure condition. Existing `|| true` at `:87`, `:88`, `:99`, `:104` remains limited to QEMU cleanup and diagnostic output. No new allow or verdict bypass was added. Existing health constants, RDRAND credit policy, witness/product exclusion and DRBG fail-closed paths are unchanged by this range. |

## Executed validation

- At the exact reviewed head, `cargo test -p rng-logic-tests`: **26 passed**,
  zero failed/ignored. This includes all five new collector KATs: constant
  delta 7 reaches permanent RCT 180 on attempt 1; 19-in-20 repeats reach
  permanent APT 479 on attempt 1; 9-in-10 repeats remain intermittent and
  uncredited through three attempts; a recovering source succeeds on attempt
  2; a healthy source succeeds on attempt 1. These exercise the production
  collector, rather than manually advancing an isolated `Health` after error.
- `cargo clippy -p rng-logic-tests --all-targets -- -D warnings`: **passed**.
  Cargo emitted existing workspace profile-package warnings for `alloc`,
  `compiler_builtins` and `core`.
- `bash -n scripts/ci/rng-seed-boot.sh scripts/ci/rng-seed-boot-selftest.sh`:
  **passed**.
- `bash scripts/ci/rng-seed-boot-selftest.sh` at `7a967c84`: **PASS**, exit 0.
  Failed cargo returned 17, launched no QEMU, and removed the stale case ISO.
  The wrong-ID boot failed the job with the required image-identity reason.
- The same self-test against the exact boot script extracted from
  `24d98b20`: **FAIL**, exit 1. It caught QEMU launching despite failed cargo,
  retention of the stale case ISO, and absence of the identity-failure reason.
  Thus an aggregate nonzero exit from the old boot script does not falsely
  satisfy the regression test: the specific stale-boot assertions also run.

## Limits and disposition

No real QEMU boot was run on this worker (`qemu-system-x86_64` is unavailable).
The fake-QEMU self-test checks gate enforcement, not kernel boot behavior.
The dispatch identifies CI run `47455350089`; its final disposition remains
with the PM as dispatched. No claim here replaces that run or qualifies the
physical jitter source's H = 1/3 assumption. The earlier platform-entropy
qualification limit remains; this RETURN closes only my F1/F2 findings and
checks that their fixes did not weaken enforcement.
