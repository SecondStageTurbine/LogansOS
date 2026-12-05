<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #163 EHCI E0 re-check (Section 502)

Reviewed fix range `8f0a1a0f..d4a7e839` at head `d4a7e839`.

- **Pass — Link seam and KAT.** `Link { address, speed, tt }` carries the USB address, speed, and optional TT. The xHCI implementation reads address and TT hub/port from the Output Slot Context via `slot_link`; the KAT covers a low-speed device behind a high-speed hub, no TT, and address masking (`kernel/src/drivers/usb/host.rs:66-84,267-279`; `kernel/src/drivers/usb/xhci.rs:2062-2072`; `kernel/src/drivers/usb/xhci_ring_logic.rs:469-499`). E3's `Target::from_link` at `20da8276` consumes this seam to form the EHCI queue head and split masks.
- **Pass — neutral recovery.** `Claimed::recover(pipe, deadline, now)` delegates the bounded sequence to `clear_halt_by`; the xHCI adapter calls the same stop/reset, requeue/Set TR Dequeue, and `CLEAR_FEATURE(ENDPOINT_HALT)` operations (`kernel/src/drivers/usb/host.rs:214-265`; `kernel/src/drivers/usb/msc_logic.rs:864-904`).
- **Pass — MT7601U visibility.** A non-xHCI claim logs `present, not driven` with VID/PID and is returned unbound (`kernel/src/drivers/usb/mt7601u/mod.rs:4765-4782`).
- **Pass — nothing weakened.** The fix range changes the host seam, delegates MSC halt recovery through that seam, adds the non-xHCI visibility path, and adds the Slot Context link KAT. Existing xHCI recovery operations remain the delegated operations; no weakening found in this range.
