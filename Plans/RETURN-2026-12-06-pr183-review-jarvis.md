<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay #567 — PR #183 OT-128 C1 review (Jarvis)

Reviewed head: `c8251285605cfb592a4647e208172f8427f3d589`.
Dispatch: `Plans/DISPATCH-2026-12-06-relays-565-567-pr182-pr183.md`, Section 567.
Branch: `codex/pr183-review-jarvis`. Date: 2026-12-06.

**Overall: FAIL. Items 1, 3 and 5 fail; items 2, 4, 6 and 7 pass at the scope stated below.**
The release-build bounds defect in item 3 must be fixed before enabling this kernel.
All code line references below are at the reviewed head, including unchanged supporting code.

The RAG health request to `http://127.0.0.1:8404/health` returned connection refused; review used direct reads.
The referenced THINK is absent from both this PR head and fetched `origin/main`; I read §2.6 from
`origin/claude/ot128-arthur-gpu-think`, pinned to `e3995cd25374715cd93cc6c74cbb4fe780d6eab5`.
Its `docs/THINK-2026-12-04-arthur-on-the-gpu.md:294` describes the C1 byte-equality requirement.

1. **FAIL — VNNI can run before every CPU reports.**
   `kernel/src/ai/ops/qk_matmul.rs:277` gates dispatch through the enable bit and two availability helpers.
   The VNNI helper at `:1362` explicitly turns `Undecided` into a local CPUID check; the AVX2 helper at
   `:1757` does likewise. Thus an incomplete census is sufficient on a locally capable CPU.
   Concrete input/state: two expected CPUs, BSP AVX2/VNNI/XCR0 checks true, AP delayed before its report;
   after the BSP reports, `publish_vnni_decision(2)` remains `Undecided`, but
   `q8_0_vnni_active()` returns true on the BSP. A valid `(rows, cols, shared) = (1, 4, 32)` AutoAvx2
   call enters VNNI. This can survive the normal boot sequence when AP bring-up times out and proceeds
   degraded (`kernel/src/arch/x86_64/smp.rs:269`, `:302`).
   The CPUID bit and local prerequisite checks themselves pass: `qk_matmul.rs:1373` requires AVX2,
   a valid leaf-7 subleaf 1, and EAX bit 4; `:1766` checks AVX, OSXSAVE, XCR0 XMM/YMM and AVX2.
   Any reported no vetoes atomically (`:417`, `:430`), including a veto racing publication.
   Fix: production VNNI availability must require completed Yes censuses; keep any host-only shortcut
   separate from production dispatch.

2. **PASS — shape handling and the finite-input equality argument; actual VNNI execution unverified here.**
   `kernel/src/ai/ops/qk_matmul.rs:1311` gives the signed-byte bias correction and integer bounds.
   Each corrected block dot is within 524,288 in magnitude, exactly representable as f32.
   The two horizontal-add stages and half-vector addition at `:1478` produce one full dot per output
   lane. `:1490` preserves scale multiply, dot multiply and block-order addition without FMA, matching
   the scalar operation order at `:1267` and the per-column AVX2 implementation at `:1857`, `:1918`.
   The row loop at `:1425` handles every row independently; only columns are tiled. The column remainder
   at `:1500` uses the original AVX2 dot. There is no row-tile divisibility requirement.

   Committed matrix tests at `:1649` cover these `(rows, cols, shared)` shapes:

   | Source | Shapes |
   | --- | --- |
   | Each `(h, kv, ff)` in `(896,128,4864)`, `(1536,256,8960)`, `(2048,256,11008)`, `(3584,512,18944)` | `(1,h,h)`, `(1,kv,h)`, `(1,ff,h)`, `(1,h,ff)`, `(3,kv,h)` |
   | 0.5B lm_head | `(1,151936,896)` |
   | Explicit column edges | `(2,c,64)` for every `c = 1..9` |
   | 200 deterministic generated cases | rows `1..4`, columns `1..37`, shared `32*b` with `b = 1..24` |
   | Runtime/fallback comparison at `:1685` | `(2,11,256)` |
   | Boot check at `:300` | `(2,7,96)` |

   The large shape test directly compares tiled output to Scalar (`:1616`); the boot check compares it
   to the AutoAvx2 per-column path (`:357`). Missing explicit cases: rows above four in VNNI tests,
   larger-model lm_heads, invalid/overflowing dimensions and malformed slice lengths, raw activation
   bytes containing -128 in the SIMD matrix test, and nonfinite activation/weight-scale arithmetic.
   The scalar bias test does cover all 65,536 signed-byte pairs. Conversion of nonfinite f16 values is
   covered separately by item 4; universal NaN-result payload equality is not established by these matrix tests.
   The committed matrix test returned early on this AVX2-only host (`:1650`), so this is a source/coverage
   pass for well-formed finite model inputs, not a claim that the VNNI matrix suite executed locally.

