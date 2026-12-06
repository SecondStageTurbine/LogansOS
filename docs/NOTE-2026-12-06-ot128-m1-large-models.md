<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: OT-128 M1, models larger than 2 GiB (revision 4)

Revision 4 answers Jarvis's third read (relay 610, `Plans/RETURN-2026-12-06-m1-design-recheck2-jarvis.md`), which
closed everything except two narrow items, marked **(r4)**: the floor-breach cleanup (F1) and the concurrency test's
funding (F2).

Revision 3 answered Jarvis's re-read (relay 609, `Plans/RETURN-2026-12-06-m1-design-recheck-jarvis.md`). It closed
the file length and version, the kill-switch, the pitfall classes, the QEMU gate and the atomic-claim rule. Three items
were left open: the floor's shape and the transaction's preparation, the concurrency control's barrier, and what raising
`MAX_ORDER` touches. Their answers are marked **(r3)** below.

Revision 2 answered Jarvis's design read (relay 608, `Plans/RETURN-2026-12-06-m1-design-jarvis.md`). His review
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
  feature; off, it stays exactly as today: 16 with `real-lm`, 14 without. The tail split is the pure `model_region_logic::exact_block`, tested for alignment, disjointness and
  exact coverage. The block stays physically contiguous, so the forward pass's `&[u8]` views (through the HHDM) are
  unchanged.
