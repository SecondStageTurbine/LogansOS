<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 771 — OT-128 G1 probe revision 4 (Atlas)

**Verdict: OPEN for item 2's exact mutation-test claim only.** The production subsystem-read defect is fixed. Items 4 and 7 are CLOSED. The requested “both tests fail” assertion is false for moving the subsystem reads immediately before the type check; therefore the full queue contract is not cleared. This is a test-evidence/documentation discrepancy, not a remaining ordinary-path access defect.

## Scope and validation

Reviewed `claude/ot128-g1-xe3-probe` at `971a60f4707ec6cbb8f0a991004a414e6b1c258e`. Its direct parent is `bf4088590d6516a070940669920381b583467c62`: exactly one commit, no rebase. All candidate file:line references below refer to that head.

Ran the requested fetch/show of `Plans/DISPATCH-2026-12-06-relay-636-m1d-m1e-m1h-workingset.md`. That file names the older M1/Chad task. The explicit instruction “The task is this queue line” governs this review and delivery: `codex/ot128-g1-probe-r4-atlas`, based on fetched `origin/main`, and this RETURN path. Read the relay-752 RETURN and the NOTE's new top section. Used direct reads of the known paths and exact symbol searches.

In a detached candidate worktree, `cargo test -p xe3-probe-logic-tests --offline` passed **13/13**. Applied the isolated mutation described below: **12 passed, 1 failed**. Restored the candidate source and reran: **13/13 passed**, worktree clean. No QEMU, hardware, full kernel build, close-gate run or disk reclaim was performed. Boot/rerun counters and product exclusion below are source verification, not newly observed runtime outcomes. Delivery is docs-only.

## Item 2 — OPEN for the “both tests fail” claim; implementation CLOSED

`kernel/src/drivers/xe3/probe_logic.rs:77` defines the small config-read trait; `:109` reads COMMAND and STATUS first, rejects non-type-0 at `:112`, then reads subsystem IDs at `:119` and BAR0/BAR2 at `:122`, including upper dwords only for 64-bit BARs. `kernel/src/drivers/xe3/mod.rs:68` supplies the kernel backend and `:100` uses that one function for the header step. The subsystem line at `:122` is separate and follows the `h.type0` check at `:112`. Discovery's common identity/header-type reads remain in `kernel/src/drivers/pci.rs:1094`; they are not additional type-0 interpretation.

The hand-laid byte array at `tools/xe3-probe-logic-tests/src/lib.rs:168` and recording trait implementation at `:189` exercise the production function. The test at `:211` checks all of `0x01`, `0x81`, `0x02`, `0x7F`: exactly `[0x04, 0x06]`, correct common values and no type-0 result. The test at `:225` checks `0x00` and `0x80`, the exact ordered offsets and returned subsystem/BAR values. These all pass unmodified.

**Concrete remaining counterexample:** move only these two statements from `probe_logic.rs:119` to immediately before `if !is_type0(header_type)` at `:112`, retaining COMMAND/STATUS first:

```rust
let subsys_vendor = c.read16(0x2C);
let subsys_id = c.read16(0x2E);
```

Run the same host suite. With `Stub::new(0x01)`, the non-type-0 test fails at `lib.rs:217`: actual `[4, 6, 44, 46]`, expected `[4, 6]`. But `type0_header_reads_subsystem_then_bars` **passes**, for both `Stub::new(0x00)` and `Stub::new(0x80)`, because that mutation changes neither their read sequence nor their returned values. Result: 12 passed, 1 failed. This contradicts `docs/NOTE-2026-12-07-ot128-g1-xe3-probe.md:26` and the queue's literal requirement that both tests fail.

The suite does catch the old defect. Correct the claim to say the non-type-0 test detects this mutation and the type-0 test checks the valid layout/order; alternatively, if both individual tests must detect it, add a non-type-0 case to the second test. Moving reads ahead of COMMAND/STATUS would be a different mutation and would not establish the claimed guard sensitivity of the type-0-only test.

## Item 4 — CLOSED under the explicitly narrowed scope

The NOTE at `:27` identifies both PCI-addressed writers, limits the scenario claim to the probe, states the generic `0xCFC`–`0xCFF` alias exclusion, and at `:37` explicitly replaces the old universal assertion. The older answer at `:64` and access-boundary description at `:175` now carry the limitation too.

`kernel/src/drivers/pci.rs:1383` counts `config_write_u32`; `kernel/src/acpi/power.rs:532` writes the PCI-config byte and `:536` counts it. Generic SystemIO still routes through `power.rs:496` to uncounted `outb` at `:569`, exactly the acknowledged limit. It is outside the ordinary probe's call path. The old broad source comments at `pci.rs:1365` and `power.rs:534` remain stale; they do not expand the NOTE's now-explicit coverage contract.

Both BAR mapping boundaries count at `pci.rs:680` and `:709`. `xe3/mod.rs:198` opens the window and `:241` closes it. `kernel/src/test_harness.rs:31402` checks boot writes/maps before a reset; `:31443` samples the ordinary rerun, with write/map rejection at `:31454` and `:31457`; `:31464` samples the decode-off rerun and `:31469` rejects nonzero counts. Harness COMMAND changes at `:31462` and `:31468` are outside the probe window. The ordinary probe has no counted writer or mapping call. The three deliberately writing controls remain feature-gated at `xe3/mod.rs:179`, `:183`, `:187`.

## Item 7 — CLOSED; prior closures retained

- **No ordinary-path MMIO, mapping or config-data write:** `xe3/mod.rs:79` and `:195` use config reads and reporting only; the new backend at `:68` adds no write route. The raw read at `pci.rs:1310` selects CF8 then reads CFC; CF8 selection is not a config-data write.
- **PM bounds:** `probe_logic.rs:42` requires alignment and at least `0x40`, checks the entire eight-byte extent, and admits at most `0xF8`. `xe3/mod.rs:151` uses the bounded walker (`pci.rs:1071`), then checks before reading PMCSR at `:157`. `0xFC` remains rejected; `0xF8` gives PMCSR `0xFC`. The exhaustive host bounds test still passes.
- **Product guard:** `kernel/src/main.rs:35` still rejects `product` plus `xe3-probe` at crate scope. `kernel/Cargo.toml:1030` and `:1033`, `:1036`, `:1039` preserve feature implication for all controls. Those files are unchanged in the reviewed commit.
- **Other carried closures:** power/absence outcomes remain at `xe3/mod.rs:151` and `:217`; the NOTE's active failure rows and ordered F11 evidence remain at `:207` and `:221`; deferred register/MMIO findings remain at NOTE `:85`. No hardware-success or future G3a-access clearance is implied.

Disposition: the production access fixes and the narrowed counter contract pass. Resolve the single inaccurate mutation-test claim before marking the full relay-771 checklist closed.
