<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK 2026-12-06: EHCI on a machine with a driven IOMMU (trap E11)

**Status:** plan for the PM, stacked on E1 (#168 @ `91774ef66`). Not urgent: the Lenovo 80E3 has no IOMMU, so E1 already runs there.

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
   - `Remapping`: **Defer**. At `usb::init`, find the controllers and do the BIOS handoff only if it needs no DMA. Clear BME, start nothing, and record them as `deferred`.
   - `Unreadable`, `Unknown`: **Refuse** (unchanged).
2. **`ehci::init_after_iommu()`** (`#[cfg(feature = "vtd")]`), called in `main.rs` right after `iommu::init()`, before `rtl8125::init`. For each deferred controller:
   - make sure the arena exists, so the fence covers the pages E1 will use;
   - `iommu::enabled() && iommu::fence_source_id(sid)`. This decision is pure too: `after_iommu_verdict(enabled, fenced) -> Run | Refuse(reason)`;
   - on Run: set BME and run E1's existing bring-up. On Refuse: leave BME clear and log `ehci: not driven: isolation=remapping fence=failed sid=…`.
3. **No timing window.** BME is never set before a confirmed fence. If VT-d never enables (`TES` stays clear), every deferred controller is refused, and the result is today's behaviour.
4. **Kill-switch:** without `vtd`, `Remapping` can't occur (`decide` gives `NotDriven`), so the build is bit-for-bit E1. With `vtd` but no DMAR, it's `NoIommu`: also unchanged.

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
| Firmware BIOS handoff needs DMA | handoff times out before the fence | the handoff is register-only (USBLEGSUP), so this can't happen; the KAT pins that the deferred path runs no transfer |

## Scope
- One driver file (`ehci.rs`), `ehci_logic.rs`, one `main.rs` call, one scenario and its xtask entry. No new invariant: this is I-14(c2) applied to EHCI.
- AMD-Vi (IVRS) stays `NotDriven` until OT-132, so E11 is Intel-only for now.
