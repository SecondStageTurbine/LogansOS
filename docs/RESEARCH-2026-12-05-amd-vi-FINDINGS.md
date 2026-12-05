<!-- SPDX-License-Identifier: CC-BY-4.0 -->

# RESEARCH - AMD IOMMU (AMD-Vi): the specification, the containment path, and the traps

> **Read with its fact-check (2026-12-05).** Relay 554 (`Plans/RETURN-2026-12-05-amd-vi-factcheck-jarvis.md`) found
> errors that matter for an implementation: the §2 minimum path admits identity DMA instead of arena-mapping the
> driven device, the IVRS byte fixture is malformed, IVHD 10h/11h carry no ACPI HID entries, and the IVMD and QEMU
> claims overreach. Treat this document as a source map; the fact-check's corrections and its §8 list win where
> they differ. Any AMD-Vi build dispatch cites both.

**Date:** 2026-12-05. **Dispatch:** relay 509 (`Plans/DISPATCH-2026-12-05-relay-509-amd-vi-research.md`), research only, no code. **Branch:** `prometheus/amd-vi-research`.
**Status:** all 8 sections delivered.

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
  extraction; the byte-level detail was resolved in section 4 (B3, "Delta 6 closure") - handle
  0x00 is QEMU's own MADT IOAPIC ID (ACPI_BUILD_IOAPIC_ID = 0x0, acpi-common.h:9) [S]. Also
  noted: QEMU's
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

## 3. Interrupt remapping: the second containment axis

### 3.0 Scope and summary of findings

Section 2 established the DMA containment path: a DTE programmed `V=1, TV=1, Mode=001b` with the page-table root pointer aimed at one shared zeroed page fences every DMA transaction the device attempts, and each violation raises an IO_PAGE_FAULT event. That recipe says nothing about interrupts. A device fenced on DMA can still inject interrupts - MSI writes, and the pin-equivalent LINT0/LINT1/NMI/INIT/ExtInt/SMI messages - unless the DTE's interrupt-control fields say otherwise. Interrupt remapping is therefore a second, independent containment axis, and this section maps it across the specification and the three implementations.

The findings, in brief:

1. **Two independent control planes live in one DTE.** Address translation is governed by `V`, `TV`, `Mode`, and the page-table root pointer (spec Table 8). Interrupt control is governed by `IV`, `IntCtl`, the five pass fields, the interrupt-table root pointer, `IntTabLen`, and `IG` (spec Tables 9 and 10). The specification is explicit that the interrupt portion is keyed off `IV`, not `V`/`TV`: with `V=0` "individual control fields are ignored," and the `V` bit note states that transactions "not intercepted by the interrupt remapping portion of the IOMMU are passed through" and that "the interrupt remapping portion of the Device Table entry is controlled by the IV bit" [S: spec_dte_pt.txt:728-763 (Table 8), :718-727 (TV/V notes), p70].

2. **The spec-sanctioned "block all interrupts" configuration is `IV=1` plus `IntCtl=00b` plus all five pass fields zero.** `IntCtl=00b` target-aborts every fixed and arbitrated interrupt; a zero pass field target-aborts the corresponding LINT0/LINT1/NMI/INIT/ExtInt interrupt. SMI is the exception: there is no SMI pass field in the DTE at all - SMI is controlled by `MMIO 0018h[SmiFLogEn]` and the SMI filter (section 1.3.10), not by the DTE [S: spec_dte_pt.txt:766-832 (Tables 9, 10), p70-71; spec_intremap.txt:77-127 (Table 19), p86].

3. **Linux's "blocked" DTE does not contain interrupts.** `clear_dte_entry()` programs `V=1, TV=0` and leaves `IV=0`. Per Table 9, `IV=0` means "all interrupts are forwarded without remapping," so a Linux-blocked device is fenced on DMA but free to inject interrupts [S: iommu.c:2218-2224; spec_dte_pt.txt:766-774]. This is by design - Linux blocks translation, not interrupts - but it is a containment gap if the reader assumes "blocked DTE" means "fully contained."

4. **Xen takes a containment-first default.** Xen prefills every DTE with `v=true`, `iv=iommu_intremap`, and all control fields zero, so `SysMgt`, `IoCtl`, and `IntCtl` are all in their ABORTED encodings. The in-tree comment states the intent: "Prefill every DTE such that all kinds of requests will get aborted." Xen then sets `iv` last, after a write memory barrier, matching the spec's "last change sets IV=1" ordering rule [S: xen iommu_init.c:1263-1285; iommu_map.c:224-244].

5. **QEMU models remapping at the x86 LAPIC window, not the spec's HyperTransport base.** QEMU intercepts MSI writes to `0xfee00000-0xfeefffff` (the "amdvi-ir" memory region) and remaps them through the IRTE. The specification instead describes remapping of HyperTransport interrupt messages built on the `FD_F800_0000h` interrupt-address base. QEMU has no interrupt-remapping-table cache, so `INVALIDATE_INTERRUPT_TABLE` is a notification no-op, and a failed remap drops the MSI with `MEMTX_ERROR` plus a `TODO` to log the event - whereas spec step 7 of the remap flow requires an IO_PAGE_FAULT event [S: qemu amd_iommu.c:2353-2382, :2789-2790, :1327-1331; spec_intremap.txt:11-21, :64-69, :290-307].

6. **DTE-change ordering is specified, and the implementations follow the `IV=0`-before path.** Section 2.2.2.2 permits interrupt-control changes independently of translation changes, and gives an explicit sequence for the `IV=1`-before case (block via `IntCtl=00b`, update root/`IG`/`IntTabLen`, invalidate the interrupt table, unblock, invalidate the DTE entry). Linux and Xen both attach the remap table while `IV` is still 0 and set `IV=1` in the final write, so they rely on the simpler `IV=0`-before rule; neither implements the full `IV=1`-before reprogramming sequence [S: spec_dte_pt.txt:1001-1068; iommu.c:3355-3375, :3414-3422; xen iommu_map.c:224-244].

The containment consequence for Prometheus is stated up front and defended in 3.8: the section-2 DMA fence recipe is necessary but not sufficient. A DTE that fences DMA but leaves `IV=0` still leaks the interrupt-injection axis. Full containment of one device requires both axes: `V=1, TV=1, Mode=001b` (or `Mode=000b` with `IR=IW=0`) for DMA, and `IV=1, IntCtl=00b`, all pass fields zero, for interrupts - with SMI handled by the filter, not the DTE.

### 3.1 What the specification says: the interrupt message model (section 2.2.5, pp85-93)

Section 2.2.5, "Interrupt Remapping Tables," opens the model on spec page 85:

> "Interrupt messages use a system-reserved address range shown in Table 3. Legacy 'fixed' and 'arbitrated' Message Signaled Interrupts (MSI) are mapped through that address space where they can be remapped by the IOMMU. Startup Int, SMI, LINT0, LINT1, NMI, INIT, and External (ExtInt) interrupts are controlled individually, using the Device Table Entry (DTE) control fields. (See Table 10 and Table 19). The encoding is identical to the MT field definition (e.g., in HyperTransport). When interrupt remapping and interrupt virtualization are active (Section 2.2.8 [Guest Virtual APIC Table for Interrupt Virtualization]), interrupts are remapped using the remapping tables and then posted for delivery to a guest OS. When the SMI filter is active (see Section 1.3.10 [SMI Filter]), upstream SMI requests are controlled through the SMI filter." [S: spec_intremap.txt:11-21, p85]

Two structural facts fall out of that paragraph. First, the interrupt types split into two families with different control paths: the MSI family (fixed, arbitrated) is remapped through an interrupt-remapping table (IRTE), while the pin-equivalent family (Startup Int, SMI, LINT0, LINT1, NMI, INIT, ExtInt) is gated individually by DTE control fields. Second, SMI is called out twice as special - it is referenced to the SMI filter (section 1.3.10), and, as Table 10 later confirms, it has no DTE pass field.

The remap mechanics are described on page 86:

> "The IOMMU remaps HyperTransport addresses for fixed and arbitrated interrupts as shown in the concatenation in Figure 14 on page 87. The offset created by this concatenation corresponds directly to data bits 10:0 in the originating MSI interrupt message. After reading the interrupt remapping table entry, the IOMMU creates a new interrupt message address by OR'ing IRTE[23:2] with bits [63:2] of HyperTransport interrupt address range base (FD_F800_0000h). Interrupt table walks are always coherent." [S: spec_intremap.txt:64-69, p86]

So the lookup index into the per-device interrupt table is MSI data bits 10:0 (11 bits, up to 2048 entries), and the remapped message address is formed by OR-ing IRTE bits 23:2 into the `FD_F800_0000h` HyperTransport interrupt-address base. The `FD_F800_0000h` base is the fabric-side address; the device-visible MSI it originates from is a normal x86 LAPIC-range write. This distinction matters in 3.7, because QEMU intercepts at the device-visible LAPIC window rather than modeling the `FD_F800_0000h` fabric base at all.

Page 86 also carries a forward-compatibility note worth recording: "In previous versions of the IOMMU specification, interrupt types 0010b to 1111b with DM=1 were defined to support interrupt remapping instead of resulting in a target abort. No systems are known to rely on the older remapping behavior." [S: spec_intremap.txt:70-72, p86] The current behavior - target abort for those encodings with DM=1 - is what Table 19 encodes.

