<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: a DMA arena for the BE211 (OT-131), 2026-12-05, revision 4

PM ruling (2026-12-05): the arena finding in `docs/NOTE-2026-12-05-be211-groundwork.md` §5 is a real
design item. This note covers how the BE211's buffers get a fenced arena without starving xHCI, under
VT-d on the Zenbook, and what that means for I-14. It is a design only; the code comes with the
driver's loader rung.

**Revision 2** answered Depak's containment read (relay 513,
`Plans/RETURN-2026-12-05-be211-arena-design-depak.md`); §8 maps it. **Revision 3** answers his re-check
(relay 520, `Plans/RETURN-2026-12-05-pr176-arena-rev2-depak.md`). **Revision 4** answers his second
re-check (relay 530, `Plans/RETURN-2026-12-05-pr176-arena-recheck-depak.md`) and the parts of Janus's
relay 529 that reach this design (the failure contract of the domain update). One table in the OT-132
note's §12 maps all of them. It depends on OT-132
(`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`, revision 3), the work that turns VT-d on in images.
Before OT-132, nothing in an image is remapped. OT-132 now also provides the DMAR scope and segment
parse, the RMRR preflight, the checked re-point and its completion contract (its §4.3, §4.4, §5); this design uses them.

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
(§4) rather than growing the arena. The comment on `PARITY_16Q` in `dma_ledger_logic.rs` still says "upper bound"; a follow-up after #172 lands makes it match (relay 530 item 7).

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
  its own scenario, it runs before any Wi-Fi bind. After `iommu::init` writes the initial identity
  entry, the only writer of the Wi-Fi context entry is the Wi-Fi bind.

## 4. Design B

**Reservation.**
- `wifi_arena::init(pages)` reserves one naturally aligned buddy block. It is **one-shot, with no
  release and no growth path**: the arena is a boot-time fact (the `graphics_arena::init`
  precedent).
