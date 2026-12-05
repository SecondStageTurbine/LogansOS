<!-- SPDX-License-Identifier: CC-BY-4.0 -->

# RESEARCH - AMD IOMMU (AMD-Vi): the specification, the containment path, and the traps

**Date:** 2026-12-05. **Dispatch:** relay 509 (`Plans/DISPATCH-2026-12-05-relay-509-amd-vi-research.md`), research only, no code. **Branch:** `prometheus/amd-vi-research`.
**Status:** section 1 of 8 delivered in this commit; sections 2-8 follow.

## 0. Method and evidence marking

Every claim below carries one of three marks, per the dispatch rule:

- **[S]** - read verbatim in a primary source during this dispatch. The specification is
  cited by its durable keys (table number, section number, page). Linux, QEMU, and Xen are
  cited as `path:line` in pinned clones (commit SHAs below); a git clone is durable, and the
  citation resolves against that commit.
- **[SM]** - summary or indirect evidence: a claim reconstructed from a secondary
  description, a partial read, or a cross-check that did not re-verify every byte. Treated
  as working knowledge and flagged for confirmation.
- **[U]** - unverified: asserted by at least one source we could not independently confirm,
  or simply not established. Listed as an open item where it appears.

Primary sources, all pinned:

- AMD IOMMU Specification, publication **48882**, revision **3.06-PUB**, **Apr 2021**,
  299 pages, footed "[AMD Public Use]" on every page. amd.com is unreachable from this
  network, so the PDF was retrieved from the Internet Archive snapshot `20220326040253` of
  `https://www.amd.com/system/files/TechDocs/48882_IOMMU.pdf`; local copy
  `amd_iommu_48882_2022.pdf` (2,854,275 bytes). The text layer was extracted with pypdf
  into working files for reading; those working files are temporary and not durable, so the
  body cites the specification by table, section, and page instead. A reader holding the
  same PDF can resolve every citation by those keys.
- Linux `drivers/iommu/amd/`, shallow clone pinned at `2076c0591c1f`
  (`init.c`, `iommu.c`, `quirks.c`, `amd_iommu_types.h`, `amd_iommu.h`).
- QEMU, shallow clone pinned at `1774f2209b91`
  (`hw/i386/amd_iommu.c`, `hw/i386/amd_iommu.h`, `hw/i386/x86-iommu.c`,
  `hw/i386/acpi-build.c`, `hw/i386/pc_q35.c`).
- Xen, shallow clone pinned at `7865b576a705` (`xen/drivers/passthrough/amd/`).
- This repository: `CLAUDE.md` (invariant I-14), `docs/ADR-045-phase-7.5-fenced-dma-arena.md`,
  `docs/ADR-050-phase-7.5-vtd-iommu.md`, `kernel/src/drivers/iommu/`.

Sources too large to read whole (the 299-page specification; the Linux and QEMU trees) were
read in the parts needed for each claim; each subsection names what it read. No code was
written and no dependency changed (dispatch rule). This document carries no names, personal
details, or model identifiers (dispatch rule); the human is referred to as "the operator".

---

## 1. The specification and the AMD-Vi programming surface

### 1.1 The document and its publication

The architecture is defined by a single public document: **AMD I/O Virtualization Technology
(IOMMU) Specification**, publication number **48882**, revision **3.06-PUB**, dated **April
2021**, 299 pages, marked "[AMD Public Use]" in the footer of every page [S: spec footer,
e.g. p62]. This is the public release of what AMD calls **AMD-Vi** and what Linux, QEMU, and
Xen call the **amd-iommu** / **AMD IOMMU** device. It covers, in the sections this document
leans on: the IVRS ACPI table (section 5), the MMIO register block and PCI capability
(section 3.4), the device table and device table entry (section 2.2), host and guest page
tables (sections 2.2.3 and 2.2.6), interrupt remapping (section 2.2.5), the command buffer
(section 2.4), and the event log (section 2.5) [S: spec table of contents].

Publication and currency:

- amd.com does not resolve from this network, so the copy used here came from the Internet
  Archive snapshot `20220326040253` of the canonical URL
  `https://www.amd.com/system/files/TechDocs/48882_IOMMU.pdf` [S: Common Crawl CDX index for
  that URL]. The snapshot serves revision 3.06.
- **[U]** The README of the Rust crate `iommu-rs` (`sergeyvolkovich/iommu-rs`) claims the
  current specification is "48882-PUB, rev. 3.11 (Apr 2026)". The CDX index shows no
  revision newer than 3.06 for this URL, and no newer PDF could be fetched. Every citation
  in this document is therefore to **revision 3.06**. Where a pinned implementation uses a
  field that revision 3.06 marks reserved, the divergence is recorded in 1.12 and flagged
  "[U] - possibly added after 3.06". This matters for the trap bank (section 4): a field
  that is reserved in 3.06 but live in Linux/QEMU is exactly the kind of thing a from-the-
  spec driver would get wrong.

### 1.2 The IVRS table, top level

The **IVRS** ("I/O Virtualization Reporting Structure") is the ACPI table that enumerates
the IOMMUs and the devices each one controls. It is the entry point for everything: an OS
that cannot parse IVRS cannot find the IOMMU, cannot learn its MMIO base, and cannot know
which DeviceIDs it serves. Spec section 5, p275.

Top-level layout (Table 83, section 5, p276) [S: Table 83]. There is **no padding**; the
list of IOMMU descriptor blocks (IVDBs) begins at offset 48:

| Offset | Size | Field |
|--------|------|-------|
| 0x00 | 4 | Signature, ASCII "IVRS" |
| 0x04 | 4 | Length, bytes including the header (little-endian) |
| 0x08 | 1 | Revision (Table 84) |
| 0x09 | 1 | Checksum: all bytes of the table sum to 0 modulo 256 |
| 0x0A | 6 | OEM ID |
| 0x10 | 8 | OEM Table ID |
| 0x18 | 4 | OEM Revision |
| 0x1C | 4 | Creator ID |
| 0x20 | 4 | Creator Revision |
| 0x24 | 4 | IVInfo (Table 85, see 1.3) |
| 0x28 | 8 | Reserved |
| 0x30 | ... | IVDB list: IVHD blocks, each optionally followed by an IVMD block |

Revision semantics (Table 84, p277) [S: Table 84]:

- **01h "Fixed"** - pre-assigned DeviceIDs only; IVHD blocks of type 10h or 11h; all IVMD
  block types permitted.
- **02h "Mixed"** - pre-assigned DeviceIDs and ACPI HID naming; all IVHD and IVMD types
  permitted.
- **03h-FFh** - reserved.
- Note (p277): "The IVRS Revision field is not related to the revision level of the IOMMU
  hardware implementation." So a 01h table can describe current silicon; the revision field
  describes the *table format*, not the chip.

DMA-remap obligation (p278) [S: section 5 prose]: if IVInfo bit 1 (DMA-remap support, see
1.3) is set, the platform must declare **every** ACPI-enumerated device instance with a
Type F0h entry carrying a string-type Unique ID, and other IVHD ACPI-entry declarations are
not permitted (range and entry declarations for PCI devices in other segments remain
permitted). The QEMU model does **not** set IVInfo bit 1 (see 1.3 and 1.12), so this
obligation is not exercised by QEMU's synthesized table.

**Hand-laid example - a minimal but valid IVRS.** 76 bytes (0x4C): one IOMMU (example
DeviceID `0002h`, example MMIO base `FED7_0000h`), one Type 01h "ALL" device entry. Every
byte is derived from the layouts above and the QEMU synthesis path (1.12); the DeviceID and
base are illustrative, not any real machine.

```
;  Offset  Bytes                    Field
;  ------  -----------------------  -------------------------------------
;  0x00    49 56 52 53              Signature "IVRS"
;  0x04    4C 00 00 00              Length = 76 (0x4C), little-endian
;  0x08    01                       Revision = 01h ("Fixed")
;  0x09    CE                       Checksum (derivation below)
;  0x0A    43 4F 4E 54 4F 53 4F     OEM ID "CONTOSO"
;  0x10    49 56 52 53 44 45 4D 4F  OEM Table ID "IVRSDEMO"
;  0x18    01 00 00 00              OEM Revision = 1
;  0x1C    4C 4F 47 41              Creator ID "LOGA"
;  0x20    01 00 00 00              Creator Revision = 1
;  0x24    41 34 20 00              IVInfo = 0020_3441h (see 1.3)
;  0x28    00 00 00 00 00 00 00 00  Reserved
;  ------  IVHD Type 10h block (28 bytes, 0x30..0x4B)  ------------------
;  0x30    10                       Type = 10h
;  0x31    51                       Flags = 0x51 (HtTunEn|IotlbSup|PreFSup)
;  0x32    1C 00                    Length = 28 (0x1C), from Type, incl. entry
;  0x34    02 00                    IOMMU DeviceID = 0002h (example)
;  0x36    00 00                    Capability Offset = 0
;  0x38    00 00 D7 FE 00 00 00 00  MMIO base = FED7_0000h (example)
;  0x40    00 00                    PCI Segment Group = 0
;  0x42    00 00                    IOMMU Info = 0
;  0x44    64 00 00 A0              IOMMU Feature Reporting = A000_0064h
;  0x48    01 00 00 00              Device entry: Type 01h (ALL), DTE setting 00h
```

Checksum derivation (the field at 0x09 is excluded from the sum, then chosen so the whole
table sums to 0 mod 256) [S: arithmetic verified against the byte layout above]:

```
  "IVRS"                  324
  Length (0x4C)            76
  Revision                   1
  OEM ID "CONTOSO"        549
  OEM Table ID "IVRSDEMO" 617
  OEM Revision               1
  Creator ID "LOGA"       291
  Creator Revision           1
  IVInfo 0020_3441h       149
  Reserved                   0
  IVHD block (28 bytes)   857
  ---------------------- ----
  Total (excl. checksum)  2866

  2866 mod 256 = 50;  checksum = 256 - 50 = 206 = 0CEh.
  Check: 2866 + 206 = 3072 = 12 x 256, so the full table sums to 0 mod 256.
```

Structural cross-checks: `0x30 + 0x1C = 0x4C`, the stated Length; the IVHD's Length field
(28) is measured from its Type byte and includes the device entry [S: Table 88]. QEMU
synthesizes this same table at boot (`hw/i386/acpi-build.c:1883`, `build_amd_iommu`): the
ACPI header is written by `acpi_table_begin()`, so IVInfo lands at 36-39 and the IVHD list
starts at 48, matching the layout above [S: `acpi-build.c:1883`+; the comment at
`acpi-build.c:1748` cites spec v2.62 section 5.2].

### 1.3 IVInfo - the four bytes that gate everything

IVInfo is the 4-byte field at IVRS offset 36-39 (Table 85, spec p277). It carries the
global capability flags and the address-width encodings. Bit layout (Table 85)
[S: Table 85]:

| Bits | Field | Meaning |
|------|-------|---------|
| 31:23 | Reserved | must be 0 |
| 22 | HtAtsResv | host ATS reserved |
| 21:15 | VAsize | virtual-address width (raw bits) |
| 14:8 | PAsize | physical-address width (raw bits) |
| 7:5 | GVAsize | guest virtual-address width (**encoding**, not raw) |
| 4:2 | Reserved | must be 0 |
| 1 | DMA-remap support | 1 => platform must declare every ACPI device with a Type F0h entry (1.2) |
| 0 | EFRSup | 1 => the Extended Feature Reporting (EFR) image in IVHD blocks is valid |

VAsize and PAsize are raw bit widths; GVAsize is an *encoding* whose table lives at PCI
capability offset 10h (Misc Info 0, spec p195). **[U]** That encoding table (Misc Info 0)
was not extracted in this dispatch, so the GVAsize encoding value below is taken from the
QEMU model rather than the spec table: QEMU defines `AMDVI_GVA_SIZE_48 = 2`, so encoding
`010b` means 48-bit guest VAs.

**Decomposition of QEMU's IVInfo = 0020_3441h** (little-endian bytes `41 34 20 00`,
synthesized in `acpi-build.c`) [S: `acpi-build.c` IVInfo synthesis; arithmetic re-verified]:

- bit 0 EFRSup = 1 (the EFR image in IVHD blocks is valid)
- bit 1 DMA-remap support = **0** (so the Type F0h obligation of 1.2 is *not* in force)
- bits [7:5] GVAsize = `010b` = 2 => 48-bit guest VA (QEMU `AMDVI_GVA_SIZE_48`)
- bits [14:8] PAsize = 52 => 52-bit physical addresses
- bits [21:15] VAsize = 64 => 64-bit virtual addresses (64 << 15 = 0x20_0000)
- bits [22] and [31:23] = 0

The DMA-remap bit being clear in QEMU is itself notable: QEMU synthesizes an IVRS that does
*not* assert the platform-wide DMA-remap obligation, consistent with QEMU treating the
IOMMU as an optional accelerator rather than a mandatory containment boundary. Recorded for
section 5.

### 1.4 IVHD blocks - one per IOMMU

Each IOMMU is described by one **IVHD** (I/O Virtualization Hardware Definition) block,
listed in the IVDB area from IVRS offset 48. Three formats exist; the format is the block's
Type byte [S: spec section 5.2, Tables 86-97]:

