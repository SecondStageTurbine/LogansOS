# RETURN 685: OT-128 sparse KV review (Chad)

Reviewed `claude/ot128-sparse-kv`, `a0ae431f2..5853bc706` (one commit), on the rebased GDN reserve. Branch-only review; no PR.

## Checks

1. **PASS — sparse lookup uses schedule identity.** `Qwen2KvCacheSet::layer_mut` binary-searches `layer_ids` and returns `Shape` when the schedule index is absent; sparse construction rejects empty, unordered, or duplicate ids. See `kernel/src/ai/forward_logic.rs:611-626,684-692`. The host test exercises indices `[1, 3]` and refused indices `0`, `2`, and `4` in `tools/ai-ops-tests/src/lib.rs:7461-7514`.

2. **PASS — exact, allocation-free fit checks.** `fits_layers` compares the full held-index iterator and checks config/context without allocating; `fits(n)` delegates to `fits_layers(0..n)`. See `kernel/src/ai/forward_logic.rs:635-662`. The host test covers exact, shorter, longer, and dense matches at `tools/ai-ops-tests/src/lib.rs:7498-7510`.

3. **FAIL — not every reserve allocation is hooked.** `prepare_walker_reserve` scans every schedule entry before allocating, and its seven `debug_gdn` failure points are tested for clean refusal in `kernel/src/ai/qwen_inventory.rs:942-971` and `kernel/src/test_harness.rs:15810-15840`. However, `try_new_sparse`'s layer-vector reservation and each KV layer's key/value reservations are fallible but do not call the failure hook (`kernel/src/ai/forward_logic.rs:619-626,366-379`). For the one-attention-layer fixture, that leaves the sparse layer vector and both KV buffers outside the seven injected failure cases. The `?` paths drop partially built values, but the requested exhaustive injected-failure evidence is missing.

4. **PASS — lease matching and dense kill-switch.** With the walker, the lease checks the schedule's `Qwen2AttentionFFN` indices; without it, it checks `0..layer_count` (`kernel/src/ai/qwen_inventory.rs:155-180`). Non-walker reserve construction still calls dense `try_new(cfg.layer_count, ...)`, and the per-call path remains dense (`kernel/src/ai/model.rs:157-168`; `kernel/src/ai/qwen_inventory.rs:303-320`).

5. **PASS — equivalence and positional-lookup guard are present.** The `gdn_reserve` scenario compares tokens and every prompt/decode logits vector between the reserve and dense per-call paths (`kernel/src/test_harness.rs:15921-15944`); it also asserts the fixture holds only schedule index 0 (`15856-15864`). Since the QEMU fixture's sole attention layer is index 0, the host `[1, 3]` case is the index-vs-position guard. I ran `cargo test -p ai-ops-tests --features phase9-real-quant sparse_kv_looks_layers_up_by_schedule_index` successfully. In the isolated review worktree, changing lookup to positional `layers.get_mut(idx)` made that test fail at “layer 0 isn't held,” as expected. The QEMU scenario source contains the dense-path equivalence assertion; I did not run the QEMU fixture.

## Verdict

**FAIL overall:** check 3's failure-hook coverage is incomplete for the new sparse KV allocations. The other requested checks pass.
