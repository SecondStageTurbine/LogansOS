<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 507-508: #168 (OT-123 EHCI E1), the EHCI host controller for high-speed root-port devices (2026-12-05)

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail. Push each RETURN to its named branch
(`git fetch origin && git checkout -B <branch> origin/main`).

- **Head:** `8f817dfb` on `claude/ot123-ehci-e1`, stacked on #163 (E0, cleared). **Review range:** `d4a7e839..8f817dfb`.
  Quick tier green: run 47458498934.
- **Design:** `docs/THINK-2026-12-04-ehci-80e3.md` on `main` (E1). The target is the Lenovo 80E3's USB 2.0 ports, on
  an AMD EHCI controller, with **no IOMMU**: J.c.'s rule of 2026-12-04 (`CLAUDE.md`, the I-14 section) lets a driver
  run DMA under the fenced arena alone there, with the machine-wide notice (#171). No QEMU coverage proves the real
  controller; the Lenovo is the acceptance proof.

## Section 507: Atlas, the code
**MODEL** GPT-6-Luna, **EFFORT** high. One driver, no SMP core, no new syscall.
- [ ] **Bring-up order:** taking ownership from the BIOS (the legacy-support handoff), halt, reset, the periodic and
  async schedules, port power and reset, and the hand-over of full- and low-speed devices to a companion controller
  or their refusal. Each step bounded by a timeout, each failure leaving the controller halted.
- [ ] **Queue heads and transfer descriptors:** layouts match the EHCI specification, with hand-laid byte oracles
  from the raw spec; alignment and the 4 KiB page-crossing rules hold; a descriptor is never reused while the
  controller can still see it.
- [ ] **Completion and errors:** halted, babble, transaction error and data-buffer error each map to the seam's
  error, and the seam's `recover` works on EHCI as on xHCI.
- [ ] **The seam is used as designed:** the class drivers reach EHCI only through `usb::host`, with `Link` filled.
- [ ] **The trap bank** in the PR body covers the documented EHCI field traps (the BIOS handoff, the async advance
  doorbell, the frame list, the companion controllers), each with its discriminator for a blind run.
- [ ] **Kill-switch:** with `usb-ehci` off, nothing compiles in.
- [ ] Nothing weakened.
**RETURN:** `Plans/RETURN-2026-12-05-pr168-ehci-e1-review-atlas.md` on `codex/pr168-ehci-e1-review-atlas`.

## Section 508: Depak, containment (I-14)
**MODEL** DeepSeek. Start the RETURN with one line saying this is the containment read.
1. **Every DMA buffer** (the frame list, every queue head and descriptor, every data buffer) comes from
   `dma_arena::fence`, and no address the controller sees points outside it. Name any that doesn't.
2. **The interrupt path** takes no AI-governance lock, does bounded work, and can't storm: say what masks the
   controller's interrupts if it keeps asserting.
3. **A controller that misbehaves** (writes back garbage, never completes, sets the host-system-error bit) leaves the
   kernel running: the driver halts it and stops using it, and the memory it could still reach is not returned to
   general use until it is quiescent.
4. **The device-isolation state** is consulted: under `iommu-not-driven` or `tables-unreadable` the driver does what
   the current rule says (refuse until J.c. decides the first; refuse the second).
**RETURN:** `Plans/RETURN-2026-12-05-pr168-ehci-e1-containment-depak.md` on `codex/pr168-ehci-e1-containment-depak`.
