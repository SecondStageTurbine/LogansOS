<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: OT-128 M1, models larger than 2 GiB

**Why.** J.c. approved a larger model for Arthur (THINK §2.8), and B-12 asks for the most capable model the machine
can run. M0 showed our forward pass runs the 1.5B correctly (`tools/quant-drift-tests/fixtures/
quant-drift-m0-2026-12-05-1.5b-q8.report.md`, branch `claude/ot128-m0-speed`). Every candidate above about 2B at Q8_0
is blocked before it reaches the forward pass. This note says what blocks it and plans the rung that removes the block.

## Three limits, not one

1. **The format cap.** `NEOM_MAX_FILE_SIZE` is 2 GiB (`kernel/src/ai/model_logic.rs:38`), checked in
   `validate_neom`, `neom_total_size_hint` and the streaming loader. The format itself has no such limit: every
   offset and `total_size` is a u64 (ADR-028).
2. **The heap tiers.** `read_model_file` (`kernel/src/arch/x86_64/syscall.rs:3611`) reads the whole file into one
   heap `Vec`. The kernel heap is a compile-time size per model tier (`kernel/src/mm/heap_policy.rs`: 944 MiB for the
   0.5B, 1.75 GiB for the 1.5B, 2.75 GiB for the 3B), and `mm::heap::init` maps and **commits every frame of it at
   boot**. A 7B at Q8_0 (7.6 GB) would need a ~9 GiB tier, taken from every machine that boots that kernel, used or not.
3. **One build, one model size.** Because the heap tier is chosen by a feature flag, a kernel is built for one model.
   B-12 wants the choice made at runtime, per machine.

Raising the constant alone fixes nothing: limit 2 makes the 7B unloadable and limit 3 makes it a build choice.

## The plan: weights in a model region, not the heap

The 0.5B boot-module path (B1b) already keeps weights out of the heap staging buffer. M1 does the same for every
model.

- **M1a, the model region.**
  - A reserved kernel virtual window for model weights, large enough for the biggest model we'd run (64 GiB of
    address space costs nothing until mapped).
  - A load maps frames into it on demand, sized from the file's length, from buddy blocks: MAX_ORDER 16 gives
    256 MiB blocks under `real-lm`, mapped back to back so the weights are one contiguous virtual slice.
  - Unloading unmaps the frames and frees them.
  - `Model` owns a `ModelRegion` handle instead of a `Vec<u8>`; the tensor views borrow from it as they borrow from
    the `Vec` today.
- **M1b, the budget and the file length.**
  - A load is admitted only if the file's length fits a budget: free frames minus a reserve the governance
    invariants need (the I-2 reclaim floor and the KV cache for the model's context). A model that doesn't fit is
    refused with a clear error, never half-loaded.
  - The length comes from the VFS, not the file's header. `OpenFile` has no size call today (only the directory-level
    `stat_at`), so M1b adds one. A header whose `total_size` differs from the real length is refused, as `validate_neom`
    already requires for the bytes it gets.
- **M1c, the format cap.** `NEOM_MAX_FILE_SIZE` becomes a format-level bound that no real model reaches (e.g. 64 GiB,
  the window size). The real limit is the M1b budget, decided at runtime. The streaming fallback (no size hint) keeps
  a fixed ceiling.
- **M1d, one helper.** The six test-harness loaders that copy the check (`kernel/src/test_harness.rs`) move to the same
  helper, so a test can't drift from the product's rule.
- **M1e, the heap tiers shrink.** With weights in the region, a model tier needs only its non-weight headroom: KV
  cache, activations and logits. The tiers in `heap_policy` drop to that, and a later step can make them runtime too.
  The B-12 runtime pick (largest model that fits) then sits on M1b's budget.

## Tests and gate

- **Host:** the budget decision as a pure function (`fits(file_len, free_frames, reserve)`), header-versus-length
  refusal, and the region's block arithmetic (lengths that are and aren't multiples of 256 MiB; a region that needs
  more blocks than are free).
- **QEMU:** a scenario that loads a synthetic `.neom` larger than one 256 MiB block into the region and checks its
  bytes at both ends and across a block boundary, then unloads it and checks the frames came back. A load that exceeds
  the budget is refused. A >2 GiB file in the gate image isn't practical, so the gate proves the mechanism and the
  constant's removal; the size is proven on hardware.
- **Acceptance (Zenbook, 32 GB):** load a 7B Q8_0 `.neom` from the stick and run M0's parity prompts. That's the
  milestone, not the merge bar.
- **Kill-switch:** a feature (`model-region`) off keeps today's heap load and tiers bit for bit; a QEMU scenario
  shows the 0.5B's logits are identical either way.
- **Review:** it changes memory mapping, so it is full-alone, with the memory-core reviewer (GPT-6.1-Sol, high).
  Pitfall bank rows to fill in: CP-5 (unmapping frees page-table pages and needs a flush), CP-4/CP-8 (the shootdown
  when a region unmaps), CP-62 (boot-owned memory handed to an allocator), CP-91 (a last reference dropped under a
  global lock running a shootdown), CP-111 (the same under a `Drop` that unmaps).

## Order

M1a and M1b first (they are the mechanism and its guard), then M1c and M1d in the same PR (one-line constant and the
helper), then M1e. M0's larger-model parity runs follow M1a–M1c, first on the host harness, which needs only M1c's
constant and the harness's own reader.
