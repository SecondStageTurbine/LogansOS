<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: R14 PCI COMMAND and Link Control helpers (Janus)

Base: `e816fb057..cd3df22fa` (`claude/ot131-r14-pci-cmd-helpers`).

1. **PASS.** `kernel/src/drivers/pci.rs:1230-1237` writes `command_dword(command)` at COMMAND offset `0x04`; the helper in `kernel/src/drivers/pci_write_logic.rs:23-25` places COMMAND in the low half and STATUS zero in the high half. `pci.rs:1252-1263` validates the capability pointer with `link_control_offset` before writing Link Control at cap+`0x10`, with Link Status zero. Byte oracles and W1C models are in `tools/pci-write-logic-tests/src/lib.rs:42-109`.

2. **PASS.** BAR sizing twice, enable/clear bus-master paths, and stop-path INTx write route through `write_command_bdf` (`kernel/src/drivers/pci.rs:629-660, 723-789, 966-993, 1182-1185`). RTL8125 `bind_containment` and `pci_prepare`, plus touchpad BAR restore and `assign_bar0`, route through the public helpers (`kernel/src/drivers/net/rtl8125.rs:416-419, 889-892`; `kernel/src/drivers/i2c_hid/touchpad.rs:408-414, 721-729`). No other COMMAND or Link Control writes were found in `kernel/src` on the reviewed head.

3. **FAIL, with scope limitation.** The scan's control covers Seat R's old source forms (`tools/pci-write-logic-tests/src/lib.rs:291-333`), and its live check sees both helper writes (`:260-289`). It does not guarantee detection of other spellings: the writer list is limited to four function names (`:141-148`) and the offset matcher recognizes a fixed COMMAND spelling set or names containing `link_control` (`:205-214`). A concrete missed input is:

   ```rust
   fn write_config(dev: Device, offset: u8, value: u32) {
       config_write_u32(dev.bus, dev.device, dev.function, offset, value);
   }
   fn bypass(dev: Device) {
       write_config(dev, 0x04, 0x0000_0007);
   }
   ```

   The inner offset is the variable `offset`, and `write_config` is not a scanned writer; the call site is not resolved. A different-width writer (for example `config_write_u8`) and a runtime-computed COMMAND/Link Control offset can likewise evade the scan. It is a source-pattern guard, not a Rust-aware dataflow scan.

4. **PASS.** `bind_command` and `link_control_aspm_off` still supply the same low-half values; the new helpers write those values unchanged (`kernel/src/drivers/net/rtl8125.rs:418-419, 889-892`). The touchpad still clears decode bits for restore and clears decode plus bus mastering for BAR assignment (`kernel/src/drivers/i2c_hid/touchpad.rs:411-414, 724-729`). The only register effect removed is replaying STATUS or Link Status W1C bits.

5. **PASS.** In the reviewed change, the only `config_write16` caller left is RTL8125's PMCSR write at `kernel/src/drivers/net/rtl8125.rs:882-886`, offset `pm + 4`. PMCSR is not adjacent to the STATUS or Link Status W1C fields.

6. **PASS.** The BE211 groundwork branch has one COMMAND write site, its direct `pci::config_write32(dev, COMMAND, ...)` in `kernel/src/drivers/net/iwl/mod.rs:63-69`; the probe's memory-decode change calls that function at `:78-83`. That is the sole collision with the scan, and it should switch to `pci::write_command` when R14 lands second. No additional BE211 COMMAND write site was found.

RAG health endpoint `http://127.0.0.1:8404/health` was unavailable (connection refused).

Docs-only review; no close-gate run and no disk reclaim, as directed.