**Table 19 (IOMMU Controls and Actions for Upstream Interrupts), spec p86**, is the authoritative dispatch. Reconstructed from the text extraction; the "Controlled by" mappings and the two DM=1b rows are verbatim, while the DM-column cells for the middle rows are not cleanly delimited in the extraction and are marked `X` (don't care) or `0b` per the surrounding prose:

| Interrupt type (MT encoding) | DM | Controlled by |
|---|---|---|
| 0000b Fixed | 0b | DTE and IRTE (Table 7 and Table 20) |
| 0001b Arbitrated | 0b | DTE and IRTE (Table 7 and Table 20) |
| 0010b SMI | X | MMIO Offset 0018h[SmiFLogEn] |
| 0011b NMI | X | DTE[NMIPass] (Table 7) |
| 0100b INIT | X | DTE[InitPass] (Table 7) |
| 0110b ExtInt | X | DTE[EIntPass] (Table 7) |
| 1011b Lint1 | X | DTE[Lint1Pass] (Table 7) |
| 1110b Lint0 | X | DTE[Lint0Pass] (Table 7) |
| 0101b, 0111b, 1000b, 1001b, 1010b, 1100b, 1101b, 1111b (Startup, EOI, EOI, reserved) | X | Target abort |
| 0000b-0001b (Fixed/Arbitrated) | 1b | DTE and IRTE (Table 7 and Table 20) |
| 0000b-1111b (all other types) | 1b | Target Abort |

[S: spec_intremap.txt:77-127, Table 19, p86]

Read against the containment question, Table 19 says: fixed and arbitrated interrupts (DM=0 or DM=1) go through the DTE-and-IRTE path and can therefore be remapped or aborted; SMI bypasses the DTE entirely and is governed by `SmiFLogEn`; NMI, INIT, ExtInt, Lint1, and Lint0 are each gated by a single DTE pass field; and the Startup/EOI/reserved encodings, plus every non-Fixed/Arbitrated type with DM=1, are unconditionally target-aborted. There is no configuration in which a reserved interrupt encoding is delivered - the hardware aborts them regardless of software intent.

### 3.2 DTE interrupt-control fields (Tables 7, 9, 10; pp59-71)

**The DTE splits into two independent halves, gated by two different validity bits.** The device table entry is 256 bits [S: spec_dte_pt.txt:61, p58]. The specification divides it by validity indicator: the `V` bit gates bits [127:1] - the address-translation half (Mode, page-table root pointer, IR/IW) - while the `IV` bit gates the interrupt-remapping half (bits 191:128 - IntCtl, the pass fields, the interrupt-table root pointer). The `V` note is explicit:

> "V: valid. 1=Device table entry bits [127:1] are valid. 0=Device table entry bits [127:1] are invalid and transactions not intercepted by the interrupt remapping portion of the IOMMU are passed through. Note: Interrupt remapping portion of the Device Table entry is controlled by the IV bit." [S: spec_dte_pt.txt:723-726, p70]

and: "The IOMMU reads the entire Device Table entry in either two 128-bit transactions (as defined by the scope of the validity indicators) or a single 256-bit transaction." [S: spec_dte_pt.txt:69-70, p58]

This is the structural reason the two containment axes are independent. A DTE can carry `V=1, TV=1` (translation active) with `IV=0` (interrupts forwarded unmapped), or `V=0` (DMA passed through) with `IV=1` (interrupts remapped). Section 2's DMA fence programs the translation half; interrupt containment programs the `IV` half. Neither implies the other, which is exactly why the section-2 recipe alone does not contain interrupts.

**The interrupt-control fields live in the upper 64-bit word, `data[2]` = DTE bits 191:128.** Linux confirms the layout through its masks: `DTE_IRQ_PHYS_ADDR_MASK = GENMASK_ULL(51,6)` over `data[2]` yields absolute bits 179:134, exactly the spec's interrupt-table root pointer; `DTE_IRQ_REMAP_INTCTL = 2ULL<<60` yields bits 189:188 (IntCtl); `DTE_IRQ_REMAP_ENABLE = 1ULL` yields bit 128 (IV); `DTE_INTTABLEN_MASK = 0xfULL<<1` yields bits 132:129 (IntTabLen). [S: amd_iommu_types.h:314-327; spec_dte_pt.txt:361-432 (Table 7), p63-64]

| Field | DTE bits | data[2] bits | Spec meaning (verbatim abbrev.) |
|---|---|---|---|
| IV | 128 | 0 | "interrupt map valid" |
| IntTabLen | 132:129 | 4:1 | IRTE count, 2^v entries; 1011b=2048; 11xxb reserved |
| IG | 133 | 5 | 1=suppress IO_PAGE_FAULT logging; 0=controlled by IRTE SupIOPF |
| IRT root pointer | 179:134 | 51:6 | SPA of IRTE base; only when IntCtl=10b; 128-byte aligned |
| Reserved | 183:180 | 55:52 | non-zero reported as event when IV=1 |
| InitPass | 184 | 56 | INIT pass-through |
| EIntPass | 185 | 57 | ExtInt pass-through |
| NMIPass | 186 | 58 | NMI pass-through |
| HPTMode | 187 | 59 | host page-table mode hint; reserved when SATSSup=0 |
| IntCtl | 189:188 | 61:60 | fixed/arbitrated interrupt control |
| Lint0Pass | 190 | 62 | LINT0 pass-through |
| Lint1Pass | 191 | 63 | LINT1 pass-through |

[S: spec_dte_pt.txt:361-432, p63-64]

Bits 206:192 are reserved (non-zero reported as an event when IV=1) and bit 207 is `vImuEn` (viommu), so the architecturally meaningful interrupt controls end at bit 191. [S: spec_dte_pt.txt:355-360, p63]

**Table 9 (IV + IntCtl) governs fixed and arbitrated interrupts** [S: spec_dte_pt.txt:766-793, p70-71]:

| IV | IntCtl | Behaviour |
|---|---|---|
| 0 | X | "All interrupts are forwarded without remapping." |
| 1 | 00b | "All fixed and arbitrated interrupts are target aborted." |
| 1 | 01b | "All fixed and arbitrated interrupts are forwarded without remapping." |
| 1 | 10b | "All fixed and arbitrated interrupts are remapped." |
| 1 | 11b | "Behavior undefined." (field text: "11b=Reserved"; note: "IntCtl=11b is reported as an event when IV=1") |

**Table 10 (IV + pass fields) governs LINT0, LINT1, SMI, NMI, INIT, ExtInt** [S: spec_dte_pt.txt:794-832, p71]:

| IV | Pass field | Effect |
|---|---|---|
| 0 | X | "LINT0, LINT1, SMI, NMI, INIT, and ExtInt interrupts are passed through unmapped." (pass fields ignored) |
| 1 | 0b | corresponding interrupt "target aborted by the IOMMU" |
| 1 | 1b | corresponding interrupt "forwarded unmapped" |

with the explicit carve-out: "SMI interrupts are passed through unmapped. There is no pass field to control SMI requests. See instead Section 1.3.10 [SMI Filter]." [S: spec_dte_pt.txt:804-812, p71] SMI is the one interrupt type the DTE cannot contain; it is governed by `MMIO 0018h[SmiFLogEn]` and the SMI filter, independently of IV/IntCtl.

**The containment recipe follows directly from Tables 9 and 10.** To block every interrupt a device can inject, set `IV=1`, `IntCtl=00b` (target-abort fixed/arbitrated), and zero all five pass fields (target-abort LINT0/LINT1/NMI/INIT/ExtInt). This needs no interrupt-remapping table: `IntCtl=00b` aborts before any IRTE lookup, and the pass fields abort the pin-equivalent types directly. SMI is handled separately by the filter. Software must never program `IntCtl=11b` (reserved; reported as an event when IV=1), nor a reserved `IntTabLen=11xxb` (same), nor non-zero reserved bits 183:180 or 206:192 (same). [S: spec_dte_pt.txt:377-381, :412-413, :429-430, :360]

**Linux derives the pass fields from IVHD codes, not from DTE flag masks.** Linux defines no `DTE_FLAG_*` names for the pass fields; instead it defines IVHD device-entry codes that mirror the DTE bit positions exactly: `DEV_ENTRY_INIT_PASS = 0xb8` (184), `DEV_ENTRY_EINT_PASS = 0xb9` (185), `DEV_ENTRY_NMI_PASS = 0xba` (186), `DEV_ENTRY_LINT0_PASS = 0xbe` (190), `DEV_ENTRY_LINT1_PASS = 0xbf` (191). [S: amd_iommu_types.h:229-233] `amd_iommu_make_clear_dte()` ORs the cached IVHD persistent flags into the cleared DTE [S: amd_iommu.h:202-221], so a blocked device inherits firmware's pass-field defaults - but `data128[1]` is zeroed first (amd_iommu.h:210), leaving `IV=0`, which per Tables 9 and 10 means all interrupts are forwarded unmapped. The address-translation half is set separately: `DTE_FLAG_V = BIT(0)`, `DTE_FLAG_TV = BIT(1)`, `DTE_FLAG_IR = BIT(61)`, `DTE_FLAG_IW = BIT(62)`, Mode at bits 11:9, host TRP at bits 51:12 - all in `data[0]`, the half `V` gates. [S: amd_iommu_types.h:346-359]

### 3.3 Interrupt Remapping Table Entries (sections 2.2.5.1-2.2.5.3, Tables 20-23; pp87-93)

**The IRTE is the per-interrupt remapping record.** The DTE's interrupt-table root pointer (bits 179:134) and `IntTabLen` (bits 132:129) define a per-device interrupt remapping table (IRT). The hardware selects one IRTE from that table using the incoming MSI's data bits 10:0 as an offset [S: spec_intremap.txt:64-66, p86]. Linux allocates a free IRT slot (`alloc_irq_index`, iommu.c:3518-3562) and programs that slot index into the MSI data field, so `msg->data = index` [S: iommu.c:3802-3804 (fill_msi_msg), :3830 (irq_2_irte.index)]. The IRTE then carries the vector, destination, and control bits the IOMMU uses to build the remapped message. For 2K-remap devices the MSI address DM bit must be set to 1 regardless of the actual destination mode, "which is signified by the IRTE[DM]" [S: iommu.c:3807-3814].

**The lookup flow (section 2.2.5.2, spec p89)** is a nine-step sequence; the containment-critical step is 7:

> "7. If IRTE[RemapEn]=0, then the interrupt is reported as an IO_PAGE_FAULT event (see Table 44 and Section 2.5.3)." [S: spec_intremap.txt:301-302, p89]

The full flow: (1) the IOMMU receives the upstream interrupt; (2) checks `MMIO 0030h[GASup]/[GAMSup]` and `0018h[GAEn]/[GAMEn]`; (3) selects the 32-bit or 128-bit IRTE format and table stride per Table 21; (4) if 32-bit mode, handles it per section 2.2.5.1; (5) uses the DeviceID to select the DTE; (6) uses the DTE interrupt-table root pointer plus the incoming vector to select an IRTE; (7) if `RemapEn=0`, reports an IO_PAGE_FAULT; (8) if `GuestMode=0`, remaps per Figure 17/Table 22; (9) if `GuestMode=1`, treats it as a guest virtual interrupt per Figure 18/Table 23. [S: spec_intremap.txt:288-309, p89]

So the specification gives two distinct containment outcomes for a non-remappable interrupt: `IntCtl=00b` (DTE-level, target abort before any table lookup - section 3.2) and `RemapEn=0` (IRTE-level, target abort plus an IO_PAGE_FAULT event). The IRTE-level path is the one that produces per-interrupt event evidence; the DTE-level path aborts wholesale and needs no table.

**The 32-bit basic IRTE (Table 20 / Figure 15, `GuestMode=0`)** is the format used when guest virtual APIC is not enabled - the base functionality of section 2.2.5.1:

| Bits | Field | Meaning (verbatim) |
|---|---|---|
| 31:24 | Reserved | - |
| 23:16 | Vector | "Specifies the interrupt vector for the interrupt." |
| 15:8 | Destination | "Specifies the APIC logical or physical address to send the interrupt to." |
| 7 | GuestMode | "Must be zero for IRTE in the format defined by Figure 15." |
| 6 | DM | "1=Logical destination mode. 0=Physical destination mode." |
| 5 | RqEoi | "1=EOI cycle required." (software must reverse-map the vector) |
| 4:2 | IntType | "000b = Fixed. 001b = Arbitrated. 010b - 111b = Reserved." |
| 1 | SupIOPF | "1=Suppress logging when use of this remapping entry causes an IO_PAGE_FAULT. 0=Log event." |
| 0 | RemapEn | "1=Interrupt is remapped. 0=Interrupt is target aborted." |

[S: spec_intremap.txt:137-276 (Figure 15, Table 20), p87-88]

Two notes matter for containment. First, "SupIOPF is meaningful independent of the value of RemapEn" [S: spec_intremap.txt:276, p88] - so even a `RemapEn=0` (aborted) entry controls whether the resulting IO_PAGE_FAULT is logged, gated further by the DTE's `IG` bit (section 3.2): `IG=1` suppresses logging unconditionally, `IG=0` defers to `SupIOPF`. Second, the remapped message address is built by "OR-ing IRTE[23:2] with bits [63:2] of HyperTransport interrupt address range base (FD_F800_0000h)," and "Interrupt table walks are always coherent" [S: spec_intremap.txt:67-69, p86].

**Linux's 32-bit IRTE struct matches Table 20 bit-for-bit.** `union irte { u32 val; struct { u32 valid:1, no_fault:1, int_type:3, rq_eoi:1, dm:1, rsvd_1:1, destination:8, vector:8, rsvd_2:8; } fields; }` maps: `valid` = RemapEn (bit 0), `no_fault` = SupIOPF (bit 1), `int_type` = IntType (bits 4:2), `rq_eoi` = RqEoi (bit 5), `dm` = DM (bit 6), `rsvd_1` = GuestMode (bit 7, always 0 in the basic format), `destination` = Destination (bits 15:8), `vector` = Vector (bits 23:16), `rsvd_2` = Reserved (bits 31:24). [S: amd_iommu_types.h:954-967] Note that Linux renames RemapEn to `valid` and SupIOPF to `no_fault`.

**Linux always programs RemapEn=1 and leaves SupIOPF=0.** `irte_prepare()` zeroes the IRTE, sets vector/int_type/destination/dm, then sets `valid = 1` (RemapEn=1); it never sets `no_fault`, so SupIOPF=0 (log IO_PAGE_FAULT). `irte_activate()` re-asserts `valid = 1` and commits through `modify_irte`/`modify_irte_ga` [S: iommu.c:3645-3657 (irte_prepare), :3675-3689 (activate)]. Linux's only `valid=0` writes are in the IRQ teardown path (`irte_deactivate`, `free_irte`), not a device-containment fence. Linux's interrupt containment, when it wants one, is at the DTE level (IV/IntCtl/pass fields), never by programming RemapEn=0 across a device's table - this is the crux of the deltas in 3.8.

**The 128-bit formats and format selection (Table 21).** When guest virtual APIC virtualization is supported (`MMIO 0030h[GASup]/[GAMSup]`) and enabled (`MMIO 0018h[GAEn]/[GAMEn]`), the IOMMU uses 128-bit IRTEs and picks between two formats by the IRTE's GuestMode bit [S: spec_intremap.txt:244-254, p88]:

- `GuestMode=0`: Table 22 / Figure 17 - a 128-bit remapping format: 127:72 Reserved, 71:64 Vector, 63:16 Reserved, 15:8 Destination, 7 GuestMode=0, 6 DM, 5 RqEoi, 4:2 IntType, 1 SupIOPF, 0 RemapEn (the same control bits as Table 20 in the low byte). [S: spec_intremap.txt:410-481, p90-91]
- `GuestMode=1`: Table 23 / Figure 18 - guest virtual APIC posting: 115:76 GART root pointer, 71:64 Vector[8:0], 63:32 GATag, 15:8 Destination[8:0], 7 GuestMode=1, 6 IsRun, 2 GALogIntr, 1 SupIOPF, 0 RemapEn. [S: spec_intremap.txt:482-576, p91-92]

"Software must program all IOMMUs in a system to use the same size of IRTE" [S: spec_intremap.txt:252-254, p88]. For `GuestMode=1` with `RemapEn=0`, the spec repeats the fault behaviour: "the IRTE contents are ignored by hardware except SupIOPF. When the IOMMU attempts to use the contents of this IRTE, it will generate an IO_PAGE_FAULT" [S: spec_intremap.txt:572-574, Table 23, p92].

**x2APIC (extended destination) support (section 2.2.5.3).** In x2APIC mode, "software must set MMIO 0x18[XTEn]=1 and MMIO 0x18[GAEn]=1. This enables the use of the 128-bit IRTE format with 32-bit destination field. Even if Guest Virtual APIC will not be used, software must set MMIO 0x18[GAEn]=1. In this case, software should set all IRTEs with IRTE[GuestMode]=0." [S: spec_intremap.txt:528-533, p92] Linux implements this with `irte_ga_lo`/`irte_ga_hi`: the high word carries `destination : 8` at bits 127:120 (Destination[31:24]), filled by `APICID_TO_IRTE_DEST_HI(x) = ((x >> 24) & 0xff)` [S: amd_iommu_types.h:1004-1013, :969-970]. "Destination[31:8] are reserved and MSZ when MMIO 0x30[XTSup]=0 or MMIO 0x18[XTEn]=0" [S: spec_intremap.txt:586, p93]. When `MMIO 0x18[IntCapXTEn]=1`, IOMMU-originated interrupts use the XT IOMMU Interrupt Control Registers (`MMIO 0x170-0x180`) instead of the MSI capability registers [:534-536].

**Containment relevance.** The IRTE model gives a per-interrupt containment lever (`RemapEn=0` -> abort plus IO_PAGE_FAULT) finer-grained than the DTE's `IntCtl=00b` (which aborts all fixed/arbitrated interrupts for the device at once). But the spec's coarse containment - section 3.2's `IV=1, IntCtl=00b`, pass fields zero - requires no IRTE at all. Prometheus's design choice, whether to contain at the DTE level (no IRT allocation) or per-IRTE (allocate a 128-byte-aligned table, program `RemapEn=0`), is settled in 3.8. The evidence recorded here: the DTE-level path is simpler (no table allocation, no `IntTabLen` programming) and aborts before any table walk, so it cannot be defeated by a malformed or absent IRTE.

### 3.4 DTE change ordering and invalidation (section 2.2.2.2, pp73-74)

**Ground rules.** "Software should issue invalidate commands after certain types of changes to tables and note that I/O device accesses are neither queued nor throttled by the IOMMU. Software may change the interrupt remapping information independently of the address translation information in a Device Table entry." [S: spec_dte_pt.txt:1003-1007, p73] Two write granularities are sanctioned, each paired with a mandatory invalidation:

- Interrupt half: "Software may change the interrupt remapping information in a Device Table entry with a single 64-bit write. The change must be followed by an INVALIDATE_DEVTAB_ENTRY command when either the value of IV=1b or the value of V=1b before the change." [S: spec_dte_pt.txt:1009-1011, p73]
- Translation half: "Software may change the address translation information in a Device Table entry with a single 128-bit write operation followed by an INVALIDATE_DEVTAB_ENTRY command when either IV=1b or V=1b before the change." [S: spec_dte_pt.txt:1042-1044, p73]

**Ordering when the pre-change state is inert.** IV=0 before: "changes can be made in any order as long as the last change is to set to IV=1b; an INVALIDATE_DEVTAB_ENTRY command is required when the V=1b before the change" [S: spec_dte_pt.txt:1015-1017, p73]. V=0 before (translation): "address translation changes can be made in any order as long as the last change is to set V=1b. An INVALIDATE_DEVTAB_ENTRY command is required if IV=1b before the change" [:1047-1049, p74].

**Ordering when interrupts are already live (IV=1 before).** The specification prescribes a block-first sequence for fixed and arbitrated interrupts, verbatim:

> 1. "Set IntCtl=00b in the Device Table entry to block interrupts; any device-initiated interrupts for the domain are target aborted and, when enabled, logged to the event log."
> 2. "Update the interrupt table root pointer, IG, and IntTabLen."
> 3. "Invalidate the interrupt table if the interrupt table root pointer or IntTabLen was changed (see Section 2.4.5 [INVALIDATE_INTERRUPT_TABLE])."
> 4. "Change IntCtl to cease blocking interrupts from the device (set IntCtl=01b or 10b)."
> 5. "Invalidate the Device Table entry (see Section 2.4.2 [INVALIDATE_DEVTAB_ENTRY])."

[S: spec_dte_pt.txt:1019-1032, p73]

For the legacy pass-through class the sequence collapses: "Update Lint1Pass, Lint0Pass, IntCtl, NMIPass, EIntPass, and InitPass. The setting of IntCtl can be changed at the same time." then "Invalidate the Device Table entry for the device" [:1034-1041, p73]. Step 1 of the first sequence is the containment primitive Prometheus needs: `IntCtl=00b` is a hardware block whose aborts are "logged to the event log" when event logging is enabled.

**Ordering when translation is already live (V=1 before).** Two sub-cases, verbatim:

- TV=0 before: "set values for IW, IR, Mode=000b, and TV=1b (maintaining V=1b), then issue an INVALIDATE_DEVTAB_ENTRY command. If not done as a 64-bit write, the values of TV and V must be in the final change. Note that the DomainID and other values in bits [127:96] are already valid because V=1b." [S: spec_dte_pt.txt:1061-1064, p74]
- TV=1 before: "software must change IW and IR concurrent with or before changing Mode and the values of TV and V must be in the final change. Software then issues an INVALIDATE_DEVTAB_ENTRY command." [:1066-1068, p74]

The TV=1 rule is the identity-to-translation and translation-to-identity transition recipe: revoke read/write permission (IR/IW) before or with the Mode change, never after. Accessed/Dirty caching adds one more rule: "The IOMMU is allowed to cache these bits, so software must issue invalidation commands when it clears the A or D bit in memory." [:1069-1071, p74]

**Linux implements the split-halves model exactly.** The translation half is written by `update_dte256()` under `dev_data->dte_lock` as two 128-bit atomic stores (`amd_iommu_atomic128_set`, i.e. cmpxchg16b) via `write_dte_upper128()` / `write_dte_lower128()` [S: iommu.c:116-135, :148-212]. The interrupt half is written separately by `set_dte_irq_entry()` as a single 64-bit `WRITE_ONCE(dte->data[2], new)` under the same lock - one store setting IRT root pointer, `IntCtl=10b`, `IntTabLen`, and IV=1 together [S: iommu.c:3355-3375]. The driver's own ordering rule, verbatim:

> "IOMMU reads the entire Device Table entry in a single 256-bit transaction but the driver is programming DTE using 2 128-bit cmpxchg. So, the driver need to ensure the following: DTE[V|GV] bit is being written last when setting. DTE[V|GV] bit is being written first when clearing." [S: iommu.c:137-147]

`update_dte256()` branches on the old/new validity and guest-page-table state [S: iommu.c:157-209]:

| Pre-state | Post-state | Write order | Internal flush |
|---|---|---|---|
| old V=0 | any | upper128 then lower128 (V written last) | yes |
| old V=1 | new V=0 | lower128 then upper128 (V cleared first) | yes |
| both V, old no GV | any | upper128 then lower128 | yes |
| both V, old GV | new no GV | lower128 then upper128 | yes |
| both V, both GV, GPT levels differ | - | clear DTE (lower128=0), flush, then upper+lower | twice |
| both V, both GV, same GPT level | - | lower128 only ("no need to disable DTE") | caller |

**The interrupt half is protected from the translation path.** `write_dte_upper128()` preserves the old entry's `data[2]` except bits 55:52, via `DTE_DATA2_INTR_MASK = ~GENMASK_ULL(55, 52)` (absolute bits 183:180, the reserved field), with the comment "Preserve DTE_DATA2_INTR_MASK. This needs to be done here since it requires to be inside spin_lock(&dev_data->dte_lock) context." [S: iommu.c:116-130; amd_iommu_types.h:372] The translation path therefore never clobbers the interrupt configuration the IR subsystem programmed - the software mirror of the specification's "change the interrupt remapping information independently of the address translation information" rule.

**Invalidation plumbing.** `amd_iommu_update_dte()` = `update_dte256()` + `clone_aliases()` + `device_flush_dte()` + `iommu_completion_wait()` [S: iommu.c:214-222]. `device_flush_dte()` queues INVALIDATE_DEVTAB_ENTRY (`build_inv_dte`: `cmd->data[0] = devid`, `CMD_SET_TYPE(cmd, CMD_INV_DEV_ENTRY)` [S: iommu.c:1273-1278, :1508-1515]) for the device, for every PCI DMA alias (`pci_for_each_dma_alias`), and for the reverse alias, plus a full IOTLB invalidation when ATS is enabled [S: iommu.c:1666-1700].

**Initial IVHD flags take a different path.** `set_dev_entry_from_acpi_range()` builds a `dev_table_entry` through `set_dte_bit()` - which maps an absolute DTE bit number to `data[bit >> 6]` bit `bit & 0x3f` [S: init.c:1183-1189] - and `memcpy`s it directly into the device table during early boot, before the IOMMU is enabled, while caching it in `amd_ivhd_dev_flags_list` for `amd_iommu_make_clear_dte()` to restore later [S: init.c:1321-1375; amd_iommu.h:202-221]. The codes confirm the bit-position mapping from 3.2: `DEV_ENTRY_INIT_PASS 0xb8` (184), `EINT_PASS 0xb9` (185), `NMI_PASS 0xba` (186), `LINT0_PASS 0xbe` (190), `LINT1_PASS 0xbf` (191), `IRQ_TBL_EN 0x80` (128 = IV), plus `SYSMGT1 0x68` (104) / `SYSMGT2 0x69` (105) and `NO_PAGE_FAULT 0x62` (98) [S: amd_iommu_types.h:217-235]. The `SysMgt` field (DTE bits 105:104) "Specifies whether device-initiated untranslated memory requests that target the system management address space in Table 3 are blocked, forwarded, or translated by the IOMMU"; `01b` forwards SM messages including INTx untranslated while "Upstream reads or non-posted writes return target abort status" [S: spec_dte_pt.txt:453-466, p65]. Linux applies "erratum 63": when the cached IVHD `SysMgt` value is `01b`, `DTE_FLAG_IW` is force-set in the initial DTE [S: init.c:1356-1358].

**Containment relevance.** Three traps follow directly from this section. (1) Write-without-invalidate: the IOMMU caches DTEs, so a blocking value written to memory but never followed by INVALIDATE_DEVTAB_ENTRY leaves the old policy live in hardware - memory says blocked, hardware says remapped. (2) Torn DTE: because the hardware reads the full 256-bit entry in one transaction, a multi-store non-atomic update can expose a half-old/half-new entry; Linux avoids this with cmpxchg16b per half and V-last/V-first ordering. (3) Permission-revocation order: when moving a live device to a fenced or blocked state, IR/IW (or IntCtl=00b) must land concurrent with or before the Mode/TV change, per the TV=1 rule - revoking translation after the fact leaves a window where the old translation is still authoritative. Linux's own enable path never uses the block-first sequence (it goes straight to the enabled state under the "IV=0 before" and single-64-bit-write rules); the block-first sequence is the specification's procedure for changing a live interrupt configuration, and it is the procedure Prometheus's containment path must follow in reverse.

### 3.5 The Linux interrupt-remapping subsystem (drivers/iommu/amd)

**Domain topology.** Each IOMMU gets one MSI parent domain. `amd_iommu_create_irq_domain()` builds `iommu->ir_domain` via `msi_create_parent_irq_domain()` with `amdvi_msi_parent_ops` (`bus_select_token = DOMAIN_BUS_AMDVI`, `bus_select_mask = MATCH_PCI_MSI`, prefix `"IR-"`, `IRQ_DOMAIN_FLAG_ISOLATED_MSI`), parented on `arch_get_ir_parent_domain()` [S: iommu.c:4298-4317, :4290-4296]. `amd_ir_domain_ops` = select/alloc/free/activate/deactivate [S: iommu.c:4064-4070]. `irq_remapping_select()` claims only IOAPIC and HPET interrupts (`get_ioapic_devid` / `get_hpet_devid`) and returns 0 outright when `!amd_iommu_irq_remap`; PCI MSI/MSI-X reach the domain through the MSI parent framework instead [S: iommu.c:4043-4062]. `get_devid()` maps an allocation request to a DeviceID for IOAPIC, HPET, MSI, and MSI-X alike [S: iommu.c:3778-3792].

**Per-device interrupt tables are allocated lazily.** `alloc_irq_table()` caches one `irq_remap_table` per DeviceID in `pci_seg->irq_lookup_table[]`; before allocating it checks whether the device's PCI alias already has a table and reuses it, and after allocating it installs the same table on every DMA alias via `pci_for_each_dma_alias(set_remap_table_entry_alias, ...)` [S: iommu.c:3450-3516, :3424-3440]. Size follows the guest-IR mode: `get_irq_table_size()` returns `max_irqs * sizeof(u32)` in 32-bit mode and `max_irqs * 16` (two u64 per entry) in GA mode [S: iommu.c:3442-3448]; backing memory comes from `__alloc_irq_table()` with a minimum of `DTE_INTTAB_ALIGNMENT` (128) [S: iommu.c:3395-3412]. `max_irqs` per device comes from `dev_data->max_irqs`, defaulting to `MAX_IRQS_PER_TABLE_512` [S: iommu.c:3897-3898]. The table is created on a device's first interrupt allocation - until then that device's DTE has IV=0 and its interrupts pass through unmapped (Table 9, 3.2).

**The DTE interrupt half is programmed with one 64-bit store.** `set_remap_table_entry()` records the table, calls `set_dte_irq_entry()`, then `iommu_flush_dte()` [S: iommu.c:3414-3422]. `set_dte_irq_entry()` verbatim:

```c
new = READ_ONCE(dte->data[2]);
new &= ~DTE_IRQ_PHYS_ADDR_MASK;
new |= iommu_virt_to_phys(table->table);
new |= DTE_IRQ_REMAP_INTCTL;
new |= iommu_get_int_tablen(dev_data);
new |= DTE_IRQ_REMAP_ENABLE;
WRITE_ONCE(dte->data[2], new);
```

[S: iommu.c:3355-3375] One store sets the IRT root pointer (bits 179:134), `IntCtl=10b` (`DTE_IRQ_REMAP_INTCTL = 2ULL<<60`), `IntTabLen` (`iommu_get_int_tablen()`: `DTE_INTTABLEN_2K` when `max_irqs == MAX_IRQS_PER_TABLE_2K`, else `DTE_INTTABLEN_512` [S: iommu.c:3348-3353; amd_iommu_types.h:314-327]), and IV=1 (`DTE_IRQ_REMAP_ENABLE = 1ULL`, absolute bit 128). This is exactly the "single 64-bit write" the specification sanctions for interrupt-remapping changes, and the trailing `iommu_flush_dte()` supplies the mandatory INVALIDATE_DEVTAB_ENTRY (3.4). The `dte_lock` is taken when the device has `iommu_dev_data`, so the translation path's `write_dte_upper128()` cannot interleave (3.4).

**Index allocation.** `alloc_irq_index()` scans from `table->min_index` for `count` consecutive free entries, with `alignment = roundup_pow_of_two(count)` for MSI and 1 otherwise, and returns `-ENOSPC` on exhaustion [S: iommu.c:3518-3563]. IOAPIC interrupts get a dedicated convention: the first 32 entries are kept free (`table->min_index = 32`, entries 0-31 marked allocated) and the IRTE index equals the IOAPIC pin (`index = info->ioapic.pin`) [S: iommu.c:3904-3922]. Allocation is marked in the table itself: 32-bit mode writes `IRTE_ALLOCATED (~1U)`, GA mode zeroes both halves and sets `hi.fields.vector = 0xff`; `is_allocated` tests `val != 0` (32-bit) or `hi.fields.vector != 0` (GA); clearing zeroes the entry [S: iommu.c:3732-3776].

**IRTE content and the fault-logging choice.** `irq_remapping_prepare_irte()` records `{devid, index + sub_handle}` in `amd_ir_data`, calls `irte_ops->prepare()` with `APIC_DELIVERY_MODE_FIXED`, `apic->dest_mode_logical`, `irq_cfg->vector`, `irq_cfg->dest_apicid`, and fills the cached MSI message [S: iommu.c:3818-3847]. `irte_prepare()` (32-bit): zero the word, set vector, `int_type`, `destination = dest_apicid`, `dm = dest_mode`, `valid = 1` [S: iommu.c:3645-3657]. `irte_ga_prepare()` (128-bit): zero both halves, then `hi.fields.vector`, `lo.fields_remap.destination = APICID_TO_IRTE_DEST_LO(dest_apicid)` (bits 31:8) and `hi.fields.destination = APICID_TO_IRTE_DEST_HI(dest_apicid)` (bits 127:120) - the x2APIC 32-bit destination split from 3.3 [S: iommu.c:3659-3673; amd_iommu_types.h:969-970]. Neither prepare sets `no_fault`: **SupIOPF=0 always**, so per 3.3 the DTE[IG] bit governs and events are logged whenever event logging is on. Remap failures are observable in Linux by construction.

**Lifecycle and invalidation.** Activation (`irq_remapping_activate`) calls `irte_ops->activate()` then `amd_ir_update_irte()` -> `set_affinity()` [S: iommu.c:4014-4029, :4232-4245]. `irte_activate()` sets `valid=1` and calls `modify_irte()`: a plain 32-bit store under `table->lock` followed by `iommu_flush_irt_and_complete()` (CMD_INV_IRT + completion wait) [S: iommu.c:3675-3681, :3610-3627]. The 128-bit path `__modify_irte_ga()` uses `try_cmpxchg128` under `table->lock` with `WARN_ON(!try_cmpxchg128(...))` - "it cannot be updated by the hardware or other processors behind us" - and `modify_irte_ga()` adds the IRT flush [S: iommu.c:3565-3608]. `irte_deactivate()` clears `valid` (RemapEn=0 -> target-abort plus IO_PAGE_FAULT per the specification's 9-step flow, 3.3) and flushes; `free_irte()` clears the allocation marker and flushes [S: iommu.c:3691-3705, :3629-3643]. `irq_remapping_free()` tears down entries and data [S: iommu.c:3988-4007]. One deliberate exception: `amd_iommu_update_ga()` writes vCPU-affinity state through `__modify_irte_ga()` **without** an IRT flush, justified by the comment "Per the IOMMU spec, the Destination, IsRun, and GATag fields are not cached and thus don't require an invalidation to ensure the IOMMU consumes fresh information." [S: iommu.c:4088-4124]

**MSI message composition.** `fill_msi_msg()` sets `msg->data = index` and the fixed remap address (`X86_MSI_BASE_ADDRESS_LOW/HIGH`) - the index in the message data is the offset the specification concatenates into the interrupt-table lookup (bits 10:0 of the HyperTransport address, 3.1) [S: iommu.c:3802-3816; spec_dte_pt.txt:64-72, p86]. The DM quirk, verbatim: "The struct msi_msg.dest_mode_logical is used to set the DM bit in MSI Message Address Register. For device w/ 2K int-remap support, this bit must be set to 1 regardless of the actual destination mode, which is signified by the IRTE[DM]." - so `dest_mode_logical = true` whenever `FEATURE_NUM_INT_REMAP_SUP_2K(amd_iommu_efr2)` [S: iommu.c:3807-3814]. `ir_compose_msi_msg()` hands the cached entry to the device's MSI programming [S: iommu.c:4275-4280].

**Guest-IR mode selection.** `amd_iommu_guest_ir` defaults to `AMD_IOMMU_GUEST_IR_VAPIC` [S: init.c:163] and is demoted in three places: IVHD parsing forces `LEGACY` when the IVHD EFR lacks GASup (Type 10h and Type 11h/40h alike) [S: init.c:1985-1987, :2001-2004]; `check_vapic_support()` forces `LEGACY_GA` when `FEATURE_GAM_VAPIC` (bit 21) is absent or when SNP is enabled without `SNPAVICSUP_GAM` [S: init.c:2232-2250; amd_iommu_types.h:89]; and the boot parameter `amd_iommu_intr=legacy|vapic` overrides [S: init.c:3849-3862]. `iommu_enable_ga()` picks the IRTE format: VAPIC or LEGACY_GA enable `CONTROL_GA_EN` (bit 17) and install `irte_128_ops`; everything else installs `irte_32_ops` [S: init.c:2950-2964; amd_iommu_types.h:173; iommu.c:3849-3867]. XT (x2APIC 32-bit destination) additionally requires GA mode and enables `CONTROL_XT_EN` (bit 50) when the IVHD EFR advertises XTSup [S: init.c:1155-1163, :2006-2007; amd_iommu_types.h:181]. VAPIC mode also enables the GA log and GAM: `iommu_ga_log_enable()` programs MMIO 00E0h (GA log base = phys | `GA_LOG_SIZE_512` = `0x8ULL << 56`), 00E8h (tail), and zeroes the 2040h/2048h head/tail registers, then `CONTROL_GAM_EN` (bit 25) and, under SNP, `CONTROL_SNPAVIC_EN`, finishing with `IRQ_POSTING_CAP` and "Virtual APIC enabled" [S: init.c:972-989, :3126-3141; amd_iommu_types.h:51-52, :68-69, :174, :286-287].

**The KVM-facing guest API.** Three exported symbols drive vAPIC state: `amd_iommu_update_ga()` (vCPU scheduled in -> destination = pCPU APIC ID, `is_run=true`, `ga_log_intr=false`; vCPU off-CPU -> `is_run=false` and `ga_log_intr` as the caller requests, which is how a blocking vCPU gets a wake event) [S: iommu.c:4072-4124]; `amd_iommu_activate_guest_mode()` (rebuilds the entry as `fields_vapic` with `guest_mode=1`, `ga_root_ptr = vapic_addr >> 12`, `ga_vector`, `ga_tag`) and `amd_iommu_deactivate_guest_mode()` (restores `fields_remap`) [S: iommu.c:4126-4186]; `amd_ir_set_vcpu_affinity()` gates all of this on `dev_data->use_vapic`, which `amd_iommu_attach_device()` sets only for `IOMMU_DOMAIN_UNMANAGED` domains [S: iommu.c:4188-4229, :3064-3070]. The 9-step flow of 3.3 (spec_intremap.txt:288-313, p89) is the hardware side of exactly these entry formats: `GuestMode=0` -> Figure 17/Table 22 remap, `GuestMode=1` -> guest virtual interrupt via the GAT lookup (Vector modulo 32, `(Vector/32)<<4`).

**Containment relevance.** (1) IR protection is per-device and lazy: a device that has never allocated an interrupt has IV=0 and unmapped interrupts, so a containment implementation must program IV (or IntCtl=00b) at block time rather than relying on first-use. (2) Every IRTE mutation in Linux is followed by CMD_INV_IRT + completion wait; the only unflushed writer is the affinity fast path, and only because the specification declares Destination/IsRun/GATag non-cached. (3) `SupIOPF=0` everywhere keeps remap faults logged - the observability property section 4's trap bank must preserve. (4) The 2K-IRTE DM quirk (message DM=1 regardless of actual mode) is a hardware-compatibility rule any hand-written MSI producer must replicate. (5) Deactivation writes RemapEn=0, which the specification defines as target-abort plus an IO_PAGE_FAULT event - the hardware-block primitive for interrupts, mirroring IntCtl=00b for the table and IR/IW=0 for DMA.

### 3.6 Event reporting and observability of remap failures

**Event record format.** The specification prose, verbatim: "All events recorded by the IOMMU consist of a 4-bit EventCode together with two operands, which may be respectively 60 and 64 bits long, for a total of 128 bits (16 bytes) per record. Events that are logged because of errors that occur while performing Device Table or page table walks always record the DeviceID and address from the transaction that was being translated." [S: spec_event.txt:139-144, p136]. Figure 51's generic layout, resolved against the Linux decoder and Table 57 (the raw figure extraction is column-interleaved): `+00` = first operand[31:0]; `+04` = EventCode[3:0] at bits 31:28 plus first operand[59:32] at bits 27:0; `+08` = second operand[31:0]; `+12` = second operand[63:32] [S: spec_event.txt:145-157, p136; iommu.c:936-941]. Table 42 assigns the event codes: 0001b ILLEGAL_DEV_TABLE_ENTRY, 0010b IO_PAGE_FAULT (memory transaction or interrupt remapping), 0011b DEV_TAB_HARDWARE_ERROR, 0100b PAGE_TAB_HARDWARE_ERROR, 0101b ILLEGAL_COMMAND_ERROR, 0110b COMMAND_HARDWARE_ERROR, 0111b IOTLB_INV_TIMEOUT, 1000b INVALID_DEVICE_REQUEST, 1001b INVALID_PPR_REQUEST, and 1010b-1111b "Reserved; not used." [S: spec_event.txt:172-232, p137-138]. Linux mirrors every one of them (`EVENT_TYPE_ILL_DEV 0x1` through `EVENT_TYPE_INV_PPR_REQ 0x9`, amd_iommu_types.h:135-143) and additionally defines `EVENT_TYPE_RMP_FAULT 0xd` and `EVENT_TYPE_RMP_HW_ERR 0xe` [S: amd_iommu_types.h:144-145]. [SM] Those two codes fall inside the range Rev 3.06 Table 42 marks reserved; they are SEV-SNP-era extensions (the Linux reporters print `vmg_tag`, a guest VM identifier) and are the only event codes in the driver with no counterpart in this spec revision.

**The IO_PAGE_FAULT entry (Figure 53 / Table 57).** Field layout verbatim: `+00` holds DeviceID[15:0] ("Specifies the DeviceID that caused the Device Table lookup") and PASID[19:16]; `+04` holds the code 0010b at bits 31:28, then flags TR (24), RZ (23), PE (22), RW (21), PR (20), I (19), US (18), NX (17), GN (16), then D/P[15:0]; `+08` holds Address[31:2]; `+12` holds Address[63:32] [S: spec_event.txt:765-801, p146-147; Table 57 :802-889, p146-148]. Three flags matter for interrupt remapping. **I** (bit 19): "1=transaction was an interrupt request. 0=transaction was a memory request." [S: spec_event.txt:874-876]. **PR** (bit 20): "1=transaction was to a page marked as present (including V=1b in DTE) or interrupt marked as remapped (RemapEn=1). 0=transaction was to a page marked not present or interrupt marked as blocked (RemapEn=0)." [S: spec_event.txt:869-873] - so the PR bit is the in-event discriminator between a RemapEn=0 abort and a genuine page fault. **RW** (bit 21) is "only meaningful when PR=1, TR=0, and I=0" [S: spec_event.txt:865-868] - write direction is not reported for interrupt transactions at all. Logging itself is gated: the IOMMU writes the event "as controlled by the SA, SE, IG, and SupIOPF bits" [S: spec_event.txt:756-758]; DTE[IG] suppresses (3.2) and IRTE[SupIOPF] suppresses per-entry (3.3). Two side rules: SMI-filter events are logged with the upstream SMI address and are controlled by `MMIO 0018h[SmiFLogEn]` alone - "the SA, SE, IG, and SupIOPF bits do not affect SMI filter logging" [S: spec_event.txt:759-762]; and "I/O page faults detected for translation requests return a translation-not-present response (R=W=0) to the device and are not logged in the event log." [S: spec_event.txt:763-764]. An interrupt transaction that attempts to use a PASID "is not allowed and the event is logged with I=1, GN=1, and the D/P and PASID[19:16] fields contain the PASID" [S: spec_event.txt:899-900, p148].

**What can raise IO_PAGE_FAULT for interrupts (Table 44, "Interrupt remapping" causes).** Verbatim cause rows: "Interrupt request that addresses an IRTE that is beyond the end of the table." [S: spec_event.txt:332-334, p139]; "Non-zero reserved bit in an IRTE." [:350-351, p140]; "Interrupt request that targets an IRTE with RemapEn=0." [:352-354]; "Interrupt request that targets an IRTE with reserved IntType." [:355-357]; "Interrupt request aborted by entry in Table 10 (Pass fields) or Table 19 (entries causing target abort)." [:358-361]; "Interrupt transaction with PASID." [:362-363]; and the SMI-filter mismatch [:364-366]. The response block for the interrupt-remapping category: "For interrupt transaction, Target Abort transaction. Create event log entry if enabled. Signal interrupt if enabled (see Capability Offset 10h[MsiNum]). Never generated by a command." [S: spec_event.txt:336-340]; the SMI-filter row carries its own response with the `SmiFLogEn` gate [:367-370]. Extraction caveat: Table 44's Cause and IOMMU Response columns interleave in the text extraction; the response block above is quoted verbatim but its one-to-one mapping onto each cause row is inferred except where the text is contiguous. Also in Table 44, under "Memory transaction or interrupt remapping": "DeviceID not in the range specified by the Device Table size." - response "For a translation request, Master Abort transaction. For a memory transaction, Target Abort transaction. ... Create event log entry if enabled." [S: spec_event.txt:371-382, p140]. This is the hardware-block primitive behind section 2's finding that out-of-range DeviceIDs are blocked by hardware while in-range zeroed DTEs are passthrough.

**Malformed IR halves of a DTE are caught at lookup, not at write.** Table 43 (ILLEGAL_DEV_TABLE_ENTRY) lists as causes: "Reserved encoding in the IntTabLen field for a Device Table entry with IntCtl=10b.", "Reserved encoding in the IoCtl field.", and "Reserved encoding in the IntCtl field." - all marked SW-caused, with response "For a translation request or memory access, Target Abort transaction. For a command, abort the command. Create event log entry if enabled." [S: spec_event.txt:242-260, p138]. So writing IntCtl=11b or a reserved IntTabLen is not rejected by the hardware at DTE-write time; the fault surfaces the first time the device generates an interrupt or a DMA request, as a target abort plus a logged event. The 3.4 write ordering (IntCtl=00b before touching the IR half) exists precisely to keep this window closed.

**The Linux decoder.** `iommu_print_event()` extracts `type = (event[1] >> 28) & 0xf`, `devid = event[0] & 0xffff`, `pasid` from `event[0] & 0xf0000 | event[1] & 0xffff`, `flags = (event[1] >> 16) & 0xfff`, and `address = event[3] << 32 | event[2]`, and reads the Control register for context [S: iommu.c:926-942]. The flag bits line up with Table 57 exactly: `EVENT_FLAG_I 0x008` is Table 57's I bit (event[1] bit 19) and `EVENT_FLAG_RW 0x020` is the RW bit (event[1] bit 21) [S: amd_iommu_types.h:150-153]. A zero event code triggers a bounded retry loop ("Did we hit the erratum?" / "No event written to event log") [S: iommu.c:944-952]. Dispatch: IO_FAULT goes to `amd_iommu_report_page_fault()`; ILL_DEV prints the event plus a full DTE dump via `dump_dte_entry()`; RMP_FAULT/RMP_HW_ERR print `RMP_PAGE_FAULT`/`RMP_HW_ERROR` lines with `vmg_tag` [S: iommu.c:954-1008, :770-833]. After logging, the driver zeroes the entry unless SNP is enabled, to work around hardware erratum 732 [S: iommu.c:1010-1017].

**The IO_PAGE_FAULT reporting path - and why IR faults never reach domain notifiers.** `amd_iommu_report_page_fault()` splits on `IS_IOMMU_MEM_TRANSACTION(flags)`, defined as `!((flags) & EVENT_FLAG_I)` [S: iommu.c:835-836, :859]. For memory transactions it first checks `dev_data->domain == NULL` ("Device not attached to domain properly") and otherwise calls `report_iommu_fault()` on the domain, which lets a registered notifier consume or suppress the fault [S: iommu.c:860-874]. For interrupt transactions (I=1) that whole branch is skipped: the fault falls straight through to a rate-limited `pci_err(pdev, "Event logged [IO_PAGE_FAULT domain=0x%04x address=0x%llx flags=0x%04x]\n", ...)` [S: iommu.c:877-885]. Consequence: an IR remap failure - including the RemapEn=0 abort - produces a kernel log line and nothing else. There is no fault callback, no device quarantine hook, and no counter; observability is the log alone.

**Ring mechanics and overflow.** Spec side: writing the Event Log Base Address Register [MMIO 0010h] clears head [2010h] and tail [2018h] to 0; head==tail means empty; the IOMMU increments tail after each write; "The event log is full when all slots but one are used"; on overflow the EventOverflow bit is set in the Status Register [MMIO 2020h] "and any data for new events is discarded"; software "must make space in the event log after an overflow by reading entries (by adjusting the head pointer) or by resizing the log" and may then restart [S: spec_event.txt:56-72, p134]. The restart procedure (2.5.1) is: wait for EventLogRun=0b; write EventLogEn=0b; change registers as necessary; clear EventOverflow (W1C); write EventLogEn=1b with EventIntEn as desired [S: spec_event.txt:104-130, p135]. Linux implements exactly this: `iommu_poll_events()` walks head/tail with `EVTLOG_ENTRY_SIZE 0x10` and writes the advanced head back [S: iommu.c:1020-1035; amd_iommu_types.h:63-64, :250]; `amd_iommu_handle_irq()` loops while the status bits are set, clearing by write-1, running the poll and overflow handlers, then re-reading status as the ERBT1312 workaround ("When re-enabling interrupt (by writing 1 to clear the bit), the hardware might also try to set the interrupt bit ... In this scenario, the bit will be set, and disable subsequent interrupts") [S: iommu.c:1110-1147]; `amd_iommu_restart_log()` checks the run mask, disables log+interrupt, clears the overflow bit, re-enables - the 2.5.1 procedure in code [S: init.c:789-819]. The three log IRQ threads (event, PPR, GA) are chained in `amd_iommu_int_thread()` [S: iommu.c:1149-1185], with the event interrupt enabled by `CONTROL_EVT_INT_EN` in `amd_iommu_enable_interrupts()` [S: init.c:2695-2713].

**The GA log is the fourth ring.** `iommu_poll_ga_log()` walks the guest-interrupt log between MMIO 2040h/2048h and dispatches `GA_GUEST_NR` entries to a registered notifier with the entry's GA tag - the KVM vCPU-wake path referenced in 3.5 - with `amd_iommu_restart_ga_log()` for overflow [S: iommu.c:1056-1093, :1040-1054; init.c:825-830].

**QEMU's encoder (detail deferred to section 5).** `amdvi_encode_event()` places DeviceID at bits 0:15, a 16-bit `info` word at bits 48:63, and the address at 64:127 of the 128-bit record [S: qemu hw/i386/amd_iommu.c:331-346]; the event code lives at `info` bits 15:12 (`AMDVI_EVENT_IOPF (0x2U << 12)`) and the I flag at `info` bit 3 (`AMDVI_EVENT_IOPF_I (1U << 3)`), landing on exactly the Table 57 positions [S: qemu hw/i386/amd_iommu.h:149-151]. Overflow behavior matches the spec: events are discarded once `AMDVI_MMIO_STATUS_EVT_OVF` is set, and a full buffer sets the overflow bit and raises the event MSI if `evtlog_intr` is on [S: qemu hw/i386/amd_iommu.c:280-321]. One fidelity note carried to section 5: `amdvi_page_fault()` unconditionally ORs in the I bit (`info |= AMDVI_EVENT_IOPF_I | AMDVI_EVENT_IOPF`), so every IO_PAGE_FAULT QEMU logs claims to be an interrupt transaction [S: qemu hw/i386/amd_iommu.c:351-361] - under QEMU, Linux therefore never takes the memory-fault notifier path for these events.

**Containment relevance.** (1) The hardware's only IR-failure evidence channel is the event log plus a target abort; with `IG=1`, `SupIOPF=1`, or event logging disabled, a RemapEn=0 abort leaves no trace at all - a containment implementation must own its event-log consumer rather than inherit Linux's. (2) Linux's IR-fault path bypasses `report_iommu_fault()`, so fault-driven quarantine hooks that work for DMA faults do not fire for interrupt faults; the PR and I bits are the only in-band discriminators. (3) Malformed IntCtl/IntTabLen encodings are detected lazily at first transaction as ILLEGAL_DEV_TABLE_ENTRY with a target abort - the 3.4 ordering discipline (block with IntCtl=00b, then rewrite, then invalidate) is what keeps a half-programmed DTE from generating spurious faults. (4) Event-log overflow silently discards entries; ERBT1312 requires the read-back-after-clear dance, and any Prometheus event consumer needs both the overflow check and the 2.5.1 restart. (5) QEMU marks all its IO_PAGE_FAULTs as interrupt transactions (I=1), which changes which Linux code path consumes them - a trap for anyone validating fault handling against the emulated device (section 5).

### 3.7 Interrupt-table invalidation and IRTE update ordering

**The command.** Section 2.4.5, verbatim: "The INVALIDATE_INTERRUPT_TABLE command instructs the IOMMU to invalidate all cached interrupt information for the device, including the guest virtual APIC table base pointer (if cached)." [S: spec_cmd.txt:628-631, p124]. The format is the minimal of the invalidation commands: `+00` holds DeviceID[15:0] (bits 31:16 reserved); `+04` holds the command number 05h at bits 31:28 with the rest reserved; `+08` and `+12` are fully reserved [S: Figure 45 and Table 38, spec_cmd.txt:632-646 p124, :675-695 p125]. Linux mirrors this exactly: `CMD_INV_IRT 0x05` and `build_inv_irt()` which zeroes the 128-bit command, stores the devid in `data[0]`, and sets the type [S: amd_iommu_types.h:201; iommu.c:1380-1385]. This is the command referenced by step (3) of the 3.4 DTE-change procedure ("invalidate the interrupt table if root pointer/IntTabLen changed").

**When the specification requires it.** The IRTE-side analogue of the 2.2.2.2 DTE procedure is section 2.3.2 "Making Guest Interrupt Virtualization Changes": if RemapEn=0 before the change, "changes can be made in any order as long as the last change is to set RemapEn=1"; if RemapEn=1 before the change, software must (1) "Set RemapEn=0 in the entry to disable interrupt virtualization; device-initiated interrupt requests for the DeviceID and vector are processed as IO_PAGE_FAULT events", (2) "Update the fields in the IRTE and invalidate the interrupt table (see Section 2.4.5 [INVALIDATE_INTERRUPT_TABLE])", and (3) "Set RemapEn=1 to virtualize interrupts from the device." [S: spec_cmd.txt:43-60, p115]. Note the built-in observability: while RemapEn=0, in-flight interrupts for that vector generate IO_PAGE_FAULT events (Table 44, 3.6) rather than being silently dropped. Ordering is further constrained by 2.4.11.1: "When an INVALIDATE_IOMMU_PAGES or INVALIDATE_INTERRUPT_TABLE command is received, the IOMMU must ensure that all cache entries associated with any prior INVALIDATE_DEVTAB_ENTRY commands are invalidated from the cache before executing the command." [S: spec_cmd.txt:1104-1116, p132]. And by 2.4.11.2: invalidation commands "are considered complete only when the IOMMU can ensure there are no DMA transactions in flight anywhere in the system fabric that relied on translation cache contents prior to invalidation", with read-response collection, write push-through, and upstream fence/flush required before a subsequent COMPLETION_WAIT executes [S: spec_cmd.txt:1117-1157, p132-133]. The command buffer itself gives no ordering by position: "Although the IOMMU fetches commands in order, it may execute them concurrently. Software may use the COMPLETION_WAIT command when synchronization is required." [S: spec_cmd.txt:94-98, p116].

**The Linux flush path.** Every IRTE content change funnels through `iommu_flush_irt_and_complete()`, called from the three irq-remapping ops: `modify_irte()` (32-bit table store), `modify_irte_ga()`, and `free_irte()` (clears the allocated entry) [S: iommu.c:3596-3643]. The function skips entirely when `iommu->irtcachedis_enabled`; otherwise under `iommu->lock` it takes a monotonic completion-sequence value (`get_cmdsem_val()`), builds a COMPLETION_WAIT command targeting the per-IOMMU semaphore page, queues an INV_IRT for the devid and for every DMA alias (`pci_for_each_dma_alias(pdev, iommu_flush_dev_irt, iommu)`, each queued with `__iommu_queue_command_sync(..., true)`), queues the completion wait last, unlocks, and blocks in `wait_on_sem()` [S: iommu.c:3310-3346, :1447-1450, :1212-1239]. Buffer order is invalidations-then-wait, matching the specification's completion semantics. Queueing itself is bounded: when the command buffer has 0x20 bytes or less free the driver polls the head register with `udelay(1)` and fails with "Command buffer timeout" (-EIO) after LOOP_TIMEOUT iterations [S: iommu.c:1391-1426]; the semaphore wait similarly fails with "Completion-Wait loop timed out" [S: iommu.c:1212-1239]. An async variant exists for bulk paths: `iommu_flush_irt()` queues without waiting, and `amd_iommu_flush_irt_all()` loops devid 0..last_bdf followed by one completion wait [S: iommu.c:1606-1627]. `amd_iommu_flush_all_caches()` uses INVALIDATE_IOMMU_ALL (08h) when `FEATURE_IA` is present and otherwise falls back to the explicit flush-all-DTE / flush-all-IRT / flush-all-TLB sequence [S: iommu.c:1629-1638].

**IRTcacheDis - the escape hatch.** MMIO 0018h bit 59, verbatim: "IRTCachedDis: 1=Disable IRTE caching. When caching is disabled, software may modify IRTEs in memory without issuing INVALIDATE_INTERRUPT_TABLE commands. Writing this register to 1 does not invalidate prior cached IRTEs. Software must invalidate those using appropriate invalidation commands. Software may detect the presence of this feature by checking that this register bit is writable." [S: spec_mmio.txt:214-218, p203]. Linux exposes it as the `irtcachedis` boot parameter [S: init.c:3883-3884]; `iommu_enable_irtcachedis()` sets the bit, reads the control register back, and only then declares `irtcachedis_enabled = true` - detection is purely by writability, as the spec allows [S: init.c:2971-2991]. It is enabled in `early_enable_iommu()` before `iommu_enable()`, cleared by `iommu_disable()`, and re-established in the kdump path around command-buffer re-init [S: init.c:3004-3017, :492, :3055-3080]. When the flag is set, both `amd_iommu_flush_irt_all()` and `iommu_flush_irt_and_complete()` return immediately [S: iommu.c:1620-1621, :3319-3320] - IRTE stores then take effect without any command traffic, but entries cached before the bit was set remain stale until invalidated by other means.

**INVALIDATE_IOMMU_ALL covers IRTEs too.** Section 2.4.8: the command "instructs the IOMMU to clear all address translation and interrupt remapping information from its translation caches for the all DeviceIDs and all Domains", invalidating "cached portions of the Device Table, the guest CR3 table, page directory entries, page table entries, and interrupt remapping entries"; when `MMIO 0030h[IASup]`=0 it is reserved and generates ILLEGAL_COMMAND_ERROR [S: spec_cmd.txt:918-929, p129].

**QEMU.** Command type 05h dispatches to `amdvi_inval_inttable()`, which rejects nonzero reserved bits with an ILLEGAL_COMMAND_ERROR event and otherwise calls `amdvi_intremap_inval_notify_all(s, true, 0, 0)` - a thin wrapper around `x86_iommu_iec_notify_all()`, the KVM interrupt-entry-cache notification - plus a trace point [S: qemu hw/i386/amd_iommu.c:1491-1503, :1563-1564; amd_iommu.h:123]. QEMU models no per-device IRTE cache (interrupt delivery re-reads guest memory through `amdvi_get_irte()`), so the command is effectively a notification no-op. Carried to section 5: invalidation-driven staleness - the exact hazard this section documents - cannot be exercised against the emulated device.

**Containment relevance.** (1) An IRTE rewrite is not atomic with respect to the hardware's interrupt cache: without INV_IRT plus a completion wait, a freed or reallocated vector can keep delivering interrupts to the previous destination - the IRTE-side mirror of the DTE window closed in 3.4. (2) The specification's own update discipline (RemapEn=0 first, then modify, then invalidate, then re-enable) converts the silent-staleness hazard into logged IO_PAGE_FAULT noise during the transition window; a containment implementation should adopt it rather than write live IRTEs in place. (3) IRTCachedDis trades command traffic for a stale-cache caveat and is detectable only by writability; any Prometheus code path that skips invalidation must first confirm the bit took. (4) Ordering guarantees come only from COMPLETION_WAIT semantics - the buffer executes concurrently - so a Linux-style flush must keep invalidations ahead of the wait in the buffer and block on the semaphore outside the queue lock. (5) Because QEMU's INV_IRT is a no-op, the trap bank (section 4) must plan real-silicon validation for stale-IRTE behavior, and section 5 should record the fidelity gap explicitly.

### 3.8 Deltas and containment synthesis

**Deltas, continuing the numbering of section 1.12.**

**Delta 9 - QEMU never logs an event for a failed interrupt remap.** The specification requires one: step 7 of the remap flow says "If IRTE[RemapEn]=0, then the interrupt is reported as an IO_PAGE_FAULT event" [S: spec_intremap.txt:301-302, p89], and Table 44's response block requires "Create event log entry if enabled. Signal interrupt if enabled" [S: spec_event.txt:336-340, p139]. QEMU target-aborts the interrupt - `trace_amdvi_ir_target_abort("RemapEn is disabled")` and `-AMDVI_IR_TARGET_ABORT` on both the 32-bit and guest-aware paths [S: qemu amd_iommu.c:2080-2082, :2143-2145] - but the failure path in the MSI write handler carries the comment `/* TODO: log the event using IOMMU log event interface */`, emits only `error_report_once("failed to remap interrupt from devid 0x%x")`, and returns `MEMTX_ERROR` [S: qemu amd_iommu.c:2371-2375]. Consequence: the event-log evidence channel for the interrupt axis is dead in emulation; any consumer (Linux today, Prometheus later) sees no IO_PAGE_FAULT for a blocked or broken IRTE. QEMU's IV handling is consistent, for contrast: `IV=0` forwards the interrupt without remapping, matching Table 9's `IV=0/X` row [S: qemu amd_iommu.c:2243-2251; spec_dte_pt.txt:766-774, p70].

**Delta 10 - QEMU's remap intercept point is the xAPIC MSI window, not the specification's HyperTransport interrupt base.** The specification describes remapping of interrupts in the system-reserved address range, with the new address formed by "OR-ing IRTE[23:2] with bits [63:2] of HyperTransport interrupt address range base (FD_F800_0000h)" [S: spec_intremap.txt:11-21 p85, :64-69 p86]. QEMU instead registers a memory region named "amdvi-ir" covering `AMDVI_INT_ADDR_FIRST 0xfee00000` and reconstructs the message address as `addr + AMDVI_INT_ADDR_FIRST` [S: qemu amd_iommu.h:264; amd_iommu.c:2787-2791, :2361]. Functionally equivalent for MSI-shaped tests, but no HyperTransport-base composition is modeled, and the legacy path additionally rejects `GuestMode=1` IRTEs with `error_report_once("guest mode is not zero")` [S: qemu amd_iommu.c:2085-2087, :2148-2150] - guest interrupt virtualization cannot be exercised against the emulated device at all.

**Delta 11 - QEMU marks every logged IO_PAGE_FAULT as an interrupt transaction.** `amdvi_page_fault()` unconditionally ORs `AMDVI_EVENT_IOPF_I` into the event's flag word [S: qemu amd_iommu.c:351-361; amd_iommu.h:151]. Per Table 57 the `I` bit is the interrupt-vs-memory discriminator, and Linux routes on it: `IS_IOMMU_MEM_TRANSACTION(flags)` gates the domain-notifier path, while `I=1` events get only the rate-limited `pci_err` line [S: iommu.c:835-836, :859-885]. The emulation therefore inverts the DMA axis's evidence semantics: every emulated fault looks like an interrupt fault, and the memory-fault consumer path never fires. This is the QEMU-side companion to Delta 9 - the event log exists, but neither interrupt faults nor their `I`-bit meaning survive it faithfully.

**Delta 12 - QEMU has no IRTE cache, so invalidation is unobservable.** `amdvi_inval_inttable()` rejects nonzero reserved bits and otherwise calls `amdvi_intremap_inval_notify_all()`, a thin wrapper around `x86_iommu_iec_notify_all()` - a KVM notification, not a cache operation [S: qemu amd_iommu.c:1491-1503, :1327-1331]. Interrupt delivery re-reads guest memory through `amdvi_get_irte()` on every MSI. The specification's IRTCachedDis bit and the INVALIDATE_INTERRUPT_TABLE command exist precisely because real hardware caches IRTEs; the stale-IRTE hazard documented in 3.7 - and the RemapEn=0-first update discipline of section 2.3.2 that mitigates it - cannot be exercised against the emulated device. Carried to section 5's fidelity ledger.

**Synthesis: the two-axis containment recipe.** The claim stated up front in 3.0 now has its defense: the section-2 DMA fence is necessary but not sufficient. Full containment of one device requires both axes programmed in its DTE.

1. **DMA axis** (section 2): `V=1, TV=1, Mode=001b`, page-table root pointing at one shared zeroed page; every attempted transaction raises a logged IO_PAGE_FAULT on both QEMU and real silicon [SM: derived in 2.6; Delta 7's inversion means unprogrammed DeviceIDs are permissive, so every device entry must be programmed, not merely omitted].
2. **Interrupt axis**: `IV=1, IntCtl=00b`, and all five pass fields (`InitPass, EIntPass, NMIPass, Lint0Pass, Lint1Pass`) zero [S: Tables 9 and 10, spec_dte_pt.txt:766-832, p70-71]. No interrupt table is needed: the IRT root pointer is consulted only when `IntCtl=10b` ("a valid interrupt table root pointer must be present" otherwise not meaningful) [S: spec_dte_pt.txt:371-381, p63-64], so `IntCtl=00b` target-aborts fixed and arbitrated interrupts before any table access. SMI is the one interrupt the DTE cannot block - there is no SMI pass field, and the only lever is the SMI filter plus `MMIO 0018h[SmiFLogEn]` (section 1.3.10) [S: spec_intremap.txt:77-127 (Table 19), p86; spec_dte_pt.txt:794-812 (Table 10), p71]. Keep `IG=0` so the aborts are logged as evidence rather than suppressed [S: spec_dte_pt.txt:399-404, p64]. [SM: whether an `IntCtl=00b` abort specifically emits an IO_PAGE_FAULT rests on reading Table 44's cause "Interrupt transaction aborted by an entry in Table 10 (Pass fields) or Table 19" together with Table 19's fixed/arbitrated row naming "DTE and IRTE" as the controlling entries - IntCtl is a DTE field - but the extracted table cells interleave, so treat exact emission for this case as unconfirmed until real silicon; pass-field aborts are explicitly listed and are safe.]
3. **The implementations diverge here, and the divergence matters.** Linux's "blocked" DTE (`clear_dte_entry()`: `V=1, TV=0`, `IV=0` untouched) fences DMA but forwards interrupts - a Linux-blocked device is not contained on the interrupt axis [S: iommu.c:2218-2224]. Xen's prefill is the closest existing model to this recipe: every DTE prefilled with all control fields in their aborted encodings ("Prefill every DTE such that all kinds of requests will get aborted"), `iv` set last after a write barrier - but Xen gates the interrupt axis on its `iommu_intremap` option, whereas a containment driver should make it unconditional [S: xen iommu_init.c:1263-1285; iommu_map.c:224-244].
4. **Evidence ownership.** Prometheus must consume the event log itself. Linux's interrupt-fault path bypasses domain notifiers entirely (`I=1` events reach only the rate-limited `pci_err`), so any containment consumer that relies on the notifier API will see DMA faults and miss interrupt faults [S: iommu.c:877-885]. The consumer must decode the `I` and `PR` bits (Table 57), handle log overflow per section 2.5.1 (clear `EventOverflow` W1C, drain, re-enable), and apply the ERBT1312 read-back workaround around the tail clear [S: spec_event.txt:104-130 p135; iommu.c:1132-1144].
5. **Ordering discipline.** Any transition that touches the interrupt half of a live DTE follows section 2.2.2.2 (3.4): with `IV=0` before, make all changes and set `IV=1` last; with `IV=1` before, block via `IntCtl=00b`, update, invalidate the interrupt table if one was in use, unblock, then INVALIDATE_DEVTAB_ENTRY [S: spec_dte_pt.txt:1009-1041, p73-74]. IRTE rewrites in a populated table follow section 2.3.2's RemapEn=0-first sequence with INV_IRT plus COMPLETION_WAIT (3.7) [S: spec_cmd.txt:43-60, p115]. Commands execute concurrently; only the completion wait synchronizes [S: spec_cmd.txt:94-98, p116].
6. **Validation split.** QEMU can smoke-test DTE and `IV` programming and the `IV=0` forward path, but Deltas 9-12 remove the evidence and staleness axes from emulation: interrupt-fault events, stale-IRTE behavior, `I`/`PR` discrimination, and guest-mode IRTEs are all untestable there. Real silicon - the operator's ThinkPad T14 Gen 1 AMD (Renoir) target carried over from the 2026-12-04 bare-metal research - is required to confirm the interrupt axis end to end. Deltas 9-12 and this split are carried into sections 4 (trap bank) and 5 (QEMU fidelity).
7. **Relation to the existing driver.** Prometheus's iommu driver today is DMA-only: identity and fence domains, no interrupt remapping (ADR-050). The two-axis recipe extends the fence-domain concept rather than replacing it - Delta 7's "containment is programmed, not inherited" applies to both axes, and a fence DTE that leaves `IV=0` still leaks interrupt injection. The PR #171 isolation state machine gains a second per-device axis to program; Delta 8's RMP event codes (0xd/0xe) stay out of scope, as they are SEV-SNP-era additions outside Rev 3.06 semantics.

## 4. Trap bank: documented failure modes and their discriminators

### 4.0 Scope, method, and one premise correction

A *trap* here means a failure mode in which the IOMMU, or the firmware description
of the IOMMU, is configured such that the containment outcome diverges from intent
- usually silently. Each trap is given in three parts: the mechanism (what breaks,
with source), the symptom (what an operator or a driver observes), and the
discriminator (the minimal check that attributes the failure to a layer - firmware
table, silicon erratum, driver policy, or emulator gap). Traps are organized into
five families: A - the IOMMU is absent or rejected before anything is parsed (4.1);
B - wrong or missing IVRS device entries (4.2); C - firmware left the IOMMU
enabled (4.3); D - the command buffer (4.4); E - the event log and silicon errata
(4.5), plus a synthesis with a discriminator table and the real-silicon validation
plan that section 3.8 asked for (4.6). Every item named in the dispatch brief maps
onto a family: "IOMMU disabled in firmware setup" and wrong or missing IVRS
entries -> A and B; aliases and special devices such as the IOAPIC and HPET -> B;
command-buffer completion-wait -> D; event-log overflow -> E; the Ryzen 2000
quirks -> the premise correction below.

Evidence for this section: the pinned Linux clone (`drivers/iommu/amd/init.c`,
`iommu.c`, `quirks.c`), the pinned QEMU clone (`hw/i386/acpi-build.c`,
`acpi-common.[ch]`, `amd_iommu.c`), and specification 48882 Rev 3.06 sections
2.3-2.5, the IOMMU Control Register (pp206-207), and the IVRS chapter (pp276-281
and pp291-292; Tables 86, 104, 105, 106). Delta numbering continues from section
3: this section adds Deltas 13-17 and closes Delta 6 (recorded at 1.12) at B3 in 4.2.
Section 3.8 left two debts here: a real-silicon validation plan for Deltas 9-12
(delivered at 4.6) and the instruction to "carry the quirks concept forward"
(delivered below and in B3).

**Premise correction - "the Ryzen 2000 quirks".** The dispatch item for this
section names Ryzen 2000 quirks. Linux's AMD-Vi quirk surface is
`drivers/iommu/amd/quirks.c` - 105 lines, entirely under `CONFIG_DMI`
[S: quirks.c:1-105]. It contains exactly three quirk sets and four DMI matches,
and none is keyed to a Ryzen 2000 CPU:

- `ivrs_ioapic_quirks[][3]` (quirks.c:27-45): DELL_INSPIRON_7375 maps IOAPIC id 4
  to devid 0xa0 and id 5 to 0x2 (the in-tree comment gives the equivalent command
  line `ivrs_ioapic[4]=00:14.0 ivrs_ioapic[5]=00:00.2`); DELL_LATITUDE_5495 maps
  id 4 to 0xa0; LENOVO_IDEAPAD_330S_15ARR maps id 32 to 0xa0 [S: quirks.c:27-45].
- The DMI match table (quirks.c:57-99) adds a fourth machine that reuses an
  existing workaround: the Acer Aspire A315-41 rides on the Dell Latitude 5495
  entry, and the ideapad 330S-15ARR is matched by `DMI_PRODUCT_NAME "81FB"`
  rather than by a product-family string [S: quirks.c:57-99].
- Every entry funnels into the same transformation: `ivrs_ioapic_quirk_cb`
  (quirks.c:47-55) loops over the machine's row calling
  `add_special_device(IVHD_SPECIAL_IOAPIC, i->id, &devid, 0)` - the trailing
  argument is `cmd_line` (0), so a user-supplied `ivrs_ioapic=` override always
  wins over the quirk (init.c:1383-1418). The applier is
  `amd_iommu_apply_ivrs_quirks()`, a bare `dmi_check_system()`
  [S: quirks.c:47-55, :101-104].

The pinned clone is depth-1 and cannot show history, so the file's commit log was
queried through the GitHub API: only two commits have ever touched `quirks.c` -
`a45627baa7` ("iommu/amd: Include PCI segment ID when initialize IOMMU") and
`ad8694bac4` ("iommu/amd: Move AMD IOMMU driver into subdirectory"). No
Ryzen-2000-specific quirk exists in the file's history [SM: history query via
api.github.com, run 2026-12-05].

What survives of the premise is the quirk *class*, and it is load-bearing:
firmware that reports the IOAPIC under a nonstandard MADT id, or the southbridge
under a nonstandard DeviceID, breaks the Type 72 -> interrupt-remapping gating
chain (B4 in 4.2), and the kernel's answer on affected machines is exactly this table
plus the `ivrs_ioapic=` command-line override (init.c:3903-3936, cited in
Delta 6). Two of the four matched machines - the Latitude 5495 and the ideapad
330S-15ARR - are AMD mobile platforms, which is the closest thing in-tree to
"Ryzen laptop quirks". The operator's ThinkPad T14 Gen 1 AMD (Renoir, carried
over from the 2026-12-04 bare-metal research) has no entry; if its firmware
misreports the SB IOAPIC, the field remedy is the command-line override, not a
driver change [SM].

### 4.1 Trap family A - the IOMMU is absent or rejected before anything is parsed

Family A traps all terminate before a single IVHD block is parsed. The arbiter is
`state_next()` (init.c:3588-3615): from `IOMMU_START_STATE` it evaluates, in this
order, (1) the kernel command line, (2) the SME gate, (3) the presence of the IVRS
table; only a table that passes all three reaches `IOMMU_IVRS_DETECTED`, which runs
`early_amd_iommu_init()` - a second table fetch plus the CMPXCHG16B and checksum
gates (init.c:3607-3610). The order matters for attribution: an SME-blocked
machine reports A5 even when no IVRS exists, and a CMPXCHG16B failure (A7) is only
reachable when the table is present. Most Family A traps speak up in dmesg; the one
that does not is A1 (Delta 13).

**A1 - No IVRS table: the observable form of "disabled in firmware setup".** When
the firmware setup toggle is off, or the platform simply omits the table, ACPI has
nothing to hand over: `acpi_get_table("IVRS", 0, ...)` returns `AE_NOT_FOUND`,
`detect_ivrs()` returns false *with no log line at all* (init.c:3475-3477), and
`state_next()` maps that to `IOMMU_NOT_FOUND` with `ret = -ENODEV`
(init.c:3600-3602). The second fetch in `early_amd_iommu_init()` repeats the silent
`-ENODEV` (init.c:3340-3342). The symptom is the *absence* of AMD-Vi lines in
dmesg. The firmware toggle itself is never visible from the OS - the observable
consequence is the missing table, and the kernel treats it as "no IOMMU here", not
"an IOMMU was switched off" [SM]. Discriminator: the ACPI table directory
(`/sys/firmware/acpi/tables/IVRS`); absent table plus silent dmesg is A1.

**A2 - Corrupt IVRS: the checksum rule.** The spec's IVRS header field table has a
"Check" field at offset 09h, 1 byte: "Checksum of entire structure must equal
zero" [S: spec_ivrs.txt:147-150, p278]. Linux validates it early - the in-tree
comment reads "Validate checksum here so we don't need to do it when we actually
parse the table" (init.c:3355-3358) - via `check_ivrs_checksum()`, which sums
`table->length` bytes and on a nonzero result emits `pr_err(FW_BUG "IVRS invalid
checksum\n")` and returns `-ENODEV` (init.c:608-622). The symptom is one
unambiguous dmesg line; the `FW_BUG` tag means the kernel blames the firmware, not
itself. Discriminator: recompute the byte sum over the fetched table; a nonzero sum
plus the FW_BUG line is A2.

**A3 - The table exists but ACPI refuses to hand it over.** Any `ACPI_FAILURE`
other than `AE_NOT_FOUND` (a bad region mapping, an ACPI subsystem error) prints
`"IVRS table error: %s"` with the decoded exception string and returns `-EINVAL` /
false (init.c:3343-3347; `detect_ivrs()` repeats the same handling at
:3478-3481). The symptom is a dmesg line naming the ACPI exception. Discriminator:
the exception string - this is an ACPI-layer or firmware-region problem, not an
IOMMU problem.

**A4 - Hardware blacklist: Stoney Ridge graphics.** After releasing the table,
`detect_ivrs()` scans PCI bus 0 functions 0-31 device 0 via
`read_pci_config(0, i, 0, 0)`; a vendor 0x1002 / device 0x98e4 hit (the Stoney
Ridge APU's graphics function) triggers the comment "Don't use IOMMU if there is
Stoney Ridge graphics" and `pr_info("Disable IOMMU on Stoney Ridge\n")` -> false
(init.c:3489-3498). Note the level: `pr_info`, not `pr_err` - this is deliberate
policy, not a firmware complaint. The `amd_iommu=force_enable` option
(init.c:3873-3874) short-circuits the scan (init.c:3486-3487). Discriminator: the
dmesg line plus `lspci -nn` showing 1002:98e4. The scan covers only bus 0,
function 0 of each device - a Stoney Ridge part behind a bridge escapes it [S:
the scan loop, init.c:3490-3498].

**A5 - SME active with insufficient microcode (Family 17h).**
`amd_iommu_sme_check()` (init.c:3792-3809) passes unless the host has memory
encryption active *and* the CPU is Family 17h; in that combination it requires
microcode `>= 0x08001205` or within `[0x08001126, 0x080011ff]`, and otherwise
emits `pr_notice("IOMMU not currently supported when SME is active\n")`.
`state_next()` maps false -> `IOMMU_INIT_ERROR`, `-EINVAL` (init.c:3597-3599).
Note the level again: `pr_notice` - a policy statement, not a firmware bug. This
gate is about legacy Family 17h SME, not about SNP; the SNP event codes 0xd/0xe
are a separate matter (Delta 8, 3.8). Discriminator: the dmesg line plus CPUID
family 0x17 plus SME active plus the running microcode revision.

**A6 - The kernel command line disables the IOMMU.** `amd_iommu=off` sets
`amd_iommu_disabled = true` (init.c:3875-3876), and the first check in
`state_next()` - `no_iommu || amd_iommu_disabled` - maps to
`IOMMU_CMDLINE_DISABLED` with `-EINVAL` (init.c:3594-3596). The same parse loop
handles the sibling options: `fullflush` (deprecated, maps to
`iommu_set_dma_strict`, init.c:3870-3872), `force_enable` (:3873-3874),
`force_isolation` (:3877-3878), and `pgtbl_v1`/`pgtbl_v2` (:3879-3882). The
symptom is total dmesg silence *even though the table is present and healthy*.
Discriminator: `/proc/cmdline`. Containment note: this gate fires before the SME
gate and before the table check, so on a kernel booted with `amd_iommu=off` the
firmware state is unobservable from inside - the trap bank must not conclude "no
IOMMU in firmware" from a disabled kernel.

**A7 - CMPXCHG16B missing.** `early_amd_iommu_init()` gates on
`X86_FEATURE_CX16`: `pr_err("Failed to initialize. The CMPXCHG16B feature is
required.\n")` -> `-EINVAL` (init.c:3349-3353). The driver states the requirement
but not the reason. Because this gate sits behind `IOMMU_IVRS_DETECTED`, a
machine with both a missing CX16 *and* no IVRS reports A1's silence, not this
line - a small ordering trap of its own. Discriminator: the dmesg line;
CPUID.1:EDX[26] (CX16).

**A8 - QEMU: the device simply does not exist.** QEMU creates an AMD-Vi device
only when the command line asks for one; the q35 machine merely permits the IOMMU
devices to be created dynamically (pc_q35.c:367-368). Without `-device
amd-iommu`, guest firmware finds no IOMMU, emits no IVRS, and the guest falls
into A1 - the emulator's absence trap surfaces as the firmware's absence trap,
indistinguishable from inside. The device types are "amd-iommu" (sysbus) and
"AMDVI-PCI" (PCI) (amd_iommu.h:310, :313). Discriminator: must come from outside
the guest - the QEMU command line or the QOM tree.

**Delta 13 - Absence is silent.** The `AE_NOT_FOUND` paths log nothing
(init.c:3340-3342, :3475-3477); only A2 (checksum), A3 (ACPI error), A4
(Stoney Ridge, `pr_info`), A5 (SME, `pr_notice`), and A7 (CX16) speak up. An
operator, or a containment driver, learns that the IOMMU is missing solely from
the absence of log lines - which is indistinguishable from "the driver never ran"
or "the kernel predates AMD-Vi support". Consequence for LogansOS: the discovery
step (2.2) must log its own negative result ("no IVRS table found"), otherwise the
single most common field failure - the firmware setup toggle - leaves no trace at
all. And per A8, in emulation the same silence covers two different causes (no
device, no table); the discriminator has to come from outside the guest.

### 4.2 Trap family B - wrong or missing IVRS device entries

Family B traps exist after the table has passed Family A's gates: the IVRS is
present, checksummed, and of a supported type - but its device entries are wrong,
missing, or misleading. The specification is unusually prescriptive about what an
IVHD must enumerate (B0 below), and that prescriptiveness is what makes these
traps documentable. The Linux parse path and the QEMU build path bracket the
failure space from opposite directions: Linux is lenient where the spec is strict
(a missing entry silently becomes an unmanaged device, B1), while QEMU is strict
where the spec leaves room (a bus walk that always produces alias coverage,
falling back to a single ALL entry only when no aliases are present,
acpi-build.c:1906-1923).

**B0 - What the spec requires (pp280-281, 292).** Eight rules, verbatim
(curly quotes from the extraction straightened; sic markers preserved):

1. **Coverage.** "All peripherals that can generate transactions processed by an
   IOMMU must be defined in the IVHD." (spec_ivrs.txt:269, p280). Reinforced
   twice more: "All possible Device IDs must be defined, whether the DeviceID is
   actually populated or not." (:279-281, p280), and an Implementation Note that
   spans a page break: "all DeviceID values served by an IOMMU must be reported
   in an IVHD block including DeviceIDs not yet populated (including, but not
   limited to, virtual functions and empty hot-plug slots)." (:288-290 + :332,
   pp280-281).
2. **One exemption.** "If a given DeviceID exists but can generate neither DMA
   nor interrupts (ever), it need not be listed in the IVHD block."
   (:284-285, p280).
3. **Aliases must be listed.** "A DeviceID used as an alias must be included in
   the device list (either 'select' or 'range')." (:285-286, p280); "For
   peripherals that use source identification other than their own DeviceID,
   alias entries must be used." (:341-342, p281); and the rationale on p292: "An
   Alias device type entry is used for each peripheral that does not use its own
   DeviceID information in bus transactions. For example, peripherals downstream
   of a bridge device that use the DeviceID of the bridge must have a
   corresponding Alias Select or Alias Start of Range entry to inform system
   software which IOMMU Device Table entry will be used for translation
   information." (:1256-1259).
4. **No overlap.** "When an Alias device type entry is used, the IVHD block
   cannot contain a device type entry of type 1 (ALL), 2 (Select), or 3 (Start
   of Range) that includes the same peripherals." (:1260-1261, p292).
5. **Packing order.** "If a mixed format IVRS includes both fixed length and
   variable length device entries, the fixed length device entries must appear
   first in the data structure, followed by the variable length device entries."
   (:274-276, p280).
6. **One segment group.** "An IOMMU and the peripherals it serves must be on the
   same PCI Segment Group defined in the IVHD block. At this time, only PCI
   Segment Group 0 is supported." (:342-343, p281).
7. **Ranges are paired and inclusive.** "When a IVHD device entry defines the
   start of a range, a second device entry, immediately following the first,
   defines the end of the range. The range definition is inclusive of the first
   and last device specified." (:336-338, p281; "a IVHD" sic).
8. **Special devices.** "A peripheral not identified in the normal enumeration
   process requires a Special Device table entry of type 72. The variety of the
   peripheral and the associated tag are provided as show in Table 106."
   (:1265-1266, p292; "as show" sic). Table 106 (:1288-1300, p292) defines
   variety 01h = IOAPIC with handle "The I/O APIC ID from the APCI MADT."
   (:1295-1297; "APCI" sic, already flagged in Delta 6), and variety 02h = HPET
   with handle "The HPET Number from the HPET table." (:1298-1300).

The spec also publishes its own anti-trap: "The simplest IVRS contains one
DeviceID range for each IOMMU; a system with one IOMMU may report as little as a
single range covering all DeviceIDs (0000h-FFFFh)." (:286-287, p280).

**B1 - An unlisted DeviceID is silently unmanaged.** Mechanism: Linux programs a
DTE only for DeviceIDs that appear in IVHD entries. The parse loop
(init.c:1533-1537, `while (p < end)` over `switch (e->type)`) dispatches each
entry to a case handler, and the handlers call `set_dev_entry_from_acpi()`
(defined at :1377) for single devices or `set_dev_entry_from_acpi_range()`
(defined at :1322) for ranges - call sites at :1541, :1552, :1580-1581, :1610,
:1637, :1674, :1741. A device whose DeviceID appears in no entry gets no DTE and
no error; whether the IOMMU then blocks or passes its transactions is decided by
the default DTE policy, the core decision of section 2.6. The spec-side trap:
firmware that applies the exemption (rule 2) to a device that *can* generate DMA
violates the coverage rule (rule 1), and the violation is invisible until the
device misbehaves - there is no "unlisted device" event, because the IOMMU never
learns the device exists. Discriminator: compare the enumerated DeviceID set
(from the parsed IVHD entries) against live PCI enumeration; a device in the
latter but not the former is unmanaged. The full-range anti-trap (:286-287)
eliminates the class by construction - and QEMU emits exactly that pattern: when
the bus walk produces nothing, the builder appends a single Type 1 ALL entry
`0x0000001`, "which is sufficient when no aliases are present"
(acpi-build.c:1906-1923), and Linux parses `IVHD_DEV_ALL` as
`set_dev_entry_from_acpi_range(iommu, 0, pci_seg->last_bdf, e->flags, 0)` - DTEs
for the entire range (init.c:1538-1542).

**B2 - A missing alias entry resolves to the identity default.** Mechanism
(Linux): the alias table is pre-initialized so every slot points to itself -
"/* let all alias entries point to itself */", looping
`pci_seg->alias_table[i] = i` over 0..last_bdf (init.c:733-742).
`IVHD_DEV_ALIAS` (:1567-1583) reads devid = e->devid and devid_to = e->ext >> 8,
programs the DTE for both (:1580-1581), and records alias_table[devid] =
devid_to; `IVHD_DEV_ALIAS_RANGE` (:1584-1600) does the same for a range start
with alias = true; the range completes at `IVHD_DEV_RANGE_END` (:1626-1640),
which when alias is set fills every slot in [devid_start, devid] with devid_to
and programs the target's DTE (:1634-1638), then covers the range itself (:1639).
Consequence of a missing entry: nothing crashes and nothing logs - the identity
default stands, and the transaction-DeviceID-to-DTE mapping silently becomes
"self". A peripheral that does not use its own DeviceID (a bridged device, the
example in rule 3) then resolves to the wrong translation domain. Discriminator:
compare the IVHD's alias set against the real topology (everything behind a
bridge that uses the bridge's ID); on a running Linux, diff alias_table against
DTE assignments. QEMU's side of the same trap: the builder walks the PCI bus to
create "a complete set of IVHD entries" into a separate blob, and falls back to
the single Type 1 ALL entry only "when no aliases are present"
(acpi-build.c:1906-1923, comment verbatim) - so an emulated platform with
aliases always gets alias coverage, and one without aliases gets B1's
simplest-IVRS pattern. Both QEMU fallback comments cite "Table 95" for the entry
type codes (acpi-build.c:1920, :1928) - the stale citation Delta 6 flagged; the
Rev 3.06 device-entry rules live in the "IVHD Device Entries" section, p289 (the
spec's own cross-reference at spec_ivrs.txt:340).

**B3 - Type 72 special devices: the IOAPIC and HPET entries, and the Delta 6
handle question, resolved.** Spec rule 8 (B0) requires a Special Device entry of
type 72 for "A peripheral not identified in the normal enumeration process",
with variety and tag per Table 106 (spec_ivrs.txt:1265-1266, :1288-1300, p292):
variety 01h = IOAPIC, handle "The I/O APIC ID from the APCI MADT."
(:1295-1297; "APCI" sic); variety 02h = HPET, handle "The HPET Number from the
HPET table." (:1298-1300). Linux parses these at `IVHD_DEV_SPECIAL`
(init.c:1641-1677): handle = e->ext & 0xff (:1647); devid =
PCI_SEG_DEVID_TO_SBDF(seg_id, (e->ext >> 8)) (:1648); type = (e->ext >> 24) &
0xff (:1649), rendered as "IOAPIC" / "HPET" / "UNKNOWN" (:1651-1656); then
`add_special_device(type, handle, &devid, false)` (:1665, function at
:1383-1418) registers the device under the handle - and, per the comment at
:1669-1673, "add_special_device might update the devid in case a command-line
override is present. So call set_dev_entry_from_acpi after add_special_device."
- the DTE is programmed at :1674 with the possibly-overridden devid.

The override machinery is now fully visible: `add_early_maps()` (:1456-1488)
injects the command-line maps (early_ioapic_map / early_hpet_map, filled by
ivrs_ioapic= / ivrs_hpet= parsing, init.c:3903-3936, :4068, per Delta 6) into
the same special-device tables before table parsing runs - init_iommu_from_acpi
calls it first (:1508-1510), then `amd_iommu_apply_ivrs_quirks()` (:1512, the
quirks.c injection of section 4.0). The cmd_line argument of add_special_device
governs precedence, and its "Command-line override present for %s id %d -
ignoring" message sits inside the function (:1383-1418). The false argument at
:1665 means a table-sourced entry yields to any command-line override.

**Delta 6 closure - the handle byte, resolved at byte level.** Delta 6 (section
1.12) flagged the "APCI" typo and deferred the byte-level question - whether
QEMU's Type 72 handle byte actually matches the IOAPIC's MADT ID - to section 5.
It resolves here instead [S]:

- QEMU builds its MADT with ACPI_BUILD_IOAPIC_ID = 0x0 (acpi-common.h:9;
  build_ioapic call at acpi-common.c:121); a second IOAPIC (ID 1) exists only on
  microvm with ioapic2 (acpi-common.c:122-125).
- QEMU emits the Type 72 entry gated on x86_iommu_ir_supported()
  (acpi-build.c:1933-1939): an 8-byte append of (0x1ull << 56) |
  (IOAPIC_SB_DEVID << 40) | 0x48, where IOAPIC_SB_DEVID =
  PCI_BUILD_BDF(0, PCI_DEVFN(0x14, 0)) = 0x00A0 (acpi-build.c:1751). The
  little-endian bytes are 48 00 00 00 00 A0 00 01 - exactly the sequence Delta 6
  recorded.
- Read back through the Linux parse: ext (bytes 4-7) = 0x0100A000, so
  type = ext >> 24 = 0x01 (IVHD_SPECIAL_IOAPIC), devid = ext >> 8 = 0x00A0
  (southbridge device 00:14.0), handle = ext & 0xff = 0x00 - which is QEMU's own
  MADT IOAPIC ID. The emission comment even cites Linux commit
  c2ff5cf5294bcbd7fa50f7d860e90a66db7e5059 ("Linux IOMMU driver checks for the
  special IVHD device (type IOAPIC)", acpi-build.c:1925-1932) - the same commit
  Delta 6 cited.
- Verdict: on the emulated platform the chain is self-consistent (MADT ID 0
  <-> handle 0x00 <-> device-side AMDVI_IOAPIC_SB_DEVID, amd_iommu.c:2232,
  :2359, :2801). On real firmware the handle must match the real MADT; a wrong
  or missing handle silently disables interrupt remapping in Linux (B4), with no
  dedicated error. Discriminator: dump the Type 72 entry and compare its handle
  byte against the IOAPIC ID in the MADT. One asymmetry for section 5: no HPET
  Type 72 emission was found in the QEMU build path - the IOAPIC one at
  acpi-build.c:1933-1939 is the only special-device emission - while Linux
  accepts HPET entries fully (init.c:1653; IVHD_SPECIAL_HPET, variety 02h).
  Section 5 should confirm whether that is a fidelity gap.

**B4 - The IR gating chain: what happens when the special device is wrong or
missing.** Mechanism (Linux): interrupt remapping is conditional, and the
condition is checked at boot. The call site is init.c:3421-3422 - "if
(amd_iommu_irq_remap) amd_iommu_irq_remap = check_ioapic_information();"
(preceded at :3417-3419 by "Disable any previously enabled IOMMUs" ->
disable_iommus() outside kdump). check_ioapic_information (init.c:3236-3293)
validates each registered IOAPIC special device (ioapic_map, init.c:1389):
get_sb_ioapic_id (:3222-3234) requires a MADT IOAPIC with GSI base 0 - comment:
"The Southbridge IOAPIC is assigned a GSI Base of 0 (handling interrupts 0
through 23)." - and check_sb_ioapic (:3206-3220) requires the entry's devid to
be the southbridge IOAPIC, which "is integrated into the FCH (Southbridge),
which is exposed as an SMBus or ISA bridge in PCI config space." (comment
verbatim; class check PCI_CLASS_SERIAL_SMBUS or PCI_CLASS_BRIDGE_ISA). If
validation fails, amd_iommu_irq_remap goes false: the IRQ domain is never
created (init_iommu_one_late gates amd_iommu_create_irq_domain on it,
init.c:2050-2054), the downstream enable chain (amd_iommu_prepare :3720-3733;
amd_iommu_enable :3735-3745) runs without remapping, and the informational
pr_info "Interrupt remapping enabled" (:2402) simply never fires. The trap:
firmware that omits the Type 72 entry, or emits it with a handle that does not
match the MADT, leaves the platform with DMA isolation but no interrupt
isolation - interrupts from assigned or pass-through devices can target
arbitrary vectors. This is a silent downgrade, not a failure: the IOMMU still
translates DMA (the DTEs are programmed by the same parse loop, B1), so only the
interrupt path is missing. Discriminator: on real hardware, compare the Type 72
handle against the MADT ID (B3); on a running Linux, check the pr_info at
init.c:2402 and the presence of the IRTE tables. QEMU side: the emission is
gated on x86_iommu_ir_supported() (acpi-build.c:1933) and the device-side checks
use the same SB devid constant (AMDVI_IOAPIC_SB_DEVID, amd_iommu.c:2232, :2359,
:2801) - an emulated platform cannot trip this trap; section 5 should record it
as a real-silicon-only trap under QEMU.

**B5 - ACPI HID variable-length entries: string matching, not DeviceIDs.** The
second IVHD class identifies devices by ACPI HID rather than DeviceID
(spec_ivrs.txt:270-272, p280; packing rules in B0 rule 5). The Linux entry case
(:1678-1699) validates the entry - rejecting malformed ones with FW_BUG messages
("Invalid IVHD device type %#x\n" :1684-1687; empty HID "Invalid HID.\n"
:1694-1697) - then decodes the unique-ID field per e->uidf (:1700-1720):
UID_NOT_PRESENT warns "Invalid UID length." when the length byte is nonzero
(:1701-1706); UID_IS_INTEGER formats the uid as decimal (:1707-1711);
UID_IS_CHARACTER copies uidl bytes (:1712-1717). The devid comes from e->devid
via PCI_SEG_DEVID_TO_SBDF (:1722), the (hid, uid) pair is registered through
add_acpi_hid_device(hid, uid, &devid, false) (:1732), and the DTE is programmed
at :1741 - the same override-then-program order as B3 (the comment at
:1736-1740 even repeats the add_special_device wording; a source artifact, the
call is add_acpi_hid_device).

add_acpi_hid_device (:1420-1454) is where the trap lives: lookup is strcmp on
the hid string and, when both are present, on the uid (:1426-1430), and
command-line entries take precedence ("Command-line override for hid:%s uid:%s\n"
:1432-1433, taking entry->devid :1434). Table-sourced entries are recorded with
root_devid = devid & ~0x7 (:1446) and announced in dmesg - "ivrs, add hid:%s,
uid:%s, rdevid:%#x\n" (:1448-1450) - which is the observable discriminator:
every HID the firmware actually contributed is printed at boot. A firmware HID
typo, or a uid whose integer/character encoding disagrees with what later code
expects, misses the map silently: the DTE at :1741 is still programmed (the
entry's own devid is valid), but the hid-to-devid resolution used downstream
resolves to nothing. Note also that the uidf switch's default case (:1718-1719)
accepts unknown uidf values without a word.

**B6 - Unsupported IVHD block types: the one loud trap.** In contrast to Family
A's silence, a firmware IVRS whose block type is not one of the two fixed-length
types the spec defines (Type 10h and Type 11h, spec_ivrs.txt:345, p281) is
rejected loudly, at two sites, both fatal for that block:
find_last_devid_from_ivhd (init.c:567-582; get_ivhd_header_size at :573;
pr_err("Unsupported IVHD type %#x\n", h->type) at :576; return -EINVAL at :577)
and init_iommu_from_acpi (init.c:1522-1526; same message, same -EINVAL). Both
are plain pr_err - notably not FW_BUG, so the log does not even carry a
firmware-bug marker. The entry-type switch likewise ends in a default case
(:1745) for unknown device-entry types. Discriminator: dmesg "Unsupported IVHD
type" is the single clearest firmware-bug signal in the whole IVRS path; when it
appears, the block is skipped entirely and every device it would have covered
falls into B1's unmanaged class.

**B7 - The IVRS lies about the IOMMU itself. Delta 17.** The last trap in
Family B is not a firmware error at all - it is a documentation artifact that
Linux defends against with a one-line write. In init_iommu_one_late
(init.c:2030-2063), after buffer allocation, translation-status handling, and
the gated IRQ-domain creation, comes the comment at :2056-2059, verbatim:

> Make sure IOMMU is not considered to translate itself. The IVRS
> table tells us so, but this is a lie!

followed by `iommu->pci_seg->rlookup_table[iommu->devid] = NULL;` (:2060). The
reverse-lookup map (devid -> IOMMU) is the structure that answers "which IOMMU
translates this device?"; the IOMMU hardware's own DeviceID must never resolve
through it, or the IOMMU would be asked to translate transactions for itself.
Whether firmware lists the IOMMU's own DeviceID varies - the spec's coverage
rules (B0) make listing plausible, while the Implementation Note's "DeviceID
values served by an IOMMU" phrasing arguably excludes the IOMMU itself - so
Linux clears the entry unconditionally rather than trusting the table either
way. **Delta 17 - The IVRS lies about the IOMMU itself.** The discriminator is
code reading, not measurement: any OS that builds a devid-to-device map from
IVRS (LogansOS's own parser, when it gets one) must apply the same
self-exclusion, or the IOMMU's DeviceID will appear in the device list and
receive DTE treatment it should never have. This is the only trap in the bank
where the correct behavior is to distrust the table's literal content.

### 4.3 Trap family C - firmware left the IOMMU enabled

Family C is the mirror of Family A's silence: instead of the IOMMU being
absent, translation is already running when the OS takes over. The spec's
startup procedure assumes a cold start - "To start the IOMMU and activate table
walking, etc., use the following procedure after a system reset."
(spec_start.txt:35, p114) - and its final step enables everything in one write:
"Write the IOMMU Control Register [MMIO Offset 0018h] with EventLogEn=1b (if
used), CmdBufEn=1b, and IommuEn=1b." (spec_cmd.txt:22-24, p115), after which
"The IOMMU is now operational; it processes device transactions and fetches
command buffer entries." (:41-42, p115). Firmware that left IommuEn=1 - a
firmware-setup toggle, or firmware's own use of the IOMMU - hands the OS a warm
machine: the table-walk structures behind the live translation may be stale or
absent, the command buffer may hold firmware's commands, and the event log may
already hold events. The dispatch's "IOMMU disabled in firmware setup" case is
the same coin's other face: setup OFF typically means firmware never publishes
the IVRS at all [SM], which lands in Family A's silent IOMMU_NOT_FOUND (4.1),
not in an error message - the toggle itself is invisible to the OS beyond that
absence.

Mechanism (Linux): detection is a single register read - init_translation_status
(init.c:247-254): reads MMIO_CONTROL_OFFSET (0018h) and, if the
CONTROL_IOMMU_EN bit is set, raises AMD_IOMMU_FLAG_TRANS_PRE_ENABLED. The
response sits in init_iommu_one_late (init.c:2040-2048): when
translation_pre_enabled(iommu) and the kernel is not a kdump kernel, Linux calls
iommu_disable(), clears the pre-enabled flag, and warns - "Translation was
enabled for IOMMU:%d but we are not in kdump mode\n" (:2041-2046) - then updates
a global amd_iommu_pre_enabled tracker per IOMMU (:2047-2048). Note the
asymmetry: in a kdump kernel the pre-enabled state is kept and no warning is
printed. The driver states no reason for the exception, so this document records
the asymmetry as an observable fact, not a mechanism.

Discriminator: read MMIO 0018h bit 0 before initialization, or look for the
pr_warn above in dmesg. The spec-side check is structural: a correct cold-start
procedure ends with OS software writing IommuEn=1 itself (spec_cmd.txt:22-24),
so a set bit at OS entry means someone else wrote it.

QEMU side: the model does not preserve IommuEn across reset, so the warm-start
state is unrepresentable in emulation (section 5 to pin the exact reset line).
Real firmware - including PSP-managed flows and kdump-adjacent handoffs - can
arrive warm; the trap is real-silicon-only under QEMU.

### 4.4 Trap family D - the command buffer

Spec mechanics, verbatim (extraction spacing artifacts straightened; sic
markers preserved). The buffer model: "The host software controls the IOMMU
through a shared circular buffer in system memory. The host software writes
commands into the buffer and then notifies the IOMMU of their presence by
writing a new value to the tail pointer. The IOMMU then reads the commands and
executes them at its own pace. The shared command buffer organization was chosen
to allow the host software to send commands in batches to the IOMMU, while
allowing the IOMMU to set the pace at which commands are actually executed."
(spec_cmd.txt:61-65 + :72-74, pp115-116). Geometry: base register [MMIO Offset
0008h]; "The size of the command buffer must be a multiple of 4 Kbytes (to
facilitate 'modulo N' indexing for circularity) and can be as large as 32768
entries (corresponding to a 512-Kbyte buffer)." (:76-81, p116). Pointers: head
[2000h] is "the next command that the IOMMU can fetch", tail [2008h] "the next
command to be written by software"; writing the base register resets both to 0;
"the command buffer is empty" when they are equal (:82-93, p116). Ordering:
"The IOMMU fetches commands in FIFO order from the command buffer. The IOMMU
must never refetch a command. ... Although the IOMMU fetches commands in order,
it may execute them concurrently. Software may use the COMPLETION_WAIT command
when synchronization is required." (:94-98, p116). The stop condition is the one
that generates the trap class: CmdBufEn "Starts or resumes command buffer
processing... The IOMMU stops fetching commands on reset and after events as
specified in Section 2.5 [Event Logging]." (spec_mmio.txt:399-409, p206), while
"Event log entry writing is independently controlled by EventLogEn." (:406). And
the completion ordering: "The invalidation completion must wait for the Flush
response to be received." / "The IOMMU must ensure that both of these
requirements are met prior to executing a subsequent COMPLETION_WAIT command."
(spec_cmd.txt:1155-1157, p133).

**D1 - Buffer-full timeout when fetching stops.** Linux's queue path
(__iommu_queue_command_sync, iommu.c:1391-1426, comment at :1387-1389 "Writes
the command to the IOMMUs command buffer and informs the hardware about the new
command."): if the space left is 0x20 bytes or less, it busy-waits, re-reading
the MMIO head pointer with udelay(1) between rounds, and after LOOP_TIMEOUT
gives up with pr_err("Command buffer timeout\n") and -EIO (:1402-1411). The
trap: a stop-on-event IOMMU (spec 2.5 overflow halting fetching, 4.5) never
drains the tail, and every subsequent queue call times out. Discriminator:
dmesg "Command buffer timeout", correlated with the MMIO 2020h status bits - an
overflow bit there explains the stall; without one, the buffer or the pointers
are corrupted.

**D2 - Completion-wait timeout.** wait_on_sem (iommu.c:1212-1239): the command
semaphore "holds a monotonically non-decreasing completion sequence number"
(comment :1216-1219); the waiter busy-loops with udelay(1) up to LOOP_TIMEOUT
and, on expiry, prints pr_alert("IOMMU %04x:%02x:%02x.%01x: Completion-Wait
loop timed out\n") (:1228-1230), optionally dumps the whole command buffer when
amd_iommu_dump is set (:1232-1233; dumper at :1205-1209), and returns -EIO.
The trap: the IOMMU stops fetching (or dies) after a command that requires
completion, so the semaphore never advances - the classic symptom of firmware or
hardware wedging mid-batch. Discriminator: the pr_alert names the IOMMU by
SBDF; pair it with the D1 dump and the status-register overflow bits.

**D3 - Recovery: reset the buffer, not the OS.** amd_iommu_reset_cmd_buffer
(init.c:836-846, comment :832-835: "This function resets the command buffer if
the IOMMU stopped fetching commands from it."): disable CONTROL_CMDBUF_EN,
write 0 to both MMIO pointer registers (MMIO_CMD_HEAD_OFFSET,
MMIO_CMD_TAIL_OFFSET), zero the software head/tail, re-enable. This mirrors the
spec's own reset semantics - writing the base register resets head and tail to
0 (spec_cmd.txt:87-89, p116) - by writing the pointers directly. The trap it
guards: an IOMMU left in the stopped state by firmware or by a previous event
(4.5) silently queues every command until D1 fires; the reset converts a
permanent stall into a one-time flush. Discriminator: after a reset, head ==
tail == 0 in MMIO while the buffer still holds stale commands - any consumer of
those stale commands is the bug to chase.

**Delta 14 - The stop-on-event fetch state is unrepresentable in QEMU.**
amdvi_cmdbuf_run (amd_iommu.c:1583-1602) drains the entire buffer synchronously
inside one MMIO-write context - `while (s->cmdbuf_head != s->cmdbuf_tail) {
amdvi_cmdbuf_exec(s); ... }` - gated only on cmdbuf_enabled (:1585-1588, which
traces a command error and returns when disabled). There is no fetch-halt state
in the model, so the spec's "stops fetching commands on reset and after events"
behavior, Linux's "Command buffer timeout" class (D1), and the very trigger
condition of amd_iommu_reset_cmd_buffer (D3) can never occur under emulation:
the recovery path is dead code in QEMU. Section 5 records this as a fidelity
gap; real-silicon validation must cover D1-D3.

**Delta 15 - Completion-wait under emulation is immediate, and its failure
paths are trace-only.** amdvi_completion_wait (amd_iommu.c:553-580) stores the
completion data into guest memory when the store bit is set (:566-572) and
raises the COMP_INT status plus an MSI when the interrupt bit is set
(:574-578) - immediately, with no wait state machine, because the synchronous
drain has already completed every earlier command and the spec's
Flush-before-COMPLETION_WAIT ordering (spec_cmd.txt:1155-1157) is trivially
satisfied. A failed DMA write is traced, never propagated
(trace_amdvi_completion_wait_fail, :566-572), and an out-of-band error flag on
the command logs an illegal-command event (:562-565); unknown opcodes likewise
fall to the processor's default case and are logged as illegal-command events
(:1575-1580). Linux's "Completion-Wait loop timed out" class (D2) is therefore
unrepresentable under QEMU, and QEMU reports command errors as event-log
entries rather than as stalls - a cross-reference into family E (4.5).

### 4.5 Trap family E - the event log and silicon errata

The command path (3.7, 4.4) is the input side; the event log is the IOMMU's only
channel for reporting faults once translation is live. The specification gives the
mechanics in one paragraph (spec_cmd.txt:1164-1169, p133, section 2.5): "The IOMMU
reports events to the host software by means of a shared circular buffer in system
memory. The IOMMU writes event records into the buffer. If the IOMMU needs to report
an event but finds that the event log is already full, it sets MMIO Offset
2020h[EventOverflow]. The IOMMU can be configured to signal an interrupt whenever the
event log is written or overflows using Capability Offset 10h[MsiNum]. The host
software increments the IOMMU's head pointer to indicate to the IOMMU that it has
consumed event log entries."

Three mechanics drive the traps below. First, the overflow bit is set unconditionally
when the buffer is full - the interrupt is separately configurable and can be off while
the bit still sets. Second, logging is dead after reset and after an overflow, and
events are discarded until software runs the restart procedure (spec_event.txt:106-109,
p135): "The IOMMU event logging is disabled after system reset and when the event log
overflows. The IOMMU discards event reports until event logging is enabled, setting the
EventOverflow bit in the IOMMU Status Register [MMIO Offset 2020h] to indicate the loss
of event information." Third, the control register gates the whole path: EventLogEn
(MMIO 0018h) - "0 = Event logging is not enabled. Events are discarded when the event
log is not enabled." (spec_mmio.txt:461-464, p207) - while EventIntEn gates only the
interrupt: "1 = An interrupt is signalled when MMIO Offset 2020h[EventLogInt] = 1 or
when MMIO Offset 2020h[EventOverflow] = 1 using Capability Offset 10h[MsiNum]."
(:457-459, p207). Flipping EventLogEn 0->1 clears EventOverflow and sets EventLogRun
(:465-467, p207); the base, head, and tail pointers "must be set prior to enabling the
event log" (:471-473, p207); and command fetching "is independently controlled by
CmdBufEn" (:470, p207). Linux allocates the buffer in the IOMMU_ENABLED state, after
the SNP erratum runs (init.c:3616-3626).

**E1 - Overflow discards events until the restart procedure runs.** Spec 2.5.1
(spec_event.txt:104-130, p135) gives the restart as five steps: wait until EventLogRun=0b
"so that all log entries are completed as circumstances allow" (:111-113); "Write
EventLogEn=0b in the IOMMU Control Register [MMIO Offset 0018h]." (:115); set the base,
head, and tail registers (:117-123); "Write the IOMMU Status Register [MMIO Offset
2020h] with EventOverflow = 1b to clear the bit (W1C)." (:125-126); and re-enable
logging, after which "The IOMMU now creates event log entries for new events." (:130).
Linux mirrors the procedure in amd_iommu_restart_log (init.c:789-808): a single-read
gate returns early while the run bit is still set - "if (status & status_run_mask)
return;" (:795-797) - where the spec asks software to wait; then logging and the
interrupt are disabled (:801-802), the overflow mask is written to clear it (:804), the
interrupt and logging are re-enabled (:806-807), and the restart is logged with
pr_info_ratelimited("IOMMU %s log restarting\n", evt_type) (:799). The comment states
the contract: "Interrupt handler has processed all pending events and adjusted head and
tail pointer. Reset overflow mask and restart logging again." (:785-788). Three log
types wire the same shape: event (init.c:814-819; iommu.c:1149-1156), PPR
(iommu.c:1158-1165), and GA (init.c:821-830; iommu.c:1167-1176 under
CONFIG_IRQ_REMAP); the restart is reached through an overflow_handler callback invoked
when the status word carries the overflow mask (iommu.c:1129-1130). The trap: with
EventIntEn=0 and a full log, the hardware still sets EventOverflow but raises no
interrupt, so nothing wakes software; the log stays dead and every subsequent event is
discarded - the absence of event-log lines is itself the symptom. Discriminator: read
MMIO 2020h; EventOverflow=1 with EventLogRun=0 means the log is dead and owes the
restart procedure.

**E2 - ERBT1312: the write-1-to-clear re-enable race.** The driver carries a
hardware-bug comment that the cited spec text does not mention - section 2.5.1 has no
ERBT reference (spec_event.txt:104-130): "Hardware bug: ERBT1312. When re-enabling
interrupt (by writing 1 to clear the bit), the hardware might also try to set the
interrupt bit in the event status register. In this scenario, the bit will be set, and
disable subsequent interrupts." The prescribed workaround: "The IOMMU driver should read
back the status register and check if the interrupt bits are cleared. If not, driver
will need to go through the interrupt handler again and re-clear the bits"
(iommu.c:1132-1144) - and the driver performs the readback (iommu.c:1145). The trap: on
real silicon, a restart that skips the readback can leave the interrupt bit set,
silently disabling all subsequent event interrupts; the log fills, overflows again, and
stays dead with no further interrupts. Discriminator: after any restart, read MMIO
2020h and confirm the interrupt bit reads back 0; if it reads 1, re-run the handler
pass. Note the asymmetry with E1: this bug is documented in the driver's comments
rather than in the cited spec text, so a spec-only reader will not know to check.

**E3 - QEMU models the overflow, and diverges from the spec twice.** QEMU's
amdvi_log_event (hw/i386/amd_iommu.c:280-310) drops the event when logging is off or the
overflow bit is already set: "if (!s->evtlog_enabled || amdvi_test_mask(s,
AMDVI_MMIO_STATUS, AMDVI_MMIO_STATUS_EVT_OVF)) return;" (:285-289). When the buffer is
full (:294), it checks the interrupt enable and, only if set, raises the overflow bit
and the MSI (:296-299); otherwise it returns with no status write at all (:300).
Divergence 1: the spec sets EventOverflow unconditionally on a full buffer
(spec_cmd.txt:1164-1169); QEMU sets it only when evtlog_intr is enabled
(hw/i386/amd_iommu.c:296-298). A guest driver that polls MMIO 2020h instead of taking
interrupts sees the bit never set under QEMU, but set under silicon with the same
configuration. Divergence 2: an overflow in QEMU does not stall command processing -
QEMU's logging is synchronous and non-blocking, and Delta 14 in 4.4 recorded that the
fetch-halt state has no QEMU counterpart, leaving the driver's buffer reset
(amd_iommu_reset_cmd_buffer, init.c:836-846) dead code there. The first gap is now
closed: a W1C write to EVT_OVF clears and re-arms the bit, because the status register
is installed with a 0x67 write-1-to-clear mask that covers bit 0 (amd_iommu.c:2564)
and the spec defines the clear the same way (spec_event.txt:125-126, p135) [S]. The
remaining gap is ERBT1312's timing window - hardware re-setting the interrupt bit
after a W1C write - which has no counterpart in QEMU's synchronous MSI path [SM]. Discriminator: on QEMU,
fill the log with evtlog_intr disabled and confirm no status-bit change; on silicon,
confirm the bit sets. Divergence 1 is a fidelity item for section 5.

**Delta 16 - Silicon errata are part of the trap surface, and none are modeled in
QEMU.** Three erratum workarounds in the Linux driver change observable behavior, and
all three are silicon-only with no counterpart in the QEMU device model [SM]. Erratum
63 keys on the DTE being built: when the SYSMGT field of data[1] equals 0x1,
DTE_FLAG_IW is OR'd into data[0], under the comment "/* Apply erratum 63, which needs
info in initial_dte */" (init.c:1356-1358); there is no dmesg line and no family gate
at the application point. Erratum 746 - the driver's comment reads "Family15h Model
10h-1fh erratum 746 (IOMMU Logging May Stall Translations)" and the workaround is
nominally BIOS-side: "BIOS should disable L2B micellaneous clock gating by setting
L2_L2B_CK_GATE_CONTROL[CKGateL2BMiscDisable](D0F2xF4_x90[2]) = 1b" [sic]
(init.c:1882-1887) - and the driver applies it anyway, gated to family 0x15h models
0x10h-0x1fh (init.c:1892-1895), selecting NB indirect register 0x90, setting bit 2, and
logging pci_info(iommu->dev, "Applying erratum 746 workaround\n") (init.c:1907); called
from the per-IOMMU init path (init.c:2339). The SNP erratum (init.c:3553-3578, under
CONFIG_KVM_AMD_SEV) requires SEV enabled (init.c:3556-3557) and family 0x19h
("/* Errata fix for Family 0x19 */", init.c:3559-3561), then raises the event log size
to max with pr_info("Applying erratum: Increase Event log size to 0x%x\n", ...)
(init.c:3563-3566) and, for models >= 0x10h, the PPR log size with a matching line,
under the comment "(Family 0x19, model < 0x10 doesn't support PPR when SNP is enabled)"
(init.c:3568-3576); called from the IOMMU_ENABLED state (init.c:3616-3620). The trap:
these lines are the only dmesg evidence that an erratum fired; the gates key on CPU
family and model the operator's platform will not match (Renoir is Zen 2, family 0x17h
[SM], so neither the 746 nor the SNP gate fires); and erratum 63 leaves no trace at
all. A containment rule that reads "no erratum lines in dmesg" as "no errata apply" is
wrong for 63. Discriminator: family/model check plus the two pr_info/pci_info strings;
erratum 63 must be evaluated from DTE content, not from logs.

