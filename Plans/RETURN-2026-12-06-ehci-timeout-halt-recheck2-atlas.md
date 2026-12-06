<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: EHCI timeout halt re-check 2 (Atlas)

Relay 657. Reviewed `claude/ot123-ehci-timeout-halt` range `8df0827e..51b294fca` (1 commit).

## Result: FAIL

The containment result and log messages distinguish confirmed no-DMA from uncontained cases correctly, but a concurrent queue reset can re-enable a controller after `kill()` marked it dead.

- `kernel/src/drivers/usb/ehci_logic.rs:601-644`: `stop_outcome` has all four requested outcomes. `dma_stopped()` is true only for `Halted` and `BusMasterCleared`; the two uncontained names are explicit. The KAT at `tools/ehci-logic-tests/src/lib.rs:694-725` covers all four and checks the DMA predicate and uncontained names.
- `kernel/src/drivers/usb/ehci.rs:282-317`: `kill()` sets `DEAD` before stopping, invokes the BME clear/readback only if halt confirmation fails, emits “dead, no DMA” only when `dma_stopped()` is true, and otherwise records/counts and loudly logs the uncontained state. It does not modify the IOMMU domain. Pages linked or handed to the controller remain in `Controller::keep` (`ehci.rs:217-222`, `392-395`, `845-862`, `894-906`).
- `kernel/src/test_harness.rs:18724-18749`: `usb_ehci_hs` checks `uncontained=false` in its expected confirmed-halt timeout case.
- **Fail: `kernel/src/drivers/usb/ehci.rs:804-829`.** `Queue::reset()` calls `healthy()` before acquiring `CMD_LOCK`. Concrete interleaving: a reset caller passes `healthy()` at line 805; another thread acquires `CMD_LOCK`, `kill()` sets `DEAD`, stops the controller and releases the lock; the reset caller then acquires the lock at line 808 and reaches `logic::resume()` at line 827 without rechecking `DEAD`. This can enable a dead controller. Recheck controller health/dead state under `CMD_LOCK` before the pause and before any resume, or otherwise serialize the decision to drive with `kill()`.

No tests were run; this was a narrow source re-check.
