<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: OT-128 M1, reserving a model's working set (design question)

**Status:** for the PM's decision. The open M1 item is NOTE r3's "the heap working set is allocated, not just
checked." While designing it I found that its premise doesn't match the code, so this note states what the code
does, then gives two ways to meet r3's intent and recommends one.

## What r3 assumed, and what the code does

r3 said: at admission, the load allocates the KV cache and its fixed buffers fallibly from the heap and holds them in
the decode state, so two loads can't both count on the same heap space. `working_bytes` sizes them (448 MiB of KV for
Qwen2.5-7B at 4096 tokens).

The code does something else:

- **The KV cache is not heap memory.** `GovernedKvCache::new` (`kernel/src/ai/kv_cache.rs:60`) allocates two arena
  tensors per layer through `Tensor::allocate_writable_on`. That is `HostTensorStorage::allocate_zeroed`, a
  power-of-two buddy block, the same allocator that holds the weights.
- **It isn't created at load.** `InventoryDecodeState::new(model, max_context)` runs per generate call
  (`syscall.rs:4623`), with `max_context = prompt.len() + max_new` (`syscall.rs:4713`). It's dropped when the call
  ends, and every allocation in it is already fallible (`ENOMEM`).
- **Very little of the decode working set is heap.** The logits Vec, the layer scratch and the vocabulary are heap.
  The 0.5B loaded from NeoFS with the streamed load ends at `heap_used=2,891,048` on a 305 MiB heap. The heap high
  water during generation is measured by the census and goes in the PR with the floor values.

So the r3 goal moves from the heap to the frame allocator. The question is whether a model that's admitted is
guaranteed the frames to run, or only told it fits when it's admitted.

## Option A: reserve the KV with the weights (recommended)

The load adds the KV tensors' blocks to the same claim transaction as the weights: `2 × layers` plans of the KV
shape at the product's context (`working_bytes`'s shape). The weights and their KV are admitted, or refused,
together.

- The claimed KV blocks are held in the `Model` as a `KvReserve` (a `SwitchMutex<Option<…>>`).
- `InventoryDecodeState::new` takes the reserve when `max_context` fits it, and gives it back on drop. That makes the
  generate call allocation-free for KV.
- A request larger than the reserve, or a second concurrent decode, allocates per call as today (fallible).
- **What it guarantees:** an admitted model can always run one decode at the product's context. Two loads can't both
  count on the same frames, which is the claim transaction's existing property.
- **Cost:** the KV stays resident while the model is loaded, about 448 MiB for the 7B at 4096 tokens. Arthur keeps
  one model loaded to talk, so this is the working set anyway.
- **Pitfalls:** the same as M1b (one hold, allocation-free, released after the lock). The reserve's hand-off is a
  per-model `SwitchMutex` taken outside `FRAME_ALLOC`. No new mappings.
- **Kill-switch:** without `model-stream-load` there is no reserve and decode allocates as today.

## Option B: check at admission, allocate per call

Admission adds the KV demand to the floor check: the claim must leave room for the KV blocks at the product's
context as well as the eviction floor. Generate keeps allocating per call.

- Simpler. It changes nothing in the decode path.
- **What it doesn't guarantee:** anything allocated between the load and the first generate can take the KV's room.
  The generate call then fails cleanly with `ENOMEM`, but the model can't talk. That is the "two loads count on the
  same space" gap r3 wanted closed, moved to the frame allocator.

## Recommendation

Option A. It turns "the model was admitted" into "the model can run". That's what M1's acceptance means on the
Zenbook, where Arthur loads one large model and talks. Option B is a valid smaller step if the PM wants the M1 PR
smaller, with A as a follow-up rung.

Either way, `working_bytes` stays the sizing rule and is rechecked against the code's KV shape:
`2 × layers × kv_heads × head_dim × context × 4` bytes, rounded per tensor to its exact block. With the exact block,
the 7B's 448 MiB costs 448 MiB, not the next power of two.
