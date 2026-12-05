<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: a DMA arena for the BE211 (OT-131), 2026-12-05

PM ruling (2026-12-05): the arena finding in `docs/NOTE-2026-12-05-be211-groundwork.md` §5 is a real
design item. This note covers how the BE211's buffers get a fenced arena without starving xHCI, under
VT-d on the Zenbook, and what that means for I-14. It is a design only; the code comes with the
driver's loader rung.

## 1. The problem

`dma_arena` is one global arena, reserved by whichever driver calls `init` first. On the Zenbook that is
xHCI, with 128 pages (512 KiB); the RTL8125 asks for 64. Every connectivity device then shares one VT-d
fence domain (`DID_FENCE`) that maps that whole arena.

The BE211 needs, page-rounded (ledger, `dma_ledger_logic::first_rungs` over the pinned firmware).
The RX buffer count follows the reference driver's accounting, as reconciled after relay 511: N − 1
on the default queue, plus 6 per RX queue in the background allocator.

| Configuration | Peak | Of which freed at ALIVE | Buddy block |
|---|---|---|---|
| **reference parity, one RX queue (the justified default)** | 8800 pages (34.4 MiB) | 293 pages (the boot image and IML) | **order 14, 64 MiB** |
| reference upper bound, 16 RX queues | 9505 pages (37.1 MiB) | 293 pages | order 14, 64 MiB |
| conditional: 512 RX buffers, one queue | 1082 pages (4.2 MiB) | 293 pages | order 11, 8 MiB |

The 512 row is **not justified for use** (relay 511 finding 4; trap R5). No source and no hardware
run shows that this firmware accepts a 512-entry completion ring. The design sizes from the parity
row.

Association adds one TX queue (about 12 pages plus frame buffers). Growing the shared arena to fit
would work arithmetically, but it has two costs. Every connectivity device would reach the Wi-Fi
firmware image and RX buffers through the shared fence domain. And xHCI's reservation would have to
know about a driver that may not be in the image.

## 2. Options

| | A: grow the shared arena | B: a third named arena, own domain | C: refactor to per-device arenas now |
|---|---|---|---|
| What | `init` sized as the sum of the image's drivers | `wifi_arena`, a separate buddy block, mapped by a new `DID_WIFI` domain, as `graphics_arena` + `DID_GRAPHICS` did for the iGPU | `dma_arena`'s statics become an `Arena` type with one instance per device |
| xHCI starved? | no, if sized right; order of init still matters | no: disjoint blocks, xHCI's untouched | no |
| Cross-device reach | USB and Ethernet can reach Wi-Fi buffers (one domain) | none: each domain maps only its arena | none |
| Change to shared I-14 code | the sizing contract of the shared gate | none to `dma_arena`; one domain id and one `fence_*_source_id` in `iommu` | rewrites the gate every connectivity driver uses |
| Precedent | — | OT-63 Slice 5 (ADR-077 amendment 5, Chad): "granting the iGPU its working set must NOT expose the NIC/USB DMA buffers" | — |
| Regression surface | every connectivity driver | none outside the feature | every connectivity driver |

**Recommendation: B now, C at a consolidation build.** B repeats a pattern that has already been
gated and reviewed, adds no new invariant, and leaves `dma_arena` and the connectivity fence domain
bit-for-bit as they are. Three arenas sharing `dma_arena_logic` with copied statics is duplication.
That is what the consolidation cadence exists for: once a third instance exists, folding the three into
one `Arena` type (C) becomes a no-feature consolidation build with its own gate.

## 3. Design B

**Reservation.** `wifi_arena::init(pages)` reserves one naturally aligned buddy block, exactly as
`graphics_arena::init` does. It reuses `dma_arena_logic::{SpanTable, validate}` and has its own
`FencedDmaAddr`-style witness type, so a Wi-Fi buffer can't be handed to the USB path or the other
way round. It is called at driver bind, only when the BE211 is present and the driver feature is on.
An image without the feature has no Wi-Fi arena.

- **Size:** order 14 (64 MiB), from the parity row. A smaller arena (order 11, 8 MiB) only after a
  source or a Zenbook run shows that the firmware accepts a 512-entry RX ring (trap R5). That run
  would be a deliberate experiment with its own discriminator, not a default.
- **Timing:** reserve at bind, early in boot (just after VT-d init), while large blocks are still
  free. If the block can't be had, the driver refuses to start and prints why. Governance is
  untouched (I-14(b)), and xHCI keeps its arena.
- **The 4 GiB end rule** (groundwork note, finding B): if the block ends exactly on a 4 GiB line, its
  last page is withheld (`dma_ledger_logic::place(…, guard_4g_end = true)`).

