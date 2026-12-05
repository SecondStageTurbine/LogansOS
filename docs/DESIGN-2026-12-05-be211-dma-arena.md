<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: a DMA arena for the BE211 (OT-131), 2026-12-05, revision 2

PM ruling (2026-12-05): the arena finding in `docs/NOTE-2026-12-05-be211-groundwork.md` §5 is a real
design item. This note covers how the BE211's buffers get a fenced arena without starving xHCI, under
VT-d on the Zenbook, and what that means for I-14. It is a design only; the code comes with the
driver's loader rung.

**Revision 2** answers Depak's containment read (relay 513,
`Plans/RETURN-2026-12-05-be211-arena-design-depak.md`) item by item; §8 maps each one. It depends on
OT-132 (`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`), the work that turns VT-d on in images.
Before OT-132, nothing in an image is remapped.

## 1. The problem

`dma_arena` is one global arena, reserved by whichever driver calls `init` first. On the Zenbook that
is xHCI, with 128 pages (512 KiB); the RTL8125 asks for 64. `DID_FENCE` maps that arena. Today only
the RTL8125 is put into `DID_FENCE` (relay 513 §1 P1; OT-132).

The BE211 needs, page-rounded (`dma_ledger_logic::first_rungs` over the pinned firmware, RX counts
reconciled after relay 511: N − 1 on the default queue plus 6 per RX queue):

| Configuration | Peak | Freed at ALIVE | Buddy block |
|---|---|---|---|
| **reference parity, one RX queue (the justified default)** | 8800 pages (34.4 MiB) | 293 pages | **order 14, 64 MiB** |
| reference upper bound, 16 RX queues | 9505 pages (37.1 MiB) | 293 pages | order 14, 64 MiB |
| conditional: 512 RX buffers, one queue | 1082 pages (4.2 MiB) | 293 pages | order 11, 8 MiB |

The 512 row is **not justified for use** (relay 511 finding 4; trap R5). The design sizes from the
parity row.

## 2. Options and the choice

| | A: grow the shared arena | B: a third named arena, own domain | C: per-device arenas now |
|---|---|---|---|
| What | `dma_arena` sized for every driver | `wifi_arena` (own buddy block) mapped by `DID_WIFI`, as `graphics_arena` + `DID_GRAPHICS` | `dma_arena`'s statics become an `Arena` type, one instance per device |
| Wi-Fi ↔ USB/Ethernet | one domain: each reaches the other's buffers | disjoint domains (once OT-132 fences USB) | disjoint |
| Change to shared I-14 code | the shared gate's sizing | one domain id and one fence function in `iommu` | rewrites the gate every connectivity driver uses |
| Precedent | — | OT-63 Slice 5 (ADR-077 amendment 5) | — |

**B now, C at a consolidation build.** B adds no invariant and leaves `dma_arena` and `DID_FENCE`
unchanged.

## 3. What is separated from what (relay 513 item 1)

The claims, each with its precondition:

- **The Wi-Fi card can't reach outside `wifi_arena` ∪ its RMRRs.** That holds once `DID_WIFI` is
  built and the card is re-pointed to it. `DID_WIFI` maps **the arena plus the RMRRs whose DMAR
  device scope names the Wi-Fi BDF** (§5, R11), and nothing else. It does **not** map only the arena.
- **USB can't reach the Wi-Fi buffers: only after OT-132.** Today xHCI is identity-mapped (when VT-d
  is on at all) and reaches everything. With OT-132, xHCI sits in `DID_FENCE`, which maps only
  `dma_arena`, which is disjoint from `wifi_arena`.
- **Ethernet (RTL8125) can't reach the Wi-Fi buffers.** That already holds: it fences itself into
  `DID_FENCE`.
- **Every function still in the identity domain can reach the Wi-Fi buffers.** OT-132 §4 lists them:
  the unbound second xHCI, the USB4 routers, Bluetooth, the iGPU, and others. That is a pre-existing,
  system-wide gap, not one this design opens. OT-132's blocked-domain step is what closes it.
- **A later sweep can't pull the Wi-Fi card out of `DID_WIFI`.** At bind, the Wi-Fi sid is
  **removed from `connectivity_sids`** (it is class 0x02, so `iommu::init` put it there), and
  OT-132 deletes `fence_connectivity()`'s production role. The only writer of the Wi-Fi context entry
  is the Wi-Fi bind.

## 4. Design B

**Reservation.**
- `wifi_arena::init(pages)` reserves one naturally aligned buddy block. It is **one-shot, with no
  release and no growth path**: the arena is a boot-time fact (the `graphics_arena::init`
  precedent).
