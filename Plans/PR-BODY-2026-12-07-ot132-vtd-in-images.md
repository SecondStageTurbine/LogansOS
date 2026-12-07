<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# PR body (draft, branch-only): OT-132, VT-d on in image A

Branch `claude/ot131-ot132-vtd-in-images`, stacked on Seat K's `0e9223e1d` (OT-123 E11 DMAR scopes;
not yet on `main`). The design is `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md`. Read §4.5 first:
it lists every xHCI bind exit and every site that can set Bus Master Enable.

## What it does

- **Image A gets `vtd`.** VT-d comes up before any DMA driver starts (design §2).
- **Order at boot:**
  1. every xHCI is quiesced (Q1–Q5);
  2. every EHCI and its UHCI/OHCI companions are withheld (bus mastering off, §4.1);
  3. VT-d init reads every unit, turns firmware's translation off, checks the units are compatible,
     runs the RMRR preflight, builds the identity domain, and enables translation on every unit;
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
- **EHCI is never driven on a VT-d boot** (D6 below).
- **Kill-switch.** `vtd` off is the previous layer byte for byte. `scripts/ot132-killswitch-recipe.sh`
  builds both sides at image A's settings and checks:
  - `.text`, `.rodata` and `.requests` are identical;
  - the relocations are identical;
  - every `.data` difference is a panic-location line or column.

## Deviations from the design as first reviewed

| # | Deviation | Why |
|---|---|---|
| D1 | xHCI bus mastering is granted right after the fence, before the rings are programmed (CP-77 exception) | QEMU's xHCI reads its event-ring segment table when ERSTBA is written, which needs bus mastering. On `Remapping` the fence domain already bounds it; the failure guard covers every later exit (§4.5 A) |
| D2 | Any RMRR in usable RAM is refused (`rmrr-conflict`), with no reserve-and-continue | At preflight the kernel can't tell a free frame from an allocated one. This fails closed. §5 and the arena note state it as built |
| D3 | The late re-point refusal is compiled in on product kernels; test kernels arm it explicitly | Harness cells re-point after AP start on purpose. `vtd_late_repoint_product` runs the product-shaped refusal |
| D4 | (superseded by D6) EHCI was not quiesced in the xHCI early phase | — |
| D5 | The multi-unit positions are covered by pure KATs; the forced-QI cell injects after a real round | QEMU has one unit at VER 1.0. The Zenbook run prints `inv=` per unit |
| D6 | **EHCI and UHCI/OHCI are never driven on a boot where VT-d is being enabled** (relay 760, PM-proposed) | No target has both an EHCI and an IOMMU we drive (§4.1, "EHCI on a VT-d boot") |

**D6 in full:**
- **What it does:** bus mastering is cleared and read back in config space before VT-d's first write,
  by code that doesn't need the EHCI driver built. Each function goes into the blocked domain after
  VT-d where the table says so, and the boot prints one line per function.
- **What it gives up:** USB 2.0 behind an EHCI on a machine with a driven IOMMU.
- **When to revisit:** when such a target is named.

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
| T26 **EHCI owned by firmware's SMI handler during and after VT-d** | §4.1 D6: bus mastering off before VT-d's first write, blocked after; never driven | `usb_ehci_vtd`, `_five`, `_fallback`, `vtd_ehci_no_driver` |
| T27 a test seam changing the `vtd`-off kernel through inlining | seams are `#[cfg]`, not `cfg!()`; `vtd`-off `xhci::init` kept verbatim | the kill-switch recipe |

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
  - Design 4 ("BME 0 from the first config write"): bus mastering now stays 0 for the whole boot.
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
| `usb_ehci_vtd` | expects the EHCI and its companions withheld (bus mastering 0 before VT-d, blocked, nothing bound) instead of fenced and driven | D6: the behaviour it proved is retired |
| `usb_ehci_vtd_nofence` | removed | the negative control for a fence that no longer exists |
| `ehci-logic-tests` `remapping_defers_only_when_vtd_is_built` | now `remapping_refuses_without_vtd` (the non-`vtd` rows); the `vtd` row moved to the §6 table test | `isolation_plan` was replaced by the table; no assertion was dropped |
| refusal cells (`vtd_unreadable_*`, `vtd_remap_failed`, `vtd_dmar_unparsable`) | strengthened: storage bus mastering is forced on first and must read 0 | relay 707 F2 |

## Evidence (local; landing mode, no CI)

- Cells, `NEO_SMP=4`, each also checking zero allocations under the VT-d lock at its success exit:
  - QEMU 10.2.3: 44/44;
  - QEMU 8.2.2: 43/43. `vtd_virtio_accel_refused` needs `vhost-user-test-device-pci`, which 8.2
    lacks.
- Kill-switch recipe against `0e9223e1d`: `.text`, `.rodata` and `.requests` byte-identical;
  relocations identical; every `.data` difference is in a panic-location line/column field.
- Host tests pass with and without `vtd`.
- `scripts/worker-close-gate.sh` satisfied.

**Not proven in QEMU (the Zenbook run, §8):**
- real firmware-left TE/PMR;
- several units;
- a VER 6 unit (queued invalidation);
- RTL8125 and EHCI silicon. The Zenbook has neither, and EHCI behind VT-d is now out of scope.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AF7X2NrcWAuSzY8qtWR7pG
