<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# PR body (draft, branch-only): OT-132, VT-d on in image A

Branch `claude/ot131-ot132-vtd-in-images`, stacked on Seat K's #209 (`claude/ehci-legsup-handoff-rebased`
at `69f4fb4e9`: the PCI extent and alignment fixes and the byte-wide EHCI handoff), which is not yet
on `main`. Its first commit is the restack: OT-123 E11 (Seat K's DMAR scopes) and OT-132 through round
3, as one commit, with E11's duplicate handoff logic dropped for #209's. The design is `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`. Read §4.5 first:
it lists every xHCI bind exit and every site that can set Bus Master Enable.

## What it does

- **Image A gets `vtd`.** VT-d comes up before any DMA driver starts (design §2).
- **Order at boot:**
  1. every xHCI is quiesced (Q1–Q5);
  2. every EHCI and its UHCI/OHCI companions are withheld (§4.1): taken from firmware in config space
     (EHCI semaphore by a byte write, then the SMI enables off; UHCI LEGSUP off; OHCI can't be),
     then bus mastering off and read back;
  3. VT-d init reads every unit, turns firmware's translation off, checks the units are compatible,
     runs the RMRR preflight, builds the identity domain (withheld USB controllers in the blocked
     domain from this first table), and enables translation on every unit;
  4. the isolation state records the outcome: `Remapping`, `NotDriven`, `NoIommu`, `Unreadable` or
     `RemapFailed` (§3).
- **One policy table.** `kernel/src/drivers/vtd_policy_logic.rs` is design §6 in code. It gives each
  state and driver class its action and the line printed for it. Storage, network, RTL8125, xHCI,
  EHCI, HD Audio, the Intel accelerator, virtio-accel, the refusal sweep and the census all read it.
- **The refusing states.** On `Unreadable`, `RemapFailed` and an undecided state, a sweep before block
  init clears bus mastering on every function the table refuses, with a readback. A stuck bit prints
  `UNCONTAINED`.
- **The checked re-point (§4.3).** It clears `P`, runs a checked invalidation round on every unit,
  writes the new entry, runs a second round, and cleans up on failure. Its completion contract is
  §4.4, and it refuses after APs start.
- **The xHCI bind.** It fences with the checked re-point. A failure guard is armed before any exit
  (§4.5 A). Unbound controllers go into the blocked domain.
- **EHCI is withheld on a VT-d boot** (D6 below), on any outcome. A second sample of bus mastering
  after init, and the census, report a function whose bit is set when sampled as UNCONTAINED. A
  withheld controller is called contained only where the blocked domain is in force: translation
  on, its entry reading back blocked, a unit covering it, and no unconfirmed update, all read from
  the live VT-d state. Otherwise it is "not driven by this kernel", and a take that didn't complete
  is never counted as contained.
- **Kill-switch.** `vtd` off is the previous layer byte for byte. `scripts/ot132-killswitch-recipe.sh`
  builds both sides at image A's settings and checks:
  - `.text`, `.rodata` and `.requests` are identical;
  - the complete relocation tables are identical (section, offset, type, symbol, addend, order and
    count; relay 788 F10);
  - every `.data` difference is a panic-location line or column.

## Deviations from the design as first reviewed

| # | Deviation | Why |
|---|---|---|
| D1 | xHCI bus mastering is granted right after the fence, before the rings are programmed (CP-77 exception) | QEMU's xHCI reads its event-ring segment table when ERSTBA is written, which needs bus mastering. On `Remapping` the fence domain already bounds it; the failure guard covers every later exit (§4.5 A) |
| D2 | Any RMRR in usable RAM is refused (`rmrr-conflict`), with no reserve-and-continue | At preflight the kernel can't tell a free frame from an allocated one. This fails closed. §5 and the arena note state it as built |
| D3 | The late re-point refusal is compiled in on product kernels; test kernels arm it explicitly | Harness cells re-point after AP start on purpose. `vtd_late_repoint_product` runs the product-shaped refusal |
| D4 | (superseded by D6) EHCI was not quiesced in the xHCI early phase | — |
| D5 | The multi-unit positions are covered by pure KATs; the forced-QI cell injects after a real round | QEMU has one unit at VER 1.0. The Zenbook run prints `inv=` per unit |
| D6 | **EHCI and UHCI/OHCI are withheld on a boot where VT-d is attempted** (relay 760, PM-proposed; firmware ownership taken in config space, relay 788) | No target has both an EHCI and an IOMMU we drive (§4.1, "EHCI on a VT-d boot") |
| D7 | (withdrawn, relay 843 R4-2) A boot that ended `NotDriven`/`NoIommu` released each withheld EHCI to its driver | E1's bring-up grants bus mastering before it halts a controller firmware may have left running, so the release was not an arena-only transition. Nothing is released now; the cost is stated in design §4.1 |

**D6 in full** (design §4.1, "EHCI on a VT-d boot"):
- **Before VT-d's first write**, each EHCI/UHCI/OHCI function is taken from firmware in config space,
  then its bus mastering is cleared and read back. The code doesn't need the EHCI driver built.
  - EHCI: OS semaphore set with a one-byte write to USBLEGSUP + 3 (#209's `pci::config_write8`); a
    bounded wait for the BIOS semaphore (at least 1 s; uncalibrated, so about 4 s on a 2.5 GHz
    TSC); SMI enables cleared and read back. A timeout is
    reported, never forced. A legacy capability past 0xf8 writes nothing (#209's extent rule).
  - UHCI: LEGSUP's enables cleared and read back.
  - OHCI: can't be taken in config space, so never counted as contained.
- **Blocked entry from the first table VT-d enables.** There is no re-point window after TE. The
  entry counts only where the blocked domain is in force (relay 843 R4-1).
- **Bus mastering sampled again** after init and at the census: a bit set when sampled is
  UNCONTAINED. A bit set and cleared between samples, or set after the census, isn't seen.
- **One line per function and one count line.** Neither says "VT-d is enabled" on a fallback boot.
- **The per-controller USB RMRR line** no longer says a withheld controller stays identity (§5).
- **What it gives up:** every port behind an EHCI, UHCI or OHCI on a boot that starts as `Remapping`,
  including one that ends `NotDriven`/`NoIommu` (USB 1.1 keyboards and mice included), and firmware's
  legacy keyboard emulation where the SMI read-back shows it off. That holds per kind and read-back.
  For an EHCI, semaphore ownership and the SMI read-back are separate results: a timeout with the
  enables read back 0 is "firmware kept the semaphore, SMIs off", neither untouched nor SMI-on. An
  OHCI isn't touched, and an unknown EHCI capability writes nothing.
- **When to revisit:** when a target with both an EHCI and a driven IOMMU is named.
- **The cells:**
  - `usb_ehci_vtd` (ich9: EHCI and three UHCI) checks the take, both reads and the blocked domain,
    and that a seam-injected firmware re-enable on 1d.2 is reported UNCONTAINED;
  - `usb_ehci_vtd_five`'s seam leaves its last EHCI uncovered: its stored blocked entry must read
    "not driven by this kernel" and the census `vtd-uncovered` (R4-1, the production wiring);
  - `usb_ehci_vtd_fallback` checks nothing is bound, the same re-enable on a UHCI (UNCONTAINED), and
    that every other function reads "not driven by this kernel", never "contained".
- **A duplicate to note:** `usb_firmware_logic::find_legacy_cap` repeats #209's
  `ehci_logic::find_legacy_cap`, extent rule included, because `ehci_logic` is compiled only with
  `usb-ehci`. Sharing one copy means moving #209's walk out of the `usb` module; left for after #209
  lands.
- **The verdicts (relay 788 (c), relay 843 R4-1):** "contained" only where the blocked domain is in
  force (all four conditions, from the live state), the take completed and both samples read 0;
  "not driven by this kernel" where it isn't in force; "firmware may still own" where the take
  didn't complete. A NOTICE line names every function not counted as contained, on any state.

## Concurrency pitfall bank (`docs/concurrency-pitfalls.md`)

| Entry | Class | Introduce / guard / N/A | Guard | Discriminator |
|---|---|---|---|---|
| CP-77 | Bus mastering before the DMA target is fenced | guards (D1 is the stated exception) | the fence (checked re-point) precedes every grant; grants read the table | `vtd_usb_fence`; `vtd_xhci_bind_fail*` |
| CP-118 (new) | A context entry rewritten in place while a unit may cache the old one | guards | not-present first, a checked round, then the new entry with `P` last, then a second round; `clflush` of every new frame on non-snooping units | `vtd_stale_iotlb`; `vtd_unbound_usb_blocked` (frames zeroed == flushed) |
| CP-119 (new) | An invalidation counted complete because its busy bit cleared | guards | §4.4: busy clear **and** actual granularity global, or the queue's wait status written **and** no FSTS error, on every unit, every round | `vtd_invalidate_timeout`, `_qi`; host KATs |
| CP-120 (new) | A context-entry writer that runs after APs start | guards | `repoint` refuses after `note_aps_starting` | `vtd_late_repoint`, `vtd_late_repoint_product` |
| (lock scope) | Allocation under the VT-d state lock (a leaf `SwitchMutex`) | guards; no new CP | nothing allocates under `STATE`; `lock_state()` records the holder; on test kernels the allocators count holder allocations, and every cell's success exit fails on a nonzero count. §4.5 E states what the count misses | every cell |
| Lock order | The xHCI/EHCI/audio driver locks vs `STATE` | N/A | `STATE` is a leaf: no driver lock is held across a VT-d call | code read |
| ISR / I-14(a) | Fault drain | N/A | process-context polling, bounded per unit, no governance lock | `vtd_unbound_usb_blocked` (fault recorded) |

## Trap bank (design §11, as it stands after the EHCI cut)

| Trap | Handled in | Discriminator |
|---|---|---|
| T1 invalidation timeout reported as success | §4.3, §4.4 | `vtd_invalidate_timeout`, `_qi` |
| T2 stale cached translation after a re-point | §4.3 | `vtd_stale_iotlb` |
| T3 a present context entry rewritten in place | §4.3 | `vtd_stale_iotlb` |
| T4 firmware left translation on | §3.2 (TE/QIE off, proven-off readback) | `vtd_unreadable_active_storage`, `vtd_off_firmware_te`; Zenbook `gsts` |
| T5 firmware PMRs left enabled | §3; `clear_pmr` requires EPM and PRS both 0 | host KAT `pmrs_off_needs_both_bits_clear`; Zenbook `pmen` |
| T6 units with different capabilities | §3.1 intersection | host KATs |
| T7 xHCI handoff timeout, SMIs still on | §4.1 Q2–Q3 (an incomplete capability walk fails Q2) | host KATs; `vtd_quiesce_fail_*` |
| T8 bus mastering cleared while the controller runs | §4.1 Q4 before Q5 | the Q4 line |
| T9 config space and the legacy capability survive HCRST | §4.1 Q3, Q5 readbacks | readbacks |
| T10 RMRR misaligned, reversed, overflowing, above identity coverage | §5 preflight | byte oracle; host KATs |
| T11 RMRR in usable RAM | §5 (D2) | `rmrr-conflict` |
| T12 a USB RMRR still needed after the OS owns the controller | §5 (retired only after a passed quiesce) | V5 |
| T13 a device DMAing before any domain exists | §2 order | the census |
| T14 register invalidation rejected on newer units | §4.4 queued interface | `vtd_invalidate_timeout_qi`; Zenbook `inv=` |
| T15 an invalidation ignored (actual granularity 0, or a queue error) | §4.4 | host KAT |
| T16 an early quiesce failure leaves firmware's bus mastering on | §4.1 (Q5 always runs) | `vtd_quiesce_fail_bme`, `_bar` |
| T17 storage run under tables we don't own | §6 (refused on `RemapFailed`) | `vtd_remap_failed` |
| T18 storage run behind a damaged DMAR | §6 (refused on `Unreadable`) | `vtd_unreadable_*`, `vtd_dmar_unparsable` |
| T19 a requester no unit covers, fenced anyway | §4.3 (`repoint` refuses an uncovered sid) | `vtd_uncovered` |
| T20 a DRHD unit outside segment 0 | §5 (`unsupported:segment`) | host KAT |
| T21 a refusing state leaves firmware bus mastering on an unnamed class (NPU, ISH/HECI, Thunderbolt) | §4.5 C deny-list sweep | `vtd_sweep_unnamed`; host KATs |
| T22 a bridge's bus mastering forwards downstream DMA | §4.5 C (each downstream function swept; hotplug must sweep first) | design statement; the boot line names each bridge |
| T23 an xHCI bind exit that leaves the chosen controller unblocked or running | §4.5 A (guard armed before every exit; readable-HCH halt) | `vtd_xhci_bind_fail`, `_running`, `vtd_xhci_arena_fail` |
| T24 the framebuffer unknown, translation enabled over it | §3 (`unsupported:fb-unknown`) | `vtd_fb_unknown` |
| T25 the boot token honoured outside the run image | §8 (`vtd-boot-menu` only in `--vtd-menu`) | xtask tests |
| T26 **EHCI owned by firmware's SMI handler during and after VT-d** | §4.1 D6: taken in config space (semaphore, SMI enables), bus mastering off before VT-d's first write, blocked from the first table | `usb_ehci_vtd`, `_five`, `_fallback`, `vtd_ehci_no_driver`; host KATs (`firmware_take`) |
| T27 a test seam changing the `vtd`-off kernel through inlining | seams are `#[cfg]`, not `cfg!()`; `vtd`-off `xhci::init` kept verbatim | the kill-switch recipe |
| T28 a dword write to USBLEGSUP writes the BIOS semaphore back (EHCI 1.0 §2.1.7) | the OS semaphore is written as one byte at +3 | host KAT `ehci_handoff_writes_only_the_os_byte_and_clears_the_smis` (every write logged) |
| T29 **firmware's SMI handler sets bus mastering again after the readback** (EHCI 1.0 §2.1.8 lists a COMMAND write as an SMI source; relay 788) | can't be prevented; detected by the second read after init and by the census, reported UNCONTAINED; blocked on `Remapping` | the re-enable seam in `usb_ehci_vtd` (Remapping) and `usb_ehci_vtd_fallback` (NotDriven) |
| T30 OHCI's ownership change is MMIO-only (HcControl.IR / HcCommandStatus.OCR) | never counted as contained | host KAT `ohci_is_never_taken_in_config_space` |
| T31 a relocation comparison filtered by type misses a changed non-RELATIVE entry (relay 788 F10) | the recipe compares the complete tables, and accepts no Location record with a non-RELATIVE relocation in it | the recipe's self-tests (the R_X86_64_64 counterexample) |

## OT-123 E11/E12/E13 items retired by D6 (for PM-STATE)

On a boot where VT-d is being enabled, the following are retired.

**E11 (`docs/THINK-2026-12-06-ehci-e11-remapping.md`):**
- *Retired:*
  - Design 1, the `Defer` verdict on `Remapping`. `ehci_logic::isolation_plan` was replaced earlier in
    this lane, and now nothing defers.
  - Design 2.3, "record it as deferred" (the `DEFERRED` list).
  - Design 3, `ehci::init_after_iommu`: the fence, the RMRR check, the confirmed handoff, halt and
    reset, and bus mastering granted behind the fence. The function and its `main.rs` call are
    removed.
  - The "`bring_up` split in two": the deferred parameter is gone, so `bring_up` is E1's path only.
  - Discriminators: `usb_ehci_vtd` leg 1 (fenced, stick read), leg 2 (the (c2) out-of-arena qTD
    fault) and leg 3 (bus mastering off until the fence).
  - The negative control `usb_ehci_vtd_nofence` (scenario and feature removed).
- *Carried, changed:*
  - Design 2.1 (bus mastering first, read back) now runs in `iommu::withhold_ehci`, before VT-d's
    first write rather than at `usb::init`. It has no driver dependency, covers every EHCI, and isn't
    capped at four.
  - Design 4 ("BME 0 from the first config write"): bus mastering now stays 0 for the whole boot,
    on any outcome, as far as this kernel's writes go.
  - Design 5, the kill-switch: E1's path is unchanged without `vtd`, and on a `vtd` image with no
    IOMMU we drive.
- *Kept, with no kernel caller:* the pure logic and its host KATs in `ehci_logic`:
  - `quiesce_for_defer`, `defer_all`, `QuiesceRefusal`, `ConfigSpace`;
  - `fence_verdict`, `handoff_verdict`, `confirmed_handoff`, `LegacyRegs`, `HandoffResult`.

  They're kept for the revisit; the PM may delete them instead.

**E12 (RMRRs):**
- *Retired:*
  - The policy "an RMRR scoped to the EHCI is never mapped; the controller runs only after a
    confirmed handoff". There's no EHCI fence or bind on a VT-d boot.
  - The acceptance item "the RMRR leg on a VT-d laptop with EHCI".
- *Kept:* the RMRR device-scope parse and its byte fixture (`acpi::dmar`, Seat K), which OT-132's §5
  preflight uses. `DmarInfo::rmrrs_for_source_id` has no kernel caller now.
- *Not retired:* the "wider finding" (a fence drops RMRRs scoped to the requester). OT-132 §5 handles
  it for xHCI and the RTL8125.

**E13 (companions):**
- *Retired:* "a stuck companion refuses the EHCI". The EHCI is never driven anyway; a stuck
  companion prints `UNCONTAINED` on its own line.
- *Carried, widened:* every UHCI/OHCI function on the bus (not only the EHCI's own device) has bus
  mastering cleared and read back before VT-d, and is blocked after it.
- *Kept:* the companion-match KAT in `ehci_logic`. The `usb_ehci_vtd` cell's ich9 shape (EHCI and
  three UHCI) now asserts all four withheld, read 0 and blocked.

**Unchanged:** E1 on `NoIommu`/`NotDriven`-from-the-start machines (the Lenovo 80E3, the AMD laptop).
`usb_ehci_iommu` and `usb_ehci_hs` pass as before.

## Weakened or removed tests (each with its reason)

| Test | Change | Reason |
|---|---|---|
| `usb_ehci_vtd` | expects the EHCI and its companions withheld (taken, bus mastering 0 before VT-d, blocked, nothing bound) instead of fenced and driven; one UHCI is now expected UNCONTAINED (the injected re-enable) | D6: the behaviour it proved is retired; the re-enable is the T29 discriminator |
| `usb_ehci_vtd_fallback` | expects every function "not driven by this kernel" (never "contained") and one re-enabled UHCI UNCONTAINED | relay 788 (c); the release it briefly checked was withdrawn (D7) |
| `usb_ehci_vtd_five` | strengthened: one EHCI is left uncovered and must not count as contained | relay 843 R4-1 |
| `usb_ehci_vtd_nofence` | removed | the negative control for a fence that no longer exists |
| `ehci-logic-tests` `remapping_defers_only_when_vtd_is_built` | now `remapping_refuses_without_vtd` (the non-`vtd` rows); the `vtd` row moved to the §6 table test | `isolation_plan` was replaced by the table; no assertion was dropped |
| refusal cells (`vtd_unreadable_*`, `vtd_remap_failed`, `vtd_dmar_unparsable`) | strengthened: storage bus mastering is forced on first and must read 0 | relay 707 F2 |

## What is not proven

**The SMM argument, in its own words.** SMM is inside the trust boundary: firmware that runs in SMM
can already read and write all of memory without any device, so a device it re-enables adds no reach
it didn't have. On the fallback branch, an SMI-set bus master bit is today's boot, not worse: an image
without VT-d leaves these controllers to firmware entirely. So what this lane owes is honesty plus
cheap hardening, not a proof against firmware. A withheld controller that firmware still owns is
**not driven by this kernel**; it is called contained only where the blocked domain is in force.

**Firmware and the withheld USB controllers (D6):**
- **An SMI handler that ignores the take.** Ownership is taken only as far as config space reaches.
  Firmware entered from another SMI source can still set bus mastering. A bit set when sampled is
  reported UNCONTAINED; nothing prevents it. A bit set and cleared between samples, or set after the
  census, isn't seen at all. Where the blocked domain is in force its DMA faults; elsewhere nothing
  stops it.
- **Firmware emulation is stopped only where the SMI enables read back 0.** For an EHCI that is
  USBLEGCTLSTS, read back after the clear whether or not firmware released the semaphore: ownership
  and SMI-off are separate results. For a UHCI it is LEGSUP. An OHCI isn't touched, an unknown EHCI
  capability gets nothing written, and enables that stayed on stay on. Firmware may keep emulating
  through any of those, CPU-driven. A read-back of 0 is a sample, not a lock.
- **The interval before our TE.** Where firmware left translation on, §3.2 turns it off before our
  tables exist. Between that and our TE, nothing translates, and only the take and bus mastering off
  stand. Re-pointing a live root table would need firmware's tables copied first, and this design
  doesn't do that.
- **In-flight DMA.** Clearing bus mastering stops new requests. It doesn't recall one already issued,
  and no drain is claimed (the halt was removed with E11).
- **OHCI** is never taken and never counted as contained.
- **No real EHCI/UHCI/OHCI firmware has been run.** QEMU's EHCI has a legacy capability firmware
  doesn't own. A BIOS that holds the semaphore, or a stuck SMI enable, is covered only by host KATs.

**VT-d on real silicon (the Zenbook run, §8):**
- firmware-left TE and PMR;
- several units;
- a VER 6 unit (queued invalidation);
- real IOTLB behaviour (QEMU runs one unit with `caching-mode=on`).

RTL8125 and EHCI silicon aren't on the Zenbook, and EHCI behind VT-d is out of scope.

**Coverage by reading, not by a cell:**
- §4.5 A2b, the two-xHCI case where the first fails its quiesce. One-controller failures have cells.
- The refusal sweep's limits (§4.5 C): a function behind a bridge whose own bit won't clear (it
  prints UNCONTAINED), hotplug (none in this kernel), and USB4 tunnels.
- The allocation-under-lock guard is a detector for the paths the cells run, not a proof that no path
  allocates (§4.5 E lists what it can't see).
- D2: a machine whose firmware puts an RMRR in free usable RAM boots `Unreadable`. No target is known
  to do that, and none has been checked.

**What the kill-switch proves:** the `vtd`-off kernel is the previous layer, byte for byte, at image
A's settings. It says nothing about the `vtd`-on image, which only the cells and the Zenbook run
cover.

## Evidence (local; landing mode, no CI)

All on the branch tip after relay 865 (stacked on #209 at `69f4fb4e9`):

- Cells, `NEO_SMP=4`, each also checking zero allocations under the VT-d lock at its success exit:
  - QEMU 10.2.3: 44/44;
  - QEMU 8.2.2: 43/43. `vtd_virtio_accel_refused` needs `vhost-user-test-device-pci`, which 8.2
    lacks.
- Kill-switch recipe against `69f4fb4e9` (#209's head): `.text`, `.rodata` and `.requests`
  byte-identical; the complete relocation tables identical (2194 entries); every `.data` difference
  is in a panic-location line/column field.
- Host tests pass with and without `vtd`.
- `scripts/worker-close-gate.sh` satisfied, with `CLOSE_GATE_MAIN_REF` set to #209's branch (the base
  this lane is stacked on).

**Not proven in QEMU (the Zenbook run, §8):**
- real firmware-left TE/PMR;
- several units;
- a VER 6 unit (queued invalidation);
- RTL8125 and EHCI silicon. The Zenbook has neither, and EHCI behind VT-d is now out of scope.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AF7X2NrcWAuSzY8qtWR7pG
