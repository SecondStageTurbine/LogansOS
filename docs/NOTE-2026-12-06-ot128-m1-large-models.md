<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: OT-128 M1, models larger than 2 GiB (revision 2)

Revision 2 answers Jarvis's design read (relay 608, `Plans/RETURN-2026-12-06-m1-design-jarvis.md`). His review
of revision 1 (`5ad07ec9`) showed the mapped-region design needed a lifetime, publication and shootdown protocol it
didn't have. Reading the code he cited changed the design: **M1 needs no mapped region at all.**

## What blocks a large model today

The weights are not kept in the heap. `Model::from_neom_bytes` copies each weight into its own buddy block
(`HostTensorStorage::allocate_from_bytes`, `kernel/src/ai/tensor.rs:446`). The heap holds only the **staging copy**
of the whole file that `read_model_file` builds (`kernel/src/arch/x86_64/syscall.rs:3611`). So:

1. **The staging copy.** It is why the heap tiers exist (`kernel/src/mm/heap_policy.rs`: the 0.5B tier is 639 MiB of
   staging plus 305 MiB of headroom). The heap is mapped and committed at boot, so every machine pays for the
   largest model's file whether it loads one or not.
2. **One block per tensor, rounded to a power of two.** `allocate_from_bytes` takes `order_for_len(len)`, the smallest
   power-of-two block that holds the tensor. A tensor just over a power of two costs nearly twice its size.
3. **No tensor above 256 MiB.** `MAX_ORDER` is 16 under `real-lm` (`kernel/src/mm/frame.rs:64`): the largest block
   is 65,536 frames. Qwen2.5-7B's two vocabulary matrices at Q8_0 are 152,064 x 3,584 values at 34 bytes per 32 =
   **579,059,712 bytes each**, which need an order-18 (1 GiB) block. They can't load at all today, whatever the
   file cap.
4. **The format cap**, `NEOM_MAX_FILE_SIZE` = 2 GiB (`kernel/src/ai/model_logic.rs:38`).

## The design: stream each tensor into its own exact block

- **M1a, exact blocks.** A new allocator call, `allocate_exact(frames)`: take one block of
  `order_for_frames(frames)` and, **under the same hold of the allocator lock**, return its unused tail as aligned
  buddy blocks. A tensor then costs its own frames, rounded to a page. `MAX_ORDER` becomes 18 (1 GiB) under the
  feature. The tail split is the pure `model_region_logic::exact_block`, tested for alignment, disjointness and
  exact coverage. The block stays physically contiguous, so the forward pass's `&[u8]` views (through the HHDM) are
  unchanged.
- **M1b, admission is one transaction that claims every block.** After the header and tables are read and
  validated (below), the loader knows every tensor's length. One function in `mm::frame` then does all of this
  under one hold of `FRAME_ALLOC`:
  - computes each tensor's exact block;
  - checks that free frames minus the claim stays at or above the **floor**;
  - pops every block, largest first, returning each tail;
  - on any failure (fragmentation, an order with no free block) pushes back everything it took, so the allocator
    is unchanged.

  Every allocation in the kernel takes the same lock, so no ordinary allocation can interleave, and two loads are
  serialized at that lock (point 2). Nothing else happens inside the hold: no I/O, no mapping, no page-table
  allocation, no reclaim, no shootdown, no logging, no drop that frees through another path (CP-1/2/3, CP-60, CP-64).
  The transaction's length is bounded by the tensor count (≤ `NEOM_MAX_TENSORS` = 4096). The pure model is
  `model_region_logic::Pool::take_all`. Its host tests use Jarvis's reserve input: 256 MiB + 4 KiB costs 65,537
  frames, leaving 65,536 free.