3. **FAIL — unchecked dimension products invalidate the unsafe bounds proof in release builds.**
   `kernel/src/ai/ops/qk_matmul.rs:993` compares slice lengths against ordinary `usize` products.
   Concrete x86_64 release input, with VNNI available/enabled:

   ```rust
   matmul_q8_0_q8_0_with_kernel(
       &[BlockQ8Zero::ZERO; 2], &[],
       2, 1usize << 63, 32, &mut [], QKMatmulKernel::AutoAvx2,
   )
   ```

   Here `blocks_per_dot = 1`; the expected lhs length is 2, while both `cols * 34` and `rows * cols`
   wrap to zero with overflow checks off. All length comparisons accept. The first activation slice
   at `:1427` is valid, but the subsequent raw RHS pointer additions at `:1443` and 32-byte loads at
   `:1453` are outside the empty RHS. The old per-column path first constructs a checked RHS slice
   (`:1039`) and panics instead. The arithmetic acceptance was reproduced without executing invalid
   memory accesses; this host cannot execute VNNI.
   Fix: use checked multiplication for every required length and reject overflow before unsafe dispatch.
   For nonoverflowing validated shapes, the other bounds/alignment reasoning passes: activation loads
   read exactly 32 bytes, each RHS load stays within a 34-byte block after its two-byte scale, scale
   reads use `read_unaligned` (`:1482`), and `_mm_storeu_ps` writes a four-f32 local array (`:1494`).
   No 16/32-byte slice alignment is assumed; output copies and remainder slices are bounds checked.

4. **PASS — exact f16 conversion, including special values.**
   `kernel/src/ai/ops/qk_matmul.rs:1389` rearranges normal/Inf/NaN bits, preserving sign and NaN payload
   bits consistently with scalar `:2363`. Subnormals use an exact subtraction of normal f32 operands;
   even the smallest f16 subnormal is normal in f32. Signed zero is restored by the sign-bit OR.
   The committed exhaustive test at `:1537` executed here and matched all 65,536 f16 patterns bitwise,
   including both zeros, all subnormals, infinities, and signaling/quiet NaN patterns.

5. **FAIL — mismatch disables the path, but the disable is neither latched nor required before activation.**
   `kernel/src/ai/ops/qk_matmul.rs:367` compares all output bits and stores false on mismatch at `:374`;
   `kernel/src/main.rs:973` invokes this check at boot. That part passes by inspection.
   However, the public atomic starts true (`qk_matmul.rs:232`), and public
   `set_q8_0_vnni_enabled(true)` at `:238` unconditionally restores it. No self-check-passed or
   permanently-failed state participates in availability at `:280`.
   Concrete sequence: with completed capable censuses, a mismatch takes the `:374` false store;
   calling `set_q8_0_vnni_enabled(true)` then makes `q8_0_vnni_active()` true without another check.
   Also, false followed by `q8_0_vnni_self_check()` returns true immediately at `:297` without testing
   anything, and a subsequent true store enables the path. The false/true store sequence was reproduced;
   mismatch injection and VNNI execution were not performed. There are currently no production callers
   of the true setter, but the requested invariant is not enforced.
   Fix: begin unavailable, distinguish unchecked/passed/failed state, and prevent re-enable after failure
   or require a successful check before publishing enablement. Permit the check's candidate call through
   a private mechanism so normal dispatch cannot run an unchecked candidate.