- **Type 10h** - fixed length, pre-assigned DeviceIDs. Header is 24 bytes; device entries
  follow at +24.
- **Type 11h** and **Type 40h** - variable length, support ACPI HID naming. Header is 40
  bytes; device entries follow at +40. They add an IOMMU Attributes field and two EFR-image
  fields over the 10h header.

Linux accepts up to and including Type 40h (`ACPI_IVHD_TYPE_MAX_SUPPORTED 0x40`,
`init.c:45`) [S: `init.c:45`].

**Generic header (Table 86)** [S: Table 86]:

| Offset | Size | Field |
|--------|------|-------|
| +0 | 1 | Type (10h / 11h / 40h) |
| +1 | 1 | Flags (Table 89 for 10h) |
| +2 | 2 | Length, bytes from the Type field, **including** device entries |
| +4 | ... | type-specific (below) |

**Type 10h layout (Tables 87/88)** [S: Tables 87/88]:

| Offset | Size | Field |
|--------|------|-------|
| +4 | 2 | IOMMU DeviceID |
| +6 | 2 | Capability Offset (needed if the function has multiple IOMMU capabilities) |
| +8 | 8 | IOMMU MMIO base address |
| +16 | 2 | PCI Segment Group |
| +18 | 2 | IOMMU Info (Table 90) |
| +20 | 4 | IOMMU Feature Reporting (Table 91) |
| +24 | ... | device entries (1.5) |

Flags (Table 89) [S: Table 89]: bit 7 PPRSup, 6 PreFSup, 5 Coherent, 4 IotlbSup, 3 Isoc,
2 ResPassPW, 1 PassPW, 0 HtTunEn.

IOMMU Info (Table 90) [S: Table 90]: UnitID [12:8], MSInum [4:0].

IOMMU Feature Reporting (Table 91) [S: Table 91]: HATS [31:30], GATS [29:28], MsiNumPPR
[27:23], PNBanks [22:17], PNCounters [16:13], PASmax [12:8], HESup [7], GASup [6], IASup
[5], GLXSup [4:3], GTSup [2], NXSup [1], XTSup [0]. All fields are reserved if
IVInfo[EFRSup] = 0.

**Type 11h / 40h layout (Tables 92-97)** - shared 40-byte header [S: Tables 92-97]:

| Offset | Size | Field |
|--------|------|-------|
| +0 | 1 | Type (11h / 40h) |
| +1 | 1 | Flags |
| +2 | 2 | Length (incl. entries) |
| +4 | 2 | IOMMU DeviceID |
| +6 | 2 | Capability Offset |
| +8 | 8 | IOMMU MMIO base |
| +16 | 2 | PCI Segment Group |
| +18 | 2 | IOMMU Info |
| +20 | 4 | IOMMU Attributes |
| +24 | 8 | EFR image |
| +32 | 8 | EFR image 2 |
| +40 | ... | device entries |

The IOMMU Attributes field [20:23] is the subject of a spec-vs-implementation divergence
(recorded in 1.12): revision 3.06 Table 95 marks bits [12:0] reserved, but Linux reads bit 0
as "Host Address Translation disabled" (`IOMMU_IVHD_ATTR_HATDIS_SHIFT`,
`amd_iommu_types.h:392`) and QEMU writes bit 0 when DMA translation is off
(`amd_iommu.c`).

**QEMU's synthesized 10h values** (`acpi-build.c`) [S: `acpi-build.c`]:

- Flags = `0x51` = HtTunEn (bit 0) | IotlbSup (bit 4) | PreFSup (bit 6) = 1 + 16 + 64.
- IOMMU Feature Reporting = `0xA000_0064`: HATS = `10b` (2 << 30 = 0x8000_0000), GATS =
  `10b` (2 << 28 = 0x2000_0000), plus GASup (bit 6) | IASup (bit 5) | GTSup (bit 2) =
  0x40 + 0x20 + 0x04 = 0x64. Total 0xA000_0064. HATS/GATS = `10b` means 5-level page tables
  per the EFR encoding (1.7); this matches `AMDVI_DEFAULT_EXT_FEATURES` (`acpi-build.c:230`)
  which sets HATS_MODE and GATS_MODE but not XT/PPR/HE/PC.

One IVHD per IOMMU; the IOMMU and the devices it serves must share a PCI segment [S: spec
section 5.2 prose]. An IVMD block (1.6), if present, pertains to the immediately preceding
IVHD.

### 1.5 Device entries - how the IOMMU learns which devices it serves

Device entries follow the IVHD header (+24 for type 10h, +40 for 11h/40h). Each entry tells
the IOMMU how to treat a DeviceID, a range of DeviceIDs, or a special non-PCI device. Entry
length depends on the high bits of the Type byte (Table 100) [S: Table 100]:

| Type range | Entry length |
|-----------|--------------|
| 00h-3Fh | 4 bytes |
| 40h-7Fh | 8 bytes |
| 80h-FFh | variable |

Linux computes this as `0x04 << (*ivhd >> 6)` (`init.c`) [S: `init.c` entry-length calc].

**4-byte entries (Table 101)** [S: Table 101]:

| Offset | Size | Field |
|--------|------|-------|
| +0 | 1 | Type code |
| +1 | 2 | DeviceID |
| +3 | 1 | DTE setting (Table 103) |

Type codes (Table 102) [S: Table 102]:

| Code | Meaning |
|------|---------|
| 00h | reserved |
| 01h | ALL - applies to every DeviceID (DeviceID field ignored) |
| 02h | SELECT - applies to the named DeviceID |
| 03h | START OF RANGE - runs to the DeviceID of the following type-04h entry, inclusive |
| 04h | END OF RANGE (its DTE-setting byte must be 00h) |
| 05h-3Fh | reserved |

**DTE setting byte (Table 103)** [S: Table 103]. This single byte seeds pass-through fields
in the DTE (1.8), and it maps *non-positionally* - the classic from-the-spec trap:

| T103 bit | Field | DTE bit it seeds |
|----------|-------|------------------|
| 0 | INITPass | DTE[184] InitPass |
| 1 | EIntPass | DTE[185] EIntPass |
| 2 | NMIPass | DTE[186] NMIPass |
| 3 | Reserved | DTE[187] HPTMode (must stay 0) |
| 5:4 | SysMgt[1:0] | DTE[105:104] SysMgt |
| 6 | Lint0Pass | DTE[190] Lint0Pass |
| 7 | Lint1Pass | DTE[191] Lint1Pass |

SysMgt is the trap: T103 bits [5:4] seed DTE[105:104], *not* the positionally-adjacent
DTE[189:188] (IntCtl). A driver that shifts the T103 byte into the DTE at the wrong offset
silently mis-routes SMI handling or corrupts HPTMode. Recorded for section 4.

**8-byte entries (Table 104)** [S: Table 104]:

| Code | Meaning |
|------|---------|
| 40h-41h | reserved |
| 42h | ALIAS SELECT - DevIDa + DTE setting + 00h + DevIDb + 00h |
| 43h | ALIAS START OF RANGE - terminated by the closing entry, inclusive [SM] |
| 44h-45h | reserved |
| 46h | EXTENDED SELECT - DevID + DTE setting + extended DTE setting |
| 47h | EXTENDED START OF RANGE |
| 48h | SPECIAL DEVICE (Table 106) |
| 49h-7Fh | reserved |

Alias rule [S: spec section 5.2 prose]: when alias entries exist, type 01h/02h/03h entries
must *not* also cover the same peripherals - the alias and the direct entry would disagree
about the DTE.

**Extended DTE setting (Table 105)** [S: Table 105]: bit 31 AtsDisabled (1 = block ATS
requests from this device); bits [30:0] reserved / 0.

**Special devices (Table 106)** [S: Table 106]: non-PCI devices the IOMMU must still
govern.

| Code | Device | Handle field |
|------|--------|--------------|
| 00h | reserved | - |
| 01h | IOAPIC | I/O APIC ID from the ACPI MADT |
| 02h | HPET | HPET Number from the ACPI HPET table |
| 03h-FFh | reserved | - |

**ACPI HID entry (Table 107, Type F0h)** [S: Table 107]: for devices enumerated by ACPI HID
rather than PCI BDF. Layout: Type [0] = F0h, DeviceID [2:1], DTE setting [3], HID [11:4]
(8 bytes), CID [19:12] (optional), Unique ID Format [20] (0 absent / 1 integer / 2 string),
Unique ID Length [21], Unique ID [22+]. Note 4: without a Unique ID the entry is 22 bytes.
Notes 1-3: the HID is required for non-bus-enumerable devices; the CID is an optional
fallback. Linux: `IVHD_DEV_ACPI_HID 0xf0`, `add_acpi_hid_device()` (`init.c:1420`), UID
length read at offset 21 (`init.c:556`).

**Cross-implementation notes** [S: Linux `init.c`, QEMU `acpi-build.c`]:

- Linux constants: `IVHD_DEV_ALIAS 0x42`, `IVHD_DEV_ALIAS_RANGE 0x43`, `IVHD_DEV_SPECIAL
  0x48`, `IVHD_DEV_ACPI_HID 0xf0`; `add_special_device()` (`init.c:1383`),
  `IVHD_SPECIAL_IOAPIC` (`init.c:1461`), `IVHD_SPECIAL_HPET` (`init.c:1470`); the alias
  table is self-mapped at init (`init.c:739`).
- QEMU synthesizes: PCIe leaves as type 03h/04h ranges; conventional PCI bridges as 8-byte
  alias (43h) pairs; a fallback type 01h "ALL" entry (`acpi-build.c:1916`); and, when
  `intremap=on`, a special IOAPIC entry `48 00 00 00 00 A0 00 01` (`acpi-build.c:1933`).
  **[S] Discrepancy:** QEMU's special-entry handle byte is 0, whereas Table 106 says the
  IOAPIC Handle is the MADT I/O APIC ID. Recorded for sections 4 and 5.

### 1.6 IVMD - memory description blocks

IVMD (IOMMU Memory Description) is optional and pertains to the immediately preceding IVHD.
It describes physical-memory regions the IOMMU must treat specially. The IVDB area holds two
subclasses - IVHD and IVMD - and IVMD comes in three types [S: spec section 5.3]:

| Type | Meaning |
|------|---------|
| 20h | all peripherals (DeviceID ignored) |
| 21h | the specified DeviceID |
| 22h | a DeviceID range |

Layout (Table 108), fixed 32 bytes [S: Table 108]:

| Offset | Size | Field |
|--------|------|-------|
| +0 | 1 | Type (20h / 21h / 22h) |
| +1 | 1 | Flags (Table 110) |
| +2 | 2 | Length = 32 (0x20) |
| +4 | 2 | DeviceID |
| +6 | 2 | Auxiliary data |
| +8 | 8 | Reserved = 0 |
| +16 | 8 | Start address |
| +24 | 8 | Block length |

Flags (Table 110) [S: Table 110]:

| Bits | Field |
|------|-------|
| 7:4 | must be zero |
| 3 | ExclusionRange (when set, IR/IW/Unity are ignored) |
| 2 | IW - interrupt writes |
| 1 | IR - interrupt remapping |
| 0 | Unity - identity (1:1) mapping |

Semantics [S: spec section 5.3 prose]:

- IR = 0 and IW = 0 => the range must *not* be mapped, and Unity must be 0.
- Type 20h => the range is never mapped to any device.
- Non-contiguous regions => repeat the block.

This is the table-level description of exclusion / interrupt / unity regions. The *runtime*
enforcement of an exclusion range is the MMIO Exclusion Base/Limit pair (1.7); section 5
records that QEMU does not enforce it.

### 1.7 The MMIO register block

The IOMMU is a PCI function. Its capability list begins with the standard **IOMMU
capability** (header at capability offset 00h, spec p192), followed by base-address
registers, the IOMMU range, and two Misc Info registers (capability offset 10h/14h, which
hold the address-width encoding tables referenced by IVInfo - see 1.3, **[U]** not
extracted). A **vendor-specific capability** follows (offset 00h, p197) with VF
base/control registers. The full register index spans spec pp192-255 (index to registers);
the registers that matter for containment are curated below.

MMIO offsets within the IOMMU's BAR, grouped by function [S: spec section 3.4, index
pp200-255]:

| Offset | Register | Role |
|--------|----------|------|
| 0000h | Device Table Base | base + size of the device table (1.8) |
| 0008h | Command Buffer Base | base of the command buffer (1.9) |
| 0010h | Event Log Base | base of the event log (1.10) |
| 0018h | Control | enable bits, interrupt-remap mode, SNP gates |
| 0020h | Exclusion Base / Completion Store Base | dual purpose - see below |
| 0028h | Exclusion Limit / Completion Store Limit | dual purpose |
| 0030h | Extended Feature (EFR) | hardware feature image (source of Table 91) |
| 0038h | PPR Log Base | per-page-request log |
| 0040h/0048h/0050h | HW Event Upper/Lower/Status | hardware event reporting |
| 00E0h/00E8h | GVA Log Base/Tail | guest VA log |
| 00F0h/00F8h | PPR Log B / Event Log B Base | secondary logs |
| 01[00-30]h | Device Table Segment n Base | up to 8 device-table segments (Table 13) |
| 0158h-0164h | MSI capability / addr / data | the IOMMU's own MSI |
| 0190h | vIOMMU Status | nested / vIOMMU |
| 01A0h | Extended Feature 2 | additional features |
| 2000h/2008h | Command Buffer Head/Tail | command-queue pointers (1.9) |
| 2010h/2018h | Event Log Head/Tail | event-queue pointers (1.10) |
| 2020h | IOMMU Status | overflow / fault status |
| 2030h-2090h | PPR/GVA/PPR-B/Event-B Head/Tail, overflow indicators | secondary queue pointers |
| 4000h-4018h | Counter Configuration / Bank-Lock | performance counters |
| [40-7F][0-F]00h/08h | Counter Registers | per-counter values |

