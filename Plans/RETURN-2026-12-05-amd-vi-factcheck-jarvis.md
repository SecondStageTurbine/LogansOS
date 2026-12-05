<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 554: AMD-Vi fact-check

Date checked: 2026-12-05 UTC. Branch: `codex/amd-vi-factcheck-jarvis`.
Reviewed all eight sections of `docs/RESEARCH-2026-12-05-amd-vi-FINDINGS.md`,
lines 1–4032, at base `6152dcc5cf0ecd60e7d40af0c9c90b2d809bd054`, against
relay 509 and the primary sources below. Line numbers in this RETURN refer to
that exact research file, not to temporary extractions.

**Verdict: FAIL as an implementation reference; retain as research with the
corrections below.** The principal problems are the omission of an arena-mapped
active device from the proposed minimum, incorrect control-field descriptions,
incorrect IVMD permissions, and overclaimed QEMU proof coverage. The warning that
an in-range all-zero AMD DTE permits untranslated DMA is correct. Much of the
emulator investigation and the staged research recommendation is useful.

No implementation, dependency, close-gate run, or disk reclaim was performed.
Only this RETURN is delivered. RAG health at `http://127.0.0.1:8404/health`
returned connection refused; known repository files were read directly.

## Checklist disposition

| Dispatch item | Result | Research lines / evidence and correction |
|---|---|---|
| 1. Every register, bit, width, command/event/IRTE fact in §§1–3 | **FAIL** | 120–171, 293–294, 492, 506–550, 586–629, 943–949, 1031–1052, 1644–1656, 1754, 1851; exhaustive field-family audit and corrections in §1 below. Use the raw PDF tables/figures, not the extraction, as the oracle. |
| 2. IVRS parsing and dependent §4 traps | **FAIL** | 225–229, 432–442, 2148–2160, 2246–2283, 2313–2325; §2 below distinguishes valid traps from incorrect parser and diagnostic claims. |
| 3. Smallest path actually contains a device | **FAIL** | 1273–1278, 1408–1418, 1460–1500, 1554–1579, 1590–1595. The path excludes arena translation and admits identity DMA. Required replacement sequence in §3. |
| 4. QEMU fidelity at a pinned commit | **FAIL overall; many individual PASS findings** | §§5.2–5.10, particularly 2816, 2861–2864, 2927–2928, 3013–3014, 3055–3057, 3108–3109, 3238–3263; detailed source-level dispositions and additional gaps in §4. |
| 5. Prior-art licence and latest-change claims | **FAIL** | 3419–3422, 3424–3438, 3466–3483, 3502, 3559, 3567–3571, 3627–3632. Verified SHAs/dates, licence corrections, and explicit freshness limitation in §5. |
| 6. Cost expressed in cycles/dependencies/gates, not human calendar time | **PASS for units** | 3642–3653, 3873–3881 use build/gate/diagnose cycles, dependency depth and gates. Dependency arithmetic and sequencing still need the corrections in §6. |
| 7. Recommendation follows; falsifiers are real tests | **FAIL as written** | 3919–3935, 3948–3999. Retain the staged v1 work, but fix arena admission, conditional firmware remedies, invalidation tests, and the evidence-versus-driver distinction; §7. |
| 8. Important omissions for a lane | **FAIL / omissions identified** | Missing requirements are attached to relevant findings throughout and collected in §8. Do not open a build dispatch without them. |

## Sources and reproducibility

Exact values below were read from downloaded raw PDF/source bytes, fetched with
curl, raw GitHub requests, or git. GitHub API metadata was initially available;
later calls hit its unauthenticated rate limit. Claimed project commits were
also fetched with git, which supplied author and committer timestamps.

