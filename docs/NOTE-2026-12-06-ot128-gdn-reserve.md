<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: OT-128, reserving a Qwen3.5 decode's GDN state (design for a later rung)

**Status:** accepted (relay 658) and built on `claude/ot128-gdn-reserve`, with relay 658's build checks; the
`gdn_reserve` scenario carries the tests below. The sparse KV is built on `claude/ot128-sparse-kv`, as its own commit on top. The M1
KV-reserve NOTE (`docs/NOTE-2026-12-06-ot128-m1-working-set.md`, r2) explains why M1 left this out.

## What is allocated today

A Qwen3.5 decode (`ot16-graph-walker`) builds a `GdnStateSet` in `InventoryDecodeState::new`
(`kernel/src/ai/qwen_inventory.rs:151`-`:170`), before the KV lease. Each gated-delta-net layer gets a
`GdnLayerCache` (`:470`-`:485`), holding two buffers allocated with `vec![0.0; n]`. Both allocations are infallible:
- the recurrent state: `num_v_heads × head_k_dim × head_v_dim` floats (`ops/gdn.rs:422`);
- the convolution state: `conv_dim × (conv_kernel_size - 1)` floats (`ops/gdn.rs:426`).

For Qwen3.5-0.8B that's 18 layers: 18 MiB of recurrent state plus 1.27 MiB of convolution state, 19.3 MiB per call.
A heap that can't hold it aborts the kernel, the same failure the KV reserve removed for the KV cache.

## The design

**The reserve becomes the whole decode working set.** The slot changes from
`Option<Qwen2KvCacheSet>` to `Option<DecodeReserve>`, where `DecodeReserve` holds the KV set and an optional
`GdnStateSet`. A Qwen2 model's reserve has no GDN part, so its size and behaviour don't change.

- **Prepared at load, fallibly, from the tables.** `prepare_kv_reserve_from_tables` already finds the config from
  names and shapes. Each GDN layer's config comes from the shapes of its `in_proj_qkv`, `in_proj_z` and `in_proj_b`
  weights (as `gdn_config_for_entry` reads them from the built model today), so it can be read from the tables too,
  before any block is claimed. Each buffer uses `try_reserve_exact`, then a zero fill. A heap too small for the KV
  reserve plus the GDN state refuses the load with `ENOMEM`, as today.
- **Leased with the KV, in the same take.** One lock, one `take()`, last in `new()`, so the relay 641 ordering
  holds: nothing after the take can fail. The `GdnStateSet::new` call before the lease goes away when a reserve is
  present; a model without one builds per call as today.
- **The reset must zero the state.** The KV reset only sets `used_len = 0`, because attention never reads past it. The
  GDN recurrence reads its previous state from the first step, so a leased `GdnStateSet` must be zero-filled, with
  `steps` and `cross_token_state_carried` cleared, before the decode runs. That's a 19.3 MiB memset per decode for the
  0.8B, done after the take and before `Ok(Self)`. It can't fail, so the ordering still holds.
- **`fits` checks the GDN layout too:** the same layer indices, config refs and buffer sizes. A mismatch is `Busy`,
  never a silent per-call allocation, like a context over the KV reserve.
- **Returned by the same `Drop`.** The decode state hands back the KV set and the GDN set together.
- **Kill-switch:** unchanged. Without `model-stream-load` there is no reserve, and both are allocated per call.

**Fold in the sparse KV at the same time (recommended).** Today the inventory decode builds KV for all 24 layers of
the 0.8B, though only its 6 attention layers use it (216 MiB instead of 54 MiB at 2304 tokens). The reserve's shape
changes in this rung anyway, so building KV only for the attention layers here saves 162 MiB of the 332 MiB tier.
`fits` and the per-layer lookups then key on the attention layer's index. If it turns out larger than this rung
should carry, it's its own change; the GDN reserve doesn't depend on it.

## Concurrency

No new lock and no new cross-CPU path: the GDN set rides in the existing per-model `SwitchMutex`, taken outside every
global lock, as the KV set is. The pitfall-bank consultation for the build re-checks the lease-last ordering (the
relay 641 F1 class: a resource taken before a fallible step is lost on that step's error).

## Tests the build carries

- **Equivalence:** a Qwen3.5 fixture decodes the same tokens with the feature off and on.
- **The reset:** two decodes in a row on one model give the same tokens. Without the zero fill, the second would start
  from the first's final state and diverge.
- **Admission:** a heap with room for the KV reserve but not the GDN state refuses the load with `ENOMEM` and claims
  no block.
- **Lease and return:** on success, on an error (the `FAIL_SETUP` cell) and on a dropped decode; a second decode is
  `Busy`.
- **Accounting:** the heap doesn't grow by the GDN state's size during a decode.