6. **PASS — feature-off computation preserves the previous path.**
   The new dispatch and SIMD module are cfg-gated at `kernel/src/ai/ops/qk_matmul.rs:1003` and `:1345`;
   the original loop was extracted without changing its arithmetic (`:1032`). Boot/report calls are
   gated at `kernel/src/main.rs:969` and `kernel/src/arch/x86_64/mod.rs:260`.
   The feature dependency is `kernel/Cargo.toml:295`; desktop enables it at `:262`, so disabling it
   requires removing that umbrella feature edge when building desktop.
   Independent feature-off binaries from merge-base `de8f00651df0a7c3ac8ccece90342d4ef235d223` and the
   reviewed head produced identical output bytes for 208 shapes, each run with Scalar and AutoAvx2
   (416 calls per binary): rows `{1,2,3,5}`, columns `1..13`, shared `{32,64,96,256}`. Fixtures used
   full signed-byte operands and finite edge scales, including signed zeros and f16 subnormals.
   SHA-256 of each binary's concatenated hexadecimal f32 output was
   `3c181681690a8e53a8a386d3bde73efd974f9d53f1c916868d7643490acac0ed`.
   This establishes computational equality, not identical linked kernel binaries: unused C1 globals
   and helpers are not themselves all cfg-gated. The committed test named kill-switch at `:1685`
   calls the fallback directly and never toggles the switch; it does not by itself exercise a disabled
   public dispatch on VNNI hardware.

7. **PASS — CPU-local reporting and atomic census updates.**
   `kernel/src/arch/x86_64/mod.rs:203` finishes this CPU's XCR0 setup before its own report at `:261`.
   BSP and AP entry paths invoke `enable_sse` (`kernel/src/main.rs:629`,
   `kernel/src/arch/x86_64/smp.rs:319`); an incompatible AP returns before reporting and stays offline.
   `qk_matmul.rs:256` uses the uncached local check, not a different CPU's published Yes.
   Count, veto and decision share one atomic word; report and publish use AcqRel read-modify-write
   with Acquire observation (`:406`). A publisher cannot overwrite a concurrent veto with stale Yes.
   A review-only host check verified incomplete publication stays Undecided, and 128 concurrent
   report(false)/publish interleavings all ended No. The early-use defect is separately recorded in item 1.

## Verification and limits

Read the complete PR diff and the affected dispatch, CPU-init, census, SIMD, conversion, fallback and test code.
Extracted the exact reviewed `qk_matmul.rs` and `q4_k.rs` into a temporary sibling-module host harness and ran:
`rustc --edition=2024 --test -O -A dead_code harness.rs -o tests`, then `./tests --nocapture`.
Compiler: `rustc 1.97.0-nightly (e8e4541ff 2026-04-15)`, repository toolchain `nightly-2026-04-16`.
Host: Intel Core i5-6500T, AVX2 present, AVX-VNNI absent. Harness summary was four tests ok, but one was
the explicitly skipped VNNI matrix suite; the fallback/self-check test exercised the inactive path.
Three additional temporary review checks passed: wrapping-length acceptance, census veto/publication,
and unrestricted false/true switching. Feature-off comparisons compiled without `cfg(test)`, with
`--cfg 'feature="phase9-avx2-matmul"'` and without the VNNI feature, against both revisions.
No production source or tests were changed. No close-gate, QEMU run, or disk reclaim was performed.
