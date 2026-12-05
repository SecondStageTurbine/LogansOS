<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: a DMA arena for the BE211 (OT-131), 2026-12-05, revision 3

PM ruling (2026-12-05): the arena finding in `docs/NOTE-2026-12-05-be211-groundwork.md` §5 is a real
design item. This note covers how the BE211's buffers get a fenced arena without starving xHCI, under
VT-d on the Zenbook, and what that means for I-14. It is a design only; the code comes with the
driver's loader rung.

**Revision 2** answered Depak's containment read (relay 513,
`Plans/RETURN-2026-12-05-be211-arena-design-depak.md`); §8 maps it. **Revision 3** answers his re-check
(relay 520, `Plans/RETURN-2026-12-05-pr176-arena-rev2-depak.md`); §11 maps it. It depends on OT-132
(`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`, revision 2), the work that turns VT-d on in images.
Before OT-132, nothing in an image is remapped. OT-132 now also provides the DMAR scope and segment
parse, the RMRR preflight and the checked re-point (its §4.3, §5); this design uses them.

## 1. The problem

`dma_arena` is one global arena, reserved by whichever driver calls `init` first. On the Zenbook that
is xHCI, with 128 pages (512 KiB); the RTL8125 asks for 64. `DID_FENCE` maps that arena. Today only
the RTL8125 is put into `DID_FENCE` (relay 513 §1 P1; OT-132).

The BE211 needs, page-rounded (`dma_ledger_logic::first_rungs` over the pinned firmware, RX counts
reconciled after relay 511: N − 1 on the default queue plus 6 per RX queue):

