<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay #596 — C1 second narrow re-check (Jarvis)

Dispatch: `Plans/DISPATCH-2026-12-06-relays-565-567-pr182-pr183.md`, relay 584 item 3,
as narrowed by relay 596. RETURN branch: `codex/c1-recheck2-jarvis`.
Reviewed branch: `claude/ot128-c1-vnni-rebased`.
Reviewed head: `908683bf2d05113a4edaabfd64af0e60e0df064c`.
Review range: `8bdce158..908683bf` (one file). Date: 2026-12-06.

**CLOSED — relay-584 item 3's public result-injection bypass is fixed.**
All source references below are to `kernel/src/ai/ops/qk_matmul.rs` at the reviewed head.

1. **PASS — switch state and recording are private to `qk_matmul`.**
   `VnniSwitch` at `kernel/src/ai/ops/qk_matmul.rs:240`, `record_check` at
   `kernel/src/ai/ops/qk_matmul.rs:280`, and `Q8_0_VNNI_SWITCH` at
   `kernel/src/ai/ops/qk_matmul.rs:298` have no public or restricted-public visibility.
   Methods and fields are private too. A production-cfg sibling-module attempt to
   call `crate::qk_matmul::Q8_0_VNNI_SWITCH.record_check(true)` now fails compilation
   with E0603 (private static) and E0624 (private method). The public operator API
   at `kernel/src/ai/ops/qk_matmul.rs:303` changes only the enable flag, not check state.

2. **PASS — only the self-check records the production switch's result.**
   Exact-symbol search across `kernel/src` found one production `record_check`
   caller: `kernel/src/ai/ops/qk_matmul.rs:385`, which passes the actual private
   comparison's result. That comparison is private at
   `kernel/src/ai/ops/qk_matmul.rs:393`, with direct tiled execution at
   `kernel/src/ai/ops/qk_matmul.rs:443`. Other record calls are child-module unit
   tests on local switch instances. Initial Unchecked state at
   `kernel/src/ai/ops/qk_matmul.rs:257`, Passed-only usability at
   `kernel/src/ai/ops/qk_matmul.rs:270`, and the permanent failure latch at
   `kernel/src/ai/ops/qk_matmul.rs:283` through the Failed store at line 290 remain
   intact. Neither re-enabling nor recording a later pass revives Failed.

3. **PASS — `c1_switch_stays_private` guards this change.**
   The test at `kernel/src/ai/ops/qk_matmul.rs:1869` passes on the reviewed source.
   Independently changing each of the struct, static, and recorder to `pub` in
   temporary copies makes it fail with exit 101 at
   `kernel/src/ai/ops/qk_matmul.rs:1881`. It also bans the listed `pub(crate)`
   forms and `pub(super) fn record_check`, and requires the private declaration
   spellings at lines 1884–1886. This is a source-text guard, not a Rust visibility
   parser; the compiler rejection above independently confirms current privacy.

4. **PASS — the fourth original test is labelled coverage.**
   `kernel/src/ai/ops/qk_matmul.rs:1945` explicitly says “Coverage, not a regression
   test” and explains the AVX-VNNI requirement and skip. This corrects the earlier
   four-regression-test claim; it does not establish SIMD execution on this host.

Verification: extracted the exact reviewed `qk_matmul.rs` and `q4_k.rs` into
sibling modules outside the repository. Built with
`rustc +nightly-2026-04-16 --edition=2024 --test -O -A dead_code harness.rs`
and ran the `c1_` filter with `--nocapture`: 9 reported passed, including two
explicit no-AVX-VNNI skips (all-model-shapes and additional-rows coverage), so
seven tests executed. All three privacy mutations compiled and were rejected by
the guard. The sibling bypass was compiled without `cfg(test)`, with both
`phase9-avx2-matmul` and `phase9-vnni-matmul` enabled, and rejected as above.
Compiler: `rustc 1.97.0-nightly (e8e4541ff 2026-04-15)`.

RAG health on port 8404 returned connection refused; used direct reads and exact
symbol searches. This closes only the requested narrow finding and confirms the
coverage label; it does not repeat the full C1 review or claim hardware SIMD or
boot mismatch-injection execution. Docs-only RETURN; no close-gate run, QEMU run,
or disk reclaim. Temporary harnesses and mutations stayed outside the repository.
