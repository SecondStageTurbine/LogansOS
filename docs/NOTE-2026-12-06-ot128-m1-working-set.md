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
  inside `sys_generate`'s prefill (`kernel/src/arch/x86_64/syscall.rs:4658`). A heap too small for it aborts the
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
- the **batched-prefill buffers** under `phase9-batched-prefill`, `PREFILL_CHUNK` rows of the same;
- **a Qwen3.5 decode's GDN state**: its 18 recurrent and convolution states (18 MiB + 1.27 MiB), allocated
  infallibly per call while the decode state is built, before the KV is leased (the lease is taken last;
  `kernel/src/ai/qwen_inventory.rs:424`-`:425`);
- **an unquantized output projection's copies**: `tensor_to_ops_rhs` holds the raw f32 matrix and a transposed copy
  (`qwen_inventory.rs:1342`-`:1346`). That isn't bounded by the small scratch formula.

**Why the GDN state isn't reserved too, for now.** It exists only on the OT-16 walker's Qwen3.5 path
(`ot16-graph-walker`). M1's models are Qwen2-shaped (the 0.5B on the product image and the 7B target), whose decode
has no GDN state, so reserving it would add lease plumbing for a path M1 doesn't ship. A Qwen3.5 decode still
allocates its 19.3 MiB infallibly per call, with 96.7 MiB of its tier left after the KV reserve. Reserving it goes
in the rung that brings a Qwen3.5 model to the streamed load: the `GdnStateSet` joins the same lease.

So the reserve makes "one decode has its KV" a guarantee. It does not make "admitted means can decode" unconditional:
other heap users can still take the margin, and the items above are still allocated per call. Reserving or bounding
them is a later rung.

The heap tiers keep their headroom for these. The measured heap high water of the 0.5B streamed from NeoFS is
6.4 MB at the end of its load. The high water during generation is measured with the reserve and goes in its PR.

## Do the M1e heap tiers fund the reserve? (the PM's check)

With the streamed load, a tier holds the KV reserve, the per-call scratch listed above, and the rest of the kernel
heap. The weights aren't in it. The reserve sizes come from `2 × layers × kv_heads × head_dim × context × 4`:

| Tier (M1e, streamed) | Shape (layers, KV heads, head dim) | Reserve at 2304 | Left for the rest | At 4096 instead | Left |
|---|---|---|---|---|---|
| 0.5B: 305 MiB | 24, 2, 64 | 54 MiB | 251 MiB | 96 MiB | 209 MiB |
| 1.5B: 732 MiB | 28, 2, 128 | 126 MiB | 606 MiB | 224 MiB | 508 MiB |
| 3B: 814 MiB | 36, 2, 128 | 162 MiB | 652 MiB | 288 MiB | 526 MiB |
| Qwen3.5-0.8B: 332 MiB | today's cache: all 24 layers, 2, 256 | 216 MiB | 96.7 MiB after 19.3 MiB GDN state | 384 MiB | doesn't fit |
| 7B: **no tier of its own** | 28, 4, 128 | 252 MiB | 53 MiB on the 305 MiB tier | 448 MiB | doesn't fit |

**The rest** is the logits (about 0.6 MiB), the per-token activation scratch (well under 1 MiB at the 7B's widths),
the batched-prefill buffers (`PREFILL_CHUNK` = 64 rows of the same, tens of MiB at most) and the rest of the kernel
heap. The 0.5B's whole load from NeoFS peaked at 6.4 MB.

**Verdict:**
- **0.5B, 1.5B and 3B:** M1e's numbers hold at either context, with hundreds of MiB to spare.
- **Qwen3.5-0.8B:** fits at 2304, with less margin (Chad's relay 639 figures). The inventory decode builds KV for
  all 24 layers, not only the 6 attention layers (`qwen_inventory.rs:132` builds it before reading the schedule).
  That is 216 MiB, plus 19.3 MiB of GDN state, leaving 96.7 MiB. A sparse cache for the attention layers alone (54
  MiB) would be a separate change. At 4096 it wouldn't fit, and `sys_generate`'s bound keeps it at 2304.
- **7B: needs a tier.** It has no feature of its own, so the product's real-LM image would give it the 305 MiB tier.
  At 2304 tokens that leaves 53 MiB. Less the 16.2 MiB logits-and-prefill allowance, that is 36.8 MiB before the
  kernel's own use, which is too thin to rely on. At 4096 the reserve alone doesn't fit. The
  proposal is a streamed 7B tier of 512 MiB: the 252 MiB reserve plus 260 MiB of headroom, the 3B's margin
  rounded. It is selected by the 7B image's feature when the Zenbook image is defined, and the Zenbook acceptance run
  records the heap high water against it.
- **In every case:** a tier that can't fund the reserve refuses at admission with `ENOMEM`, before any block is
  claimed. That's the point of preparing it fallibly.

## Tests the code will carry

- **Admission:** a heap too small for the reserve refuses the load with `ENOMEM` and claims no block.
- **Lease and return:** the reserve is leased and returned on success, on an error, and on cancellation (a dropped
  decode).
- **Busy:** a second concurrent decode, and a context over the reserve, are both refused with `EBUSY`.
- **Equivalence:** generation with the reserve gives the same tokens as without it. This is the real 0.5B's oracle
  run, with the feature off and on.
- **Accounting:** the heap use after the load includes the reserve, and doesn't grow by its size during a decode.
