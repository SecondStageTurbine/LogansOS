<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: the DMA arena below 4 GiB with `usb-ehci` (trap E6, PR #258)

## Why

On a 6 GiB machine the frame allocator manages only the largest usable region, and that region can start at 4 GiB
(q35 at 6 GiB: 2 GiB low, 4 GiB high). The fenced DMA arena takes one block from the allocator, so it lands above
4 GiB. A 32-bit-only EHCI controller then refuses it (trap E6), and the USB 2.0 sockets don't work.

The allocator can't serve an address ceiling, because its only zone may lie wholly above 4 GiB.

## The change

With `usb-ehci`:

- **Boot.** `mm::init`, through `FrameAllocInit::new`, sets aside one 1 MiB block below 4 GiB.
  - The block comes from Limine `USABLE` entries.
  - It lies outside the span the allocator manages.
  - `dma_arena_logic::pick_low_block` chooses it: the highest aligned block below the ceiling, outside the excluded
    span.
- **Arena init.** `dma_arena::init` uses that block only when the allocator's block ends above 4 GiB. It gives the
  allocator's block back at the same order.
- **No spare, or an arena larger than it.** The allocator's block is kept and one line says so. EHCI then reports
  "NOT driven". There is no panic.

Without `usb-ehci`, the product kernel is byte-identical to main.

## Pitfall table (from the PR, with the guards relay 1020 checked)

| Pitfall | Status | Guard |
|---|---|---|
| Allocator re-entry (`with_frame_alloc`, OT-24) | Guarded | The allocation's `with_frame_alloc` returns before the give-back. The give-back is a separate call. |
| Memory from outside a zone reaching the buddy free path (CP-62) | Guarded | The spare is never freed: connectivity buffers return to the arena's span table, not to the buddy, and there is no arena teardown. The give-back frees only the allocator's own block, at the exact order it was allocated at. |
| Two takers of the spare, or the spare published again | Guarded | There is one boot producer (`note_low_spare`, in `mm::init`, a Release store). The taker uses an AcqRel `swap(0)`. Nothing produces the spare again. |
| Concurrent arena initialization after SMP | Not introduced | The production callers of `dma_arena::init` run in sequence before SMP. The `ARENA_LEN` check is not a lock for concurrent init, and the swap serializes **only the consumption of the spare**, not all of `dma_arena::init`. |
| Firmware regions that overlap or are unaligned | Relied on | Only Limine's normalized `USABLE` entries are read. Limine v8.6.0 (pinned in the Dockerfile; base revision 3) guarantees 4 KiB alignment and no overlap with any other entry, and the buddy already depends on that. The picker's arithmetic is overflow-checked. Raw firmware descriptors are not valid input. |

### Obligations this leaves for later changes

- **Admitting a zone later.** If a future change admits more memory to the allocator (a new zone from `USABLE` or
  reclaimed memory), it must exclude the spare, or the spare could be handed out twice. Today only boot-module pages
  are admitted (`admit_external_region`, `model-boot-module`), and they are never `USABLE`.
- **Freeing at the exact order.** The give-back uses `deallocate_blocks` at the order `dma_arena::init` allocated
  at. An arena teardown, if one is ever added, must not free the spare into the allocator.

## Helper contract: an empty exclusion (nonblocking, relay 1020)

`pick_low_block` treats the excluded span as a cut even when it is empty: with `regions = [(17, 16415)]`,
`exclude = (12288, 12288)`, order 1 and ceiling 16384, it returns `None`, although `[8192, 16384)` fits.

This loses a candidate; it never returns memory that overlaps anything. The allocator can't supply such an
exclusion, because `BuddyAllocator::new` asserts that its span is non-empty.

**Contract:** callers pass a non-empty exclusion, or `(0, 0)` for none.

## Evidence

- **Scenario `usb_ehci_hs_6g`.**
  - Main plus the scenario: FAIL, `reason=arena_above_4g`.
  - With the fix: PASS.
- **Scenario `usb_ehci_hs` (512M).** PASS with and without the fix.
- **Host test `dma_arena_pick_low_block`.**
- **Relay 1020** (`Plans/RETURN-2026-12-13-dma-arena-below-4g-janus.md`). Its memory-safety checks pass, including an
  oracle of 226,800 comparisons against the helper.
