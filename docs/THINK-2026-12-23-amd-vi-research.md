<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: an AMD-Vi (AMD IOMMU) driver, backlog B-4

**Date:** 2026-12-23. **Seat:** K. **Branch:** `claude/amd-vi-research`. Research only: no kernel code, no
build, no QEMU run of our kernel. This is the item first sent as relay 509; it was reassigned because that seat is
down.

## 0. What this note is, and how it relates to the earlier work

Two documents on `main` already cover most of the ground:

- `docs/RESEARCH-2026-12-05-amd-vi-FINDINGS.md` (relay 509): a 4,000-line source map of the AMD specification,
  Linux, QEMU and Xen.
- `Plans/RETURN-2026-12-05-amd-vi-factcheck-jarvis.md` (relay 554): a check of that map against the raw
  specification PDF. **Its verdict was FAIL as an implementation reference.** The main faults it found:
  - the proposed minimum path let the driven device DMA on an identity map instead of the arena;
  - the IVRS byte fixture was malformed;
  - IVHD types 10h and 11h were said to carry ACPI HID entries (they don't);
  - the IVMD flag meanings were wrong;
  - QEMU's fidelity was overclaimed.

This note does not repeat those documents. It answers the six questions of the PM's 2026-12-23 message, takes the
fact-check's corrections as settled, and adds what neither covers:
- what of our own VT-d driver carries over;
- the G50-45 answer;
- a QEMU default that silently turns translation off;
- a slice plan as a dependency chain.

Where the earlier documents give the detail, this note cites the section rather than copying it.

### 0.1 Sources, and how exact values were checked

**Exact layouts come from raw sources only.**
- **[F]** FreeBSD `sys/x86/iommu/amd_reg.h` (764 lines) and `amd_drv.c` (1,289 lines), BSD-2-Clause, at commit
  `7c41d571d78e902d69772b4c9c8659e74ef38cf6`, fetched raw with `curl` from `raw.githubusercontent.com` on
  2026-12-23.
- **[A]** ACPICA `include/actbl2.h` (the IVRS structures), at the same FreeBSD commit
  (`sys/contrib/dev/acpica/include/actbl2.h`), fetched raw the same way.
  - Licence: Intel's ACPICA licence, with a BSD-style licence and GPL-2.0 as alternatives.
  - Its IVRS comment says it conforms to specification revision 1.26 (2009), so it predates the newer fields.
- **[S]** AMD publication 48882, revision 3.06-PUB (April 2021), as read from the raw PDF by relay 554
  (SHA-256 `b1f9eb79…7b38`).
  - The Internet Archive host that serves that PDF is refused by this session's network, so I did not re-read the
    PDF.
  - Where a value below is marked [S], it is relay 554's raw-PDF reading. Where it is also marked [F] or [A], two
    independent raw sources agree.
- **[Q]** QEMU's own `-device amd-iommu,help` output, from the two builds here:
  - 8.2.2: the system package; it runs our slirp scenarios;
  - 10.2.3: the version CI builds in its Docker layer (`.github/workflows/ci.yml:510`).
- **[pci.ids]** `pciutils/pciids` `pci.ids`, fetched raw at HEAD `bdc9856cb628`.
- **[R]** This repository at `origin/main` `b2e055fcd`.

Linux (`drivers/iommu/amd/`, GPL-2.0-only), Xen (GPL-2.0-or-later) and QEMU's `hw/i386/amd_iommu.c` (GPL) are
**read for principle only**, through the earlier documents' pinned citations. Nothing here copies their code.

## 1. How AMD-Vi is found and set up

### 1.1 Discovery: the IVRS table

The firmware describes each IOMMU in the ACPI **IVRS** table. No IVRS means the OS has no supported way to find the
unit. The PCI function exists on some boards, but its register base and the list of devices it serves come only
from IVRS.

**IVRS header** [S Table 83, A `ACPI_TABLE_IVRS`]:

| Offset | Size | Field |
|---|---|---|
| 0x00 | 36 | Standard ACPI header ("IVRS", length, revision, checksum, OEM fields) |
| 0x24 | 4 | IVinfo. Bit 0: EFRSup. Bit 1: DMA remap. 7:5 GVAsize. 14:8 PAsize. 21:15 VAsize. 22 HtAtsResv [S Table 85; A masks 0x7F00 / 0x3F8000 / 0x400000] |
| 0x28 | 8 | Reserved |
| 0x30 | … | IVDBs: IVHD blocks (one per IOMMU, possibly in several formats) and IVMD blocks |

**IVRS revision** [S Table 84]: 01h permits IVHD 10h and 11h; 02h also permits 40h. It describes the table format,
not the silicon.

**IVinfo bit 1** means the firmware protected DMA before boot and expects the OS to remap device memory after it
loads. A clear bit means nothing more than that [S, relay 554 §1].

**IVHD block header, all three formats** [S Tables 87–99; A `ACPI_IVRS_HARDWARE1/2`]:

| Offset | Size | Field |
|---|---|---|
| +0 | 1 | Type: 10h, 11h or 40h |
| +1 | 1 | Flags. 10h: bit 0 HtTunEn, 1 PassPW, 2 ResPassPW, 3 Isoc, 4 IotlbSup, 5 Coherent, 6 PreFSup, 7 PPRSup. 11h/40h: their own flag set |
| +2 | 2 | Length of the block, including its device entries |
| +4 | 2 | IOMMU DeviceID: the IOMMU's own PCI bus/device/function |
| +6 | 2 | Capability offset: the IOMMU's PCI capability in config space |
| +8 | 8 | IOMMU MMIO base |
| +16 | 2 | PCI segment group |
| +18 | 2 | IOMMU info: MSI number 4:0, UnitID 12:8 |
| +20 | 4 | 10h: feature reporting. 11h/40h: IOMMU attributes |
| +24 | 8 | 11h/40h only: the EFR register image |
| +32 | 8 | 11h/40h only: EFR2 image (a reserved field in ACPICA's older struct) |
| +24 or +40 | … | Device entries: 10h starts them at +24, 11h and 40h at +40 |

Rules for the IVHD block types:
- **One IOMMU can be described by several IVHD types.** The OS picks the highest-numbered format it supports, and
  ignores the others for that unit. Linux and FreeBSD do this; FreeBSD's `amd_drv.c` handles 40h, 11h and 10h.
- **Only 40h can carry ACPI HID entries (type F0h).** 10h and 11h carry fixed DeviceID entries only
  [S Tables 92–93, relay 554 correction].

**Device entries** [S Tables 100–107; A `AcpiIvrsDeviceEntryType`]. The top two bits of the type give the length:
00h–3Fh are 4 bytes, 40h–7Fh are 8 bytes, 80h–FFh are variable.

| Type | Size | Meaning |
|---|---|---|
| 00h | 4 | Padding |
| 01h | 4 | ALL: every DeviceID on the segment |
| 02h | 4 | SELECT: one DeviceID |
| 03h / 04h | 4 | Range start / end, **inclusive**, always paired |
| 42h / 43h | 8 | Alias select / alias range start: requests arrive with the alias DeviceID |
| 46h / 47h | 8 | Extended select / range start. Bit 31 of the extended data is AtsDisabled |
| 48h | 8 | Special device: handle +4, DeviceID +5, variety +7 (1 = IOAPIC, 2 = HPET) |
| F0h | var | ACPI HID device (40h blocks only). HID +4 (8 bytes), CID +12 (8), UID type +20, UID length +21, UID +22 |

**The DTE-setting byte** at +3 of each entry seeds DTE fields [S Tables 103/105; A]:
- bits 0/1/2: INIT / ExtInt / NMI pass;
- bits 5:4: SysMgt;
- bits 6/7: LINT0 / LINT1 pass.

**IVMD blocks** (types 20h/21h/22h, 32 bytes) [S Tables 108–110; A `ACPI_IVRS_MEMORY`]: header, DeviceID +4,
auxiliary data +6, start +16, length +24. The flags are:
- bit 0: unity map;
- bit 1: IR, **read permission**;
- bit 2: IW, **write permission**;
- bit 3: exclusion range.

Types 20h, 21h and 22h apply to all devices, one device and a device range respectively. IR and IW are DMA
permissions, not interrupt flags [relay 554 correction].

**Byte oracle.** The corrected IVRS fixture is the 76-byte one in relay 554 §1 (OEM ID `CONTOS`, checksum 1Dh). It
is a structural parser fixture, not a valid platform. A build lane's byte bank starts from it and adds the variants
in relay 554 §8 item 1.

### 1.2 The IOMMU's PCI function and capability

The IOMMU is itself a PCI function, class 08h subclass 06h. The repository already uses this class as a "there is
an IOMMU" signal: `kernel/src/drivers/dma_isolation_logic.rs` returns `NotDriven` when one is present.

It has a capability with ID **0Fh** ("Secure Device"; [F] `PCIY_SECDEV 0x0f` in `pcireg.h`, found with
`pci_find_cap` in `amd_drv.c:453,482`). Relay 554 §3 item 1 and [S §3.1] give three facts:
- the MMIO base low and high words are at capability +04h and +08h, and **bit 0 of +04h is the enable bit**;
- the base is **not an ordinary BAR**;
- the aperture is 16 KiB, or 512 KiB with the larger register set, and must be aligned to its size.

A driver reconciles the IVHD's base with the capability's base and refuses a mismatch.

### 1.3 The MMIO register block

Offsets [F `amd_reg.h:38–127`; S register index, relay 554 §1, PASS]:

| Offset | Register | Used by a DMA-only first driver |
|---|---|---|
| 0x0000 | Device table base: base 51:12, Size 8:0 = (n+1)×4 KiB | yes |
| 0x0008 | Command buffer base: base, with length as log2(entries) at bits 59:56 ([F] `SZSHIFT 56`; at most 512 KiB) | yes |
| 0x0010 | Event log base: the same shape (256 to 32,768 entries, [F]) | yes |
| 0x0018 | Control (see 1.4) | yes |
| 0x0020 / 0x0028 | Exclusion base / limit: base 51:12, Allow bit 1, ExEn bit 0 | yes: read, and turn off |
| 0x0030 | Extended Feature Register (EFR) | yes: read |
| 0x0040–0x0050 | Hardware event registers (EFR bit 8, HESup) | later |
| 0x0100–0x0130 | Device table segments 1 to 7 (with base 0x0000, eight in all) | no: one segment |
| 0x01A0 | EFR2 | read if present |
| 0x2000 / 0x2008 | Command buffer head / tail | yes |
| 0x2010 / 0x2018 | Event log head / tail | yes |
| 0x2020 | Status: CmdBufRun is bit 4 ([F] `0x10`); event log run, overflow and interrupt bits are in the low byte | yes |

### 1.4 The control register: the bits a first driver touches

[F `amd_reg.h:135–205`; S 0018h, relay 554 §1.]

**The bits a first driver sets or clears:**

| Bit | Name | First driver |
|---|---|---|
| 0 | IommuEn | set last |
| 1 | HtTunEn | per IVHD flag |
| 2 | EventLogEn | set |
| 3 | EventIntEn | set if we take the IOMMU's MSI; polled first |
| 4 | ComWaitIntEn | 0 (we poll the completion store) |
| 7:5 | InvTimeOut (a 3-bit field, not a 1-bit enable) | per spec, nonzero |
| 8 / 9 | PassPW / ResPassPW ("pass posted write"; nothing to do with passwords) | per IVHD |
| 10 | Coherent | per IVHD; it decides whether table writes need a cache flush |
| 12 | CmdBufEn | set |
| 22 | SmiFEn (24 is only the logging bit for SMI filtering) | leave as found |

**Bits it leaves off:**
- PPR (13–15), guest translation (16), guest vAPIC (17, 27:25), x2APIC (50, 51) and the vIOMMU bits;
- 44:43, which revision 3.06 marks reserved. Newer parts and Linux use them for an interrupt-remap mode. Our driver
  must not set them unless EFR2 says so [S vs F: F defines `NUMINTRREMAP` at 44:43 from a newer revision].

The spec's bring-up ends with **one control write** that sets EventLogEn, CmdBufEn and IommuEn together, after
every table and buffer is in place [S §2.3.1, relay 554 §3 item 7].

### 1.5 The device table and its entries

The device table is flat: one **32-byte DTE** per DeviceID, indexed by bus/device/function (65,536 entries, 2 MiB, at
most) [S Table 7, F `struct amdiommu_dte`, size-asserted 32 bytes]. It replaces VT-d's root-table-plus-context-table
pair.

The fields a DMA-only driver uses [F; S, relay 554 PASS]:
- **bit 0 V** (valid);
- **bit 1 TV** (translation valid);
- 8:7 HAD;
- **11:9 Mode** (page-table levels, 1–6; 0 is no translation; 7 is reserved);
- **51:12 root**;
- 61 / 62 **IR / IW** (read / write permission);
- **79:64 DomainID**;
- 96 I (IOTLB);
- 97 / 98 SE / SA (suppress fault events);
- 103 EX (allow exclusion);
- 105:104 SysMgt.

The interrupt fields (128 IV, 132:129 IntTabLen, 179:134 the interrupt table root, 189:188 IntCtl and the pass bits)
are left in their default state, per 1.8.

**The fact the whole design rests on: an all-zero DTE (V=0) lets untranslated DMA through** [S Table 8; relay 554
PASS]. So a driver that enables the IOMMU with a zeroed table protects nothing.

The two DTE recipes we need (relay 554 §3 item 4):
- **Blocked:** V=1, TV=1, Mode=1 with a root page that maps nothing, IR=IW=0. V=1/TV=0 also blocks untranslated
  DMA, and is reported as IO_PAGE_FAULT [S Table 44]. **Every** allocated entry starts blocked, padding included.
- **Arena:** V=1, TV=1, a Mode-n root whose leaf entries map only the DMA arena's pages, with IR/IW set on those
  leaves, and its own DomainID. An entry with a different root or mode needs a different DomainID [S Table 7 p67].

The host page tables use AMD's own entry format:
- PTE bit 0 PR (present);
- 11:9 NextLevel;
- 51:12 address;
- 61 IR, 62 IW;
- 60 FC.

[S Tables 15–18, relay 554 PASS]. This is not VT-d's second-level format (R/W in bits 0 and 1), so the encoder is
new, though the page-allocation and walk shape carry over (section 2).

### 1.6 The command buffer

The command buffer is a ring of **16-byte commands**, with the opcode in bits 63:60 of the first quadword
([F] `struct amdiommu_cmd_generic`: `op:4` at the top of dword 1).

| Opcode | Command ([F] `amd_reg.h` 663–672; [S] Tables 34–41) | First driver |
|---|---|---|
| 01h | COMPLETION_WAIT: s (store) bit 0, i (interrupt) bit 1, f (fence) bit 2, store address 51:3, 64-bit data | yes |
| 02h | INVALIDATE_DEVTAB_ENTRY: DeviceID 15:0 | yes |
| 03h | INVALIDATE_IOMMU_PAGES: PASID, DomainID, S, PDE, GN, address 63:12 | yes |
| 04h | INVALIDATE_IOTLB_PAGES (devices with ATS) | no: ATS off |
| 05h | INVALIDATE_INTERRUPT_TABLE | with interrupt remapping |
| 06h | PREFETCH_IOMMU_PAGES | no |
| 07h | COMPLETE_PPR_REQUEST | no |
| 08h | INVALIDATE_IOMMU_ALL (if EFR says supported) | optional |
| 09h / 0Ah | INSERT_GUEST_EVENT / RESET_VMMIO | no |

Two rules from relay 554 §3 item 8:
- INVALIDATE_DEVTAB_ENTRY does **not** flush cached translations; follow it with INVALIDATE_IOMMU_PAGES for the
  domain.
- Every change ends with a COMPLETION_WAIT whose store we watch, with a bound. Reading the table back is not
  completion.

### 1.7 The event log

The event log is a ring of **16-byte records**: DeviceID in dword 0 bits 15:0, and the event code in dword 1 bits
31:28 [F `amdiommu_event_generic`; S Figure 51].

The codes [F `amd_reg.h` 753–762; S]:
- 01h ILLEGAL_DEV_TABLE_ENTRY;
- **02h IO_PAGE_FAULT**;
- 03h / 04h device-table / page-table hardware error;
- 05h ILLEGAL_COMMAND;
- 06h COMMAND_HARDWARE_ERROR;
- 07h IOTLB_INV_TIMEOUT;
- 08h INVALID_DEVICE_REQUEST;
- 09h INVALID_PPR_REQUEST;
- 0Ah EVENT_COUNTER_ZERO (FreeBSD's comment notes a typo in the spec's Table 42 here);
- 0Bh to 0Eh: guest and SNP events, also in 3.06 [S, relay 554].

For IO_PAGE_FAULT the address is at +08h. The flag bit called I there means "interrupt request", not instruction
fetch [relay 554 correction].

An event-log overflow stops logging, not command processing or translation [S, relay 554 §2 D-row]. So a fault
storm can't stall the IOMMU, but it can hide faults.

### 1.8 Interrupt remapping (a later rung)

With the DTE's IV=0, interrupts pass through untouched [S Table 7, relay 554 PASS]. A DMA-only first driver leaves
IV=0. That matches our VT-d driver, which also does DMA remapping only (`kernel/src/drivers/iommu/mod.rs:9`).

When interrupt remapping comes:
- **The DTE:** IV=1, IntTabLen (2^n entries, n ≤ 11), a 128-byte-aligned table root, IntCtl=10b (remap).
- **The table entries:** the basic 32-bit IRTE is RemapEn 0, SupIOPF 1, IntType 4:2, RqEoi 5, DM 6, GuestMode 7
  (must be 0), destination 15:8, vector 23:16 [F `amdiommu_irte_basic_novapic`; S Table 20]. The 128-bit formats
  and x2APIC come later still.
- **IOAPIC and HPET:** their interrupts are matched through the IVHD special entries (48h) against MADT. A missing
  or wrong special entry disables remapping, and Linux logs it [relay 554 B4].

### 1.9 The bring-up sequence (corrected)

This sequence is relay 554's replacement (§3), in the order a driver performs it.

1. **Find the IOMMU.**
   - Parse IVRS with strict bounds.
   - Pick each unit's highest supported IVHD format.
   - Validate the IOMMU's own BDF, capability chain and MMIO base against the capability.
   - Map the aperture uncached.
2. **Check the state firmware left.**
   - Read EFR (and EFR2 if present).
   - Honour firmware overrides: ATS-disabled entries, HATDis.
   - Read the current control and status registers. **If the unit is already enabled, don't tear it down under
     live DMA**; quiesce the affected devices first (trap T-7).
3. **Allocate the structures.**
   - The device table covers the highest DeviceID in scope, every entry **blocked**.
   - The command buffer and the event log.
   - All pinned, physically contiguous where required, reserved bits zero, written coherently: cache-flush the
     writes if the IVHD's Coherent bit is clear.
4. **Program and enable.**
   - Program the three base registers. Clear exclusion (ExEn and Allow to 0) unless a narrowly justified IVMD
     exclusion needs it, and record that.
   - **The single final control write:** EventLogEn, CmdBufEn and IommuEn.
   - Read the control and status registers back.
5. **Prove the queue works.** Issue INVALIDATE_IOMMU_ALL, or per-entry invalidations, then a COMPLETION_WAIT, and
   watch its store with a bound.
6. **Admit each driven device.**
   - Point its DTE, and every alias in its group, at the arena domain.
   - Invalidate (DTE, then pages, then wait).
   - **Only then** enable bus mastering. This is the AMD form of the EHCI E11 ordering already in the tree.
7. **Drain the event log.** Drain it on a bounded budget per call, and record the code, DeviceID and address in the
   discriminator atomics, as VT-d's `process_faults` does.

## 2. What carries over from our VT-d driver, and what is AMD-only

The VT-d driver is `kernel/src/drivers/iommu/mod.rs` (947 lines), `vtd_logic.rs` (297) and `vtd_regs.rs` (106).

| Piece | VT-d today | AMD-Vi | Verdict |
|---|---|---|---|
| Firmware table | DMAR via `acpi/mod.rs` + `dmar_logic` scope parsing | IVRS: IVHD formats, device entries, aliases, ranges, specials, IVMD | **New parser**; same discipline: pure `*_logic.rs`, host KATs, byte fixtures |
| Presence → isolation state | `dma_isolation_logic.rs` decides `Remapping` / `NotDriven` / `NoIommu` / `Unreadable` from DMAR, IVRS and an 08h/06h PCI function | Same table | **Carries.** Only the `IVRS → NotDriven` row changes, to `Remapping` when the AMD driver initialised and proved its unit |
| Domain policy | Identity domain (substrate: GPU, NVMe, AHCI, virtio), fence domain (connectivity: the arena only), graphics domain (iGPU) | The same three classes, as DomainIDs | **Carries.** It belongs in a shared layer above both backends |
| Translation structure | Root table → context table → second-level page tables | Flat device table → host page tables | **New**; simpler indexing |
| Page-table entry format | SL-PTE: R bit 0, W bit 1 | PTE: PR bit 0, NextLevel 11:9, IR 61, IW 62 | **New encoder**. Frame allocation, `write_slot` / `read_slot` and the 4 KiB map walk shape carry |
| Cache invalidation | Register-based (CCMD, IOTLB registers), synchronous | Command ring + COMPLETION_WAIT | **New**: a ring producer with a bounded completion wait |
| Fault reporting | Fault recording registers, drained with `MAX_FAULTS_PER_DRAIN` | Event log ring, head/tail, overflow bit | **New ring consumer**; **the posture carries**: bounded per call, no governance lock |
| Public API | `fence_source_id`, `identity_source_id`, `admit_audio_requester`, `fence_graphics_source_id`, `poll_faults`, `fence_bounds`, `disable`, `shutdown_plan` | Same calls; the source id is the AMD DeviceID (same bus/device/function encoding) | **Carries** as a backend-neutral interface; callers (EHCI, audio, xHCI, graphics) don't change |
| I-14(a) lock isolation | Leaf `SwitchMutex`, no governance lock on the fault path | Same | **Carries** |
| I-14(b) liveness | Bounded drain, `SPIN_MAX` on status polls | Bounded drain and a bounded completion wait | **Carries**; the completion wait is a new bounded loop |
| I-14(c2) containment | The device is in a fence domain that maps only the arena | The device's DTE points at an arena-only root | **Carries** (the same claim and test shape) |
| Kill-switch | Feature `vtd`; `disable()` clears translation | Feature `amd-vi`; off means bit-for-bit today | **Carries** the rule. A runtime disable must quiesce protected DMA first (relay 554 §8 item 3) |
| Power / shutdown | `shutdown_plan` / `shutdown_disable` (OT-90) | Same hook | **Carries** |
| Interrupt remapping | Not implemented | Not in the first driver | **Same scope**, so DMA-only claims are comparable |
| ATS / IOTLB, PASID, PPR, guest modes | Not used | Not used: ATS off, no PPR, no guest translation | **Same scope** |

**Recommendation.**
- **The seam.** Before any AMD code, split `iommu/mod.rs` into:
  - a backend-neutral layer: domains, the policy calls, discriminator atomics, the isolation-state hand-off;
  - a VT-d backend.

  That refactor is behaviour-preserving for VT-d, and it is its own slice (S1 in section 6). The AMD backend then
  implements the same small interface: init, point a requester at a domain, invalidate, drain faults, disable.
- **About half the VT-d driver by line count** is policy and discipline that carries. The other half is
  hardware-format code that does not.

## 3. Trap list, mined from prior art, each with its discriminator

Linux, Xen and QEMU were read for principle only (GPL); FreeBSD (BSD-2-Clause) and OpenBSD (ISC) were read the
same way. The trap families are from the research §4 as corrected by relay 554 §2; T-1, T-9, T-10 and T-15 are
new here.

| # | Trap | Why it happens (source) | Discriminator (what we log or check) |
|---|---|---|---|
| T-1 | **QEMU translates nothing unless asked.** On 10.2.3 `amd-iommu` has `dma-remap` **default off** and `pt` default on, so emulated devices bypass translation: a "contained" result proves nothing | [Q] `-device amd-iommu,help` on 10.2.3: `dma-remap … (default: off)`; 8.2.2 has no such option | The scenario passes `amd-iommu,dma-remap=on,intremap=off` and includes a **positive control**: an out-of-arena DMA that must fault with code 02h. No fault means the gate fails, not passes |
| T-2 | **Zeroed DTE = open door.** V=0 forwards untranslated DMA | [S Table 8] | Host KAT: every allocated DTE is blocked at init. A scenario probes an unlisted DeviceID and requires a fault |
| T-3 | **No IVRS although the silicon has an IOMMU.** Consumer firmware often hides it, or exposes it only behind a setup option | Linux `amd_iommu_detect` paths (research §4.1 A1–A3) | The boot line already prints `dma: isolation=… ivrs=… iommu_pci=…`. "PCI function 08h/06h present, IVRS absent" is reported as `NotDriven`, never `NoIommu` (the existing decision table) |
| T-4 | **Checksum or length wrong; a zero-length entry loops the parser** | Linux checks the checksum; research A2 | Strict bounds: every entry must advance; reject on checksum, which maps to the existing `Unreadable` state (refuse, per the 2026-12-05 storage rule) |
| T-5 | **Device not listed in any IVHD** (firmware omission), or listed under an **alias** the device actually uses on the wire | Research B1/B2; relay 554 B1/B2 | Admission works per alias group. A device whose requester ID isn't covered is refused, with `amdvi: <bdf> not covered by IVRS - DMA not admitted` |
| T-6 | **IOAPIC/HPET special entries missing or wrong** | Linux logs "IOAPIC not in IVRS" and disables interrupt remapping (relay 554 B4) | DMA-only first driver: N/A. The IR rung checks every MADT IOAPIC against a 48h entry and refuses IR on a mismatch |
| T-7 | **Firmware left the IOMMU enabled** (warm handoff, kexec, some boot paths) | Linux detects it (relay 554 C) | Read Control bit 0 and Status first. If enabled: log it, quiesce, take over without opening a window. QEMU can't produce it by default, so it needs a mock register backend (relay 554) |
| T-8 | **Exclusion range left on.** ExEn/Allow let listed devices bypass translation for a range | [S 0020h]; QEMU ignores exclusion (relay 554 §4) | Read and log exclusion base/limit. Clear them, unless an IVMD exclusion is justified and recorded. A silicon test requires a fault inside the old range |
| T-9 | **Table writes not visible to the IOMMU** (non-coherent unit: IVHD/Control Coherent bit clear) | [F] `AMDIOMMU_CTRL_COHERENT`; VT-d's `coherent` flag in `write_slot` is the same class | Carry VT-d's `coherent` handling: flush the cache line after each table write when not coherent. KAT on the flag decision |
| T-10 | **Reserved control bits set from a newer spec** (44:43 interrupt-remap mode; GCR3TRPMode) | [S] 3.06 reserves them, [F] defines them | Control-register writes go through a mask built from EFR/EFR2 support bits. A KAT checks that a 3.06-only unit gets those bits zero |
| T-11 | **Command queue stalls**: illegal command, or a completion wait that never completes | Linux queue/wait/reset (research §4.4 D1–D3) | Bounded completion wait. On timeout: log `CmdBufRun` (Status bit 4) and the head/tail, mark the unit failed, **refuse new admissions** (fail closed). Never re-enable silently |
| T-12 | **Event log overflow hides faults** | [S §2.5]; relay 554 corrects that it does not stop translation | Drain on a budget. Count the overflow bit, report the count in the summary, and restart the log per the spec |
| T-13 | **Status interrupt bit must be cleared and re-read** (erratum ERBT1312, family 15h) | Linux `iommu.c` (relay 554 correction: it is the status bit, not the tail pointer) | Polled first driver: clear then re-read Status. The KAT covers the sequence |
| T-14 | **Stoney Ridge / SME / board quirks**: Linux refuses or patches specific platforms (1002:98e4 scan; SME microcode; DMI IVRS overrides) | Relay 554 A4/A5, quirks.c | Our driver keeps a refusal list keyed on raw IDs. Each entry cites its source and logs `amdvi: refused (<reason>)`. No override is applied silently |
| T-15 | **CMPXCHG16B needed for 128-bit IRTE/DTE atomic updates** | Linux requires CX16 (relay 554 A7: CPUID leaf 1 **ECX bit 13**) | Not needed while we write a DTE only while its device is quiesced and the entry blocked. Check it before the 128-bit IRTE rung |
| T-16 | **The device keeps DMAing to an old mapping after revocation** (cached translation) | [S §2.4.2]: invalidating a DTE does not flush translations | Revoke = DTE change, INVALIDATE_IOMMU_PAGES for the domain, then COMPLETION_WAIT; then a DMA to the old page must fault. A missing-invalidate negative test needs a deterministic cache model, not silicon (relay 554 §7) |

## 4. What QEMU can emulate, and what needs real hardware

**What QEMU gives us:**
- `-device amd-iommu` on q35, with an IVRS (10h and 11h blocks, an IOAPIC special entry) synthesised by QEMU.
  The tree already uses it: `dma_isolation_ivrs` and `audio_hda_amd_iommu` pass `amd-iommu,intremap=off`
  (`tools/xtask/src/main.rs:18788`), but only to test the "present, not driven" state.
- With `dma-remap=on` (QEMU 10.2.3, the CI version; T-1), DMA from emulated PCI devices goes through the device
  table and the host page walk.
- Commands 01h–08h are decoded, and they complete synchronously.
- Event records with codes 01h–06h.
- Basic IRTE interrupt remapping.

That is enough for:
- a real-DMA containment scenario in the ADR-050 Stage-A shape: an emulated device DMAs into the arena and succeeds,
  out of it and faults;
- revocation;
- event-log draining.

**What QEMU does not model** (relay 554 §4, against QEMU at `1774f2209b91`):
- exclusion ranges (T-8);
- command-error halts, and real completion latency (T-11);
- a pre-enabled handoff (T-7; a mock register backend covers it);
- attribution: fault records carry only devfn, not the bus byte, so a nonzero-bus device reports the wrong DeviceID;
- DomainID/PASID in events;
- no check of the interrupt index against IntTabLen;
- HE and PC features, which are not advertised;
- ATS/IOTLB behaviour;
- silicon errata (T-13, T-14);
- firmware IVRS faults (T-3 to T-6, beyond what a hand-built table in a host test covers).

**What needs real hardware:**
- acceptance of DMA containment on silicon (in-arena works, out-of-arena faults, canary bytes unchanged);
- real topology and aliases;
- the firmware's own IVRS;
- warm handoff;
- the event log on real faults;
- interrupt-remapping delivery.

It needs an AMD machine **whose firmware publishes IVRS**. The G50-45 is not one (section 5). Backlog B-4 names a
candidate; buying one is J.c.'s decision, not this note's.

## 5. The Lenovo G50-45 (80E3): does it have an IOMMU?

**The firmware exposes none.**
- The bring-up note (`docs/THINK-2026-12-04-lenovo-80e3-bringup.md` §1.2 and §1.7, from 213 Linux probe logs)
  records **no IVRS table in any log**, and **no IOMMU PCI function** (1022:1567) on any probe. It also has no DMAR.
- `pci.ids` names 1022:1567 "Mullins IOMMU", next to this machine's root complex 1022:1566 (Family 16h Models
  30h–3Fh). So AMD made an IOMMU for this platform family. Whether this unit's silicon has one fused off, or only
  hidden by the firmware, can't be told from software that sees neither the table nor the function. Either way
  there is nothing for a driver to bind.

**What the rules mean for it** (CLAUDE.md I-14, J.c. 2026-12-04 and 2026-12-05):
- The machine is **`no-iommu`**: no DMAR and no IVRS, decided from the firmware tables, not from a build flag.
  Drivers run their DMA under **I-14(c1) alone**: the fenced arena, below 4 GiB for EHCI since #258.
- The OS says so once, plainly: "this machine can't isolate devices from memory".
- The full I-14 guarantee is **not** claimed on it.
- **An AMD-Vi driver changes nothing on this machine.** B-4 is for AMD machines that publish IVRS (many Ryzen-era
  machines; the research's §4.1 notes that consumer firmware often hides it behind a setup option, a summary-level
  claim not checked here), not for the G50-45.
- If a firmware update or another unit ever exposed IVRS or the 1567 function, the state would become
  `iommu-not-driven`. Today that also means the fenced arena with the notice. Once an AMD-Vi driver lands it would
  mean `remapping`, but only per device, after the unit is proven (section 1.9 step 6). The rule's own text says it
  is revisited when the AMD-Vi work lands.

**One remaining risk on this machine, small but real:** an IOMMU that the firmware left **enabled** but did not
describe. Every device's DMA would then fault or be translated through tables we never set up, and that would show
up as broken devices, not as a security gap. Nothing in 213 logs suggests it. If it ever happened, the discriminator
is that USB and AHCI DMA fail while their registers read sanely.

## 6. Slice plan: a dependency chain, with gate cost and cycles

**Units.**
- **Depth:** the longest chain of prerequisites.
- **Gate:** what each slice's merge needs under the tiered gate (CLAUDE.md, OT-58). "Quick" is the per-PR smoke tier
  plus the slice's own scenarios. "Full-alone" is all eight shards on the PR, for changes that touch
  `scripts/`/harness/xtask beyond scenarios or the SMP core.
- **Cycles:** estimated build→gate→diagnose loops, from the VT-d precedent: 9/9 host oracles, three conclusive QEMU
  iterations, then one silicon pass (ADR-050). **These are estimates, not measurements.**
- **Policy consults:** every kernel slice gets the AAG. Slices touching the interrupt path consult the concurrency
  pitfall bank. The AMD-Vi driver is a device driver, so its dispatch carries a trap-mining section (this note's §3).

```
S0 ──► S2 ──► S3 ──► S4 ──► S5 (silicon) ──► S6 (IR) ──► S7 (hardening)
S1 ──┘
```

| Slice | What | Depends on | Depth | Gate | Cycles (est.) | Done when |
|---|---|---|---|---|---|---|
| **S0** | Host-only: `amdvi_logic.rs` + KATs: IVRS parser (strict bounds, all IVHD formats, device entries, aliases, ranges, specials, IVMD), DTE / PTE / command / event encoders and decoders, the byte bank from relay 554 §8 item 1 | none | 1 | Host push-CI only | 1–2 | Every fixture byte matches a hand-laid oracle from [S]/[F]/[A], not from the encoder |
| **S1** | The seam: split `iommu/mod.rs` into a backend-neutral policy layer and the VT-d backend, **behaviour-preserving** | none | 1 | Full tier (kernel; VT-d scenarios unchanged) | 1–2 | The VT-d scenarios pass unchanged. With `vtd` off, the product kernel is byte-identical (the #258 method: `.text`/`.rodata`/ELF digests) |
| **S2** | AMD-Vi backend, DMA only: discovery (§1.9 steps 1–5), every DTE blocked, one arena domain, admission of one test device. Feature `amd-vi`, off means bit-for-bit | S0, S1 | 2 | Quick + new scenarios, QEMU `amd-iommu,dma-remap=on` | 2–4 | Scenario: in-arena DMA works with bytes compared, out-of-arena DMA faults with 02h and the right DeviceID (bus 0, given the QEMU bus-byte gap), the canary is unchanged, an unlisted DeviceID faults (T-2). A positive control proves translation is on (T-1) |
| **S3** | Event-log consumer and the failure policy: bounded drain, overflow count, completion-wait timeout ⇒ unit failed ⇒ admissions refused; revocation (T-16); exclusion cleared (T-8); pre-enabled handoff via a mock register backend (T-7) | S2 | 3 | Quick + scenarios, plus host fault-injection | 2–3 | Revoke-then-DMA faults; a forced timeout refuses new admissions; a fault storm stays within the drain budget while a governance sentinel keeps progressing |
| **S4** | Integration: `dma_isolation_logic` maps "IVRS + AMD unit proven" to `Remapping`, per device; EHCI, xHCI, audio and graphics admit through the neutral API; the boot and Settings notice text changes only for proven devices | S3 | 4 | Quick; full if the admit order touches USB init | 1–2 | `dma_isolation_ivrs` with the driver built shows `remapping` for an admitted device and `iommu-not-driven` without the feature. The no-IOMMU and VT-d scenarios are unchanged |
| **S5** | **Silicon acceptance** on an AMD machine whose firmware publishes IVRS (not the G50-45). Blind-hardware dispatch with its failure-mode and discriminator bank seeded from §3 | S4, and a machine | 5 | Bare-metal run(s) | 2–5 (unknown depth: first contact with real IVRS) | In-arena DMA works, out-of-arena faults with code, address and requester ID; the governance sentinel holds; unrelated devices keep working. This is the acceptance bar; the code merged at S2–S4 under the merge bar |
| **S6** | Interrupt remapping, basic 32-bit IRTE: IOAPIC/HPET specials checked against MADT (T-6); CX16 check before 128-bit formats (T-15) | S5 (for a silicon claim); S2 for QEMU work | 6 | Quick + scenarios with an observable delivered / not-delivered control; pitfall-bank consult (interrupt path) | 2–4 | An allowed MSI is delivered with the right vector; a blocked one is not, and the counters show it |
| **S7** | Hardening: several units and segments, F0h HID devices, IVMD unity/exclusion policy, the quirk refusal list (T-14), resume/reset | S5 | 6 | Quick per piece | 1 per piece | Each trap's discriminator fires in a host or QEMU test, or is marked N/A with the gate that would cover it |

**What runs in parallel:**
- S0 and S1 have no dependency on each other.
- After S2, S6's QEMU work can proceed alongside S3/S4, but its silicon claim waits on S5.

**Critical path and gate cost.**
- The chain to a QEMU-proven DMA-only driver is S0/S1 → S2 → S3 → S4: depth 4. It takes one full tier (S1) and
  three quick tiers with new scenarios, about **6–11 build→gate cycles** in all (estimate).
- **The acceptance claim (S5) waits on hardware we don't have.** Nothing about the G50-45 shortens it.

**Risk ranking:**
1. S5 is the unknown-depth rung: first contact with a real IVRS, and the T-3 to T-6 family lives there.
2. S2 carries the trap that would make every later result meaningless (T-1, translation silently off in QEMU), so
   its positive control is not optional.

## 7. Open items for the PM

- **Machine.** No AMD machine with IVRS is on hand. S0–S4 can be built and proven in QEMU without one; S5 cannot.
  Choosing and buying one is J.c.'s decision (B-4 names a candidate).
- **Spec revision.** 3.06 is the newest copy anyone here has read. A newer revision is rumoured (research §1.1),
  but nobody has a copy. S0's byte bank should note which values are 3.06-only, so T-10 stays honest.
- **This session could not re-read the spec PDF**: the archive host is refused here. Every [S] value is relay
  554's raw reading. The values a first driver actually uses were cross-checked against FreeBSD's and ACPICA's raw
  headers [F]/[A], and they agree. Where only one source had a value, the note marks it.
