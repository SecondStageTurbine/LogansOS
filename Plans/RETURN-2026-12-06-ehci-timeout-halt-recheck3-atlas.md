<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 662: EHCI timeout-halt re-check

Reviewed `claude/ot123-ehci-timeout-halt` range `51b294fca..eaa73d61b`.

**CLOSED.** `ehci_logic::rewrite_paused` contains the full pause/rewrite/resume sequence. It checks `dead()` before pausing and again after the rewrite, before resume; a dead result returns without resuming (`kernel/src/drivers/usb/ehci_logic.rs:579-605`). `Queue::reset` passes `DEAD[ctrl]` as that predicate and executes the helper while holding `CMD_LOCK` (`kernel/src/drivers/usb/ehci.rs:804-829`). `kill()` takes the same lock before setting `DEAD`, preventing the state from changing between the helper's check and resume (`kernel/src/drivers/usb/ehci.rs:282-285`).

The host KATs cover dead before pause, death during rewrite, remaining alive, and pause failure (`tools/ehci-logic-tests/src/lib.rs:580-618`). The source guard rejects direct `logic::resume(` or `logic::pause(` calls in `ehci.rs` and requires `logic::rewrite_paused(` (`tools/ehci-logic-tests/src/lib.rs:620-634`).

No other driver path resumes an EHCI schedule: the only `pause`/`resume` calls in the driver source are inside `rewrite_paused` (`kernel/src/drivers/usb/ehci_logic.rs:595-603`); `ehci.rs` calls only `rewrite_paused`. Startup's schedule enabling is handled by the separate start path, not a resume of a dead controller.