**Domain.** `iommu` gains `DID_WIFI` and `fence_wifi_source_id(sid)`, a copy of
`fence_graphics_source_id` over `wifi_arena::bounds()`. It builds a translated domain that maps only
the Wi-Fi arena (IOVA == physical inside it), repoints the function's context entry, and invalidates
the context cache. The source id comes from the BDF the probe read, never a constant. The probe's
note has the trap: write device `0x14`, not decimal `14`.

**Order of operations at bind** (CP-77: no bus mastering before the DMA targets are fenced):

1. Probe (item 1). The verdict must be `PINNED-IMAGE-MATCHES`; anything else refuses.
2. `wifi_arena::init`. On failure, refuse.
3. `fence_wifi_source_id(sid)`. If VT-d isn't up, or this function isn't under a unit we drive,
   refuse. The Zenbook has VT-d, so the no-IOMMU relaxation doesn't apply.
4. Allocate everything in the ledger from the arena, and pass every address through the arena's
   `fence` and `ring_logic::check_dma`.
5. Build the context info and scratch, then grant bus mastering, then kick.
6. At ALIVE, free the boot image and the IML back to the arena (not to the buddy).

**Bluetooth (8086:E376)** is a separate requester (fact-check correction 1). It stays in the identity
domain with bus mastering off until its own driver does the same as above with its own arena. It is
never added to `DID_WIFI`.

## 4. I-14

- **(a) Lock isolation.** The arena's span table takes a leaf `SwitchMutex`, never from an ISR (the
  driver's ISR only reads and acknowledges causes and wakes its thread). `fence_wifi_source_id` runs
  at bind under the VT-d state lock, which is already a leaf. No governance lock is involved.
- **(b) Liveness.** Every failure (no block, no VT-d, wrong identity, firmware timeout) ends with the
  driver refusing or the device taken down. Nothing waits on governance, and governance never waits
  on Wi-Fi.
- **(c1) Software fence.** The Wi-Fi arena's own `fence` gate and witness type. A Wi-Fi descriptor
  can be built only from a Wi-Fi-arena address.
- **(c2) Hardware fence.** `DID_WIFI` maps only the Wi-Fi arena. An errant device DMA faults in the
  IOMMU and is drained by the existing bounded fault path.
- **The cost to the AI side.** 64 MiB (8 MiB only if R5 is ever proven) of contiguous memory leaves the general pool
  for as long as the driver runs. The residency daemon and the memory quota must see it as reserved
  memory, not discover it. The loader rung finds out how the graphics arena is accounted today and
  does the same, or says why it can't; this note doesn't claim either way.
- **No new invariant.** B is another instance of I-14(c1) and (c2). The per-device domain extends the
  existing pattern (identity, fence, graphics) by one id. The ledger page is unchanged.

## 5. Traps and their discriminators (added to the groundwork note's bank)

- **R11. An RMRR for the Wi-Fi function.** The DMAR parser extracts RMRRs (`acpi/dmar_logic.rs`), but
  the VT-d driver does not map them into translated domains. If the Zenbook's firmware declares an
  RMRR covering 00:14.3 (some CNVi platforms reserve memory for the ME or the radio), moving the
  function into `DID_WIFI` cuts that range off and the firmware faults.
  - *Discriminator:* a VT-d fault on the Wi-Fi source id, at an address outside the arena, right
    after the domain switch or at ALIVE.
  - *Capture before you need it:* the loader rung prints the RMRRs whose device scope names the Wi-Fi
    BDF, and identity-maps them into `DID_WIFI` (Linux identity-maps RMRR ranges into the device's domain).
- **R12. The Wi-Fi function under a unit we don't drive.** If 00:14.3 falls under a DRHD that isn't
  the one translation was enabled on, the context-entry write does nothing.
  - *Discriminator:* `fence_wifi_source_id` reads back the context entry and refuses on a mismatch.
- **R13. Late reservation fails from fragmentation.** An order-14 (64 MiB) block taken late in boot
  can fail.
  - *Discriminator:* the refusal line names the order. The fix is an earlier reservation, not a
    smaller arena below the ledger's peak.

## 6. Dependency chain (no calendar estimates)

#172 lands, then the loader rung's dispatch, which includes:

- `wifi_arena` + `DID_WIFI` + the bind order above;
- the RX MPDU notification (rest of item 3);
- mounting items 2–5 into the kernel.

Its gate is the full tier plus a QEMU proof on the q35 + intel-iommu stand-in, following the graphics
domain's falsifiable negative control: a stand-in device in `DID_WIFI` faults on a DMA outside the
Wi-Fi arena. Then one Zenbook run (rung: ALIVE). This is a cross-family review item for the VT-d
change. The consolidation build (C) is separate, after.
