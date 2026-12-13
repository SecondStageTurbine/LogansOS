<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN: hardware DMA isolation in shipped images (OT-132), 2026-12-05, revision 3

OT-132 (found by Depak in relay 513 §1, verified by the PM on `main`): I-14(c2), the IOMMU fence, is
proven in test scenarios but not delivered in any image. This note is the design. No code is written
until it is reviewed (PM, 2026-12-05). It needs a Zenbook proof run with J.c. (§8).

**Revision 2** answers Janus's review (relay 519,
`Plans/RETURN-2026-12-05-pr176-ot132-design-janus.md`, read at `5640c999`). §12 maps each of his ten
items to what changed, or why it didn't. Line references to code are at `main` `f22d859e4`.

**Revision 3** answers the two re-checks of revision 2: Janus's (relay 529,
`Plans/RETURN-2026-12-05-pr176-ot132-recheck-janus.md`, F1–F6 and the register citation) and Depak's
(relay 530, `Plans/RETURN-2026-12-05-pr176-arena-recheck-depak.md`, 2b and residuals), with the PM's
two decisions (2026-12-05): USB RMRRs are retired after a **passing** quiesce only, and storage DMA is
refused on `RemapFailed`. After relays 539 and 540, J.c. decided the one open point (2026-12-05):
storage is refused on `Unreadable` too, in VT-d images (§6). §12 has one table for all of it.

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
| DMAR | an enable, invalidation or PMR step failed after a `TE` write; the failure path disabled every unit and every unit is then **proven off** (below) | `NotDriven` | `startup-failed:<step>` |
| DMAR | any unit is not proven off after the failure path (`TES = 1`, a command still pending, or a PMR still on) | `RemapFailed` | `remap-failed:<unit>:<what>` |
| DMAR | every unit `TES = 1`, every invalidation completed, PMRs off, preflight passed | `Remapping` | — |

- A missing DMAR is never `NotDriven`, and a damaged table is never relabelled as undriven: the table
  class comes from #171 and `iommu::init` can only refine a `DMAR` row.
- **Proven off**, for a unit, means all of: `GSTS.TES = 0` on two reads at least 1 ms apart; no
  command outstanding (every status bit we asked for, `RTPS`, `TES`, `QIES`, matches what the
  shadow `GCMD` asks for); and `PMEN.PRS = 0`, after clearing `PMEN.EPM` if it was set. On every
  path that ends `NotDriven` with a DMAR and `vtd` built, PMRs are cleared this way, so the physical
  fallback isn't blocked by a protected region (a PMR block is not recorded as a remapping fault, so
  nothing else would show it).
- **A partial enable is never reported as a working state.** Translation on some units and off on
  others ends either as `NotDriven`, with every unit proven off, or as `RemapFailed`. `RemapFailed`
  is not a hardware guarantee that the units are off: it is the state where they may not be, and every
  DMA driver, storage included, refuses on it (§6).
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
  `TES = 0`, then continue. A unit that won't clear is `RemapFailed`: firmware's tables are still
  live there, we neither own nor validate them, and storage is refused rather than run under them
  (§6). We never adopt tables we didn't build.
- **Protected memory regions** (`PMEN.EPM = 1`): on the success path, cleared **after** our
  translation is on (the order Linux and FreeBSD use, and that the specification allows), and
  `PMEN.PRS` must read 0, else `startup-failed:pmr` and the failure path. On a failure path they are
  cleared as part of "proven off" (§3). While a PMR is enabled, DMA into it is blocked even under
  identity, and the block is not recorded as a fault, so a PMR that won't clear never falls through to
  a physical fallback: it is `RemapFailed`.
- The DMAR's `DMA_CTRL_PLATFORM_OPT_IN` flag is printed (firmware asks the OS to keep DMA protection
  on). It doesn't change the decision.

## 4. USB

### 4.1 Quiesce every USB host controller first (§2 step 3)

For every function with class `0x0C`, subclass `0x03` and a **programming interface we quiesce**,
bound later or not:
- `0x30` xHCI: quiesced (the table below);
- `0x20` EHCI, and `0x00` UHCI / `0x10` OHCI: **withheld**: taken from firmware in config space,
  bus mastering off, not driven (below, "EHCI on a VT-d boot");
- `0x40` USB4 host router: **skipped**, with a line (`quiesce: skip 0x40 usb4 <bdf>`). It isn't an
  xHCI operational-register interface, and §7 keeps it identity until its own design;
- `0x80`, `0xFE`, anything else: skipped with a line. None is present on a
  target.

| Step | Action | Pass condition, read back | On failure |
|---|---|---|---|
| Q1 | memory decode on, bus mastering left as found; map the BAR | — | `quiesce: bar` |
| Q2 | xHCI: USBLEGSUP handoff (request OS-owned, wait at least 500 ms) | `BIOS owned = 0` and `OS owned = 1` | force it (Linux does too, `pci-quirks.c` "BIOS bug?"), then require the same read-back; verdict `forced` |
| Q3 | xHCI: disable every SMI source in USBLEGCTLSTS and clear the event bits | the SMI-enable bits read 0 | `quiesce: smi` |
| Q4 | halt: clear `USBCMD.RS` and interrupt enables | `USBSTS.HCH = 1` within the spec's 16 ms (we wait 50 ms) | `quiesce: halt` |
| Q5 | clear bus mastering, MSI enable and MSI-X enable; INTx off (COMMAND dword with a zero STATUS half, the R14 helper) | COMMAND `BME = 0`, MSI/MSI-X enable = 0 | `quiesce: bme` |

**EHCI on a VT-d boot (relay 760 F6, PM-proposed 2026-12-07; firmware ownership, relay 788 F6).**
On a boot where VT-d is attempted (the machine-wide state is `Remapping` before `iommu::init`), EHCI
and its UHCI/OHCI companions are **withheld**. Nothing touches their operational registers; all the
work is in PCI configuration space.

