<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: hardware DMA isolation in shipped images (OT-132), 2026-12-05

OT-132 (found by Depak in relay 513 §1, verified by the PM on `main`): I-14(c2), the IOMMU fence, is
proven in test scenarios but not delivered in any image. This note is the design. No code is written
until it is reviewed (PM, 2026-12-05). It needs a Zenbook proof run with J.c. (§5).

## 1. Today, on `main`

- **`vtd` is in no image.** `kernel/Cargo.toml`'s `vtd` feature is pulled in only by `neo-test-*`
  features (`neo-test-rtl8125-vtd`, `neo-test-vtd-fence`, `neo-test-graphics-vtd-domain`, the accel
  silicon scenarios). `product`, `desktop` and `PRODUCT_IMAGE_KERNEL_FEATURES` (`tools/xtask`,
  image A) don't carry it. So a shipped image never turns the IOMMU on.
- **USB starts before the IOMMU.** `drivers::usb::init()` runs at `main.rs:814`, before
  `drivers::iommu::init()` at `:842`. `xhci::bring_up` sets bus mastering at once
  (`xhci.rs:624`, `pci::enable_memory_and_bus_mastering`), before its BIOS handoff (`:651`).
- **Nothing moves USB out of the identity domain.** `iommu::init` puts every enumerated function in
  the identity domain (GPA = HPA over the low 512 GiB, `iommu/mod.rs:149-166, 455-474`).
  `fence_connectivity()` has no production caller. Only the RTL8125 fences itself
  (`rtl8125::bind_containment` → `iommu::fence_source_id`, after `iommu::init`).
- **Every USB DMA buffer is already in the fenced arena.** Every `DmaBuffer` the USB stack
  allocates is `alloc_in_arena`: 12 in `xhci.rs`, the class drivers (`hid_*`, `msc`, `cdc_ecm`) and
  `mt7601u`. Each TRB/context address passes `dma_arena::fence` (a `FencedDmaAddr`). So moving xHCI
  into `DID_FENCE` (which maps exactly that arena) breaks no buffer it uses.
- **#171 (machine-wide isolation state, cleared, not yet landed)** decides `Remapping` from "a DMAR
  exists and `vtd` is built". It doesn't look at whether `iommu::init` actually enabled
  translation. §3 closes that gap.

## 2. The design

### 2.1 Order at boot