**Device Table Base Address Register (0000h)** [S: spec p200]:

| Bits | Field | Meaning |
|------|-------|---------|
| 51:12 | DevTabBase | 4-KiB-aligned base of the first-level device table (RW, reset 0) |
| 11:9 | Reserved | - |
| 8:0 | Size | n; table size is (n+1) * 4 KiB. 0 => 4 KiB; 1FFh => 2 MiB max (64K entries x 32 B) |

The device table is an array of 256-bit (32-byte) entries indexed by DeviceID (1.8). Up to
eight *segments* of device table can live at 0100h, 0108h, ..., 0130h, selected by
Control[DevTblSegEn] (Table 13) [S: Table 13].

**Control Register (0018h)** - the enable and mode heart. The spec defines fields across
[63:0]; the containment-relevant bit positions are authoritatively enumerated by Linux
(`amd_iommu_types.h:158-185`) [S: `amd_iommu_types.h:158`]:

| Bit | Linux name | Function |
|-----|-----------|----------|
| 0 | CONTROL_IOMMU_EN | IOMMU enable |
| 1 | CONTROL_HT_TUN_EN | host-translation tunneling |
| 2 | CONTROL_EVT_LOG_EN | event-log enable |
| 3 | CONTROL_EVT_INT_EN | event-interrupt enable |
| 4 | CONTROL_COMWAIT_EN | completion-wait-interrupt enable |
| 5 | CONTROL_INV_TIMEOUT | invalidate timeout |
| 8 | CONTROL_PASSPW_EN | pass-through password |
| 9 | CONTROL_RESPASSPW_EN | response pass-through password |
| 10 | CONTROL_COHERENT_EN | coherent |
| 11 | CONTROL_ISOC_EN | isochronous |
| 12 | CONTROL_CMDBUF_EN | command-buffer enable |
| 13 | CONTROL_PPRLOG_EN | PPR-log enable |
| 14 | CONTROL_PPRINT_EN | PPR-interrupt enable |
| 15 | CONTROL_PPR_EN | PPR enable |
| 16 | CONTROL_GT_EN | guest-translation enable |
| 17 | CONTROL_GA_EN | guest-APIC enable |
| 25 | CONTROL_GAM_EN | guest-APIC mode |
| 28 | CONTROL_GALOG_EN | GA-log enable |
| 29 | CONTROL_GAINT_EN | GA-interrupt enable |
| 43 | CONTROL_NUM_INT_REMAP_MODE | interrupt-remap mode (mask 0x03; _2K = 0x01) |
| 45 | CONTROL_EPH_EN | extended-PPR enable |
| 50 | CONTROL_XT_EN | XT (extended) enable |
| 51 | CONTROL_INTCAPXT_EN | interrupt-capability XT enable |
| 58 | CONTROL_GCR3TRPMODE | GCR3-TRP mode |
| 59 | CONTROL_IRTCACHEDIS | IRTE-cache disable (allows in-memory IRTE edits without INVALIDATE_INTERRUPT_TABLE) |
| 61 | CONTROL_SNPAVIC_EN | SNP-AVIC enable |

Spec upper fields not in the Linux table [S: spec p203]: [63:61] SNPAVICEn, [59]
IRTCacheDis, [55:54] GAUpdateDis, [53] vIommuEn, [52] vCmdEn, [51] IntCapXTEn, [50] XTEn,
[48] GDUpdateDis, [47:46] HADUpdate, [45] EPHEn. **[U]** The exact widths of the spec
fields between Control bit 31 and bit 24 (SmiFLogEn, GAEn) were not pinned; the Linux bit
numbers above are used as authoritative for containment.

**Extended Feature Register (0030h, EFR)** - the hardware feature image that
IVInfo[EFRSup] declares valid [S: spec p210]:

| Bits | Field | Meaning |
|------|-------|---------|
| 25:24 | DualPprLogSup | 00b none, 01b dual w/o autoswap, 10b dual autoswap, 11b reserved |
| 23:21 | GAMSup | 000b interrupt remapping only, 001b guest virtual APIC, rest reserved |
| 20:18 | SmiFRC | SMI-filter count (000b=1 ... 011b=8, 100b=16) |
| 17:16 | SmiFSup | 00b always pass-through, 01b filtered under Control[SmiFEn] |
| 15:14 | GLXSup | guest-CR3 level support |
| 13:12 | GATS | guest address-table size (00b=4 levels, 01b=5, 10b=6, 11b reserved) |
| 11:10 | HATS | host address-table size (00b=4, 01b=5, 10b=6, 11b reserved) |
| 9 | PCSup | performance-counter support |
| 8 | HESup | hardware-event support |
| 7 | GASup | guest-APIC support (enables via Control[GAEn]) |
| 6 | IASup | invalidate-all support (0 = INVALIDATE_IOMMU_ALL causes an error) |
| 5:0 | (further) | GTSup / EPHSup / HDSup / GIoSup / AttrFWSup - exact bit positions **[U]** |

HATS/GATS set the implementation limit on DTE[Mode] and on the page-table "Next Level"
field (spec p211). QEMU's `AMDVI_HATS_MODE (2<<10)` and `AMDVI_GATS_MODE (2<<12)` confirm
the bit positions [S: `amd_iommu.h`].

**Exclusion / Completion Store (0020h / 0028h)** - dual purpose, and a trap [S: spec
p208-209]:

- 0020h [51:12] Exclusion Base (4-KiB-aligned); [1] Allow (1 = all accesses to the exclusion
  range are forwarded *untranslated*); [0] ExEn (exclusion enable).
- **When the system is SNP-enabled, 0020h is locked and repurposed as the Completion Store
  base address.** Both Allow and ExEn "must be set to 0 prior to and after making the system
  SNP-enabled."
- 0028h limit: the lower 12 bits are treated as FFFh; base == limit => a 4-KiB range.

This is the runtime enforcement of the exclusion regions described at table level by IVMD
(1.6). Section 5 records that QEMU does not enforce the exclusion range.

### 1.8 The device table and the Device Table Entry (DTE)

The device table is an array of 256-bit (32-byte) **Device Table Entries (DTEs)**, indexed by
DeviceID, based at MMIO 0000h[DevTabBase] (1.7). Each DTE governs how the IOMMU treats DMA
and interrupt requests from one DeviceID (or, via IVMD/aliases, a set). The DTE is the single
most important structure for containment: its V/TV/Mode bits decide whether a device's DMA is
translated, blocked, or passed through.

**Complete DTE field map** (verified against the specification's DTE figure, spec p61; the
figure prints some fields across multiple rows - e.g. the 40-bit root pointer as "[51:32]"
and "[31:12]" - and contains a typo, `GDeviceID{15:0]`) [S: spec DTE figure, p61]:

| Bits | Field | Meaning |
|------|-------|---------|
| 0 | V | Valid. **0 = pure pass-through, no translation, no protection** (Table 8) |
| 1 | TV | Table Walk. With V=1, enables GPA-to-SPA translation |
| 6:2 | Reserved | - |
| 8:7 | HAD | Host Access/Dirty: 00b none, 01b Access, 10b reserved, 11b Access+Dirty (reserved if HDSup=0) |
| 11:9 | Mode[2:0] | page-table depth: 000b disabled (SPA=GPA, access gated by DTE IR/IW), 001b 1-level, 010b 2-level, 011b 3-level, 100b 4-level, 101b 5-level, 110b 6-level, 111b reserved. Bounded by EFR[HATS] |
| 51:12 | Host Page Table Root Pointer | SPA[51:12], 4-KiB-aligned root of the host page table. Ignored for Mode 000b/111b |
| 52 | PPR | 1 = device may generate per-page requests; 0 = dropped + INVALID_PPR_REQUEST logged. Needs EPHSup=1 |
| 53 | GPRP | guest PPR response with PASID. Needs EPHSup=1 |
| 54 | GIoV | requests without PASID treated as PASID 0. Needs GIoSup=1 |
| 55 | GV | 0 = GPA-to-SPA only; 1 = GVA-to-SPA when a valid PASID is present. Needs GTSup=1 |
| 57:56 | GLX | guest CR3 levels: 00b 1-level, 01b 2-level, 10b 3-level, 11b reserved. Ignored if GV=0 |
| 58:60 | GCR3 TRP[14:12] | guest CR3 table root pointer, low bits |
| 61 | IR | **I/O read permission.** 1 = DMA read permitted; 0 = device-originated DMA reads are target-aborted. When Mode=000b this bit directly defines read permission; otherwise it is ANDed with the IR bits of the I/O PDEs/PTEs walked (skipped levels count as 1). Atomics permitted only if IW also permits writes |
| 62 | IW | **I/O write permission.** 1 = DMA writes and zero-byte reads permitted; 0 = device-originated DMA writes and atomics are target-aborted. When Mode=000b this bit directly defines write permission; otherwise it is ANDed with the IW bits of the I/O PDEs/PTEs walked (skipped levels count as 1). Atomics permitted only if IR also permits reads. With IR=IW=0, zero-byte reads are also target-aborted |
| 63 | Res | must be 0; non-zero => event when V=1 |
| 79:64 | DomainID[15:0] | domain identifier, used for event logging and isolation |
| 80:95 | GCR3 TRP[30:15] | guest CR3 table root pointer, middle bits |
| 96 | I | **IOTLB enable** - controls ATS handling, not interrupts: 0 = ATS requests from the device are target-aborted; 1 = the IOMMU responds to ATS. Undefined if IotlbSup=0 |
| 97 | SE | **Suppress I/O page-fault events:** while the DeviceID remains in the IOMMU's caches, only the first page fault for that DeviceID is logged; later faults are suppressed until INVALIDATE_DEVTAB_ENTRY or DeviceID replacement. Ignored when V=0; does not affect interrupt/command events |
| 98 | SA | **Suppress all I/O page-fault events** for the device (memory-access IO_PAGE_FAULTs not logged). Ignored when V=0; does not affect interrupt/command events |
| 100:99 | IoCtl | Port-I/O control: 00b not allowed (target-aborted), 01b allowed, passed untranslated, 10b translated like a memory access, 11b reserved (event when V=1) |
| 101 | Cache | IOTLB cache hint: 1 = avoid caching GPA-to-SPA translations for ATS; 0 = cache (recommended for devices with an IOTLB) |
| 102 | SD | **Snoop disable:** 1 = the IOMMU does not snoop this device's page-table walks (software must synchronize table updates); 0 = walks are snooped |
| 103 | EX | **Exclusion allow:** 1 = accesses to the IOMMU exclusion range (MMIO 0020h/0028h) bypass translation and access checks; 0 = translated and checked |
| 105:104 | SysMgt[1:0] | System-management request handling: 00b target-aborted, 01b forwarded untranslated, 10b INTx forwarded / others target-aborted, 11b translated (seeded by IVHD T103 bits [5:4], *non-positionally* - see 1.5) |
| 106 | SATS | **Secure ATS:** 1 = the device's ATS requests are processed as secure ATS; 0 = non-secure. With SNP enabled, must be 1 when I=1; reserved when I=0 or SATSSup=0 |
| 107:127 | GCR3 TRP[51:31] | guest CR3 table root pointer, high bits |
| 128 | IV | Interrupt Remapping enable. 0 = all interrupts forwarded unmapped; see Tables 9/10 |
| 132:129 | IntTabLen | interrupt-table length |
| 133 | IG | guest interrupt |
| 134:159 | ITRP[31:6] | interrupt-table root pointer, low bits |
| 160:179 | ITRP[51:32] | interrupt-table root pointer, high bits |
| 183:180 | Reserved | - |
| 184 | InitPass | pass INIT interrupt (IV=1 & this=0 => INIT target-aborted; Table 10) |
| 185 | EIntPass | pass ExtInt (IV=1 & this=0 => target-aborted; Table 10) |
| 186 | NMIPass | pass NMI (IV=1 & this=0 => NMI target-aborted; Table 10). SMI is the exception: with IV=1, SMI is always passed through unmapped and has no pass field (see section 1.3.10, SMI filter) |
| 187 | HPTMode | host page-table mode hint: 1 = host page tables guaranteed pinned and resident; 0 = may be pageable. Reserved (must be 0) when SATSSup=0 |
| 189:188 | IntCtl | Fixed/arbitrated interrupt control when IV=1 (Table 9): 00b all target-aborted, 01b forwarded without remapping, 10b remapped (ITRP must be valid), 11b undefined |
| 190 | Lint0Pass | pass LINT0 (IV=1 & this=0 => LINT0 target-aborted; Table 10) |
| 191 | Lint1Pass | pass LINT1 (IV=1 & this=0 => LINT1 target-aborted; Table 10) |
| 206:192 | Reserved | - |
| 207 | vImuEn | virtual IOMMU enable |
| 223:208 | GDeviceID[15:0] | guest DeviceID. Meaningful when V=1, TV=1, GV=1, vImuEn=1; must be 0 otherwise |
| 239:224 | GuestID[15:0] | guest identifier. Meaningful when V=1, TV=1, GV=1, vImuEn=1; must be 0 otherwise |
| 247 | Mode0FC | Used in place of the host PTE's FC bit when Mode=0, for untranslated DMA and guest ATS requests: 1 = set the N (No-snoop) field in guest ATS responses. Meaningful when V=1, TV=1, GV=1, AttrV=1, Mode=0 and AttrFWSup=1; must be 0 otherwise |
| 246 | AttrV | Attribute-override valid: 1 = Mode0FC + SnoopAttribute are valid and select the N field of guest ATS responses; 0 = must be 0, guest ATS responses returned with N=0. Meaningful when V=1, TV=1, GV=1 and AttrFWSup=1 |
| 245:240 | Reserved | must be 0; no reserved-field check when SNPSup=1 |
| 255:248 | SnoopAttribute | when AttrV=1, a 3-bit index from the guest page table selects one bit; if set, the N field is set, else the FC field sets N. On AMD64 the index = {PAT, PCD, PWT} (Table 7, p62) |