- **The floor, defined (point 1).** It is in frames and is a named constant, not "I-2" (that was a mislabel: I-2 is
  disabled-policy equivalence). It is what must stay free for everything a load doesn't own:
  - page tables and tensor allocations by other code;
  - **eviction's worst case**, because eviction allocates the host copy before freeing the device copy
    (`kernel/src/ai/evict.rs:225`). That case is one accelerator-resident tensor at its maximum size, bounded by the
    accelerator arena;
  - a fixed margin for drivers.

  The value and its derivation go in the PR, measured on a booted product image. The heap is a separate,
  already-committed pool: the KV cache, logits and prefill activations live there, and `working_bytes` (pure, tested
  against Qwen2.5-7B's shape: 448 MiB of KV at 4096 tokens) is checked against the heap's free space at admission. A
  model whose working set doesn't fit the heap is refused there, before any block is claimed.
- **M1c, the reads, outside every lock.** The claimed blocks are owned by the load. They are filled with bounded
  `read_at_offset` calls, each length checked against the block. Interrupts stay enabled and the work runs on the
  loader's own thread. A failure at any point (early EOF, an oversize read count, a stale file) frees every claimed
  block, outside any global lock. The rollback drops only plain storage, so no shootdown and no wait (CP-91, CP-111).
- **The file's length and version (point 3).** `OpenFile` gains `len_snapshot() -> Result<(u64, Option<u32>), VfsError>`.
  It calls the existing `validate_snapshot` (rights and type already checked at open; a stale handle is refused as
  today), then the inode's `byte_len()`.
  - **An unknown length is an error**, never zero and never "use the header".
  - The load records `(len, generation)` once, before the header read, and every size decision uses that length:
    the header's `total_size` must equal it, and every table range must lie inside it.
  - **The commit point:** after the last tensor read, `validate_snapshot` runs again and must return the same
    generation, and a one-byte read at `len` must return EOF. Otherwise the load is refused and rolled back, so a
    file truncated or appended to mid-load is never published.
  - The pinned-NeoFS check and recheck at `syscall.rs:3735`/`:3755` stay as they are.
  - The header and tables (not the weights) are read into the heap, bounded by a fixed table cap.
  - A source with no stable length or generation keeps today's streaming path and its fixed ceiling.
- **Ownership and lifetime: unchanged.** There is no region object. Each tensor owns its exact block as today; the
  arena, dedup, minted Arcs and migration all see an ordinary `HostTensorStorage`. Its `Drop` frees the head and
  nothing else, since the tail was returned at allocation; the storage records its exact frame count so it frees
  exactly what it holds. Jarvis's lifetime input (mint a weight, drop the model, read the tensor) behaves as today,
  because the tensor pins its own block.
- **No new mappings.** Weights are read through the HHDM like every buddy block today. No kernel VA window, no PML4
  publication, no shootdown, no `Pmap` change. CP-4, CP-5 and CP-8 are not touched, and the boot-module path
  (CP-62) is not changed: it keeps its own source and lease.
- **M1d, the format cap, under the switch (point 4).** `effective_neom_cap()` returns today's 2 GiB with the feature
  off, and a bound no real model reaches with it on. Every check uses it: `validate_neom`, `neom_total_size_hint`, the
  streaming reader and the six test-harness loaders, which move to one helper. With the feature off, the header Jarvis
  gave (`total_size = 2 GiB + 4096`) is still refused.
- **M1e, the heap tiers, under the switch.** With no staging copy, a model tier needs only its working set. The
  shrink is gated by the same feature. With it off, `heap_size_bytes_for_source` returns today's values for every
  source and tier, and a host test asserts that equality for every combination.

**The kill-switch** is the feature `model-stream-load`. Off: today's loader, cap, `MAX_ORDER` 16, `order_for_len`
blocks and heap tiers, bit for bit. Evidence: the cap boundary test above, the heap-policy equality test, and a QEMU
run where the 0.5B's logits match with the feature on and off.

## Tests and gate

- **Host:** exact-block tails (`exact_block`), the all-or-nothing transaction with Jarvis's reserve input,
  fragmentation and over-floor refusals leaving the pool unchanged, the 7B vocabulary matrix needing order 18, the
  working set, the cap boundary with the feature off and on, and heap-policy equality.
- **QEMU, `model_stream_load`** (point 6, rewritten for a streamed load):
  - A synthetic `.neom` with several tensors, one larger than 256 MiB (so it needs an order-17 exact block), one just
    over a power of two, and some tiny ones. Every byte is a function of (tensor, offset) computed independently of
    the loader, so any misplaced page shows.
  - After the load, every byte of every tensor is compared with the generator (all of them, not samples), and each
    tensor's frame count must equal its exact size.
  - `frames_in_use` returns to its baseline after the model is dropped.
  - Refusals leave the baseline unchanged: over the floor, a forced fragmentation, an injected read failure halfway,
    and a file truncated through a second handle mid-load (the commit check).
  - A control build with an off-by-one-page read offset must fail the byte comparison.
- **The concurrency discriminator (point 2):** a test feature pauses one load after its header read, runs a second
  load and an ordinary tensor allocation during the pause, then resumes. The admitted claims plus the floor never
  exceed the free frames, and a refused load leaves no frames, tensors or model. A control that checks the budget
  outside the lock and claims later must fail it.
- **Acceptance (Zenbook, 32 GB):** load a 7B Q8_0 `.neom` from the stick and run M0's parity prompts. That's the
  milestone, not the merge bar.
- **Review:** it changes the frame allocator, so it is full-alone, with the memory-core reviewer (GPT-6.1-Sol, high).
- **Pitfall rows:**

  | Class | This change | Discriminator |
  |---|---|---|
  | CP-1/2/3 (lock order, waits under IRQ-safe locks) | **Guards:** the transaction holds only `FRAME_ALLOC`, takes no other lock and waits on nothing | the concurrency test; review of the transaction body |
  | CP-60 (diagnostics inside the allocator lock) | **Guards:** no logging or panic path inside the hold; failures return a value | review |
  | CP-64/74 (long masked sections, long syscall work) | **Guards:** the hold is bounded by the tensor count; reads run unmasked on the loader thread | the QEMU scenario's 300 MiB tensor |
  | CP-91/111 (a last drop under a global lock) | **Guards:** rollback and model drop free plain storage only, outside global locks | the refusal cases |
  | CP-4/5/8 (shootdown targets, freed page tables, readiness) | **N-A:** no new mappings | — |
  | CP-62 (boot-owned memory) | **N-A:** the boot-module path is unchanged | the existing boot-module scenarios |

## Order

M1a and M1b together (the exact block and the transaction, with the concurrency discriminator), then M1c (the
streamed reads and the length/version contract), then M1d and M1e. M0's larger-model parity runs follow on the host
harness, which needs only M1d's cap.