### 4.6 Synthesis: the discriminator table, Deltas 13-17, and the real-silicon validation plan

Section 4.0 promised a synthesis: a discriminator table attributing an observed symptom
to a layer, plus the real-silicon validation plan that section 3.8 asked for. Of the
two debts 3.8 left section 4, the quirks concept was delivered in the premise
correction above and at B3; this section pays the other - the validation plan - and
adds the table.

| Family | First observable | Minimal discriminator | Attribution layer |
|---|---|---|---|
| A - absent or rejected (4.1) | No AMD-Vi lines in dmesg (A1, A6), or a single attributed line | ACPI table directory for IVRS; /proc/cmdline; checksum recompute; CPUID family and microcode | Firmware table or platform policy |
| B - wrong or missing device entries (4.2) | A device silently unmanaged; interrupt remapping silently off; no error for a missing entry | Parse IVHD entries against enumerated DeviceIDs; Type 72 handle vs MADT ID; coverage and alias rules (B0) | Firmware table |
| C - firmware left the IOMMU enabled (4.3) | "Translation was enabled for IOMMU:%d but we are not in kdump mode" | MMIO 0018h bit 0 (IommuEn) at OS entry | Firmware state |
| D - the command buffer (4.4) | "Command buffer timeout" (pr_err); "Completion-Wait loop timed out" (pr_alert) | Head/tail pointers; MMIO 2020h status; buffer reset clears stale state (D3) | Silicon halt or driver |
| E - event log and errata (4.5) | Missing events with no error; "IOMMU %s log restarting"; "Applying erratum ..." lines | MMIO 2020h EventOverflow/EventLogRun; family/model gates; ERBT1312 readback | Silicon erratum, firmware, or consumer bug |