All rows above are sourced from Table 7 (section 2.2.2); the earlier [SM] placeholders for IR,
IW, I, SE, SA, SD, EX and SATS are resolved, and [247:240] is now fully decoded (247 Mode0FC,
246 AttrV, 245:240 Reserved). Two corollaries matter downstream: (a) IR/IW are *permission*
bits, not interrupt controls - interrupt remapping lives in the IV/IntCtl/ITRP/pass fields
(section 3); (b) with Mode=000b, IR/IW gate DMA directly, which makes Mode=000b + IR=0 + IW=0
a standalone block (see the containment reading below).

**V / TV / GV semantics (Table 8, section 2.2.2)** [S: Table 8] - this table is the key to
the containment model, and it is where AMD differs most sharply from VT-d:

| V | TV | GV | Result |
|---|----|----|--------|
| 0 | X | X | "All addresses are forwarded without translation; individual control fields are ignored." = **pure pass-through, no protection** |
| 1 | 0 | 0 | SysMgt/EX/SD/Cache/IoCtl/SA/SE/I valid; DomainID used for event log; "If the request requires a table walk, the table walk is terminated."; Mode + root pointer ignored |
| 1 | 0 | 1 | as above, plus Mode/root/GV/GLX/GCR3 ignored; GTSup=0 => ILLEGAL_DEV_TABLE_ENTRY |
| 1 | 1 | 0 | "All fields in bits [127:2] are valid and GPA-to-SPA translation is active." |
| 1 | 1 | 1 | GVA-to-SPA active; GTSup=0 => ILLEGAL_DEV_TABLE_ENTRY |

**The containment reading - and the headline trap for section 4:**

- **DTE[V] = 0 is PASS-THROUGH on AMD, not block.** A zeroed DTE (all bits 0) gives V=0,
  which Table 8 defines as "forwarded without translation" - the device DMAes freely to
  physical memory. This is the *opposite* of the VT-d default-deny intuition, where an
  absent/invalid entry blocks. A from-the-spec driver that assumes "no DTE = no access" will
  silently leave every unlisted DeviceID unrestricted. QEMU matches AMD here
  (`amdvi_as_to_dte()`, `amd_iommu.c:666`) [S: `amd_iommu.c:666`].
- **Block mechanism 1 - DTE permissions, no page table.** V=1, TV=1, Mode=000b, IR=0, IW=0.
  With Mode=000b translation is off and the DTE's IR/IW bits *directly* define I/O read/write
  permission (Table 7, bits 61/62): reads are target-aborted, writes and atomics are
  target-aborted, and with both zero even zero-byte reads are target-aborted. This blocks a
  device's entire DMA surface without building any page table.
- **Block mechanism 2 - page-table fence.** V=1, TV=1, Mode != 0 with a page table whose
  relevant entries are not-present (PR=0): accesses raise IO_PAGE_FAULT (section 1.11). This
  is the fence form LogansOS would use for a DMA arena.
- **Mode=000b alone is not a block.** With V=1, TV=1, Mode=000b, IR=1, IW=1, DMA flows at the
  same addresses (SPA=GPA) with full permission - an identity mapping. Whether Mode=0 blocks
  depends entirely on IR/IW.
- **TV=0 is "translation off," not a clean block.** When TV=0 the translation information
  (IR, IW, Mode, root pointer, GV) is invalid and ignored, and a request that requires a table
  walk has the walk terminated (Table 8, V=1/TV=0 rows). It is not the permission-based
  containment that Mode=000b + IR/IW=0 provides.

**Hand-laid example - a fence-domain DTE.** This is the DTE LogansOS would program for a
device placed in a fenced DMA arena (ADR-045): translation active, DMA reads and writes
permitted at the DTE level (the page table is the actual fence), a DomainID for event
isolation. The root pointer and DomainID are illustrative; the field
arithmetic is verified [S: arithmetic re-verified against the field map above]:

```
Intent:  V=1, TV=1, Mode=100b (4-level), root SPA = 0x8000_0000 (example),
         IR (bit 61) = 1 (DMA read permitted), IW (bit 62) = 1 (DMA write
         permitted), DomainID = 2 (example), IV=0 (interrupt containment is the
         separate IV/IntCtl/ITRP axis - section 3).

qword0 (bits [63:0]):
   V            bit 0        = 0x0000_0000_0000_0001
   TV           bit 1        = 0x0000_0000_0000_0002
   Mode=100b    bit 11       = 0x0000_0000_0000_0800
   root field   [51:12]      = (0x8000_0000 >> 12) << 12 = 0x0000_0000_8000_0000
   IR           bit 61       = 0x2000_0000_0000_0000
   IW           bit 62       = 0x4000_0000_0000_0000
   ------------------------------------
   qword0                    = 0x6000_0000_8000_0803
                               (little-endian: 03 08 00 80 00 00 00 60)

qword1 (bits [127:64]):  DomainID=2 -> 0x0000_0000_0000_0002
qword2 (bits [191:128]): IV=0, all pass fields 0 -> 0x0000_0000_0000_0000
qword3 (bits [255:192]): -> 0x0000_0000_0000_0000
```

The protection in this example comes from the *page table* at the root (which simply does not
map the fenced AI-governance region), not from the DTE bits alone - the DTE only says
"translate, 4-level, reads and writes permitted at the top level." That separation matters for
section 2: the DTE is the admission switch; the page table is the actual fence. And with IV=0
this DTE does nothing for interrupts: a fully contained device would additionally set IV=1,
IntCtl=10b and a valid ITRP (section 3).

### 1.9 Command buffer

The command buffer is a circular queue in contiguous memory (base MMIO 0008h, head 2000h,
tail 2008h). The base must be a multiple of 4 KiB for "modulo N" circular indexing; writing
the base resets head/tail to 0; the queue is empty when head == tail. The IOMMU fetches
commands FIFO but **may execute them out of order** [S: spec section 2.4]. Each command is
typed by qword0[63:60] (QEMU `extract64(cmd[0], 60, 4)`, `amd_iommu.c:1550`; Linux
`CMD_SET_TYPE`). Processing halts on a Command-buffer-invalid or Event-class error.

Command types (Linux `amd_iommu_types.h:197-214`; spec Tables 34-41) [S:
`amd_iommu_types.h:197`, spec Tables 34-41]:

| Code | Linux name | Spec | Function |
|------|-----------|------|----------|
| 01h | CMD_COMPL_WAIT | T34 | completion wait (store/int masks 0x01/0x02) |
| 02h | CMD_INV_DEV_ENTRY | T35 | invalidate a device table entry |
| 03h | CMD_INV_IOMMU_PAGES | T36 | invalidate IOMMU pages (host TLB) |
| 04h | CMD_INV_IOTLB_PAGES | T37 | invalidate IOTLB (device TLB) |
| 05h | CMD_INV_IRT | T38 | invalidate the interrupt table (IRTE) |
| 06h | (none in Linux) | - | **absent** - Linux jumps 05h -> 07h |
| 07h | CMD_COMPLETE_PPR | T40 | complete a per-page request |
| 08h | CMD_INV_ALL | T41 | invalidate everything |

Linux masks: `CMD_COMPL_WAIT_STORE_MASK 0x01`, `CMD_COMPL_WAIT_INT_MASK 0x02`,
`CMD_INV_IOMMU_PAGES_SIZE_MASK 0x01`, `PDE_MASK 0x02`, `GN_MASK 0x04`;
`CMD_INV_IOMMU_ALL_PAGES_ADDRESS 0x7ffffffffffff000`; `CMD_BUFFER_SIZE 8192`,
`CMD_BUFFER_ENTRIES 512`. Builders at `iommu.c:1266`, `:1277`, `:1336`, `:1374`, `:1380`.

**Completion-wait (01h) is the synchronization primitive and a trap for section 4:** the OS
writes a COMPL_WAIT command, then waits for the IOMMU to store a completion value. Linux's
`wait_on_sem()` (`iommu.c:1212`) polls with a timeout and reports "Completion-Wait loop
timed out" - a hang here means the IOMMU is not consuming commands (Control[CmdBufEn] not
set, or base/head/tail mis-programmed). Note also that EFR[IASup]=0 makes INVALIDATE_IOMMU_ALL
(08h) an error (1.7).

### 1.10 Event log

The event log is a circular queue (base MMIO 0010h, head 2010h, tail 2018h) recording faults
and illegal requests. Enable sequence [S: spec section 2.5, Figure 50]:

1. Clear `Status[2020h].EventOverflow` (write-1-to-clear).
2. Set `Control[0018h].EventLogEn` (optionally `EventIntEn` for an interrupt per event).

Each record is 16 bytes: a 4-bit EventCode plus operands of up to 60/64 bits (spec Figure
51). The EventCode sits in the top nibble of the record's second dword - Linux reads it as
`type = event[1] >> 28` (`iommu.c:926`), i.e. offset +04 bits [31:28] [S: `iommu.c:926`,
spec Figure 51].

**Example - ILLEGAL_DEV_TABLE_ENTRY (Table 56)** [S: Table 56]:

| Offset | Bits | Field |
|--------|------|-------|
| +00 | 31/30/29/27 | VCmd / VPpr / VEvent / VNR (cause flags) |
| +00 | 19:16 | PASID[19:16] |
| +00 | 15:0 | DeviceID |
| +04 | 31:28 | EventCode |
| +04 | 24 | TR |
| +04 | 23:16 | flags |
| +04 | 15:0 | PASID[15:0] |
| +08 | - | Address[31:2] |
| +12 | - | Address[63:32] |

Linux decode (`iommu_print_event`, `iommu.c:926`) [S: `iommu.c:926`]:

- `type = (event[1] >> 28) & EVENT_TYPE_MASK`
- `devid = event[0] & 0xffff`
- `pasid = (event[0] & 0xf0000) | (event[1] & 0xffff)`
- `flags = (event[1] >> 16) & 0xfff`
- `address = ((u64)event[3] << 32) | event[2]`
- if `type == 0`, Linux retries up to `LOOP_TIMEOUT` (`amd_iommu_types.h:403`) and then
  reports "No event written to event log" - a trap for section 4 (an event that never lands
  usually means the log was not enabled or overflowed).

Event type codes (Linux `amd_iommu_types.h:133-155`; spec Table 42 summary) [S:
`amd_iommu_types.h:133`, spec Table 42]: TYPE_SHIFT 28; ILL_DEV_TABLE_ENTRY 0x1, ...
INV_PPR_REQUEST 0x9, RMP_FAULT 0xd, RMP_HW_ERR 0xe. Flags: `EVENT_FLAG_RW 0x20` (write),
`EVENT_FLAG_I 0x8` (instruction fetch). The full event-type table (spec Table 42) is the
authority for section 4's fault discriminators.

### 1.11 I/O page tables (spec section 2.2.3)

This subsection covers the host-side translation structures that the DTE's translation mode
and root pointer select (section 1.8). Guest translation and nested translation (spec
sections 2.2.6, 2.2.7) are out of scope here; where the spec cross-references them, the
reference is preserved. Page citations are to 48882 Rev 3.06-PUB.

**Structure.** [S: spec section 2.2.3, p76]

- Page tables are 4-KiB pages of 8-byte entries. Each entry is either a page directory
  entry (PDE) pointing to a lower-level 4-KiB page table, or a page translation entry (PTE)
  specifying a system physical page address.
- The discriminator is the Next Level field (bits 11:9): "A page translation entry is a page
  table entry with the Next Level field set to 0h or 7h. A page directory entry is a page
  table entry with the Next Level field not equal to 0h or 7h."
- The maximum value of Next Level in a directory entry is defined by MMIO Offset
  0030h[HATS]; "exceeding this limit causes an IO_PAGE_FAULT."
