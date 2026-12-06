<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay #584 — C1 narrow re-check (Jarvis)

Dispatch: `Plans/DISPATCH-2026-12-06-relays-565-567-pr182-pr183.md`, Section 584.
Reviewed branch: `claude/ot128-c1-vnni-rebased`.
Reviewed head: `8bdce15803d3da3801b57a5b4679b7db1f06c06c`.
Review range: `ad01989b..8bdce158` only (one file, the relay-567 fixes).
RETURN branch: `codex/c1-recheck-jarvis`. Date: 2026-12-06.

**Overall: FAIL. Dispatch items 1 and 2 pass; items 3 and 4 fail as detailed below.**
The overflow defect is fixed. The self-check failure latch works, but a public method
still permits marking the production switch passed without performing the check.
All source references are at the reviewed head.

RAG health at `http://127.0.0.1:8404/health` returned connection refused; used direct
file reads. No production source was changed.

1. **PASS — production VNNI dispatch requires both published Yes decisions.**
   `kernel/src/ai/ops/qk_matmul.rs:306` accepts only Yes/Yes;
   `kernel/src/ai/ops/qk_matmul.rs:348` uses that predicate plus the checked switch;
   `kernel/src/ai/ops/qk_matmul.rs:1086` is the production tiled dispatch.
   Either Undecided decision therefore rejects VNNI, even on a locally capable CPU.
   Census publication requires the exact expected nonzero report count and no veto
   (`kernel/src/ai/ops/qk_matmul.rs:508`); a negative report atomically publishes No
   (`kernel/src/ai/ops/qk_matmul.rs:494`). Boot publishes against the online count at
   `kernel/src/main.rs:971` and `kernel/src/main.rs:986`.

   The AVX2 helper was **not changed**: Undecided still calls the current CPU's
   CPUID/XGETBV check (`kernel/src/ai/ops/qk_matmul.rs:1988`). This is safe for its
   CPU-local AVX2 eligibility check: it does not interpret another CPU's positive
   report as permission, and any negative census decision forces scalar. Each CPU
   reports after its own XCR0 setup and before matmul work
   (`kernel/src/arch/x86_64/mod.rs:258`, `kernel/src/arch/x86_64/smp.rs:319`).
   Crucially, C1 no longer uses that helper to authorize tiled dispatch; even the
   private self-check requires both published censuses (`qk_matmul.rs:372`). This
   narrow review does not establish a new scheduler migration invariant for the
   pre-existing AVX2 implementation.

2. **PASS — all required Q8_0 matrix lengths use checked products before dispatch.**
   `kernel/src/ai/ops/qk_matmul.rs:1071` checks rows times blocks;
   `:1072` checks columns times blocks and then times 34; `:1075` checks rows times
   columns. Any overflow or slice-length mismatch returns `QKMatmulError::Length`
   at `:1078`, before the unsafe call at `:1093`.
   Re-ran the exact original input in an optimized host test:

   ```rust
   matmul_q8_0_q8_0_with_kernel(
       &[BlockQ8Zero::ZERO; 2], &[], 2, 1usize << 63, 32,
       &mut [], QKMatmulKernel::AutoAvx2,
   ) // Err(QKMatmulError::Length)
   ```

   Both AutoAvx2 and Scalar reject this and the two additional committed overflow
   cases (`kernel/src/ai/ops/qk_matmul.rs:1892`). The internal row strides and tile
   offsets are bounded by these nonoverflowing positive total lengths. The private
   self-check uses fixed small arrays with matching constant dimensions (`:387`,
   `:431`); its direct SIMD call does not accept caller-supplied dimensions.
   This verdict covers C1's Q8_0 matrix entry, not unrelated quantization APIs.