1. **Take it from firmware, before VT-d's first write** (`iommu::withhold_ehci`, the pure logic in
   `usb_firmware_logic`, host KATs in `tools/dma-isolation-logic-tests`):
   - **EHCI:** EECP comes from HCCPARAMS. That is one read of a read-only capability register
     through BAR0, and only when the function already decodes memory; nothing is enabled to get it.
     Then, on the USB Legacy Support capability:
     - set the HC OS Owned Semaphore with a **one-byte write** to USBLEGSUP + 3
       (`pci::config_write8`, Seat K's helper from #209), so the BIOS
       semaphore in byte 2 is never written back;
     - wait a bounded time for firmware to clear the HC BIOS Owned Semaphore: at least 1 s. The
       timer isn't calibrated this early, so the bound is TSC cycles sized for a 10 GHz TSC, and on a
       slower TSC it runs longer (about 4 s at 2.5 GHz; relay 843);
     - write USBLEGCTLSTS to clear the SMI enables (15:0) and the change bits (31:29, write 1 to
       clear), and read the enables back.

     A timeout is reported (`firmware=KEPT`), never forced: forcing the BIOS bit off doesn't stop
     firmware that kept it. A malformed capability chain, a legacy capability past 0xf8 (its eight
     bytes must fit in config space, #209's extent rule), or an EECP that can't be read writes
     nothing (`firmware=UNKNOWN`).
   - **UHCI:** write LEGSUP (config 0xC0) to clear every enable: the port 60h/64h traps, USB SMI,
     A20 pass-through, SMI at end of pass-through and PIRQ. Its status bits are cleared in the same
     write. Read the enables back. UHCI has no ownership semaphore.
   - **OHCI:** its ownership change (HcControl.IR, HcCommandStatus.OCR) and its legacy emulation
     registers are all in MMIO, so config space alone can't take it. The boot says so
     (`firmware=KEPT (OHCI's handoff is not in config space)`).
2. **Clear bus mastering, then read it back** (a COMMAND dword with a zero STATUS half).
3. **Block it in the first table VT-d enables.** `build_identity` places every withheld function in
   the blocked domain (`DID_BLOCKED`, an empty second-level table) instead of identity, so the
   block holds the moment translation comes on. There is no later re-point and no window after TE.
   The block can't come earlier than our TE. Where firmware left translation on, §3.2 turns it off
   before our tables exist: re-pointing a live root table would need firmware's tables copied
   first, which this design doesn't do. That gap is covered only by steps 1 and 2.
4. **Sample COMMAND a second time after `iommu::init`** (`iommu::withheld_after_init`), and again at
   the census. One line per function:

   `usb: <bdf> <kind> withheld (VT-d attempted at boot; isolation=<state>): <take> bme_early=<0|1> bme_now=<0|1> domain=<read back>[ (no unit covers it)][ vtd-unconfirmed] -> <verdict>`

   Then one count: `usb: withheld <n>: contained (blocked domain in force) <c>, UNCONTAINED <u>,
   firmware may still own <k>, not driven by this kernel <d>`.

   **The blocked domain is in force** for a function only when all four hold, read from the live
   VT-d state under its lock (`iommu::blocking`, the pure `usb_firmware_logic::Blocking`; relay 843
   R4-1):
   - translation is on: this kernel holds the VT-d state and every unit reports `GSTS.TES`, read
     under the lock when the verdict is taken (relay 865), so the accessor holds at any time,
     after `iommu::disable()` included (which clears TE and keeps the state);
   - the context entry the hardware walks reads back `DID_BLOCKED`;
   - a unit's scope covers the requester (it isn't a coverage gap: `build_identity` writes a blocked
     entry for an uncovered requester too, and no unit walks it);
   - no update for it is unconfirmed.

   The verdicts are computed from exactly that, the take and the two samples:
   - **contained (blocked domain in force):** the blocked domain is in force, the take completed,
     and bus mastering read 0 at both samples;
   - **UNCONTAINED:** bus mastering read 1 at a sample;
   - **firmware may still own it:** bus mastering read 0, but the take didn't complete (or can't,
     OHCI). The census row is `firmware-kept`. It is never counted as contained, in force or not;
   - **not driven by this kernel:** the take completed and bus mastering read 0, but the blocked
     domain is not in force (any of the four missing). It is not counted as contained.

   The census applies the same rule: a stored blocked entry for an uncovered or unconfirmed
   requester is read as "other", not "blocked", and the line is marked `vtd-uncovered` or
   `vtd-unconfirmed`. Where any function is "not driven by this kernel" or "firmware may still own
   it", on any state, the boot adds:
   `NOTICE: <n> USB controller(s) are not driven by this kernel and not contained: firmware may
   still own them`.
5. **Nothing is released to a driver, on any outcome** (`iommu::ehci_withheld`; relay 843 R4-2). An
   earlier revision released each EHCI to its driver on a boot that ended `NotDriven`/`NoIommu`. It
   was withdrawn: E1's bring-up grants bus mastering before it halts and resets the controller, and
   the withhold deliberately never halted a controller firmware may have left running with its own
   schedule. So the first grant could let that schedule DMA on physical addresses before E1's halt.
   Making the release safe would need E1 to keep bus mastering off through handoff, halt, reset and
   its arena schedules on that path, plus a cell with a firmware-left running schedule, which QEMU's
   firmware doesn't produce. Neither can be shown here, so the safer choice is taken (see the cost
   below).

*What it rests on, and what remains unproven.*
- **The SMM argument, in its own words.** SMM is inside the trust boundary: firmware that runs in
  SMM can already read and write all of memory without any device, so a device it re-enables adds
  no reach it didn't have. On the fallback branch, an SMI-set bus master bit is today's boot, not
  worse: an image without VT-d leaves these controllers to firmware entirely. So the requirement here
  is honesty plus cheap hardening, not a proof against firmware. A withheld controller that firmware
  still owns is **not driven by this kernel**; it is called contained only where the blocked domain
  is in force.
- **Ownership is taken only as far as config space reaches.** An SMI handler that ignores the
  semaphore and the cleared enables can still run, entered from another SMI source (a timer, the
  chipset), and set bus mastering again.
  - **Nothing here can prevent that.** Bus mastering is sampled three times: at the clear, after
    init and at the census. A bit that is set **when sampled** is reported UNCONTAINED; the
    `usb_ehci_vtd` and `usb_ehci_vtd_fallback` cells inject exactly that.
  - **Not every re-enable is seen** (relay 843 R4-3). A bit set and cleared again between two
    samples reads 0 both times, and one set after the census has no later observer. Where the
    blocked domain is in force, DMA from such a window faults. Elsewhere nothing stops it, and
    nothing detects it.
- **No in-flight DMA drain is claimed.** Clearing bus mastering stops new requests; it doesn't
  recall one already issued.
- **OHCI is never counted as contained.**

*What it costs (Depak 789 item 5; relay 843 R4-2, R4-3).* The cut applies on **every boot that
starts as `Remapping`**, including one that ends `NotDriven` or `NoIommu`: nothing is released on any
outcome. It takes:
- every port behind an EHCI on such a boot, **including the fallback boot**: a VT-d attempt that
  fails leaves USB 2.0 behind an EHCI unusable until the next boot;
- **every UHCI and OHCI port**, so USB 1.1 keyboards and mice on those ports;
- **firmware's legacy keyboard emulation, where the SMI read-back shows it off.** What is lost
  depends on the kind and the read-back. It is not a promise that every firmware service stopped.
  Two results are kept apart (relay 865), because the code records them apart:
  - **EHCI, two separate results.** Ownership is whether firmware cleared the BIOS semaphore within
    the bound. SMI-off is whether USBLEGCTLSTS's enables read back 0 after the clear. The clear is
    written whatever ownership says, so all four combinations can occur, each printed as it is
    (`firmware=released|KEPT`, `smi=off|STILL-ON`):
    - released, SMIs off: the take completed;
    - **kept, SMIs off:** firmware still holds the semaphore, but its legacy SMI enables read back
      0. This is not "untouched", and not "SMI still on". It is still not a completed take (firmware
      may own the controller), so it is never counted as contained;
    - released or kept, SMIs still on: the enables didn't clear; firmware's SMI emulation may go on;
    - an unknown or malformed capability (`firmware=UNKNOWN`): nothing was written, so nothing is
      known about its SMIs.
  - **UHCI:** where its LEGSUP enables read back 0, its port 60h/64h traps and USB SMI are off. Where
    they stayed on, they are on.
  - **OHCI:** its legacy registers are MMIO and are not touched. Its SMIs are as firmware left them.

  Where the SMIs aren't read back off, firmware may keep emulating through that controller,
  CPU-driven, even with bus mastering off. An SMI-off read-back is a sample, not a lock (§4.1, what
  remains unproven).

No current target has both: the Zenbook has VT-d and no EHCI, and the Lenovo 80E3 and the AMD laptop
have EHCI and no IOMMU we drive, so they never attempt VT-d and run E1's arena-only path, unchanged.
Nothing in the boot lines says "VT-d is enabled" for a withheld function: they say VT-d was
attempted and name the final state.

It retires OT-123 E11/E12's deferred bind behind VT-d (relays 647/654/665), and with it the
`usb_ehci_vtd_nofence` negative control, whose fence no longer exists. The pure E11 logic and its
host tests stay in `ehci_logic`.

*When to revisit.* When a target with both an EHCI and a driven IOMMU is named, the work is §4.1's
full Q1–Q5 for EHCI before a fenced bind comes back. OHCI needs its MMIO ownership change if it is
ever to count as contained.

Cells (each sets bus mastering on before the withhold; each checks the take, bus mastering read 0
before VT-d, the second read, the domain read back, and what bound):
- `usb_ehci_vtd`: ich9 EHCI and three UHCI companions. The seam sets 1d.2's bus mastering again
  after the first read, and it must be reported UNCONTAINED. Then the cell turns translation off
  (`iommu::disable()`, which keeps the state), and no function may still count as contained
  (relay 865).