- The DTE page-table pointer "specifies the system physical address and level of the root
  page table" for the domain, and Table 18 constrains directory entries: "The value of
  NextLevel cannot exceed the value of the Mode field in the DTE (Table 7)."

The spec lists two generalizations versus AMD64 processor page tables (p76):

1. **Level skipping.** Directory entries specify, in addition to the lower table's address,
   "the level, or grouping of bits within the virtual address, that is used for the next page
   table lookup step," which lets the IOMMU skip steps when the VA contains long strings of
   zero bits (sparse allocations).
2. **Encoded page size.** A translation entry can override its level's default page size by
   setting Next Level = 7h: "the size of the page is determined by the first zero bit in the
   page address, starting from bit 12 (illustrated in Table 14)." The encoded size "must be
   larger than the default page size and smaller than the default page size for the next
   higher level."

**Walk algorithm.** [S: spec section 2.2.3, p77]

1. The DVA is compared to the root page table's level. Non-zero bits above the range selected
   by the root level terminate the walk with an IO_PAGE_FAULT.
2. The appropriate group of VA bits indexes the root table and an entry is fetched.
3. An entry marked not present (PR=0) terminates the walk with an IO_PAGE_FAULT.
4. A PDE repeats the process at the new table using the remaining VA bits (level skipping
   allowed).
5. A PTE terminates the walk: the remaining DVA bits are concatenated with the entry's
   physical address to obtain the SPA.
6. If the walk skipped levels and any skipped VA bit is non-zero, the walk terminates with an
   IO_PAGE_FAULT.

Three further fault conditions (p77): a nonzero bit in any field marked reserved; a Next
Level value greater than or equal to the current entry's table level; a PTE physical address
not aligned to a multiple of the page size appropriate for the level.

Permission accumulation: "Effective write permission is calculated using the IW bits in the
DTE (see Table 7), the I/O PDEs, and the I/O PTE" (read permission analogously with IR). At
each step, fetched entries' IW/IR bits are "logically ANDed into cumulative" permission
including the DTE's, and "IW and IR bits from skipped levels are treated as if they were 1s"
(p77; Tables 17-18). This is the page-table half of the IR/IW permission bits documented in
section 1.8: the DTE bits gate at the top, every fetched PDE and PTE can restrict further,
and a violation is reported as an IO_PAGE_FAULT (Table 44: read to a read-protected page,
write to a write-protected page, instruction fetch from a no-execute page).

Worked example (spec Figure 11, p82): a GPA whose level-3 VA bits are zero. The DTE points
at a level-4 root table; the level-4 PDE carries Next Level = 2h, so the level-3 lookup is
skipped and the entry points directly at a level-2 table; the level-2 PTE has Next Level = 0h
and resolves to a 2-Mbyte page (the level-2 default size, Table 15), with the 21 low-order VA
bits as the page offset.

**Level parameters (Table 15).** [S: spec Table 15, p78]

| Level | VA bits indexing the table | Default page size |
|-------|----------------------------|-------------------|
| 6 | 63:57 | NA |
| 5 | 56:48 | 2^48 |
| 4 | 47:39 | 2^39 |
| 3 | 38:30 | 2^30 |
| 2 | 29:21 | 2^21 |
| 1 | 20:12 | 4096 |

Extraction note: the PDF extraction drops superscripts ("248" for 2^48). The exponents above
are restored and cross-checked against the per-level default page sizes quoted by Table 14
(4 KB at level 1, 2 MB at level 2, 1 GB at level 3) [SM: cross-check]. Level 6 has no
default page size (NA).

**Entry formats.**

Not present - Figure 8 / Table 16, any level, PR=0 [S: spec Figure 8, Table 16, p78]: bits
63:1 are "Ignored when PR=0"; PR=0 means "the remainder of the I/O page table entry is
ignored and the corresponding memory page is considered not-present," which terminates the
walk with an IO_PAGE_FAULT (spec section 2.5.3, p146). A 4-KiB page of all-zero bytes is
therefore a valid walk fence: every entry in it reads PR=0. This is containment mechanism 2
from section 1.8, and it needs no careful construction - zeroing the page is enough.

Translation entry (PTE) - Figure 9 / Table 17, PR=1 [S: spec Figure 9, Table 17, pp78-80]:

| Bits | Field | Notes |
|------|-------|-------|
| 63 | Ignored | |
| 62 | IW | Write permission; AND-accumulated with the DTE and every PDE; skipped levels count as 1 |
| 61 | IR | Read permission; same accumulation |
| 60 | FC | Force Coherent (below) |
| 59 | U | Attribute bit passed to the peripheral in ATS responses |
| 58:52 | Reserved | Nonzero bit terminates the walk (IO_PAGE_FAULT) |
| 51:12 | Page Address[51:12] | SPA of the page |
| 11:9 | NextLevel | "For a PTE, the value of NextLevel must be 0h or 7h" |
| 8:7 | Ignored | |
| 6 | D | Dirty: IOMMU sets on first write, never clears; set only if MMIO 0030h[HDSup]=1 and DTE[HAD]=11b |
| 5 | A | Accessed: IOMMU sets on first read or write, never clears; set only if HDSup=1 and DTE[HAD]=01b or 11b |
| 4:1 | Ignored | |
| 0 | PR | 1 = remainder of the entry contains valid information |

Directory entry (PDE) - Figure 10 / Table 18, PR=1 [S: spec Figure 10, Table 18, pp80-81]:

| Bits | Field | Notes |
|------|-------|-------|
| 63 | Ignored | |
| 62 | IW | Write permission |
| 61 | IR | Read permission |
| 60:52 | Reserved | |
| 51:12 | Next Table Address[51:12] | SPA of the next-level table |
| 11:9 | NextLevel | Must not be 000b or 111b; cannot exceed DTE[Mode] |
| 8:6 | Ignored | No D bit in a PDE |
| 5 | A | Accessed; same HDSup/HAD gating as the PTE's A bit |
| 4:1 | Ignored | |
| 0 | PR | |

The FC and U bits carry ATS/coherency semantics [S: spec Table 17, p79]:

- FC (bit 60, Force Coherent): software uses it "to indicate the source of the upstream
  coherent attribute state for an untranslated DMA transaction." 1 = the IOMMU sets the
  coherent attribute state in the upstream request; 0 = the IOMMU passes on the state from
  the originating request. Device-internal address/page-table translations count as
  "untranslated accesses." The FC state is returned to the device in the ATS response via
  the (N)oSnoop bit.
- U (bit 59): an attribute bit passed to the peripheral in an ATS response for a
  GPA-to-SPA translation; "For a GVA-to-SPA translation, hardware must set U=0 in the ATS
  response" (p79). Interaction with DTE[Cache]: spec Table 12.

Host access support (spec section 2.2.3.1, p83): the IOMMU may set Access bits in the host
page table when MMIO 0030h[HASup]=1, enabled per device through DTE[HAD]. Hardware updates
use "atomic operations similar to" the guest-table A/D process (spec section 2.2.7.4, p110);
software is responsible for clearing the bits (spec section 2.2.7.5, p111). The IOMMU never
clears D or A itself.

**Large pages (Table 14) and PTE replication.** [S: spec Table 14, pp76-77; Figure 12, p83]

With Next Level = 7h the page-address field carries a size-encoding pattern instead of a pure
address: scanning upward from bit 12, the first zero bit fixes the page size. The size /
default-size pairs in Table 14 (read from the extraction; the per-row bit-pattern cells are
garbled in the extraction and are not reproduced here) [S: spec Table 14, pp76-77]:

| Page size | Default page size of the containing level |
|-----------|--------------------------------------------|
| 8 KB | 4 KB |
| 16 KB | 4 KB |
| 1 MB | 4 KB |
| 4 MB | 2 MB |
| 4 GB | 1 GB |
| "Entire cache" (Next Level pattern 7_FFFFh) | NA |
| "Undef" (Next Level pattern F_FFFFh) | Undef |

The defaults match Table 15's per-level values (4 KB at level 1, 2 MB at level 2, 1 GB at
level 3), so the rows group by the level of the table containing the PTE [SM: cross-check of
Table 14 defaults against Table 15]. The bit-level meaning of the 7_FFFFh ("Entire cache")
and F_FFFFh ("Undef") encodings is not recoverable from the extraction [U].

Table notes (p77): address bits 51:32 "can be used to encode page sizes greater that 4
Gbytes" (spec typo preserved); address bits 63:52 are zero-extended; the 64-bit addresses
illustrated in the table are "zero-extended from the 52-bit values specified in the DTE and
page tables" (p76).

Because the low-order VA bits of an enlarged page index within the page rather than into the
next table, the Software Note requires PTE replication (pp76-77): "the page tables are
required to have one PTE for each default page size," and for a 32-Kbyte page "the PTE must
be repeated 8 times for each of the 64 unique PTEs given 4-Kbyte page tables." For 4-Mbyte
pages (Figure 12, p83): "The PTE in the Level-2 page table is replicated twice and bit 21 of
the virtual address is used twice for indexing"; "The adjacent PTE values in the level-2 page
table must be adjacent 2-Mbyte page base addresses and the lower base address value must be
set so that the page is 4-Mbyte aligned." Larger encodings replicate proportionally.

Implementation Note (p77): translation caches are not strictly required, but "it is strongly
recommended that they include at least a cache for translations of 4-Kbyte page table
entries"; larger pages may be cached by splitting into 4-Kbyte entries.

**Physical address width.** [S: spec section 2.2.3, p78] "IOMMU implementations must
zero-fill all high-order physical address (SPA). The IOMMU fields are architected to produce
a physical address of up to 52 bits, thus physical address bits [63:53] are always zero."
DTE[Cache] combined with PTE[U] feeds spec Table 12 (coherency), noted in Part A above.

**AMD64 sharing.** [S: spec section 2.2.3, p77] The entry layout "has been chosen so that the
IOMMU can use AMD64 long mode processor page tables, provided the Next Level fields (which
occupy bit positions ignored by AMD64 processors) are properly initialized." AMD64 processors
lack level skipping; all other fields the IOMMU uses "are either ignored by AMD64 processors,
or have the same meaning to both." Sharing details: spec section 2.2.4.

**IO_PAGE_FAULT causes (Table 44).** [S: spec Table 44, pp139-140; section 2.5.3, p146]

The memory-transaction block, with the spec's per-row origin marks:

| Cause | Origin |
|-------|--------|
| Reserved paging mode in the Device Table entry | SW |
| Page size encoding in a PTE smaller than the PTE's default page size | SW |
| Page size encoding in a PTE larger than the PTE's default page size | SW |
| Invalid level encoding in a page table entry, including exceeding MMIO Offset 0030h[GATS, HATS] | SW |
| A non-zero bit in a bit position higher than the root page table's level in the DTE; virtual address bits associated with a skipped page level not all zero | SW |
| Non-zero reserved bit in a PTE | SW |
| Valid bit not set in page table entry | HW, SW |
| TV bit not set in Device Table entry for untranslated non-interrupt transaction | HW, SW |
| PASID outside the range specified by MMIO Offset 0030h[PASmax] | HW, SW |
| Device attempts a read transaction to a read protected page | HW, SW |
| Device attempts a write transaction to a write protected page | HW, SW |
| Device attempts an instruction fetch from a no-execute page | HW, SW |
| Device attempts to access a supervisor page using user privilege | HW, SW |

IOMMU response, first group (the six SW-origin rows plus "Valid bit not set"): for an
untranslated request, "Target Abort transaction and create event log entry if enabled. Signal
interrupt if enabled (see Capability Offset 10h[MsiNum])"; for a translation request, "return
response with data and with R and W bits set to 0; no event log entry is created"; for a
command, "abort the command and create log entry if enabled."

IOMMU response, second group (the protection-violation rows): for an untranslated request,
same Target Abort + log + interrupt; for a translation request, "return response with data
and with R and W bits from the page translation information; no event log entry is created";
"Never generated by a command."

A third block covers "Memory transaction or interrupt remapping": "DeviceID not in the range
specified by the Device Table size" (HW). Response: "For a translation request, Master Abort
transaction. For a memory transaction, Target Abort transaction. For a command, abort the
command. Create event log entry if enabled. Signal interrupt if enabled."

Caveat: the "TV bit not set in Device Table entry for untranslated non-interrupt
transaction" row sits awkwardly against Table 8's V=1/TV=0 row ("All addresses are forwarded
without translation," section 1.8). The extraction does not disambiguate which TV context
this fault targets; the row is quoted verbatim and carried to section 8 as an open question.

The interrupt-remapping block of Table 44 (IRTE beyond the end of the table, non-zero
reserved bit in an IRTE, RemapEn=0, reserved IntType, abort via Table 10 Pass fields or
Table 19, interrupt transaction with PASID, SMI-filter mismatch gated by MMIO Offset
0018h[SmiFLogEn]) is deferred to section 3. Table 44 also cross-references sections 2.5.4
(DEV_TAB_HARDWARE_ERROR) and 2.5.5 (PAGE_TAB_HARDWARE_ERROR) for the hardware-error events.

**Event code cross-check (Table 42).** [S: spec Table 42, p137]

EventCode[3:0] values, completing the record format from section 1.10:

