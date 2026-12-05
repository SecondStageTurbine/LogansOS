<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: #168 EHCI E1 code review (Atlas)

Head reviewed: `8f817dfb0c86bddf8c120f9cf15688e589634095`; range `d4a7e839..8f817dfb`.

## Section 507

- **FAIL — Bring-up order and failure state.** BIOS handoff, halt/reset, both schedules, port power, and reset are present. The schedule-start timeout at `kernel/src/drivers/usb/ehci.rs:348-354` returns without clearing `CMD_RS`, `CMD_ASE`, or `CMD_PSE` or waiting for `STS_HCH`; a controller whose `STS_ASS` or `STS_PSS` never asserts can therefore remain running after bring-up reports failure. Concrete input: hardware accepts `CMD_RS` (HCH clears) but never asserts `STS_PSS`; the function returns with `RS|ASE|PSE` requested. Also, root-port reset completion is discarded at `ehci.rs:867-869`, and enumeration continues after a reset timeout. Full/low-speed devices are refused rather than handed to a companion, appropriate for the target 80E3's `N_CC=0` (`ehci.rs:846-878`).
- **PASS — Queue heads/qTDs and layout oracles.** The 4 KiB page holds an aligned QH and 32 qTDs at 64-byte strides (`ehci.rs:56-59, 479-489`); qTD buffer-page words are laid out by `ehci_logic.rs:389-401`, and 64-bit offsets have explicit hand-laid assertions in `tools/ehci-logic-tests/src/lib.rs:213-244`. Each qTD is published active last (`ehci.rs:502-515`), completion is observed before retirement (`ehci.rs:520-533`), and no more than 31 of 32 slots are posted (`ehci.rs:491-499`).
- **PASS — Completion errors and recovery.** `ehci_logic.rs:249-270` maps active, success/short, stall, babble, data-buffer error, and transaction/missed-microframe error to the seam's neutral completion codes. EHCI recovery requeues and clears the endpoint halt through `usb::host` (`kernel/src/drivers/usb/host.rs:273-300`).
- **PASS — Host seam and `Link`.** The class drivers use the host seam (`kernel/src/drivers/usb/hid_keyboard.rs:22`, `kernel/src/drivers/usb/msc.rs:38`); EHCI enumeration offers `Claimed::Ehci` (`ehci.rs:933-957`), and `Claimed::link` supplies the EHCI device address, speed, and no TT (`host.rs:316-335`).
- **FAIL — Trap bank coverage.** The PR body has discriminators for BIOS handoff (E2), frame list (E1), and companion routing (E7), but no async-advance doorbell row/discriminator. The implementation explicitly avoids unlinking and leaves unclaimed control QHs linked (`ehci.rs:954-956`). Concrete case for the missing discriminator: unlink/reclaim an async QH and verify an IAA completion after ringing IAAD; there is no code path or blind-run discriminator for this trap.
- **PASS — Kill-switch.** EHCI modules and initialization are both gated by `usb-ehci` (`kernel/src/drivers/usb/mod.rs:43-47, 351-354`); the feature is separately defined as `usb-ehci = ["usb-host"]` (`kernel/Cargo.toml:2220-2223`).
- **PASS — Nothing weakened.** The PR discloses its dead-code lint allowances; the review range adds no removed test/assertion, longer timeout, or reduced budget. The host KATs retain hand-laid expected values (`tools/ehci-logic-tests/src/lib.rs:21-283`).

No tests were run as part of this review.