**Deltas added by this section.** Each is stated and sourced in the subsection where it
was found; Delta 6 closes at B3.

- **Delta 13** (4.1, A1): absence is silent - an absent or rejected IVRS produces no
  error line, and the failure is the silence itself.
- **Delta 14** (4.4): the fetch-halt state has no QEMU counterpart, and the driver's
  buffer reset is dead code there.
- **Delta 15** (4.4): QEMU's completion-wait executes synchronously and reports
  failures as event-log entries rather than stalls.
- **Delta 16** (4.5): the errata class is part of the trap surface and unmodeled in
  QEMU.
- **Delta 17** (4.2): the IVRS self-reference - the table tells the driver the IOMMU
  translates itself, and the driver nulls its own rlookup entry anyway ("Make sure IOMMU
  is not considered to translate itself. The IVRS table tells us so, but this is a
  lie!", init.c:2060).

**The real-silicon validation plan.** The operator's Renoir platform settles the claims
below; QEMU cannot.

1. Interrupt-fault issuance (Delta 9). Program a fence DTE exactly as 3.8's Delta 9
   entry specifies (IV=1, IntCtl=00b, IG=0, five pass fields zeroed), trigger an MSI
   through it, and expect an IO_PAGE_FAULT with I=1 per the remap flow's step 7
   (spec_intremap.txt:301-302, p89) and the event layout (spec_event.txt:336-340,
   p139). This settles the [SM] caveat recorded there, which treats exact issuance for
   this case as unconfirmed until real silicon. If silicon does not log, containment
   must not rely on interrupt-fault evidence.
2. I-bit discrimination (Delta 11). Produce one memory fault (DMA outside the fence
   root, IO_PAGE_FAULT with I=0) and one interrupt fault (I=1), and confirm the events
   differ in the I bit and that the memory-fault consumer path fires. This validates the
   evidence-ownership item in 3.8.
3. Stale IRTE (Delta 12). With IRTCachedDis=0 where writable - the writability
   detection at init.c:2971-2991 - rewrite a live IRTE without INV_IRT and observe the
   stale delivery; then run the 2.3.2 discipline (RemapEn=0 first, update, INV_IRT plus
   COMPLETION_WAIT, RemapEn=1; spec_cmd.txt:43-60, p115) and confirm the hazard closes.
4. Guest-mode IRTE (Delta 10). QEMU rejects GuestMode=1 ("guest mode is not zero");
   silicon exercises this only where the platform supports guest vAPIC - Renoir support
   is unconfirmed [U], otherwise record N/A. While there, verify the remap address
   composition follows the spec's HyperTransport base (FD_F800_0000h | IRTE[23:2],
   spec_intremap.txt:11-21 p85 and :64-69 p86) rather than QEMU's xAPIC window
   intercept point.
