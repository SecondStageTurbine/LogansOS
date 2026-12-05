<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: hardware DMA isolation in shipped images (OT-132), 2026-12-05, revision 2

OT-132 (found by Depak in relay 513 §1, verified by the PM on `main`): I-14(c2), the IOMMU fence, is
proven in test scenarios but not delivered in any image. This note is the design. No code is written
until it is reviewed (PM, 2026-12-05). It needs a Zenbook proof run with J.c. (§8).

**Revision 2** answers Janus's review (relay 519,
`Plans/RETURN-2026-12-05-pr176-ot132-design-janus.md`, read at `5640c999`). §12 maps each of his ten
items to what changed, or why it didn't. Line references to code are at `main` `f22d859e4`.

## 1. Today, on `main`

- **`vtd` is in no image.** `kernel/Cargo.toml`'s `vtd` feature is pulled in only by `neo-test-*`
  features. `product`, `desktop` and `PRODUCT_IMAGE_KERNEL_FEATURES` (`tools/xtask/src/main.rs:8520`,
  image A) don't carry it. A shipped image never turns the IOMMU on.
- **Every DMA driver starts before the IOMMU.** `iommu::init` runs at `main.rs:842`. Before it:
  - `drivers::block::init()` (`:799`) probes virtio-blk, AHCI and NVMe; they set bus mastering
    (`virtio_blk.rs:285`, `ahci.rs:149`, `nvme.rs:145`) and NVMe and AHCI issue Identify;
  - `drivers::net::init()` (`:812`): virtio-net sets bus mastering (`virtio_net.rs:177`);
  - `drivers::usb::init()` (`:814`): `xhci::bring_up` sets bus mastering at once (`xhci.rs:624`),
    before its BIOS handoff (`:651`).
- **The handoffs don't report failure.** `xhci::legacy_handoff` (`xhci.rs:801`) and
  `silicon::legacy_handoff` (`xhci_silicon.rs:413`) return `()`. The generic one logs `bios-owned` and
  carries on; the silicon one waits 500 ms, then **forces** OS ownership and carries on.
- **`iommu::init` takes every capability from unit 0** (`iommu/mod.rs:412-429`: AGAW, coherence,
  1 GiB pages) and installs one root table on every unit. It reports success if **any** unit
  enabled (`any_enabled`, `:486-511`), and `enabled()` is `.any(...)` (`:514-524`).
- **Invalidation never fails.** `invalidate_context_global` and `invalidate_iotlb_global`
  (`:276-298`) spin `SPIN_MAX` and return `()` whether or not `CCMD.ICC` / `IOTLB.IVT` cleared.
  `repoint` (`:657-689`) writes a **live** context entry in two stores (low then high), invalidates,
  and returns `true` regardless.
- **Faults are only polled by tests.** Fault MSI is masked (`:303-305`); `poll_faults` (`:693-701`)
  has no production caller.
- **RMRRs are bare ranges.** `DmarInfo` keeps `(base, limit)` pairs and drops each RMRR's and DRHD's
  segment and device scope (`acpi/dmar.rs:26-33`); `dmar_logic` has the field extractors
  (`rmrr_segment`, `drhd_segment`) but nothing keeps them.
- **The identity domain covers the low 512 GiB** with 1 GiB pages (`iommu/mod.rs:145-166`).
- **Nothing moves USB out of the identity domain.** `fence_connectivity()` has no production caller.
  Only the RTL8125 fences itself (`rtl8125::vtd_fence`, `rtl8125.rs:399-405`), and it checks
  `iommu::enabled()`, the any-unit test.
- **Every USB DMA buffer is already in the fenced arena** (`DmaBuffer::alloc_in_arena`, each address
  through `dma_arena::fence`). Moving xHCI into `DID_FENCE` breaks no buffer it uses.
- **#171 (machine-wide isolation state, cleared, not yet landed)** classifies the machine from the
  tables (no DMAR and no IVRS → `NoIommu`; unreadable → `Unreadable`; IVRS, or DMAR without `vtd` →
  `NotDriven`) and says `Remapping` for "DMAR and `vtd` built". §3 adds the hardware outcome.

## 2. Order at boot

The new order, top to bottom (all under `vtd` unless stated):

1. `acpi::init` (unchanged, `main.rs:758-765`): reads DMAR. **New:** keeps each DRHD's segment,
   `INCLUDE_PCI_ALL` and scope, and each RMRR's segment, scope and range (§5).