- It reuses `dma_arena_logic::{SpanTable, validate}` and has its own witness type (`WifiDmaAddr`).
  **Every Wi-Fi descriptor-programming function takes that witness, never a raw `PhysAddr`.** The
  loader gate checks that with a grep (ADR-045's MAJOR-2 obligation, repeated for this path).
- **The 4 GiB end rule lives in the allocator**, not only in the ledger simulation. If the block ends
  exactly on a 4 GiB line, `init` registers `covered − 1` pages with the span table, so `alloc_span`
  can never hand out the last page (groundwork note, finding B; relay 513 §5).

**Size.** Order 14 (64 MiB), reserved at bind early in boot, right after `iommu::init` (OT-132 puts
that first). **The largest peak supported is the arena's page count** (16384, or 16383 with the end
guard). A rung whose ledger peak exceeds it refuses at bind; it never retries a larger arena. A
smaller arena (order 11) is a deliberate experiment, after a source or a Zenbook run shows the
firmware accepts a 512-entry RX ring (R5). Re-sizing means a different boot, never a runtime switch.

**Accounting.** The reserved block is simply unavailable to the buddy allocator for as long as the
machine runs. Today the residency and quota paths don't count buddy blocks taken by the graphics
arena either (relay 513 §6), so nothing reads it. The loader rung registers the reservation with
whatever the residency daemon reads, if a path exists by then. If none does, it states that 64 MiB
leaves the pool, as a tracked requirement on the loader dispatch (not an I-14 change).

## 5. The bind order, enforced (relay 513 item 2)

| Step | Action | Refuse if |
|---|---|---|
| 0 | Read COMMAND; **write it with bus mastering clear** (a dword with a zero STATUS half, groundwork note R14); read back | bus mastering didn't clear |
| 1 | Identity probe (OT-131 item 1) | verdict isn't `PINNED-IMAGE-MATCHES` |
| 2 | Bluetooth check: enumerate `8086:E376`; compare BDFs (§6) | the BT BDF equals the Wi-Fi BDF |
| 3 | Branch on `dma_isolation::state()` (OT-132 §2.4, §3). `Remapping` (every unit TES = 1) **and** `iommu::enabled()`: continue with steps 4–7. `NotDriven` or `NoIommu` (J.c.'s rule, CLAUDE.md I-14): **skip steps 4, 5 and 7**, arena-only (I-14(c1)) with the plain notice. | the state is `Unreadable` or `RemapFailed`, or `Remapping` without `iommu::enabled()`. Not a literal copy of `fence_graphics_source_id`, which checks only that VT-d state exists |
| 4 | R12: the function's segment is 0, and the unit covering it is known (§7, R12) | segment ≠ 0, or the covering unit can't be named |
| 5 | Parse the DMAR RMRRs scoped to this BDF (R11) | a scope can't be resolved |
| 6 | `wifi_arena::init` (order 14) | the block can't be had (R13) |
| 7 | Build `DID_WIFI` = arena ∪ this BDF's RMRRs; re-point the sid; invalidate; remove the sid from `connectivity_sids` | the domain build or re-point fails |
| 8 | Allocate everything in the ledger from the arena; every address through the arena's `fence` and `ring_logic::check_dma` | an allocation fails, or the peak exceeds the arena |
| 9 | Build the context info and scratch; **grant bus mastering**; kick | — |
| 10 | At ALIVE, free the boot image and IML back to the **arena** | — |

**What each failure leaves:**

| Failed at | Device / domain | Bus mastering | Arena |
|---|---|---|---|
| 0–5 | identity | off (step 0) | not reserved |
| 6 | identity | off | not reserved |
| 7 | identity, or `DID_WIFI` if the re-point landed | off | **reserved; never freed** (it may be mapped) |
| 8 | `DID_WIFI` | off | reserved; partial spans returned to the arena, never the buddy |
| 9 or later (incl. an ALIVE timeout) | `DID_WIFI` | **cleared** (device taken down) | reserved |

On a `NotDriven` or `NoIommu` machine, steps 4, 5 and 7 don't run: the card is never re-pointed,
and its DMA is bounded by the arena discipline (c1) alone, with the notice. That is the decided
relaxation; the full I-14 guarantee is claimed only on `Remapping`.

No step ever returns arena memory to general use. Every refusal leaves bus mastering off and prints
one line naming the step.

## 6. Bluetooth (8086:E376) (relay 513 item 3)

- **Requester ID.** A VT-d requester ID is the BDF, so two functions can't share one unless they
  enumerate at the same BDF. Step 2 checks that at runtime and refuses an alias, so Bluetooth can
  never end up in `DID_WIFI` through a shared sid.
- **Its domain.** Bluetooth is class 0x0D, which `pci::iommu_class` treats as substrate, so it stays
  in the **identity** domain with whatever bus mastering firmware left. This driver never touches it.
  OT-132's blocked-domain step would move it to a blocked domain until a Bluetooth driver binds it.
- **A shared RMRR.** An RMRR's device scope can name both CNVi functions. Then the range is
  legitimately reserved for both: it is mapped into `DID_WIFI` (step 7), and the Bluetooth driver's
  future domain must map it too. The Wi-Fi negative control (§9) probes outside `arena ∪ RMRRs`, so a
  shared range doesn't make the control pass for the wrong reason.

## 7. Traps and their dispositions (relay 513 item 4)

- **R11, an RMRR for the Wi-Fi function.** Today `DmarInfo` keeps RMRRs as bare `(base, limit)`
  pairs, and device scopes aren't parsed (`acpi/dmar_logic.rs`). So the loader can't tell the Wi-Fi's
  RMRR from the ME's.
  - *Prerequisite (part of the loader rung):* parse RMRR and DRHD device-scope entries in
    `dmar_logic`, with a hand-laid DMAR byte oracle.
  - *Then:* map only the RMRRs whose scope names the Wi-Fi BDF.
  - *Refuse* with a named line when a scope can't be resolved (a path through a bridge we can't
    walk). Never map an unscoped or foreign RMRR.