1. `dma_isolation::init` (#171) reads the tables.
2. **`iommu::init` moves before every DMA-capable driver**: before `drivers::net::init`,
   `drivers::usb::init`, and the touchpad (which is PIO-only, but keeping one rule is simpler).
   Nothing in `iommu::init` depends on those drivers: it enumerates PCI itself.
3. `dma_isolation` **records the outcome** (§3): `Remapping` only if translation enabled on every DRHD unit; `NotDriven` only if every unit was proven left with translation off; otherwise `RemapFailed`, which refuses.
   **every** DRHD unit. Otherwise `NotDriven`.
4. The drivers start. Each one that bus-masters **fences itself at bind**, the RTL8125 pattern, and
   none relies on a later sweep.

`fence_connectivity()` stays without a caller. It would be a second writer of the same context
entries (relay 513 §1 P3), and a later sweep would race a driver's own fence. It is deleted in the
implementation PR, or kept only for the gate scenario that uses it.

### 2.2 xHCI at bind (the USB half of OT-132)

In `xhci::bring_up`, under `vtd`, replacing the immediate `enable_memory_and_bus_mastering`:

1. Enable memory decode only. Map BAR0.
2. **Hand off from the BIOS first** (USBLEGSUP), while the controller is still in the identity
   domain. BIOS SMM USB emulation may be mid-DMA into its own reserved memory (often an RMRR scoped to
   the USB controllers), and identity still covers that memory. Wait for BIOS-owned to clear, as today.
3. **Clear bus mastering.** Read COMMAND back and refuse if the bit didn't clear. From here the
   controller can start no DMA.
4. Reset the controller (HCRST, as today), so nothing from the BIOS's schedule survives.
5. **Fence, by state** (§2.4, §3):
   - `Remapping`: `iommu::fence_source_id(sid)`; refuse if it fails.
   - `NotDriven` or `NoIommu`: no fence; arena-only, with the notice.
   - `Unreadable` or `RemapFailed`: refuse.
6. Build the rings in the arena (unchanged), then **grant bus mastering**. That is the only place
   USB sets it.

**Without `vtd`, or with state `NoIommu`:** today's path (arena-only, I-14(c1)), with #171's notice.

**With state `NotDriven`** (an IOMMU we don't drive, or one proven fully off after a failed start, §3):
today's path, arena-only (I-14(c1)) with the plain notice, under J.c.'s rule (§6).

**With state `Unreadable` or `RemapFailed`:** USB DMA is refused. The controller is left with memory
decode on and bus mastering off.

**The second xHCI.** The Zenbook has two: `8086:E37D` (PCH, the USB-A ports) and `8086:E331`
(Type-C/TCSS). `silicon::census_and_choose` binds one. The other is not bound, so it stays in the
identity domain with whatever bus mastering firmware left. See §4.

**EHCI** (OT-123, the Lenovo, in flight) follows the same bind order when it bus-masters. On the
Lenovo (no IOMMU) the order costs nothing.

### 2.3 Turning `vtd` on in images

- Add `"vtd"` to the kernel's `desktop` feature list (which `product` image A composes), together
  with `"dma-isolation"` once #171 lands. One place, so a desktop image and image A agree.
- **Kill-switch:** without `vtd`, nothing changes from today (the feature already compiles the driver
  out). With `vtd` but no DMAR, `iommu::init` returns `false` and logs `no DMAR`, and the boot is
  today's.
- **Effect on the other machines** (from `Plans/NOTE-2026-10-22-driver-coverage.md` and the OT rows):

| Machine | IOMMU | `iommu::init` | State | USB | Other DMA |
|---|---|---|---|---|---|
| Zenbook S14 | VT-d (DMAR) | enables | `Remapping` | fenced (§2.2) | identity, see §4 |
| Main PC (AMD) | AMD-Vi (IVRS) | `no DMAR` → false | `NotDriven` | arena-only + notice (J.c.'s rule, §6) | RTL8125: arena-only, as today |
| Lenovo 80E3 | none | `no DMAR` | `NoIommu` | arena-only + notice | — |
| QEMU q35, default | none | `no DMAR` | `NoIommu` | arena-only + notice | gate unchanged |
| QEMU q35 + `intel-iommu` | VT-d | enables | `Remapping` | fenced | the existing `vtd_fence` / `rtl8125_vtd` scenarios |

- **The AMD row follows J.c.'s rule (§6):** an IOMMU we don't drive runs like no IOMMU, with the
  fenced arena and the notice, until the AMD-Vi work lands.

### 2.4 What a boot does if VT-d fails

`iommu::init` returns `false` in five ways, all logged today:
- no DMAR;
- no DRHD;
- no supported AGAW;
- no 1 GiB pages;
- an allocation failure.

There is also a sixth case: init returns `true` because at least one unit enabled, but a unit ended
with TES = 0.

Which state a failed start maps to, and what each state does:

| What happened | State | DMA |
|---|---|---|
| `iommu::init` stopped before programming any unit (no DMAR, no DRHD, no AGAW, no 1 GiB pages, an allocation failure), **and** every DRHD unit reads `GSTS.TES = 0` | `NotDriven` | arena-only + the notice (J.c.'s rule) |
| some unit enabled and some didn't; the failure path disabled every unit, and every unit then reads `TES = 0` | `NotDriven` | arena-only + the notice |
| any unit still reads `TES = 1` after the failure path: firmware left translation on, or a disable didn't take | `RemapFailed` | **refused**: a device may be walking tables we didn't finish or don't own |
| every unit `TES = 1` | `Remapping` | fenced (§2.2) |

Per device on the two relaxed and refused outcomes:

| Device | `NotDriven` | `RemapFailed` |
|---|---|---|
| xHCI (USB) | arena-only, notice | refused: decode on, bus mastering off, line `xhci: dma refused (isolation=remap-failed)` |
| RTL8125 | arena-only, as today | refused |
| BE211 | arena-only, at its bind (#176) | refused |
| internal keyboard (PS/2), touchpad (I2C, PIO) | unaffected | unaffected |
| NVMe behind VMD, iGPU scanout | unaffected | unaffected (firmware substrate; their DMA is outside this rule) |

**How the code proves "fully off".** `NotDriven` after a failed start is decided from hardware
reads, not from which branch of `iommu::init` returned:

1. On any failure after the first `enable_unit`, the failure path calls the existing `disable()` on
   **every** unit (it clears `GCMD.TE` and waits for `GSTS.TES` to clear, bounded by `SPIN_MAX`).
2. Then, for every DRHD base in the DMAR (mapped already, or mapped now if init stopped before
   mapping), it reads `GSTS` once more.
3. A pure function, `vtd_logic::outcome(init_ok, &[tes_per_unit]) -> Isolation`, makes the
   decision: `Remapping` iff `init_ok` and all `TES = 1`; `NotDriven` iff all `TES = 0`;
   `RemapFailed` otherwise. Host KATs cover every row above, including the empty-unit list
   (`RemapFailed`) and firmware-left `TES = 1` with `init_ok = false` (`RemapFailed`).
4. "No device sits in a half-built domain" follows from step 2. With translation off on every unit,
   no context entry is walked, so DMA is physical and bounded only by the arena discipline (c1).
   That is exactly what `NotDriven` claims. The fence and Wi-Fi domains are built only after `init`
   succeeds, so a failed start never has one.
5. The state is written once, after step 2, before any driver binds (§3).

`RemapFailed` is a new state next to #171's five. It refuses like `Unreadable` but names its
different cause. It is added in the OT-132 implementation, as a follow-up to #171 and to Seat K's
notice.

## 3. The isolation state must reflect the hardware

`dma_isolation::state()` (#171) answers "may this driver start DMA?". It must be true to what the
IOMMU actually did:

- `Remapping` requires **`iommu::init` returned true and every DRHD unit reports `GSTS.TES = 1`**. A
  partial enable is disabled everywhere and then proven off (§2.4), giving `NotDriven`; if it can't be
  proven off, `RemapFailed`. Until DRHD device scopes are parsed (relay 513 §4, R12), we can't
  tell which unit covers which function, so all units must be on.
- `iommu::init` runs once. Its result is written into the state before any driver binds. The state
  is never upgraded later, so there's no window where a driver saw one state and another saw
  `Remapping`.

This changes #171's decision rule from "built" to "built and enabled". It is a follow-up to #171
after it lands, not a change inside it.

## 4. What stays in the identity domain afterwards (the Zenbook)

Every function `iommu::init` enumerates starts in identity. After this design, only bound,
bus-mastering connectivity devices leave it.

| Function | Domain after OT-132 | Bus mastering | Why |
|---|---|---|---|
| xHCI `8086:E37D` or `E331`, the one bound | **`DID_FENCE`** | ours, granted after the fence | this design |
| the other xHCI | identity | as firmware left it | not bound; the next step below |
| USB4 routers `E333`/`E334` | identity | as firmware left it | no driver |
| iGPU Xe3 `8086:B0A0` | identity (or `DID_GRAPHICS` if narrowing is on; default off) | firmware (GOP scanout) | OT-63 |
| VMD `8086:B06F` (NVMe behind it) | identity | firmware | substrate; never written (the Zenbook rule) |
| Wi-Fi BE211 `8086:E340` | identity until its driver binds, then `DID_WIFI` (#176) | firmware's, until its bind clears it | OT-131 |
| Bluetooth `8086:E376` | identity | as firmware left it | no driver |
| Serial-IO I2C `E350`/`E351` | identity | never set by us (PIO) | touchpad |
| NPU `8086:B03E`, ISH, audio (SST), HECI/ME, SMBus, SPI and the other PCH functions | identity | firmware | no driver |

**The honest statement:** after OT-132, USB, the RTL8125 (where present) and the BE211 (when its
driver lands) are fenced. Every other function is identity-mapped, which means unrestricted. The
ones with firmware-left bus mastering and no driver (the second xHCI, the USB4 routers, Bluetooth)
are the real gap.

**The next step, proposed, not part of this note's code:** at `iommu::init`, put every
**unbound connectivity-class** function (network, USB, Thunderbolt/USB4) into a **blocked** domain (a
context entry with an empty page table), so any DMA from it faults. Its driver re-points it at bind.
That is fail-closed for exactly the class I-14 governs. It needs its own Zenbook run, because a
blocked BIOS-owned controller can matter (for example, a USB4 router still running a firmware
tunnel), so it gets its own dispatch.

## 5. The Zenbook proof run (with J.c.)

**Image:** image A plus `vtd`, `dma-isolation` (#171), `fb-progress-console`, `boot-evidence-holds`.
The boot console shows the `vtd:` lines, the `dma: isolation=` line, and the xHCI fence line, then
the USB summary.

**Pass:**
- `vtd: translation ENABLED`, with TES = 1 on every unit;
- `dma: isolation=remapping`;
- `xhci: fenced sid=0x…… did=2`;
- a USB keyboard or mouse works (the existing input evidence hold);
- the AX88179 leases (if attached);
- the fault counter stays at 0 through the hold.

**Expected failure modes and their discriminators** (the blind-hardware rule):

| # | Screen shows | Meaning | Next |
|---|---|---|---|
| V1 | `vtd: no DMAR` | VT-d is off in firmware setup | J.c. turns it on in the ASUS setup; re-run |
| V2 | `no supported AGAW` / `1 GiB super-pages unsupported` | this unit lacks what the identity domain needs | design change (4 KiB identity mappings); USB refused meanwhile, as designed |
| V3 | `TES=false` on a unit | translation didn't start on that unit | the unit's GSTS/fault registers are printed: add them to the line (capture before we need it) |
| V4 | the boot stops after `unit base set` | something bus-mastering faulted or hung when translation turned on, before any driver | the last `vtd:` line and the fault-status line decide: an identity gap (a device DMAing above 512 GiB) or a unit-level failure |
| V5 | a VT-d fault on the xHCI's sid at an address outside the arena, right after the fence | the BIOS handoff didn't finish (SMM still DMAing to its RMRR) | print USBLEGSUP before and after; extend the handoff wait. Never map the RMRR into the shared `DID_FENCE` |
| V6 | a fault on the xHCI's sid inside normal RAM, later | a USB buffer escaped the arena | a code bug: the fault address names the allocation; the `FencedDmaAddr` discipline says where |
| V7 | `dma: isolation=not-driven` or `remap-failed` on the Zenbook with V1–V3 absent | the state/enable wiring is wrong (§3) | a code bug |
| V10 | `remap-failed` with a unit's `TES=1` that we never set | firmware left translation on at handoff (pre-boot DMA protection) | J.c. checks the firmware's DMA-protection setting; we never adopt tables we didn't build |
| V8 | the screen goes black when translation enables | the iGPU's scanout is not identity-covered | the framebuffer address vs. the 512 GiB identity range; a GOP above it would need 4 KiB identity mappings |
| V9 | USB works but the fault counter is non-zero | another, identity-mapped function faulted (an unbound controller at an address above 512 GiB) | the faulting sid names it; §4's next step |

**What the run can't prove** on silicon: that an errant xHCI DMA outside the arena faults. That's
the existing QEMU `vtd_fence` scenario's negative control (a real vIOMMU fault). The silicon run
proves the domain assignment (`did=2` read back from the context entry the unit walks), that USB
still works inside it, and the absence of faults.

## 6. The rule when the IOMMU isn't driven (decided)

J.c., 2026-12-05 (CLAUDE.md, I-14, "An IOMMU is present but not driven"): `iommu-not-driven` runs
like no IOMMU at all, **for every driver**. That means the fenced arena (I-14(c1)) and the same plain
notice. It holds until OT-132 (Intel) and the AMD-Vi work (backlog B-4) close the gap, and is
revisited the moment either lands. `tables-unreadable` refuses.

This design applies it as follows:
- **The AMD main PC** (IVRS) and an Intel image without `vtd` are `NotDriven`: arena plus notice.
- **A Zenbook whose VT-d failed to start** is `NotDriven` only when every unit is proven off (§2.4).
  Otherwise it is `RemapFailed` and refuses, like `tables-unreadable`. A half-started IOMMU is
  ambiguous in the same way unreadable tables are.
- **Once OT-132 lands on the Zenbook** (`Remapping`), the relaxation no longer applies there. That is
  the moment J.c. asked to revisit the rule.

## 7. Invariants, gates, order of work

- **No new invariant.** This delivers I-14(c2) in images, and §3 makes the state honest. The ledger
  row's claim "full I-14 only on (c2) machines" becomes true on the Zenbook.
- **Kill-switch:** the `vtd` feature, as today. A failed start is `NotDriven` (arena plus notice,
  J.c.'s rule) when every unit is proven off, and `RemapFailed` (refuse) otherwise (§2.4).
- **Concurrency pitfall bank:** the change moves an init call and adds one bind-time step under the
  existing leaf VT-d lock. CP-77 (no bus mastering before the DMA targets are fenced) is exactly what
  §2.2 enforces for xHCI. No cross-CPU code.
- **Gates:** the full tier, plus two QEMU scenarios. One is new: q35 + `intel-iommu` + `qemu-xhci`.
  It checks USB enumerates with the xHCI in `DID_FENCE`, and that a forced out-of-arena TRB faults
  (the negative control). The others cover the failed-start outcomes: `NotDriven` (q35 with `intel-iommu` forced to fail before any unit is programmed: USB arena-only, the notice printed) and `RemapFailed` (a unit left with `TES = 1` by the harness: USB refused). Then the Zenbook run (§5). It
  gets a cross-family review (a containment change).
- **Order (dependencies):**
  1. #171 lands.
  2. This note is reviewed.
  3. The implementation PR: the init order, the state follow-up, the xHCI bind, `vtd` in `desktop`.
     Its gates are above.
  4. The Zenbook run.
  5. The blocked-domain step (§4).

  #176's BE211 arena builds on steps 3 and 4.
