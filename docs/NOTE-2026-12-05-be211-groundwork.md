<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: BE211 groundwork (OT-131, Seat R), 2026-12-05

Dispatch: `Plans/DISPATCH-2026-12-05-seat-r-be211-groundwork.md`. Inputs: the research
(`docs/RESEARCH-2026-12-04-zenbook-wifi-FINDINGS.md`) and its fact-check
(`Plans/RETURN-2026-12-05-zenbook-wifi-factcheck-jarvis.md`); where they disagree this note
follows the fact-check. Branch `claude/ot131-be211-groundwork`.

No driver binds to the device in any image. No firmware file is in the repository. No GPL
code was copied: the Linux `iwlwifi` headers were fetched raw at the pin below and read for
byte layouts, register offsets and command numbers only; the code is written from those
facts.

**Pins.**

| Mark | Source | Commit | Use |
|---|---|---|---|
| L | `torvalds/linux` `drivers/net/wireless/intel/iwlwifi/` (GPL-2.0 OR BSD-3-Clause; tree 7.4.0-rc5 per the fact-check) | `c3500c5ef648855b0063e763d3847688fe68711d` | layouts, register meanings, command and TLV numbers |
| F | `kernel-firmware/linux-firmware` | `f567178d07c4873df35be4c7ae6bf2f3d289e860` (committed 2026-12-04) | `intel/iwlwifi/iwlwifi-sc-a0-wh-b0-c109.ucode`, 2,140,784 bytes, SHA-256 `fe8e4cd484c6bfc402a4ef10c1fd6be31f5cc0067665ebe33c066f2f1dabddc8` |

