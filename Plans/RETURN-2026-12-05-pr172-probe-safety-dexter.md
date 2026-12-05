This is the safety read of #172's BE211 identity probe, before it runs on J.c.'s Zenbook.

<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: #172 BE211 identity probe — safety on the Zenbook (Dexter, relay 512)

Reviewed: head `8e0db9cf` (`claude/ot131-be211-groundwork`, PR #172), the code and
`docs/NOTE-2026-12-05-be211-groundwork.md` §1. Line numbers are at `8e0db9cf`. The full tier is green on that
head (run 47456616524, all 4 shards, as the dispatch states). I re-ran the host logic KATs at the head:
`cargo test -p iwl-logic-tests` → **47 passed, 0 failed**, including
`real_image::pinned_file_matches_the_parser_and_the_ledger`.

| Item | Verdict |
|---|---|
| 1. No storage write, no persistent card-state change, no wedge; every write named | **PASS** (one fault-path caveat) |
| 2. Absent / powered off / different identity → reports it and does nothing else | **PASS** |
| 3. The progress-console output names the case unambiguously (the note's P1-P15) | **FAIL (narrow, output/table)** — P14 also matches "ACPI unreadable"; three branches have no P row |

The hardware read is clean. The probe writes no storage and no MMIO register. Its only device writes are two
conditional PCI COMMAND writes that restore the exact value read, and it never sets bus mastering or I/O decode.
Item 3's failure is a discriminator-table gap, not a hardware hazard: it can misroute the platform-data step
(P14) or leave an edge case undecodable from the note, but it cannot write the disk or persist a device change.

## 1. PASS — every write named; the card is not left changed, and a non-answer is a report

**PCI config reads** (no writes): the bus scan reads vendor/device/class/header type (`pci.rs:118-145`,
`pci.rs:1041-1060`, `pci.rs:1247-1261`); the probe then reads COMMAND (0x04), BAR0 (0x10) and its high half (0x14) when 64-bit,
subsystem vendor/id (0x2C/0x2E), and the PM capability walk's PMCSR (`iwl/mod.rs:127-145`; `pci.rs:892-895`,
`pci.rs:1018-1039`). All are reads.

**PCI config writes — exactly two, both conditional.** In `iwl/mod.rs:69-92`:

- `iwl/mod.rs:73` writes `COMMAND = cmd | (1 << 1)` only when the value read had MEMORY decode clear. It never
  sets I/O decode (bit 0) or BUS MASTER (bit 2).
- `iwl/mod.rs:89` writes the exact original `cmd` back, only if the first write happened. On every normal return
  path the value is restored bit-for-bit.

The project has a write-all-ones BAR-sizing routine (`pci.rs:603-666`), which writes BAR0 and COMMAND, but the
probe does not reach it: `read_csrs` calls `pci::map_bar_region` (`iwl/mod.rs:75`), which uses the read-only
`bar()` (`pci.rs:678-687` → `pci.rs:560-593`), not `bar_size`. There is no BAR write, no PMCSR write, no reset,
no wake, and no NIC-access request. The PMCSR *write* helper exists (`pci.rs:904-910`) but is gated to
`xhci-silicon`/`i2c-hid-touchpad`, not `iwl-be211-probe`; nothing in the iwl module calls it.

**MMIO writes: none.** Four `read_volatile` loads at `iwl/mod.rs:80-86`, offsets `0x000`, `0x024`, `0x028`,
`0x09c` (`probe_logic.rs:24-28`). The page-table work in `map_bar_region`/`map_kernel_mmio_page`
(`pci.rs:685`; `mm/mod.rs:524-582`) writes kernel page tables, not the device. The four registers are status
registers with no read side effect; none is `CSR_INT` (whose write acks interrupts).

**The card's state.** No PMCSR write means no D-state change; no reset register, no `CSR_GP_CNTRL` MAC-access
request, no PRPH read. The probe reads `CSR_GP_CNTRL` as it finds it. If firmware left bus mastering on, the
probe leaves it on — it neither grants nor clears it, so it makes no new DMA master; if firmware left it off, it
stays off. The module doc's "the device can start no DMA because of this probe" (`iwl/mod.rs:11-15`) is correct in
that sense.

**Storage.** The probe has no block-device call. Its two `crate::log::flush()` calls (`iwl/mod.rs:173`, `:193`)
reach `log/block_sink.rs:731-745`, which is a no-op unless a `BlockDeviceLogSink` is installed. The only
boot-time install is `test_harness::prepare_mt7601u_log_sink_before_io()` under `neo-test-bare-metal-mode` + an
mt7601u scenario (`main.rs:806-813`); test scenarios install their own (`test_harness.rs:2359-2368`), none of
which the probe image in the note carries. In that hypothetical combination the flush
would write to the installed, write-guarded sink device — not to the internal disk by the probe's choice. The
probe itself never selects or writes a block device.

**If the card does not answer.** The reads return all-ones through an x86 master-abort/unsupported-request
completion; `verdict` maps `rev`/`rf` all-ones to `NO-RESPONSE` (`probe_logic.rs:170-176`) and all-zero
`HW_REV` to `HWREV-ZERO` (`:177-179`). The restore at `iwl/mod.rs:89` then runs. If the access instead raises
a page fault or #MC, the fatal-trap path (`arch/x86_64/idt.rs:1145-1157`) stops the machine and the restore is
skipped: COMMAND can stay with MEMORY decode set until reset. That leaves no bus master, no I/O decode, no
storage path, and nothing persistent across a power cycle — but it is the one path where "left exactly as the
firmware left it" does not hold. A drop-guard around the set/restore would make that claim unconditional; it is
not needed for disk safety, because the probe never grants DMA.

The probe is also still kill-switched: no bundle enables `iwl-be211-probe` (grep of the tree finds the feature
only in `kernel/Cargo.toml`, the kernel source and the Plans/docs), and with it off the module is not compiled
(`drivers/net/mod.rs:8-9`) and the boot call is not compiled (`main.rs:839`).

## 2. PASS — absent, powered off, or another identity: report only

- **Absent.** `iwl/mod.rs:101-125` prints `iwl: pci 8086:e340 absent`, then at most four read-only
  `intel net-class` lines for Intel class-0x02 functions (`:105-123`). It then reads the ACPI definition blocks
  (`:166-171`), which is read-only. No config write and no device MMIO read happens on the absent path.
- **Powered off (D3hot).** The PMCSR is read (`iwl/mod.rs:145`) and printed (`probe_logic.rs:229-237`,
  `:342-350`). The probe does not move the device to D0: there is no PMCSR write. It attempts the four CSR reads
  once; a sleeping function yields all-ones → `NO-RESPONSE` with `pm D3hot` (P4). The transient MEMORY-decode
  write is still the only device write, and it is restored. It does not wake, reset, or claim the card.
- **Not enumerated / D3cold.** There is no function to find, so the absent path runs; no device write.
- **Behind a different identity.** The match is exact on vendor/device (`iwl/mod.rs:98-100`). If another id
  enumerates as an Intel class-0x02 function, its BDF/id/class are printed (`:105-123`) and nothing is written
  to it. This covers the note's P2. A same-vendor function that enumerates outside class 0x02 would not get the
  P2 line, but it also would not be touched; that is a display gap, not a write.

The one thing the probe does "else" on a sleeping card is attempt the read that produces P4 rather than gating
on PMCSR first. That is deliberate (the note's P4 needs the attempt), and on x86 it is a read returning all-ones,
not a write.

## 3. FAIL (narrow) — the photo is unambiguous for P1-P13/P15, but not for the note's P14, and three branches have no row

The code's tags are distinct (`probe_logic.rs:140-149`): `BAR0-UNASSIGNED`, `BAR0-NOT-MEM`, `NO-RESPONSE`,
`HWREV-ZERO`, `UNEXPECTED-MAC`, `RF-BLANK-OTP`, `UNEXPECTED-RF`, `STEP-NOT-PINNED`, `PINNED-IMAGE-MATCHES`.
The P1-P13/P15 mapping holds: absent + up to four net-class lines (`iwl/mod.rs:103-123`), the five identity
lines (`probe_logic.rs:281-355`), `me-own`/`amt-up`/`rf-switch-on` (`:342-351`), and the re-print above the
touchpad hold (`main.rs:1036-1046`). The failure is at the edges:

**P14 also matches "ACPI unreadable".** `definition_blocks` returns `None` when the RSDP is 0, the root table is
missing, the DSDT is absent/bad, or a checksum fails (`acpi/mod.rs:441-446`, `:377-395`). The probe then does
`.unwrap_or_default()` (`iwl/mod.rs:166-168`) and prints exactly the note's P14 line:
`iwl: acpi blocks 0 bytes 0 dsm-uuid no names 0000` + `iwl: has none` (`probe_logic.rs:407-427`). The note's
P14 condition is "`dsm-uuid no` and `has none`" → "the platform carries no Wi-Fi regulatory/SAR objects" →
"first rungs run with firmware defaults". That is wrong for `blocks 0`: the tables may exist and were simply not
read. Concrete input: boot with `RSDP_REQUEST.response()` None (probe gets `rsdp_phys = 0`) — the photo says
P14, but the platform data was never read. A DSDT with a bad checksum gives the same. The `blocks 0` field is the
tell, but the note does not say so.

**`BAR0-NOT-MEM` has no P row.** Concrete input: BAR0's low dword `0x0000_e001` (I/O BAR) or memory type `3`.
`bar0_base` returns `Bar0NotMem` (`probe_logic.rs:155-162`) and the screen prints `iwl: csr not read` +
`iwl: verdict BAR0-NOT-MEM` (`:316-317`). The tag is unique but the note's table does not say what to do with it.

**`NO-RESPONSE` with `pm D1`/`pm D2`/`pm none` has no P row.** P4 covers D3hot and P5 covers D0. `pm_state`
also returns D1/D2/none (`probe_logic.rs:229-237`), so a PMCSR of 1 or 2, or a missing PM capability, produces
a valid `NO-RESPONSE` line the table does not route.

**Fix (small, no hardware change needed).** Add P16 (`acpi blocks 0` → tables unreadable, do not use firmware
defaults as if P14 held), P17 (`BAR0-NOT-MEM`), and P18 (`NO-RESPONSE` with `pm D1`/`D2`/`none`), or make the
probe print a distinct `iwl: acpi unavailable` line for the `None` case. With that, one photo is conclusive for
every branch the code can print.

## Residual risks the first Zenbook run will settle

- The probe reads four CSRs while the card may be in D3hot, where Linux's driver would first move it to D0. On
  x86 this is expected to be an unsupported-request read returning all-ones; this part has not been exercised.
  Falsifier: the boot stops at the `iwl:` block with a fatal trap instead of printing a verdict. Even then the
  probe has no storage path, so the failure mode is a reset, not a disk write.
- The restore is not panic-safe (see item 1). Falsifier: a fault between `iwl/mod.rs:73` and `:89` leaves COMMAND
  bit 1 set; confirm by a follow-up config read after any such fault. It is still not bus master.
- The `neo-test-iwl-be211-absent` control (restore skipped → `command_not_restored`) is not in the 4-shard gate;
  it runs only when someone sets `NEO_TEST_EXTRA_FEATURES=neo-test-iwl-be211-absent-control`. The positive
  scenario is gated; the control is not. (Section 511 owns the scenario verdict; this is the safety-relevant
  half.)
