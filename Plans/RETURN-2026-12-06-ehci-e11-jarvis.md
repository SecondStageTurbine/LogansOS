<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 2026-12-06: EHCI E11 design read (Relay 642, Jarvis)

**Reviewed:** `claude/ot123-ehci-e11` @ `fcd0c6201`, one file `docs/THINK-2026-12-06-ehci-e11-remapping.md`, stacked on E1 `91774ef66`.

**Verdict: FAIL — two design gaps remain before this is ready to build.** This is a design read of the plan, not an implementation or runtime result. The local semantic-search API at `127.0.0.1:8404` was unavailable; I read the pinned plan and E1/IOMMU source directly.

## Checks

1. **BME-before-fence and pre-fence DMA — FAIL (plan §Design 1–3; E1 `ehci.rs:390–431`, `:551–584`).** The deferred path says to do the BIOS handoff and then clear BME (§Design 1), but does not require clearing and confirming BME as the first operation. E1's existing `bring_up` grants BME before `legacy_handoff`, reset, or allocation; the defer branch must bypass that function until its fence succeeds. Concrete input: a controller is returned by PCI enumeration with `COMMAND.BME=1`, `USBCMD.RS=1`, and a BIOS-owned USBLEGSUP. The described handoff can run while the controller still has DMA permission. Clear and read back BME before handoff or any controller operation, and state that deferred code cannot call `bring_up`, reset, or allocate/touch EHCI DMA structures before the fence.

2. **RMRR handling — FAIL (plan §Design, §Expected failure modes).** `fence_source_id` moves the SID into a domain mapping only the arena; the plan does not examine DMAR RMRRs assigned to EHCI. The IOMMU design documents that identity domains preserve RMRRs, while the arena-only fence does not (`ADR-050 §Fence domains`, `§Identity-first`). Concrete input: a valid DMAR has an RMRR scoped to the EHCI requester, and firmware or the controller still requires an address in that region after remapping. The transition drops that mapping and may break the handoff/host controller. Add an explicit policy and discriminator: prove no EHCI-scoped RMRR is needed after handoff, include any required region without invalidating the c2 claim, or refuse that controller. Cover an RMRR-associated EHCI in the trap analysis.

3. **Companion-controller containment — FAIL (plan §Prior art, §Design, §Scope).** The plan fences each deferred EHCI SID, but does not describe companion UHCI/OHCI functions or their BME state. E1 reports `HCSPARAMS.N_CC` and sets `CONFIGFLAG.CF` (`ehci.rs:395–425`, `:509–520`); fencing the EHCI SID says nothing about a distinct companion SID. Concrete input: an EHCI reports `N_CC>0` and a matching companion PCI function is enumerated with BME already set. Define whether that function remains untouched and unclaimed, or is independently quiesced and fenced before it can DMA; do not infer its containment from the EHCI fence. Include the multi-function case in the trap bank.

4. **Fence-before-E1 structures and per-controller refusal — PASS as specified (plan §Prior art 2–3, §Design 2–3).** The post-IOMMU hook is ordered immediately after `iommu::init`; the plan checks both `iommu::enabled()` and the controller's own `fence_source_id(sid)` result before setting BME and entering E1 bring-up. A false result leaves BME clear. E1's `arena_page()` fences every allocated 4 KiB page, and endpoint buffers/queue pages use that path; this supports the stated arena-only DMA inventory after the ordering gap in check 1 is closed.

5. **`usb_ehci_vtd` and skipped-fence negative control — PASS as a design discriminator (plan §Discriminators).** The plan names a FAT32-stick read, an out-of-arena qTD buffer, a fault attributed to the EHCI SID, and pre/post COMMAND observations. The test-only skipped-fence leg expects no VT-d fault. These distinguish normal operation, actual c2 enforcement, and a bypass. The plan requires observed results; none were run in this design review.

6. **No-`vtd` kill-switch — PASS at the stated behavioral level (plan §Design 4).** The plan keeps the post-IOMMU hook behind `feature = "vtd"` and says `Remapping` cannot arise without the feature, preserving E1's run/refuse decisions. The literal “bit-for-bit” binary claim remains an implementation/build comparison, not something this design read can establish.

7. **I-14 concurrency, liveness, and memory — PASS with the noted RMRR qualification (plan §Concurrency, §Design 2–3; E1 `ehci.rs:322–325`).** Single-threaded boot and dropping the EHCI controller-list lock across `fence_source_id` avoid nesting it with the IOMMU state lock; no ISR or cross-CPU path is introduced. The IOMMU fence path has bounded invalidation waits, and existing E1 waits are bounded. All E1 DMA allocations pass through `arena_page()` and `dma_arena::fence`. The arena-only memory argument is incomplete for a requester with an applicable RMRR, as check 2 describes.

## Required design updates

- Make clearing and confirming BME precede BIOS handoff and every EHCI operation in the deferred path.
- Resolve EHCI-scoped RMRRs and companion-function BME/fencing explicitly, with concrete trap-bank cases.

No tests or gate runs were requested or performed; this return changes documentation only.