2. `dma_isolation::init` (#171): classifies the machine from the tables.
3. **New: `usb::quiesce_all()`**, under `usb-host` and `vtd`: hand off, halt and stop every USB host
   controller on the bus (§4.1). This is the Linux early-handoff principle
   (`drivers/usb/host/pci-quirks.c`, a PCI class fixup over every USB controller, before the IOMMU is
   enabled; §11): after it, no USB controller needs firmware's DMA, so none needs identity.
4. **`iommu::init` moves here: before `arch::x86_64::smp::init_bsp_apic()` and
   `drivers::block::init()`** (`main.rs:792-799`), so before virtio-blk, AHCI, NVMe, every net driver
   and USB. It needs only the frame allocator, the HHDM and the cached DMAR, all live by step 1.
5. `dma_isolation` **records the outcome** once (§3).
6. `drivers::block::init()`, `drivers::net::init()`, `drivers::usb::init()`, the RTL8125, and the rest,
   in today's order. Each physical connectivity driver that bus-masters **fences itself at bind**
   (§4.2, the RTL8125 pattern). Storage and paravirtual devices stay identity (§6).

`fence_connectivity()` is deleted in the implementation PR, or kept only for the gate scenario that
uses it. It would be a second writer of the same context entries (relay 513 §1 P3).

With `vtd` off, none of steps 3–5 is compiled and the order is today's (§9).

## 3. The isolation state follows the hardware

`dma_isolation::state()` (#171) answers "may this driver start DMA, and how?". After OT-132 it is the
table classification refined by what `iommu::init` actually did. The decision is one pure function,
`vtd_logic::outcome(table_class, init, &[UnitReadback])`, host-tested on every row below.

| Tables (#171) | What `iommu::init` found / did | State | Reason shown |
|---|---|---|---|
| no DMAR, no IVRS | not run | `NoIommu` | `no-iommu-table` (absent, or VT-d off in firmware setup) |
| unreadable or ambiguous | not run | `Unreadable` | `tables-unreadable` |
| IVRS (AMD) | not run | `NotDriven` | `amd-vi-not-driven` |
| DMAR, image without `vtd` | not compiled | `NotDriven` | `vtd-not-built` |
| DMAR | units incompatible (§3.1) or an allocation failed, **before any `TE` write**, and every unit reads `TES = 0` | `NotDriven` | `unsupported:<what>` or `alloc` |
| DMAR | an RMRR is in usable RAM that is already handed out (§5) | `Unreadable` | `rmrr-conflict` (the tables and the memory map disagree: "ambiguous") |
| DMAR | an enable, invalidation or PMR step failed after a `TE` write; the failure path disabled every unit and every unit then reads `TES = 0` | `NotDriven` | `startup-failed:<step>` |
| DMAR | any unit reads `TES = 1` after the failure path | `RemapFailed` | `remap-failed:<unit>` |
| DMAR | every unit `TES = 1`, every invalidation completed, PMRs off, preflight passed | `Remapping` | — |

- A missing DMAR is never `NotDriven`, and a damaged table is never relabelled as undriven: the table
  class comes from #171 and `iommu::init` can only refine a `DMAR` row.
- **No partial enable survives.** Translation on some units and off on others is never a final state:
  it ends as `NotDriven` (all proven off) or `RemapFailed`. So there is no "successful units keep
  identity, failed units stay physical" case to describe.
- The state is written once, before step 6 of §2, and never upgraded.
- `iommu::enabled()` becomes "every unit `TES = 1`". Every consumer that decides DMA (the RTL8125's
  `vtd_fence`, the xHCI bind, the graphics narrowing, the Wi-Fi bind) reads `dma_isolation::state()`
  instead (§6).

### 3.1 Several units

`iommu::init` reads every unit's `CAP`/`ECAP` before writing anything and computes:
- the AGAW from the **intersection** of every unit's `SAGAW`;
- 1 GiB second-level pages required on **every** unit;
- coherence: page-table writes are flushed (`clflush`) unless **every** unit is coherent;
- `MGAW` on every unit at least the identity's 39 bits.

Any mismatch aborts **before any `TE` write**: `NotDriven`, reason `unsupported:<field>:<unit>`. The
same root table is installed only on units that passed.

### 3.2 Firmware state at entry

Before programming anything, for each unit (Linux and FreeBSD do the same; §11):
- **Translation already on** (`GSTS.TES = 1`; firmware pre-boot DMA protection): disable it, wait for
  `TES = 0`, then continue. A unit that won't clear is `RemapFailed`. We never adopt tables we didn't
  build.
- **Protected memory regions** (`PMEN.EPM = 1`): cleared **after** our translation is on, and
  `PMEN.PRS` must read 0. Otherwise `startup-failed:pmr`. While a PMR is enabled, DMA into it is
  blocked even under identity, so it would break a device we claim works.
- The DMAR's `DMA_CTRL_PLATFORM_OPT_IN` flag is printed (firmware asks the OS to keep DMA protection
  on). It doesn't change the decision.

## 4. USB

### 4.1 Quiesce every USB host controller first (§2 step 3)

For every function with class `0x0C`, subclass `0x03` (xHCI and EHCI; UHCI/OHCI are not present on
any target and are left alone with a line), bound later or not:

| Step | Action | Pass condition, read back | On failure |
|---|---|---|---|
| Q1 | memory decode on, bus mastering left as found; map the BAR | — | `quiesce: bar` |
| Q2 | xHCI: USBLEGSUP handoff (request OS-owned, wait at least 500 ms) | `BIOS owned = 0` and `OS owned = 1` | force it (Linux does too, `pci-quirks.c` "BIOS bug?"), then require the same read-back; verdict `forced` |
| Q3 | xHCI: disable every SMI source in USBLEGCTLSTS and clear the event bits | the SMI-enable bits read 0 | `quiesce: smi` |
| Q4 | halt: clear `USBCMD.RS` and interrupt enables | `USBSTS.HCH = 1` within the spec's 16 ms (we wait 50 ms) | `quiesce: halt` |
| Q5 | clear bus mastering, MSI enable and MSI-X enable; INTx off (COMMAND dword with a zero STATUS half, the R14 helper) | COMMAND `BME = 0`, MSI/MSI-X enable = 0 | `quiesce: bme` |

EHCI follows the same shape with its own registers (USBLEGSUP in config space, `USBCMD.RS`,
`USBSTS.HCHalted`).

**Why this order.** The xHCI 1.2 specification (§4.22.1 handoff, §4.23.1 and §5.4.1 reset scope,
§4.21.2 HCHalted before clearing bus mastering) has the controller halted before bus mastering is
cleared, so no transfer is in flight when it is. HCRST later doesn't reset PCI config (COMMAND, MSI)
or the legacy capability, which is why Q3 and Q5 read them back explicitly.

**What it proves, and what it doesn't.** A halted controller with bus mastering off issues no new
DMA. A request already posted on the fabric can't be recalled, but Q4 comes first, so the controller
had stopped its schedule before Q5. A forced handoff is not BIOS acknowledgement. It is accepted only
because Q3 and Q4 read back an SMI-disabled, halted controller.

**A controller that fails any step** is left with bus mastering off if Q5 got that far, and is
**never bound**. Its line says which step failed. If Q5 itself fails (bus mastering won't clear), the
controller is reported `uncontained` and the boot can't claim I-14(c2) for that function (§6).

**The unbound controllers** (the Zenbook's second xHCI) end here: halted, bus mastering off, SMIs off.
`iommu::init` then puts every quiesced and unbound USB controller in a **blocked domain** (a context
entry with an empty second-level table, `DID_BLOCKED`), so if anything turns its bus mastering back
on, its DMA faults. Nothing needs firmware DMA from them any more, so blocking them is safe. This is
the part of the old "next step" that the early quiesce makes coherent; §7 has the rest.

### 4.2 The bound xHCI at bind (`xhci::bring_up`, under `vtd`)

1. Map BAR0, memory decode on. Bus mastering is off (Q5); read it back.
2. The handoff is not repeated; the Q2–Q4 verdicts are printed.
3. Reset: HCRST, then wait for `HCRST = 0` and `CNR = 0` (today's `spin_until_budget`); refuse on
   timeout (today's error path).
4. **Fence, by state:**
   - `Remapping`: `iommu::fence_source_id(sid)` with the checked update (§4.3); refuse on any failure.
   - `NotDriven` or `NoIommu`: no fence; arena-only, with the notice.
   - `Unreadable` or `RemapFailed`: refuse.
5. Rings in the arena (unchanged); MSI configured (today, `xhci.rs:740-742`).
6. **Grant bus mastering.** The only place USB sets it.

A refused controller is left with memory decode on, bus mastering off, and the line
`xhci: dma refused (<reason>)`.

**EHCI** (OT-123, the Lenovo, in flight): the same steps, its own registers. On the Lenovo
(`NoIommu`) step 4 is "arena-only, notice". If OT-123 lands first, the OT-132 PR adds the quiesce and
the fence step to it.

### 4.3 The checked domain update (`fence_source_id` and every other `repoint`)

The device is already quiesced (bus mastering off, controller halted and reset). Then, under the VT-d
state lock, following the shape of Linux's `domain_context_mapping_one` / context teardown (never
rewrite a present entry in place; §11):

1. Write the entry's low word with `P = 0` (not present); `clflush` if non-coherent.
2. Invalidate the context cache, then the IOTLB, on **every unit**, and **check completion**:
   `CCMD.ICC = 0` and `IOTLB.IVT = 0` within the bound. The helpers return `Result`.
3. Write the high word (DID, AW), then the low word with the new table pointer and `P = 1`; flush.
4. Invalidate both again, checked, on every unit.
5. Return `Ok` only if every invalidation completed.

On any timeout `repoint` returns `Err`, the bind refuses, bus mastering stays off, and the domain is
not reported armed. What the entry is left as depends on **where** the timeout happened:

| Timeout at | Then | Entry left | IOTLB |
|---|---|---|---|
| step 2 (before the new entry) | stop | **not present** (step 1); the device's DMA faults | unconfirmed on that unit, but no present entry points anywhere |
| step 4 (after the new entry) | roll back: write `P = 0` again, flush, and invalidate both caches again, checked | **not present**, if the rollback's invalidations complete | confirmed clear |
| step 4, and the rollback's invalidation also times out | stop | **present or unknown** (`P = 0` was written, but no unit has confirmed it) | **unconfirmed**: may hold old identity translations |

The last row is recorded on the device as `vtd-unconfirmed`. That device's bus mastering is **never
granted** for the rest of the boot (the grant checks the mark), its line says
`<dev>: dma refused (vtd-unconfirmed unit=<k>)`, and the census shows it. That closes Janus's item 9
case (a cached identity translation surviving a timed-out invalidation while the bind grants bus
mastering): the grant waits on a completed invalidation, and a failed one never grants. Host KATs
cover a timeout at each of the three positions (the completion predicate and the rollback decision
are pure).

Domain construction (allocating the fence domain's tables) happens **before** taking the state lock
for the re-point, then the state is re-checked under it. That keeps the lock a leaf and short.

## 5. RMRRs

**What changes in the DMAR parse (§2 step 1).** `DmarInfo` keeps, for every DRHD, its segment,
`INCLUDE_PCI_ALL` and scope (bus/device/function after the path walk), and for every RMRR its
segment, scope and inclusive range. A scope path through a bridge we can't walk is kept as
`unresolved`. A hand-laid DMAR byte oracle covers DRHD and RMRR scopes, paths and segments (the
byte-oracle rule).

**Preflight, before any `TE` write** (each check prints one line):

| Check | Fail → |
|---|---|
| every RMRR is page-aligned at both ends (Linux's `rmrr_sanity_check`) | that RMRR is ignored with a line; if its scope names a non-USB device, `NotDriven` (`unsupported:rmrr-align`) |
| every RMRR whose scope names an identity-domained device lies inside the identity coverage (below 512 GiB) | `NotDriven` (`unsupported:rmrr-above-identity`) |
| every RMRR is in memory the memory map marks reserved, or, if it's in usable RAM, none of its frames is allocated; those frames are then reserved | `Unreadable` (`rmrr-conflict`), refuse |
| no RMRR overlaps `dma_arena`, `graphics_arena`, `wifi_arena` (reserved later from the allocator, so excluded by the previous row) | same row |
| every device scope is in segment 0 (we enumerate segment 0 only) | a scope in another segment: `NotDriven` (`unsupported:segment`) |

**Per device:**
- **Identity-domained devices** (storage, iGPU, everything not fenced): identity maps every RMRR
  below 512 GiB already. The preflight makes sure each one is below that.
- **USB host controllers.** Their RMRRs serve firmware's legacy USB (SMM keyboard emulation). After a
  passed quiesce (§4.1: handed off, SMIs off, halted, bus mastering off), nothing uses them; this is
  the same judgement Linux makes (`device_rmrr_is_relaxable`: USB and graphics RMRRs are not enforced
  after boot). So a USB RMRR is **never** mapped into `DID_FENCE` or the blocked domain, and is printed
  (`vtd: rmrr [base,limit] scope=00:14.0 usb: relaxed after quiesce`). A controller whose quiesce
  failed is never bound (§4.1), so it never runs fenced without its RMRR.
- **An RMRR shared by USB and another function** is relaxed for the USB function only; the other
  function keeps it through identity, or through its own domain (the Wi-Fi rule, arena note §7).
- **Governance and tensor memory** are never mapped for an RMRR's sake. They're allocator memory, and
  the preflight's usable-RAM row reserves an RMRR's frames before anyone else can have them, or
  refuses.

## 6. What each device does, per state

| Device | `Remapping` | `NotDriven` / `NoIommu` | `Unreadable` / `RemapFailed` |
|---|---|---|---|
| xHCI, bound | `DID_FENCE` (§4.2) | arena-only + notice | refused: decode on, bus mastering off |
| xHCI, unbound / any quiesced USB controller | blocked domain, bus mastering off | halted, bus mastering off (no domain) | halted, bus mastering off |
| EHCI (OT-123) | as xHCI | as xHCI | as xHCI |
| RTL8125 | `DID_FENCE` at bind | today's table: arena-only only with the `rtl8125-dma-without-iommu` opt-in, else refused | refused |
| BE211 (#176) | `DID_WIFI` | arena-only + notice (arena note §5 step 3), under J.c.'s rule; the device is not hardware-contained on this path | refused |
| virtio-net, virtio-blk | identity (paravirtual exception, below) | physical | physical |
| AHCI, NVMe (incl. behind VMD) | identity | physical | physical |
| iGPU (GOP scanout) | identity, or `DID_GRAPHICS` when narrowing is on (default off) | physical | physical |
| PS/2, I2C touchpad (PIO) | unaffected | unaffected | unaffected |

- **The RTL8125's consumer.** `vtd_fence` reads `dma_isolation::state() == Remapping` instead of
  `iommu::enabled()`, and takes `fence_source_id`'s `Result`. A machine where one unit failed is never
  `Remapping` (§3), so the RTL8125 behind it can't be "fenced" by an entry no unit walks.
- **Storage and other substrate on `Unreadable`/`RemapFailed`.** I-14 governs connectivity. Storage is
  not refused on those states (it never was); on `RemapFailed` a unit may still translate, and
  storage behind it is under whatever that unit walks. That is why `RemapFailed` is surfaced loudly
  (§8 V10) rather than treated as a normal state.
- **The paravirtual exception (virtio-net, virtio-blk).** Their "device" is the hypervisor, which
  already holds all guest memory; an IOMMU can't contain it, so they stay identity under `Remapping`.
  `pci::iommu_class` puts virtio-net in `Connectivity` because it's class `0x02`; with the sweep
  deleted that no longer moves it, and the claim "every connectivity device fences itself" is stated
  as **every physical connectivity device**. The census (§7) prints them as `identity (paravirtual)`.

## 7. What stays in the identity domain, and the census

**Zenbook** (from the October census and the OT rows):

| Function | Domain after OT-132 | Bus mastering | Why |
|---|---|---|---|
| xHCI, the bound one (`8086:E37D` or `E331`) | `DID_FENCE` | ours, after the fence | §4.2 |
| xHCI, the other one | blocked | off (quiesced) | §4.1 |
| USB4 routers `E333`/`E334` | identity | as firmware left it | no driver; class `0x0C`/`0x03`/progif `0x40`, see below |
| iGPU Xe3 `8086:B0A0` | identity (or `DID_GRAPHICS`) | firmware (GOP) | OT-63 |
| VMD `8086:B06F` (NVMe behind it) | identity | firmware | substrate; never written (the Zenbook rule) |
| Wi-Fi BE211 `8086:E340` | identity until its bind, then `DID_WIFI` | off until its bind | OT-131 |
| Bluetooth `8086:E376` | identity | as firmware left it | no driver |
| Serial-IO I2C `E350`/`E351` | identity | never set by us (PIO) | touchpad |
| NPU, ISH, audio, HECI/ME, SMBus, SPI, other PCH functions | identity | firmware | no driver |

"Other PCH functions" is not a census, so the implementation prints one: **a runtime census** after
§2 step 5, one line per function: BDF, vendor:device, class, domain (`identity` / `fence` / `blocked`
/ `graphics` / `identity (paravirtual)`), bus mastering as read now. The Zenbook run photographs it
(§8), and that photo is the exhaustive list.

**QEMU q35** (the gate's configurations, `tools/xtask/src/main.rs:17655-17755`):

| Function | When present | Domain under `intel-iommu` |
|---|---|---|
| host bridge, ICH9 LPC, SMBus | always | identity |
| VGA (std) | always | identity |
| ICH9 AHCI (`ich9-ahci` + `ide-hd`) | scenarios with an AHCI disk | identity |
| NVMe | scenarios with an NVMe disk | identity |
| virtio-blk | scenarios with a virtio disk | identity (paravirtual) |
| virtio-net (one or two) | the virtio-net scenarios | identity (paravirtual) |
| `qemu-xhci` | the new OT-132 scenario | `DID_FENCE` |
| RTL8139 (the `vtd_fence` stand-in) | the existing `vtd_fence` scenario | `DID_FENCE` |
| RTL8125 model | `rtl8125_vtd` | `DID_FENCE` |

The new scenario's command line: q35, `-device intel-iommu,intremap=off,caching-mode=on`,
`-device qemu-xhci`, `-device usb-kbd`, the AHCI boot disk; no virtio devices.

**The honest statement.** After OT-132: USB (bound: fenced; unbound: blocked), the RTL8125 where
present, and the BE211 when its driver lands are contained. Every other function is identity, which
means unrestricted. The ones with firmware-left bus mastering and no driver (the USB4 routers,
Bluetooth) are the real remaining gap.

**The next step, proposed, not in this PR.** Put every unbound function of these classes in the
blocked domain at `iommu::init`: USB4 host routers (class `0x0C`, subclass `0x03`, progif `0x40`, or
Thunderbolt `0x08`/`0x80` by vendor list) and Bluetooth (class `0x0D`, subclass `0x11`). Today's
`iommu_class` doesn't name either; the step extends it explicitly. It needs its own Zenbook run,
because a USB4 router may be running a firmware tunnel (a dock) that blocking would cut, and it has no
quiesce sequence like §4.1. Until then they stay identity and the census shows them.

## 8. The Zenbook proof run (with J.c.)

The run follows `docs/runbook-baremetal-zenbook-s14.md`: no serial, the screen is the log, photos are
the evidence, the mirror stops when the desktop draws, and **nothing is written to the internal
disk** (image A has no log sink; no sink may be provisioned there, so a disk log is not an answer to
any row below).

**Image:** image A plus `vtd`, `dma-isolation` (#171), `boot-evidence-holds`. `fb-progress-console` is
already in image A. **Two extra boot menu entries**, built into this run's image only:
- `vtd=preflight`: does everything up to, but not including, the first `TE` write, prints the
  preflight (§8.1), holds, and boots on with `NotDriven` (`preflight-only`).
- `vtd=off`: skips `iommu::init` (`NotDriven`, `disabled-at-boot`), for comparison.

**Holds** (each 30 s, `boot-evidence-holds`, before the compositor takes the screen): after the
preflight, after the state line, after the census, and the fault hold (§8.2).

### 8.1 What the screen shows, in order

1. Per unit, **before** its `TE` write: `vtd: unit i/N base=… cap=… ecap=… gsts=… pmen=… enabling`.
   After: `vtd: unit i/N TES=… fsts=… (V3)`. A hang leaves the "enabling" line last.
2. The preflight: the framebuffer's physical range and whether identity covers it; every RMRR (range,
   segment, scope, disposition); the common AGAW and coherence.
3. The quiesce lines per USB controller (Q2–Q5 verdicts).
4. `dma: isolation=<state> reason=<reason>`.
5. The census (§7).
6. The xHCI fence line `xhci: fenced sid=0x…… did=2 inv=ok`, then the USB summary.
7. The fault hold.

### 8.2 The fault hold

`iommu::poll_faults` is called every 100 ms for 30 s, from the hold loop (process context, no ISR),
and once per hold before it ends. The hold prints a running line:
`vtd: faults=<n> overflow=<pfo> last sid=<bdf> addr=<a> reason=<code> unit=<i>`. A fault-free hold
reads `faults=0 overflow=0` **after** at least 300 polls; the line says how many polls ran, so an
unpolled zero can't pass.

### 8.3 Pass

- every unit `TES = 1`; `dma: isolation=remapping`;
- `xhci: fenced … did=2 inv=ok`;
- a USB keyboard or mouse works (the existing input hold);
- the AX88179 leases, if attached;
- the fault hold reads `faults=0` after its polls;
- the census matches §7's table (any extra function is added to it).

### 8.4 Failure modes and discriminators

| # | Screen shows | Meaning | Discriminator, and next |
|---|---|---|---|
| V1 | `isolation=no-iommu reason=no-iommu-table` | no DMAR: VT-d off in setup (or absent) | the ACPI table list line shows no DMAR; J.c. turns VT-d on in setup. A *damaged* DMAR reads `tables-unreadable` instead, a different line |
| V2 | `reason=unsupported:<field>:<unit>` | the units lack, or disagree on, what identity needs | the per-unit cap line names the field; design change (4 KiB identity, or per-unit AGAW). USB runs arena-only + notice meanwhile (J.c.'s rule) |
| V3 | `TES=0` on a unit after enabling | translation didn't start there | the line's `gsts`/`fsts` and the unit index; the run ends `startup-failed:te` or `remap-failed` |
| V4 | the screen stops at a unit's `enabling` line | a device's DMA hung or the unit wedged when translation turned on | the last line names the unit. J.c. reboots into `vtd=preflight`: its framebuffer and RMRR lines (and the census, which it also prints) show what that unit covers. A bounded wait (`SPIN_MAX`) on every status bit turns a slow unit into `startup-failed:te` rather than a hang, so a true hang means the CPU itself stalled (a DMA write to something live); the preflight boot is the next-boot discriminator |
| V5 | a fault on the bound xHCI's sid, outside the arena, in the fault hold | something the controller does still targets memory outside `dma_arena` | the line gives the address; the preflight's RMRR list says whether it's a USB RMRR (then the quiesce didn't take: the Q2–Q4 lines show which step read back wrong), else an escaped descriptor (V6). Disposition: the controller's DMA is refused on the next build until explained; never map the RMRR into `DID_FENCE` |
| V6 | a fault on the xHCI's sid inside normal RAM | a USB buffer escaped the arena | the fault address against the allocation log: the PR adds a debug line per `DmaBuffer` allocation (`usb: dma buf <addr>+<len> <owner>`, under `boot-evidence-holds`), so the address names its owner, or names none (then it's not our allocation: firmware) |
| V7 | `isolation=not-driven` with no V1–V3 line | a failure the table names: the reason field says which (`alloc`, `startup-failed:<step>`, `unsupported:…`) | the reason names the step; with none of those, the state wiring is wrong (a code bug) |
| V8 | the screen goes black as a unit enables | the iGPU's scanout isn't covered | the preflight line printed **before** `TE` shows the framebuffer range and coverage; the preflight refuses `TE` (`unsupported:fb-above-identity`) if it isn't covered, so a black screen with a covered framebuffer is a different cause: J.c. reboots into `vtd=preflight` and photographs the RMRR list (a graphics RMRR above the coverage, or a PMR) |
| V9 | USB works but `faults` > 0 on another sid | some other function faulted | the sid names the function; the census gives its domain. Causes: an identity device above 512 GiB, a context the unit doesn't walk (a unit-scope mismatch), a PMR left on (`pmen` line). Each has its own line to check |
| V10 | `isolation=remap-failed` | a unit kept `TES = 1` after the failure path, or firmware left it on and it wouldn't clear | the unit line's `gsts` before our first write; J.c. checks the firmware's DMA-protection setting. Storage is not refused on this state (§6), so the boot still reaches the screen |

**What the run can't prove** on silicon: that an errant xHCI DMA outside the arena faults. That's the
QEMU scenarios' negative controls (§10).

## 9. Turning `vtd` on, and the kill-switch

**Where `vtd` goes.** `"vtd"` (and `"dma-isolation"` once #171 lands) is added to
`PRODUCT_IMAGE_KERNEL_FEATURES` (`tools/xtask/src/main.rs:8520`), **not** to Cargo's `desktop`.
`desktop` composes `product`, and image A selects `desktop` (`:8521`); putting `vtd` in `desktop` would
make a `vtd`-off desktop build impossible, since Cargo features only add. An xtask test asserts the
image list has `vtd` and `desktop` doesn't.

**The previous layer** is `main` with #171 landed and without the OT-132 PR. **The rollback build** is
image A's feature list minus `vtd`.

**Proof recipe (in the PR, re-runnable):**
1. **Structural.** Every new action in the PR is inside `#[cfg(feature = "vtd")]` code or a function
   only `vtd` code calls. An xtask check lists every hunk of the PR's diff outside `cfg(vtd)` items and
   fails unless each is in a named allow-list in the PR body (expected: none in kernel code, plus the
   xtask feature-list line and its test).
2. **Binary.** Build the rollback kernel at the PR head and at the previous layer with the same pinned
   toolchain (`rust-toolchain.toml`), the same profile and the same `NEO_BUILD_ID` (`main.rs:660-664`).
   Compare `objdump -d --no-show-raw-insn` of `.text` with addresses normalised, and `.rodata`'s string
   table. The only allowed difference is panic `Location` line numbers in files the PR edited; the PR
   lists them. Anything else fails the recipe.
3. **Behavioural.** The full tier runs the rollback features on the existing scenarios (it already
   does: no gate scenario turns on `vtd` except the VT-d ones). Their pass is the evidence that the
   `vtd`-off boot, USB and storage are unchanged.
4. **Runtime "no DMAR" is not the kill-switch.** With `vtd` built and no DMAR, the boot runs extra
   discovery and lines; it is a different, tested state (`NoIommu`), not a claim of bit-equality.

## 10. Invariants, concurrency, gates

**No new invariant.** This delivers I-14(c2) in images, and §3 makes the state honest. The ledger
row's claim "full I-14 only on (c2) machines" becomes true on the Zenbook.

**Concurrency (the pitfall bank, `docs/concurrency-pitfalls.md`).** Consulted; CP-77 (bus mastering
after the DMA targets are fenced) applies and §4 enforces it. The bank has no VT-d entries, so the PR
adds three (CP-114 to CP-116, numbered when it lands):

| Class | Introduce / guard | Guard | Discriminator |
|---|---|---|---|
| Context/page-table publication and cache visibility | guards | entries written not-present first, then the new entry with `P = 1` last; `clflush` when any unit is non-coherent; a `SeqCst` fence before each invalidation (§4.3) | QEMU: prime a translation by DMAing through identity, re-point to `DID_FENCE`, DMA to the primed address: must fault (the stale-cache case, not only a cold miss) |
| Invalidation completion, all units | guards | `Result` from both invalidations, per unit; any timeout leaves the entry not present and refuses the bind | host KAT of the completion predicate; QEMU harness hook that makes the helper report a timeout on unit *k*: bus mastering stays off, the domain isn't reported armed, the device's DMA faults |
| Other writers of context entries and the state | guards (by phase) | the writers are `iommu::init`, `fence_source_id` (xHCI bind, RTL8125 bind), `fence_graphics_source_id` (graphics arm, `main.rs:866`), `identity_source_id` (tests), and the future Wi-Fi bind. All run on the BSP before AP bring-up (`main.rs:884`), under the VT-d state lock. The PR adds a check in `repoint` that APs haven't started (a flag set where AP bring-up begins): a `debug_assert!`, and a `vtd: late repoint` refusal in release builds | the assertion, plus a harness scenario that calls `repoint` after AP start and expects the refusal line |

Requester quiescence is the precondition for every re-point (§4.1, §4.2): a CPU lock orders CPU
writers, not a device mid-DMA.

**Gates.** The full tier, plus these QEMU scenarios (q35 + `intel-iommu`):
- `vtd_usb_fence`: USB enumerates and a keyboard reports with the xHCI in `DID_FENCE`; then a forced
  out-of-arena TRB faults (the negative control);
- `vtd_stale_iotlb`: the stale-cache negative control above;
- `vtd_invalidate_timeout`: the injected invalidation timeout above;
- `vtd_not_driven`: `intel-iommu` with the harness forcing an `unsupported:` abort before `TE`; USB
  arena-only, the notice printed;
- `vtd_remap_failed`: a unit left `TES = 1` by the harness; USB refused, storage still boots;
- `vtd_unbound_usb_blocked`: two `qemu-xhci` controllers; the unbound one is quiesced and blocked, and
  a harness write that re-enables its bus mastering produces a fault, not a write.

Plus the host KATs (`vtd_logic::outcome` on every §3 row; the §3.1 intersection; the DMAR scope oracle;
the RMRR preflight). Then the Zenbook run (§8). The PR gets a cross-family review (a containment
change) and, since it touches the VT-d core, a second reviewer outside the pair.

**Order (dependencies):**
1. #171 lands.
2. This note is re-reviewed.
3. The implementation PR: DMAR scopes, the order, the quiesce, the state, the checked re-point, the
   consumers, `vtd` in image A, the census and holds. Its gates are above.
4. The Zenbook run.
5. The blocked-domain step for USB4 and Bluetooth (§7).

#176's BE211 arena builds on steps 3 and 4.

## 11. Prior art and traps (VT-d and xHCI bring-up)

Read for principle only: no code is copied. GPL sources are never copied into our MPL tree.

| Source | Revision, checked 2026-12-05 | Licence | Last commit / date | What we take |
|---|---|---|---|---|
| Linux `drivers/iommu/intel/iommu.c`, `dmar.c`, `iommu.h` | `torvalds/linux` `28a23309c8e4` | GPL-2.0 | 2026-12-04 | principle only: pre-enabled translation disabled (`init_dmars`); PMRs disabled after enabling (`iommu_disable_protect_mem_regions`); `IOMMU_WAIT_OP` treats a register timeout as fatal (`panic("DMAR hardware is malfunctioning")`); a present context entry is never rewritten in place; `rmrr_sanity_check` (alignment); `device_rmrr_is_relaxable` (USB and graphics RMRRs) |
| Linux `drivers/usb/host/pci-quirks.c` | same | GPL-2.0 | same | principle only: `quirk_usb_handoff_xhci` runs on every USB controller as a PCI class fixup, before the IOMMU; on handoff timeout it forces ownership ("BIOS bug?"), disables SMIs, then halts and waits for HCHalted |
| FreeBSD `sys/x86/iommu/intel_utils.c`, `intel_drv.c`, `intel_dmar.h` | `freebsd/freebsd-src` `b50c2ed425e8` | BSD-2-Clause | 2026-12-04 | principle: `dmar_inv_ctx_glob`/`dmar_inv_iotlb_glob` return an error on timeout (`DMAR_WAIT_UNTIL`), which the caller checks; `dmar_disable_protected_regions` |
| Intel VT-d specification (doc 671081, the revision the driver cites) | not re-fetched: the download is blocked from this container (proxy 403) | Intel document | — | chapter 6 (caching and invalidation), §9 (structures), §10.4 (registers), as the driver already cites them. The reviewer checks the section numbers against the current revision |
| Intel xHCI 1.2 specification (May 2019) | as Janus cites it | Intel document | 2019-05 | §4.22.1 handoff; §4.23.1 and §5.4.1 reset scope; §4.21.2 halt before clearing bus mastering |
| Our BUILD-V THINK (`Plans/THINK-2026-06-13-phase-7.5-build-V-vtd-iommu.md`) | `main` | CC-BY-4.0 | 2026-06-13 | its V1–V7 bank, re-validated here for early init, several units and the handoff |

**Traps and where each is handled:**

| Trap | Source | Handled in | Gate / screen discriminator |
|---|---|---|---|
| T1 invalidation timeout reported as success | Linux (fatal), FreeBSD (error); our helpers return `()` | §4.3 | `vtd_invalidate_timeout`; `inv=ok` on the fence line |
| T2 stale cached translation after a re-point | VT-d ch. 6; BUILD-V V6 | §4.3 | `vtd_stale_iotlb` |
| T3 rewriting a present context entry in place | Linux context mapping | §4.3 (not-present first) | `vtd_stale_iotlb` |
| T4 firmware left translation on | Linux `init_dmars`, FreeBSD | §3.2 | V10; `gsts` before our first write |
| T5 firmware PMRs left enabled | Linux, FreeBSD (both disable them) | §3.2 | the `pmen` line; V9 |
| T6 units with different capabilities | our unit-0 code | §3.1 | V2; host KAT of the intersection |
| T7 xHCI handoff timeout; SMIs still on | Linux pci-quirks; xHCI §4.22.1 | §4.1 Q2–Q3 | the Q2/Q3 lines; V5 |
| T8 bus mastering cleared while the controller runs | xHCI §4.21.2 | §4.1 Q4 before Q5 | the Q4 line |
| T9 PCI config and the legacy capability survive HCRST | xHCI §4.23.1, §5.4.1 | §4.1 Q3, Q5 | read-backs on the Q lines |
| T10 RMRR misaligned or above identity coverage | Linux `rmrr_sanity_check`; BUILD-V V2 | §5 preflight | the preflight lines; V8 |
| T11 RMRR in usable RAM | Linux (warns `FW_BUG`) | §5 preflight | `rmrr-conflict` |
| T12 a USB RMRR needed after the OS owns the controller | Linux `device_rmrr_is_relaxable` | §5 (relaxed after a passed quiesce only) | V5 |
| T13 a device DMAing before any domain exists | our boot order | §2 | the census; the order is in code, checked by the scenarios |

## 12. The reviews, item by item: relay 519 (Janus, this note) and relay 520 (Depak, the arena note)

Rows `1`–`10` are Janus's checklist on this note; rows `520-…` are Depak's re-check of the arena note
(`Plans/RETURN-2026-12-05-pr176-arena-rev2-depak.md`, read at `98d8365d`), whose sections are cited as
"arena §n".

| # | Finding | What changed |
|---|---|---|
| 1 Order (PASS) | make the storage insertion explicit | §2 step 4: before `init_bsp_apic` and `drivers::block::init` (`main.rs:792-799`), so before virtio-blk, AHCI and NVMe |
| 2 xHCI hand-over | handoffs return `()`; a forced handoff isn't release; HCRST doesn't reset config/legacy/MSI; halt before clearing bus mastering | §4.1: an early quiesce of **every** USB controller with explicit, read-back pass conditions (Q2–Q5), halt before bus mastering is cleared, MSI/MSI-X off; a forced handoff is accepted only with SMIs-off and halted read-backs, and any failed step means the controller is never bound. §4.2: the bound xHCI resets and fences after it |
| 3 Units (PASS) | capabilities from unit 0 | §3.1: intersection of AGAW, 1 GiB on every unit, coherence across all, abort before `TE` on a mismatch |
| 4 Failure behaviour | stale policy; lost distinctions; RTL8125 bypass | at `5640c999` the policy text was stale; `98d8365d` aligned it with J.c.'s rule. This revision: §3 keeps the table classes from #171 (no DMAR stays `NoIommu`, damaged stays `Unreadable`) and gives each failure its own reason; no partial enable survives; §6 gives every class per state, including storage and the BE211 (arena-only + notice on `NotDriven`, matching the arena note, not a ban); the RTL8125 reads the state, not `enabled()` |
| 5 Identity list / blocked step | no exhaustive census; no q35 list; virtio-net; the sweep would block the handoff | §7: runtime census line per function; the q35 table and the new scenario's command line; virtio devices are a stated paravirtual exception; the early quiesce removes the handoff conflict, so quiesced unbound USB controllers are blocked in this PR; USB4 and Bluetooth get an explicit class predicate in the later step |
| 6 RMRRs | no scoped preservation; no overlap rule | §5: scopes and segments kept, a byte oracle, preflight (alignment, coverage, usable-RAM conflict, segment), per-device policy (identity keeps all; USB relaxed only after a passed quiesce, never mapped into a shared domain; governance never mapped). Scope parsing moves into this PR, so the Wi-Fi loader has it too |
| 7 Zenbook run | channels; V4/V5/V6/V8/V9 not discriminating; no fault polling | §8: runbook referenced; per-unit lines before `TE`; a `vtd=preflight` boot entry as the next-boot discriminator for a hang or black screen; the framebuffer range checked before `TE`; an allocation log for V6; a polled fault hold with a poll count; V7 and V9 list their causes. The disk restriction kept |
| 8 Kill-switch | assertion only; `desktop` can't be built without `vtd` | §9: `vtd` goes in image A's list, not `desktop`; previous layer and rollback build named; a structural, binary and behavioural recipe; runtime "no DMAR" is not the kill-switch |
| 9 Invalidation / CPUs / pitfall bank | silent timeouts; two live stores; other writers | §4.3: checked invalidation per unit, not-present-first update, a failure leaves the entry not present and refuses; §10: three new pitfall rows, each with a discriminator; the writers named and pinned to the boot phase with an assertion |
| 10 Prior art | section missing | §11: sources with revisions, licences and dates, and thirteen traps each mapped to a guard and a discriminator |
| 520-1 Separation (PASS, qualified) | the sid isn't removed on the arena-only path; the sweep's snapshot race | arena §3, arena §5 step 0: the sid is removed on every path, at step 0, under the state lock; OT-132 deletes the sweep, and if a gate keeps it, it runs before any Wi-Fi bind |
| 520-2a Step 0 can leave bus mastering on | refusal isn't containment | arena §5: FLR and re-read; then an **uncontained** row in both failure tables, a named line, no I-14(c2) claim |
| 520-2b Step 7 invalidation unchecked | stale identity context under a granted bus master | arena §5 step 7: this note's §4.3's checked update. Relay 530 found the "left not present" claim false for a timeout after the new entry: §4.3 now rolls back to not present, and when that rollback also times out records `vtd-unconfirmed` (entry present or unknown, IOTLB unconfirmed, bus mastering off, never granted); the arena failure table splits the row by position; KATs at each position |
| 520-2c No arena-only rows | the table said `DID_WIFI` with no domain | arena §5: a second table for `NotDriven`/`NoIommu`, with no domain on any row |
| 520-2d "Bounded by c1 alone" | overclaim | arena §5: c1 bounds the driver's addresses; the card is not hardware-contained; the notice says so |
| 520-2f Clearing BM doesn't drain | in-flight DMA | arena §5: the step-0 quiesce (FLR, or a probe-proven idle MAC, else refuse) |
| 520-3 Bluetooth (PASS, qualified) | non-duplicate aliases | arena §6: the alias case and the scope check that covers it on the Zenbook |
| 520-4 R11 residual | segment, alignment, overlap | arena §7 R11 and arena §5 step 5: segment kept, OT-132's preflight, overlap with any arena or allocator memory refuses |
| 520-4 R12 (FAIL) | the segment check is vacuous; no KAT | arena §7 R12 and arena §5 step 4: the covering unit by segment and scope, unique, `TES = 1`; the KAT with his case and a QEMU refusal scenario |
| 520-5a The 16-queue "upper bound" | only under a shared pool | arena §1: relabelled with the assumption; not an upper bound |
| 520-5b Order-14 availability | a feature risk | arena §4: named for the loader dispatch |
| 520-5c The fence covers the withheld page | a witness for the last page | arena §4: the last page is withheld **always** (not only on a 4 GiB line), and the span table and `fence` share one bound, `covered − 1` (relay 530 §5c) |
| 530 residuals | FLR verified? one FLR; step 0 reads the MAC bits before the probe; FLR vs. Bluetooth; R12 KAT layer; RMRR vs. `wifi_arena` at step 5; the only-writer sentence; the step-3 refusal row | arena §5 step 0 (one FLR, verified by `COMMAND.MEM` returning to 0; the no-FLR branch's limit stated; BAR0 mapped for two bits only); arena §6 (read the Bluetooth census after the Wi-Fi bind); arena §7 R12 (selector KAT, `NotDriven` end to end, a second case that hard-refuses at step 4, the DMAR-injection hook); arena §5 step 5 (cites this note's §5 row, re-checked after step 6); arena §3; arena §5 |
| 520-9 Lock order | "already a leaf" is false | arena §9(a): the domain is built outside the lock; the claim corrected |

**Where I disagree, and why:**
- **Item 6, USB RMRRs.** Janus asks for scoped preservation for every device. For USB host controllers
  this revision relaxes the RMRR instead of preserving it, after a quiesce that reads back as
  complete. Preserving it would mean mapping firmware's SMM buffer into the domain shared by every
  connectivity device, which is the broadening his item warns against, and Linux makes the same call.
  Everything else keeps its RMRRs.
- **Item 4, storage on `RemapFailed`.** Not refused: I-14 governs connectivity, and refusing storage
  would stop the boot before the screen could show why. The state is surfaced instead (V10).