- **S**: [AMD publication 48882, Rev 3.06-PUB, Apr 2021, raw archived PDF](https://web.archive.org/web/20220326040253id_/https://www.amd.com/system/files/TechDocs/48882_IOMMU.pdf).
  Retrieved 2,854,275 bytes, 299 pages; SHA-256
  `b1f9eb791adb49c333a18cc02133fb03675f62cb231d87ef7a5e9f056f717b38`.
  PDF page numbers equal printed page numbers for the citations here. Extracted
  with two parsers; also inspected rendered pages where table geometry mattered.
  This is the research's exact revision. No claim here that it is the latest
  revision. A 3.11 reference in another project's README is not a substitute for
  possessing and checking that PDF.
- **L**: [Linux snapshot](https://github.com/torvalds/linux/tree/2076c0591c1f232f3c1e6ce047f189bcf59610b4/drivers/iommu/amd),
  `2076c0591c1f232f3c1e6ce047f189bcf59610b4`.
  Raw `init.c`, `iommu.c`, `amd_iommu_types.h`, `amd_iommu.h`, `quirks.c`,
  the remaining directory files, `COPYING`, and `include/acpi/actbl2.h` checked.
  Unless specified otherwise, L line numbers use this snapshot.
- **Q**: [QEMU snapshot](https://github.com/qemu/qemu/tree/1774f2209b91274da1b83294a08ae1ab08995cd6/hw/i386),
  `1774f2209b91274da1b83294a08ae1ab08995cd6`, committed
  `2026-12-04T16:23:27Z`. Raw `amd_iommu.c`, `amd_iommu.h`, `acpi-build.c`,
  `acpi-common.c`, `x86-iommu.c`, and the stub checked. Q line numbers use this pin.
- **X**: [Xen snapshot](https://github.com/xen-project/xen/tree/7865b576a7050809c4d5ec33156ac869e7a9aa77/xen/drivers/passthrough/amd),
  `7865b576a7050809c4d5ec33156ac869e7a9aa77`, committed
  `2026-12-04T15:03:16Z`. Raw init/map files and directory history checked.
- **F**, **O**, **V**, **R**, **N**: FreeBSD, OpenBSD, OpenVMM, iommu-rs,
  NetBSD pins and direct links are in §5.
- **Repo**: the base above, `CLAUDE.md` I-14 and the 2026-12-05 rule,
  ADR-045, ADR-050, `kernel/src/drivers/iommu/{mod.rs,vtd_logic.rs,vtd_regs.rs}`,
  and `kernel/src/drivers/dma_isolation_logic.rs`.

## 1. Register and format audit — checklist 1

Each row is an explicit disposition of a field family, including all numeric
positions printed in that family in §§1–3. A PASS covers the stated encodings;
it does not validate a stronger behavioral inference elsewhere.

| Family / research lines | Result | Raw-source check / correction |
|---|---|---|
| Document identity, 24–31, 52–60 | **PASS** identity; **FAIL** one section reference | S really is 48882, 3.06-PUB, Apr 2021, 299 pages. Host page tables are §2.2.3; guest tables §2.2.6; commands §2.4; events §2.5. The PCI base capability is §3.2; §3.4 is MMIO. |
| IVRS top-level offsets/sizes and revisions, 84–118, 183–212 | **PASS** layout | S Tables 82–85, pp277–279: 36-byte ACPI header, IVinfo +36/4 bytes, reserved +40/8, IVDBs +48. Revision 01h permits 10h/11h; 02h also permits 40h. IVinfo fields 31:23 reserved, 22 HtAtsResv, 21:15 VAsize, 14:8 PAsize, 7:5 GVAsize, 4:2 reserved, 1 DMA remap, 0 EFRSup all match. `00203441h` decomposes correctly. GVAsize=2 means 48 bits in S capability +10h, p196; this need not remain [U]. |
| IVinfo meaning, 113–118, 195, 214–217 | **FAIL** inference | S Table 85 bit 1 signals pre-boot DMA protection and the need to remap device-accessed memory after OS load; its F0h/string-UID obligation is correctly reported. Bit clear does **not** mean an optional accelerator or absence of a containment boundary. Remove that inference. |
| IVRS hand-laid bytes, 120–171 | **FAIL** | OEM ID has size 6, but `CONTOSO` is **7 bytes**. Concatenating the listed bytes produces 77 bytes; fields after it shift by one, while Length stays 76. CE is the checksum for that malformed concatenation. Replace OEM ID with six-byte `CONTOS` and checksum with **1Dh**, retaining the other bytes, for a 76-byte structural fixture with sum mod 256 = 0. Detail below. S Table 83. |
| IVHD 10h offsets, Flags, IOMMU Info and Feature Reporting, 243–263 | **PASS** numeric fields | S Tables 87–91, pp282–284: +4/2 DeviceID, +6/2 capability, +8/8 base, +16/2 segment, +18/2 info, +20/4 features, +24 entries; flags 7..0 PPRSup/PreFSup/Coherent/IotlbSup/Isoc/ResPassPW/PassPW/HtTunEn; info UnitID 12:8 and MSInum 4:0. HATS 31:30, GATS 29:28, MsiNumPPR 27:23, PNBanks 22:17, PNCounters 16:13, PASmax 12:8, HE/GA/IA bits 7/6/5, GLX 4:3, GT/NX/XT 2/1/0 all match. |
| IVHD classes and 11h/40h layouts, 225–229, 265–286 | **FAIL** class; **PASS** offsets | S pp277, 280–288, Tables 92–99: **10h and 11h support fixed DeviceID entries; only 40h adds ACPI HID entries**. Headers are 24/40/40 bytes, and the listed shared offsets through EFR2 +32 and entries +40 are right. Table 93 explicitly limits 11h entries to fixed 4/8-byte entries. |
| QEMU example flags/features, 139–149, 288–295 | **PASS** arithmetic; **FAIL** depth interpretation | `51h` and `A0000064h` are computed correctly. HATS/GATS=`10b` means **six levels**, not five. S 0030h pp212–213 and Table 91; Q header 177–183. The later §1.7/§5 statements saying six are correct. |
| Device-entry sizes/type codes, 303–331, 351–387 | **PASS** with scope qualification | S Tables 100–107: 00h–3Fh 4 bytes, 40h–7Fh 8, 80h–FFh variable; ALL/SELECT/START/END 01/02/03/04; alias 42/43, extended 46/47, special 48, ACPI HID F0; special varieties IOAPIC=1, HPET=2. F0 offsets +4 HID/8, +12 CID/8, +20 UID format, +21 UID length, +22 UID are correct. Ranges are inclusive and immediately paired. Linux's shift formula applies only to types below 80h; its F0 case separately uses `uid_length+22` (L init.c:550–560). |
| IVHD DTE-setting byte / extended settings, 334–369 | **PASS** | S Tables 103/105: INIT/EInt/NMI bits 0/1/2 seed DTE 184/185/186; bit 3 reserved; SysMgt bits 5:4 seed 105:104; Lint0/1 bits 6/7 seed 190/191. Extended AtsDisabled is bit 31, lower 31 reserved. Reserved bit 3 is not an instruction to copy into HPTMode. |
| IVMD offsets/types, 403–424 | **PASS** layout; **FAIL** section number | S §5.2.2.2, Tables 108–109, pp294–295, not §5.3 (which is device tree). Types 20/21/22, 32-byte length, DeviceID +4, auxiliary +6, reserved +8, start +16, length +24 match. |
| IVMD flags/semantics, 426–444 | **FAIL** | S Table 110: bit 2 IW is **write permission**, bit 1 IR is **read permission**, not interrupt writes/remapping. Exclusion bit 3 and Unity bit 0 are right. Type 20h means applicability to all devices; it forbids mapping only **in conjunction with IR=IW=0**, not unconditionally. With ExclusionRange=1, the permission/unity bits are ignored. Replace the interrupt-region description throughout. |
| MMIO offset inventory, 459–481 | **PASS** offsets; **FAIL** GA label / incomplete counter description | S register index pp297–299 and §3.4 confirm 0000/0008/0010/0018/0020/0028/0030/0038, 0040/0048/0050, 00E0/00E8, 00F0/00F8, 0100–0130, 0158/015C/0160/0164, 0190, 01A0, 2000/2008/2010/2018/2020 and secondary pointers 2030–2090. 00E0/00E8 are **guest virtual APIC (GA) log base / tail address**, not a guest-VA log. 4000/4008/4010/4018 are configuration/bank locks. Counter +00 is the counter value, +08 source, with +10/+18/+20/+28 match/report registers (S §3.4.22, Table 80). |
| Device table geometry/base fields, 483–493, 571–575, 1362–1380, 1451–1455 | **PASS** fields; **FAIL** segment count wording | S 0000h p200: base 51:12, reserved 11:9, Size 8:0 gives `(n+1)*4096`; 32-byte DTEs, max 65,536 entries/2 MiB. **Seven additional** bases 0100,0108,…,0130 plus base 0000 give eight segments. Do not describe eight segment registers all living at 0100–0130. Table 13. |
| Control low and enable bits, 501–519 | **PASS** positions 0,1,2,3,4,8–17,28,29; **FAIL** widths/names | S 0018h pp203–207: InvTimeOut is **7:5**, not a single-bit enable at 5; GAMEn is **27:25**, not simply bit 25. HtTunEn means **HyperTransport tunnel translation**, not host translation tunneling. PassPW/ResPassPW mean request/response **pass posted write**, not passwords. Linux constants identify field shifts, not necessarily one-bit fields. |
| Control upper bits, 520–532 | **FAIL** mixed revisions and width | In S: 44:43 **reserved** (Linux's two-bit interrupt-remap mode is newer); 45 EPHEn, 47:46 HADUpdate, 48 GDUpdateDis, 50 XTEn, 51 IntCapXTEn, 52 vCmdEn, 53 vIommuEn, **54 only GAUpdateDis**, 58:55 reserved, 59 IRTCacheDis, 63:61 SNPAVICEn. Linux GCR3TRPMode at 58 must be marked outside the 3.06 field map. Linux's SNPAVIC shift 61 is the low bit of a **three-bit field**. 31:30 DualPprLogEn, 27:25 GAMEn, 24 SmiFLogEn, 23 SlfWBdis, 22 SmiFEn, 21:18 reserved CRW resolve the [U] gap. Do not merge a Linux shift list and a 3.06 register layout as one authority. |
| EFR lower fields, 539–554 | **PASS** 25:6 fields and encodings; **FAIL** proposed lower-field contents | DualPprLogSup 25:24, GAMSup 23:21, SmiFRC 20:18, SmiFSup 17:16, GLXSup 15:14, GATS 13:12, HATS 11:10, PC 9, HE 8, GA 7, IA 6 match S pp212–213. Bits **5 reserved, 4 GT, 3 NX, 2 XT, 1 PPR, 0 PreF**. EPH/HD/GIo/AttrFW are not in 5:0; their positions are 50/52/48/51 (and HASup 49). §5.3 later supplies the correct map; reconcile §1.7. |
| EFR provenance, 196, 534–535, 1342–1353 | **FAIL** interpretation | IVinfo[EFRSup] validates IVHD feature information; **PCI capability +00h[EFRSup]** controls whether hardware EFR/EFR2 registers are implemented (S pp210,235). S p275 requires honoring ACPI overrides. EFR decisions cannot automatically discard firmware ATS disable, HATDis or topology policy in favor of raw MMIO. Reading a whole implemented register is fine; relying on reserved field values is not. |
| Exclusion base/limit fields, 556–564 | **PASS** | S pp208–209: base 51:12, Allow 1, ExEn 0, limit low bits treated as FFFh; equal base/limit gives 4 KiB. SNP completion-store repurposing and the need for Allow/ExEn=0 are already present in **3.06**. |
| DTE bit positions, 581–630 | **PASS** numeric field map, with the following semantic/width corrections | S Figure 7/Table 7 pp61–70 confirms every listed field's bit location. Normalize backwards range notation to 60:58, 95:80, 127:107, 159:134, 179:160. Root 51:12, Mode 11:9, IR/IW 61/62, DomainID 79:64, I/SE/SA 96/97/98, IoCtl 100:99, Cache/SD/EX 101/102/103, SysMgt 105:104, SATS 106, IV 128, IntTabLen 132:129, IG 133, pass/IntCtl bits 184–191, vImuEn 207, guest identifiers 223:208/239:224, Mode0FC/AttrV 247/246 and SnoopAttribute 255:248 all match. |
| DTE semantic qualifiers, 586, 612, 625–629, 639–672 | **FAIL** qualifiers | HAD must be zero without **HASup**, while HAD=11 additionally requires HDSup; lack of HDSup does not forbid access-only HAD=01 on an access-capable unit. IG means **ignore unmapped interrupts / suppress interrupt IO_PAGE_FAULT logging**, not guest interrupt. Table 7 exempts **bit 245** from reserved-bit checking under SNPSup, not the whole 245:240 group. vImuEn/GuestID/GDeviceID also require global MMIO[vIommuEn]. TV=0 terminates required walks; V=1/TV=0 is a real blocking recipe for untranslated memory requests, not unexplained passthrough. V=0 passes memory requests but IV still independently controls interrupts. |
| DTE worked arithmetic, 680–699 | **PASS** | Qword0 `6000000080000803h`, DomainID 2 in qword1, and the 32 little-endian bytes are correct for the stated root/mode/permissions. This admits only what its page tables map; it is not an arena fence without those tables. S Table 7. |
| Command geometry/opcodes/masks, 711–735, 1507–1528, 1871 | **PASS** listed values; **FAIL** completeness if used as the architecture catalogue | S Figure 40 and Tables 34–41 confirm 16 bytes, opcode qword0 63:60, commands 01–08 and 05's DeviceID/reserved layout. **06 is PREFETCH_IOMMU_PAGES**, Table 39 (§2.4.6), although Linux has no corresponding constant. S also has **09 INSERT_GUEST_EVENT and 0A RESET_VMMIO** (§§2.4.9–10), so eight commands are not the complete 3.06 architecture. Linux store/int masks 1/2, page-invalidate S/PDE/GN masks 1/2/4, `7ffffffffffff000h`, 8192 bytes/512 entries match raw L. Buffer-space threshold at 1384 is **32 bytes**, not 32 entries. |
| Completion ordering, 737–742, 1505–1531, 1873–1883 | **PASS** need for wait; **FAIL** missing distinction | S Table 34 also defines **f at bit 2**: f=0 permits later independent commands to start while waiting; f=1 fences subsequent command execution. Completion covers prior invalidations; it is not a blanket claim that FIFO order serializes commands. Account for f and publication barriers in a byte oracle and lifecycle design. |
| Event size/code/operand layout, 746–769, 773–785, 1849–1857 | **PASS** general layout; **FAIL** flags/address descriptions | S Figure 51 and Tables 56/57: size 16, EventCode second dword 31:28, DeviceID first dword 15:0, PASID high 19:16, TR second dword 24, flags second dword 23:16. For IO_PAGE_FAULT, Address at +08 is **31:0**, not 31:2 (line 1851); 31:2 is the illegal-DTE record's address field. `EVENT_FLAG_I=8` means **interrupt request**, not instruction fetch (line 784). Instruction information uses NX/PASID context. The Linux numeric decoder masks are transcribed correctly; D/P interpretation depends on event/GN. |
| Event-code inventory and revision deltas, 1031–1052, 1165, 1239–1253, 1849 | **FAIL** chronology/completeness | S Table 42 really has stale/inconsistent rows, but detailed **Figure 62/Table 67 p159 define EVENT_COUNTER_ZERO=0Ah**; §§2.5.12–15 define guest-event fault=0Bh, vIOMMU hardware error=0Ch, RMP page fault=0Dh, RMP hardware error=0Eh. These are in the **same 3.06 PDF** (RMP Tables 54/55/70/71). Revision history pp17–18 explicitly adds SNP/vIOMMU. Delete the claim that 3.06 predates SEV-SNP and that all those events are newer-spec deltas. EFR2[SNPAVICSup] 7:5 is likewise already in 3.06 pp235–236; other listed EFR2 additions need separate revision checks. |
| Page-table fields/levels, 795–909 | **PASS** layout | S Tables 15–18: 4 KiB tables, 8-byte entries; PTE 62 IW,61 IR,60 FC,59 U,58:52 reserved,51:12 address,11:9 NextLevel,8:7 ignored,6 D,5 A,4:1 ignored,0 PR; PDE 62/61 permissions,60:52 reserved,51:12 next table,11:9 NextLevel,8:6 ignored,5 A,4:1 ignored,0 PR. PR=0 ignores the remaining bits. Levels 6..1 index 63:57/56:48/47:39/38:30/29:21/20:12; default sizes NA/2^48/2^39/2^30/2^21/4096 match. |
| Large-page and physical-width descriptions, 929–972 | **FAIL** labels/ambiguities | S Table 14 p76 puts `7_FFFFh`/`F_FFFFh` in **Address[63:32]**, not the three-bit NextLevel field; low address bits are all ones in those rows and NextLevel=7 selects size encoding. The 8 KiB/16 KiB/1 MiB/4 MiB/4 GiB examples and replication requirement are real. S p77 says replicated enlarged-page PTEs have identical contents, while p83 has inconsistent adjacent-base prose. Do not use the latter alone for an encoder; use Table 14 and independent vectors. S p78's `[63:53]` zero-fill prose also has an off-by-one typo: the actual SPA field is **51:0**, and Table 14 says 63:52 zero-extended. Record these as source inconsistencies, not new widths. |
| IR DTE fields/tables, 1672–1713 | **PASS** positions/encodings | S Table 7 and Tables 9/10 confirm IV, 4-bit IntTabLen with 2^n entries through n=11, IG, ITRP 179:134, 128-byte alignment, HPTMode and pass/IntCtl fields. IntCtl=00 aborts fixed/arbitrated without an IRT; 01 passes; 10 remaps; 11 reserved. IV=0 forwards interrupts. |
| Interrupt-type/DM table, 1644–1660 | **FAIL** DM cells | Rendered S Table 19 p86 has **DM=0 for the whole first group**, including SMI/NMI/INIT/ExtInt/Lint0/Lint1. Those cells are not X. The final two DM=1 rows overlap in the published table; the following note clarifies that types 2..F with DM=1 abort. Retain that qualification, rather than an invented don't-care table. MT encodings and the FD_F800_0000h base are transcribed correctly. |
| Basic IRTE, 1731–1747 | **PASS** | S Figure 15/Table 20 pp87–88: reserved31:24, vector23:16, destination15:8, GuestMode7=0, DM6, RqEoi5, IntType4:2, SupIOPF1, RemapEn0. Linux's union matches. |
| 128-bit IRTE formats, 1751–1758, 1835 | **PASS** positions; **FAIL** unqualified widths | Table 22 remap vector71:64, destination15:8 and low control byte match; Table 23 guest root115:76, vector71:64, GATag63:32, destination15:8, GuestMode7, IsRun6, GALogIntr2, SupIOPF1, RemapEn0 match. Table 23's `Vector[8:0]` and `Destination[8:0]` labels are **PDF typos: these spans have eight bits**. State eight explicitly; do not build nine-bit fields. With XT, Figure 19/20 pp93 extends destination to low bits31:8 and high127:120; report's Linux split and control bits50/51/17 are correct. |
| SMI and abort-event controls, 1614, 1648, 1711, 1900 | **FAIL** conflation; **PASS** need for separate policy | S **SmiFEn=Control22** enables filtering; **SmiFLogEn=24 only controls logging**. EFR SmiFSup=00 means SMI always passes. There is no universal DTE-only all-interrupt block. The [SM] uncertainty about IntCtl=00 logging can be narrowed: §2.2.2.2 p73 explicitly describes event logging for this abort when enabled. |

Additional corrections to §§1–3's implementation interpretations:

- **FAIL, lines 1016–1019:** Table 8's V=1/TV=0 row does not say all
  addresses forward untranslated; that text belongs to V=0. S Table 44 explicitly
  lists the untranslated-noninterrupt TV=0 fault. Remove this manufactured ambiguity.
- **FAIL, lines 1149–1152, 1246–1248:** an unused Linux `PAGE_MODE_7_LEVEL`
  constant is not evidence of a future seven-level hardware feature. S reserves
  mode 7; Q traces/rejects it. Keep the constant's existence and remove the inference.
- **FAIL, lines 1616, 1715, 1749, 1901:** Linux `clear_dte_entry()` does
  not unconditionally clear a previously configured interrupt mapping. Follow
  `amd_iommu_update_dte()` into `write_dte_upper128()` (L iommu.c:116–129,
  214–221): it preserves the existing interrupt word except reserved bits55:52.
  A device without an IRT can indeed have IV=0, but a device that already has one
  retains it across DMA-domain changes. A zeroed temporary `new` is not the final DTE.
- **FAIL, lines 1902, 3750:** ERBT1312 concerns clearing/re-reading the
  **status interrupt bit**, not clearing the log tail pointer. L iommu.c:1110–1147.
- **FAIL, lines 1899 and 1414:** not every transaction to a blocked DTE
  necessarily yields a record: suppression, disabled/full log, translation-request
  versus DMA handling, and special address ranges matter. The test must specify
  ordinary untranslated DMA with SA=SE=0, healthy logging and a declared address.

Corrected byte-oracle results (arithmetic checked independently with byte packing):

- The six-byte `CONTOS` repair gives header bytes at +08
  `01 1d 43 4f 4e 54 4f 53`; block begins at +30h and whole length is 4Ch.
  The original IVHD block's 28 bytes and feature dword need no arithmetic change.
- The DTE remains `03 08 00 80 00 00 00 60`, then
  `02 00 00 00 00 00 00 00`, then sixteen zero bytes.
- The level-1 PTE example remains `01 00 50 34 12 00 00 60`.
- The repaired IVRS is a **structural parser fixture**, not a complete valid
  bootable platform description: capability offset 0 is an illustrative placeholder,
  and a platform with a boot IOAPIC needs its actual special-device declaration.

## 2. IVRS-dependent trap bank — checklist 2

| Trap / research lines | Result | Source and correction |
|---|---|---|
| A1/A2/A3/A8: absent/rejected table, checksum, ACPI error, missing QEMU device; 1990–2019, 2065–2072 | **PASS** mechanisms | L init.c:608–622,3340–3347,3475–3481; Q realization/ACPI construction. Missing IVRS is not a diagnosis that a firmware toggle is off; retain the report's [SM] distinction and corroborate PCI/firmware state. |
| A4 Stoney Ridge, 2021–2031 | **PASS** real gate; **FAIL** first description of scan | L init.c:3489–3498 scans bus 0, **devices 0–31, function 0** for 1002:98e4. It does not scan functions 0–31 at device 0. The later sentence has the right interpretation. |
| A5 SME/microcode, 2033–2042 | **PASS** | L init.c:3792–3809 confirms Family17h, encryption-active and the reported microcode comparisons. Treat as a platform-specific gate, not a generic SNP rule. |
| A6 command-line off, 2044–2055 | **PASS** gate; **FAIL** unobservability claim | L init.c:3594–3602 and boot parser confirm disabling happens first. Disabling the driver does not erase ACPI tables or make firmware state categorically unobservable. `/proc/cmdline`, table inspection and PCI checks remain discriminators. |
| A7 CX16, 2057–2063 | **FAIL** discriminator bit | Driver requirement is real (L init.c:3349–3353), but CMPXCHG16B is **CPUID leaf1 ECX[13]**, not EDX[26] (which is SSE2). Raw [Linux CPUID feature definitions](https://raw.githubusercontent.com/torvalds/linux/2076c0591c1f232f3c1e6ce047f189bcf59610b4/arch/x86/include/asm/cpufeatures.h): CX16 at word4 bit13; XMM2 at word0 bit26. |
| B0 coverage, aliases, packing, segments, inclusive ranges, specials; 2101–2146 | **PASS** cited spec rules | S pp280–292, Tables 100–107 substantiate these. Treat the old spec's segment-0 sentence as an old platform limitation, not permission to ignore nonzero segment IDs in real IVRS. |
| B1 unlisted DeviceID, 2148–2168 | **FAIL** Linux/hardware conclusion | Missing firmware coverage is a real fault, but IOMMU lookup uses the **on-wire requester ID and RAM DTE array**, not a copy of the IVHD list. L `init_device_table_dma()` init.c:2833–2845 sets V and, without SNP, TV on entries **0..last_bdf** when a page-table mode is available, blocking previously zero entries with IR=IW=0; init.c:2432–2446 orders the final flush. This is not a guarantee about rounded allocation padding above last_bdf or disabled translation modes. Missing rlookup/admission is distinct from a V=0 hardware DTE. Check scope owner, actual requester ID, final DTE, and the padding separately. |
| B2 aliases, 2170–2194 | **PASS** real hazard; **FAIL** hardware-map wording | L alias-table initialization and parser confirm the self default and alias/range handling. That table is software metadata; hardware does not change a request's ID because software guessed an alias. Admit an entire indivisible alias group to one compatible domain or refuse. Test the emitted requester ID, not just the enumerated endpoint BDF. |
| B3 IOAPIC/HPET and Delta6 closure, 2196–2252 | **PASS** final closure; **FAIL** stale earlier discrepancy | Q bytes `48 00 00 00 00 a0 00 01` do match MADT IOAPIC ID 0. Delete the contradictory discrepancy at 398–399. IOAPIC/HPET handle matching and Linux override precedence are real; lack of a QEMU HPET entry is correctly observed, not proof that all real HPETs need one regardless of platform enumeration. |
| B4 missing/wrong IOAPIC disables IR silently, 2246–2247, 2254–2283 | **FAIL** silence claim; **PASS** failure class | L init.c:3266–3290 explicitly logs IOAPIC-not-in-IVRS / no-southbridge messages and **Disabling interrupt remapping**. Its loop is over registered MADT IOAPICs, looking each up in IVRS, not just IVRS special entries. Use those diagnostics as discriminators. QEMU's synthesized valid table is a positive fixture; malformed firmware inputs can still be injected in a host/parser or controlled firmware harness. |
| B5 F0 HID/UID matching, 2285–2311 | **PASS** mechanism | L init.c:1420–1454,1678–1741 supports the string/UID and override description. Enforce length/bounds before any UID read; report's source read does not establish a safe parser for arbitrary bytes. |
| B6 supported block types, 2313–2325 | **FAIL** | L `get_ivhd_header_size()` init.c:522–535 handles **10h,11h,40h**. An unsupported selected block can fail initialization; it is not sound to say every non-10/11 block is skipped and devices quietly become unmanaged. Repeated 10/11 descriptions of one unit are alternatives; L selects the highest supported format (3369), not two independent IOMMUs. |
| B7 self-exclusion, 2327–2349 | **PASS** source action; **FAIL** overgeneralization | L init.c:2056–2060 clears the IOMMU function's rlookup. Preserve the special handling; it does not follow that hardware routes its own walks through a software DTE merely because a generic list contains its BDF. |
| C pre-enabled handoff, 2351–2391 | **PASS** actual hardware state; **FAIL** QEMU impossibility | L init.c:247–254,2040–2048 detect it. Q reset clears enabled, but a guest can enable the model then hand off without device reset (e.g. controlled kexec). Distinguish reset semantics from reachability of warm handoff. |
| D1–D3 queue stall / completion timeout / restart, 2423–2483 | **PASS** real failure classes; **FAIL** overflow attribution and universal remedy | L queue/wait/reset code is real. S §2.4 p117 and Status[CmdBufRun] p241 identify command hardware/illegal-command faults as stop conditions. **Ordinary event-log overflow stops logging, not command fetching or DMA translation.** Diagnose run bits and actual error records; resetting head/tail is not proof a device or firmware failure is fixed. Lost invalidations must be reissued and completed before admission. |
| E1 restart / E2 ERBT1312 / E3 Q overflow dependency / silicon errata, 2516–2604 | **PASS** principal mechanisms; **FAIL** E3's second claimed divergence | S §2.5.1 and L restart/status handlers confirm restart and status-readback discipline. Q log overflow is incorrectly dependent on EventIntEn. Its lack of a *command-error* halt model is separate; not stopping commands on ordinary event overflow is not an additional spec violation. Errata63/746/SNP-size gates are source-supported, not universal AMD-family requirements. |
| “Ryzen 2000” correction, 1937–1976 | **PASS** board/DMI observation; **FAIL** sweeping historical inference | L quirks.c really contains three mapping sets/four machine matches rather than a CPUID Ryzen-2000 switch. Those are real AMD laptop firmware bugs. A two-commit history of the relocated file cannot prove there were no earlier affected-platform fixes in its old path. Keep board/BIOS/IOAPIC discriminators and avoid a CPU-generation-wide guarantee. |

## 3. Minimum containment and integration — checklist 3

**FAIL.** Lines 1568–1569 explicitly exclude arena translation; lines
1408–1418 use unrestricted identity for trusted DMA. This can demonstrate that
another device is blocked, but it cannot prove the driven device cannot leave
its DMA arena. ADR-050's actual fenced domain maps only the arena; its substrate
identity domain is a different class. The research itself asks for arena
translation in rung1 (3692–3697), contradicting §2's exclusion.

Other missing or unsafe steps:

1. **PCI/MMIO discovery is incomplete.** Validate the IVHD's PCI segment/BDF,
   capability chain and IOMMU capability; reconcile its MMIO base with capability
   +04h/+08h and Enable bit0. This capability base is **not an ordinary PCI BAR**
   (S §3.1, pp191–194; §2.3 p114). Respect the 16 KiB or 512 KiB aperture's
   corresponding alignment and map device memory with suitable cache attributes.
2. **Do not replace live tables during uncontrolled DMA.** Sample current
   enable/run state, own or quiesce affected devices, mask interrupts as needed,
   and wait for command/log run bits before changing their registers. Preserve
   containment through firmware handoff, reset and failure. Merely disabling an
   enabled IOMMU while a bus master runs opens physical DMA.
3. **Own all relevant translation paths.** Either support every IOMMU serving
   admitted devices or explicitly refuse unsupported topology. “Multi-IOMMU
   excluded” cannot mean declaring the whole machine protected after enabling
   one unit. Aliases and phantom functions form the admission unit.
4. **Initialize every allocated DTE to an explicit DMA block**, including
   padding, then give each driven device/group a valid v1 translating DTE whose
   leaf permissions map **only its permitted arena**. V=1/TV=1/Mode1 with an empty
   page is a useful blocked-device oracle; V=1/TV=0 is also a hardware DMA block.
   Use distinct DomainIDs for different roots/modes (S Table7 p67). Do not
   transplant Linux's temporary V=0 transitions into a hostile-device policy.
5. **Handle bypass policy explicitly.** Clear/validate inherited ExEn/Allow
   and DTE EX, or account for narrowly justified IVMD mappings that cannot expose
   governance memory. Inspect inherited MARC and system-management controls where
   applicable. “QEMU ignores exclusion, so skip it” (1460–1462) is unsafe on
   silicon. With SNP active, honor locked completion-store restrictions instead
   of blindly rewriting repurposed registers. Honor firmware ATS restrictions.
6. **Publish tables and commands coherently before their enable/tail stores.**
   Ensure pinning, physical contiguity where required, reserved-bit zeroing,
   architectural address width, page alignment, command/event base length codes,
   and memory barriers/cache maintenance. Coherent bit10 is material, not merely
   an optional IVHD flag. Below-4-GiB allocation is a permissible first-driver
   restriction, **not** an architectural rule for all three buffers; L's DMA32
   comment specifically concerns the device table and kdump.
7. **Enable a prepared event log, command engine and translation together or
   with proven sequencing.** S §2.3.1 pp114–115 supplies a single final control
   write setting EventLogEn, CmdBufEn and IommuEn. EventLogEn alone does not make
   logging operational with IommuEn=0 (S p207; Q control handler1654–1666).
   Read back control/run state and prove command completion. Keep bus mastering
   gated until the final fence and invalidations are effective.
8. **Invalidate more than DTEs when required.** S §2.4.2 p119 explicitly says
   INVALIDATE_DEVTAB_ENTRY does **not** invalidate translation-cache entries.
   Follow changes with domain/PDE-aware INVALIDATE_IOMMU_PAGES; handle old/new
   domain ownership, aliases, and IR invalidation as applicable. ATS-capable
   devices require ordered remote INVALIDATE_IOTLB_PAGES, or ATS must be disabled
   and any inherited translated-request state dealt with before admission.
   INVALIDATE_IOMMU_ALL does not flush remote IOTLBs (S p130). Finish with bounded
   COMPLETION_WAIT and observe its store; do not treat table readback as completion.
9. **Prove actual arena containment before enabling the product claim.** Perform
   successful in-arena DMA read/write with data comparison; attempt out-of-arena
   DMA against disposable canary pages and check unchanged bytes plus fault code,
   full requester ID and address; for forbidden reads, require an abort and verify
   that the device did not receive the canary contents. Exercise a previously
   allowed mapping followed
   by revocation/invalidation. Absence of a fault on the identity control is not
   proof the device issued DMA. Validate governance progress and bounded draining
   during a fault storm, not just the existence of one record.

Integration correction: lines 1280–1289/1585–1602 describe PR171's decision
function, and that base's `dma_isolation_logic.rs` indeed still refuses
`NotDriven` arena-only admission. **The standing rule in base `CLAUDE.md`
811–826 has since authorized arena-only DMA with the notice for
`iommu-not-driven`.** Record the policy/code discrepancy, rather than promoting
the old refusal as the current rule. An AMD driver must replace the fallback
notice only for devices/platforms whose containment is actually established;
IVRS presence or a compiled driver alone is insufficient.

## 4. QEMU source audit — checklist 4

All findings in this section are pinned to Q above. These are static source
findings, not a claim that an AMD QEMU scenario or physical machine was run.

**PASS findings retained:** fixed 4000h aperture and opt-in device; the IVRS
10h/11h emissions and correct IOAPIC handle; no effective exclusion handling;
GTSup advertised without a guest-CR3 walk; no guest-mode IRTE posting; PPR
register shells and trace-only prefetch/PPR completion; synchronous command
drain without the hardware command-error halt state; event records of 16 bytes;
interrupt-gated overflow status; W1C masks; I=1 on DMA IO_PAGE_FAULTs; no event
on an IR remap failure; no internal DTE or IRTE cache; IV=0 forward path; the
observed IntCtl=01 copy overwritten by re-encoding is a valid **source-level
inference**, still not a runtime measurement. Q c:136–147,280–361,553–580,
1293–1352,1479–1602,1654–1754,1893–1955,2041–2382,2541–2564;
Q h:49–66,149–183,229–232; Q acpi-build.c:1883–2007.

Corrections/additions to §5's ledger:

| Research claim | Result | Correct reading / raw Q source |
|---|---|---|
| 2816: resetting event head/tail on base write is not specified | **FAIL** | S §2.5 p134 explicitly requires that reset. Q c:1751–1754 matches this aspect. Its guard on EventLogInt rather than EventLogRun is a separate real discrepancy. |
| 2861–2864: advertised HE/performance counters | **FAIL** | `AMDVI_DEFAULT_EXT_FEATURES` contains **PreF, IA, GT, GA, HATS, GATS**, optionally XT; **not HE or PC**. Header defines HE/PC constants but never ORs them into the default. Q h:161–168,229–232; c:136–147. |
| 3013–3014: Status bits5/6/7 reserved in spec | **FAIL** | S Status p241 defines PprOverflow5, PprInt6, PPRLogRun7. The Q masks align with those bit kinds; lack of a working PPR producer is a separate omission. |
| 3055–3057,3262–3263: TV=0 / mode7 should be illegal-DTE events | **FAIL** event category | S Table44 p139 categorizes both the TV-not-set untranslated memory fault and reserved paging mode as **IO_PAGE_FAULT**. Q's missing events are real, but the expected code is 2, not 1. |
| 3108–3109,3256: only physical destination accepted | **FAIL** scope | The source-address DM rejection at c:2320 is **after** fixed/arbitrated paths already `goto out` at2286. Those remap paths populate `irq->dest_mode` from **IRTE[DM]** at2098/2161. Do not generalize the legacy pass-path check to all remapped interrupts. |
| 2927–2928,3335–3336: completion timeout impossible in QEMU | **FAIL** absolute claim | Normal valid commands complete synchronously; real fabric delay is absent. But a disabled/non-consuming queue, wrong store address, or failed store at c:566–572 can leave software's completion word unchanged and trigger its timeout. Fault-inject these in a host/QEMU harness. Hardware-specific fetch-halt behavior remains absent. |
| 2388–2391,3376–3377: pre-enabled state impossible | **FAIL** | Reset clears enabled, but enabled state can be constructed before a no-reset handoff. A mock register backend can also exercise this guest-driver branch. Do not equate “not synthesized by default firmware” with “untestable.” |
| 1620,1881,1895,2940–2946: invalidate commands are no-ops / unobservable | **FAIL** absolute claim | No internal DTE/IRTE cache is true. INV_IRT still notifies IEC listeners (c:1327–1331,1491–1503), and INV_DTE switches DMA address-space mode when `dma_remap` is enabled (1250–1313). IOMMU page translations **are cached** in `s->iotlb` (1961–1990). Test TLB invalidation and backend effects; do not claim that QEMU can never expose invalidation bugs. |
| 1891,3113–3123,3254: FEE versus HT base proves a functional addressing divergence | **FAIL** inference | Device-visible PCI MSI and internal HT interrupt encoding are different layers. S p86 itself relates its index to original MSI data10:0; S §2.2.9 p114 recognizes FEE MSI addresses. Q emulates the device-visible interface. Test input MSI index and output vector/destination; lack of an HT fabric model is not evidence of wrong MSI address composition. |
| 1554–1559,3308–3310: expected full fault DeviceID / out-of-table test | **FAIL**, additional gap | `amdvi_do_translate()` computes the full BDF at c:1961, but `amdvi_page_walk()` calls `amdvi_page_fault(..., **as->devfn**,...)` at1934, losing the bus byte. A nonzero-bus endpoint will not report the expected full DeviceID. Separately, `amdvi_get_dte()` c:622–640 reads base+devid*32 **without checking devid against devtab_len**; `amdvi_as_to_dte()` c:666–685 also lacks that bound check. An out-of-range ID can read adjacent guest RAM as a DTE instead of producing the spec's bounds fault. Mark both as explicit QEMU limitations. |
| 1865,2960–2965: general record geometry implies complete useful event operands | **FAIL** stronger inference | `amdvi_encode_event()` c:337–345 clears both words, then sets DeviceID, info and address only. It does **not populate DomainID/PASID D/P**. Along with the wrong I bit and devfn-only caller, this means the gate must not expect faithful attribution/flag decoding from these records. Synthetic host records must test that decoder. |
| 658–662,1410: Mode0 IR/IW permission recipe matches all QEMU paths | **FAIL** breadth | c:1950–1954 returns DTE permissions in the software walk, but `dma-remap` mode-selection c:1271–1274 sends Mode0 to `enable_nodma_mode()` without testing permissions. Do not use Mode0/IR=IW=0 as the portable emulated fence; retain the empty translated root and test both backend modes. |
| 1719,3091–3098: per-device IRTE length | **FAIL** omitted bounds limitation | `amdvi_get_irte()` and `_ga()` c:2041–2061,2105–2124 calculate root plus index but do not validate the index against DTE[IntTabLen]. A malformed/out-of-table IR index is another silicon/synthetic test, not a faithful QEMU negative control. |
| 3238: eight command meanings faithful | **FAIL** overstatement | Decode of 01–08 exists; prefetch/PPR completion are only validation/tracing and 09/0A are absent. Completion can be synchronous without violating its ordering contract; the hardware latency/failure coverage is what is missing. |
| 3246/2979–2986: six of nine, or eleven, event codes | **FAIL** denominator | Q defines/emits 01–06, but S's detailed event sections also include 0A–0E. Count the full baseline as **01–0E (14 codes)**, with the Table42 erratum noted; do not erase 0B/0C or merge 0A into 09. |

Gate consequence: QEMU can demonstrate useful **emulated** DMA blocking and
translation, including actual payload checks. It does not establish physical
AMD acceptance. The return value of an MSI write, absence of a log entry,
register readback, or a green parser test alone is not proof of containment.
Use real device DMA in the scenario; ADR-050's prior virtio/access-platform
trap applies here too. A CPU store to a test buffer does not traverse the
PCI endpoint's DMA address space.

## 5. Prior art and licences — checklist 5

All dates below were checked on **2026-12-05 UTC**. “Latest” means the last
path-touching commit visible in the inspected history, not repository HEAD.
Timestamps retain their timezone; OpenVMM's local Dec3 is Dec4 UTC.

| Project / research lines | Licence disposition | Commit/date check and source |
|---|---|---|
| Linux, 3419–3422 | **FAIL**. AMD driver files are **GPL-2.0-only**, not GPL-2.0 WITH Linux-syscall-note. The latter is from the top-level COPYING/UAPI convention, not these files. | Claimed change **exists and dates/title PASS**: [`10bcc637f7a657725dd8bbcc2b30d027acee6f2d`](https://github.com/torvalds/linux/commit/10bcc637f7a657725dd8bbcc2b30d027acee6f2d), author `2026-11-20T15:23:08Z`, commit `2026-11-27T12:18:30+01:00`, Cezanne incoherent-v2 fix. [Raw file SPDX](https://raw.githubusercontent.com/torvalds/linux/2076c0591c1f232f3c1e6ce047f189bcf59610b4/drivers/iommu/amd/init.c). Snapshot `2076c059…` actually has author/commit `2026-12-05T02:12:14Z`, so the stated Dec4 head date is wrong. **Latest-at-snapshot not independently established**: API rate-limited and the date-limited shallow history hit an unrelated shallow boundary. Do not call that boundary the last AMD change or silently certify the report's “last” claim. |
| FreeBSD, 3459–3483 | **PASS BSD-2-Clause** in the AMD files inspected. | **PASS** latest `sys/x86/iommu` and AMD-path change at inspected HEAD `7c41d571d78e902d69772b4c9c8659e74ef38cf6`: [`d6fd89254a9138af2837d7ee95e7edc4ec1eeaf4`](https://github.com/freebsd/freebsd-src/commit/d6fd89254a9138af2837d7ee95e7edc4ec1eeaf4), author `2026-11-26T10:57:44+01:00`, commit `2026-12-03T09:46:57+01:00`. Include cleanup description is correct. [Raw AMD driver/licence](https://raw.githubusercontent.com/freebsd/freebsd-src/d6fd89254a9138af2837d7ee95e7edc4ec1eeaf4/sys/x86/iommu/amd_drv.c). |
| OpenBSD, 3496–3518 | **PASS ISC-style** file notice. | **PASS** latest file change at inspected HEAD `504769a33491135eacbfd43f0d7871ce39313005`: [`b35a524bb584af153bc719fdbbfbb94c5eea80df`](https://github.com/openbsd/src/commit/b35a524bb584af153bc719fdbbfbb94c5eea80df), author/commit `2026-11-25T02:45:30Z`. Intel S3 description is correct. [Raw driver](https://raw.githubusercontent.com/openbsd/src/b35a524bb584af153bc719fdbbfbb94c5eea80df/sys/dev/acpi/acpidmar.c) has AMD and Intel support, but identity exceptions extend beyond MSI; see below. |
| OpenVMM, 3536–3557 | **PASS MIT**, repository LICENSE and file headers. | **PASS** latest AMD directory change at HEAD `c2cb3051ab90f4292a13ccfda6ac95d061e02916`: [`266bf3cb3d5b41dfba002818ff5beec549a33459`](https://github.com/microsoft/openvmm/commit/266bf3cb3d5b41dfba002818ff5beec549a33459), author/commit `2026-12-03T18:28:11-08:00` = Dec4 UTC. It is an emulator and really reports MSI MMIO shadow work and 181 tests; [licence](https://raw.githubusercontent.com/microsoft/openvmm/266bf3cb3d5b41dfba002818ff5beec549a33459/LICENSE). This review did not run those tests or independently obtain spec3.11. |
| Xen, 3559–3565 | **FAIL precision**. Inspected AMD init/map files expressly permit GPL **version2 or later**; record **GPL-2.0-or-later** for those files, not an unqualified GPL-2.0. Still ideas-only under repository policy. | **PASS** latest AMD-directory change at X: [`37b3e8e7badc34c18d0f76e90bbfbfa0619bc0df`](https://github.com/xen-project/xen/commit/37b3e8e7badc34c18d0f76e90bbfbfa0619bc0df), author/commit `2026-11-30T10:11:34+01:00`; fault-reported DeviceID bound check exists. [Raw init/licence](https://raw.githubusercontent.com/xen-project/xen/7865b576a7050809c4d5ec33156ac869e7a9aa77/xen/drivers/passthrough/amd/iommu_init.c). |
| NetBSD, 3524–3532 | **PASS qualified absence; no AMD-driver licence/date to invent**. | [Project page index](https://wiki.netbsd.org/projects/all-flat/) still lists native-x86 IOMMU support as work to do. Independently inspected source tree **`8520af21a75deef9895521e4f6404fae48a7a2b0`**, commit `2026-12-05T14:29:03Z`: tree search under `sys/arch/{x86,amd64,i386}` and `sys/dev` found no native AMD-Vi driver. FDT IOMMU infrastructure exists for other platforms. This is scoped source-tree evidence; the report's exact wiki edit date was not independently verified and should remain unverified. |
| iommu-rs, 68–75,3567–3571,3627–3632 | **FAIL survey omission**. Cargo workspace and AMD package declare **MIT OR Apache-2.0**; there are no standalone LICENSE files at this pin, which must be resolved before any vendoring. | [Repository](https://github.com/sergeyvolkovich/iommu-rs/tree/ea405de292bfe7482e9e1ff35a35e4fd4ca53507). HEAD **`ea405de292bfe7482e9e1ff35a35e4fd4ca53507`**, author/commit `2026-11-14T10:34:11Z`; latest AMD-path change **`721606e9f6b66a550b49d07e88fa582ed036c114`**, author/commit `2026-10-21T02:01:56Z`. Raw README, Cargo manifests and AMD modules inspected. It is a **no_std format/register-map/parser/page-walk library**, neither a complete guest driver nor only a VMM device model. Its existence defeats the blanket assertion that OpenVMM is the only relevant Rust structure. It is a candidate for independent review, not proof of silicon correctness or permission to copy unchecked layouts. |

Further §6 corrections:

- **FAIL sizes (3424–3438,3466–3477,3502):** raw pinned files have Linux
  **11,302 lines/13 files**, FreeBSD AMD **4,397 lines/8 files**, and OpenBSD
  `acpidmar.c` **4,082 lines**, not 9,262/3,919/3,539. Linux's displayed
  init/iommu/types/quirks counts should be 4274/4320/1062/105. FreeBSD's
  drv/reg/ctx/idpgtbl/intrmap/cmd/event/iommu counts are
  1289/764/620/421/395/358/321/229. Recompute scale arguments from actual pins;
  source line counts are not cycle forecasts.
- **FAIL FreeBSD type12h (3480–3481):** raw `amd_drv.c:83–85,120–126,148–178`
  handles **40h,11h,10h**. No 12h format is evidenced there.
- **PASS narrower BSD existence proof; FAIL universal containment inference
  (3514–3518,3972–3978):** OpenBSD has real translated per-domain DMA mappings
  and unloads, but also maps IVMD unity/exclusion regions
  (`acpidmar.c:2183–2191`) and identity-maps 0–16 MiB for ISA bridges
  (`2587–2596`). Its identity mapping is **not limited to MSI**. FreeBSD
  `amd_ctx.c:233–265` explicitly has both identity and translating domains.
  These demonstrate implementability; neither is a byte-for-byte proof of this
  project's strict arena policy.
- A 2024 copyright line alone does not date introduction (3463–3464); use git
  history before making that historical claim. The no-copy conclusion for GPL
  is sound; the claim that no code is quoted anywhere (3454) is overly broad
  given the earlier Linux snippets. That is separate from vendoring a driver.

## 6. Cost ladder — checklist 6

**PASS** the no-calendar-time rule. The numeric cycle ranges are estimates,
not measurements; mark them as such rather than source-attested [S]. ADR-050
really records 9/9 host oracles, three conclusive QEMU iterations and a blind
silicon pass, so it is a useful analogy, not a calibrated predictor of AMD cost.

Required corrections:

- Lines 3814/3881 define depth as longest prerequisite chain but give rung6
  depth5 while its prerequisites are 1/2/4, with depths1/2/3. Its depth is **4**.
- Rung0 cannot both be a prerequisite of rungs1/5 and be claimed parallel with
  their dependent work (3687,3804). Independent preparation may overlap; acceptance
  of the dependent parser/driver must await the required definitions.
- Basic parser safety, an arena-mapped active domain, coherent publication,
  bounded event handling, timeout failure policy, and admission/quiescence belong
  **before the silicon containment acceptance**, not optional later repairs.
  Thus rungs3/5 have required early subsets. IR remapping can remain a later
  scoped capability for a DMA-only claim, consistent with ADR-050.
- Do not require a PCIe-to-PCI bridge merely to exercise all aliases/ranges
  (3849–3850): phantom functions, firmware aliasing, multifunction/device quirks,
  SR-IOV and synthetic table cases also exercise scope issues. One selected AMD
  machine cannot prove all family15/17/19 errata. Mark unexercised discriminators
  N/A with their gates, rather than claiming the whole trap bank is accepted.
- Keep hardware procurement as an external decision. Nothing in this RETURN
  authorizes a purchase or chooses the research's conflicting laptop/bench targets.

## 7. Recommendation and falsification — checklist 7

**Retain, conditionally:** host encoders/parser corpus first, then a real DMA
QEMU scenario, then physical AMD acceptance; start with v1 and defer guest
translation/PASID/PPR. DMA-only scope is consistent with ADR-050, provided
active driven devices are actually arena-mapped. Interrupt containment is a
separate claim; do not certify full device containment while it remains open.
Do not make two IRTE formats or guest vAPIC mandatory for a first basic IR path.

| Proposed falsifier / lines | Result and replacement |
|---|---|
| 1: missing/wrong IVRS means no software remedy, 3948–3956 | **FAIL**. The report itself documents overrides and DMI fixes. Separate missing metadata from a genuinely unroutable/unidentifiable requester. Test PCI/requester topology, candidate override consistency, complete scope and actual positive/negative DMA. Refuse an unprovable device; an omitted IVHD entry alone does not prove the entire machine unusable. |
| 2: any silicon failure in a faithful row falsifies the ledger, 3958–3964 | **FAIL**. A driver encoding, coherency or device-programming bug can fail against faithful hardware. Capture raw inputs/state and replay a discriminating test against model/spec before attributing the failure. Only a matched-input behavioral disagreement falsifies the ledger claim. |
| 3: cycle thresholds, 3966–3970 | **PASS as a project stop/re-scope gate**, not a hardware falsifier. Count full cycles consistently and keep the thresholds fixed until an explicit revised estimate. |
| 4: inspect permissive map paths, 3972–3978 | **PASS as source inspection; FAIL premise** that OpenBSD only identity-maps MSI. Additional identity exceptions already exist. Trace each admitted class and required mapping; do not infer universal arena containment from BSD adoption. |
| 5: read threat model, 3980–3986 | **PASS as a scope decision**, not an experiment. I-14 includes IRQ storms/liveness as well as DMA. Define separately the DMA-memory guarantee, allowed MSI delivery and storm budget; IRQ isolation/acknowledgment/lock behavior needs a gate even when IR is deferred. |
| 6: V=0 experiment, 3988–3994 | **PASS only with a controlled disposable target and a positive DMA control**. Specify memory DMA, IOMMU enabled, exclusions off, requester verified and IV separately scoped; validate actual bytes, not only fault absence. A target-specific exception would amend the silicon evidence, not replace the spec's portable default rule. |
| 7: no machine bought, 3996–3999 | **PASS as an external feasibility condition**, not a technical falsifier. Stop at honestly labelled host/emulator evidence. |

Two additional proposed silicon tests need correction:

- Lines 2652–2655 demand observing stale delivery after omitting INV_IRT.
  **Not guaranteed**: S allows implementations without translation caches and a
  cached entry can be evicted. A missing-invalidation negative control can expose
  a bug but cannot prove one absent. Warm the mapping repeatedly; the required
  acceptance is that the old mapping is unusable after the **proper invalidate
  and completion** sequence. Use a deterministic cache model for the negative test.
- Lines 2658–2661 propose directly checking internal HT address composition from
  a software test. No measurement hook is supplied, and FEE/HT are different
  interfaces. Replace with measurable MSI input index, output vector/APIC
  destination, blocked-delivery counters, event records and allowed-delivery
  controls. Mark an internal fabric trace as unavailable unless instrumentation
  is actually provided.

## 8. Required additions to any AMD-Vi lane — checklist 8

1. **A source-pinned byte bank:** corrected IVRS bytes; 10h/11h/40h alternatives;
   F0 bounds; alias/special entries; blocked and arena DTEs; every command actually
   used, completion f/s/i bits; event code/type variants; basic IRTE and optional
   XT format. Include malformed length/zero-progress/overflow/range/duplicate
   cases and the known PDF inconsistencies. Do not build the oracle from the
   implementation under test.
2. **A precise trust/admission policy:** which substrate devices remain identity,
   which driven devices must be arena-mapped, aliases/phantom functions grouped,
   multi-unit/segment coverage, IVMD exceptions, hotplug/reset/resume and table
   lifetime. If a requester can bypass the IOMMU through peer-to-peer paths or
   unverified routing/source-ID behavior, a software DTE is not a complete
   isolation argument; constrain the topology or supply the platform evidence.
3. **A hardware state transition contract:** PCI capability enable/base ownership,
   UC/device MMIO access, coherent tables, atomic/publication order, inherited
   ATS/PRI and exclusions, synchronous revocation, and failure rollback that
   prevents active bus masters from becoming unrestricted. A global kill switch
   that disables remapping is a deliberate loss of protection and must quiesce
   protected DMA first when used as recovery.
4. **A fault-consumer contract:** bounded per-call work, no governance locks,
   per-requester storm handling/rate limiting, overflow/discard detection,
   command-run/error attribution, hardware-error registers when supported, and
   a fail-closed admission response to completion or initialization failure.
   Logs are evidence, not the blocking mechanism; missing logs are not success.
5. **An executable proof matrix:** host deterministic cache/timeout/overflow
   tests; QEMU real endpoint DMA and payload/canary tests including nonzero-bus
   IDs and the discovered model gaps; silicon allowed/forbidden DMA and revoke
   tests with actual bytes, fault address/requester, governance sentinel,
   continued unrelated-device operation, warm handoff and reset/resume checks.
   IRQ tests need an observable delivery/non-delivery control, not merely an
   expected log QEMU never emits. Identify which tests cannot run on the chosen
   hardware and preserve that uncertainty.
6. **A corrected policy handoff:** reconcile the newer `iommu-not-driven`
   arena-only-with-notice decision with the older source decision function;
   distinguish detection, initialization and per-device proven admission.
   Revisit the fallback rule only when the AMD capability actually lands, as
   the standing instruction requires.

Disposition for the next dispatch: accept the research's useful source map and
trap classes, require the corrections above before using its field tables or
minimum-path proof as design authority, and retain the physical AMD acceptance
requirement. This RETURN supplies no claim of AMD hardware validation.
