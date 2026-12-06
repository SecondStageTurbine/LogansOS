<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 614: OT-128 M1a/M1b code, exact blocks and the claim transaction (Chad, GPT-6.1-Sol, high)

MODEL: GPT-6.1-Sol, EFFORT: high. New memory-core code: the buddy allocator's top order, per-order counters and a
transaction held under `FRAME_ALLOC`.

BRANCH: `codex/m1ab-code-review-chad` (`git fetch origin && git checkout -B codex/m1ab-code-review-chad origin/main`).
RETURN: `Plans/RETURN-2026-12-06-m1ab-code-review-chad.md`, pushed on that branch.

Read with `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relay-614-m1ab-code-review.md`, then
`git fetch origin claude/ot128-m1-large-models && git diff e8cb2081e eb63a40f8` (Seat N's branch, head
`eb63a40f8655924f939b3593c5d976e45bff2367`; two commits, 14 files, all behind feature `model-stream-load`). The design
it implements is `docs/NOTE-2026-12-06-ot128-m1-large-models.md` at that head (revision 4, passed by Jarvis in relay
611; his four design RETURNs are `Plans/RETURN-2026-12-06-m1-design*-jarvis.md` on main). The pitfall bank is
`docs/concurrency-pitfalls.md`. RAG: `http://127.0.0.1:8404/health`; if it's down, note it and read the files.

Answer pass/fail with `file:line`; a concrete input for any fail.

1. **Feature off is today's allocator.** Without `model-stream-load`, MAX_ORDER, the zone layout, the free lists and
   every caller behave exactly as on main (the counters may exist but change no decision). Name anything that differs.
2. **Legacy order pins.** `MAX_TENSOR_BYTES`, the block DMA buffer, `dma_arena` and `graphics_arena` stay capped at
   the legacy order under the feature; no other caller can now receive an order-17 or order-18 block it can't handle.
3. **Per-order counters.** Every push, pop and unlink in every zone updates them, including split and coalesce, so
   the counters always equal a list walk. Name any path that edits a free list without them.
4. **Primary zone layout.** `zone_base` aligns down; the tiling covers each whole page once, with no frame outside
   the zone and no frame lost at either end, for unaligned spans and spans under 1 GiB (and Jarvis's
   `[0x10000000,0x30000000)`).
5. **Exact blocks.** `allocate_exact`, `free_exact` and `free_exact_tail` return exactly the pages beyond the prefix,
   coalescing fully; `HostTensorStorage::from_exact` drops by the exact prefix, never the whole order.
6. **The claim transaction.** `claim_exact` takes only `FRAME_ALLOC`, allocates, logs and panics nothing inside the
   hold, and its work is O(tensors x MAX_ORDER) on counters. A refusal leaves every zone's counters and
   `frames_in_use` as before, and its returned count includes the block that breached the floor (relay 610 F1), which
   is then freed whole by `claim_model_blocks`. Check the five refusal cases (below floor, the F1 split, fragmented,
   too large, plan mismatch).
   Seat N's addendum: "no panic inside the hold" means no new panic path. Two debug-build invariant checks are still
   reachable through `allocate_block`: the existing free-list marker assert in `pop_block_from_free_list`, and the new
   `free_counts[order] -= 1`, which traps on underflow in debug and wraps in release. Both fire only on already-corrupt
   free lists. Say whether that's acceptable inside an IRQ-masked hold, and whether a silent release-build wrap of a
   counter that later admission decisions read is safe, or should saturate or be checked.
7. **Locks and IRQs.** No new lock order, no wait under an IRQ-safe lock, no lock taken in an ISR path, and tails and
   rollback are freed after the hold (CP-1/2/3, CP-60, CP-64/74, CP-91/111). Check Seat N's pitfall table below
   against the code; a missing row or a wrong N-A is a fail.
8. **The tests can fail.** The scenario `model_stream_blocks` and the host tests check what they claim; the three
   mutations Seat N ran (whole-order drop, raw push of the breaching block, no tail return) would each fail them.
   Name a plausible defect none of them would catch.
9. **Syscall.** The `syscall.rs` change adds no new syscall and changes no existing ABI.

Seat N's pitfall table, for item 7:

| Class | This change | Discriminator |
|---|---|---|
| CP-1/2/3 | Guards: claim_exact holds only FRAME_ALLOC, takes no other lock, waits on nothing | phase-1/2 host tests |
| CP-60 | Guards: no logging or panic path in the hold; refusals return values | the 5 refusal cells |
| CP-64/74 | Guards: O(tensors x MAX_ORDER) on counters, no list walk; tails freed after the hold | 4096-tensor hold (TCG) |
| CP-91/111 | Guards: rollback and drop free plain storage outside global locks | rollback sentinel cells |
| CP-4/5/8 | N-A: no new mappings (HHDM only) | none |
| CP-62 | N-A: boot-module path unchanged | boot_module_reclaim PASS |

Not in this range, so not a fail: the streamed reads, the commit-point recheck, the loader pause point and the QEMU
concurrency phases (M1c), and the measured floor values (M1c/M1d).

The RETURN is docs-only: no close-gate run and no disk reclaim.
