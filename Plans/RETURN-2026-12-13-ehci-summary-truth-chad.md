<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 1018 — EHCI summary truth

Reviewed `claude/ehci-summary-truth` at the dispatched commit `562d55099dc0f8738872be4d1b0a3761b3531a`, exactly one commit on `origin/main` (`9e25c1640`). The diff is limited to `kernel/src/drivers/usb/ehci.rs` and `kernel/src/drivers/usb/xhci_silicon.rs`.

## Checklist

1. **FAIL — truthful status is correct for probe-time refusal, but not for later controller death.** `ehci.rs:394-416` records every early init refusal (isolation verdict, missing arena bounds) and every `bring_up` error; `ehci.rs:478-486, 510, 586` show the individual addressability, reset, and start failures flowing back to that caller. The summary at `xhci_silicon.rs:661-686` uses the recorded BDF reason to choose `present, NOT driven: <reason>`, otherwise `driven`. However, after successful bring-up, `healthy` calls `kill` on host-system-error or self-halt (`ehci.rs:263-279`); `kill` sets `DEAD` and prints its own `ehci: controller N stopped (...): ... - not driven` line (`ehci.rs:243-258`) but never updates `NOT_DRIVEN`. A later summary therefore still labels that controller `driven`. The stop line is useful evidence, as the seat notes, but does not make the summary truthful after this path.

2. **PASS — boot-time record, plain mutex, no ISR use or summary deadlock.** `NOT_DRIVEN` is a `spin::Mutex<Vec<...>>` (`ehci.rs:434-438`); the only writer is called from `ehci::init` (`ehci.rs:377-429`), which `usb::init` invokes during boot (`usb/mod.rs:395-397`). EHCI's documented polling path has no ISR (`ehci.rs:29-33`), and no interrupt handler calls the writer or reader. `not_driven_reason` takes the mutex only to find/copy a static reason (`ehci.rs:441-451`); the summary prints after that call has returned (`xhci_silicon.rs:663-684`). The writer similarly releases its guard before returning to the caller's serial print path. No lock is held across summary printing, so these paths cannot deadlock with each other.

3. **PASS — data/privacy and screen width.** The refusal line formats only BDF and vendor/device IDs (the same PCI identifiers in the existing driven line), plus a fixed reason string (`xhci_silicon.rs:675-683`). It adds no serial, descriptor, port-device, or other device-derived value. The refusal text is a compile-time `&'static str` (`ehci.rs:434-438, 445-450`), satisfying the run image's privacy expectation. The longest refusal form is 118 characters with maximum-width formatted IDs (`xhci_silicon.rs:676-682`). The framebuffer console uses 8x16 cells (`drivers/fb/font.rs:2-4`); even the runbook's fallback 1024-pixel GOP mode (`docs/runbook-baremetal-lenovo-80e3.md:233`) gives 128 columns, so the line fits.

4. **PASS — EHCI feature off leaves the kernel unchanged.** `ehci` and its init call are both gated by `usb-ehci` (`usb/mod.rs:44-47, 395-397`); the changed EHCI summary arm is itself `#[cfg(feature = "usb-ehci")]` (`xhci_silicon.rs:661-687`). With the feature off, the new module code and changed summary arm are not compiled, and the existing fallback summary branch remains as before.

5. **PASS — product behavior outside the summary line is unchanged.** The EHCI init and bring-up control flow is unchanged apart from recording refusal metadata; the other EHCI diff is the read-only summary lookup and output selection. No transfer, DMA, interrupt, or controller programming path was changed. The new record does allocate when appending a refusal, but that occurs only in the existing boot refusal paths and does not change controller operation.

## Prior art and execution

The existing driver design includes the E1–E11 trap bank reference and a concurrency pitfall table (`docs/THINK-2026-12-04-ehci-80e3.md:4-7, 123-130`). Its register-source section names two independent BSD-2-Clause headers and dates the failed spec fetch to 2026-12-04 (`:95-106`). This relay adds no borrowed implementation.

I did not run a build, QEMU, or hardware test; this was a source review. The local semantic-search API was unavailable, so I used direct file reads. No throwaway worktree or build output was created; nothing was removed.