3. **FAIL — initial state, permanent failure and private comparison pass, but public
   result injection bypasses the required check.**
   `kernel/src/ai/ops/qk_matmul.rs:245` starts Unchecked, and `:259` requires Passed.
   A false result stores Failed at `:281`; a subsequent true result can only CAS
   Unchecked to Passed (`:274`), so neither a later pass nor the operator switch
   revives a failed state. The actual comparison is private (`:386`) and directly
   calls the tiled kernel (`:436`) after the census guard, avoiding unchecked
   public dispatch. These parts of the requested fix pass.

   However, `VnniSwitch::record_check` is public (`:271`), as is the actual
   `Q8_0_VNNI_SWITCH` (`:294`). Concrete caller sequence, with both censuses already
   Yes and the initial unchecked switch:

   ```rust
   assert!(!q8_0_vnni_active());
   Q8_0_VNNI_SWITCH.record_check(true);
   assert!(q8_0_vnni_active()); // no self-check ran
   ```

   Reproduced against the exact production-cfg source in a temporary sibling-module
   harness, with synthetic Yes census reports; only queried availability, never
   executed VNNI. The same sequence applies on a genuinely capable machine after
   census publication. There are no existing production bypass callers, but the
   API still fails the required invariant that activation requires the check.
   Make result recording private to this module so other kernel modules cannot
   publish an untested pass; child-module unit tests can still test the state.

4. **FAIL as written — three focused regression tests detect corresponding behavioral
   reversions; the fourth is SIMD coverage, not a regression test of these fixes.**
   Temporary source mutations preserved the new test interfaces and changed one
   behavior at a time. All builds used optimization with overflow checks off.

   | Behavioral reversion | Committed test | Observed result |
   | --- | --- | --- |
   | Accept Undecided unless No in the census predicate | `ot128_c1_needs_both_censuses_published` (`qk_matmul.rs:1863`) | FAIL, exit 101, `nothing reported` |
   | Restore ordinary multiplication for required lengths | `ot128_c1_overflowing_shapes_are_rejected` (`:1892`) | FAIL, exit 101, fallback slice panic on original input |
   | Let the enable flag alone make the switch usable | `ot128_c1_switch_latches_a_failed_check` (`:1831`) | FAIL, exit 101, `unchecked must not be usable` |
   | Allow a later pass to overwrite Failed | Same switch test | FAIL, exit 101, `a later pass must not revive it` |

   The fourth new test, `ot128_c1_more_rows_and_minus_128_activations` (`:1919`),
   returned success after explicitly skipping at `:1920` for **each** mutation on
   this host. Even on VNNI hardware its comparison calls the tiled implementation
   directly (`:1954`), so it does not exercise the census, length validation or
   checked-switch dispatch. Its added inputs are rows 5 through 9 with 13 columns
   and shared 96, plus `(rows, cols, shared) = (3, 6, 128)` with -128 activations.
   It is useful coverage, but cannot substantiate the requested four-test claim.
   The three regression tests also leave the public-result-injection input in
   item 3 undetected. Add a production-state/API guard against that bypass and
   distinguish skipped SIMD coverage from executed fix regression tests.

Verification: copied the exact reviewed `qk_matmul.rs` and `q4_k.rs` into temporary
sibling modules; compiled `rustc --edition=2024 --test -O -A dead_code harness.rs`
and ran with `--nocapture`. The runner reports 8 passed, but two are explicit
no-VNNI skips: the original all-model-shapes suite and the new additional-rows
suite. Six tests executed, including all three focused regression tests. Compiler:
`rustc 1.97.0-nightly (e8e4541ff 2026-04-15)`; host Intel Core i5-6500T, AVX2 yes,
AVX-VNNI no. Also compiled the public-bypass reproduction without `cfg(test)`,
with both `phase9-avx2-matmul` and `phase9-vnni-matmul` enabled. Mutations and
harnesses remained outside the repository. Actual tiled SIMD execution and
boot mismatch injection were not performed here. Docs-only RETURN; no close-gate,
QEMU run, or disk reclaim.
