# RETURN: PR #143 PS/2 AUX mouse review

Reviewed head: `c0d74da04202a5cf5ec4966028e1556345976b91` (`claude/ot123-ps2-mouse`).

## Section 453

- **AUX enable ordering — FAIL.** `bring_up` enables keyboard scanning before calling `aux_bring_up` (`kernel/src/drivers/ps2/i8042.rs:606-612`). While waiting for a mouse reply, `read_aux` reads any pending output byte; if status bit 5 does not identify it as AUX, it increments `DISCARDED` and drops it (`kernel/src/drivers/ps2/i8042.rs:340-352`). Concrete input: type `A` while the driver is waiting for the AUX reset ACK. The keyboard byte has status bit 5 clear, is consumed by `read_aux`, and never reaches the keyboard ring. The AUX-init failure path attempts to disable port 2 and programs its clock off/IRQ off (`kernel/src/drivers/ps2/i8042.rs:613-619`), but it does not preserve keyboard bytes received during the probe.

- **Byte routing — PASS.** Status bit 5 (`STATUS_AUX`) is the AUX source discriminator (`kernel/src/drivers/ps2/i8042_logic.rs:29-38,87-95`). The drain sends clean AUX bytes to `AUX_RING` and sends only keyboard-classified bytes to the keyboard ring (`kernel/src/drivers/ps2/i8042.rs:267-291`). `read_aux` likewise accepts only AUX-classified replies (`kernel/src/drivers/ps2/i8042.rs:340-352`).

- **Packet parsing — PASS.** `MouseDecoder` requires bit 3 on byte 0 when starting a packet, counts and skips a bad candidate start, decodes both sign bits, and drops packets with either overflow bit set (`kernel/src/drivers/ps2/i8042_logic.rs:343-389`). Hand-laid KATs cover resynchronization and overflow dropping (`tools/xtask/src/i8042_tests.rs:439-467`).

- **Interrupt path (I-14) — PASS.** IRQ handling only increments atomics and attempts the port-owner compare-exchange/drain; it takes no lock (`kernel/src/drivers/ps2/i8042.rs:296-317`). Each drain is capped at `DRAIN_MAX = 256` bytes (`kernel/src/drivers/ps2/i8042.rs:62-68,252-294`), and a cap is counted. The driver uses port I/O (`kernel/src/drivers/ps2/i8042.rs:182-190`); it has no DMA. The PR body’s I-14 section also states lock isolation, bounded flood handling, and no device-initiated DMA.

- **Trap-mining — PASS.** The PR body’s “Trap bank” names Synaptics absolute mode and Elantech among vendor protocols not driven, with the discriminator that no vendor knock sequences are sent. It separately covers a touchpad left in vendor mode: malformed packet sizes are exposed through increasing `resyncs`, and reset/bit-3 resynchronization bounds the loss. The bank also distinguishes no AUX device, unsupported AUX test, slow reset, keyboard bytes during AUX replies, missing IRQ12 route, overflow, and ring flood, each with a screen diagnostic or guard. Prior art is identified as OSDev’s PS/2 Mouse and 8042 pages and Linux `psmouse-base.c` / `i8042.c`, read for principle only.

- **Scenario and KATs — PASS.** The `ps2_mouse` scenario has bounded tick/TSC deadlines and fails on zero AUX bytes or mismatched motion/click (`kernel/src/test_harness.rs:30664-30736`). The host KATs include hand-laid config bytes, packet directions/buttons/extremes, resync, and overflow (`tools/xtask/src/i8042_tests.rs:355-467`). AUX state and paths are gated by `ps2-mouse`; the non-feature path retains the prior keyboard classification and routing (`kernel/src/drivers/ps2/i8042.rs:267-291,610-619,662-670`).

- **Nothing weakened — PASS.** The change is limited to the i8042 driver/logic, test harness and xtask KAT wiring. The PR body explicitly says “Weakened: Nothing” and lists the existing feature-set build caveat without claiming to fix or broaden it.