- It reuses `dma_arena_logic::{SpanTable, validate}` and has its own witness type (`WifiDmaAddr`).
  **Every Wi-Fi descriptor-programming function takes that witness, never a raw `PhysAddr`.** The
  loader gate checks that with a grep (ADR-045's MAJOR-2 obligation, repeated for this path).
- **The 4 GiB end rule lives in the allocator**, not only in the ledger simulation. `init`
  **always** registers `covered − 1` pages with the span table, whether or not the block ends on a
  4 GiB line, so there is no stored condition to get wrong: `alloc_span` never hands out the last
  page (groundwork note, finding B; relay 513 §5). **`wifi_arena::fence` validates against the same
  `covered − 1` bound**, one constant for both, so a raw address in the withheld page can't mint a
  witness either (relays 520 and 530, §5c). It costs one page. `ring_logic::check_dma` stays the
  device-side backstop.

**Size.** Order 14 (64 MiB), reserved at bind early in boot, right after `iommu::init` (OT-132 puts
that first). A 64 MiB contiguous block may not be free by then; step 6 refuses (R13), and the loader
dispatch names that as a **feature risk**, so a failed reservation isn't read as a code bug. **The largest peak supported is the arena's usable page count**, 16383 (one page withheld). A rung whose ledger peak exceeds it refuses at bind; it never retries a larger arena. A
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
| 0 | Remove the sid from `connectivity_sids` (§3). Read COMMAND; **write it with bus mastering clear** (the R14 COMMAND helper: a dword with a zero STATUS half); read back. Then the quiesce (below), which does **the one FLR** if the function advertises it, and re-checks bus mastering after it | bus mastering still set after the quiesce: **uncontained** (see the failure table); or the quiesce refuses |
| 1 | Identity probe (OT-131 item 1) | verdict isn't `PINNED-IMAGE-MATCHES` |
| 2 | Bluetooth check: enumerate `8086:E376`; compare BDFs (§6) | the BT BDF equals the Wi-Fi BDF |
| 3 | Branch on `dma_isolation::state()` (OT-132 §3). `Remapping` (every unit TES = 1, every invalidation completed): continue with steps 4–7. `NotDriven` or `NoIommu` (J.c.'s rule, CLAUDE.md I-14): **skip steps 4, 5 and 7**, arena-only with the plain notice (the device is not hardware-contained on this path, below). | the state is `Unreadable` or `RemapFailed`. Not a literal copy of `fence_graphics_source_id`, which checks only that VT-d state exists |
| 4 | R12: find the **covering DRHD** from OT-132's scope parse: the unit whose segment equals the device's segment (0, the only one we enumerate) and whose scope names this BDF, else the segment-0 unit with `INCLUDE_PCI_ALL`. Require its `TES = 1` (§7, R12) | no covering unit, more than one, a covering unit in another segment, or its `TES = 0` |
| 5 | Take the RMRRs whose scope names this BDF (R11), each already through OT-132's preflight (aligned, reserved, inside identity coverage). OT-132 §5's usable-RAM row refuses any RMRR in usable RAM before any arena is carved (as built, deviation D2: it reserves nothing, it refuses), so `wifi_arena` (step 6), which comes from usable RAM, can't overlap one; step 7 re-checks it anyway | a scope can't be resolved, or an RMRR overlaps `dma_arena`, `graphics_arena` or allocator memory (governance, tensors) |
| 6 | `wifi_arena::init` (order 14) | the block can't be had (R13) |
| 7 | Re-check this BDF's RMRRs against the now-reserved `wifi_arena` (none may overlap it). Build `DID_WIFI` = arena ∪ those RMRRs **outside the VT-d state lock**; then, under it, re-check the state and re-point the sid with OT-132's checked update (§4.3 there: not present first, invalidate, new entry, invalidate; every invalidation checked by OT-132 §4.4's completion contract on every unit; any failure clears `P` and runs a cleanup round) | an overlap, the domain build fails, or any invalidation fails (the failure table: refused, or `vtd-unconfirmed`) |
| 8 | Allocate everything in the ledger from the arena; every address through the arena's `fence` and `ring_logic::check_dma` | an allocation fails, or the peak exceeds the arena |
| 9 | Build the context info and scratch; **grant bus mastering**; kick | — |
| 10 | At ALIVE, free the boot image and IML back to the **arena** | — |

**The step-0 quiesce.** Clearing bus mastering stops new requests but doesn't stop a running MAC,
and doesn't recall a write already posted. The BE211 has no firmware of ours yet, so the only DMA it
could have in flight is a UEFI driver's. Step 0 runs this, in order, before the identity probe:

1. **Map BAR0 with memory decode on, and read two bits only**, `mac-clk` and `init-done` (the
   probe's line-5 bits; groundwork note item 1). Bus mastering is off (or reported), so this read
   can't start DMA. The full identity probe stays step 1.
2. **If FLR is advertised (PCIe DevCap): the one FLR.** `COMMAND.MEM` is 1 from (1). Start the FLR,
   wait 100 ms, then read COMMAND: an FLR resets it, so **`MEM = 0` is the evidence the reset took**.
   If `MEM` still reads 1, the FLR didn't take; continue as if there were no FLR. After a verified
   FLR: write COMMAND (memory decode on, bus mastering off) and read bus mastering back.
3. **No FLR, or an FLR that didn't take:** the two bits must read the MAC as not initialised. That is
   evidence no DMA engine was running, not a proof that an already posted write has left the fabric;
   it is the residual this design accepts. If the MAC is up, refuse (bus mastering off).
4. If bus mastering still reads set after this, the function is **uncontained** (the first row of
   each failure table below).

**The FLR and Bluetooth.** PCIe FLR is function-scoped, so a compliant CNVi resets only the Wi-Fi
function. One that reset the shared block would take Bluetooth's state with it; the Zenbook run reads
the Bluetooth census line after the Wi-Fi bind to see which (§6).

**What each failure leaves, on `Remapping`:**

| Failed at | Device / domain | Bus mastering | Arena |
|---|---|---|---|
| 0, bus mastering won't clear even after FLR | identity | **set, or unknown (reads all ones)** | not reserved |
| 0 (quiesce) – 5 | identity | off | not reserved |
| 6 | identity | off | not reserved |
| 7, domain build | identity | off | **reserved; never freed** |
| 7, an invalidation failed (either round, timeout or error result); the cleanup round completed | **not present**, caches confirmed clear | off | reserved; never freed; `DID_WIFI`'s tables retained |
| 7, an invalidation failed, and the cleanup round also failed on a unit | **not present in memory; that unit's caches unconfirmed** (old identity or new translation may remain): `vtd-unconfirmed` (OT-132 §4.3) | off, **never granted this boot** | reserved; never freed; `DID_WIFI`'s tables retained |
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
other refusal leaves bus mastering off and prints one line naming the step. **The step-3 refusal**
(`Unreadable` or `RemapFailed`) is in neither table: it leaves the device identity or physical, bus
mastering off, no arena and no domain.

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
- **The Wi-Fi FLR.** Step 0's FLR is function-scoped on a compliant device. The Zenbook run reads the
  Bluetooth function's census line (OT-132 §7) after the Wi-Fi bind; a change in it from before the
  bind means the FLR reached the shared block, and that goes in the run's RETURN.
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
  - Evidence, with the layer each case is asserted at:
    - Depak's case (unit A: segment 0, scope without `00:14.3`; unit B: segment 1, scope with it).
      Host KAT: the selector returns **no covering unit**, and OT-132's preflight maps the
      segment-1 scope to `NotDriven` (`unsupported:segment`). End to end: `NotDriven`, the notice,
      and the Wi-Fi bind taking the **arena-only** path (step 3); step 4 is never reached. A hard
      refusal here would contradict J.c.'s rule for an undriven IOMMU, so none is intended.
    - The hard refusal at step 4: every unit in segment 0 and `TES = 1` (so `Remapping`), but no
      unit's scope names `00:14.3` and none has `INCLUDE_PCI_ALL`. Host KAT: no covering unit.
      End to end: `wifi: refused (step 4: no covering unit)`, bus mastering off.
    - A unique match, and two matches (refuse).
  - The QEMU scenarios get their DMAR from a test-only hook: under a `neo-test-*` feature, the DMAR
    bytes `acpi::init` parses are replaced by a table the harness supplies, before parsing. The
    single-unit q35 negative control doesn't test this selection, and isn't claimed to.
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

Mapped in the single review table: `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md` §12, rows `520-…`
(one table for both re-checks, PM 2026-12-05).