5. Families C, D, and E fields. C: pre-enabled cannot be produced under QEMU (4.3); on
   silicon, sample MMIO 0018h bit 0 early at boot and across a warm restart. D: the
   fetch-halt state (D1, D3) is silicon-only; fill the command buffer or induce a
   completion-wait timeout and confirm "Command buffer timeout" / "Completion-Wait loop
   timed out" and the reset recovery. E: fill the event log with EventIntEn on, confirm
   EventOverflow sets, run the restart, and perform the ERBT1312 readback; then repeat
   with EventIntEn off to confirm the bit still sets on silicon (the E3 divergence
   discriminator). Record which "Applying erratum" lines fire: the 746 and SNP gates
   key on family 0x15h/0x19h (init.c:1892-1895, init.c:3560-3561) and will not fire on
   Renoir (family 0x17h [SM]); erratum 63 must be checked from DTE content.

**What QEMU can still smoke-test.** Everything above is silicon-or-nothing except a
short list: the event log's presence and discard path, with the E3 caveats; Type 72 byte
parsing against QEMU's own emissions (the B3 closure); illegal-command event logging
(4.4); and command-buffer pointer handling short of the fetch-halt state (Deltas 14-15).
The remainder of Deltas 9-17 are fidelity items for section 5, not test targets.

**Containment implications.** Delta 7's rule from 3.8 - "containment is programmed, not
inherited" - now has a concrete negative-space checklist. At init time, a consumer of
this platform should: validate the IVRS table and its checksum (A); compute DeviceID
coverage including aliases and Type 72 handles rather than trusting the table's
self-description (B); sample IommuEn before assuming a cold start (C); keep
command-buffer pointer and CmdBufEn hygiene, and treat a completion-wait timeout as a
stop condition, not a retry (D); and consume the event log with the overflow restart,
the ERBT1312 readback, and the erratum gates above (E). The PR #171 isolation state
machine gains each family as an acceptance test, and the trap bank's emulation gaps -
Deltas 14-15, the two E3 divergences, the EVT_OVF W1C question [U], the IommuEn reset
line (4.3), the HPET Type 72 asymmetry noted at B3, and the unrepresentable state
inventory (fetch halt, warm start, ERBT1312, the three errata, guest-mode IRTE, IRTE
cache) - hand off to section 5's fidelity ledger.

## 5. QEMU: what the amd-iommu device emulates, and what it does not

### 5.0 Purpose, sources, and claim marks

Section 4 closes with an explicit handoff: the trap bank's emulation gaps - Deltas
14-15, the two event-log divergences, the EVT_OVF write-1-to-clear question, the
IommuEn reset line, the HPET Type 72 asymmetry, and the inventory of unrepresentable
state - belong to "section 5's fidelity ledger" (4.6). This section is that ledger.
Its question is the dispatch's: what does QEMU's `amd-iommu` emulate and not emulate,
so that the proof gate in 2.10 can be told apart from a real-silicon acceptance test?

The answer is organized as a fidelity ledger, not as a second Delta list. Section
1.12 already carries Deltas 1-8 (specification versus implementation, mostly on the
Linux side), 3.8 carries Deltas 9-12 (interrupt remapping), and 4 carries Deltas
13-17 (traps). The new Deltas here start at 18 and are reserved for emulator-fidelity
divergences - a different axis from "the spec says X and Linux does Y": here the spec
and Linux can agree and QEMU still cannot exhibit the behavior at all. [S]

Evidence for this section is the pinned QEMU clone at `1774f2209b`:
`hw/i386/amd_iommu.c` (2904 lines), `hw/i386/amd_iommu.h` (399), the 26-line
`hw/i386/amd_iommu-stub.c`, `hw/i386/acpi-build.c` (IVRS and IVHD emission),
`hw/i386/acpi-common.[ch]`, and `hw/i386/pc_q35.c` (wiring). Specification claims
continue to use the Rev 3.06 extraction. One dating note matters for 5.8:
`acpi-build.c:1748` says the IVRS table follows "AMD IOMMU Specification v2.62,
Section 5.2," while this dispatch studies Rev 3.06. The IVHD structures exercised
here are stable across those revisions, but the comment is stale and is recorded as
such rather than treated as a spec citation. [S]

Claim marks follow the dispatch convention. [S] was read verbatim in a primary source
during this dispatch; [SM] is indirect (layout inferred from surrounding text, or an
alignment the source does not state); [U] is unverified.

### 5.1 Device model and instantiation

Three QOM types make up the model: `amd-iommu` (the sysbus device, `AMDVIState`),
`AMDVI-PCI` (the PCI function that carries the capability block, `AMDVIPCIState`),
and `amd-iommu-iommu-memory-region` (the memory region through which DMA is
translated) (`amd_iommu.h:310-316`). [S]

The device is not created by default. q35 only *permits* it as a dynamic sysbus
device - `machine_class_allow_dynamic_sysbus_dev(m, TYPE_AMD_IOMMU_DEVICE)`
(`pc_q35.c:367`), alongside the Intel IOMMU, RAMFB, and vmbus bridge. A guest
therefore sees no AMD-Vi unless the machine is launched with the device added
explicitly. This is the first gate-relevant fact: an AMD-Vi scenario under QEMU is
opt-in, so a gate that does not add the device proves nothing about AMD-Vi, and a
gate that adds it exercises a different device model from a default q35 boot. [S]

