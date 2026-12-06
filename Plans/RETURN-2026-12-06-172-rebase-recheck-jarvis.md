<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: #172 rebase re-check (Jarvis)

Dispatch requested: `Plans/DISPATCH-2026-12-06-relays-579-581-ehci-e1-notice.md`; the fetched `origin/main` version contains sections 579–581 only and has no #172 section or named #172 branch/RETURN. Followed the #172 scope and output path in the task message.
Reviewed old head `435db261a` against rebased head `7d2739264` on `origin/main` (`88ebb4e3142833f2a235b024d31f3edd874a9f5e`). Source references below are at `7d2739264`.

1. **PASS / CLOSED — rebase series preserved.** Ran:

   ```text
   git range-diff b40c9df3875eb11e856a23a3fee102771efe9bc3..435db261a origin/main..7d2739264
   ```

   All seven commits match (`=`) except old commits 2 and 4. Their only differences are the BE211 additions to `config_read32` and `config_write32` in `kernel/src/drivers/pci.rs`, with the corresponding doc-comment additions; no other file or behavior changes appear in those commit diffs. The final rustfmt commit is also `=`. The aggregate diff from `origin/main` is confined to the BE211 series.

2. **PASS / CLOSED — cfg lists are the exact union.** `kernel/src/drivers/pci.rs:946-954` gates `config_read32` on exactly `i2c-hid-touchpad`, `neo-test-audio-hda-off`, `usb-ehci`, and `iwl-be211-probe`; its comment at `:946-948` identifies the touchpad BAR reads, EHCI USBLEGSUP handoff, and BE211 BAR0 probe. `:957-964` gates `config_write32` on exactly `i2c-hid-touchpad`, `usb-ehci`, and `iwl-be211-probe`; its comment at `:957-958` names the BE211 COMMAND write in addition to the function link. These are precisely the prior main/EHCI users plus the BE211 user: no feature needed by either side was dropped, and no unrelated feature was added.

3. **PASS / CLOSED — each caller remains independently feature-gated.** The BE211 module is included only under `iwl-be211-probe` in `kernel/src/drivers/net/mod.rs:8`; the empty feature is declared at `kernel/Cargo.toml:446`. EHCI module wiring is under `usb-ehci` in `kernel/src/drivers/usb/mod.rs:44-46`, and the feature is declared at `kernel/Cargo.toml:2376`. The shared PCI helpers become available when any listed consumer is enabled, while neither driver path is enabled by the other's feature.

Validation: source and range-diff review only; no builds or tests run. The requested task dispatch does not match the fetched dispatch contents as noted above. No failure found within the specified rebase scope.