| Code | Event | Detail table |
|------|-------|--------------|
| 0000b | Reserved | - |
| 0001b | ILLEGAL_DEV_TABLE_ENTRY | Table 43 |
| 0010b | IO_PAGE_FAULT (memory transaction or interrupt remapping) | Table 44 |
| 0011b | DEV_TAB_HARDWARE_ERROR | Table 45 |
| 0100b | PAGE_TAB_HARDWARE_ERROR | Table 46 |
| 0101b | ILLEGAL_COMMAND_ERROR | Table 48 |
| 0110b | COMMAND_HARDWARE_ERROR | Table 47 |
| 0111b | IOTLB_INV_TIMEOUT | Table 49 |
| 1000b | INVALID_DEVICE_REQUEST | Tables 50, 51, 64 |
| 1001b | INVALID_PPR_REQUEST | Table 52 |
| 1001b | EVENT_COUNTER_ZERO (Table 67) - duplicate code in the extraction; true value [U] | Table 67 |
| 1010b-1111b | "Reserved; not used." | - |

Cross-checks: Linux `EVENT_TYPE_IO_FAULT 0x2` (`amd_iommu_types.h:136`) [S:
`amd_iommu_types.h:136`]; Xen `IOMMU_EVENT_IO_PAGE_FAULT 0x2` (`iommu-defs.h:246`) [S:
`iommu-defs.h:246`]. Linux additionally defines `EVENT_TYPE_RMP_FAULT 0xd` and
`EVENT_TYPE_RMP_HW_ERR 0xe` (`amd_iommu_types.h:144-145`), inside the range that Rev 3.06
Table 42 marks reserved - Reverse Mapping Page (SNP) event codes introduced by a spec
revision newer than 3.06; the introducing revision is [U]. Carried to the section 1.12
delta list.

**Hand-laid PTE example - example values, not spec content.** A present, read-write,
4-Kbyte translation entry (level-1 table, NextLevel=000b) for the example page-aligned SPA
0x0000_0012_3450_0000, with IR=IW=1, FC=U=D=A=0, PR=1. The arithmetic is verified [S:
arithmetic re-verified against the field map above]:

```
SPA (example)                    = 0x0000_0012_3450_0000

Page Address[51:12] field F      = SPA >> 12 = 0x0123_4500
  F[39:20] = 0x00012             -> entry bits 51:32
  F[19:0]  = 0x34500             -> entry bits 31:12

high dword (bits 63:32):
  IW  (bit 62) = 0x4000_0000
  IR  (bit 61) = 0x2000_0000
  PA[51:32]    = 0x0000_0012
  -----------------------------
  high dword   = 0x6000_0012

low dword (bits 31:0):
  PA[31:12] = 0x34500 << 12 = 0x3450_0000
  NextLevel = 000b, D = A = 0, PR (bit 0) = 1
  -----------------------------
  low dword  = 0x3450_0001

Entry bytes 0..7 (little-endian): 01 00 50 34 12 00 00 60
Check: (0x00012 << 32) | (0x34500 << 12) = 0x0000_0012_3450_0000 = example SPA.
```

The fence corollary from Part A: the same construction with PR=0 in every entry of a
zero-filled 4-KiB page makes any walk into that page fault with IO_PAGE_FAULT
("Valid bit not set in page table entry," Table 44), which is containment mechanism 2 of
section 1.8. The root-pointer example in section 1.8 (Mode=100b, 4-level root at example
SPA 0x8000_0000) is consistent with this: the DTE admits, the table fences.

### 1.12 Cross-implementation deltas: Rev 3.06 spec vs Linux and QEMU

The deltas below are between the Rev 3.06 architecture (the only spec text available - see
section 0) and what the pinned Linux (`2076c0591c1f`) and QEMU (`1774f2209b91`) actually
implement. Each delta ends with the implication for a from-scratch LogansOS driver. Every
post-3.06 behavior is `[U]` because no newer spec is attested.

**Delta 1 - HATDis, IVHD Type 11h IOMMU Attributes bit 0.**

- Spec: Table 95 (IVHD Type 11h IOMMU Attributes, p286) defines MsiNumPPR [27:23], PNBanks
  [22:17], PNCounters [16:13], and marks bits 31:28 and **12:0 Reserved** [S: spec Table 95,
  p286].
- Linux: `IOMMU_IVHD_ATTR_HATDIS_SHIFT 0`, comment "for IVHD type 11h and 40h"
  (`amd_iommu_types.h:392-393`); the bit is parsed from the IVHD attributes dword at
  `init.c:1996` (`h->efr_attr & BIT(IOMMU_IVHD_ATTR_HATDIS_SHIFT)`). Effect
  (`init.c:3406-3415`): when set, "Host (v1) page table is not available. Attempt to use
  Guest (v2) page table" - the driver falls back to `PD_MODE_V2` if supported, else
  `PD_MODE_NONE` [S: `init.c:3406`].
- QEMU: when the `dma-translation` property is off (default true, `x86-iommu.c:148`), emits
  `(1UL << 0)` into the Type 11h IOMMU Attributes field with the comment literally
  `/* HATDis */`, else 0 (`acpi-build.c:1991-1996`) [S: `acpi-build.c:1992`].
- Delta: Rev 3.06 reserves the bit; both implementations consume or produce it. This is
  host-managed (SEV-SNP-era) translation signaling introduced after 3.06 `[U]`. Implication:
  treat reserved attribute bits as unknown; do not depend on HATDis-style behavior at the
  Rev 3.06 baseline.

**Delta 2 - RETRACTED: IVHD virtualization flags bit 6 is defined for Type 10h.**

- Prior pass: recorded QEMU's Type 10h flags byte `(1UL << 0) | (1UL << 4) | (1UL << 6)` -
  HtTunEn, iotblSup, and a bit the comment labels `/* PrefSup */` (`acpi-build.c:1944-1948`,
  value 0x51) as emitting a flag bit that Rev 3.06 reserves, citing Table 94 (bits 7:6
  Reserved) [S: `acpi-build.c:1947`].
- Correction: the flags byte's meaning is type-dependent. Type 10h uses **Table 89** (IVHD
  Flags Field): bit 7 PPRSup, **bit 6 PreFSup** - "Defines PREFETCH_IOMMU_PAGES support to
  system software (see MMIO Offset 0030h[PreFSup])" - bit 5 Coherent, bit 4 IotlbSup, bit 3
  Isoc, bit 2 ResPassPW, bit 1 PassPW, bit 0 HtTunEn [S: spec Table 89]. **Table 94** (bits
  7:6 Reserved) governs the Type 11h/40h flags byte. QEMU sets bit 6 only in the Type 10h
  block - the spec-defined PreFSup, which the QEMU comment abbreviates "PrefSup" - and its
  Type 11h block sets bits 0 and 4 only (`acpi-build.c:1973-1976`), consistent with both
  tables. No reserved bit is emitted; there is no delta. Sections 1.2 and 1.4 of this
  document already decoded 0x51 correctly.
- Residual observation [SM]: Linux stores the flags byte as "the recommended feature enable
  bits from ACPI" (`iommu->acpi_flags = h->flags`, `init.c:1517`) and consumes it only in
  `iommu_init_flags()` (`init.c:2876-2892`), which maps flag bits to Control-register
  features - HT_TUN_EN (bit 0), PASSPW, RESPASSPW, ISOC - and ignores PreFSup (Type 10h bit
  6) and IotlbSup (bit 4) entirely; nothing in DMA-translation init is gated on the flags
  byte. Implication unchanged: feature gating belongs in EFR/EFR2/Attributes, not the flags
  byte.

**Delta 3 - the 7-level page-mode constant.**

- Spec: DTE Mode field (Table 7): 000b translation disabled (access controlled by IR/IW,
  SPA=GPA); 001b-110b = 1-6-level page tables (21/30/39/48/57/64-bit GPA space);
  **111b Reserved**. The root pointer is ignored when Mode=000b and when Mode=111b; "Mode=111b
  is reported as an event when V=1 and TV=1. See also MMIO Offset 0030h[HATS]"
  [S: spec Table 7, Mode field].
- Linux: `PAGE_MODE_NONE 0x00` through `PAGE_MODE_6_LEVEL 0x06`, plus
  **`PAGE_MODE_7_LEVEL 0x07`** (`amd_iommu_types.h:329-336`) - a constant for the reserved
  encoding. No usage of `PAGE_MODE_7_LEVEL` exists anywhere in `drivers/iommu/amd` at the
  pinned SHA [S: `amd_iommu_types.h:336`].
- Delta: Linux carries a forward-compatibility constant for a mode that 3.06 hardware
  event-reports. Implication: the LogansOS driver must validate Mode against
  MMIO 0030h[HATS] and reject (or event-log) 111b per the spec note; 7-level support is a
  post-3.06 feature `[U]`.

**Delta 4 - Extended Feature 2 bits (SEV-SNP era).**

- Linux: an "Extended Feature 2 Bits" block (`amd_iommu_types.h:100-107`):
  FEATURE_SEVSNPIO_SUP (bit 1), FEATURE_GCR3TRPMODE (3), FEATURE_SNPAVICSUP [7:5],
  FEATURE_HT_RANGE_IGNORE (11), **FEATURE_SNP_PAGE_MODE0_SUP (13)**
  [S: `amd_iommu_types.h:107`].
- IVHD: the Type 11h block carries the IOMMU Attributes (4 bytes), then an EFR Register
  Image (8 bytes), then an EFR Register Image 2 (8 bytes) - an "exact copy of the IOMMU
  Extended Feature 2 Register" (spec Table 93 field list, pp285-286; field order and sizes
  cross-checked against the QEMU synthesis order at `acpi-build.c:1991-2000`) [SM].
- QEMU: emits EFR Register Image 2 = 0 (`acpi-build.c:1999-2000`) [S: `acpi-build.c:2000`].
- Delta: Rev 3.06 predates SEV-SNP; these feature bits postdate 3.06 `[U]`. Implication:
  feature discovery must be EFR/EFR2-driven and treat unknown bits as absent - never as
  required.