`amdvi_pci_realize` (`amd_iommu.c:2567-2608`) builds the capability block: a
vendor-specific capability (`AMDVI_CAPAB_ID_SEC 0xf`, `AMDVI_CAPAB_SIZE 0x18`), an
MSI capability, and a HyperTransport capability, then `msi_init(pdev, 0, 1, true,
false, errp)` for one vector. The header image is `AMDVI_CAPAB_FEATURES`, which
includes `AMDVI_CAPAB_EFR_SUP` (bit 27) - the device advertises that the Extended
Feature Register is valid, which is what licenses its own EFR reads. [S]

Two capability-image fields are hard-coded and worth naming, because a consumer could
mistake them for facts about the host:

- The BAR range field is the literal `0xff000000` (`amd_iommu.c:2603-2604`). The code
  does not derive a window size from it, and it is unrelated to `AMDVI_MMIO_SIZE`.
  Record it as a literal; do not read it as a 16 MB aperture claim. [S]
- The MISC field advertises 52-bit physical, 48-bit guest-virtual, and 64-bit virtual
  address sizes (`AMDVI_PA_SIZE_52 | AMDVI_GVA_SIZE_48 | AMDVI_VA_SIZE_64`,
  `amd_iommu.c:2605-2607`). The first write at `:2605` is immediately overwritten by
  the second at `:2606-2607`; only the second image is observable. [S]

The MMIO aperture is one fixed region of `AMDVI_MMIO_SIZE 0x4000` (`amd_iommu.h:66`)
at `AMDVI_BASE_ADDR 0xfed80000`. This is the Delta 5 axis from 1.12: Linux's mapped
window is EFR-conditional and can be larger when the performance-counter and
extended-MMIO fields are present, while QEMU's device exposes exactly 16 KB. A
consumer that only ever sees QEMU will never observe a window larger than 0x4000, and
a driver that hard-codes 0x4000 will still meet real silicon that reports more. [S]

`hw/i386/amd_iommu-stub.c` is **not** a reduced emulator. It is a link-time shim of
exactly one symbol:

    uint64_t amdvi_extended_feature_register(AMDVIState *s)
    {
        return 0;
    }

(`amd_iommu-stub.c:23-26`.) It exists so `acpi-build.c` can call the EFR accessor
when the AMD IOMMU device is not compiled in. It emulates no register, no command,
and no translation; reading it as "QEMU has a partial AMD-Vi model for non-x86
builds" would be wrong. [S]

### 5.2 Register map and access control

The device decodes 16 MMIO offsets (`amd_iommu.h:49-64`): device table base 0x0000,
command buffer base 0x0008, event log base 0x0010, control 0x0018, exclusion base
0x0020, exclusion limit 0x0028, extended features 0x0030, PPR log base 0x0038, XT
interrupt generation 0x0170, command head 0x2000, command tail 0x2008, event head
0x2010, event tail 0x2018, status 0x2020, PPR head 0x2030, and PPR tail 0x2038. [S]

Access control is thin, and this is the single most useful fact for the gate. In
`amdvi_init` only two registers receive read-only or write-1-to-clear masks:

    amdvi_set_quad(s, AMDVI_MMIO_EXT_FEATURES,
                   amdvi_extended_feature_register(s),
                   0xffffffffffffffef, 0);
    amdvi_set_quad(s, AMDVI_MMIO_STATUS, 0, 0x98, 0x67);

(`amd_iommu.c:2561-2564`.) The EFR mask `0xffffffffffffffef` makes every EFR bit
read-only except bit 4 (GTSup); the STATUS mask makes bits 3, 4, and 7 read-only and
bits 0, 1, 2, 5, and 6 write-1-to-clear. Every other register in the table is fully
writable, with no reserved-bit enforcement and no size or alignment rejection beyond
the memory-region ops' own limits (1 to 8 bytes, unaligned accesses refused,
`amd_iommu.c:2488-2501`). A guest can therefore write device-table, command, event,
and control images that real hardware would reject or mask; the model accepts them
and acts on the fields it understands. A negative gate test - "the driver writes a
reserved bit and the IOMMU rejects it" - cannot be validated under QEMU. [S]

A related check: the capability-image values a driver might sanity check are pure
constants in QEMU (`AMDVI_CAPAB_FEATURES`, the BAR image, MISC), so they are worth
testing for *presence* but cannot reveal a spec-violating host.

Two smaller asymmetries belong here rather than in the ledger:

- `amdvi_handle_evtbase_write` returns early while STATUS[EventLogInt] is set
  (`amd_iommu.c:1739-1751`), so the event-log base cannot be rewritten with an
  interrupt pending. The spec's discipline is different: software must wait for
  `EventLogRun = 0` before modifying the event-log registers
  (`spec_event.txt:111-113`, p135). QEMU keys the guard on the interrupt bit, not the
  run bit. The same handler also zeroes the head and tail pointers whenever the base
  is rewritten (`:1751-1752`), which the spec nowhere asks for. [S]
- `ga_enabled` is set from the control register (`amd_iommu.c:1666`) and appears in
  the PCI variant's migration state, but `amdvi_init` (`:2541-2565`) does not reset
  it. The sysbus device is `.unmigratable = 1` (`:2827-2830`), so this is not a
  sysbus migration bug, but it is a reset-state asymmetry: a reset leaves the
  guest-virtual-APIC enable latched from the previous run. [S]

### 5.3 Feature advertisement: the Extended Feature Register

`amdvi_extended_feature_register` (`amd_iommu.c:136-147`) starts from
`AMDVI_DEFAULT_EXT_FEATURES` and adds two conditional bits:

    AMDVI_DEFAULT_EXT_FEATURES =
        AMDVI_FEATURE_PREFETCH | AMDVI_FEATURE_IA | AMDVI_FEATURE_GT |
        AMDVI_GATS_MODE | AMDVI_HATS_MODE | AMDVI_FEATURE_GA

(`amd_iommu.h:229-232`.) The function then sets `AMDVI_FEATURE_XT` when the `xtsup`
property is on (`:139-141`), and replaces HATS with `AMDVI_HATS_MODE_RESERVED` (11b)
when `dma_translation` is off (`:142-145`). Nothing else is ever set. [S]

The bit positions are worth fixing exactly, because the extraction's EFR figure is
visually garbled while its per-bit descriptions are not. Reading the descriptions
(`spec_mmio.txt:738-855`) gives: 0 PreFSup, 1 PPRSup, 2 XTSup, 3 NXSup, 4 GTSup, 5
Reserved, 6 IASup, 7 GASup, 8 HESup, 9 PCSup, 11:10 HATS, 13:12 GATS, 15:14 GLXSup,
17:16 SmiFSup, 20:18 SmiFRC, 23:21 GAMSup, 25:24 DualPprLogSup, 27:26 Reserved, 29:28
DualEventLogSup, 30 Reserved, 31 SATSSup; and in the upper half 36:32 PASmax, 37
USSup, 39:38 DevTblSegSup, 40 PprOvrflwEarlySup, 41 PPRAutoRspSup, 43:42 MarcSup, 44
BlkStopMrkSup, 45 PerfOptSup, 46 MsiCapMmioSup, 47 Reserved, 48 GIoSup, 49 HASup, 50
EPHSup, 51 AttrFWSup, 52 HDSup, 53 Reserved, 54 InvIotlbTypeSup, 55 vIommuSup, 60:56
Reserved, 61 GAUpdateDisSup, 62 ForcePhyDestSup, 63 SNPSup. The figure spells bit 40
`PPREarlyOFSup` where the description spells it `PprOvrflwEarlySup`; the bit is the
same and the description's spelling is used here. [S]

