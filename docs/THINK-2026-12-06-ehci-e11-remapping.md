<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK 2026-12-06: EHCI on a machine with a driven IOMMU (trap E11)

**Status:** plan for the PM, stacked on E1 (#168 @ `91774ef66`). Not urgent: the Lenovo 80E3 has no IOMMU, so E1 already runs there.

**Revision 2 (relay 642, Jarvis, `Plans/RETURN-2026-12-06-ehci-e11-jarvis.md`).** Jarvis found three gaps, now closed:
- BME is cleared and read back as the deferred path's very first operation (§Design 1–2);
- an RMRR scoped to the EHCI is never mapped, and the controller is refused unless the BIOS handoff is confirmed (§RMRRs, trap E12);
- companion UHCI/OHCI functions are quiesced on their own and stay unclaimed (§Companions, trap E13).

## The gap
- E1 reads `dma_isolation::state()` before bus mastering. `Remapping` (a DMAR, with `vtd` built) **refuses** (`ehci_logic::isolation_verdict`). That is safe, but a machine with VT-d gets no EHCI.
- The reason is order. `usb::init` runs at `main.rs:828`; `iommu::init` runs later at `main.rs:856`. Before VT-d is up there is no fence domain to put the EHCI function in, so E1 has no I-14(c2) proof to offer.

## Prior art in this tree (the pattern to copy, not a new design)
`rtl8125` already solves the same order problem (`kernel/src/drivers/net/rtl8125.rs`, `bind_containment`, `vtd_fence`):
1. at bind, write PCI COMMAND with **Bus Master Enable cleared** (fail closed, even if firmware left it set);
2. after VT-d, `iommu::enabled()` and then `iommu::fence_source_id(sid)`, where `sid = bus<<8 | dev<<3 | fn`;
3. only on `true`, grant bus mastering.

`fence_source_id` builds the fence domain over `dma_arena::bounds()` on first use and repoints the source ID at it. It returns false if VT-d isn't up or the arena isn't set. `fence_connectivity` already covers USB host controllers by class, but E11 must not rely on it: the proof has to be the EHCI driver's own checked result, per controller, before its own BME write.

## Design
1. **Split the verdict** (`ehci_logic`, pure, KAT-tested):
   - `NoIommu`, `NotDriven`: **Run now** (unchanged).
   - `Remapping`: **Defer**.
   - `Unreadable`, `Unknown`: **Refuse** (unchanged).
2. **At `usb::init`, a deferred controller gets PCI config-space work only, in this order:**
   1. **Clear BME first, then read it back.** Write PCI COMMAND with Bus Master Enable cleared (memory decode left as firmware set it), then read COMMAND back. If BME still reads 1, the controller is **refused** for good: `ehci: not driven: isolation=remapping bme=stuck sid=…`. This comes before anything else. Take a controller that firmware left with `BME=1`, `USBCMD.RS=1` and a BIOS-owned USBLEGSUP (Jarvis's input): from this point it cannot master any cycle. Its schedule may still be "running", but every fetch it tries is blocked at the bridge.
   2. **Quiesce the companions** of the same PCI device the same way (§Companions).
   3. **Record it as deferred.**

   **Before the fence, the deferred path never** calls `bring_up`, `legacy_handoff` or `halt_and_reset`; never writes an EHCI operational register; and never allocates or touches an EHCI DMA structure (`arena_page`, a QH, a qTD, the frame list). The only access is PCI config space: COMMAND, and the class and header-type reads that find companions. A KAT pins this sequence through a fake bus that records each access, so any op outside config space before the fence fails it.
3. **`ehci::init_after_iommu()`** (`#[cfg(feature = "vtd")]`), called in `main.rs` right after `iommu::init()`, before `rtl8125::init`. For each deferred controller:
   1. make sure the arena exists, so the fence domain covers the pages E1 will use;
   2. run the RMRR check (§RMRRs);
   3. call `iommu::enabled() && iommu::fence_source_id(sid)`. The decision is pure: `after_iommu_verdict(enabled, fenced, rmrr) -> Run | Refuse(reason)`;
   4. on Run, **with BME still 0**, run the BIOS handoff (config space) and require it confirmed (§RMRRs). Then halt and reset (MMIO: memory decode, no bus mastering), and only then **set BME**. E1's structure setup follows, from the frame list onward. So BME is granted only on a halted, reset controller whose requester is already in the fence domain;
   5. on Refuse, BME stays 0 and nothing else is touched: `ehci: not driven: isolation=remapping fence=… rmrr=… handoff=… sid=…`.

   This needs E1's `bring_up` split in two: the controller bring-up (handoff, then reset, then BME) and the structure setup. The non-deferred path keeps today's order, so its behaviour is unchanged. Moving BME after reset there too is a separate, optional hardening.
4. **No timing window.** BME is 0 from the first config write until a confirmed fence plus a confirmed handoff plus a reset. If VT-d never enables (`TES` stays clear), every deferred controller is refused, and the result is today's behaviour.
5. **Kill-switch:** without `vtd`, `Remapping` can't occur (`decide` gives `NotDriven`), so EHCI runs E1's path. With `vtd` but no DMAR it's `NoIommu`: also unchanged. That E1's path is bit-for-bit unchanged is a build comparison, made at implementation time (Jarvis's check 6).

## RMRRs (trap E12)
**The gap.** ADR-050 honours RMRRs only through identity domains (§Identity-first: "the firmware-reserved RMRR regions are honored inherently"). `fence_source_id` repoints the SID at an arena-only domain, which drops any RMRR scoped to that requester. Today `acpi::dmar` keeps each RMRR's `[base, limit]` but not its device scope, so the kernel can't even tell whether one names the EHCI.

**Why USB controllers have RMRRs at all.** Firmware gives them to USB host controllers for its own legacy keyboard and storage emulation (SMM drives the controller from a schedule in reserved memory). The emulation runs only while the BIOS owns the controller. Linux reads it the same way: it treats USB-scoped RMRRs as relaxable. That is principle only, read from GPL source and not copied.

**Policy.** An RMRR scoped to the EHCI is **never mapped** into its fence domain, so the c2 claim, "this requester reaches only the arena", stays exact. Instead, the controller is driven only once the BIOS has demonstrably stopped using it:
- **The handoff must be confirmed.** `USBLEGSUP.BIOS_OWNED` reads 0 within `HANDOFF_TIMEOUT_MS`, and `USBLEGCTLSTS`'s SMI enables (15:0) read back 0.
- **E1's "take it anyway" on a timeout does not apply** to a controller with an RMRR in the deferred path: that controller is **refused**, and BME stays 0. A BIOS still running emulation would need the RMRR, and the fence would turn its DMA into faults.
- **No RMRR naming the EHCI:** the handoff result is logged as in E1, and a timeout keeps E1's behaviour. With no RMRR there is nothing firmware can need from that requester's mappings.

**Needed for it.** `acpi::dmar` records each RMRR's device-scope entries as SIDs: the PCI path walked from the start bus, as the DRHD scope already is. The parse gets a **hand-laid byte fixture** (a DMAR with one RMRR whose scope names `00:1d.0`), per the byte-oracle rule. Its bytes are written from the VT-d spec's RMRR and device-scope layouts, not from our own parser.

**Discriminators.**
- KAT `after_iommu_verdict` covers every (`rmrr`, `handoff_confirmed`) case.
- The parse KAT checks the hand-laid fixture.
- At boot: `ehci: rmrr [base,limit] scoped to sid=… not mapped; handoff released=… smi=off`.
- QEMU's DMAR carries no RMRR, so `usb_ehci_vtd` covers only the no-RMRR leg. The RMRR leg is KAT-only until a VT-d laptop with EHCI is on the bench, and is tracked as an acceptance item.

**Wider finding, for the PM.** The same drop applies to every requester `fence_connectivity` or `fence_source_id` moves today: xHCI and the RTL8125. ADR-050's "honored inherently" holds only for identity domains, and the ADR should say so. This is not E11's to fix, but it is the same trap.

## Companions (trap E13)
**The case.** `HCSPARAMS.N_CC > 0` means UHCI or OHCI companion controllers are other functions of the same PCI device. Typically the EHCI is `00:1d.7` with UHCI at `00:1d.0`–`.2`. Each companion has **its own SID**, so the EHCI's fence says nothing about them. E1 sets `CONFIGFLAG.CF`, which routes every port to the EHCI, but a companion can still master DMA if firmware left its BME set (for example, for its own legacy emulation).

**Policy.** We have no UHCI or OHCI driver, so companions stay **unclaimed**: nothing is ever started on them. Before anything else, they are **quiesced** in config space only:
1. find every function on the EHCI's bus and device with class `0x0C03` and prog-if `0x00` (UHCI) or `0x10` (OHCI);
2. clear each one's BME and read it back;
3. a companion whose BME stays set makes the EHCI deferred path **refuse** (`companion … bme=stuck`). An unfenced master on the same device is exactly what (c2) forbids, so this is fail closed.

A function with BME=0 cannot master, so a companion is not fenced: there is nothing to confine. Its legacy-support registers (UHCI's `0xC0`, OHCI's `HcControl.IR`) are not touched, because BME=0 already stops its DMA.

**Scope.** Deferred (Remapping) path only. On a NoIommu or NotDriven machine no fence exists either way, and the companions are left as E1 leaves them (the 80E3 has `N_CC = 0`).

**Discriminators.**
- KAT: the companion match (same bus and device, class `0x0C03`, prog-if `0x00`/`0x10`, never the EHCI's own `0x20`), and the refusal on a stuck BME.
- Scenario: `usb_ehci_vtd` gets a second machine shape, `ich9-usb-ehci1` with its `ich9-usb-uhci1`–`3` companions (QEMU's `masterbus`). It asserts each companion's COMMAND.BME reads 0 after init, and that the EHCI still reads the stick.
- At boot: `ehci: companion 00:1d.0 uhci bme=0 (unclaimed)`.

## Concurrency
- Single-threaded boot, before the scheduler runs EHCI work. `fence_source_id` takes the IOMMU `STATE` lock; the EHCI `CONTROLLERS` lock is not held across that call (CP: lock order, both directions avoided).
- Leave-N-A: no ISR, no cross-CPU path is added.

## Discriminators
- **KATs:** `isolation_verdict` gains `Defer`; `after_iommu_verdict` gets one case per (`enabled`, `fenced`) pair.
- **Scenario `usb_ehci_vtd`** (QEMU `intel-iommu`, `vtd` + `usb-ehci`, the FAT32 stick on EHCI). It must show three things:
  1. `ehci: fenced sid=…`, one controller running, the stick read;
  2. **the (c2) negative leg**, which reuses the existing proof shape in `test_harness.rs` (around line 17826): after the fence, point one qTD buffer outside the arena and expect a VT-d fault whose `last_fault_source_id()` is the EHCI's sid;
  3. bus mastering stayed off until the fence returned (read COMMAND before and after).
- **Negative control:** with the fence call skipped (a test-only path), leg 2 shows no fault, so the scenario can tell a real fence from a fault-free run.

## Expected failure modes
| Mode | What the log shows | Discriminator |
|---|---|---|
| QEMU's EHCI DMA bypasses the vIOMMU | leg 2: no fault | the negative control and the (c2) leg disagree |
| Arena set after the fence domain is built (domain too small) | `fence domain built over arena […]` doesn't cover E1's pages; transfers fault | log the domain bounds next to E1's page addresses |
| `fence_connectivity` already repointed the sid | `fence_source_id` returns true again (idempotent) | assert the call's result, not a fresh build |
| Firmware left BME=1 and RS=1 with the BIOS owning the controller | `bme=stuck` if the clear doesn't stick | the very first config write clears BME and reads it back; the KAT pins the order |
| An RMRR scoped to the EHCI, still needed by BIOS emulation | `rmrr … not mapped; handoff released=false` | the RMRR is never mapped; an unconfirmed handoff refuses the controller (E12) |
| A companion UHCI/OHCI left mastering | `companion … bme=stuck` | the companion's BME is cleared and read back; stuck refuses the EHCI (E13) |

## Scope
- `ehci.rs` (`bring_up` split in two), `ehci_logic.rs`, `acpi/dmar.rs` (RMRR device scopes plus the byte fixture), one `main.rs` call, and one scenario with two machine shapes and its xtask entry. No new invariant: this is I-14(c2) applied to EHCI and its companions.
- AMD-Vi (IVRS) stays `NotDriven` until OT-132, so E11 is Intel-only for now.
