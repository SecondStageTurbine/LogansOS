# RETURN — Relay 799 PCI capability re-check

Reviewed `claude/pci-cap-extent-check` at the named range `b6d18cb28..3832a752b` (the single commit `3832a752b`), not a later branch tip. The range changes `kernel/src/drivers/pci.rs`, `kernel/src/drivers/pci_cap_logic.rs`, and `tools/pci-logic-tests/src/lib.rs`.

## Checklist

1. **Closed — alignment and callers.** `pci_cap_logic.rs:203-207` checks `write_u16` alignment before `select` or `write16`; odd offsets return `Misaligned` without touching either port. `pci.rs:1474-1491` checks `config_write_u32` before selecting/writing ports. The exported 16-bit callers use `0x04` or capability-derived aligned offsets (for example `rtl8125.rs:899-903`); 32-bit callers use BAR offsets `0x10/0x14` or aligned EHCI extended-capability offsets (`ehci.rs:605-623`). I found no misaligned current caller. Reads are unchanged (`pci.rs:1389-1407`): an odd 16-bit read selects the containing dword and extracts the halfword selected by bit 1. It cannot mutate config space, so it is harmless as a hardware side effect, but it aliases an aligned register and can return the wrong logical value if a caller supplies an odd offset.

2. **Closed, with limits stated.** Every setup refusal in `pci_cap_logic.rs` is converted through `map_err` to `quiet_msi` (`326-334`) or `quiet_msix` (`380-388`); each helper reads control back (`241-255`, `261-275`). This covers MSI out-of-range/no-address (`343-348`) and MSI-X out-of-range/bad-entry/no-address/table-unmapped (`398-412`). No setup refusal bypasses quiet/readback. A device that does not honor the control write can still read back on; `Refused.quiet.quiet` reports that and the caller logs `silenced=NO` (`pci.rs:1147-1175`). Separately, the public setup wrappers return before entering this logic when capability discovery returns `None` (`pci.rs:791-792`, `830-832`); that discovery exit does not silence an unrecognized/malformed capability.

3. **Closed — order changes are safe.** MSI reads control before checking the message address (`pci_cap_logic.rs:343-348`) because it needs the control for both extent validation and the eventual quiet path; no MSI address/table fields are written before the address check. MSI-X checks the address before reading the table register or mapping it (`408-411`); on success, map still precedes table writes. On either failure the shared refusal path silences the source.

4. **Closed — success writes match the old code.** Compared with `b6d18cb28`, MSI retains the same address, optional upper address, vector, optional zero mask bits, then one-message/enable control writes (`pci_cap_logic.rs:351-365`; old `pci.rs` at `b6d18cb28:806-821`). MSI-X retains the same five table dword writes in the same order and the same final enable/unmask control value (`414-419`; old `pci.rs` at `b6d18cb28:867-879`). The moved address check changes only failure ordering; successful driver interrupt setup writes do not change.

5. **Open — refusal cases are covered; exact success write traces are not.** The tests start the source enabled for every refusal and cover MSI out-of-range/no-address and MSI-X out-of-range/bad-entry/no-address/unmapped (`pci-logic-tests/src/lib.rs:799-813`, `816-842`, `880-910`). The MSI success test checks final register contents (`844-855`), and MSI-X checks the exact table-write tuple sequence (`913-924`), but the fake records neither config-write offsets/values/order nor a complete config-write sequence. Thus the requested exact-write assertion for both success paths is not fully present (MSI-X's final control register is only checked by value). I did not run the tests or a build; this relay asked for review, and the standing dispatch says docs-only with no close-gate run.

6. **Closed — fallback note is accurate and not a blocker.** On an MSI-X refusal followed by successful MSI setup, MSI-X can remain enabled with Function Mask set; `quiet_msix` deliberately leaves Enable unchanged while masking (`pci_cap_logic.rs:257-275`). That blocks MSI-X delivery while the MSI source is configured. The old path could leave MSI-X enabled and unmasked on bad entry, no address, or map failure (`b6d18cb28:853-865`); the new state is no worse and is safer than that prior failure state. This note does not block the fix.

## Standing-dispatch check

**Open/fail — prior-art section.** This is PCI driver code, but the reviewed three-file range contains no trap bank, pitfall table, or prior-art survey with licences and dates, as required by `DISPATCH-standing-review-relay.md` item 4. I found no PCI-specific prior-art section in the existing `docs/` tree while checking this range.

## Tools and cleanup

The semantic-search health endpoint at `127.0.0.1:8404/health` was unavailable; I used direct reads and `git grep`. No QEMU, build, or tests were run. No throwaway worktree or checkout, external build output, or local build output was created; nothing was removed.

Removed: none (no throwaway checkout/worktree or build output was created).