Commit dates for L could not be fetched from this session (github.com other than raw files
returned 403 through the session's proxy); the fact-check resolved L as the then-current
head on 2026-12-05.

## 0. What landed

| Item | Code | Tests |
|---|---|---|
| 1 identity probe | `kernel/src/drivers/net/iwl/mod.rs` (feature `iwl-be211-probe`), `probe_logic.rs` | host: `tools/iwl-logic-tests/src/probe_tests.rs`; QEMU: `iwl_be211_absent` + control |
| 2 `.ucode` container | `ucode_logic.rs` | `ucode_tests.rs` (hand-laid 472-byte fixture), `real_image.rs` (opt-in, the real file) |
| 3 commands and notifications | `cmd_logic.rs` | `cmd_tests.rs` |
| 4 transport rings | `ring_logic.rs` | `ring_tests.rs` |
| 5 DMA ledger | `dma_ledger_logic.rs` | `ledger_tests.rs` |
| 6 platform data audit | this note §6; the probe's ACPI byte scan | `probe_tests.rs::platform_presence_scan` |

Items 2–5 are `core`-only logic, mounted into the host test crate by `#[path]` and not yet
compiled into the kernel; the rung that loads firmware will mount them.

## 1. Item 1: the identity probe, and its failure modes

**What it touches, exactly.** PCI config reads (vendor/device/class from the bus scan,
COMMAND, BAR0 and its high half when 64-bit, subsystem ids, the PM capability walk and
PMCSR). At most two config writes: when firmware left memory decode off, COMMAND gets the
MEMORY bit for the reads and is then written back to the value read. I/O decode and bus
mastering are never set. Four 32-bit MMIO reads through BAR0: `CSR_HW_IF_CONFIG` (0x000),
`CSR_GP_CNTRL` (0x024), `CSR_HW_REV` (0x028), `CSR_HW_RF_ID` (0x09c). No MMIO write: no
NIC-access request, no wake, no reset, no peripheral (PRPH) read. Then a byte search of the
DSDT and SSDTs for the Wi-Fi platform objects' names and the Wi-Fi `_DSM` UUID; no AML is
evaluated.

**Image for the run.** The probe prints at boot and its lines are re-printed just above the
touchpad check, so the run's image needs `iwl-be211-probe` with the Zenbook bring-up set
(`fb-progress-console`, `desktop-session`, `i2c-hid-touchpad`, `boot-evidence-holds`, so
the touchpad's 30 s hold keeps the lines on screen for the photo). Which bundle carries it is
the PM's call; no image enables it yet.

**What the screen shows** (exact format, host-tested):

```text
iwl-summary: ---- BE211 identity ----
iwl: 00:14.3 8086:e340 sub 8086:0114 rev 00 cls 028000
iwl: cmd 0406 bar0 00000040:84100004 mem-set-by-probe no
iwl: if 00800000 gp 08000000 rev 00000480 rf 00113100
iwl: mac 048/a rf 113/b cdb 0 fw iwlwifi-sc-a0-wh-b0 PINNED-IMAGE-MATCHES
iwl: pm D0 me-own 0 amt-up 0 rf-switch-on 1 mac-clk 0 init-done 0
iwl: acpi blocks 7 bytes 412345 dsm-uuid yes names 2005
iwl: has WRDS WGDS GLAI
```

(Values above are illustrative; the BDF is read, not assumed.)

**Failure modes and their discriminators.** The run is conclusive either way: every branch
below prints a distinct verdict tag, and each names the next step.

| # | Observation on screen | Meaning | Next step |
|---|---|---|---|
| P1 | `iwl: pci 8086:e340 absent`, no `intel net-class` lines | The CNVi Wi-Fi function is not enumerated: Wi-Fi disabled in firmware setup, or hidden | J.c. checks the BIOS wireless setting; re-run |
| P2 | `absent` plus an `intel net-class … 8086:xxxx` line | The radio enumerates under another id | add that id after reading its table entry at L |
| P3 | `verdict BAR0-UNASSIGNED` | firmware left BAR0 at 0 | assign it as the touchpad lane does (`i2c-hid-bar-assign` pattern), a later rung |
| P4 | `NO-RESPONSE` (rev and rf `ffffffff`), with `pm D3hot` | device asleep in D3hot | a later rung moves it to D0 (a PMCSR write) before reading |
| P5 | `NO-RESPONSE` with `pm D0` | decode or link problem | check `cmd` (bit 1 must be on during reads: `mem-set-by-probe yes` means the probe set it) |
| P6 | `HWREV-ZERO` | powered, MAC not answering sanely | trap B1 class; next rung reads `CSR_GP_CNTRL` after a MAC-access request |
| P7 | `UNEXPECTED-MAC` (e.g. `049` = SC2) | another MAC family: the pinned file is wrong | the `fw` field names the needed prefix |
| P8 | `RF-BLANK-OTP` (`rf 000`) | RF type not in `CSR_HW_RF_ID` before NIC access | next rung adds the MAC-access request and the CRF/CNVI PRPH reads (writes: needs the go-ahead for that rung) |
| P9 | `UNEXPECTED-RF` | not a WH radio | the `fw` field names the prefix |
| P10 | `STEP-NOT-PINNED`, e.g. `rf 113/c` | WH C-step or a CDB part: linux-firmware F ships no `sc-a0-wh-c0` file | the `fw` field names the file; a new pin is needed |
| P11 | `PINNED-IMAGE-MATCHES` | SC-A + WH-B, not CDB: `iwlwifi-sc-a0-wh-b0-c109.ucode` applies | proceed to the loader rung |
| P12 | `me-own 1` or `amt-up 1` | the management engine holds the device (trap A5) | expect card preparation to fail; plan the ME hand-off |
| P13 | `rf-switch-on 0` | hardware RF-kill engaged | J.c. turns Wi-Fi on (airplane key) |
| P14 | `dsm-uuid no` and `has none` | the platform carries no Wi-Fi regulatory/SAR objects | first rungs run with firmware defaults (§6) |
| P15 | the lines scroll away before the photo | hold missing from the image | the image needs `boot-evidence-holds` |

## 2. Item 2: the firmware container

`ucode_logic::validate` checks the 88-byte TLV header (zero word, magic `IWL\n`), walks the
TLV stream strictly (a torn header, a length past the end, or padding that does not fit is a
refusal with the byte offset), counts LMAC, UMAC and paging sections around the
`0xFFFFCCCC` and `0xAAAABBBB` separators (order enforced, each section 1 byte to 32 KiB,
at most 64 per image), requires exactly one IML and one `FW_VERSION`, checks the core is in
the SC family's range (102–109) and matches the header, and refuses a `SEC_INIT` image. It
returns the spans of the IML, the embedded PNVM and the `CMD_VERSIONS` table, the `PHY_SKU`
word and the default calibration triggers. `pnvm_select` picks the PNVM block whose SKU (from
ALIVE) and HW type (`CSR_HW_REV` type, `CSR_HW_RF_ID` type) both match, skipping the
deprecated `0xDDDDEEEE` separator; an all-zero SKU asks for no PNVM.

Verified against the real file F (opt-in test, run in this session): 29 LMAC, 19 UMAC and 24
paging sections; IML TLV at 658164 with 13944 bytes and the PNVM TLV at 1971440 with 169336
bytes (the fact-check's numbers); eight PNVM SKU blocks, all for MAC type 0x048 and RF type
0x113, two chunks each, the largest 33772 bytes. The image declares the command versions §3
implements. To reproduce, see `tools/iwl-logic-tests/src/real_image.rs`; the file is fetched
with `git` by commit and checked by SHA-256, never committed.

## 3. Item 3: commands and notifications

Implemented as encode/decode, at the versions the pinned image's `CMD_VERSIONS` table
declares: the 8-byte wide command header (every host command on the gen2 transport carries
it, legacy group included), device packets (`len_n_flags`, header, payload), ALIVE v8 (and
v7), `INIT_EXTENDED_CFG`, `PHY_CONFIGURATION` v3, `PNVM_INIT_COMPLETE`, the generic status
response, `SCAN_CFG` v5, a passive one-shot `SCAN_REQ_UMAC` v18, and the scan start,
iteration-complete (v3, with per-channel results) and complete notifications.

The first scan is passive (`FORCE_PASSIVE`, no probe template, no SSIDs): it transmits
nothing, so it needs no transmit-power or regulatory decision. 6 GHz is not offered (it is
the UHB band, fact-check §7 correction 4).

**Not yet:** the RX MPDU notification (`0xc1`, v10 in this image) that carries the beacons and
probe responses themselves. Its descriptor is a union over PHY generations; it is the next
increment of item 3, before the scan rung.

## 4. Item 4: the transport rings

`ring_logic` covers the 256-byte TFD with up to 25 buffers, TX queue pointers (modulo 65536,
slot = pointer & (window - 1), one slot always free), the doorbell value, command sequence
numbers, RX free (16-byte) and completion (4-byte) descriptors, the RX ring indexes and
doorbell (write index rounded down to 8, queue selector `(id + 512) << 16`), the RX packet
frame word, and the boot structures: context info v2 (104 bytes) and the peripheral scratch
(1660 bytes handed over; its own size field says 431 dwords, the full 1724-byte struct), the
PNVM fields set after ALIVE, and the self-load kick (context-info address, IML address, IML
size, then the boot-enable bit).

**The 2^32 rule** is checked on every address before it is encoded: the device mis-addresses
a range whose end address `addr + len` is in another 4 GiB window, so a buffer ending exactly
on a boundary is refused too. Buffers above 4 GiB are fine; nothing requires memory below
4 GiB. A refused range is never split; the caller copies into a buffer that does not cross.

## 5. Item 5: the DMA ledger and the I-14 analysis

Page-rounded, from the pinned image's container and the transport layouts
(`dma_ledger_logic::first_rungs`, totals asserted in `ledger_tests.rs`):

| Buffer | Size | Count | Freed at |
|---|---|---|---|
| firmware LMAC sections | 164 pages total (≤ 32 KiB each) | 29 | ALIVE |
| firmware UMAC sections | 125 pages total | 19 | ALIVE |
| firmware paging sections | 181 pages total | 24 | never (runtime) |
| IML | 13944 B (4 pages) | 1 | ALIVE |
| PNVM, one SKU, contiguous | ≤ 33772 B (9 pages) | 1 | runtime |
| context info v2 | 104 B | 1 | runtime |
| peripheral scratch | 1724 B | 1 | runtime |
| peripheral info page (with TR/CR tail arrays at +2048/+3072) | 4 KiB | 1 | runtime |
| command queue TFDs | 128 × 256 B | 1 | runtime |
| command queue first-TB slots | 128 × 64 B | 1 | runtime |
| command queue byte-count table | 4096 × 2 B | 1 | runtime |
| command buffers (largest first-rung command: the 1956-byte scan request) | 128 × 2 KiB | 1 | runtime |
| RX free + completion rings + status | N × 20 B + 4 B | 1 | runtime |
| RX buffers | 4 KiB | N | runtime |

| Configuration | N | Boot-only pages | Runtime pages | Peak | Arena (one buddy block) |
|---|---|---|---|---|---|
| reference-driver parity | 8192 | 293 | 8502 | 8795 pages, 34.4 MiB | order 14, 64 MiB |
| small RX (first rungs) | 512 | 293 | 784 | 1077 pages, 4.2 MiB | order 11, 8 MiB |

Association adds one TX queue (window 128: 32 KiB TFDs, 8 KiB first-TB slots, 8 KiB
byte-count table, plus frame buffers) at its rung.

**Every buffer** comes from `DmaBuffer::alloc_in_arena`, reaches a descriptor only as a
`FencedDmaAddr` from `dma_arena::fence`, and passes `ring_logic::check_dma`.
`dma_ledger_logic::place` performs the same bump placement over a concrete arena and checks
each buffer against the fence and the 2^32 rule; it is tested over the real footprint.

**Finding A (blocks the loader rung): today's arena cannot hold this driver.**
`dma_arena::init` is first-caller-wins and xHCI calls it first with 128 pages (512 KiB);
the RTL8125 asks for 64. The BE211's boot image alone is 293 pages. Before the loader rung,
the arena must be sized for the sum of the drivers an image carries (8 MiB more for the
small-RX configuration, 64 MiB for parity), or become one arena per device. This is a design
change to a shared I-14 primitive, so it is the PM's to route; `todays_arena_is_far_too_small`
pins the arithmetic.

**Finding B: an arena that ends on a 4 GiB line.** A naturally aligned buddy block never
straddles a 4 GiB line but can end exactly on one; the last buffer then ends on the boundary,
which the device's rule counts as crossing. `place(…, guard_4g_end = true)` withholds the last
page in that case; without it the placement is refused (`arena_ending_on_a_4gib_line`).

**I-14 for this driver** (none of it is built yet; this is the obligation the loader rung
inherits):

- **(a) Lock isolation.** The BE211's interrupt path will take no governance lock
  (`INFLIGHT`, `RECENCY`, `ARENA`, the reservation, `TABLE`). Its ISR will only read and
  acknowledge `CSR_INT` / the MSI-X cause registers and wake a kernel thread, as the RTL8125
  and the touchpad do; command completion, RX parsing and firmware-error handling run on that
  thread. Today's probe has no ISR at all.
- **(b) Liveness.** An interrupt storm (trap D2: masked causes can still fire) is bounded the
  same way: the ISR masks and defers; a firmware hang ends in the 2 s ALIVE / init timeouts
  (traps A1, C3) and the device is taken down, which leaves governance untouched and the
  residency daemon's direct-reclaim backstop in place.
- **(c) Memory isolation.** (c1): every buffer above is arena-allocated and fenced. (c2): the
  Zenbook has a VT-d unit we drive, so the Wi-Fi function must sit in a fence domain before
  bus mastering is granted; the relaxation for machines with no IOMMU does not apply here.
  The Bluetooth function (8086:E376) is a separate PCI DMA master (fact-check correction 1):
  it is not covered by the Wi-Fi function's domain and stays with bus mastering off until its
  own driver proves its own containment. The probe never sets bus mastering on either.

## 6. Item 6: the platform data audit (regulatory and SAR)

Read at L: `fw/uefi.h`, `fw/uefi.c`, `fw/acpi.h`, `fw/acpi.c`, `fw/regulatory.c`,
`mld/regulatory.c`.

**What the reference driver reads.** UEFI variables first, ACPI second
(`GET_BIOS_TABLE`: try UEFI, fall back to ACPI on failure).

| Data | UEFI variable (GUID 92DAAF2F-C02B-455B-B2EC-F5A3594F4AEA) | ACPI object | Missing → |
|---|---|---|---|
| SAR basic profile | `UefiCnvWlanWRDS` | `WRDS` | must not fail; profile disabled, firmware default limits |
| SAR extended profiles | `UefiCnvWlanEWRD` | `EWRD` | skipped |
| geographic SAR offsets | `UefiCnvWlanWGDS` | `WGDS` | geo command not sent |
| standalone SAR | `UefiCnvWlanWSSS` / `EWSS` | `WSSS` / `EWSS` | skipped |
| per-platform antenna gain | `UefiCnvWlanPPAG` | `PPAG` | skipped |
| time-averaged SAR | `UefiCnvWlanWTAS` | `WTAS` | skipped |
| power limit, regulatory domain | `UefiCnvWlanSPLC`, `UefiCnvWlanWRDD` | `SPLC`, `WRDD` | firmware/NVM default |
| general config (the `_DSM` functions) | `UefiCnvWlanGeneralCfg` | `_DSM` F21202BF-8F78-4DC6-A5B3-1F738E285ADE | LARI fields stay zero; nothing sent when all are zero |
| lock indicator | `UefiCnvCommonGLUI` (its own GUID) | `GLAI` | on x86, UEFI tables are untrusted without one |
| OEM PNVM, reduced power | `UefiCnvWlanOemSignedPnvm`, `UefiCnvWlanReducedPower` | — | the embedded PNVM is used; reduced power skipped |

The fact-check's §8 gives the source lines for "missing is not fatal".

**What we can do without an AML interpreter.**

1. **Passive scan first.** It transmits nothing, so it needs neither SAR nor a regulatory
   decision. This is the first scan rung (§3).
2. **Know what the Zenbook has, from the probe.** The probe's byte scan prints which of the
   14 object names and whether the `_DSM` UUID appear in the DSDT/SSDTs (P14). Presence is
   not content: a static name may be a `Name` with a constant package (readable without
   evaluation) or a `Method` (needs evaluation).
3. **Constant packages without an interpreter.** Where the scan shows `WRDS`/`WGDS`/`EWRD`
   as `Name` objects with constant packages (common on laptops), a byte-level decode of the
   package is enough; the tables would then be captured once from the Zenbook into
   `fixtures/acpi/` (none of its tables are in the corpus today) and decoded on the host
   first.
4. **Methods** wait for the OT-86 AML interpreter, which is the general route.
5. **UEFI variables: not read.** The kernel has no UEFI runtime-services path. Reading them
   would need one, plus the lock check: the reference driver, when the lock state is unknown,
   probes it by **writing the variable back** (`SetVariable`) and trusting it only if the write
   is refused. We must not write firmware variables on the Zenbook (a work laptop), so any
   future UEFI read trusts a variable only when `GLUI`/`GLAI` says the tables are locked, and
   never probes by writing (trap R4).
6. **Until the platform's own limits are read, transmit stays conservative:** association
   rungs run with the firmware's NVM defaults on 2.4 and 5 GHz only, as the reference driver
   does when the tables are genuinely absent. Ignoring tables that exist is a different case
   (fact-check §8): if P14 shows tables, the active-scan and association rungs wait for
   their decode (step 3 or 4).

## 7. Trap bank additions

Added to the research's §5 bank, each with its discriminator:

- **R1. The 2^32 rule is on the end address.** A buffer ending exactly at a 4 GiB boundary is
  mis-addressed. *Guard:* `check_dma` on every encoded address. *Discriminator:* a DMA fault
  or corrupt TX on a buffer whose end is a multiple of 4 GiB.
- **R2. An arena can end on a 4 GiB line.** See §5 finding B. *Guard:* `place(…, true)`.
- **R3. PNVM blocks repeat a SKU for different radios.** A SKU match with the wrong HW type
  must not stop the search. *Guard:* `pnvm_select` (fixture's first block). *Discriminator:*
  `PNVM_INIT_COMPLETE` status non-zero or timeout with a SKU that is in the file.
- **R4. The reference driver writes UEFI variables to probe their lock.** Never copy that.
  *Guard:* §6 item 5.
- **R5. A small RX ring is unproven.** The ring size is told to the device as log2; whether
  the firmware accepts 512 instead of 8192 is unknown. *Discriminator:* RX stalls or a
  firmware assert right after the first commands with the small configuration and not with
  parity.
- **R6. Two different scratch sizes.** The scratch's own size field counts the full 1724-byte
  struct (431 dwords); the context info's `prph_scratch_size` is 1660 unless an external FSEQ
  image is supplied. *Guard:* byte oracle `prph_scratch_bytes` / `context_info_v2_bytes`.
- **R7. The device writes TR/CR tail arrays even though the host does not use them,** at
  peripheral-info + 2048 and + 3072. That page must be a whole arena page. *Guard:* the ledger
  allocates the full page.
- **R8. Every host command on gen2 carries the wide header,** legacy group included.
  *Discriminator:* a command answered with a bad-length or unknown-command status.
- **R9. `CSR_HW_RF_ID` may read blank before NIC access.** *Discriminator:* P8.
- **R10. ALIVE's SKU all zero means "no PNVM",** not an error. *Guard:* `pnvm_select`
  returns `NoSkuRequested`; the loader skips the PNVM step.

## 8. Prior-art survey (the unfamiliar-feature rule)

| Candidate | What it is | Licence | Pin / freshness | Fit and what we take |
|---|---|---|---|---|
| Linux `iwlwifi` (MLD stack, gen2 PCIe transport) | the only open host driver for SC/WH | GPL-2.0 OR BSD-3-Clause | L (7.4.0-rc5 tree); actively maintained | layouts, numbers, behaviour; **no code** (the dual licence's BSD branch is J.c.'s decision, research §3.7) |
| FreeBSD `sys/contrib/dev/iwlwifi` | a LinuxKPI import of the same driver | as Linux | fact-check FB pin | nothing independent (Linux-derived) |
| FreeBSD / OpenBSD `iwx` | AX200/AX210-era driver | ISC (with the Linux-derived headers' dual licence) | fact-check FB/OB pins | no E340 entry; not a second reference for SC |
| linux-firmware | the firmware image | Intel binary redistribution licence | F (2026-12-04) | the pinned file; shipping needs J.c.'s decision |

Nothing fits to vendor; the code is ours. The only cross-check of the layouts besides the
headers is the real firmware file (§2) and, later, silicon.

## 9. Concurrency and weakening

**Pitfall bank** (`docs/concurrency-pitfalls.md`): the probe adds no cross-CPU, interrupt,
TLB or scheduler code. It runs once on the boot CPU before the scheduler starts other work;
its two `spin::Mutex` statics hold the kept lines and status, are never taken in an ISR, and
nest under nothing. The CP classes are N/A for this change; the loader rung (an ISR and a
worker thread) is where the bank applies.

**Weakening:** no test, budget, timeout or guard was weakened. The `real_image` test is
opt-in because the gate is hermetic (no network) and the file is not committed; it skips with
a printed line, and the fixture tests cover the same code in every run.

## 10. Decisions this leaves for J.c.

- Shipping Intel's firmware (already asked; PM-STATE).
- Whether the dual-licensed `iwlwifi` may be read more closely under its BSD-3-Clause branch
  (research §3.7). Nothing here depends on it.