| Configuration | Peak | Freed at ALIVE | Buddy block |
|---|---|---|---|
| **reference parity, one RX queue (the justified default)** | 8800 pages (34.4 MiB) | 293 pages | **order 14, 64 MiB** |
| 16 RX queues sharing one buffer pool (the reference allocator's model) | 9505 pages (37.1 MiB) | 293 pages | order 14, 64 MiB |
| conditional: 512 RX buffers, one queue | 1082 pages (4.2 MiB) | 293 pages | order 11, 8 MiB |

The 512 row is **not justified for use** (relay 511 finding 4; trap R5). The design sizes from the
parity row. The 16-queue row is **not an upper bound** in general: it assumes the 16 queues draw from
one shared pool of N − 1 buffers (plus 6 per queue), as the reference allocator does. If each queue
posted its own N buffers the figure would be much larger; a rung that wants that refuses at bind
(§4) rather than growing the arena.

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
- **A later sweep can't pull the Wi-Fi card out of `DID_WIFI`.** OT-132 deletes
  `fence_connectivity()` (the only sweep), so no production code re-points by list. As a second
  guard, step 0 of the bind (§5) **removes the Wi-Fi sid from `connectivity_sids` on every path**,
  arena-only included, under the VT-d state lock when `STATE` exists. If the gate keeps the sweep for
  its own scenario, it runs before any Wi-Fi bind. The only writer of the Wi-Fi context entry is the
  Wi-Fi bind.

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
  can never hand out the last page (groundwork note, finding B; relay 513 §5). **`wifi_arena::fence`
  validates against the same `covered − 1` bound**, so a raw address in the withheld page can't mint
  a witness either (relay 520 §5c). `ring_logic::check_dma` stays the device-side backstop.

**Size.** Order 14 (64 MiB), reserved at bind early in boot, right after `iommu::init` (OT-132 puts
that first). A 64 MiB contiguous block may not be free by then; step 6 refuses (R13), and the loader
dispatch names that as a **feature risk**, so a failed reservation isn't read as a code bug. **The largest peak supported is the arena's page count** (16384, or 16383 with the end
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
| 0 | Remove the sid from `connectivity_sids` (§3). Read COMMAND; **write it with bus mastering clear** (the R14 COMMAND helper: a dword with a zero STATUS half); read back. If it won't clear: function-level reset if the function advertises FLR (PCIe DevCap), wait 100 ms, write and read back again. Then quiesce (below) | bus mastering still set after the FLR, or no FLR and it won't clear: **uncontained** (see the failure table); or the quiesce fails |
| 1 | Identity probe (OT-131 item 1) | verdict isn't `PINNED-IMAGE-MATCHES` |
| 2 | Bluetooth check: enumerate `8086:E376`; compare BDFs (§6) | the BT BDF equals the Wi-Fi BDF |
| 3 | Branch on `dma_isolation::state()` (OT-132 §3). `Remapping` (every unit TES = 1, every invalidation completed): continue with steps 4–7. `NotDriven` or `NoIommu` (J.c.'s rule, CLAUDE.md I-14): **skip steps 4, 5 and 7**, arena-only with the plain notice (the device is not hardware-contained on this path, below). | the state is `Unreadable` or `RemapFailed`. Not a literal copy of `fence_graphics_source_id`, which checks only that VT-d state exists |
| 4 | R12: find the **covering DRHD** from OT-132's scope parse: the unit whose segment equals the device's segment (0, the only one we enumerate) and whose scope names this BDF, else the segment-0 unit with `INCLUDE_PCI_ALL`. Require its `TES = 1` (§7, R12) | no covering unit, more than one, a covering unit in another segment, or its `TES = 0` |
| 5 | Take the RMRRs whose scope names this BDF (R11), each already through OT-132's preflight (aligned, reserved, inside identity coverage) | a scope can't be resolved, or an RMRR overlaps `dma_arena`, `graphics_arena`, `wifi_arena` or allocator memory (governance, tensors) |
| 6 | `wifi_arena::init` (order 14) | the block can't be had (R13) |
| 7 | Build `DID_WIFI` = arena ∪ this BDF's RMRRs **outside the VT-d state lock**; then, under it, re-check the state and re-point the sid with OT-132's checked update (§4.3 there: not present first, invalidate, new entry, invalidate; every invalidation's completion checked on every unit) | the domain build fails, or any invalidation doesn't complete (the entry is then left **not present**, so the card's DMA faults) |
| 8 | Allocate everything in the ledger from the arena; every address through the arena's `fence` and `ring_logic::check_dma` | an allocation fails, or the peak exceeds the arena |
| 9 | Build the context info and scratch; **grant bus mastering**; kick | — |
| 10 | At ALIVE, free the boot image and IML back to the **arena** | — |

**The step-0 quiesce.** Clearing bus mastering stops new requests but doesn't stop a running MAC.
The BE211 has no firmware of ours yet, so the only DMA it could have in flight is a UEFI driver's.
After the clear: if FLR is advertised, do it (it resets the function's DMA state; wait 100 ms, read
COMMAND back). Without FLR, the probe's line-5 bits (`mac-clk`, `init-done`; groundwork note item 1)
must read the MAC as not initialised; if the MAC is up and there is no FLR, refuse.

**What each failure leaves, on `Remapping`:**

| Failed at | Device / domain | Bus mastering | Arena |
|---|---|---|---|
| 0, bus mastering won't clear even after FLR | identity | **set, or unknown (reads all ones)** | not reserved |
| 0 (quiesce) – 5 | identity | off | not reserved |
| 6 | identity | off | not reserved |
| 7, domain build | identity | off | **reserved; never freed** |
| 7, an invalidation didn't complete | **not present** (DMA faults) | off | reserved; never freed (it may be mapped) |
| 8 | `DID_WIFI` | off | reserved; partial spans returned to the arena, never the buddy |
| 9 or later (incl. an ALIVE timeout) | `DID_WIFI` | **cleared** (device taken down) | reserved |

**On `NotDriven` or `NoIommu`** (steps 4, 5 and 7 don't run, so there is never a domain):

| Failed at | Device / domain | Bus mastering | Arena |
|---|---|---|---|
| 0, bus mastering won't clear even after FLR | identity, or physical | **set, or unknown** | not reserved |
| 0 (quiesce) – 2 | identity, or physical | off | not reserved |
| 6 | same | off | not reserved |
| 8 | same | off | reserved; partial spans returned to the arena |
| 9 or later | same | **cleared** | reserved |

**The first row of each table is not a containment.** The card still bus-masters, and nothing stops
it. The line says `wifi: UNCONTAINED: bus mastering would not clear (bdf, command=…)`, the boot never
claims I-14(c2) for the function, and the census (OT-132 §7) shows it with bus mastering set. Every
other refusal leaves bus mastering off and prints one line naming the step.

**What arena-only means.** On `NotDriven` or `NoIommu`, the addresses *the driver* hands the card
are arena-bounded (I-14(c1): the witness type and `fence`). **The card itself is not
hardware-contained**: c1 stops the kernel giving it a bad address, not the card inventing one
(`dma_arena.rs:21-25`). That is the relaxation J.c. decided, the boot says so with the notice, and the
full I-14 guarantee is claimed only on `Remapping`.

No step ever returns arena memory to general use.

## 6. Bluetooth (8086:E376) (relay 513 item 3)

- **Requester ID.** A VT-d requester ID is the BDF, so two functions can't share one unless they
  enumerate at the same BDF. Step 2 checks that at runtime and refuses an alias, so Bluetooth can
  never end up in `DID_WIFI` through a shared sid.
- **Its domain.** Bluetooth is class 0x0D, which `pci::iommu_class` treats as substrate, so it stays
  in the **identity** domain with whatever bus mastering firmware left. This driver never touches it.
  OT-132's later blocked-domain step (its §7, with an explicit class `0x0D`/`0x11` predicate) would
  move it to a blocked domain until a Bluetooth driver binds it. Until then it can reach the Wi-Fi
  arena through identity, and the census shows it.
- **An alias that isn't a duplicate BDF.** A requester ID that aliases through a bridge or a
  root-complex quirk wouldn't be caught by the BDF compare. On the Zenbook both CNVi functions are
  integrated endpoints on bus 0, where the source ID is the BDF; step 4's scope match is the second
  check (the covering DRHD's scope names this exact BDF). A DMAR whose scope for the BDF is a bridge
  path we can't walk refuses at step 5.
- **A shared RMRR.** An RMRR's device scope can name both CNVi functions. Then the range is
  legitimately reserved for both: it is mapped into `DID_WIFI` (step 7), and the Bluetooth driver's
  future domain must map it too. The Wi-Fi negative control (§9) probes outside `arena ∪ RMRRs`, so a
  shared range doesn't make the control pass for the wrong reason.

## 7. Traps and their dispositions (relay 513 item 4)

- **R11, an RMRR for the Wi-Fi function.** Today `DmarInfo` keeps RMRRs as bare `(base, limit)`
  pairs and drops their segment and scope. OT-132's implementation now keeps both, with a hand-laid
  DMAR byte oracle, and runs every RMRR through its preflight (alignment, reserved memory, identity
  coverage; OT-132 §5).
  - The loader maps only the RMRRs whose scope (segment and BDF) names the Wi-Fi function.
  - It refuses with a named line when a scope can't be resolved, or when one of those RMRRs overlaps
    `dma_arena`, `graphics_arena`, `wifi_arena` or allocator memory. Mapping it would let the card
    reach another arena or governance memory.
  - It never maps an unscoped or foreign RMRR.
- **R12, the function under a unit we don't drive.** `pci::enumerate_all` scans CF8/CFC, so every
  function it sees is segment 0, and "the function's segment is 0" checks nothing. The check that
  matters is on the **unit**:
  - the covering DRHD is the one whose **segment equals the device's** and whose scope names the BDF,
    else the segment-0 `INCLUDE_PCI_ALL` unit;
  - it must exist, be unique, and read `TES = 1`; otherwise refuse (step 4).
  - Evidence: a host KAT over hand-laid DMARs, including Depak's case (unit A: segment 0, scope
    without `00:14.3`; unit B: segment 1, scope with it), which must refuse; and a QEMU refusal
    scenario using a harness-supplied DMAR. The single-unit q35 negative control doesn't test this
    selection, and isn't claimed to.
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

- **(a)** The arena's span table takes a leaf lock, never from an ISR. The VT-d state lock is **not**
  a leaf today: `fence_source_id` allocates domain frames under it, and the frame allocator disables
  interrupts (relay 520 §9). Step 7 builds `DID_WIFI`'s tables before taking it, then takes it only to
  re-check the state and re-point, so it is held for the update and its invalidations, not a 64 MiB
  build. Neither lock is taken from an ISR or under an AI-governance lock.
- **(b)** Every failure is a refusal or a take-down (§5). Nothing waits on governance.
- **(c1)** The Wi-Fi witness type and its `fence` gate. The signature discipline is checked at the
  loader gate.
- **(c2)** `DID_WIFI` maps the arena and this BDF's RMRRs, nothing else. The gate's negative control,
  on q35 + `intel-iommu` with a stand-in device in `DID_WIFI`, DMAs to an address **outside
  `arena ∪ RMRRs`** and must fault.
- **No new invariant.** B is another instance of (c1) and (c2).

## 10. Dependency chain (unchanged; DMAR scope parsing now arrives with OT-132)

The chain, in order:

1. OT-132's implementation lands (VT-d in images, USB fenced, the state true to the hardware).
2. #172 lands.
3. The loader-rung dispatch. It covers:
   - `wifi_arena` + `DID_WIFI` + the §5 bind order;
   - the RX MPDU notification;
   - mounting items 2–5.

   Its gate is the full tier plus the QEMU negative control above, and it gets a cross-family
   review.
4. One Zenbook run (rung: ALIVE).

Consolidation C is separate, after.

## 11. Relay 520, item by item

| # | Finding | What changed |
|---|---|---|
| 1 Separation (PASS, qualified) | the sid isn't removed on the arena-only path; the sweep's snapshot race | §3, §5 step 0: the sid is removed on every path, at step 0, under the state lock; OT-132 deletes the sweep, and if a gate keeps it, it runs before any Wi-Fi bind |
| 2a Step 0 can leave bus mastering on | refusal isn't containment | §5: FLR and re-read; then an **uncontained** row in both failure tables, a named line, no I-14(c2) claim |
| 2b Step 7 invalidation unchecked | stale identity context under a granted bus master | §5 step 7: OT-132 §4.3's checked update; a timeout leaves the entry not present and refuses; its own failure-table row |
| 2c No arena-only rows | the table said `DID_WIFI` with no domain | §5: a second table for `NotDriven`/`NoIommu`, with no domain on any row |
| 2d "Bounded by c1 alone" | overclaim | §5: c1 bounds the driver's addresses; the card is not hardware-contained; the notice says so |
| 2f Clearing BM doesn't drain | in-flight DMA | §5: the step-0 quiesce (FLR, or a probe-proven idle MAC, else refuse) |
| 3 Bluetooth (PASS, qualified) | non-duplicate aliases | §6: the alias case and the scope check that covers it on the Zenbook |
| 4 R11 residual | segment, alignment, overlap | §7 R11 and §5 step 5: segment kept, OT-132's preflight, overlap with any arena or allocator memory refuses |
| 4 R12 (FAIL) | the segment check is vacuous; no KAT | §7 R12 and §5 step 4: the covering unit by segment and scope, unique, `TES = 1`; the KAT with his case and a QEMU refusal scenario |
| 5a The 16-queue "upper bound" | only under a shared pool | §1: relabelled with the assumption; not an upper bound |
| 5b Order-14 availability | a feature risk | §4: named for the loader dispatch |
| 5c The fence covers the withheld page | a witness for the last page | §4: `fence` validates against `covered − 1` |
| 9 Lock order | "already a leaf" is false | §9(a): the domain is built outside the lock; the claim corrected |
