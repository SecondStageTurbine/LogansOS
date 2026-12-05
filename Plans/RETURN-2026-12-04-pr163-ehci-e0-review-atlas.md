<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — #163 EHCI E0 review (Atlas)

Reviewed `b790b4a56782211e4607e929121732e43e06ab14` (`claude/ot123-ehci-e0`), against `docs/THINK-2026-12-04-ehci-80e3.md` §3 and §E3.

## The seam — FAIL

`hid_keyboard`, `hid_mouse`, `msc`, and `cdc_ecm` use `usb::host`; the only remaining xHCI mentions in their source are comments referring to xHCI hotplug lifetime documentation. `mt7601u` remains an exception: it imports `xhci::{ClaimedDevice, EndpointPipe}` (`kernel/src/drivers/usb/mt7601u/mod.rs:57`), calls xHCI functions directly (for example, `kernel/src/drivers/usb/mt7601u/mod.rs:1554`, `:1732`, and `:4899`), and its bind takes the claim back out with `into_xhci()` (`kernel/src/drivers/usb/mt7601u/mod.rs:4772`). A matching `148f:7601` device claimed by EHCI is returned unbound instead of being driven through the seam. That matches the PR body's explicit xHCI-only decision, but does not meet this relay's requirement that MT7601U also avoid naming/calling xHCI.

## xHCI behavior — PASS (test evidence; no byte-for-byte comparison)

The xHCI enum arms forward control transfers, endpoint configuration, submit, event polling, MSC recovery, and clear-halt to the prior xHCI methods (`kernel/src/drivers/usb/host.rs:127`, `:186`, `:205`, `:226`, `:236`). The new completion iterator drains the same queue and maps each event's ring index, completion code, and residue directly (`kernel/src/drivers/usb/xhci.rs:2018`, `:2046`); the class-driver loops retain their order and `continue`/return behavior. The MSC wait bounds and polling cadence remain in place (`kernel/src/drivers/usb/msc.rs:154`, `:231`).

The PR body reports these unchanged QEMU scenarios passing: `usb_enumerate`, `usb_hid_mouse`, `usb_hotplug`, `usb_storage_read`, `usb_storage_off`, `usb_msc_write`, `usb_storage_unplug`, `usb_storm`, `usb_ethernet`, `usb_xhci_select`, and `input_queue_flood`. It says `hid_contention` fails locally in the same way on unmodified `origin/main`, with CI as its evidence. The dispatch reports quick tier green, run `47415869873`. The PR offers scenario/test evidence, not a byte-for-byte binary or trace comparison.

## Interface sufficiency for EHCI — FAIL

Control, bulk/interrupt endpoint setup, submission, completion, and endpoint clear-halt are represented (`kernel/src/drivers/usb/host.rs:127`, `:181`, `:220`, `:234`, `:241`). The public seam does not carry the USB device address or the speed plus parent-hub address/downstream-port (TT) tuple required to build EHCI endpoint characteristics and split masks. `Claimed` currently contains only the xHCI variant (`kernel/src/drivers/usb/host.rs:68`), and `configure_endpoints` accepts only endpoint descriptors (`kernel/src/drivers/usb/host.rs:181`). `UsbDevice` has a speed and root port, and conditionally a route, but no USB address or TT tuple (`kernel/src/drivers/usb/mod.rs:72`).

Concrete case: configure an interrupt-IN endpoint for a full-speed keyboard at USB address 5 behind a high-speed hub at address 2, downstream port 4. The current seam gives endpoint setup no address, speed, hub address, or hub port, so an EHCI arm cannot form the QH split-transaction fields required by §E3. The exposed MSC recovery methods also retain xHCI's stop/requeue steps and status shape (`kernel/src/drivers/usb/host.rs:198`, `:211`); they are not a controller-neutral `recover(pipe)` operation, although the existing xHCI path is forwarded unchanged.

## Kill-switch — PASS (tests only)

With EHCI off the enums have only the `Xhci` variant, and each operation forwards to xHCI (`kernel/src/drivers/usb/host.rs:68`, `:73`). The PR claims this through the unchanged USB scenario results; it provides no byte-for-byte comparison.

## Trap bank, I-14, and DMA fence — PASS

The PR body includes its concurrency pitfall bank and I-14 (a), (b), and (c) sections. This refactor adds no DMA allocation or buffer; `Pipe::submit` accepts only `FencedDmaAddr` (`kernel/src/drivers/usb/host.rs:234`), and the keyboard, mouse, MSC, CDC-ECM, and MT7601U submission paths fence buffer ranges through `dma_arena::fence` (for example, `kernel/src/drivers/usb/hid_keyboard.rs:392`, `kernel/src/drivers/usb/hid_mouse.rs:413`, `kernel/src/drivers/usb/msc.rs:123`, and `kernel/src/drivers/usb/cdc_ecm.rs:759`). No DMA buffer is moved outside `dma_arena::fence`.

## Nothing weakened — PASS

The commit changes only the USB host seam, the four class-driver adapters, MT7601U's explicit xHCI bind path, and xHCI completion adaptation. No test, timeout, budget, or guard is removed or weakened in the diff.
