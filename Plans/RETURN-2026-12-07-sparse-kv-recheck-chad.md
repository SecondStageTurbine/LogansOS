<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 693: sparse KV failure-hook recheck (Chad)

**CLOSED — relay-685 FAIL (3).** Reviewed only `claude/ot128-sparse-kv`, `5853bc706..37c75c4d9` (one commit; head `37c75c4d97718c13643cfcce161718ba87e99487`). References below are at that head. Branch-only review; no PR or code changes.

Fetched and read the named relay-636 dispatch. This RETURN uses relay 693's explicit branch/file overrides: `codex/sparse-kv-recheck-chad` and this file. RAG health on `127.0.0.1:8404` returned connection refused; reviewed source directly.

1. **CLOSED — all walker-preparation allocations are hooked.** `try_vec` calls `debug_gdn::alloc_fails` before reserving (`kernel/src/ai/qwen_inventory.rs:773-781`), and `prepare_walker_reserve` passes that same hook, inverted to an allow gate, into the sparse constructor (`:959-970`). The fixture's allocation order is:

   | Point | Allocation | Source |
   | --- | --- | --- |
   | 1 | Attention schedule-index list | `kernel/src/ai/qwen_inventory.rs:950` |
   | 2 | Sparse KV layer list | `kernel/src/ai/forward_logic.rs:650-656` |
   | 3, 4 | Attention layer key, then value | `kernel/src/ai/forward_logic.rs:379-390` |
   | 5 | GDN expected-layer list | `kernel/src/ai/qwen_inventory.rs:821` |
   | 6 | GDN layer list | `kernel/src/ai/qwen_inventory.rs:897` |
   | 7, 8 | First GDN recurrent, then convolution state | `kernel/src/ai/qwen_inventory.rs:849-850` |
   | 9, 10 | Second GDN recurrent, then convolution state | Same loop at `kernel/src/ai/qwen_inventory.rs:898-899` |

   None left between these ten. Each push/resize fits the preceding reserved capacity; empty `Vec::new` and the borrowed gate do not allocate. Schedule entries are read in place (`kernel/src/ai/model_logic.rs:1344-1360`), tensor names are borrowed (`:783-807`), and GDN name lookup uses stack `NameBuf` (`kernel/src/ai/qwen_inventory.rs:2307-2357`), not the adjacent String-producing decode helpers. The shapes closure only scans borrowed metadata (`:971-977`).

   Scope boundary: after walker preparation returns, the owning slot still allocates via `Arc::try_new` (`kernel/src/ai/model.rs:170-179`). It is outside these ten, not an allocation between them, and uses the separate `debug_kv::FAIL_SLOT` hook (`:173-175`), not `debug_gdn`. The ten-point sweep is exhaustive for `prepare_walker_reserve`, not for every allocation made by a whole model load.

2. **CLOSED — refusal leaves no partial reserve or leak.** A false gate returns `ForwardLayerError::OutOfMemory` before reserving. Key/value locals drop on either `?`; failure in a later KV layer drops earlier layers and the owned index list (`kernel/src/ai/forward_logic.rs:379-397,650-660`). Later failures drop the completed KV, temporary expectations, completed GDN layers, and any first GDN buffer (`kernel/src/ai/qwen_inventory.rs:844-859,896-901,965-980`). Nothing publishes the reserve until final success. OOM maps through `GdnReserveError::OutOfMemory` to the model's tensor OOM (`kernel/src/ai/model.rs:149-152`). The harness sweeps 1 through 10 and requires that exact error, a consumed hook, zero heap delta and zero frame delta (`kernel/src/test_harness.rs:15802-15831`); setting 11 requires success with counter 1 remaining (`:15833-15842`). These kernel assertions were inspected, not executed in this review.

3. **CLOSED — other callers retain prior behavior.** `Qwen2KvCacheLayer::try_new` and `Qwen2KvCacheSet::try_new_sparse` delegate with stack, always-true gates (`kernel/src/ai/forward_logic.rs:358-362,629-634`). Validation order, fallible reservations, zero initialization, key-before-value order and error mapping remain the same. Dense `Qwen2KvCacheSet::try_new` still reserves its layer vector and invokes the always-allow layer constructor (`:603-621`); infallible dense `new` is unchanged (`:581-599`). Without the scenario feature the walker also passes true (`kernel/src/ai/qwen_inventory.rs:961-964`). The non-walker dense fallback and `model-stream-load` kill-switch remain unchanged (`kernel/src/ai/model.rs:124,145-168`; per-call dense construction at `kernel/src/ai/qwen_inventory.rs:315-324`).

4. **CLOSED — host gate count matches implementation.** One gate precedes the sparse layer-list reservation, followed by two per layer (`kernel/src/ai/forward_logic.rs:650-658,379-390`): `1 + 2L`. For `[1, 3]`, the host test requires five calls and refuses each of the five positions with `OutOfMemory` (`tools/ai-ops-tests/src/lib.rs:7516-7537`). The supplied index Vec is allocated by the host caller outside this API; walker point 1 covers its equivalent. For the fixture, `1 + (1 + 2*1) + 1 + 1 + 2*2 = 10`.

Validation at the exact reviewed commit in an isolated detached worktree:

- `cargo test -p ai-ops-tests --features phase9-real-quant sparse_kv_looks_layers_up_by_schedule_index` — PASS (1 test).
- `cargo test -p ai-ops-tests --features phase9-real-quant kv_reserve_reset_and_larger_serves_a_shorter_decode_bit_identically` — PASS (1 test).

Docs-only RETURN. No close-gate/QEMU run and no disk reclaim.