- **(r3) M1a', what raising `MAX_ORDER` touches.** Each item is under the switch and has its own test.
  - **The bootstrap trim.** `Zone::from_memmap` aligns the primary zone's *owned* start up to a max block
    (`kernel/src/mm/frame.rs:142`). At order 18 a 256-768 MiB span would round past its end and assert, and larger spans
    would lose up to 1 GiB. The primary zone takes the admitted zones' approach instead:
    - its arithmetic base is aligned **down** (`module_reclaim_logic::zone_base`), and its owned start stays the span's
      page-aligned start;
    - the span is tiled with `module_reclaim_logic::Blocks`, so only owned pages are ever pushed, and the coalescer
      merges only what it finds on a free list.

    A host test feeds the layout unaligned spans, spans under 1 GiB and Jarvis's `[0x10000000, 0x30000000)`: no
    assert, no page lost, every pushed block inside the span.
  - **Exact free.** `HostTensorStorage` records its exact frame count and, on drop, frees its retained prefix as
    aligned blocks (`ExactBlock::prefix`), never the whole original order: the tail was already returned, and freeing
    it again would double-own it. A host test covers Jarvis's 3-pages-of-order-2 case. The QEMU scenario also adds a
    **live sentinel** allocated from a returned tail; it frees the head (by drop and by rollback) and checks the counters
    are conserved and the sentinel is untouched. After freeing the sentinel it checks full coalescing back to the
    original block, at orders 17 and 18, in the primary zone and in an admitted zone, including a tail that touches a
    zone boundary.
  - **The public tensor ABI stays fixed.** `MAX_TENSOR_BYTES` (`kernel/src/arch/x86_64/syscall.rs:1834`) moves off
    `MAX_ORDER` to a constant pinned at today's value (`1 << LEGACY_MAX_ORDER` pages, 16 with `real-lm`). The
    tensor-create and tensor-write copy limit, and its heap staging, are unchanged; a 256 MiB + 4 KiB descriptor is
    still `EINVAL`. Only the model loader allocates above it.
  - **Other block users keep their bounds.** DMA buffer allocation (`kernel/src/drivers/block/dma.rs`) and the
    DMA/graphics arenas refuse orders above `LEGACY_MAX_ORDER`, so no DMA path gains a 262,144-page free loop under the
    lock. IOMMU tables stay order 0.
  - **The gates.** The real-model gate that requires `order == 16` (`kernel/src/test_harness.rs:46269`) expects the
    effective `MAX_ORDER` instead; its allocate/free/coalesce assertions stay. A non-skipping order-18
    split/free/coalesce/accounting case is added under the switch, with QEMU RAM provisioned for it
    (`buddy_max_order` treats OOM as a skip, so it can't be that proof).
  - **A 1 GiB block must still exist.** Returning tails saves capacity, not contiguity: the first allocation still
    needs one free order-18 block. Admission refuses with `Fragmented` when there's none. The Zenbook acceptance run
    records whether one survives boot. If one doesn't on real hardware, the fallback is to split the two vocabulary
    matrices into row halves (each under 512 MiB, order 17), with the lm_head and embedding lookups made row-chunked.
    That fallback is recorded now so it isn't invented under fire.
- **M1b, admission is one transaction that claims every block.** After the header and tables are read and
  validated (below), the loader knows every tensor's length. One function in `mm::frame` then does all of this
  under one hold of `FRAME_ALLOC`:
  - computes each tensor's exact block;
  - checks that free frames minus the claim stays at or above the **floor**;
  - pops every block, largest first, returning each tail;
  - on any failure (fragmentation, an order with no free block) pushes back everything it took, so the allocator
    is unchanged.

  Every allocation in the kernel takes the same lock, so no ordinary allocation can interleave, and two loads are
  serialized at that lock (point 2).

  **(r3) Prepared before the lock, allocation-free inside it.** Before taking the lock, the loader builds, with
  fallible allocation (`try_reserve`), the per-tensor plan array, already sorted largest order first, and the
  ownership array the claimed blocks go into. Inside the hold it only reads the plans and writes those slots. Tails and
  prefixes are iterators (`TailBlocks`, `PrefixBlocks`), with no `Vec`. Nothing in the hold allocates, clones, sorts
  or drops a heap collection, and no infallible operation can panic there. The pure model is
  `model_region_logic::Pool::claim`.

  **(r3) A bounded hold.** The allocator gains **per-order free counters**, kept by every push and pop. The floor check
  reads counters (O(1) per order), never the free lists, and each claim is a pop: O(1), plus at most `MAX_ORDER`
  pushes of split halves, which search for no buddy. The hold is therefore O(tensors × `MAX_ORDER`), at most 4096 × 18
  steps, independent of fragmentation.
  - Tails are **not** returned inside the hold. They stay owned by the load (counted against it, which only makes the
    floor check stricter) and are freed after the lock, in batches, through the ordinary coalescing free.
  - **Rollback is the same:** `claim` reports how many blocks it holds at the refusal, and the loader frees those
    after the lock.
  - **(r4) The block that breaches the floor is one of them (F1).** When a claim's block (possibly split from a larger
    one) would leave the floor short, it stays claimed and is counted in the cleanup, never pushed back raw inside the
    hold. The loader's after-the-lock free coalesces it with its split halves, so an order-16 block split for an
    order-15 claim comes back as order 16. Jarvis's input (`free[16] = 1`, one order-15 claim, floor order 16 count 1)
    is host test `a_floor_breach_returns_the_split_block_whole`: `supply(16)` is restored. With the old raw push it
    fails. Admission's atomicity needs only the claim to be atomic; freeing what was claimed can take several
    holds.
  - The QEMU scenario measures the worst hold (TSC, adversarial fragmentation, 4096 tensors) and the PR records it.
  - Jarvis's rollback discriminator (`Pool { free: [2, 0, 1] }`, tensors `[4, 2]`) is a host test
    (`a_partial_claim_is_released_exactly`). With the release removed, it fails. Nothing else happens inside the hold: no I/O, no mapping, no page-table
  allocation, no reclaim, no shootdown, no logging, no drop that frees through another path (CP-1/2/3, CP-60, CP-64).
  The transaction's length is bounded by the tensor count (≤ `NEOM_MAX_TENSORS` = 4096). The pure model is
  `model_region_logic::Pool::take_all`. Its host tests use Jarvis's reserve input: 256 MiB + 4 KiB costs 65,537
  frames, leaving 65,536 free.
- **(r3) The floor is in blocks, not pages (point 1).** It is the named `BlockFloor { order, count }`: after the
  claim, the free lists must still be able to supply `count` blocks of at least `order`, counting what splitting
  larger blocks would give (`Pool::supply`).
  - **Why blocks, not pages.** Eviction's `migrate_to_cpu` asks for a contiguous power-of-two block
    (`kernel/src/ai/tensor.rs:372`, `:485`). Jarvis's input (262,144 scattered single pages meeting a page floor) holds
    no 1 MiB block; the block floor refuses that load, which is host test `the_floor_is_in_blocks_not_pages`.
  - **The bound on eviction's demand.** One eviction round migrates several victims and keeps each host copy
    (`kernel/src/ai/evict.rs:286`), so the floor covers a round, not one tensor. `order` is the largest
    accelerator-resident tensor's order, bounded by the accelerator arena's maximum allocation. `count` is the
    victims per round, which the implementation caps at a named constant. A round that would need more stops early and
    reports the shortfall, as a full arena does today. It never takes the floor's blocks for anything else.
  - A small page margin for page tables and drivers sits beside it, in pages.
  - The values and their derivation go in the PR, measured on a booted product image.
  - **(r4) What the floor promises, and what it doesn't.** It is an **admission invariant**: a model load is admitted
    only if, at its claim, the floor's blocks remain. Ordinary allocations (page tables, other tensors, drivers) don't
    check it, today or after M1, so they may later spend it, as they may spend any free memory. It reserves headroom
    *against the model load*; it doesn't fence memory from the rest of the kernel. Fencing it from every allocator is
    not part of M1.
