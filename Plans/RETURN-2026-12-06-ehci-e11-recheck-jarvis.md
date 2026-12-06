<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 2026-12-06: EHCI E11 narrow re-check (Relay 647, Jarvis)

**Reviewed:** `claude/ot123-ehci-e11`, `fcd0c6201..e8350f1f4` (docs only), chiefly `docs/THINK-2026-12-06-ehci-e11-remapping.md`. This re-check addresses the three gaps from relay 642; it is a design review, not an implementation or runtime result.

## Checks

1. **BME-first and no pre-fence controller/DMA work — CLOSED (§Design 2–4, lines 28–43).** The deferred path clears COMMAND.BME and reads it back before any other action; a stuck bit refuses the controller. Companion checks are also config-space-only. The plan explicitly forbids `bring_up`, `legacy_handoff`, `halt_and_reset`, operational-register writes, and EHCI DMA structure allocation/access before the fence, and specifies a fake-bus KAT that pins access order. After the fence it requires handoff, halt/reset, then BME, with the bring-up split preserving the non-deferred order. The order is specified adequately; implementation and KAT execution remain unreviewed.

2. **EHCI-scoped RMRR — CLOSED as design policy, KAT-only leg disclosed (§RMRRs, lines 45–63; ADR-050 V2 amendment on main).** The policy explicitly never maps an EHCI RMRR into the arena-only fence domain. The device runs only after BIOS ownership clears and SMI enables read back zero; otherwise it is refused with BME left clear. DMAR parsing is to retain RMRR device scopes and has a hand-laid fixture for `00:1d.0`. The plan clearly says QEMU covers only the no-RMRR leg and the RMRR leg is KAT-only pending a VT-d EHCI bench. That is an explicit acceptance limitation, not an unmentioned coverage claim. This checks design completeness only; no parser implementation or KAT execution was part of this docs range.

3. **Companion-controller containment — CLOSED (§Companions, lines 65–80).** Matching UHCI/OHCI functions on the same bus/device remain unclaimed; each has its own BME cleared and read back before the fence. A stuck companion BME refuses the EHCI. The plan scopes this to the deferred path, includes KAT discriminators for matching and stuck BME, and adds the `ich9-usb-ehci1` scenario shape asserting companion BME is off while EHCI still reads the stick.

No implementation tests or runtime gates were run; this range changes documentation only.