Against that list, QEMU's defines land exactly: `PREFETCH (1<<0)` is PreFSup, `PPR
(1<<1)` is PPRSup, `XT (1<<2)` is XTSup, `GT (1<<4)` is GTSup, `IA (1<<6)` is IASup,
`GA (1<<7)` is GASup, `HE (1<<8)` is HESup, and `PC (1<<9)` is PCSup
(`amd_iommu.h:161-168`); `AMDVI_HATS_MODE_SHIFT 10` with mask `3<<10` and
`AMDVI_GATS_MODE (2<<12)` with mask `3<<12` (`amd_iommu.h:178-183`) match HATS at
11:10 and GATS at 13:12. The EFR *layout* is therefore a genuine fidelity positive,
and it can be stated at [S] rather than inferred. [S]

What QEMU never advertises is the more important list: PPRSup, NXSup, SNPSup,
vIommuSup, InvIotlbTypeSup, HDSup, AttrFWSup, EPHSup, HASup, GIoSup, MsiCapMmioSup,
PerfOptSup, BlkStopMrkSup, MarcSup, PPRAutoRspSup, PprOvrflwEarlySup, DevTblSegSup,
USSup, PASmax, SATSSup, DualEventLogSup, DualPprLogSup, GAMSup, SmiFRC, and SmiFSup
are all left clear. The model advertises prefetch, INVALIDATE_IOMMU_ALL,
guest-translation support, the two translation-size fields, guest virtual APIC,
hardware error registers, performance counters, and - with `xtsup` - x2APIC, and
nothing else. [S]

Two consequences become new Deltas here.

**Delta 18 - the exclusion range is vestigial.** The device decodes an exclusion base
(0x0020) and limit (0x0028), and the header defines `EXCL_ENABLED_MASK`,
`EXCL_ALLOW_MASK`, and the limit mask (`amd_iommu.h:93-96`). But the only exclusion
case in the write dispatch is `AMDVI_MMIO_EXCL_LIMIT` (`amd_iommu.c:1865-1868`);
there is no `AMDVI_MMIO_EXCL_BASE` case at all. `amdvi_handle_excllim_write` merely
stores a masked `excl_limit` (`:1732-1737`), and `excl_enabled`, `excl_allow`, and
`mmio_enabled` are only ever reset to false in `amdvi_init` (`:2551-2553`). No
translation path consults any of them. An access inside the exclusion range is
therefore translated like any other, the opposite of the range's purpose. The gate
cannot use QEMU to prove exclusion-range containment, and a driver that relies on the
range being honored will look correct under QEMU while bypassing translation on
silicon. [S]

**Delta 19 - control and status omit the vIOMMU, dual-log, and PPR fields.** The spec
defines `vIommuEn` at control bit 56, `DualEventLogEn`, and the PPR log enable(s) in
control 0x0018, and `PPRLogRun` in status 0x2020 (`spec_mmio.txt:151`, `:166`,
`:385-388`). QEMU's `amd_iommu.h:99-107` defines none of them, and
`amdvi_handle_control_write` (`amd_iommu.c:1654-1693`) reads only AMDVIEN, HTTUNEN,
EVENTLOGEN, EVENTINTEN, COMWAITINTEN, CMDBUFLEN, GAEN, XTEN, and INTCAPXTEN. The
consequence is structural: no virtualized IOMMU state, exactly one event log, and no
PPR log, so a gate cannot exercise any of those spec paths. Delta 22 in 5.7 extends
this to the PPR path end to end. [S]

A third divergence is about event codes rather than features and is recorded as
**Delta 20 in 5.5**. The EFR also has one thing to answer for: it sets GTSup by
default, and the spec says that bit means guest address translation is implemented
(`spec_mmio.txt:835-838`), while QEMU's walk is single-stage host translation only
(`fetch_pte`, `amd_iommu.c:773-830`). That mismatch is **Delta 21 in 5.6**, where the
walk is described. [S]

### 5.4 The command processor

Commands are fixed 16-byte little-endian structures whose opcode is bits 63:60 of
the first quadword (`amd_iommu.h:116-117`, `AMDVI_COMMAND_SIZE 16`). Eight opcodes
are defined (`amd_iommu.h:119-126`), and `amdvi_cmdbuf_exec` dispatches them
(`amd_iommu.c:1530-1602`): a failed read of the command logs COMMAND_HW_ERROR, the
two quadwords are converted from little-endian once (`:1547-1548`), and the `default`
branch logs ILLEGAL_COMMAND_ERROR (`:1575-1579`). The handler map is:

| Opcode | Command | What QEMU actually does |
|---|---|---|
| 0x01 | COMPLETION_WAIT | Validates reserved bits, optionally writes 8 bytes to guest memory, optionally sets STATUS[ComWaitInt] and raises the MSI (`:553-580`) |
| 0x02 | INVAL_DEVTAB_ENTRY | Logs reserved bits; otherwise only re-derives the address-space translation mode (`:1293-1314`) |
| 0x03 | INVAL_AMDVI_PAGES | Decodes the range from S and address, flushes IOTLB entries by domain, re-syncs shadow page tables for every matching address space (`:1460-1477`, `:1412-1457`) |
| 0x04 | INVAL_IOTLB_PAGES | Flushes by device ID, or one page when S=0 (`:1505-1527`) |
| 0x05 | INVAL_INTR_TABLE | Notifies the interrupt-remapping change listeners; no table is stored (`:1491-1503`) |
| 0x06 | PREFETCH_AMDVI_PAGES | Validates reserved bits and emits a trace event; no prefetch occurs (`:1479-1489`) |
| 0x07 | COMPLETE_PPR_REQUEST | Validates reserved bits and emits a trace event; no PPR entry is written (`:1316-1325`) |
| 0x08 | INVAL_AMDVI_ALL | Notifies a global IR change, resets the IOTLB, and replays every address space (`:1333-1352`) |

Three fidelity points come out of that map.

**Delta 15 - completion wait is synchronous.** `amdvi_completion_wait` performs its
optional memory write and its optional interrupt immediately, inside the command
execution, and returns (`amd_iommu.c:553-580`). There is no completion-wait state
machine, no timeout, and no window in which the command has been fetched but not
completed. The whole command buffer is likewise drained synchronously from
`amdvi_cmdbuf_run` (`:1583-1601`) while the guest's tail-register MMIO write is still
on the stack. A driver cannot observe "IOMMU busy" from this model, and the
`Completion-Wait loop timed out` branch that Linux carries (`iommu.c:1129-1130`) is
unreachable under QEMU. This is the section-4 Delta 15 (4.4) restated on the emulator
side; the earlier entry recorded the *consequence*, this one records the mechanism. [S]

**Delta 14 - there is no fetch-halt state.** The spec says the IOMMU stops fetching
commands after certain faults and requires software to reset `CmdBufEn` before it
resumes (`spec_cmd.txt:1163-1178`, p133). QEMU's buffer loop has no halted state: an
illegal command, an illegal devtab entry, or a failed command fetch each log an event
and the loop advances the head (`amd_iommu.c:1591-1600`). The command buffer state is
thus a two-state machine - running or not enabled - where the spec has three. This is
Delta 14's mechanism; the trap-bank entry in 4.4 covers what a driver should do about
it. [S]

**Delta 12 (restated for completeness) - invalidation has nothing to invalidate.**
INVAL_INTR_TABLE notifies listeners and stores nothing (`amd_iommu.c:1491-1503`),
because there is no IRTE cache; INVAL_DEVTAB_ENTRY likewise has no internal cache and
only recomputes a translation mode (`:1300-1313`, and the comment says as much).
Section 3.8 recorded the driver-facing consequence - invalidation is unobservable -
and asked for it to be carried here; the ledger entry is that the device has the
commands but not the caches. [S]

Two smaller shortcuts belong in the record. `iommu_inval_iotlb` carries a `FIXME`
that it does not honor the specified size: with S=1 it drops every entry for the
device ID rather than the requested range (`amd_iommu.c:1505-1527`), which is
conservative (an over-flush) and therefore performance-only. And
`amdvi_decode_invalidation_size` has a careful comment about Linux issuing
`(1 << 63) - 1` to mean "all pages," while the spec's whole-cache encoding is
`(1ULL << 51) - 1`; QEMU treats any first-zero bit at 51 or above as all-pages, so
the Linux shortcut is accepted (`:1378-1392`). [S]

### 5.5 The event log

An event record is 16 bytes (`AMDVI_EVENT_LEN`, `amd_iommu.h:157`).
`amdvi_encode_event` lays it out as DeviceID in bits 0:15, the 16-bit info field
- event code in its top nibble - in bits 48:63, and a related address in bits 64:127
(`amd_iommu.c:331-346`). The spec's record is 128 bits with the same field split
(`spec_event.txt:139`, `:149-156`, p136), so the record geometry is a fidelity
positive and the `AMDVI_EVENT_LEN 16` constant matches the spec's record size
exactly. [S]

Event-code coverage is where the model narrows. Table 42 defines nine codes:
`0001b` through `1001b`, with `1001b` printed twice in the extraction and `1010b`
through `1111b` marked reserved (`spec_event.txt:172-233`, p137). Two further codes,
`1101b` RMP_PAGE_FAULT and `1110b` RMP_HARDWARE_ERROR, appear in Tables 54-55
(`spec_event.txt:612`, `:630`) even though Table 42 calls that range reserved - an
internal inconsistency in the revision, already handled with Delta 8 and not
re-litigated here. QEMU defines six codes and they are exactly the first six:
`0x1` ILLEGAL_DEVTAB_ENTRY, `0x2` IOPF with the I flag at info bit 3, `0x3`
DEV_TAB_HW_ERROR, `0x4` PAGE_TAB_HW_ERROR, `0x5` ILLEGAL_COMMAND_ERROR, and `0x6`
COMMAND_HW_ERROR (`amd_iommu.h:149-155`). The value-to-meaning correspondence is
exact, including the 0x5/0x6 ordering. [S]

**Delta 20 - event-code coverage is 6 of 9 (11 with the RMP pair).** The three
missing codes are `0111b` IOTLB_INV_TIMEOUT, `1000b` INVALID_DEVICE_REQUEST, and
`1001b` INVALID_PPR_REQUEST / EVENT_COUNTER_ZERO. No QEMU path can produce any of
them: there is no IOTLB invalidation timer to time out, no "device not in a valid
request state" check that logs instead of faulting, and no PPR request path at all.
The RMP pair is out of scope per Delta 8. The gate consequence is that an
event-log consumer's per-code handling can only be validated for six codes under
QEMU; the remaining three need silicon or a synthetic event-injection harness. [S]

The logging gate has two behaviors that 4.5 recorded as the "E3 divergences," and
both are visible in one function. `amdvi_log_event` returns immediately when the log
is not enabled or when STATUS[EventOverflow] is already set (`amd_iommu.c:286-289`).
When the tail would meet the head - a full log - it sets EventOverflow and raises the
MSI **only if `evtlog_intr` is set**, then returns (`:294-301`). Two consequences:

- The overflow bit depends on the interrupt-enable bit. A guest that runs with
  EventIntEn clear can fill the log indefinitely and never see EventOverflow from
  QEMU, while the spec makes the overflow a log-state property independent of the
  interrupt enable. This is the first E3 divergence, restated as a mechanism: the
  spec's `EventLogEn` and `EventIntEn` are independent (`spec_mmio.txt:457-465`,
  p207), and the model ties the overflow flag to the second. [S]
- Once overflow is set, every subsequent event is discarded at the top of the
  function until software writes 1 to clear it. That matches the spec's
  "events are discarded after overflow" (`spec_event.txt:106-108`, p135), so the
  discard path is faithful; what is not faithful is the condition under which the bit
  first appears. [S]

The write-1-to-clear mechanism that section 4.5 carried as [U] can be closed here.
The spec says software clears EventOverflow by writing 1 to it in the status register
at MMIO offset 2020h (`spec_event.txt:125-126`, p135), and QEMU implements exactly
that: the only status mask installed is `amdvi_set_quad(s, AMDVI_MMIO_STATUS, 0,
0x98, 0x67)`, whose `0x67` write-1-to-clear mask includes bit 0 (`amd_iommu.c:2564`).
The observation is therefore [S] on both sides. The E3 item in 4.5 is upgraded
accordingly in this section's ledger, and the remaining caveat is cosmetic: QEMU's
write-1-to-clear mask also covers status bits 5 and 6 and its read-only mask covers
bit 7, all of which the spec leaves reserved. [S]

Two logging omissions are worth naming, both already Deltas from earlier sections:

- Every IO_PAGE_FAULT is tagged as an interrupt transaction. `amdvi_page_fault`
  unconditionally ORs `AMDVI_EVENT_IOPF_I` into the info field
  (`amd_iommu.c:351-361`), so the I bit is 1 even for a pure DMA fault. This is
  Delta 11 (3.8) on the emulator side: a consumer that discriminates on I would
  conclude every fault came from interrupt remapping. [S]
- A failed interrupt remap logs nothing. The `remap_fail` label returns the error
  directly (`amd_iommu.c:2340-2341`), and `amdvi_mem_ir_write` reacts with an
  `error_report_once` and a `TODO: log the event using IOMMU log event interface`
  (`:2371-2375`). Delta 9 (3.8) is the driver-facing consequence; the ledger entry is
  that the event interface exists and the remap path does not call it. [S]

### 5.6 DMA translation and the page walk

The walk is single-stage host translation. `amdvi_page_walk` (`amd_iommu.c:1893-1955`)
requires DTE[TV]=1, rejects `Mode >= 7` with a trace only, treats `Mode == 0` as
identity mapping with the DTE's permissions (`:1950-1954`), and otherwise calls
`fetch_pte`. `fetch_pte` (`:773-830`) starts from the DTE's page-table root pointer,
reads one PTE per level, ANDs permissions at every level including the DTE
(`:805-811`), returns "no mapping" for a clear present bit (`:813-816`), stops on a
leaf or large page whose next level is 0 or 7 (`:821-824`), and rejects a next level
that is not strictly smaller than the current one (`:826-829`). There is no second
walk, no guest CR3 table, and no GV/GLX/GCR3 field consumption anywhere in the
translation path. [S]

Three DTE outcomes are worth recording separately, because they differ:

- **DTE[V]=0 is passthrough.** `amdvi_as_to_dte` returns `-AMDVI_FR_DTE_V`
  (`amd_iommu.c:676-679`), and `amdvi_do_translate` handles that specific code by
  emitting an identity 4 KB mapping with `IOMMU_RW` (`:1976-1982`, `:1993-1997`).
  A device with no valid DTE is therefore untranslated and unrestricted. This is
  Delta 7 from 1.12, the inverse of the VT-d default; it is a model behavior that
  matches the AMD rule, and the gate must not treat "no DTE" as containment. [S]
- **DTE[V]=1 with DTE[TV]=0 returns nothing and logs nothing.**
  `amdvi_page_walk`'s comment is explicit that it deliberately does not fall through
  to passthrough (`amd_iommu.c:1902-1912`). But the early `return` leaves `ret.perm`
  as `IOMMU_NONE` from `amdvi_translate`'s initializer (`:2010-2016`) and no event is
  logged, so the request fails silently rather than as an IO_PAGE_FAULT. The spec's
  ILLEGAL_DEV_TABLE_ENTRY is the natural event here; the model emits none. [S]
- **`Mode >= 7` is also silent.** `amdvi_page_walk` traces and returns (`:1914-1918`),
  again with no event. The spec treats a reserved mode as an illegal DTE. [S]

**Delta 21 - the EFR advertises guest translation that the walk does not perform.**
`AMDVI_DEFAULT_EXT_FEATURES` sets GTSup (bit 4) unconditionally
(`amd_iommu.h:230-232`, written through `amd_iommu.c:136-147`), and the spec defines
that bit as "guest address translation is supported", with 0 meaning "only nested
address translation is supported" (`spec_mmio.txt:835-838`). The model has no guest
walk: `fetch_pte` is a single host-table walk, and the interrupt path rejects
guest-mode IRTEs with `error_report_once("guest mode is not zero")` (`:2085-2088`,
`:2148-2149`). A guest that reads EFR and concludes GCR3-based translation is
available will be wrong on QEMU in a way it would not be on hardware that clears
GTSup. This is not the same claim as "QEMU does not implement nested translation" -
it is that the feature register overstates the implementation, which is a fidelity
divergence a consumer can observe by reading MMIO 0030h. [S]

One fidelity positive belongs here. When the IOMMU is disabled (`IommuEn=0`), QEMU
returns a 4 KB identity mapping with read-write permission and a comment noting that
this corresponds to `iommu=off` rather than to a failure to supply a parameter
(`amd_iommu.c:2018-2026`). The spec says `IommuEn=0` means "no upstream transactions
are translated or remapped by the IOMMU" (`spec_mmio.txt:480-484`), so the model's
behavior is correct. The interrupt window is handled separately and maps identity
write-only (`:2027-2033`), which keeps the IOAPIC/MSI window reachable while a DMA
mapping is in place. [S]

### 5.7 Interrupt remapping and the PPR path

The model remaps MSI and MSI-X only. Two entry points exist: the x86-iommu callback
`amdvi_int_remap` (`amd_iommu.c:2344-2351`), which an emulated device's MSI message
takes, and `amdvi_mem_ir_write` (`:2353-2382`), which intercepts guest writes into
the xAPIC MSI window and constructs the message itself. `amdvi_mem_ir_write` defaults
the source ID to `AMDVI_IOAPIC_SB_DEVID` and overrides it with
`attrs.requester_id` when the attribute is specified, so an IO-APIC-originated
message is attributed to the special IVHD device (`:2359-2369`). [S]

IRTE layout follows the GA enable. With `ga_enabled` clear, a 32-bit IRTE is read at
`irte_root + (data & 0x7ff) * 4`; with GA enabled, a 128-bit IRTE at `irte_root +
(data & 0x7ff) * 16` (`amd_iommu.c:2041-2061`, `:2105-2124`). The field layouts are
`VALID` bit 0, `SUP_IOPF` bit 1, `INT_TYPE` bits 4:2, `RQ_EOI` bit 5, `DM` bit 6,
`GUEST_MODE` bit 7, then destination and vector; the GA form moves the vector and the
high destination byte into the second quadword (`:107-134`). The IRTE base comes from
the DTE's interrupt-remap root pointer, masked to bits 51:6 (`:2046`, `:2110`;
`AMDVI_IR_PHYS_ADDR_MASK`, `amd_iommu.h:283`). [S]

What the model consumes from the DTE is narrow. `amdvi_int_remap_msi` reads the
remap-enable bit from the third DTE quadword and passes the message through
unmodified when it is clear (`amd_iommu.c:2247-2251`); otherwise it enters the
delivery-mode switch, which dispatches fixed and arbitrated interrupts to
`__amdvi_int_remap_msi`, handles SMI with `error_report("SMI is not supported!")`,
and passes NMI, INIT, and EINT through the corresponding DTE pass bits
(`:2274-2309`). `__amdvi_int_remap_msi` then applies `IntCtl`: 00b aborts, 01b passes
the original message through, 10b remaps, 11b is a reserved error
(`:2175-2200`). Destination mode comes from MSI address bit 2 and only physical
destination is accepted (`:2320-2325`). [S]

Five findings follow, four of them already Deltas from earlier sections:

- **Delta 10 (3.8) - the intercept geometry is the xAPIC window, not the spec's HT
  base.** `AMDVI_INT_ADDR_FIRST 0xfee00000` and `AMDVI_INT_ADDR_LAST 0xfeefffff`
  (`amd_iommu.h:264-266`) describe the legacy local-APIC MSI window, and
  `amdvi_mem_ir_write` reconstructs the sender address as `addr +
  AMDVI_INT_ADDR_FIRST` (`amd_iommu.c:2361`). The spec composes the remap address
  from the HyperTransport interrupt base (`FD_F800_0000h | IRTE[23:2]`,
  `spec_intremap.txt:11-21`, p85), while QEMU synthesizes the delivered address from
  the xAPIC window and takes the IRTE index solely from MSI data bits 10:0
  (`amd_iommu.c:2047`, `:2111`). The two addressing models do not coincide, so the
  model cannot exercise the spec's addressing at all; this is the mechanism behind the
  3.8 entry. [S]
- **Delta 9 (3.8) - a failed remap produces no event.** All end-of-path failures pass
  through `remap_fail`, which returns the error code and nothing else
  (`amd_iommu.c:2340-2341`); the memory-write wrapper adds only an
  `error_report_once` and a `TODO` (`:2371-2375`). The event log is available and the
  remap path does not use it. [S]
- **Delta 12 (3.8) - there is no IRTE cache.** Invalidation notifies listeners and
  stores nothing (`amd_iommu.c:1491-1503`), and every remap reads the IRTE from guest
  memory. An IRTE rewritten without an INV_IRT therefore takes effect immediately
  under QEMU, which is the opposite of the stale-entry hazard that 3.7 and 4.6's
  third validation item ask about. [S]
- **Guest-mode IRTEs are rejected, not modeled.** Both the legacy and GA paths check
  `GUEST_MODE` and fail with `error_report_once("guest mode is not zero")`
  (`amd_iommu.c:2085-2088`, `:2148-2151`). QEMU can therefore never deliver a
  virtual-APIC interrupt through an IRTE, so Delta 10's guest-mode validation item in
  4.6 is silicon-only by construction. [S]
- **A reserved `INT_TYPE` is an error with no event.** Both paths treat `INT_TYPE >
  1` as reserved and return `-AMDVI_IR_ERR` (`amd_iommu.c:2090-2094`,
  `:2153-2157`). [S]

One behavior needs a flag rather than a Delta. `__amdvi_int_remap_msi` implements
`IntCtl=01b` ("pass") by copying the original message into the output and returning
success (`amd_iommu.c:2189-2191`), but its caller for fixed and arbitrated interrupts
then unconditionally re-encodes the output from the `X86IOMMUIrq` structure
(`:2280-2286`), which in that path was never filled - it is zero-initialized at
`:2220`. `x86_iommu_irq_to_msi_message` derives the address and data from exactly
those fields (`hw/i386/x86-iommu.c`, the function body near the file's end), so the
pass-through copy appears to be discarded and replaced by a destination-zero,
vector-zero message. This is a source-level inference, not something this dispatch
ran, so it is marked [SM]; if it holds, a driver that programs `IntCtl=01b` for a
fixed interrupt cannot validate pass-through under QEMU. It is recorded as an
observation, not numbered as a Delta, because the gate consequence is narrow. [SM]

**Delta 22 - the PPR path exists in name only.** The device decodes the PPR log base,
head, and tail (0x0038, 0x2030, 0x2038) and writes them back (`amd_iommu.c:1869-1883`
and the handlers those cases call), but nothing else uses them: `PPRSup` is never set
in the EFR, `PPRLogEn` and `PPREn` are not defined in the control register, there is
no `PPRLogRun` status bit, `COMPLETE_PPR_REQUEST` only validates and traces
(`:1316-1325`), and `INVALID_PPR_REQUEST` is one of the missing event codes from
5.5. A driver's PPR-log enable sequence will therefore appear to succeed - the MMIO
writes are accepted - while no PPR request can ever arrive and no log entry can ever
be written. This is Delta 22; it supersedes the looser "PPR non-functional" note in
the section-4 handoff with a mechanism-by-mechanism account. [S]

### 5.8 IVRS and IVHD emission

The ACPI table is built by `build_amd_iommu` (`acpi-build.c:1883-2007`) from the
device's current state, and it is called once during machine table construction
(`:2180`). Its shape is:

- **IVinfo** carries `EFRSup` bit 0 and the address-size encodings: GVASize 48 bits,
  PASize 52 bits, VASize 64 bits (`:1897-1902`).
- **IVHD entries** come from a PCI bus walk (`add_ivhd_entries_from_bus`,
  `:1772-1852`), which emits a "select" entry (type `0x2`) per device (`:1763-1765`),
  start-of-range (`0x3`) and end-of-range (`0x4`) pairs for a bus behind a bridge
  (`:1804-1809`), and an 8-byte alias-start-of-range entry (type `0x43`) plus an
  end-of-range for conventional secondary buses (`:1833-1839`). If the walk produced
  nothing, a type-`0x1` entry covering all devices is emitted (`:1916-1923`).
- **The IO-APIC special device** is emitted only when interrupt remapping is
  supported: an 8-byte entry whose low byte is `0x48` - decimal 72, the "Type 72"
  entry examined at B3 - whose device-type field (bits 63:56) is 1 for IO-APIC and
  whose DeviceID field carries `IOAPIC_SB_DEVID` (`acpi-build.c:1933-1939`). The
  comment cites Linux commit `c2ff5cf5294b`, which is the section 6 prior-art pin
  already found in source. No HPET special entry is emitted; the asymmetry against
  the HPET is the B3 item and is not re-argued here. [S]
- **The Type 10h IVHD** has virtualization flags `HtTunEn` bit 0, `iotblSup` bit 4,
  and `PrefSup` bit 6 (`:1943-1948`), then length, DeviceID, capability offset, MMIO
  base, segment group, IOMMU info, and a 32-bit feature report (`:1950-1965`).
- **The Type 11h IVHD** repeats the same blob with a 40-byte header and carries the
  extended attributes, the EFR image, and an EFR2 image that is hard-coded to zero
  (`:1970-2000`).

The feature report is a projection, not a copy. `get_amd_ivhd_feature_report`
(`acpi-build.c:1858-1880`) extracts only HATS, GATS, IASup, GASup, GTSup, and XTSup
from the EFR and places them at the IVHD shifts defined in `amd_iommu.h:303-308`
(HATS 30, GATS 28, GASup 6, IASup 5, GTSup 2, XTSup 0). Because the EFR that feeds it
is already a subset of the spec's register (5.3), the IVHD feature report is a subset
of a subset: a consumer reading the IVRS learns less than one reading MMIO 0030h, and
both are narrower than hardware. This is the mechanism behind Delta 17 (4.2) - the
firmware table describing the IOMMU rather than the IOMMU describing itself. [S]

Two configuration facts matter for interpretation. `dma-translation` is a base-class
property that defaults to true (`x86-iommu.c:148`), so on a default launch the EFR
keeps HATS at 6 levels and the IVHD attributes do not set HATDis; the `HATDis` bit is
emitted only when that property is turned off (`acpi-build.c:1991-1996`), in which
case the EFR's HATS field is forced to 11b at the same time
(`amd_iommu.c:142-145`). The two descriptions therefore stay consistent with each
other - a fidelity positive - but both describe the *configured* device, not a
capability ceiling. And `dma-remap` is a separate device property, default false
(`amd_iommu.c:2821-2825`); a MAP notifier registered without it fails realization
with `ENOTSUP` and the message `device %02x.%02x.%x requires dma-remap=1`
(`:2503-2539`). A vIOMMU-style consumer must therefore set `dma-remap=1`, while a
guest that drives the IOMMU natively does not. [S]

### 5.9 The fidelity ledger

The verdict vocabulary is fixed here and used in the table: *faithful* means the
model's behavior matches the spec or the AMD rule; *narrowed* means it implements a
subset without contradicting the spec; *approximated* means it implements the
behavior with reduced precision; *omitted* means the spec-defined behavior is absent;
*divergent* means the behavior is present and contradicts the spec; *model artifact*
means the behavior belongs to QEMU's host plumbing rather than to the device
contract. [S]

| Area | Spec or AMD rule | QEMU | Verdict | Delta / ref |
|---|---|---|---|---|
| Presence on q35 | Firmware enumerates an IOMMU when the platform has one | Opt-in dynamic sysbus device only | Omitted by default | `pc_q35.c:367` |
| MMIO aperture | EFR-conditional, can exceed 16 KB | Fixed `0x4000` | Narrowed | Delta 5; `amd_iommu.h:66` |
| Reserved-bit enforcement | Per-register masks | Only EFR and STATUS masked | Omitted | `amd_iommu.c:2561-2564` |
| EFR bit layout | Figure 0030h | Exact match, all bits | Faithful | `amd_iommu.h:161-168`; `spec_mmio.txt:738-855` |
| EFR content | Full feature set | Subset; 25 fields clear | Narrowed | 5.3 |
| GTSup | 1 means guest translation implemented | 1, but no guest walk | Divergent | Delta 21 |
| Exclusion range | Accesses bypass translation | Registers only, no consumer | Omitted | Delta 18 |
| Control 0018h | vIommuEn, DualEventLogEn, PPRLogEn | None defined | Omitted | Delta 19 |
| Status 2020h | Includes PPRLogRun | Absent | Omitted | Delta 19 |
| Command decode | Eight opcodes | Eight opcodes, exact meanings | Faithful | `amd_iommu.c:1550-1580` |
| Completion wait | Asynchronous, can time out | Synchronous and immediate | Divergent | Delta 15 |
| Fetch-halt state | Running / halted / disabled | Running / disabled | Omitted | Delta 14 |
| INVALIDATE_IOTLB_PAGES | Honors the S-bit range | Over-flushes by device ID | Approximated | `amd_iommu.c:1505-1527` |
| INVALIDATE_DEVTAB_ENTRY | Invalidates internal caches | No caches exist | Omitted | Delta 12 |
| INVALIDATE_INTR_TABLE | Invalidates the IRTE cache | Notifies listeners only | Omitted | Delta 12 |
| PREFETCH_IOMMU_PAGES | Prefetches page tables | Validates and traces | Omitted | `amd_iommu.c:1479-1489` |
| Event record | 128 bits, code/operand split | 16 bytes, same split | Faithful | `amd_iommu.c:331-346`; `spec_event.txt:139-156` |
| Event codes | 9 codes, plus the 2 RMP codes | 6 codes | Narrowed | Delta 20 |
| EventOverflow clear | Write-1-to-clear | Write-1-to-clear | Faithful | `spec_event.txt:125-126`; `amd_iommu.c:2564` |
| Overflow condition | Set on a full log, independent of interrupt enable | Set only when EventIntEn is on | Divergent | 4.5/E3; `:294-301` |
| Overflow discard | Discard until cleared | Discard until cleared | Faithful | `:286-289` |
| IO_PAGE_FAULT I bit | Reflects the transaction type | Always 1 | Divergent | Delta 11 |
| IR remap failure | Event logged | No event | Omitted | Delta 9; `:2340-2341`, `:2373` |
| IRTE cache | Cached; invalidation is meaningful | No cache | Omitted | Delta 12 |
| Guest-mode IRTE | Supported with a virtual APIC | Rejected | Omitted | `:2085-2088` |
| Interrupt addressing | HyperTransport base, IRTE-derived | xAPIC window, data-indexed | Divergent | Delta 10 |
| IntCtl=01b pass | Original message passes through | Copy appears overwritten | Suspected divergence | `:2189-2191`, `:2280-2286` [SM] |
| Destination mode | Physical and logical | Physical only | Narrowed | `:2320-2325` |
| SMI delivery | Supported | Explicitly unsupported | Omitted | `:2289-2292` |
| PPR log and requests | Full log plus request handling | Registers only | Omitted | Delta 22 |
| Page walk | Guest plus host stages | Single host stage | Omitted | Delta 21 |
| Permission ANDing | Every level, including the DTE | Every level, including the DTE | Faithful | `:805-811` |
| DTE[V]=0 | Pass through untranslated | Identity, read-write | Faithful | Delta 7; `:1976-1982` |
| DTE[V]=1, TV=0 | Illegal DTE event | Silent failure, no event | Divergent | `:1902-1912` |
| Reserved page mode | Illegal DTE event | Silent failure, no event | Divergent | `:1914-1918` |
| IommuEn=0 | No translation or remapping | Identity read-write | Faithful | `:2018-2026`; `spec_mmio.txt:480-484` |
| IVRS and IVHD shape | Firmware describes the platform | Type 10h and 11h emitted | Faithful | `acpi-build.c:1941-2000` |
| IVHD feature report | Full feature set | Six EFR fields | Narrowed | Delta 17; `:1858-1880` |
| IO-APIC special device | Type 72 entry | Emitted when IR is on | Faithful | `acpi-build.c:1933-1939` |
| HPET special device | Type 72 entry possible | Not emitted | Omitted | B3; same range |
| HATDis | Attribute of the described unit | Tied to `dma-translation` | Consistent | `acpi-build.c:1991-1996`; `amd_iommu.c:142-145` |
| EFR2 image | SEV-SNP image when supported | Zero | Omitted | Delta 4; `acpi-build.c:1999-2000` |
| Migration | Device state is migratable | Sysbus is unmigratable | Model artifact | `:2827-2830` |
| Reset completeness | All state returns to reset values | `ga_enabled` is not cleared | Model artifact | `:2541-2565` |
| Errata workarounds | 63, 746, SEV-SNP | None | Omitted | Delta 16; 4.5 |
| x2APIC/xtsup mismatch | Graceful report | `exit(EXIT_FAILURE)` | Model artifact | `:2804-2815` |
| MAP notifier without `dma-remap` | Not applicable | Realization fails with `ENOTSUP` | Model artifact | `:2519-2524` |

Three readings of the table are worth stating explicitly.

First, the faithful rows cluster in the *encoding* layer: the MMIO offsets, the EFR
bit positions, the command opcodes, the event-record geometry, the W1C mechanism, the
permission ANDing, and the IVHD type codes. That is exactly the layer a driver gets
wrong first, and it is the layer QEMU is genuinely useful for testing. [S]

Second, the divergent rows cluster in the *state and timing* layer: completion-wait
timing, the overflow trigger condition, the I bit, exclusive-range behavior, guest
translation, and interrupt addressing. These are the behaviors a containment proof
actually depends on, and they are the ones the model does not reproduce. [S]

Third, "omitted" is not automatically a defect in QEMU - a partial device model is
useful - but it is a defect in any gate that reports a green AMD-Vi result as
evidence for the omitted behavior. The gate's claim has to be scoped to the faithful
and narrowed rows. [S]

### 5.10 What the gate can and cannot prove

Section 2.10's proof gate asks whether the minimal path - discovery, mapping, EFR
validation, buffer allocation, DTE policy, register programming, enable order,
invalidation, completion - is correctly programmed, and whether the containment
outcome follows. Under QEMU the answer splits cleanly along the ledger.

**What a QEMU gate can establish (necessary conditions).**

- The driver finds and maps the MMIO region at the documented base and reads a
  coherent EFR. The EFR's bit layout is faithful, so a driver that mis-decodes
  GTSup, HATS, GATS, IASup, or GASup fails here for the right reason. [S]
- The driver encodes all eight commands correctly, and the IOMMU decodes the opcode
  field and logs ILLEGAL_COMMAND_ERROR for an unknown one. [S]
- The driver builds a device table and a page table that the model can walk, with
  permissions ANDed down to the leaf; an out-of-fence DMA produces an IO_PAGE_FAULT
  with the right record geometry. [S]
- The driver consumes the event log: head/tail discipline, 16-byte records, the
  write-1-to-clear overflow path, and the discard-until-cleared rule. The overflow
  *trigger* is divergent (E3), so the gate must set `EventIntEn` to exercise it; with
  `EventIntEn` clear the model will not raise the bit, and a test that expects it to
  will fail for the wrong reason. [S]
- The driver parses the firmware description: IVRS presence, IVHD Type 10h and 11h,
  IO-APIC Type 72, and the relationship between the IVHD feature report and the
  device's own EFR. [S]
- The driver's negative path works: DTE[V]=0 passes through (Delta 7), `IommuEn=0`
  passes through (a fidelity positive), and a clear present bit faults rather than
  silently succeeding. [S]
- The enable and disable ordering can be smoke-tested, including the reset path and
  the command-buffer pointer discipline short of the fetch-halt state (Delta 14). [S]

**What a QEMU gate cannot establish (the omitted and divergent rows).**

- Exclusion-range containment (Delta 18): no path honors the range, so a driver that
  relies on it looks correct against a model that ignores it.
- Guest or nested translation (Delta 21): GTSup is advertised but not implemented,
  and guest-mode IRTEs are rejected outright.
- PPR handling end to end (Delta 22): the log registers exist and nothing writes them.
- Dual event logs and virtualized IOMMU state (Delta 19): the fields do not exist.
- IRTE staleness and invalidation semantics (Delta 12): no cache exists, so the
  hazard the driver must defend against cannot be reproduced.
- Completion-wait timeout and fetch-halt recovery (Deltas 14-15): both states are
  unrepresentable, and the Linux branches that handle them are unreachable.
- Errata-driven behavior (Delta 16): no erratum is modeled.
- Event codes `0111b`, `1000b`, and `1001b` (Delta 20): no path produces them.
- Interrupt-address composition, logical destination mode, SMI delivery, and the
  `IntCtl=01b` pass-through path (Delta 10 and 5.7): each is absent, restricted, or
  suspected broken.
- Silent-failure semantics for `TV=0` and reserved page modes (5.6): the model fails
  without an event, so a gate cannot distinguish "driver handled the fault" from
  "no fault was reported."
- HPET special-device coverage (B3) and EFR2/SEV-SNP (Delta 4): not emitted.
- The dynamic relationship between the IVRS and a running guest: the table is built
  once, so HATDis cannot be observed to change as the guest programs DTEs.

**How to keep the gate honest.** Three rules follow from the table, and they are
what the dispatch's question is really asking for:

1. **Scope the claim to the row.** A green AMD-Vi gate should be reported as "the
   driver's discovery, mapping, EFR decode, command encoding, page-table
   construction, event-log consumption, and IVRS parsing work against the QEMU
   model." It must not be reported as "AMD-Vi containment works." The two statements
   differ by every omitted and divergent row above.
2. **Tag every acceptance test with its ledger tier.** The PR #171 isolation state
   machine's per-device tests should carry a QEMU-representable, QEMU-approximated,
   or silicon-only tag, derived from the verdict column. That turns section 4.6's
   five-item silicon plan and this ledger into one classification table instead of
   two overlapping lists.
3. **Use the model for what it is good at.** The faithful encoding layer is the
   cheapest place to catch a real driver bug - a wrong EFR bit, a wrong opcode, a
   wrong event-record offset, a wrong permission AND. The divergent state layer is
   where a QEMU pass is actively misleading, and where the gate must say so in
   advance rather than after a silicon surprise.

**Relation to 4.6's smoke-test list.** Section 4.6 named four things QEMU can still
smoke-test: the event log's presence and discard path (with the E3 caveats), Type 72
byte parsing against QEMU's own emissions, illegal-command event logging, and
command-buffer pointer handling short of the fetch-halt state. This section confirms
all four and adds five more that the ledger makes defensible: EFR bit-position
decoding, event-record geometry, the write-1-to-clear overflow clear, permission
ANDing including the DTE, and the `IommuEn=0` and DTE[V]=0 pass-through paths. Those
nine are the complete list of what a hardware-free gate may claim. Everything else in
sections 1-4 that depends on IOMMU state - the trap bank's families C, D, and E, the
errata, the IRTE staleness hazard, and the guest-mode validation - is silicon-only. [S]

**Bottom line for the dispatch.** QEMU's `amd-iommu` emulates enough of the
*programming surface* to catch driver-side encoding and ordering defects, and not
enough of the *state machine* to stand in for a containment proof. The gate can prove
that a driver says the right things to an AMD-Vi-shaped device; it cannot prove that
an AMD-Vi-shaped device contains anything. Section 2.10's gate remains necessary and
becomes cheaper and more honest when scoped this way; it does not become sufficient.

## 6. Prior art: what already implements AMD-Vi, and under what licence

### 6.0 Scope and method

The dispatch asks for "Linux (`drivers/iommu/amd/`), the BSDs, any Rust or
permissively licensed implementation, with licence and last commit date for each."
This section answers that literally and then says what each implementation is good
for. Two kinds of prior art are separated throughout, because they answer different
questions:

- **Guest-side drivers** program the IOMMU. They are prior art for the minimal path,
  the DTE policy, the enable order, and the fault/event handling that sections 2-4
  describe.
- **Device models** emulate the IOMMU. They are prior art for the register and
  bitfield layout and for the fidelity ledger in section 5, but not for driver
  policy.

The date convention is the last commit that touched the implementation's directory,
queried from the GitHub API on the date of this dispatch. A commit date and an author
date can differ by a few days when a change lands through a maintainer tree; both are
given where they differ. Where the most recent change is a tree-wide cleanup rather
than a change to the driver, that is stated, because it would otherwise overstate how
active the driver is. [S]

The licence rule from the project instructions applies: GPL code is read for
principle and never copied; permissively licensed code may in principle be reused, but
this dispatch is research-only, so nothing from any implementation is copied here. The
distinction that matters for sections 7-8 is narrower: only the permissive
implementations could ever be a source of code, and only the GPL ones can be a source
of *ideas about behavior* without also being a licensing problem. [S]

### 6.1 Linux: drivers/iommu/amd/

**Licence:** GPL-2.0 WITH Linux-syscall-note (`COPYING`, first lines). **Last commit
touching the directory:** `10bcc637f7a`, authored 2026-11-20 and committed
2026-11-27, "iommu/amd: Mark v2 page tables incoherent on Cezanne". The pinned clone
head is `2076c0591` (2026-12-04). [S]

**Size and shape:** thirteen files, 9,262 lines in total:

| File | Lines | Role |
|---|---|---|
| `init.c` | 3,516 | IVRS parsing, hardware init, enable/disable, errata |
| `iommu.c` | 3,522 | DMA-API ops, map/unmap, fault and event handling, IRQ |
| `amd_iommu_types.h` | 888 | All structures and feature bits |
| `quirks.c` | 93 | Three quirk sets, four DMI matches |
| `ppr.c` | 217 | PPR log handling |
| `pasid.c` | 155 | PASID support |
| `nested.c` | 239 | Nested (vIOMMU) support |
| `debugfs.c` | 315 | Debugfs exposure |
| `iommufd.c` / `iommufd.h` | 59 / 17 | iommufd integration |
| `amd_iommu.h` | 190 | Internal prototypes |
| `Kconfig` / `Makefile` | 47 / 4 | Build glue |

**What it covers:** v1 and v2 page tables, interrupt remapping, PPR, PASID, nested
translation, iommufd, debugfs, and a quirks table. It is by a wide margin the most
complete implementation, and it is the one sections 1-4 already mined for behavior:
the DTE change procedure (2.3.2), the event-log restart and ERBT1312 workaround, the
erratum gates, and the quirk sets. [S]

**What the last commit says about the prior art's health:** the most recent change is
a real functional fix for a specific family/model - v2 page tables are marked
incoherent on one 19h model because the IOMMU walks them without observing cached CPU
writes. That is a new erratum-class workaround landing in late 2026, which is direct
evidence that the errata surface in Delta 16 is not a historical artifact; new ones
still arrive. It is also a warning for the ladder in section 7: any implementation
that chooses v2 page tables inherits a coherency axis that v1 does not have. [S]

**Licensing consequence:** ideas only. Nothing in this document is copied from it,
and a future implementation must not be either. [S]

### 6.2 FreeBSD: sys/x86/iommu/amd_*

**Licence:** BSD-2-Clause (SPDX header, `amd_drv.c:2`). **Last commit touching the
directory:** `d6fd89254`, authored 2026-11-26 and committed 2026-12-03, "acpi:
acpivar.h: Include ACPICA's acpi.h, remove the latter in consumers". That is a
tree-wide include cleanup, not an AMD change, so the date overstates recent AMD
activity; the file headers carry a 2024 copyright, which dates the driver's
introduction. [S]

**Size and shape:** eight files, 3,919 lines:

| File | Lines | Role |
|---|---|---|
| `amd_drv.c` | 1,147 | Attach, IVRS iteration, hardware setup |
| `amd_reg.h` | 704 | Register and bitfield definitions |
| `amd_ctx.c` | 547 | Context (device table entry) management |
| `amd_idpgtbl.c` | 386 | Identity page tables |
| `amd_intrmap.c` | 351 | Interrupt remapping table |
| `amd_cmd.c` | 308 | Command buffer |
| `amd_event.c` | 283 | Event log |
| `amd_iommu.h` | 193 | Internal definitions |

**What it covers:** a complete DMA and interrupt-remapping driver integrated with
`busdma(9)`. The IVRS iterator validates subtable lengths and handles the Type 10h,
11h, and 12h forms (`amd_drv.c:83-129`), which is a useful cross-check on the
length-validation trap in 4.1: a real production driver treats a truncated or
corrupted IVRS as a hard error rather than trusting the table. [S]

**Why it matters more than its size suggests:** it is permissively licensed, it is
newer than Linux's driver, and it is scoped to roughly the same problem the minimal
path in section 2 addresses. A 3.9k-line BSD-2 implementation of DMA translation plus
interrupt remapping is a concrete existence proof that the scope is tractable without
the full Linux feature surface. [S]

**Licensing consequence:** permissive. Its ideas may be reused; this dispatch still
copies nothing. [S]

### 6.3 OpenBSD: sys/dev/acpi/acpidmar.c

**Licence:** ISC (permission-to-use notice, `acpidmar.c:2-10`). **Last commit:**
`b35a524b`, 2026-11-25, "improve intel S3 suspend/resume", which moves Intel queued
invalidation to a wait-completion indication and carries "various register and
descriptor definition fixes" - again a mixed commit, not an AMD-specific one. The
copyright line is 2015. [S]

**Size and shape:** one 3,539-line driver plus a 10,047-byte register/DTE header
(`amd_iommu.h`). The same file implements both Intel VT-d and AMD-Vi behind one
`bus_dma(9)` domain abstraction. [S]

**What it covers, and the one design choice that matters here:** identity and
passthrough mappings, domains, command issue with a real completion-wait
(`acpidmar.c:3121`), event polling (`:2998`), and DTE mode 3 (three-level page table)
for AMD (`:2468`). Interrupt remapping is deliberately not used: the file defines the
MSI window `MSI_BASE_ADDRESS 0xFEE00000L` (`:61`) with a comment that the IOMMU is not
wanted to remap MSI, and it identity-maps that window instead
(`:2151-2158`). [S]

That is the cleanest existing precedent for the section-3 question "does containment
need interrupt remapping on day one?" - OpenBSD answers no, and contains DMA without
it. It is not evidence that interrupt remapping is unnecessary for *all* containment
(a device that can inject an interrupt outside the fence is still a problem), but it
is evidence that the DMA-only minimal path is a shipped design, not a shortcut. [S]

**Licensing consequence:** permissive, and the closest in scope to our target. [S]

### 6.4 NetBSD

There is no in-tree AMD-Vi driver. The project wiki carries "Add IOMMU support in x86
native ports" as an active project proposal, last edited 2025-01-15, describing the
work as implementing machine-dependent IOMMU support for VT-d and AMD-Vi, requires
specific hardware, and notes that NetBSD already has machine-independent
`bus_space(9)` and `bus_dma(9)` layers used for IOMMU on other architectures. [S]

So there is no licence or commit date to record for an implementation. The absence is
recorded as `[SM]`: a project page describing work to be done is strong evidence that
the work is not done, but it is not a source-tree search. [SM]

### 6.5 Rust and other implementations

**OpenVMM: `vm/devices/iommu/amd_iommu`.** **Licence:** MIT (repository `LICENSE`;
the GitHub API reports SPDX `MIT`). **Last commit:** `266bf3cb`, 2026-12-04,
"amd_iommu: expose MSI capability MMIO shadows", which advertises
`MsiCapMmioSup` and routes the MMIO aliases of the MSI capability through the PCI
capability so both interfaces share state. [S]

**Size and shape:** `src/lib.rs` is 7,135 lines (287,773 bytes), plus a `src/spec`
subdirectory of layout definitions. It is a **device emulator** - its own module
documentation says it provides "emulated DMA address translation (IOVA to GPA via
device table and page table walking) and interrupt remapping for emulated PCI
devices" - so it is a newer sibling of QEMU's model rather than a guest driver. Its
commit message reports 181 `amd_iommu` unit tests. [S]

**The 3.11 question.** OpenVMM's commit message says its shadow layouts follow "AMD
IOMMU specification revision 3.11 section 3.4.8". That is a second independent
attestation that a revision 3.11 exists, alongside the crate note recorded earlier in
this dispatch. It does not establish that 3.11 is publicly obtainable; this dispatch
studied Rev 3.06 and did not obtain 3.11, so the revision's availability remains [U]
even though its use is now attested in two places. The practical consequence is that
any field added after 3.06 - the OpenVMM commit is about MSI capability MMIO shadows -
can be missing from this document's spec cross-checks, and that is a known scope limit
rather than an error. [S]

**Xen: `xen/drivers/passthrough/amd/`.** **Licence:** GPL-2.0. **Last commit:**
`37b3e8e7`, 2026-11-30, "AMD/IOMMU: check fault-reported dev ID against table limit",
which refuses to index the device table with a fault-reported ID beyond the table
limit. Nine source and header files plus a Makefile, 5,897 lines. It is a guest-side
driver and is therefore idea-only prior art under the project's licence rule. Its
last commit is itself a trap-bank-relevant hardening: a fault can report an
out-of-range ID, and the handler must not trust it. [S]

**Other Rust candidates.** A crate named `iommu-rs` appears in earlier project notes
as claiming a newer spec revision. This dispatch did not verify it, so it is recorded
as [U] and is not counted as prior art here. No other Rust AMD-Vi implementation was
found in this pass; the OpenVMM emulator is the Rust entry, and it is a model, not a
driver. [U]

### 6.6 What the prior art converges on, and where it diverges

**Convergence (strong evidence for the shape of section 2).** All four guest-side
implementations - Linux, FreeBSD, OpenBSD, Xen - share the same skeleton: a device
table indexed by DeviceID, a command buffer with a completion-wait handshake, an
event log with a write-1-to-clear overflow bit, and a page-table root per DTE. That
is four independent implementations agreeing on the minimal path's structure, which
is the best evidence available without hardware that section 2's eight steps are the
real shape of the programming surface rather than an artifact of one driver. [S]

**Divergence 1 - page-table formats.** Only Linux implements v2 page tables and the
features that come with them (PASID, nested translation). FreeBSD's
`amd_idpgtbl.c` builds identity page tables; OpenBSD sets DTE mode 3 and maps three
levels (`acpidmar.c:2468`). The minimal path's v1 DTE is therefore aligned with two
independent permissive implementations, not just with our reading of the spec. [S]

**Divergence 2 - interrupt remapping.** Linux and FreeBSD implement it; OpenBSD
deliberately does not and identity-maps the MSI window instead (`acpidmar.c:61`,
`:2151-2158`); QEMU implements it partially and divergently (section 5). So the
section-3 question has two production "yes" answers and one production "no", and the
"no" is from the implementation closest to our scope. [S]

**Divergence 3 - firmware-table trust.** FreeBSD validates IVRS subtable lengths and
rejects truncated or corrupted tables (`amd_drv.c:96-129`); Linux carries the
southbridge IO-APIC check that commit `c2ff5cf5294b` introduced in 2012, which
disables interrupt remapping when the IVRS lacks the expected IO-APIC entry. Both are
trap-bank behavior in production form: the table is treated as untrusted input, which
is exactly the stance 4.1 and B3 recommend. [S]

**Divergence 4 - maturity.** Linux is the outlier in feature breadth and review
depth; FreeBSD and OpenBSD are focused, permissively licensed, and recent; OpenVMM is
a well-tested emulator. None of this is a reason to copy; it is a reason to trust the
*behavioral* consensus where the four agree, and to treat their differences as the
places where the spec is genuinely ambiguous or underspecified. [S]

**On staleness:** every implementation above was touched between 2026-11-20 and
2026-12-04, so none of this prior art is stale relative to the dispatch date. The
2024 FreeBSD introduction date is the youngest guest-side driver; the 2015 OpenBSD
copyright is the oldest header, but the file is still actively patched. [S]

### 6.7 What this means for sections 7 and 8

Three conclusions carry forward.

1. **The minimal path has a permissive existence proof.** FreeBSD (BSD-2, 3.9k lines)
   and OpenBSD (ISC, 3.5k lines, DMA-only) show that a scoped AMD-Vi driver is a
   bounded problem. That sets the low rung of the ladder in section 7: the DMA-only
   rung is not speculative, and its cost is bounded by two shipped implementations of
   comparable scope.
2. **Interrupt remapping is a genuine fork in the ladder, not a detail.** With two
   production "yes" implementations and one production "no", section 7 can price both
   rungs honestly: DMA-only containment (OpenBSD-shaped) versus DMA plus interrupt
   remapping (FreeBSD-shaped). Section 3 already argued the second axis is needed for
   full containment; the prior art shows it is optional for a first rung.
3. **There is no Rust guest-side prior art.** The only Rust implementation found is a
   VMM device model. A Rust AMD-Vi guest driver would have no same-language prior art
   to borrow structure from, which is a risk to name in section 8 rather than to
   paper over: the register and bitfield definitions can be cross-checked against
   OpenVMM and QEMU, but the driver's ownership, locking, and buffer lifecycle
   patterns would be new work.

## 7. The ladder and its cost, in our units

### 7.0 Units, and the precedent this ladder mirrors

The dispatch asks for a ladder "in our units (dependency depth, expected cycles,
gates, uncertainty)" plus the hardware it needs. Those units are defined here so the
table in 7.10 can be read without ambiguity:

- **Dependency depth** is the length of the longest prerequisite chain, counting
  rungs. A rung that needs no earlier rung has depth 0.
- **Cycles** is the expected number of build, gate, diagnose loops before the rung's
  claim holds - not a schedule. A cycle is one full pass through whatever gate the
  rung requires, including the diagnosis of the failure it exposes.
- **Gates** names which gate kinds the rung must clear: host tests, the QEMU
  scenario, the project's close-gate ritual, the four-shard QEMU workflow gate for a
  kernel-touching change, and the bare-metal acceptance run.
- **Uncertainty** is low, medium, or high, with the specific unknown named. It is
  not a restatement of difficulty; it is the number of ways the rung can be wrong
  that the gate cannot distinguish.
- **Parallelism** names which rungs can progress at the same time.

The ladder deliberately mirrors the VT-d build's evidence structure (ADR-050): host
byte oracles, then a QEMU stage, then a blind silicon run. That precedent matters for
the cycle estimates. The VT-d host-oracle set closed 9 of 9 in a single build, its
QEMU stage took three conclusive iterations, and its silicon stage was one blind run
because the QEMU stage had already shaken out the driver. AMD-Vi is harder on the
last two rungs for three reasons: the QEMU model is partial and divergent (section 5),
the target firmware is unknown (the trap bank is the map), and there is no existing
in-repo AMD code to port the way the VT-d driver had a DMAR parser to grow from. [S]

### 7.1 Rung 0 - host-side definitions, encoders, and parsers

**What it delivers.** Spec-pinned encoders and decoders, all host-testable with no
hardware: the IVRS header and checksum, IVHD blocks of types 10h, 11h, and 40h, the
4-byte device entries (select, start/end of range, alias), the 8-byte special-device
entry (including the Type 72 IO-APIC form), the 32-byte DTE, the 16-byte command
structures, the 16-byte event record, both IRTE forms, and the EFR decode. A totality
property on malformed input - truncated tables, bad lengths, overlapping ranges,
out-of-range DeviceIDs - belongs here rather than at rung 5, because the parser is
the same code. [S]

**Why it is first.** Every later rung needs these types, and they are the one part of
the work that two independent implementations can cross-check on the host. The QEMU
bitfields (section 5) and OpenVMM's `src/spec` definitions (6.5) are independent
encodings of the same fields; a disagreement between them and the Rev 3.06 text is a
finding, not a bug in the test. [S]

- Dependency depth: 0.
- Cycles: 1 to 2. The VT-d analogue closed its nine oracles in one build; AMD has more
  structures, but they are the same kind of work.
- Gates: host tests only. No QEMU, no hardware, no kernel gate.
- Uncertainty: low. The layouts are pinned in the spec extraction and corroborated by
  two independent implementations; the only real unknown is the 3.11 delta.
- Parallelism: can run alongside rungs 1 and 5.
- Hardware: none.

### 7.2 Rung 1 - QEMU DMA containment (the Stage A analogue)

**What it delivers.** The eight steps of section 2 against QEMU's `amd-iommu`: find
the IVRS and the IOMMU's PCI function, map the MMIO region, validate the EFR, allocate
the device table, command buffer, and event log, build a device table in which every
device starts blocked and only the driven device gets a fence-domain DTE, program the
base registers in the documented order, invalidate, enable, and prove that a DMA
outside the arena produces an IO_PAGE_FAULT. [S]

**Why it costs more cycles than the VT-d analogue.** Section 5's ledger names the
places where a correct driver and the model disagree: completion-wait is synchronous
and cannot time out, overflow only appears when `EventIntEn` is set, DTE[V]=0 passes
through untranslated, the exclusion range does nothing, and guest translation is
advertised but absent. Each of those can cost a loop, because the symptom is "the
driver looks right and the scenario does not prove the intended thing." The expected
range is therefore wider than the VT-d stage's three.

- Dependency depth: 1.
- Cycles: 3 to 6.
- Gates: host tests, the QEMU scenario, the project close-gate ritual, and the
  four-shard QEMU workflow gate on the exact SHA, because the driver is
  kernel-touching.
- Uncertainty: medium. The plumbing is well understood; the open question is what a
  green QEMU run is allowed to mean. Section 5 answers it: the encoding layer, not the
  containment guarantee.
- Parallelism: after rung 0; can overlap rung 5.
- Hardware: none.

### 7.3 Rung 2 - silicon DMA containment (the acceptance rung)

**What it delivers.** The same driver on AMD hardware with a real IVRS: the fenced
device's own DMA outside the arena faults at the IOMMU, the event log records it with
the expected DeviceID and address, no other device regresses, and the governance
signals (fault count, kill switch, sentinel) behave as they do for VT-d. This is the
rung that turns "the driver says the right things" into "the device is contained."

**Why it is the expensive rung.** The trap bank is a list of ways this rung fails
without the driver being wrong: an IVRS that omits a device (A), an alias or special
device that widens the real DeviceID set (B), firmware that left the IOMMU enabled
(C), a command-buffer or completion-wait behavior that differs from the model (D),
and event-log or erratum behavior that only appears on this silicon (E). Each
family has a discriminator, but each discriminator costs a boot, and the boot is the
gate. The VT-d precedent needed exactly one blind silicon run only because its QEMU
stage had already reproduced the fault path; AMD's QEMU stage cannot reproduce as
much, so the expected cycle count is higher.

- Dependency depth: 2.
- Cycles: 4 to 8.
- Gates: bare-metal acceptance, the four-shard QEMU gate, host tests, and the
  close-gate ritual. Acceptance is not a merge gate (per the project's merge-bar rule);
  it is the evidence that the capability works.
- Uncertainty: high. The machine's firmware is the largest single unknown; the trap
  bank is the map of it.
- Parallelism: blocks the validation halves of rungs 3, 4, and 6.
- Hardware: the AMD test machine. See 7.9.

### 7.4 Rung 3 - event-log consumer, restart, and errata gates

**What it delivers.** The consumer half that section 4.6's containment checklist
requires: head/tail discipline, overflow detection and the 2.5.1 restart, the ERBT1312
read-back around the tail clear, the erratum-63/746/SNP gates, and fault attribution
using the I and PR bits. The code can be written against rung 1's model; only the
behavioral validation needs rung 2. [S]

- Dependency depth: 3.
- Cycles: 2 to 4. The code is small; the cycles are in the silicon-only
  discriminators (overflow timing, ERBT1312, errata gates).
- Gates: host unit tests for record decoding, the QEMU scenario for the presence and
  discard path, and silicon for the trigger condition and the errata.
- Uncertainty: medium. The ERBT1312 window is `[SM]` and the errata only fire on
  matching families, so a given machine may not exercise all of it.
- Parallelism: code after rung 1; validation after rung 2.
- Hardware: the AMD test machine for validation; none for the code.

### 7.5 Rung 4 - interrupt remapping (the full-containment rung)

**What it delivers.** The second containment axis from section 3: DTE interrupt
fields, the IRTE table in both 32-bit and 128-bit forms, remap and invalidation
ordering (the 2.3.2 discipline), and fault attribution for interrupt transactions.

**Why it is separate from rung 2.** DMA-only containment is a shipped design - OpenBSD
does exactly that (6.3) - and it is enough for the fence-domain model in ADR-050. It
is not enough for full containment, because a device that can still inject an
interrupt outside the fence has a channel the DMA fence does not close. Section 3's
answer to "on day one?" is therefore a scoping decision, not a technical one, and the
ladder exposes it as its own rung.

**Why it is expensive.** QEMU cannot validate most of it: the addressing model
differs (Delta 10), failures are not logged (Delta 9), there is no IRTE cache
(Delta 12), guest mode is rejected, and the pass-through path is suspect (5.7). The
real behavior is silicon-only.

- Dependency depth: 3.
- Cycles: 3 to 6.
- Gates: the four-shard QEMU gate proves only the encoding; silicon is the real gate.
- Uncertainty: high. The address composition, the cache behavior, and the
  pass-through semantics all have to be confirmed on hardware.
- Parallelism: code after rung 1; validation after rung 2; independent of rung 3
  except for shared event decoding.
- Hardware: the AMD test machine, plus a device that can generate MSI/MSI-X.

### 7.6 Rung 5 - firmware-table hardening and special devices

**What it delivers.** The fail-closed parser and the special-device handling that
family A and B depend on: checksum and length validation, all three IVHD block types,
Type 72 entries, alias ranges, start/end of range, duplicate and overlapping
DeviceIDs, and a policy for "the table does not describe a device I can see." [S]

- Dependency depth: 1 (it needs rung 0's types, not rung 1's driver).
- Cycles: 1 to 3, most of them host-test cycles against a malformed-table corpus.
- Gates: host tests; the QEMU scenario can supply QEMU's own IVRS emissions as one
  more corpus; silicon adds the real tables.
- Uncertainty: low to medium. The formats are pinned; the unknown is how much a
  given firmware gets wrong, which is exactly what the corpus is for.
- Parallelism: alongside rungs 0 and 1.
- Hardware: none for the code; the silicon tables are a bonus corpus.

### 7.7 Rung 6 - integration with the isolation state machine (PR #171)

**What it delivers.** The per-device admission and fault-gate wiring into the
isolation state machine: a device is admitted only with a fence-domain DTE, its
faults feed the state machine's evidence, and the kill switch and governance sentinel
behave as they do for VT-d.

- Dependency depth: 5 (it needs rungs 1, 2, and 4).
- Cycles: 3 to 5, mostly in the integration and the two-axis policy (DMA plus
  interrupt).
- Gates: kernel tests, the four-shard QEMU gate, and silicon.
- Uncertainty: medium. The integration shape is already established by the VT-d
  work; the new part is the second axis.
- Parallelism: last.
- Hardware: the AMD test machine.

### 7.8 What is deliberately not on the ladder

Four things are excluded, and the exclusion is part of the recommendation:

- **v2 page tables.** Linux supports them and its newest commit is a v2 coherency
  workaround for one 19h model (6.1). They are not needed for containment and they add
  a coherency axis. Defer until a concrete need appears.
- **PASID and nested/vIOMMU.** Linux-only among the drivers surveyed, and the QEMU
  model advertises guest translation without implementing it (Delta 21). This is a
  separate research programme, not a rung.
- **PPR.** The model has no working PPR path (Delta 22), and none of the containment
  arguments in section 3 depend on it.
- **SEV-SNP RMP event codes.** Delta 8, outside Rev 3.06's semantics for this purpose.

### 7.9 The hardware bill

The ladder needs no hardware through rung 1, and one machine from rung 2 onward. That
machine is a purchase decision for the operator, not a research finding; what follows
is only the requirement list the rungs impose.

**The machine.** It must be an AMD platform with AMD-Vi present and described in the
IVRS, in a family the trap bank covers (17h or 19h), with:

- A PCIe slot for a device that can be made to DMA outside the arena. A spare NIC is
  the cheapest such device; two devices are better, because the alias family (B) is
  easier to exercise with two.
- A PCIe-to-PCI bridge if the alias and range entries are to be exercised at all;
  without one, family B is only partly testable.
- Firmware that exposes the IOMMU state - at minimum a toggle, and ideally a way to
  see the IVRS and the pre-boot enable state. This is the one requirement that cannot
  be assumed from a product page, and it is the reason the purchase should be a board
  or workstation with documented firmware rather than a sealed laptop.
- An evidence path that does not require a serial port: the project already allows
  screen photographs on the bare-metal target, and a disk log sink works where the
  driver can reach it.
- The ability to boot the built image from removable media.

**What it is not.** The project's existing bare-metal target is not an AMD-Vi
platform, so it cannot serve this rung [SM]. A cloud instance is not a substitute for
the acceptance rung: an ordinary virtual machine does not give the guest OS control of
the physical IOMMU, so it can only do rung-0 and rung-1 work, which needs no hardware
anyway [SM].

**Why one machine, kept.** The rungs need it more than once: the family C sampling
wants an early boot and a warm restart, the errata gates want specific families, and
the IR rung wants a second pass after the DMA rung. A bench machine that stays
available is worth more than a faster one that is borrowed once.

### 7.10 Cost summary

| Rung | Depends on | Depth | Cycles | Gates | Uncertainty | Hardware |
|---|---|---|---|---|---|---|
| 0 - host definitions | - | 0 | 1-2 | host | Low | none |
| 1 - QEMU DMA | 0 | 1 | 3-6 | host, QEMU, close-gate, 4-shard | Medium | none |
| 2 - silicon DMA | 1 | 2 | 4-8 | host, QEMU, 4-shard, bare-metal | High | AMD machine |
| 3 - event log and errata | 2 | 3 | 2-4 | host, QEMU, silicon | Medium | AMD machine |
| 4 - interrupt remapping | 2 | 3 | 3-6 | host, QEMU, 4-shard, silicon | High | AMD machine + MSI device |
| 5 - table hardening | 0 | 1 | 1-3 | host, QEMU, silicon | Low-medium | none |
| 6 - PR #171 integration | 1, 2, 4 | 5 | 3-5 | host, QEMU, 4-shard, silicon | Medium | AMD machine |

**The critical path** is 0 -> 1 -> 2, then 4 and 6. Rungs 0 and 5 are the only ones
that can be fully closed with no hardware and no QEMU contention; they are also the
cheapest place to start. Rung 2 is the gate that makes every later claim real, and it
is the only rung whose cost is dominated by an unknown (the machine's firmware) rather
than by the code.

**What the ladder does not include.** It does not include a re-gate of the VT-d work,
and it does not assume the AMD lane can share the VT-d driver's tables: the two
architectures share the arena, the admission check, and the fault gate as concepts,
but not the on-hardware layouts. Section 2 already made that distinction; the ladder
keeps it.

## 8. Recommendation, and what would prove it wrong

### 8.1 The recommendation

**Build the lane, in the VT-d build's shape, and stage it so that no hardware is
bought before the hardware-free work is done.** Concretely:

1. **Do rungs 0 and 5 first, and treat them as deliverables rather than
   preparation.** The spec-pinned encoders, parsers, and malformed-table corpus need
   no QEMU and no machine, and they are the part of the work that two independent
   implementations can cross-check on the host. They also de-risk the two trap
   families that are pure parsing (A and B) before any driver exists. This is the
   cheapest rung and the only one that can close unconditionally.
2. **Then do rung 1, with the gate's claim scoped exactly as section 5 defines it.**
   A green QEMU run may be reported as "the driver's discovery, mapping, EFR decode,
   command encoding, page-table construction, event-log consumption, and IVRS parsing
   work against the QEMU model." It may not be reported as containment. The ledger in
   5.9 is the boundary, and the RETURN should cite it rather than restate a stronger
   claim.
3. **Do not buy the AMD machine until rungs 0 and 1 have closed.** Those rungs will
   change the driver - the IVRS parser, the DTE policy, the buffer setup, and the
   fault path are all exercised there - and a machine bought before them would sit
   idle while the free work finishes. Once rung 1 is green, buy to the requirement
   list in 7.9, not to a product tier.
4. **Ship DMA containment before interrupt remapping, and do not gate the first on
   the second.** DMA-only containment has a shipped, permissively licensed precedent
   (OpenBSD, 6.3) and is sufficient for the fence-domain model in ADR-050. Interrupt
   remapping is the immediate next rung, not a prerequisite, because a DMA fence that
   leaves the interrupt path open is a partial containment claim and should be
   labelled as such rather than presented as complete.
5. **Implement "blocked" as a valid DTE that maps nothing, never as an absent DTE.**
   This is the single most important design rule to carry out of section 2 and Delta
   7: `V=0` is pass-through on AMD, so a device with no DTE is not blocked, it is
   unrestricted. A blocked device needs `V=1, TV=1` and a page table with no present
   entries, or `V=1, TV=0` where that is honored, and the driver must never rely on
   the absence of an entry as a fence.
6. **Stay on v1 page tables and exclude v2, PASID, nested translation, and PPR.**
   The prior art shows the scoped driver is tractable (3.5k-3.9k lines in two
   permissive implementations); the excluded features are where the newest Linux
   fixes are still landing and where QEMU's model is least faithful. None of them is
   needed for the containment claim this document supports.

The recommendation is conditional on one external input: **the operator's decision on
the AMD machine**. If the machine is bought, the lane can reach rung 2 and make a
containment claim. If it is not, the lane stops at rung 1 and its value is the host
oracles, the table hardening, the QEMU ledger, and the trap bank - which is real value,
but it is not a containment proof, and the RETURN should say so.

### 8.2 What would prove the recommendation wrong

Each item below is a named test with an observable outcome, so the recommendation can
fail rather than be reinterpreted after the fact.

**Falsifier 1 - the machine cannot describe the device we need.** If the target
machine's IVRS omits, aliases, or mis-describes the DeviceID of the device to be
fenced, and the firmware offers no way to correct it, then DMA containment on that
machine is not achievable by driver policy, and the recommendation to buy that machine
is wrong. *Test:* at rung 2, parse the IVRS, compare it against the PCI topology, and
verify that every device to be fenced can be given a DTE. If the device's real
DeviceID is not in the table and cannot be reached through an alias entry, the
machine is the wrong purchase. This is trap family A/B and the discriminator already
exists in 4.1-4.2.

**Falsifier 2 - a silicon failure lands in a "faithful" row.** Section 5's ledger
classifies the model's behavior. If the first silicon run fails on a row the ledger
calls faithful, then the ledger is wrong, not just the driver, and the gate's scoped
claim has to narrow again. *Test:* classify every silicon failure against the verdict
column in 5.9. A failure in a faithful row falsifies the ledger; a failure in an
omitted or divergent row confirms it. This is the test that keeps section 5 honest
after the fact.

**Falsifier 3 - the cycle budget is exceeded.** The estimates in 7.10 are ranges. If
rung 1 exceeds nine cycles, or rung 2 exceeds twelve, the cost model is wrong and the
ladder should be re-scoped before more is spent - not necessarily abandoned, but not
continued on the same plan either. *Test:* count cycles as defined in 7.0. The
thresholds are stated here before the work so they cannot be moved afterwards.

**Falsifier 4 - the permissive prior art does not actually contain.** If FreeBSD or
OpenBSD turns out to identity-map everything rather than translate to a restricted
domain, then the "DMA-only is a shipped design" premise is false and the DMA-only
first recommendation loses its existence proof. *Test:* read each driver's enable and
map path and confirm that a device's DMA is confined to a restricted domain rather
than an identity map. OpenBSD's identity mapping is limited to the MSI window
(`acpidmar.c:2151-2158`); a broader identity map would falsify the premise.

**Falsifier 5 - the threat model does not include interrupt injection.** If the
PR #171 isolation state machine's adversary model excludes interrupt injection, then
rung 4 is not required for the stated goal and the ladder is over-scoped; if it
includes it, then DMA-only containment is insufficient as an end state and the
recommendation must always lead to rung 4. *Test:* read the PR #171 threat model.
This is a scope question for the operator and the state machine's owner, not a
research question, and it should be answered before rung 4 is scheduled.

**Falsifier 6 - `V=0` does not pass through on the target silicon.** The blocked-device
rule in 8.1(5) assumes Delta 7: an absent DTE is a pass-through, so it is not a fence.
If the target silicon faults instead, the rule is safe in the other direction - a
`V=0` device would be blocked rather than unrestricted - but the reason changes and the
trap bank's Delta 7 must be corrected. *Test:* at rung 2, leave one device's DTE clear
and attempt DMA. Either outcome is safe under the recommended rule, because the rule
does not rely on `V=0`; the test is about the documentation, not the design.

**Falsifier 7 - the machine is not bought.** This is the honest one. If the operator
declines the purchase, the recommended lane cannot reach rung 2, and the correct
response is to stop at rung 1 and report the research value rather than to keep
spending on a silicon plan with no silicon. The recommendation is conditional, and
this is the condition.

### 8.3 What this research does not settle

Four limits should be carried into any follow-on dispatch:

- **Spec revision 3.11.** Two independent implementations cite it (6.5), but this
  dispatch studied Rev 3.06 and did not obtain 3.11. Any field added after 3.06 may
  be missing from the cross-checks here. [U]
- **The specific target machine.** Its firmware, IVRS, and pre-boot enable state are
  unknown until it is bought and measured. Every trap-bank family has a discriminator
  for exactly this reason. [U]
- **Renoir-specific behavior.** Whether the target Renoir part supports guest vAPIC
  and which errata apply is unconfirmed [U]; the recommendations do not depend on it,
  but the rung-4 validation plan does.
- **ERBT1312 timing.** The interrupt re-arm window is `[SM]` and cannot be reproduced
  by the QEMU model; the rung-3 plan treats it as a silicon-only readback.

### 8.4 One-paragraph summary

AMD-Vi is a well-specified, actively implemented IOMMU with a bounded minimal path:
a device table, three buffers, an invalidation handshake, and a page-table root per
domain. The specification, the Linux driver, the permissive BSD drivers, and the
emulator models all agree on that shape, and they disagree in exactly the places
section 4's trap bank and section 5's fidelity ledger localize. The containment claim
that matters - a device's own DMA cannot leave the arena - is achievable on hardware
with a driver that is small by the standards of the existing VT-d work, provided the
firmware describes the device and the driver never mistakes an absent DTE for a fence.
QEMU can prove the encoding and the ordering; it cannot prove the containment. The
ladder is therefore staged: host oracles and table hardening now, QEMU next, silicon
only when the operator has decided on a machine, and interrupt remapping as the
second axis after the DMA fence holds.

<!-- APPEND-HERE -->