- `usb_ehci_vtd_five`: five EHCIs. The seam leaves the last one uncovered by any unit: its stored
  blocked entry is not in force, so it must read "not driven by this kernel", and the census must
  mark it `vtd-uncovered` (relay 843 R4-1, the production wiring).
- `usb_ehci_vtd_fallback`: VT-d attempted, `NotDriven`. Nothing is bound; every function reads "not
  driven by this kernel" (never "contained") except 1d.1, whose bus mastering is set again:
  UNCONTAINED.
- `vtd_ehci_no_driver`: no EHCI driver built.

**Why this order.** The xHCI 1.2 specification (§4.22.1 handoff, §4.23.1 and §5.4.1 reset scope,
§4.21.2 HCHalted before clearing bus mastering) has the controller halted before bus mastering is
cleared, so no transfer is in flight when it is. HCRST later doesn't reset PCI config (COMMAND, MSI)
or the legacy capability, which is why Q3 and Q5 read them back explicitly.

**What it proves, and what it doesn't.** A halted controller with bus mastering off issues no new
DMA. A request already posted on the fabric can't be recalled, but Q4 comes first, so the controller
had stopped its schedule before Q5. A forced handoff is not BIOS acknowledgement. It is accepted only
because Q3 and Q4 read back an SMI-disabled, halted controller.

**A failure at any step still runs Q5.** Q5 is config space only, so it needs neither the BAR nor a
halted controller. After a Q1–Q4 failure the cleanup clears bus mastering, MSI and MSI-X anyway, and
reads COMMAND back. The controller is then one of:

| Outcome | Bus mastering | Bound? | Its RMRRs | Domain | Counted as contained? |
|---|---|---|---|---|---|
| **quiesced** (Q1–Q5 passed) | off | the chosen one, at bind | relaxed (§5) | bound: `DID_FENCE`; unbound: blocked | yes |
| **quiesce-failed:`<step>`**, cleanup read bus mastering 0 | off | **never** | **not relaxed** | identity: firmware may still own it, and blocking it could break firmware's own use | **no**: the census shows `quiesce-failed`, and the boot prints `isolation: partial (<bdf> quiesce-failed)` |
| **uncontained**, bus mastering won't clear (or reads all ones) | **set, or unknown** | never | not relaxed | identity | **no**: `isolation: partial (<bdf> UNCONTAINED)`, and no I-14(c2) claim is made for it |

A controller that failed is never treated as quiesced anywhere else in this note: it is not blocked,
its RMRRs stay, and §6 and §7 count it separately. If the **chosen** controller fails, USB is not
brought up on it; `census_and_choose` may choose the other controller only if that one quiesced.

