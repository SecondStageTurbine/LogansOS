<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 580 — EHCI E1 re-check (Atlas)

Dispatch: `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`, Section 580.
Reviewed range: `8af0c5651..91774ef66`; pinned head: `91774ef66420e1cee3477ef4e19654f1824eac02`.
Earlier review: `Plans/RETURN-2026-12-05-pr168-ehci-e1-review-atlas.md` (relay 507).
All source line references below are at the pinned head.

1. **PASS / CLOSED — relay-507 FAIL 1, schedule-start timeout.**
   `kernel/src/drivers/usb/ehci_logic.rs:596-618` routes a failed ASS/PSS confirmation through `stop` before returning `StartFailure::Schedules`. `ehci_logic.rs:520-523` clears RS, ASE and PSE together, preserves the other command bits, and polls HCHalted with the existing 20 ms bound (`ehci_logic.rs:448`). Thus the original input (RS accepted, HCHalted clears, PSS never asserts) now issues the stop and confirms HCHalted before reporting failure. The KAT at `tools/ehci-logic-tests/src/lib.rs:539-555` checks the failure step, the final hand-laid USBCMD word `0x0008_0000`, HCHalted, and the returned message. The real MMIO adapter polls the same mask (`kernel/src/drivers/usb/ehci.rs:143-145`), and bring-up uses this sequence at `ehci.rs:499-507`.

   Bound on the claim: software cannot force broken hardware to acknowledge a stop. If HCHalted never asserts, `halted=false` is explicitly reported (`ehci_logic.rs:512`), and `ehci.rs:500-505` retains all three published schedule pages instead of freeing memory still reachable by DMA. The separate unconfirmed-stop KAT at `tools/ehci-logic-tests/src/lib.rs:559-577` covers this case. This closes the missing-stop finding without claiming every controller must physically halt. The earlier review's accompanying port-reset concern is also addressed: `ehci_logic.rs:638-655` returns `PortReset::Stuck` on PR timeout; the driver skips that port rather than enumerating it.

2. **PASS / CLOSED — relay-507 FAIL 2, async-advance trap row.**
   `docs/THINK-2026-12-04-lenovo-80e3-bringup.md:306` now contains E10: unlinking an async QH without the doorbell risks cached-QH DMA into reclaimed storage. It specifies IAAD (USBCMD bit 6), bounded IAA confirmation (USBSTS bit 5), W1C acknowledgement before reclaim, and retaining the page on timeout. Its discriminators are `ehci: unlink qh=… iaa=N us` versus `ehci: unlink qh=… iaa timeout - page kept`, plus a host KAT requiring IAAD, IAA acknowledgement, and reclamation only afterwards. The row explicitly scopes those to the first future unlink: E1 keeps linked QHs for controller life (`kernel/src/drivers/usb/ehci.rs:217-222, 322-325`). This is a documented discriminator requirement, not a claim that E1 already implements or tests unlinking.

3. **PASS — const-assert fix is correct; no layout change.**
   Commit `4b40508fa9cfe67f6272de11cee71e0f4c0cce11` changes only the KAT's `assert!(QH_BYTES_64 <= QH_PAGE_QTD_BASE)` to `const { assert!(QH_BYTES_64 <= QH_PAGE_QTD_BASE) };` (`tools/ehci-logic-tests/src/lib.rs:297`). The predicate is unchanged and is now checked during compilation, avoiding the runtime assertion-on-constants lint. The surrounding hand-laid expectations remain: qTD high words at `0x20`, qTD size `0x34`, QH size `0x44`, ring base `0x80`, stride `0x40` (`lib.rs:289-296`). The fix changes no production code or layout constants. Production still checks QH/ring separation and page fit (`kernel/src/drivers/usb/ehci.rs:58-62`). The earlier move of the ring base to `0x80` is a distinct containment fix, not a change made by this const-assert commit.

Validation: extracted the pinned head's `tools/ehci-logic-tests/src/lib.rs`, `kernel/src/drivers/usb/ehci_logic.rs`, and `kernel/src/drivers/dma_isolation_logic.rs` to an isolated temporary directory with their relative paths intact. Compiled with `rustc --edition=2024 --test tools/ehci-logic-tests/src/lib.rs -o ehci-kats` and ran the binary: **25 passed, 0 failed, 0 ignored**, including both schedule-failure cases and `sixty_four_bit_layout`. These are host logic KATs; no hardware-halt or future-unlink execution is claimed. No close-gate run or disk reclaim performed, as dispatched.

RAG: `http://127.0.0.1:8404/health` refused the connection (curl exit 7); continued with direct reads of pinned Git blobs. Deliverable is this RETURN only; no implementation edits.
