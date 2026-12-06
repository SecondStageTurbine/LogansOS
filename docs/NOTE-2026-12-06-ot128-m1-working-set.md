<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: OT-128 M1, reserving a model's KV cache (revision 2)

**Status:** the design decided by the PM, taking Chad's recommendation from relay 636. This revision corrects
revision 1, which described the wrong KV cache, and says what will be built. The code gets its own review.

## What the code does

The NOTE's r3 rule was "the heap working set is allocated, not just checked." Revision 1 said the KV cache was arena
memory (`GovernedKvCache`, buddy blocks). That cache has no consumer on the generation path. Chad's correction:

- **Inventory generation keeps its KV cache in the heap.** `InventoryDecodeState` holds a `Qwen2KvCacheSet`. Each
  layer's key and value are `Vec<f32>` buffers allocated with `vec![0.0; n]`
  (`kernel/src/ai/forward_logic.rs:337-349`).
- **The allocation is per generate call, and infallible.** `InventoryDecodeState::new(model, max_context)` runs
  inside `sys_generate`'s prefill (`kernel/src/arch/x86_64/syscall.rs:4623`). A heap too small for it aborts the
  kernel instead of returning an error.
- **The size:** `2 × layers × kv_heads × head_dim × context × 4` bytes. At 4096 tokens that's 96 MiB for the 0.5B and
  448 MiB for the 7B shape. `sys_generate`'s largest context is `MAX_GENERATE_PROMPT_TOKENS` +
  `MAX_GENERATE_NEW_TOKENS` = 2048 + 256 = 2304 tokens: 54 MiB for the 0.5B and 252 MiB for the 7B.

So r3's concern holds, in the heap: two loads, or a load and a decode, can each count on the same heap space, and
the loser aborts the kernel.

## The design: a KV reserve owned by the model, leased to one decode

The ownership is revision 1's Option A. It's built the smaller way: the cache stays in the heap as it is today, and
nothing is added to the frame allocator's claim transaction.

- **Prepared before the weight claim, fallibly.** Once the tables are validated, the load knows the model's config.
  It builds a `Qwen2KvCacheSet` for the reserve context (2304 tokens) with fallible allocation (`try_reserve_exact`,
  then a zero fill). A heap that can't hold it refuses the load with `ENOMEM` before any block is claimed. The claim
  hold is unchanged: no allocation in it, and the same bound.
- **Dropped with a failed load.** If the weight claim, a read, the commit check or the model build fails, the reserve
  is dropped with the rest of the load's state.
- **Owned by the `Model`**, in a per-model lock (`SwitchMutex<Option<Qwen2KvCacheSet>>`), taken outside every global
  lock.
- **Leased to one decode.** `InventoryDecodeState` takes the reserve when its `max_context` fits it, and resets each
  layer's `used_len` to 0. The bytes are overwritten before they're read: attention reads only positions below
  `used_len`.
  - The state returns the reserve when it's dropped: on completion, on an error, and on cancellation (a decode state
    dropped mid-run, as a killed caller's unwind drops it).
  - **A second concurrent decode is refused** with `EBUSY` while the reserve is leased.
  - **So is a context larger than the reserve.** Neither is silently given an unreserved allocation.
- **Kill-switch:** without `model-stream-load` there is no reserve, and the decode state allocates per call as today.
  The off path is unchanged.
- **Where it applies:** every model built under the feature that has a config, whatever its source. That covers the
  streamed load, the whole-file load and the boot module, so generation behaves the same wherever the model came
  from. A model with no config (the graph route) runs no inventory decode and has no reserve.

## What the reserve does not cover

These are still allocated per call from the heap, and stay infallible unless a later rung changes them:

- the **logits** vector: `vocab × 4` bytes, about 0.6 MiB for a 152K vocabulary, per step that wants logits;
- the **activation scratch** of each layer's forward (hidden, q/k/v, FFN intermediate), sized by the model's widths,
  per token;
- the **prompt and context copies** in the syscall path, bounded by `MAX_GENERATE_PROMPT_TOKENS`;
- the **batched-prefill buffers** under `phase9-batched-prefill`, `PREFILL_CHUNK` rows of the same.

The heap tiers keep their headroom for these. The measured heap high water of the 0.5B streamed from NeoFS is
6.4 MB at the end of its load. The high water during generation is measured with the reserve and goes in its PR.

## Tests the code will carry

- **Admission:** a heap too small for the reserve refuses the load with `ENOMEM` and claims no block.
- **Lease and return:** the reserve is leased and returned on success, on an error, and on cancellation (a dropped
  decode).
- **Busy:** a second concurrent decode, and a context over the reserve, are both refused with `EBUSY`.
- **Equivalence:** generation with the reserve gives the same tokens as without it. This is the real 0.5B's oracle
  run, with the feature off and on.
- **Accounting:** the heap use after the load includes the reserve, and doesn't grow by its size during a decode.