- **R12, the function under a unit we don't drive.** `iommu::init` programs one root table into every
  unit and ignores segments and DRHD scopes. So "the unit translation was enabled on" isn't one unit.
  A memory read-back of the context entry always matches what we wrote, so it can't detect this.
  - *Until scopes are parsed:* require segment 0 and every unit TES = 1 (OT-132 §3).
  - *After:* require the covering DRHD (by scope, or `INCLUDE_PCI_ALL`) to report TES = 1.
  - Refuse otherwise. The QEMU negative control is the gate evidence; this is the runtime refusal.
- **R13, a late reservation fails from fragmentation.** The refusal names the order and states that
  the device is left with bus mastering off and that no domain and no arena exist. The fix is an
  earlier reservation, not a smaller arena.

## 8. Relay 513, item by item

| Item | Was | Now |
|---|---|---|
| 1 Separation | "each domain maps only its arena"; USB assumed fenced | §3: each claim with its precondition; USB fenced only after OT-132; identity functions named as the open gap; `DID_WIFI` = arena ∪ RMRRs; the sid is removed from `connectivity_sids` |
| 2 Bind order | no step 0; a graphics copy that doesn't check enable; no failure table | §5: step 0 clears bus mastering with read-back; step 3 checks enable and state; failure table; arena one-shot |
| 3 Bluetooth | asserted from a citation | §6: runtime BDF compare and refusal; its actual domain; shared RMRR in both |
| 4 R11/R12 | symptom-only discriminators | §7: scope parsing as a prerequisite, refuse on unresolved; TES and segment checks, not a read-back |
| 5 Size | 8 MiB from an unjustified count | §1, §4: parity order 14; the largest supported peak; no runtime growth; the end guard in the allocator |
| 6 No new invariant | PASS | unchanged; the c1 witness-signature obligation and accounting are stated (§4) |

## 9. I-14

- **(a)** The arena's span table takes a leaf lock, never from an ISR. The re-point runs at bind
  under the VT-d state lock, which is already a leaf.
- **(b)** Every failure is a refusal or a take-down (§5). Nothing waits on governance.
- **(c1)** The Wi-Fi witness type and its `fence` gate. The signature discipline is checked at the
  loader gate.
- **(c2)** `DID_WIFI` maps the arena and this BDF's RMRRs, nothing else. The gate's negative control,
  on q35 + `intel-iommu` with a stand-in device in `DID_WIFI`, DMAs to an address **outside
  `arena ∪ RMRRs`** and must fault.
- **No new invariant.** B is another instance of (c1) and (c2).

## 10. Dependency chain

The chain, in order:

1. OT-132's implementation lands (VT-d in images, USB fenced, the state true to the hardware).
2. #172 lands.
3. The loader-rung dispatch. It covers:
   - DMAR scope parsing;
   - `wifi_arena` + `DID_WIFI` + the §5 bind order;
   - the RX MPDU notification;
   - mounting items 2–5.

   Its gate is the full tier plus the QEMU negative control above, and it gets a cross-family
   review.
4. One Zenbook run (rung: ALIVE).

Consolidation C is separate, after.
