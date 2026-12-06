<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 598, C2 narrow re-check (Atlas)

Reviewed `claude/ot128-c2-batched-prefill` at
`a5f579f7c9c3685a9fbe80b4c4c01ade2a407f5a`, fix range
`e38dec36..a5f579f7`, against relay 585 FAILs 1 and 4 in
`Plans/DISPATCH-2026-12-06-relays-565-567-pr182-pr183.md`.
Return branch: `codex/c2-recheck-atlas`. No other review items reopened.

**Verdict: PASS — both prior FAILs CLOSED.** File:line references below are
at the reviewed head.

1. **Item 1 — CLOSED / PASS.** The host oracle adds `prompt=[1], context=1`
   and the ten-token prompt `[3,8,198,40,77,5,301,9,0,511], context=10`,
   both with chunk 64 (`tools/ai-ops-tests/src/lib.rs:9109`). Its independent
   reference uses `prefill_last_logits` over `DecodeCursor::step`; the candidate
   uses `DecodeCursor::prefill`. It requires nonempty logits equal by
   `f32::to_bits`, both cursors at the context bound, exactly one batch call,
   and every layer's active K and V equal by bits
   (`tools/ai-ops-tests/src/lib.rs:9114`, `:9123`, `:9054`). The host fixture has
   two layers (`tools/ai-ops-tests/src/lib.rs:8886`).

   The QEMU oracle now adds the same two edge shapes with chunk 64
   (`kernel/src/test_harness.rs:10491`). Its prompt formula starts with token 1;
   with the fixture's vocab 16 and default context 4096, its full prompt is
   `[1,6,11,0,5,10,15,4,9,14]`, length 10
   (`kernel/src/test_harness.rs:10401`, `:10410`;
   `tools/neomc/src/fixtures.rs:60`; `kernel/src/ai/model_logic.rs:45`, `:521`).
   Thus the edge contexts are exactly 1 and 10. Each reference runs token steps
   on a fresh state; each candidate runs `prefill_chunked` on another fresh
   state (`kernel/src/test_harness.rs:10493`). The test requires one actual
   batched chunk, nonempty reference logits and bit-identical logits, then
   `kv_bytes_equal` (`kernel/src/test_harness.rs:10521`, `:10524`, `:10527`).
   That comparator checks positions, layer counts, used lengths, and every
   active K/V float's bits in every layer
   (`kernel/src/ai/qwen_inventory.rs:264`). These assertions cover both missing
   edges without falling back to the token path.

2. **Item 4 — CLOSED / PASS.** Production `InventoryForward::layers_batch`
   now evaluates `tokens.len().checked_mul(hidden_size)` and returns
   `InferenceError::InvalidInput` on overflow before `Vec::with_capacity`
   (`kernel/src/ai/qwen_inventory.rs:384`, `:387`, `:391`). The original
   counterexample, 64 tokens with `hidden_size > usize::MAX / 64`, therefore
   returns an error before that allocation. The existing production chunk
   bound remains 64 (`kernel/src/ai/decode_logic.rs:44`). The cursor checks
   `position.checked_add(prompt.len())` against the context, and oversized
   prompts take token steps ending in an explicit full-context error rather
   than a successful truncation (`kernel/src/ai/decode_logic.rs:97`, `:131`).
   The host over-context regression still checks `Err("full")`, equal partial
   positions/caches, and zero batch calls
   (`tools/ai-ops-tests/src/lib.rs:9136`).

Validation: inspected the complete three-file fix and its surrounding reference,
cache-comparison and allocation code. `git diff --check e38dec36..a5f579f7`
passed. At the reviewed head,
`cargo test -p ai-ops-tests --features phase9-batched-prefill,phase9-real-quant batched_prefill_cursor_matches_token_at_a_time -- --nocapture`
passed: **1 test, 0 failures**, 30.27 seconds. An initial invocation without
`phase9-real-quant` selected zero tests; it is not counted as validation.
QEMU assertions were reviewed
in source; QEMU was not run, so this RETURN does not claim a fresh QEMU pass.
The local RAG health endpoint refused the connection; files were read directly.
No close-gate run or disk reclaim; the committed change is this RETURN only.