**The unbound controllers that quiesced** (normally the Zenbook's second xHCI) end here: halted, bus
mastering off, SMIs off. `iommu::init` then puts each in a **blocked domain** (a context entry with an
empty second-level table, `DID_BLOCKED`), so if anything turns its bus mastering back on, its DMA
faults. Nothing needs firmware DMA from them any more, so blocking them is safe. This is the part of
the old "next step" that the early quiesce makes coherent; §7 has the rest.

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
2. **Round 1:** invalidate the context cache, then the IOTLB, on **every unit**, each checked by the
   completion contract (§4.4).
3. Write the high word (DID, AW), then the low word with the new table pointer and `P = 1`; flush.
4. **Round 2:** the same invalidations, checked, on every unit.
5. Return `Ok` only if every invalidation in both rounds completed.

**Any failure in either round** (a timeout, or a completion that reports an error or the wrong
granularity, §4.4) takes the same path:

1. **Clear `P` and publish it.** If step 3 already wrote `P = 1`, write `P = 0` again and flush. If the
   failure was in round 1, `P` is still 0 from step 1. Either way, the entry in memory is now not
   present.
2. **Cleanup round:** invalidate both caches again on every unit, checked.
3. `repoint` returns `Err`, the bind refuses, bus mastering stays off, and the domain is not reported
   armed. Then:

| Cleanup round | Entry in memory | Translation caches | The device |
|---|---|---|---|
| completed on every unit | not present | confirmed clear: a DMA would fault | refused this bind |
| failed on unit *k* | not present | **unconfirmed** on unit *k*: it may still hold the old identity translation, or the new one | **`vtd-unconfirmed`**: bus mastering is **never granted** for the rest of the boot (the grant checks the mark); line `<dev>: dma refused (vtd-unconfirmed unit=<k>)`; the census shows it |

- **What is retained.** On either row, every table the entry or a cache could still reference stays
  allocated for the rest of the boot: the identity tables (permanent anyway), the new domain's tables,
  and the arena. Nothing is freed on a failed update.
- **What bus mastering off does and doesn't prove.** It stops the driver from starting new DMA. It
  doesn't prove the caches are empty, which is why the second row never grants and retains
  everything, rather than claiming that later DMA faults.
- **Host KATs** cover a failure in round 1, in round 2, and in the cleanup round, on each unit
  position, and both failure kinds (timeout, error result). The rollback decision and the completion
  predicate are pure.

Domain construction (allocating the domain's tables) happens **before** taking the state lock for the
re-point, then the state is re-checked under it. That keeps the lock short, and it never allocates.

### 4.4 The invalidation interface and its completion contract

Busy-bit clear is not completion. Per unit, at preflight (before any `TE` write), `iommu::init` reads
`VER` and `ECAP.QI` and picks the interface:

| Unit | Interface | Not available → |
|---|---|---|
| `VER` major below 6 | register-based (`CCMD`, `IOTLB` registers), as today | — |
| `VER` major 6 or later | **queued invalidation**: the specification rejects register-based invalidation there; `ECAP.QI` must be 1 | `NotDriven` (`unsupported:invalidation:<unit>`) |
| any, register path chosen but `ECAP.QI = 1` | either works; we use registers below 6 to keep today's tested path | — |

The Zenbook's units print `VER` on their first line (§8.1). Panther Lake may well report 6 or later,
which makes the queued path the one the run exercises, not a corner case.

**Completion, register-based** (VT-d revision 4.0, §§11.4.6.1 and 11.4.6.3, as Janus checked them):
- context cache: `CCMD.ICC` clears within the bound **and** the reported actual granularity
  (`CCMD.CAIG`) is **global**, the granularity we requested;
- IOTLB: `IVT` clears within the bound **and** the reported actual granularity (`IAIG`) is **global**.
  A value of 0 means the request was not performed, and is an error result, not success.

**Completion, queued:** the unit's invalidation queue (one 4 KiB page per unit, kernel memory, never an
arena) is enabled at init (`GCMD.QIE`, wait `GSTS.QIES`; failure → `startup-failed:qi`). Each round
submits the context-cache (global) and IOTLB (global) descriptors, then an **invalidation-wait
descriptor** with a status write to a kernel dword. Completion is: the status dword is written within
the bound **and** `FSTS.IQE`, `FSTS.ITE` and `FSTS.ICE` all read 0. Any of those set is an error result:
it is logged with the queue head, cleared, and the round fails.

**Drain.** Where `CAP.DRD`/`CAP.DWD` say the unit supports it, the IOTLB invalidation requests draining
of the domain's pending DMA reads and writes. Where they don't, the only drain is the requester's own
quiescence (halted, bus mastering off, reset), which every re-point requires first (§4.1, §4.2). A CPU
fence orders our table writes; it is not a device or fabric drain, and the note doesn't claim one.

A host KAT feeds the completion predicate each register value and queue status, including an
`IAIG = 0` (ignored) result and each `FSTS` error bit.

### 4.5 Every exit and every grant, enumerated (relays 724/725)

The reviewers kept finding paths one at a time, so this section lists all of them. The code is made
to match it, and each row names its discriminator. "Blocked" holds only where the §6 table says
`Blocked` for an unbound USB controller, which is on `Remapping`. On `NotDriven`/`NoIommu` no unit
walks a context entry, so the condition is "halted, bus mastering 0", with no domain claimed.

**A. The xHCI bind, under `vtd` (`xhci::init` → `bring_up`).** The failure guard
(`vtd_bind::FailGuard`) is armed in `xhci::init` as soon as a quiesced controller is chosen, so every
later exit runs it. On any exit the guard does the following, in order:
1. Halt the controller: `USBCMD.RS` and `INTE` to 0. It counts as halted only if `USBSTS` is readable
   (not all ones) and `HCH` is 1. That is the early Q4 predicate, `quiesce_logic::halted`.
2. Turn bus mastering, MSI and MSI-X off and INTx off, then read COMMAND back.
3. Where the table says `Blocked`, run the checked re-point to the blocked domain. It runs even when
   bus mastering is stuck, since a fault is better than a reach.
4. Read the context entry back and print `halted=`, `bme=`, `domain=` exactly as read.

A stuck bit is `UNCONTAINED`, and every DMA buffer the controller was given is retained for the
kernel's life.

| # | Exit | Leaves (Remapping) | Leaves (NotDriven / NoIommu) | Line | Discriminator |
|---|---|---|---|---|---|
| A1 | no xHCI on the bus | — | — | `xhci: no controller` | — |
| A2 | no quiesced controller to choose | every quiesced xHCI blocked, BME 0; failed ones identity, Q5's BME | quiesced ones halted, BME 0 | `xhci: no controller (none quiesced)` + per-controller `unbound … blocked=` | `vtd_quiesce_fail_*` |
| A2b | without `xhci-silicon`: the controller picked by first PCI match (controller 0) failed its quiesce, and another (controller 1) quiesced (relay 788) | controller 1 blocked (A3, before `arm`); controller 0 not bound: `vtd_bind::arm` rejects it before arming, so no guard runs; it keeps identity and Q5's bus mastering (the quiesce-failed row). No USB on this boot (with `xhci-silicon`, `census_and_choose` picks controller 1 instead) | controller 1 halted, BME 0; controller 0 Q5's BME | `xhci: unbound … blocked=` + `xhci: <bdf> not bound: quiesce <outcome> (identity, as the quiesce left it)` | code read; `vtd_quiesce_fail_*` cover the one-controller case |
| A3 | unbound quiesced controllers (the chosen one bound or not) | blocked, before the arena check; a failed re-point prints `isolation: partial (… domain=<read>)` | halted, BME 0 | `xhci: unbound … blocked=` | `vtd_unbound_usb_blocked` |
| A4 | arena unavailable (guard armed) | guard: halted (Q4's), BME 0, blocked | guard: halted, BME 0 | `xhci: … bind failed: …` | `vtd_xhci_arena_fail` |
| A5 | BAR map fails | as A4 | as A4 | as A4 | as A4 (same guard path, no op registers) |
| A6 | `check_quiesced`: BME won't clear before the fence | guard: UNCONTAINED, blocked attempted | guard: UNCONTAINED | `… UNCONTAINED …` | host KAT (`quiesce_logic`) |
| A7 | halt / reset / CNR timeout, or not halted after reset | guard | guard | `bind failed` | code read; the guard is common |
| A8 | fence refused (table not `Fence`/`ArenaOnly`, or the checked re-point failed) | guard: BME 0, blocked (or identity with the reason printed) | n/a (`ArenaOnly`) | `xhci: dma refused (…)` + `bind failed` | `vtd_uncovered`, `vtd_remap_failed` |
| A9 | grant refused (`vtd-unconfirmed`) | guard | — | as A8 | `vtd_invalidate_timeout*` |
| A10 | DCBAA / scratchpad / ring / ERST allocation or fence fails after the grant | guard; buffers held until the readback | same | `bind failed` | `vtd_xhci_bind_fail` (injected after the rings, controller halted) |
| A11 | the controller won't run (`run-timeout`), or fails after `RS` | guard halts a running controller | same | `bind failed: halted=…` | `vtd_xhci_bind_fail_running` (injected after `RS`) |
| A12 | success | `DID_FENCE`, BME 1; guard disarmed | arena-only, BME 1 | `xhci: running` | `vtd_usb_fence` |

**B. Every place that can set Bus Master Enable, on a `vtd` image.** "Table" means the site's
decision is `vtd_policy_logic::action(state, class)`. A hardware proof (did the fence complete, is
the sid unconfirmed) can only refuse on top of it, never grant.

| Site | Class | Decision | On a refusing state |
|---|---|---|---|
| `block::init` → AHCI `ahci.rs`, NVMe `nvme.rs`, virtio-blk `virtio_blk.rs` | `Storage` (virtio-blk: `Paravirtual`, same column) | table, before any probe | no probe; the sweep cleared BME |
| `net::init` → virtio-net `virtio_net.rs` | `Paravirtual` | table, before any probe | no probe |
| xHCI `vtd_bind::grant` | `UsbBound` | table (`vtd_bind::fence`: `Fence` = checked re-point, `ArenaOnly`, else refuse); then refuses an unconfirmed sid | refused (A8) |
| EHCI `bring_up` (E1 path only) | `UsbWithheld` on a boot where VT-d was attempted, else `UsbBound` | never on a boot where VT-d was attempted, on any outcome (`iommu::ehci_withheld`, §4.1; relay 843 R4-2); otherwise the table (`ArenaOnly` = E1's path, else refuse) | refused; `withhold_ehci` took it from firmware and cleared BME before VT-d |
| RTL8125 `grant_bus_master` | `Rtl8125 { opt_in }` | table (`vtd_fence`), then the unconfirmed check | refused |
| HD Audio `hda.rs` admission | `Audio` | table: `Fence` = remapped admission, `ArenaOnly` = arena mode, else the refusal named by state | refused |
| Intel accel `accel_intel.rs` | `Gpu` (new row: new GPU work, separate from GOP scanout) | table: only `Fence` may grant, and only once `containment_armed` proves the graphics domain | refused |
| virtio-accel `virtio_accel.rs` | `Paravirtual` | table | refused (`ProbeError::Dma`) |
| BE211 probe `iwl/mod.rs` | `Wifi` | never sets BME (adds memory decode only, restores the firmware value) | — |
| I2C touchpad `touchpad.rs` | PIO | never sets BME (clears decode bits, restores) | — |
| xHCI `xhci.rs` `enable_memory_and_bus_mastering` | — | compiled only without `vtd` | — |
| test seams (`dma_isolation` hold seams, quiesce-fail seam, harness pokes) | — | `neo-test` scenario features only | — |

**C. The refusal sweep, completely.** On `Unreadable`, `RemapFailed` and an undecided state
(`Unknown`), the sweep runs before block init. It clears bus mastering, and reads it back, on every
function whose action says bus mastering off. It leaves alone, naming each:
- display and USB4 (the §6 exceptions);
- functions that are not DMA requesters: memory controllers, SMBus, an IOMMU function;
- **bridges** (relay 761 N1).

A bridge is not a requester, but it is not "non-DMA" either: its Bus Master Enable gates whether it
forwards memory requests from functions below it. It is left as firmware set it for two reasons:
- clearing every bridge would also cut the display and USB4 paths the design keeps;
- every function below a bridge is enumerated at boot and swept on its own, so an unbound
  downstream requester has its own bit cleared.

What that doesn't cover:
- **A function behind a bridge whose own bit won't clear.** It prints UNCONTAINED. The sweep doesn't
  try to contain it at the bridge.
- **A function that appears behind a bridge after the sweep.** This kernel has no PCI hotplug, so
  none is enumerated on this boot. When hotplug arrives it must run the same sweep on each new
  function before anything else does.
- **Tunnels behind a USB4 router.** They are left as firmware set them, with the router.

**D. EHCI on a VT-d boot (relays 760/788 F6; replaces relay 724's early Q1–Q5).** See §4.1, "EHCI
on a VT-d boot". Before VT-d's first write, `iommu::withhold_ehci` does two things to every
EHCI/UHCI/OHCI function, with no driver dependency and no cap:
- takes it from firmware in config space (EHCI semaphore by a byte write, then SMI enables off; UHCI
  LEGSUP enables off; OHCI can't be taken);
- clears its bus mastering and reads it back.

Its entry is the blocked domain from the first table VT-d enables, in force only as §4.1 defines.
Its bus mastering is sampled again after init and at the census. It is never driven on a boot where
VT-d was attempted, whatever the outcome (relay 843 R4-2). No operational register is touched.

**E. Allocation under the VT-d state lock (relay 706 F9).** Nothing allocates while `STATE` is held:
- the census enumerates PCI before it takes the lock;
- the unconfirmed set is a fixed array (when full, every sid counts as unconfirmed, which fails
  closed);
- graphics sids are copied out of a fixed array;
- `repoint` refuses a bus with no context table instead of allocating one.

Every acquisition of `STATE` goes through `lock_state()` (relay 760 F9: `grant_allowed*` and
`shutdown_plan`, whose unit list is copied into a fixed array under the lock and made a `Vec` after
it).

**What the `neo-test` guard sees, and what it doesn't.** `lock_state()` records the CPU holding
`STATE`. On a `neo-test` `vtd` kernel two hooks count, rather than panic, when that CPU allocates.
Every success exit (`debug_exit(EXIT_SUCCESS)`, which every cell reaches) fails on a nonzero count.

It sees:
- every global-heap allocation (`GlobalAlloc::alloc`) made by the holding CPU while it holds the
  lock;
- every **entry** into `mm::with_frame_alloc` made under the lock.

It does not see:
- several frame allocations inside one `with_frame_alloc` closure (counted once), or a frame
  allocation from a closure entered before the lock was taken;
- allocations served from a slab magazine already filled (`Box::from_raw` without the heap);
- `dma_arena`/`graphics_arena` span allocations;
- allocations by another CPU while one CPU holds the lock, which is deliberate: the rule is about
  the holder;
- an acquisition that bypasses `lock_state()`; there are none now, and the guard can't detect one.

It is a detector for the code paths the cells exercise, not a proof that no path allocates. The
sites named above are fixed in code, and the review keeps the rest.

## 5. RMRRs

**What changes in the DMAR parse (§2 step 1).** `DmarInfo` keeps, for every DRHD, its segment,
`INCLUDE_PCI_ALL` and scope (bus/device/function after the path walk), and for every RMRR its
segment, scope and inclusive range. A scope path through a bridge we can't walk is kept as
`unresolved`. A hand-laid DMAR byte oracle covers DRHD and RMRR scopes, paths and segments (the
byte-oracle rule).

**Preflight, before any `TE` write** (each check prints one line). Every range computation below
(coverage, reservation, overlap) uses `limit + 1` as a checked exclusive end; the byte oracle and the
preflight KAT include `[0x1000, 0x1fff]` (valid), a reversed range, and `limit = u64::MAX`
(overflow).

| Check | Fail → |
|---|---|
| every RMRR is a well-formed **inclusive** range: `base ≤ limit`, `base` page-aligned, and `limit + 1` (computed with an overflow check) page-aligned. So `[0x1000, 0x1fff]` is valid. This is the check Linux's `rmrr_sanity_check` makes on the exclusive end | a reversed, misaligned or overflowing range is ignored with a line; if its scope names a non-USB device, `NotDriven` (`unsupported:rmrr-range`) |
| every RMRR whose scope names an identity-domained device lies inside the identity coverage (below 512 GiB) | `NotDriven` (`unsupported:rmrr-above-identity`) |
| every RMRR is in memory the memory map marks reserved. **As built (deviation D2, relay 707 F10):** an RMRR that overlaps usable RAM at all is refused, because the kernel can't tell a free frame from an allocated one at this point in boot. This fails closed (no reach is added) but drops the reserve-and-continue branch this row first described: a machine whose firmware put an RMRR in free usable RAM boots `Unreadable` instead | `Unreadable` (`rmrr-conflict`), refuse |
| no RMRR overlaps `dma_arena`, `graphics_arena`, `wifi_arena` (reserved later from the allocator, so excluded by the previous row) | same row |
| every device scope, and every DRHD unit, is in segment 0 (we enumerate segment 0 only; a unit elsewhere would get a root table built from segment 0's functions; relay 707 F6) | a scope or unit in another segment: `NotDriven` (`unsupported:segment`) |

**Per device:**
- **Identity-domained devices** (storage, iGPU, everything not fenced): identity maps every RMRR
  below 512 GiB already. The preflight makes sure each one is below that.
- **USB host controllers (decided, PM 2026-12-05).** Their RMRRs serve firmware's legacy USB (SMM
  keyboard emulation). A USB RMRR is **retired only for a controller that quiesced** (§4.1: handed off
  or recovered, SMIs off, halted, bus mastering off, each read back). Then it is not mapped into
  `DID_FENCE` or the blocked domain, and is printed (`vtd: rmrr [base,limit] scope=00:14.0 usb:
  retired after quiesce`). Linux treats USB RMRRs as relaxable on the same assumption
  (`device_rmrr_is_relaxable`); that supports the principle, not a claim about any given controller,
  which is why the read-backs are the condition. **Nothing is retired after a failed quiesce**: that
  controller keeps identity and its RMRR (§4.1). Retiring a mapping never frees the RMRR's frames:
  they stay reserved.
- **A withheld EHCI/UHCI/OHCI (relay 788).** Its entry is the blocked domain (§4.1), which maps
  nothing, so its RMRR is not mapped for it. That is effective only where the blocked domain is in
  force (relay 843 R4-1): an uncovered requester's entry is never walked. The boot prints `vtd: rmrr <i> usb <bdf>: withheld: the
  blocked domain once translation is on, the range not mapped for it`, per named controller, instead of
  the earlier "kept … stays identity", which stopped being true when the block was added. What it means
  for a firmware keyboard that relies on that RMRR:
  - its DMA to the range faults once the blocked domain is in force;
  - where its SMI enables read back 0 (an EHCI's USBLEGCTLSTS, whether or not firmware released the
    semaphore, or a UHCI's LEGSUP), firmware's SMI-driven legacy emulation through it stops. A USB
    keyboard there doesn't work at the firmware level on this boot, nor through the 8042 emulation;
  - an OHCI (not touched), an EHCI with an unknown capability (nothing written), or a controller
    whose enables stayed on keeps its SMIs. Firmware may still emulate through it CPU-driven, but its
    DMA faults where the blocked domain is in force;
  - it is part of the cost stated in §4.1.

  On a boot that ends without translation, nothing translates, so the range is reachable physically
  again. Nothing is released to a driver. The controllers stay withheld with bus mastering off;
  their SMIs are off only where the take turned them off.
- **An RMRR shared by USB and another function** is relaxed for the USB function only; the other
  function keeps it through identity, or through its own domain (the Wi-Fi rule, arena note §7).
- **Governance and tensor memory** are never mapped for an RMRR's sake. They're allocator memory, and
  the preflight's usable-RAM row refuses any RMRR in usable RAM (D2), so none can name them.

## 6. What each device does, per state

| Device | `Remapping` | `NotDriven` / `NoIommu` | `Unreadable` / `RemapFailed` |
|---|---|---|---|
| xHCI, bound | `DID_FENCE` (§4.2) | arena-only + notice | refused: decode on, bus mastering off |
| xHCI, unbound, quiesced | blocked domain, bus mastering off | halted, bus mastering off (no domain) | halted, bus mastering off |
| any USB controller whose quiesce failed (§4.1) | identity; bus mastering off, or **uncontained**; not counted as contained | same, no domain | same |
| USB4 router (`0x40`) | identity (not quiesced, §4.1) | as firmware left it | as firmware left it |
| EHCI and UHCI/OHCI companions (OT-123) | **withheld** (§4.1): taken from firmware in config space, bus mastering off before VT-d, blocked entry from the first table; contained only where the blocked domain is in force, else not driven, firmware-kept or UNCONTAINED as §4.1's verdicts say | VT-d attempted: withheld, nothing released, not driven by this kernel; no VT-d attempted: E1's arena-only path | VT-d attempted: withheld, nothing released; otherwise refused |
| RTL8125 | `DID_FENCE` at bind | today's table: arena-only only with the `rtl8125-dma-without-iommu` opt-in, else refused | refused |
| BE211 (#176) | `DID_WIFI` | arena-only + notice (arena note §5 step 3), under J.c.'s rule; the device is not hardware-contained on this path | refused |
| virtio-net, virtio-blk | identity (paravirtual exception, below) | physical | **refused** (below) |
| AHCI, NVMe (incl. behind VMD) | identity | physical | **refused** (below) |
| iGPU (GOP scanout) | identity, or `DID_GRAPHICS` when narrowing is on (default off) | physical | as firmware left it (we don't start or stop scanout) |
| PS/2, I2C touchpad (PIO) | unaffected | unaffected | unaffected |
| HD Audio (OT-126) | its own translated domain over the arena | arena-only + notice | refused |
| any other DMA-capable function no driver binds | identity, bus mastering as firmware left it | as firmware left it | **bus mastering cleared** (refusal sweep) |

**One table in code (relays 706/707).** This table is `kernel/src/drivers/vtd_policy_logic.rs`
(`action(state, class)` and the line each action prints). Storage, network, the RTL8125, xHCI, EHCI,
HD Audio, the refusal sweep and the census all read it, and
`tools/dma-isolation-logic-tests` holds this section's rows cell by cell, so the two can't disagree.
On `Unreadable`/`RemapFailed` (and an undecided state), a sweep before block init clears and reads back
bus mastering on every function the table refuses; one whose bit won't clear prints `UNCONTAINED`.

- **The RTL8125's consumer.** `vtd_fence` reads `dma_isolation::state() == Remapping` instead of
  `iommu::enabled()`, and takes `fence_source_id`'s `Result`. A machine where one unit failed is never
  `Remapping` (§3), so the RTL8125 behind it can't be "fenced" by an entry no unit walks.
- **Storage (decided, PM 2026-12-05, from Janus's relay 529).** Storage DMA runs only through a domain
  we built and validated (`Remapping`), or physically when every unit is proven off (`NotDriven` with a
  DMAR, §3), or where there is no unit to translate (`NoIommu`; `NotDriven` for IVRS or an image
  without `vtd`, today's paths). On `RemapFailed` a unit may still translate with tables we neither own
  nor validated, so a new storage buffer's address could be rejected or translated elsewhere: **storage
  DMA is refused.** Before `drivers::block::init`, the boot prints the failure and holds it on screen
  (`isolation=remap-failed`, the unit, its `gsts`/`pmen`), then each block driver prints
  `block: dma refused (isolation=remap-failed)` and binds nothing. The screen needs no storage: it is
  the GOP framebuffer, and image A's model is a boot module.
- **Storage on `Unreadable` (decided, J.c. 2026-12-05; CLAUDE.md I-14, `tables-unreadable`).** On an
  image with `vtd` built, storage DMA is **refused** there too: no block driver binds, sets bus
  mastering or issues Identify. Before `drivers::block::init` the boot prints the reason and holds it
  on screen (`isolation=unreadable reason=<what>`, then
  `block: dma refused (isolation=unreadable)`). The state stays `Unreadable`; nothing reclassifies it.
  - **Why** (J.c.): a damaged DMAR can hide translation the firmware left on, silent disk corruption is
    the one failure that can't be detected or undone, refusing costs nothing on the machines that boot
    today, and every other DMA driver already refuses on this state.
  - **No unit reads decide it.** We don't read registers at addresses from a table we called
    unreadable, so "the units happen to be off" doesn't let storage run. It would take a proof that
    doesn't come from that table, and this design has none.
  - **Overrides** for a specific machine are added later, deliberately, by J.c.; none exists.
  - **Images without `vtd`** are unchanged (today's path): this rule is about what a VT-d image does
    when it can't read the tables it depends on.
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
| VMD `8086:B06F` (NVMe behind it) | identity | firmware | substrate. "Never written" means its disks: no block write reaches the internal NVMe (the Zenbook rule). On a refusing state the sweep does clear the VMD function's bus mastering in config space, as for every storage function (relay 761); that is not a disk write |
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

**The honest statement.** After OT-132: USB controllers that quiesced (bound: fenced; unbound:
blocked), the RTL8125 where present, and the BE211 when its driver lands are contained. A USB
controller whose quiesce failed is not, and the boot's `isolation: partial` line names it. Every other function is identity, which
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
- `vtd=off`: runs `iommu::init` only as far as reading every unit, turning firmware's `TE`/`QIE` off and proving every unit off, then stops (`NotDriven`, `disabled-at-boot`), for comparison (relay 706 F2). Only a kernel built with `vtd-boot-menu` (the `--vtd-menu` image) honours the token (relay 707 F11).

**Holds** (each 30 s, `boot-evidence-holds`, before the compositor takes the screen): after the
preflight, after the state line, after the census, and the fault hold (§8.2).

### 8.1 What the screen shows, in order

1. Per unit, **before** its `TE` write: `vtd: unit i/N base=… ver=… cap=… ecap=… gsts=… pmen=… inv=<reg|qi> enabling`.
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
| V1 | `dma: isolation=no-iommu notice=true dmar=false …` then `vtd: not started (isolation=no-iommu)` (relay 761: VT-d init stops at the isolation gate, so no `reason=` is recorded) | no DMAR: VT-d off in setup (or absent) | the ACPI table list line shows no DMAR; J.c. turns VT-d on in setup. A *damaged* DMAR reads `isolation=unreadable` instead, a different line, and that boot refuses storage and holds the reason on screen (§6) |
| V2 | `reason=unsupported:<field>:<unit>` | the units lack, or disagree on, what identity needs | the per-unit cap line names the field; design change (4 KiB identity, or per-unit AGAW). USB runs arena-only + notice meanwhile (J.c.'s rule) |
| V3 | `TES=0` on a unit after enabling | translation didn't start there | the line's `gsts`/`fsts` and the unit index; the run ends `startup-failed:te` or `remap-failed` |
| V4 | the screen stops at a unit's `enabling` line | a device's DMA hung or the unit wedged when translation turned on | the last line names the unit. J.c. reboots into `vtd=preflight`: its framebuffer and RMRR lines (and the census, which it also prints) show what that unit covers. A bounded wait (`SPIN_MAX`) on every status bit turns a slow unit into `startup-failed:te` rather than a hang, so a true hang means the CPU itself stalled (a DMA write to something live); the preflight boot is the next-boot discriminator |
| V5 | a fault on the bound xHCI's sid, outside the arena, in the fault hold | something the controller does still targets memory outside `dma_arena` | the line gives the address; the preflight's RMRR list says whether it's a USB RMRR (then the quiesce didn't take: the Q2–Q4 lines show which step read back wrong), else an escaped descriptor (V6). Disposition: the controller's DMA is refused on the next build until explained; never map the RMRR into `DID_FENCE` |
| V6 | a fault on the xHCI's sid inside normal RAM | a USB buffer escaped the arena | the fault address against the allocation log: the PR adds a debug line per `DmaBuffer` allocation (`usb: dma buf <addr>+<len> <owner>`, under `boot-evidence-holds`), so the address names its owner, or names none. **None means unattributed**, not firmware: a malformed descriptor of ours can target an address we never allocated. The fault's phase (before or after the bind's grant, from the hold's timestamps) and the descriptor ring dump narrow it; until they do, the row reads `unattributed` |
| V7 | `isolation=not-driven` with no V1–V3 line | a failure the table names: the reason field says which (`alloc`, `startup-failed:<step>`, `unsupported:…`) | the reason names the step; with none of those, the state wiring is wrong (a code bug) |
| V8 | the screen goes black as a unit enables | the iGPU's scanout isn't covered | the preflight line printed **before** `TE` shows the framebuffer range and coverage; the preflight refuses `TE` (`unsupported:fb-above-identity`) if it isn't covered, so a black screen with a covered framebuffer is a different cause: J.c. reboots into `vtd=preflight` and photographs the RMRR list (a graphics RMRR above the coverage, or a PMR) |
| V9 | USB works but `faults` > 0 on another sid | some other function faulted | the sid names the function; the census gives its domain. Causes: an identity device above 512 GiB, or a context the unit doesn't walk (a unit-scope mismatch). Each has its own line to check. A PMR block is **not** a cause here: PMRs don't record faults, so a PMR shows only on the `pmen` line, and one that won't clear ends `RemapFailed` (§3.2), never this row |
| V10 | `isolation=remap-failed` | a unit kept `TES = 1` after the failure path, or firmware left it on and it wouldn't clear | the unit line's `gsts`/`pmen` before our first write. The boot holds the failure on screen **before** `drivers::block::init`, and storage DMA is refused on this state (§6), so the screen is reached without running storage under tables we don't own. J.c. checks the firmware's DMA-protection setting |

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
after the DMA targets are fenced) applies and §4 enforces it. The bank had no VT-d entries, so the PR
adds three, CP-118 to CP-120 (renumbered from the CP-114 to CP-116 first proposed here):

| Class | Introduce / guard | Guard | Discriminator |
|---|---|---|---|
| Context/page-table publication and cache visibility | guards | entries written not-present first, then the new entry with `P = 1` last; `clflush` when any unit is non-coherent; a `SeqCst` fence before each invalidation (§4.3) | QEMU: prime a translation by DMAing through identity, re-point to `DID_FENCE`, DMA to the primed address: must fault (the stale-cache case, not only a cold miss) |
| Invalidation completion, all units | guards | the §4.4 contract per unit (busy clear **and** actual granularity global, or the queue's wait status written **and** no `FSTS` error), in both rounds; any failure clears `P`, runs a cleanup round, and either refuses the bind or marks `vtd-unconfirmed` (§4.3) | host KATs of the predicate (incl. `IAIG = 0` and each `FSTS` error) and of the rollback; QEMU harness hooks that fail round 1, round 2 and the cleanup round on unit *k*: bus mastering stays off, the domain isn't reported armed, and a cleanup failure is never granted later |
| Other writers of context entries and the state | guards (by phase) | the writers are `iommu::init`, `fence_source_id` (xHCI bind, RTL8125 bind), `fence_graphics_source_id` (graphics arm, `main.rs:866`), `identity_source_id` (tests), and the future Wi-Fi bind. All run on the BSP before AP bring-up (`main.rs:884`), under the VT-d state lock. The PR adds a check in `repoint` that APs haven't started (a flag set where AP bring-up begins): a `debug_assert!`, and a `vtd: late repoint` refusal in release builds | the assertion, plus a harness scenario that calls `repoint` after AP start and expects the refusal line |

Requester quiescence is the precondition for every re-point (§4.1, §4.2): a CPU lock orders CPU
writers, not a device mid-DMA.

**Gates.** The full tier, plus these QEMU scenarios (q35 + `intel-iommu`):
- `vtd_usb_fence`: USB enumerates and a keyboard reports with the xHCI in `DID_FENCE`; then a forced
  out-of-arena TRB faults (the negative control);
- `vtd_stale_iotlb`: the stale-cache negative control above;
- `vtd_invalidate_timeout`: the injected invalidation failures above (each round, each kind), on the
  register interface and on the queued one (QEMU's `intel-iommu` advertises `ECAP.QI`; the harness
  selects the interface);
- `vtd_not_driven`: `intel-iommu` with the harness forcing an `unsupported:` abort before `TE`; USB
  arena-only, the notice printed;
- `vtd_remap_failed`: a unit left `TES = 1` by the harness; the failure is held on screen before block
  init, USB **and storage** are refused, and the boot continues to the screen without them;
- `vtd_unreadable_active_storage`: a damaged DMAR (bad checksum, supplied by the DMAR-injection hook)
  while the harness leaves a unit translating storage with tables of its own (`TES = 1`, the firmware's
  case). Expects the state `Unreadable`, **no** storage bind, bus mastering or Identify (the harness
  checks each disk controller's COMMAND and that no Identify reached the device), and the reason held
  on screen before block init;
- `vtd_unreadable_units_off`: the same damaged DMAR with every unit actually off. Storage is
  **refused just the same**: the units being off isn't evidence we may use, since the only route to
  them is the unreadable table. Same expectations;
- `vtd_quiesce_fail_bme`: the harness sets bus mastering on the second `qemu-xhci` and makes its halt
  (Q4) fail; Q5 still runs, bus mastering reads 0, the controller is `quiesce-failed`, never bound,
  stays identity, keeps its RMRR, and the `isolation: partial` line names it. A second leg fails Q1
  (BAR) instead, with the same expectations;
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
| Linux `drivers/iommu/intel/iommu.c`, `dmar.c`, `iommu.h` | `torvalds/linux` `28a23309c8e4` | GPL-2.0 | 2026-12-04 | principle only: pre-enabled translation disabled (`init_dmars`); PMRs disabled after enabling (`iommu_disable_protect_mem_regions`); `IOMMU_WAIT_OP` treats a register timeout as fatal (`panic("DMAR hardware is malfunctioning")`); a present context entry is never rewritten in place; `rmrr_sanity_check` (alignment); `device_rmrr_is_relaxable` (USB and graphics RMRRs are *conditionally* relaxable: a principle, not a guarantee about any firmware) |
| Linux `drivers/usb/host/pci-quirks.c` | same | GPL-2.0 | same | principle only: `quirk_usb_handoff_xhci` runs on every USB controller as a PCI class fixup, before the IOMMU; on handoff timeout it forces ownership ("BIOS bug?"), disables SMIs, then halts and waits for HCHalted |
| FreeBSD `sys/x86/iommu/intel_utils.c`, `intel_drv.c`, `intel_dmar.h` | `freebsd/freebsd-src` `b50c2ed425e8` | BSD-2-Clause | 2026-12-04 | principle: `dmar_inv_ctx_glob`/`dmar_inv_iotlb_glob` return an error on timeout (`DMAR_WAIT_UNTIL`), which the caller checks; `dmar_disable_protected_regions` |
| Intel VT-d specification, doc 671081 | **revision 4.0, June 2022, D51397-015**, SHA-256 `e55c5016…b11784`: fetched and hashed by Janus (relay 529); blocked from this container | Intel document | 2022-06 | chapter 6 (caching and invalidation: §§6.5.1, 6.5.3.3, 6.5.4), chapter 9 (structures), **§11.4 (registers**, not §10.4; chapter 10 is performance monitoring): §§11.4.6.1 and 11.4.6.3 (completion, actual granularity, interface restrictions; register invalidation rejected from major version 6), §11.4.8.1 (PMEN). The driver's comments that cite §10.4 are corrected in the implementation PR |
| Intel xHCI 1.2 specification (May 2019) | as Janus cites it | Intel document | 2019-05 | §4.22.1 handoff; §4.23.1 and §5.4.1 reset scope; §4.21.2 halt before clearing bus mastering |
| Our BUILD-V THINK (`Plans/THINK-2026-06-13-phase-7.5-build-V-vtd-iommu.md`) | `main` | CC-BY-4.0 | 2026-06-13 | its V1–V7 bank, re-validated here for early init, several units and the handoff |

**Traps and where each is handled:**

| Trap | Source | Handled in | Gate / screen discriminator |
|---|---|---|---|
| T1 invalidation timeout reported as success | Linux (fatal), FreeBSD (error); our helpers return `()` | §4.3 | `vtd_invalidate_timeout`; `inv=ok` on the fence line |
| T2 stale cached translation after a re-point | VT-d ch. 6; BUILD-V V6 | §4.3 | `vtd_stale_iotlb` |
| T3 rewriting a present context entry in place | Linux context mapping | §4.3 (not-present first) | `vtd_stale_iotlb` |
| T4 firmware left translation on | Linux `init_dmars`, FreeBSD | §3.2 | V10; `gsts` before our first write |
| T5 firmware PMRs left enabled | Linux, FreeBSD (both disable them); VT-d §11.4.8.1 | §3, §3.2 | the `pmen` line; not a fault record, so not V9; a PMR that won't clear is `RemapFailed` |
| T6 units with different capabilities | our unit-0 code | §3.1 | V2; host KAT of the intersection |
| T7 xHCI handoff timeout; SMIs still on | Linux pci-quirks; xHCI §4.22.1 | §4.1 Q2–Q3 | the Q2/Q3 lines; V5 |
| T8 bus mastering cleared while the controller runs | xHCI §4.21.2 | §4.1 Q4 before Q5 | the Q4 line |
| T9 PCI config and the legacy capability survive HCRST | xHCI §4.23.1, §5.4.1 | §4.1 Q3, Q5 | read-backs on the Q lines |
| T10 RMRR misaligned, reversed, overflowing, or above identity coverage | Linux `rmrr_sanity_check` (exclusive end); BUILD-V V2 | §5 preflight | the preflight lines; the oracle's `[0x1000,0x1fff]`, reversed and overflow cases; V8 |
| T11 RMRR in usable RAM | Linux (warns `FW_BUG`) | §5 preflight | `rmrr-conflict` |
| T12 a USB RMRR needed after the OS owns the controller | Linux `device_rmrr_is_relaxable` | §5 (relaxed after a passed quiesce only; a withheld controller's entry is the blocked domain, which does not prove firmware emulation stopped: that holds per kind and read-back, §4.1 cost) | V5 |
| T13 a device DMAing before any domain exists | our boot order | §2 | the census; the order is in code, checked by the scenarios |
| T14 register-based invalidation rejected on newer units | VT-d §11.4.6.3 (major version 6 and later) | §4.4 (queued invalidation there) | the `inv=` field on the unit line; `vtd_invalidate_timeout`'s queued leg |
| T15 an invalidation ignored, not completed (actual granularity 0, or a queue error) | VT-d §§11.4.6.1, 6.5 | §4.4 | the completion KAT; the round's failure line names the field |
| T16 an early quiesce failure leaves firmware's bus mastering on | relay 529 F2 | §4.1 (Q5 always runs) | `vtd_quiesce_fail_bme`; the `isolation: partial` line |
| T17 storage run under tables we don't own | relay 529 F1 | §6 (refused on `RemapFailed`) | `vtd_remap_failed`; V10 |
| T18 storage run behind a damaged DMAR that hides firmware translation | relays 529 and 539; J.c. 2026-12-05 | §6 (refused on `Unreadable` in VT-d images) | `vtd_unreadable_active_storage`, `vtd_unreadable_units_off`; V1's `tables-unreadable` line |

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
| 10 Prior art | section missing | §11: sources with revisions, licences and dates, and eighteen traps (thirteen in revision 2) each mapped to a guard and a discriminator |
| 520-1 Separation (PASS, qualified) | the sid isn't removed on the arena-only path; the sweep's snapshot race | arena §3, arena §5 step 0: the sid is removed on every path, at step 0, under the state lock; OT-132 deletes the sweep, and if a gate keeps it, it runs before any Wi-Fi bind |
| 520-2a Step 0 can leave bus mastering on | refusal isn't containment | arena §5: FLR and re-read; then an **uncontained** row in both failure tables, a named line, no I-14(c2) claim |
| 520-2b Step 7 invalidation unchecked | stale identity context under a granted bus master | arena §5 step 7: this note's §4.3 checked update; the failure contract was corrected again in revision 3: see row 529-F5 / 530-2b below |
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

### Relays 529 and 530 (the re-checks of revision 2)

| # | Finding | What changed in revision 3 |
|---|---|---|
| 529-A USB RMRRs | accepted by Janus with prerequisites; **decided (PM)** | §5: retired only after a quiesce that read back as passed; never after a failed one; frames stay reserved; the Linux helper cited as a conditional principle |
| 529-B Storage on `RemapFailed` | rejected by Janus; **decided (PM): refuse** | §6: storage runs only on `Remapping`, all-units-proven-off `NotDriven`, or with no unit to translate; refused on `RemapFailed`, with the failure held on screen before block init. On `Unreadable` storage is refused too (J.c., 2026-12-05; row 539) |
| 529-F1 Surviving translation, V10 | storage under unowned tables; the gate observed one boot | §3 "proven off" (two `TES` reads, no pending command, PMRs cleared); §3.2; §6; V10 holds before block init; `vtd_remap_failed` now expects storage refused |
| 529-F2 Early quiesce refusal | a Q1–Q4 failure left firmware's bus mastering on | §4.1: Q5 always runs as cleanup and is read back; three outcomes (quiesced / quiesce-failed / uncontained), only the first relaxes RMRRs or is blocked or counted; `isolation: partial` line; `vtd_quiesce_fail_bme` with Q4 and Q1 legs |
| 529-F3 Selector vs census | `0x0C/0x03` caught USB4 routers | §4.1: progif `0x30` and `0x20` only; `0x40` and the rest skipped with a line; §6 row |
| 529-F4 Inclusive RMRR bounds | `[0x1000,0x1fff]` rejected | §5: aligned base and checked `limit + 1`, ordered, overflow-safe; oracle cases |
| 529-F5 / 530-2b Failure after `P = 1` | "left not present" false after the new entry; caches unconfirmed even then | §4.3: any failure in either round clears `P`, publishes it and runs a cleanup round; completed → refused; failed → `vtd-unconfirmed`, never granted, everything retained; KATs for each round and unit; arena §5 step 7 and its failure table follow |
| 529-F6 Completion contract | busy-clear only; register invalidation on newer units; drain | §4.4: interface chosen by `VER`/`ECAP.QI`; register completion needs actual granularity global; queued completion needs the wait status and no `FSTS` error; `DRD`/`DWD` drain where supported, else requester quiescence; error-result KAT |
| 529 spec citation | registers are §11.4, not §10.4 | §11: revision 4.0 (June 2022) and Janus's section numbers; the driver's comments corrected in the implementation PR |
| 529 item 4 wording | "no partial enable survives" read as a hardware guarantee | §3: "a partial enable is never reported as a working state"; `RemapFailed` is where units may not be off |
| 529 item 7 V6 | "no owner, then firmware" | §8 V6: `unattributed` until phase and descriptor evidence decide |
| 529 V9 and PMRs | PMR blocks aren't fault records | §8 V9 and T5: a PMR shows on the `pmen` line, and a stuck one is `RemapFailed` |
| 539 Storage on `Unreadable` (Janus: not provably safe) | **decided (J.c.): refuse** in VT-d images | §6: no bind, bus mastering or Identify; the reason held before block init; the state stays `Unreadable`; no unit reads from the damaged table; images without `vtd` unchanged; gates `vtd_unreadable_active_storage` and `vtd_unreadable_units_off`; trap T18 |
| 530 residuals | FLR, R12 KAT layer, `wifi_arena` overlap, the withheld page | the arena note §4, §5, §6, §7 (see the `530 residuals` row above) |

**Decided, no longer disagreements** (revision 2 argued two points; the PM decided both on
2026-12-05):
- **Item 6, USB RMRRs** (kept, with Janus's prerequisites; row 529-A). Revision 2's argument: Janus asks for scoped preservation for every device. For USB host controllers
  this revision relaxes the RMRR instead of preserving it, after a quiesce that reads back as
  complete. Preserving it would mean mapping firmware's SMM buffer into the domain shared by every
  connectivity device, which is the broadening his item warns against, and Linux makes the same call.
  Everything else keeps its RMRRs.
- **Item 4, storage on `RemapFailed`** (reversed; row 529-B). Revision 2's argument, now withdrawn: not refused: I-14 governs connectivity, and refusing storage
  would stop the boot before the screen could show why. The state is surfaced instead (V10).