**Delta 5 - MMIO window size (corrected: Linux's window is EFR-conditional).**

- Linux: the mapped window's end is selected per IOMMU from the EFR image, not fixed.
  Type 10h: full window `MMIO_REG_END_OFFSET 0x80000` only when `efr_attr != 0` and both the
  PNCounters field [16:13] (`0xF << 13`) and the PNBanks field [22:17] (`0x3F << 17`) are
  nonzero (Table 91 layout, section 1.4); otherwise `MMIO_CNTR_CONF_OFFSET 0x4000`
  (`init.c:1978-1983`). Type 11h/40h: full window when bit 9 of the EFR Register Image
  (**PCSup**, performance-counter support, section 1.7) is set, else 0x4000
  (`init.c:1991-1994`) [S: `init.c:1978`, `init.c:1991`, `amd_iommu_types.h:70-72`].
- QEMU: `AMDVI_MMIO_SIZE 0x4000` (`amd_iommu.h:66`) - a fixed 16 KiB window; out-of-range
  reads and writes are rejected (`amd_iommu.c:1637-1638`, `amd_iommu.c:1812-1814`); the
  mmior, w1cmask and romask state arrays are sized to it (`amd_iommu.h:370-372`); the memory
  region is "amdvi-mmio" (`amd_iommu.c:2773`) [S: `amd_iommu.h:66`].
- Spec: the Rev 3.06 register map extends beyond 16 KiB - the performance-counter registers
  at MMIO Offset 4000h, cross-referenced by the Table 95 PNBanks definition ("see MMIO
  Offset 4000h[NCounterBanks]", p286) [SM].
- Delta (corrected): QEMU's 16 KiB is exactly Linux's no-performance-counter case; the 512
  KiB map appears only when the IOMMU reports PCSup / nonzero counter fields in EFR. The
  prior pass's claim that Linux maps 512 KiB "as conservative headroom" was wrong - the
  window is EFR-conditional, not a constant.
- Implication: a LogansOS driver should size its mapping from the discovered register map
  (or map the full 0x80000 as in Linux's full-window case - harmless when the region is
  decoded); because QEMU rejects accesses beyond 16 KiB, register probing must tolerate
  failures outside the mapped window [SM].

**Delta 6 - the IOAPIC special device entry (Type 72) and its Handle.**

- Spec: a peripheral that is not identified in the normal enumeration process - the IOAPIC,
  which is required to boot - requires a Special Device table entry of type 72 (48h):
  "Handle contains the I/O APIC ID or the HPET Number. Variety encodes IOAPIC or HPET"
  (p291). Table 106 (p292): Variety 01h = IOAPIC with Handle "The I/O APIC ID from the APCI
  MADT" (the spec's "APCI" typo preserved), 02h = HPET, 00h and 03h-FFh Reserved
  [S: spec Table 106, p292].
- Linux: parses these entries into `ioapic_map` (`init.c:1389`); `get_ioapic_devid(id)`
  matches by IOAPIC ID (`amd_iommu_types.h:913-917`); `check_ioapic_information()` walks the
  MADT IOAPICs (`mpc_ioapic_id`) and gates `amd_iommu_irq_remap` on the result
  (`init.c:3236-3293`, `init.c:3422`); the `ivrs_ioapic=` command-line override
  (`init.c:3903-3936`, `init.c:4068`) and the DMI quirks (`quirks.c:27-74`:
  DELL_INSPIRON_7375, DELL_LATITUDE_5495, LENOVO_IDEAPAD_330S_15ARR) patch this mapping on
  real machines [S: `init.c:3263`].
- QEMU: when IR is supported, appends an 8-byte entry `48 00 00 00 00 A0 00 01`; its comment
  cites Linux commit `c2ff5cf5294bcbd7fa50f7d860e90a66db7e5059` ("Linux IOMMU driver checks
  for the special IVHD device (type IO-APIC)"); IOAPIC_SB_DEVID = 0x00A0
  (`acpi-build.c:1751`, `acpi-build.c:1925-1939`) [S: `acpi-build.c:1934`].
- Delta: a prior pass recorded that QEMU's Handle byte is 0x00. Whether that equals the IOAPIC
  ID reported by QEMU's own MADT cannot be resolved from the garbled Type 72 field
  extraction; the byte-level detail is carried to section 5 `[SM]`/`[U]`. Also noted: QEMU's
  comment cites "Table 95: IVHD Device Entry Type Codes", but in Rev 3.06 the type codes are
  Table 104 and Table 95 is the IOMMU Attributes table - a stale citation. Implication:
  Linux's interrupt-remapping gating depends on this entry's fidelity; the LogansOS driver
  should parse Type 72 strictly (Variety 01h -> Handle = MADT APIC ID) and carry the quirks
  concept forward (section 4).

**Delta 7 - DTE[V]=0 defaults to passthrough, the inverse of VT-d.**

- Spec: a device with no valid DTE (V=0) has its addresses forwarded without translation
  (Table 8; section 1.8) - the hardware default is permissive [S: spec Table 8].
- QEMU matches: `amdvi_as_to_dte()` builds a V=0 entry when translation is disabled
  (`amd_iommu.c:666-686`); the `no_remap:` path (`amd_iommu.c:1950-1954`);
  `amdvi_update_addr_translation_mode()` (`amd_iommu.c:1250-1290`) [S: `amd_iommu.c:666`].
- Contrast: our VT-d driver (`kernel/src/drivers/iommu/mod.rs`, ADR-045/ADR-050) is
  default-deny - a device without a mapped context entry is fenced. [SM]
- Implication (design): on AMD, containment is programmed, not inherited. Before enabling the
  IOMMU, a fence DTE (section 1.8's mechanism: V=1, TV=1, Mode != 0, page-table entries all
  PR=0) must be placed for every untrusted device. A driver that assumes "no DTE = no access"
  leaves every unlisted DeviceID unrestricted. This is the most consequential behavioral
  delta in this section.

**Delta 8 - RMP event codes 0xd and 0xe.**

Linux's `EVENT_TYPE_RMP_FAULT 0xd` and `EVENT_TYPE_RMP_HW_ERR 0xe`
(`amd_iommu_types.h:144-145`) fall inside the Rev 3.06 Table 42 reserved range - they are
Reverse Mapping Page (SEV-SNP) event codes from a newer revision `[U]`. Detailed in section
1.11; recorded here as a delta for completeness.

**Synthesis.** Deltas 1, 3, 4 and 8 point the same way: the pinned Linux (and QEMU's IVRS
synthesis) track a post-3.06, SEV-SNP-era architecture - HATDis, a 7-level mode, EFR2
feature bits, RMP events - while Rev 3.06 reserves or omits each of them. Delta 2 is
retracted (flags bit 6 is the spec-defined PreFSup of Type 10h, Table 89) and Delta 5 is
corrected (Linux's MMIO window is EFR-conditional; QEMU's fixed 16 KiB equals Linux's
no-performance-counter case). Since only the 3.06 text is available, every post-3.06
behavior stays `[U]`. A from-scratch LogansOS driver should: implement Rev 3.06 semantics
exactly; gate any newer behavior behind EFR/EFR2 feature bits (never behind reserved-bit
reads); and treat Delta 7 as an explicit design requirement - on AMD, containment is
something you program, not something you inherit.

## 2. The smallest path to containment

Section 1 established what the hardware is. This section is the design question
the rest of the document serves: the smallest sequence of steps that turns an
AMD IOMMU from "present, not driven" into "driven, and provably fencing", in
dependency order, with an acceptance test per step.

### 2.0 What containment means here

**The two-fence model.** ADR-045 and ADR-050 split the DMA threat in two: (c1)
our own errant programming, bounded in software by the fenced arena, and (c2) a
misbehaving device, bounded in hardware at the bus. AMD-Vi is the (c2)
mechanism. Both ADR stages gate on the same property: a device that is not
trusted cannot reach memory the arena does not cover, and the block is
observable. [S: ADR-045, ADR-050]

**Containment is not remapping.** The minimal path needs no translation engine
for trusted devices beyond the identity mode the hardware already provides, and
it needs no interrupt remapping to prove itself. It needs three things: every
DeviceID that is not explicitly trusted is blocked in hardware; the block is
provable through the event log; and the proof works identically on QEMU (Stage
A) and on real silicon (Stage B).

**Where LogansOS stands today.** The unmerged isolation-state machine (PR
#171, `dma_isolation_logic.rs`) decides from firmware tables alone: a readable
ACPI root, FADT and intact child tables, no DMAR, no IVRS, and no PCI function
of class 08h subclass 06h yields `NoIommu` (arena-only permitted, notice
raised); an IOMMU PCI function present, or IVRS present, without a driven VT-d
driver yields `NotDriven` (isolation-required DMA refused); DMAR with the `vtd`
feature built yields `Remapping`. [S: dma_isolation_logic.rs `decide()`] On an
AMD laptop today the answer is `NotDriven`: the machine has an IVRS, nobody
drives it, and DMA that needs (c2) is refused. This section is the path from
`NotDriven` to a driven fence; section 2.12 is where the new outcome slots back
into that decision table.

### 2.1 The dependency ladder

Nine steps. The order is forced: discovery before mapping, mapping before
registers, buffers before DTEs, DTEs before enable, enable before proof.

| # | Step | Why it is here | Acceptance |
|---|------|----------------|------------|
| 1 | Discover IVRS and IVHD blocks | Everything keys off `mmio_phys`, `devid`, EFR | Real and synthetic IVRS parse; no MMIO written |
| 2 | Map the MMIO window | Size is EFR-conditional (delta 5) | Window mapped; feature registers decode |
| 3 | Validate EFR/EFR2 | Feature decisions must come from attested bits only | No reserved-bit reads; gates recorded |
| 4 | Allocate device table, command buffer, event log | DTEs and enables need registered buffers | Physically contiguous, below 4 GiB |
| 5 | Program fence DTEs | The table is unsafe until every entry fences | Readback: no V=0 entry remains |
| 6 | Program MMIO registers | Bases and sizes before enable | Readback matches; IOMMUEn still 0 |
| 7 | Enable, event log before IOMMUEn | The first fault must be visible (2.8) | IOMMUEn=1; log armed |
| 8 | Invalidate and completion-wait | Cached DTEs must be flushed before reliance | Completion word observed, no timeout |
| 9 | Proof gate | The Stage A acceptance of the ladder (2.10) | Fenced DMA logs IO_PAGE_FAULT; identity DMA does not |

### 2.2 Step 1 - Discovery

**What discovery yields.** The IVRS root (section 1.2) gives IVInfo; each IVHD
block (section 1.4) gives one IOMMU: `devid`, capability offset, the MMIO base
at header +8, the flags byte (spec Table 89), and `efr_attr`/`efr_reg` on types
11h and 40h. Linux parses exactly this: `iommu->devid/cap_ptr/mmio_phys =
h->devid/cap_ptr/h->mmio_phys` (init.c:1971-1973), then maps the window
(init.c:2017). [S: init.c:1971-1973, init.c:2017]

**Table-sizing input.** Per PCI segment, Linux records `last_bdf` - the highest
DeviceID seen in that segment's IVHD device entries - via `find_last_devid_acpi`
(init.c:1782, used at init.c:633 and init.c:647), and sizes the device table
from it (2.5). [S: init.c:1782]

**QEMU's synthetic IVRS** (section 5): IVinfo 0x00203441, IOAPIC_SB_DEVID
0x00A0, and a dynamic sysbus device with no fixed BDF - so Stage A discovery
must not assume a hardcoded DeviceID. [S: acpi-build.c:1883, amd_iommu.c:2848]

**Acceptance.** A real or synthetic IVRS parses end to end; per-IOMMU records
devid, MMIO base, EFR, segment, and `last_bdf`; nothing has been written to MMIO.

### 2.3 Step 2 - Map the MMIO window

**Size is EFR-conditional.** Type 10h gets the full 0x80000 window only when
`efr_attr` reports performance counters ((0xF << 13) non-zero) and banks ((0x3F
<< 17) non-zero); types 11h/40h only when `efr_reg` bit 9 (PCSup) is set;
otherwise 0x4000 (init.c:1975-1994). [S: init.c:1975-1994] QEMU's window is
0x4000 (`AMDVI_MMIO_SIZE`, amd_iommu.h:370-372) - exactly Linux's no-counters
case, so a 0x4000 map works on both. [S: amd_iommu.h:370-372]

**Acceptance.** The window is mapped and the feature/ID registers decode
(section 1.7 gives the offsets).

### 2.4 Step 3 - Validate EFR

**The gates that matter for this path.** IASup chooses INV_ALL versus
per-device invalidation loops (2.9). HATS bounds the DTE Mode field: "invalid
level encoding in a page table entry, including exceeding limit specified by
MMIO Offset 0030h[GATS, HATS]" is an IO_PAGE_FAULT cause (spec Table 44). GASup
chooses legacy versus guest interrupt remapping (init.c:1985-1987). EFR2
handling per delta 4. Reserved bits are never read. [S: spec Table 44, p139,
init.c:1985-1987]

**Acceptance.** Every feature decision in the driver traces to an attested
EFR/EFR2 bit, recorded once at discovery.

### 2.5 Step 4 - Allocate the three buffers

**Device table.** Zeroed on allocation (`iommu_alloc_pages_sz` allocates a
zeroed page, iommu-pages.h:91-99). Size: `max(roundup_pow_of_two((last_bdf +
1) * DEV_TABLE_ENTRY_SIZE), SZ_4K)`, or `SZ_2M` when forced
(init.c:1792-1800). [S: iommu-pages.h:91-99, init.c:1792-1800]

**Geometry.** 256-bit entries indexed by DeviceID, up to 65,536 entries = 2
MiB; 4 KiB aligned; a multiple of 4 KiB; contiguous unless segmentation is
enabled. The IOMMU reads an entry in two 128-bit transactions or one 256-bit
transaction (spec section 2.2.2, p59) - the torn-read hazard that dictates the
ordered write protocol in 2.6. [S: spec section 2.2.2, p59]

**Zeroed means passthrough.** A zeroed DTE has V=0, and "all addresses are
forwarded without translation" (Table 8 row V=0). Delta 7's inversion is
therefore load-bearing: before IOMMUEn is set, the table must contain fence DTEs
(2.6), not zeros. [S: spec Table 8, p70]

**Out-of-range DeviceIDs are hardware-blocked.** "When the IOMMU is enabled,
any I/O device whose DeviceID is beyond the end of the Device Table is denied
I/O permission (the IOMMU target aborts the access) and all attempted accesses
by such I/O devices are logged when event logging is enabled" (spec section
2.2.2, p59). But the table is rounded up to at least 4 KiB = 128 entries, so
DeviceIDs between `last_bdf + 1` and the table end land on zeroed V=0 entries =
passthrough. That gap is exactly what step 5 closes by fencing every entry in
the table. [S: spec section 2.2.2, p59]

**Command buffer.** 8 KiB, 512 entries, base 4 KiB aligned (MMIO 0008h plus
size field). Ring discipline: the queue checks `left = (head - next_tail) %
CMD_BUFFER_SIZE`; at 32 entries free it polls the head register and gives up
with "Command buffer timeout" (-EIO) (iommu.c:1400-1418). [S: iommu.c:1400-1418]

**Event log.** 16-byte entries; base and length mask at MMIO 0010h; head and
tail reset to zero at enable (init.c:920-946). [S: init.c:920-946]

**Below 4 GiB.** Linux allocates the table with GFP_KERNEL and a comment about
keeping tables below 4 GiB for kdump reuse (init.c:665-685); the minimal path
adopts the same constraint as a hard rule. [S: init.c:665-685]

**Acceptance.** Three contiguous physical buffers, all under 4 GiB, addresses
known; the device table still zeroed (fencing is step 5).

### 2.6 Step 5 - DTE policy, the core decision

**Torn writes are real.** The IOMMU reads a DTE in two 128-bit transactions
(section 2.5), so the write order matters. Linux's `update_dte256` (iommu.c:148-182)
writes upper-then-lower 128 bits when the existing DTE is invalid (V=0) and
lower-then-upper when the new DTE is invalid, under a per-device lock, then
flushes the DTE cache synchronously - the hardware never observes a V=1 DTE with
a half-written body. [S: iommu.c:148-182, spec section 2.2.2, p59]

**Three recipes**, all attested in Linux and the spec:

| Recipe | DTE contents | Spec behavior | QEMU behavior |
|--------|--------------|---------------|---------------|
| Identity (trusted) | V=1, TV=1, IR, IW; Mode=000b; DomainID | "Translation disabled (Access controlled by IR and IW bits. SPA=GPA.)" (Table 7, p69) | `no_remap` path; perms from DTE bits 61/62 (amd_iommu.c:1919-1921) |
| Blocked (Linux's blocked domain) | V=1 only; TV=0; DomainID kept for events | "If the request requires a table walk, the table walk is terminated" (Table 8 row V=1/TV=0, p70); "TV bit not set in Device Table entry for untranslated non-interrupt transaction" is an IO_PAGE_FAULT cause (Table 44, p139) | Silent: `amdvi_page_walk` returns with no event on TV=0 (amd_iommu.c:1903-1911) |
| Fault fence (recommended) | V=1, TV=1, Mode=001b (1 level), TRP -> one shared zeroed 4 KiB page | "Valid bit not set in page table entry" -> IO_PAGE_FAULT; "Access is blocked and an event log entry is created" (Table 44, p139) | Walk reads zeros -> `!IOMMU_PTE_PRESENT` -> `amdvi_page_fault` (amd_iommu.c:1931-1936): event + PCI target-abort status on the IOMMU function (amd_iommu.c:351-361) |

The fault fence is the only recipe that produces event evidence on both QEMU and
real silicon. Linux's blocked recipe is evidence-bearing on real hardware (the
TV-not-set fault cause) but silent in QEMU, which would blind the Stage A proof
gate. [S: spec Table 7, p69; spec Table 8, p70; spec Table 44, p139; iommu.c:2169-2179,
iommu.c:2218-2224, amd_iommu.h:202-219, amd_iommu.c:1903-1936]

**Rejected alternative: Mode=111b (reserved).** Real hardware reports it -
"Mode=111b is reported as an event when V=1 and TV=1" (spec Table 7, p69), and
"reserved paging mode in Device Table entry" is a Table 44 cause (p139) - but
QEMU is silent (`mode >= 7` -> trace only, amd_iommu.c:1914-1918), so it gives
no Stage A evidence. The root pointer is ignored when Mode=111b anyway (spec
Table 7, p69). Mode encodings: 000b translation disabled; 001b-110b 1-6 level
page tables; 111b reserved (spec Table 7, p69). [S: spec Table 7, p69, spec
Table 44, p139, amd_iommu.c:1914-1918]

**Coverage: fence every entry.** The table is fenced from entry 0 to
table_size/32 (a 4 KiB table = 128 entries; a forced 2 MiB table = 65,536).
DeviceIDs beyond the table end are hardware-blocked and logged (section 2.5),
so there is no gap above the table. This is Delta 7's default-deny inversion
stated as policy: "no DTE" is not safe; "fence DTE everywhere, identity only
where proven" is the safe default. Uniform fencing also satisfies the phantom
function rule - "software must replicate Device Table entries such that index
calculations retrieve the correct entries for any phantom function used by the
I/O device" (spec section 2.2.2, p59) - because every entry carries the same
fence. [S: spec section 2.2.2, p59]

**DomainID.** "DomainID must be valid when V=1" (Table 8 software note, p70).
Use a dedicated fence domain ID (example: 0x0FFF, example value) so fenced
faults are attributable at a glance.

**Acceptance.** Readback of every fence DTE; no V=0 entry remains anywhere in
the table when IOMMUEn is set.

### 2.7 Step 6 - Register programming

**MMIO 0000h, device table base and size.** Linux writes `entry =
iommu_virt_to_phys(dev_table)` then `entry |= (dev_table_size >> 12) - 1`, so
the size field holds the table length in 4 KiB units minus one (init.c:384-405).
The base is "bits [51:12] of the 4-Kbyte aligned base address" of the first
level Device Table (spec section 3.4, MMIO Offset 0000h); when segmentation is
not supported or not enabled this register is the base of the single unified
table. [S: init.c:384-405, spec section 3.4]

**MMIO 0008h and 0010h.** Command buffer base and size; event log base and
length mask (sections 1.7 and 1.10). [S: init.c:852-870, init.c:920-946]

**MMIO 0020h/0028h, exclusion range.** QEMU does not enforce exclusion ranges
(section 5), so the minimal path skips them; they are not load-bearing for
Stage A containment. [S: amd_iommu.c:2551-2552]

**MMIO 0018h, control.** Linux derives feature bits from the IVHD flags byte:
HT_TUN_EN, PASSPW, RESPASSPW, ISOC (init.c:2876-2892); PreFSup and IotlbSup are
ignored (Delta 2, corrected). All are optional for the minimal path; IOMMUEn is
set in step 7, never here.

**Acceptance.** Every programmed register reads back; IOMMUEn still 0.

### 2.8 Step 7 - Enable order, and one deliberate deviation

**Linux's per-IOMMU order** (`early_enable_iommu`, init.c:3004-3017):
`iommu_disable` (clears CMDBUF_EN, EVT_INT_EN, EVT_LOG_EN, GALOG_EN, GAINT_EN,
PPRLOG_EN, PPRINT_EN, IOMMU_EN, IRTACHEDIS - init.c:466-497) -> `iommu_init_flags`
-> `iommu_set_device_table` -> `iommu_enable_command_buffer` (disable CMDBUF_EN,
zero head and tail at MMIO 2000h/2008h, re-enable - init.c:836-846) -> GT/GA/XT
(interrupt remapping, section 3) -> `iommu_enable_irtcachedis` -> 2K interrupt
setup -> `iommu_enable` (CONTROL_IOMMU_EN - init.c:430-433) ->
`amd_iommu_flush_all_caches` (init.c:3016). [S: init.c:3004-3017, init.c:466-497,
init.c:836-846, init.c:430-433]

**Then the ENABLED state step** (init.c:3616-3632): allocate the event buffer,
enable it (EVT_LOG_EN - init.c:920-946), then `amd_iommu_init_pci` moves to
PCI_INIT, which calls `amd_iommu_enable_interrupts` (MSI or x2APIC intcapxt,
CONTROL_EVT_INT_EN - init.c:2695-2713), then INTERRUPTS_EN, then INITIALIZED.
Full chain: START -> IVRS_DETECTED -> ACPI_FINISHED -> ENABLED -> PCI_INIT ->
INTERRUPTS_EN -> INITIALIZED (init.c:203-207, init.c:3588-3646). [S: init.c:203-207,
init.c:3588-3646, init.c:3616-3632, init.c:2695-2713]

**The gap.** Between CONTROL_IOMMU_EN and EVT_LOG_EN the IOMMU intercepts but
faults are not logged; QEMU drops them silently while the event log is disabled
(amd_iommu.c:282-284). Linux tolerates the window because its DTEs start as
passthrough - there is nothing to fault. A fence-first design cannot: the first
fenced access must be visible or the proof gate has nothing to prove.

**The deviation.** Enable the event log (MMIO 0010h plus EVT_LOG_EN) before
CONTROL_IOMMU_EN. The two are independent control bits and the spec states no
ordering requirement between them [SM]. Interrupts (EVT_INT_EN plus MSI) follow
immediately, or are replaced by polling in Stage A (2.10).

**Acceptance.** IOMMUEn=1; event log armed; a deliberate fence violation
produces a logged event (step 9).

### 2.9 Step 8 - Invalidate and completion-wait

**Why.** Hardware caches DTEs; after writing the table in memory, a
`INV_DEV_ENTRY` command (02h, data[0]=devid - build_inv_dte, iommu.c:1273-1278)
plus a `COMPLETION_WAIT` (01h) are required before the new DTEs are relied on.
The completion-wait stores a monotonically increasing sequence value
(`++cmd_sem_val`, iommu.c:1447-1455) to the semaphore page the IOMMU writes on
completion (build_completion_wait, iommu.c:1259-1271); software spins on that
word (wait_on_sem, iommu.c:1212-1239 - the timeout trap is section 4). [S:
iommu.c:1259-1278, iommu.c:1447-1491, iommu.c:1212-1239]

**Linux's discipline.** Every DTE update is followed by a per-device sync
flush: `amd_iommu_update_dte` = `update_dte256` -> `clone_aliases` ->
`device_flush_dte` -> `iommu_completion_wait` (iommu.c:214-222). Queueing is
under a raw spinlock with the ring-space check of 2.5 (iommu.c:1400-1445). [S:
iommu.c:214-222, iommu.c:1400-1445]

**Bulk alternative when IASup.** `INV_ALL` (amd_iommu_flush_all,
iommu.c:1596-1604) replaces the loops; without it, Linux loops `INV_DEV_ENTRY`
over 0..last_bdf with one completion wait (iommu.c:1526-1535), flushes the
interrupt remapping table unless irtcachedis (iommu.c:1615-1627), and flushes
per-domain TLBs with a PDE-masked `INV_IOMMU_PAGES` (iommu.c:1541-1555);
`amd_iommu_flush_all_caches` picks the branch (iommu.c:1629-1638). [S:
iommu.c:1526-1555, iommu.c:1596-1638]

**Acceptance.** The completion word is observed with no timeout; the first
fenced probe access faults (step 9 confirms).

### 2.10 Step 9 - The proof gate

**Expected evidence.** IO_PAGE_FAULT, type 02h (Linux `EVENT_TYPE_IO_FAULT`,
amd_iommu_types.h:136; QEMU `AMDVI_EVENT_IOPF = 0x2 << 12`, amd_iommu.h:150);
extraction uses `EVENT_TYPE_SHIFT` 28 / `EVENT_TYPE_MASK` 0xf
(amd_iommu_types.h:133-134); entry format per sections 1.10-1.11. [S:
amd_iommu_types.h:133-136, amd_iommu.h:150]

**QEMU emission path.** Walk failure -> `amdvi_page_fault` (amd_iommu.c:351-361,
which also sets the PCI target-abort status on the IOMMU function) ->
`amdvi_log_event` (amd_iommu.c:280-321): 16-byte little-endian write, tail
advance, EVENT_INT status bit, MSI if evtlog_intr is on; on overflow, EVT_OVF
is set and further events are dropped. [S: amd_iommu.c:280-321, amd_iommu.c:351-361]

**Real silicon.** "Signal interrupt if enabled (see Capability Offset
10h[MsiNum])" (spec Table 44, p139). The Stage A minimal path needs no
interrupt plumbing: poll the event log tail against the head and read the
status register [SM]. Section 3 covers MSI and interrupt remapping properly.

**Gate assertions** (example DeviceIDs are example values):

1. A fenced DeviceID performs DMA -> a decodable IO_PAGE_FAULT appears with the
   matching DeviceID.
2. An identity DeviceID performs DMA -> no fault is logged.
3. Negative control: IOMMUEn=0 -> the same DMA is unrestricted again.
4. A DeviceID beyond the table end -> target abort and a logged event (spec
   section 2.2.2, p59); testable by shrinking the table or by a device with a
   high DeviceID.

This gate is the Stage A acceptance of the section 7 ladder, and the bridge to
section 3 (interrupt remapping for MSI) and section 4 (traps: completion-wait
timeout, event-log overflow, log-before-enable).

### 2.11 What the minimal path excludes

- Real translation for trusted DMA - arena integration; ADR-045's (c1) stays
  software-side and (c2) is this fence.
- Interrupt remapping (section 3); PPR, GA, x2APIC, and guest translation
  (GCR3/GV - the Table 8 GV rows, p70).
- ATS/PRI (the DTE IOTLB and PPR bits, amd_iommu_types.h:346-367) and the
  exclusion range (QEMU does not enforce it - section 5).
- SNP/TIO, and kdump table reuse (`old_dev_tbl_cpy` skips reprogramming the
  device table - init.c:384-405).
- Multi-IOMMU and multi-segment scaling - Linux's per-segment table and
  per-IOMMU buffer model is the reference (init.c:1782-1800).
- 7-level page tables, EFR2, HATDis - gated behind feature bits (Deltas 1, 3,
  4), and RMP fault events (Delta 8).

Each exclusion is a named later step, not forgotten work.

### 2.12 Integration with the isolation state machine (PR #171)

**Today's decision.** IVRS present, or a class 08h/06h PCI function present,
without a driven VT-d driver -> `NotDriven`, isolation-required DMA refused;
neither -> `NoIommu`, arena-only with the notice. [S: dma_isolation_logic.rs
`decide()`]

**The new outcome.** A driven AMD-Vi fence adds a third state for AMD machines:
the machine has an IOMMU and we drive it, so isolation-required DMA is allowed
under fence DTEs plus identity DTEs for proven devices. The decision module
stays pure and host-tested (`tools/dma-isolation-logic-tests`); the new state
slots into the same table, and the IVRS check that today forces `NotDriven`
becomes the input that enables the AMD path.

**Edges.** IVRS present but no IVHD for a segment -> partial discovery; PR
#171 already refuses (`NotDriven`), which is the correct default until step 1's
acceptance passes per segment. An AMD IOMMU function present without an IVRS ->
`NotDriven` via the class-code check; Linux likewise fails `detect_ivrs` and
lands in NOT_FOUND (init.c:3593-3605). Refuse; do not guess. [S:
dma_isolation_logic.rs, init.c:3593-3605]

<!-- APPEND-HERE -->