- **(r3) The heap working set is allocated, not just checked.** The heap is a separate, already-committed pool. At
  admission the load allocates the KV cache and its fixed buffers fallibly (`try_reserve`) and holds them in the decode
  state, before any block is claimed. A model whose working set doesn't fit is refused there, and two loads can't both
  count on the same heap space. `working_bytes` (tested against Qwen2.5-7B: 448 MiB of KV at 4096 tokens) sizes them.
  With the feature on, a fallback staging load must fit the reduced heap or refuse fallibly.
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
- **(r4) The concurrency discriminator (point 2), in two separately funded phases.** A test feature gives the
  loader a pause point **between its budget observation and its claim**:
  - in the control build, which observes in one hold and claims in another, the participants are released together at
    the barrier;
  - in the real build, observation and claim are one hold, so the barrier sits just before it, never inside it (no
    thread waits on another while holding the IRQ-off allocator lock).

  **Phase 1, two loads (the race itself).** Pool: two free order-16 blocks and nothing else. Floor: one order-16 block.
  Two loads each need one order-16 block (65,536 frames).
  - **Control:** both admitted and the floor breached, deterministically.
  - **Real:** exactly one admitted, the floor intact, and the refused load leaves no frames, tensors or model.

  This is host test `observe_then_claim_breaches_the_floor_and_one_hold_does_not`.

  **Phase 2, an ordinary allocation beside the loads (F2).** Pool: two free order-16 blocks plus one free order-0 page,
  funded separately for the ordinary consumer, so its one-page allocation is served from that page without splitting a
  load's block. Same loads, same floor, all three released together.
  - **Real:** exactly one load admitted, the floor intact, and the ordinary allocation succeeds from its page.
  - **Control:** both loads admitted and the floor breached, and the ordinary allocation succeeds.

  An ordinary allocation that lands on the floor's block isn't a failure of either build: the floor is an admission
  invariant only (above), and phase 2's funding keeps that case out of its required outcomes.
- **Acceptance (Zenbook, 32 GB):** load a 7B Q8_0 `.neom` from the stick and run M0's parity prompts. That's the
  milestone, not the merge bar.
- **Review:** it changes the frame allocator, so it is full-alone, with the memory-core reviewer (GPT-6.1-Sol, high).
- **Pitfall rows:**

  | Class | This change | Discriminator |
  |---|---|---|
  | CP-1/2/3 (lock order, waits under IRQ-safe locks) | **Guards:** the transaction holds only `FRAME_ALLOC`, takes no other lock and waits on nothing | the concurrency test; review of the transaction body |
  | CP-60 (diagnostics inside the allocator lock) | **Guards:** no logging or panic path inside the hold; failures return a value | review |
  | CP-64/74 (long masked sections, long syscall work) | **Guards (r3):** the hold is O(tensors × MAX_ORDER) on per-order counters, with no list walk; tails and rollback are freed after it; DMA paths keep their legacy order cap; reads run unmasked on the loader thread | the measured worst hold in the QEMU scenario |
  | CP-91/111 (a last drop under a global lock) | **Guards:** rollback and model drop free plain storage only, outside global locks | the refusal cases |
  | CP-4/5/8 (shootdown targets, freed page tables, readiness) | **N-A:** no new mappings | — |
  | CP-62 (boot-owned memory) | **N-A:** the boot-module path is unchanged | the existing boot-module scenarios |

## Order

M1a and M1b together (the exact block and the transaction, with the concurrency discriminator), then M1c (the
streamed reads and the length/version contract), then M1d and M1e. M0's larger-model parity runs follow on the host
harness, which needs only M1d's cap.
