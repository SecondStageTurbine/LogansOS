<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 698 — OT-128 G0 Xe3 THINK design read (Dexter)

**MODEL:** DeepSeek (Dexter), high. Design read only: no code, no build, no QEMU run, no close-gate (docs-only
RETURN). **This is a design read, not a security review of built code.**

- **Reviewed:** `docs/THINK-2026-12-07-ot128-g0-xe3.md` on `claude/ot128-g0-xe3-think` @
  `64ea6ad4d03719b192e9907f50757453cab44e96` (one file, 206 lines). All THINK line numbers below are that file.
- **RETURN branch:** `deepseek/g0-xe3-think-dexter`, based on `origin/main` @
  `07b820df6` (the branch was cut after relay 697's RETURN landed; the THINK commit is unaffected).
- **Relay / dispatch:** RELAY 698, `Plans/RELAY-QUEUE.md:536`. The queue line names
  `Plans/DISPATCH-2026-12-06-relay-636-m1d-m1e-m1h-workingset.md`, but that file is relay 636 (M1d/M1e/M1h) and
  does not contain relay 698. **This is a dispatch-path defect:** the task text is the queue line, and the THINK
  commit/branch are the ones the queue line names. The PM should fix the 698 dispatch path.
- **RAG:** `curl --max-time 5 http://127.0.0.1:8404/health` was unreachable in this session (connection refused).
  Fell back to `git show` + grep/read, as the relay allows. Not a blocker.

## Sources read with git

Every claim below was checked against the raw tree at the pinned commit, not a summary:

| Source | Full commit | Date | Read from |
|---|---|---|---|
| Linux `drivers/gpu/drm/xe`, `include/drm/intel`, `drivers/iommu/intel` | `292ac9b693fa0ccb541abb54c60a8507507ce364` | 2026-12-06 | `torvalds/linux` |
| Mesa `src/intel/genxml`, `src/intel/dev`, `src/intel/compiler/jay`, `src/intel/executor`, `include/pci_ids` | `5c23a0adeddf2638eb8359271d6d881b8f695659` | 2026-12-06 | `mesa/mesa` |
| `linux-firmware` `xe/`, `WHENCE`, `LICENSES/LICENSE.xe` | `f567178d07c4873df35be4c7ae6bf2f3d289e860` | 2026-12-04 | `kernel-firmware/linux-firmware` |
| IGC `README.md`, `LICENSE.md` | `b076401c1d35127def8a35b71b868756be348e0a` | 2026-12-05 | `intel/intel-graphics-compiler` |

## Verdict

| # | Check | Verdict |
|---|---|---|
| 1 | Device facts: PTL `8086:B0A0`, graphics IP 30.00, two GTs, no local memory, 48-bit 4-level PPGTT, flat CCS | **PASS** |
| 2 | Firmware: compute needs only the GuC; GuC submission always; HuC upload optional; GSC after GuC and not needed | **PASS for a primary-GT-only compute image, with one named precondition** — mainline xe's media-GT HuC *init* is hard-required. Details below. |
| 3 | Load chain: GPU DMA from a GGTT address into WOPCM, below `GUC_GGTT_TOP`, so GGTT/WOPCM first | **PASS** — the G3a/G3b split is right; G3a must add forcewake and the WOPCM register lock, and its readback check needs a two-leg DMA. |
| 4 | Xe2/Xe3 PTE PAT bits; `COMPUTE_WALKER` from `xe2.xml` via `xe3.xml`'s import | **PASS** — one trivial line citation is off (`xe3.xml:2-6` is really `:3-6`). |
| 5 | Licence facts: `LICENSE.xe`, per-file SPDX, GPL exclusions, any missed GPL/dual file | **PASS with completeness notes** — the four paraphrased terms are accurate; two terms are omitted. The GPL list is complete for the top-level files; the 29 GPL-effective `tests/` files are not listed, and the two dual-licensed files are counted but not named. |
| 6 | 15-row trap bank, each with a no-serial discriminator; any missing well-known trap | **FAIL (completeness)** — the 15 discriminators are observable on the Zenbook; the bank is missing the GuC CTB/G2H response-timeout trap. |
| 7 | OT-132 dependency for the graphics VT-d domain; RMRR/boot-framebuffer point | **PASS (narrow)** — OT-132 is the right prerequisite but not the graphics-domain build; the RMRR conclusion is right, but "assumed unused after boot" is the USB rationale, not the graphics one. |

**Overall:** the THINK is a usable G0 input. The device facts, the GuC DMA/WOPCM chain, the Xe2/Xe3 PTE and walker
facts, and the top-level licence census are accurate. Before G3/G4 it needs two material corrections: (a) the
"GuC only" support claim is true for a **primary-GT-only** driver, but mainline xe's **media GT** makes a missing
`ptl_huc.bin` a hard probe failure; (b) the trap bank has no **CTB/G2H timeout** row, the first host-interface
failure after GuC `READY`. The licence section should name the two dual-licensed files and note the GPL test files;
the RMRR wording should be corrected but its conclusion is right. None of this changes the GuC-only firmware
recommendation for a compute-only image.

---

## 1. Device facts — PASS

**PCI ID is Panther Lake.** `INTEL_PTL_IDS` includes `0xB0A0` at `include/drm/intel/pciids.h:882` (the macro
starts at `:871`). Mesa's iris table agrees: `CHIPSET(0xb0a0, ptl, "PTL", "Intel(R) Graphics")` at
`include/pci_ids/iris_pci_ids.h:301`. The repo's own note already lists `8086:B0A0` as Intel Xe3
(`Plans/NOTE-2026-10-22-driver-coverage.md:28`). The THINK's line citations are correct.

**Graphics IP 30.00 / media IP 30.00.** `xe_pci.c:181` is `{ 3000, "Xe3_LPG", &graphics_xe2 }`; `:199` is
`{ 3000, "Xe3_LPM", &media_xelpmp }`. Xe3_LPG does reuse `&graphics_xe2` (`graphics_xe2` is defined at `:117`),
exactly as the THINK says. (There is a separate `graphics_xe3p_lpg` at `:123`, but the 3000 entry does not use it.)

**`ptl_desc`.** `:441-455` is the PTL device descriptor: 46-bit DMA mask `:443`; `has_flat_ccs = 1` `:445`;
`has_sriov = true` `:446`; `has_pxp = true` `:448`; `max_gt_per_tile = 2` `:449`; `va_bits = 48` `:453`;
`vm_max_level = 4` `:454`. The "two GTs per tile" claim is the descriptor field; the two GT types are assigned in
`xe_pci.c:646-652` (GT0 `XE_GT_TYPE_MAIN`, GT1 `XE_GT_TYPE_MEDIA`). The THINK's "primary GT (render and compute
engines) and a media GT" matches that split.

**No local memory.** Mesa's `intel_device_info_ptl` sets `.has_local_mem = false` at
`src/intel/dev/intel_device_info.c:1269-1272` (`XE3_CONFIG(PTL)`). The Linux descriptor does not set the dGFX
feature block, so PTL is an integrated/system-memory part. The THINK's conclusion (weights already in RAM can be
mapped, not copied) follows.

**48-bit, 4-level PPGTT and flat CCS.** `va_bits = 48` and `vm_max_level = 4` (`xe_pci.c:453-454`) are the
4-level page-table claim; `has_flat_ccs = 1` (`:445`) is the flat-CCS claim. All pass.

**One wording note.** The THINK says "two GTs per tile (`max_gt_per_tile = 2`)". That is the descriptor's maximum
per tile, not a statement that PTL has more than one tile; the item's "two GTs" is correct either way. No fail.

## 2. Firmware — PASS for the primary-GT-only compute image, with a named precondition

The THINK's individual facts are right; its "compute needs only the GuC" conclusion is right **for the
primary-GT-only compute image it proposes**, but not for a full mainline-xe-style two-GT init. The precondition is
the HuC **init**, not the HuC upload.

**GuC submission is the only mainline path.** `xe_device_uc_enabled()` returns `true` unconditionally at
`drivers/gpu/drm/xe/xe_device.h:117-120`; `xe_uc_load_hw()` would return early if it were false
(`xe_uc.c:186-188`), which is dead code on this tree. There is no execlist fallback in mainline. PASS.

**GuC file.** `XE_GUC_FIRMWARE_DEFS` has `PANTHERLAKE, GT_TYPE_ANY, major_ver(xe, guc, ptl, 70, 54, 0)` at
`xe_uc_fw.c:119`; `MAKE_FW_PATH`/`fw_filename_major_ver` (`:149-155`) makes that `xe/ptl_guc_70.bin`. Linux
requires at least 70.54.0; `WHENCE:5984-5985` says the shipped file is GuC 70.83.0. The THINK's version/path claim
is exact. (Size/hash verified in §5 below.)

**HuC upload is optional only when HuC is not loadable.** `xe_huc_upload()` returns 0 when
`xe_uc_fw_is_loadable(&huc->fw)` is false at `xe_huc.c:128-133`. That is the exact behavior the THINK cites.
HuC authentication is after GuC load and is explicitly non-fatal: `xe_uc.c:223-228` logs and continues ("continuing
with no HuC"). The THINK calls the auth asynchronous; it is actually synchronous at `:224`, but non-fatal, so the
practical claim stands.

**The precondition: HuC init on the media GT.** `xe_huc_init()` calls `xe_uc_fw_init()` and returns its error at
`xe_huc.c:84-86`; `xe_uc_init()` propagates a HuC init error at `xe_uc.c:64-70`; `xe_gt_init()` is called for every
GT in `xe_device.c:1012-1015`, and the first error fails probe. On PTL the primary GT is made
`XE_UC_FIRMWARE_NOT_SUPPORTED` (`xe_huc.c:79-82`, graphics version > 1255), but the media GT is the supported one,
so a missing/unusable `xe/ptl_huc.bin` on the media GT fails the whole driver at init. **This is the path the
question asks about.** For a driver that brings up only the primary GT (the THINK's compute-only image), the HuC
file is not needed: the primary GT is NOT_SUPPORTED, and `xe_huc_upload()` returns 0. For a mainline-xe-style
two-GT init, `ptl_huc.bin` is a precondition even though the upload itself is "optional".

**GSC is not needed for compute and is loaded after the GuC.** `xe_uc_load_hw()` starts the GSC only after GuC
communication, default LRCs, power control and RC6 (`xe_uc.c:230-231`); `xe_gsc_load_start()` queues work and does
not block (`xe_gsc.c:511-544`). The GSC is only instantiated on the media GT (`xe_gsc.c:411-415`). Missing **or
unparseable** GSC is tolerated from Battlemage on: `xe_gsc.c:423-427` returns 0 when the GSC firmware is
unavailable (`!xe_uc_fw_is_available`) on `platform >= XE_BATTLEMAGE`; PTL is in that class. So GSC is not a
precondition. The only GSC init failure left is after the firmware is available (an alloc/proxy failure at
`xe_gsc.c:431-433`), not a missing or malformed blob; a compute-only image that omits the GSC avoids even that.

**GSC file name.** `XE_GSC_FIRMWARE_DEFS` has PTL `major_ver(xe, gsc, ptl, 105, 1, 0)` at `xe_uc_fw.c:145`;
`fw_filename_gsc` uses the second number (`b`, the compatibility version) at `:158-159`, producing
`xe/ptl_gsc_1.bin`. `WHENCE:5981-5982` gives that file's release as 105.0.2.1397. The THINK's naming explanation is
correct.

**HuC/GSC file names.** PTL HuC is `no_ver(xe, huc, ptl)` at `xe_uc_fw.c:132`, i.e. `xe/ptl_huc.bin`;
`WHENCE:5987-5988` gives HuC 10.3.3. Correct.

## 3. Load chain — PASS

**The DMA transfer is exactly as the THINK describes.** `uc_fw_xfer()` at `xe_uc_fw.c:866-909`:

- source is the firmware BO's GGTT address plus `css_offset` (`:878-881`), written to `DMA_ADDR_0_LOW/HIGH` with
  `DMA_ADDRESS_SPACE_GGTT` (`:881`);
- destination is the WOPCM offset (`:884-885`), with `DMA_ADDRESS_SPACE_WOPCM` (`:885`);
- size is `sizeof(struct uc_css_header) + ucode_size` (`:891-892`);
- `START_DMA` is set in `DMA_CTRL` (`:895-896`);
- the wait is 100,000 microseconds (`:899`), i.e. 100 ms, and the caller errors if it times out;
- forcewake is asserted held at `:875`.

**`GUC_GGTT_TOP` and the address bound.** `GUC_GGTT_TOP` is `0xFEE00000` at `regs/xe_gtt_defs.h:19`. The GGTT is
clamped to it at `xe_ggtt.c:427-428`, and the GuC's GGTT helper asserts every GuC-read BO starts at or above
`xe_wopcm_size()` and ends below `GUC_GGTT_TOP` at `xe_guc.c:69-72`. So the firmware BO, CTB and logs are below
the top by construction. The THINK's statement is correct.

**WOPCM/GGTT come first.** `xe_uc_init()` calls `xe_wopcm_init()` before the GuC minimum-load path
(`xe_uc.c:75-83`), and `xe_ggtt_init()` runs in the same GT init before `xe_uc_load_hw()` (`xe_gt.c:583-584` and
`:706`). `xe_wopcm_init()` not only sizes the region but programs and locks `GUC_WOPCM_SIZE` and
`DMA_GUC_WOPCM_OFFSET` at `xe_wopcm.c:138-177`; a failure aborts the upload. The proposed **G3a (GGTT + WOPCM) /
G3b (GuC upload)** split is therefore correct.

**Two G3a corrections.** (a) G3a must include **forcewake** as a precondition, not just GGTT/WOPCM: the DMA path
asserts it (`xe_uc_fw.c:875`) and `xe_wopcm_init()` asserts it too (`xe_wopcm.c:228`). (b) The proposed G3a check,
"reading back a GGTT-mapped page through the GPU's DMA engine", needs a two-leg DMA (GGTT→WOPCM, then WOPCM→GGTT)
because WOPCM is not CPU-mapped; Linux only reads the WOPCM size/offset registers, never WOPCM contents
(`xe_wopcm.c:123-135`). The split is right; the check needs to say how it observes the result.

## 4. PTE format and `COMPUTE_WALKER` — PASS

**PAT index bits.** `regs/xe_gtt_defs.h:21-26` is exactly the THINK's list:

- `PAT0` = bit 3 (`XE_PPGTT_PTE_PAT0`, `:26`);
- `PAT1` = bit 4 (`XE_PPGTT_PTE_PAT1`, `:25`);
- `PAT2` = bit 7 in a PTE (`XE_PPGTT_PTE_PAT2`, `:24`) and bit 12 in a PDE/PDPE
  (`XE_PPGTT_PDE_PDPE_PAT2`, `:23`);
- `PAT3` = bit 62 (`XELPG_PPGTT_PTE_PAT3`, `:21`);
- `PAT4` = bit 61 (`XE2_PPGTT_PTE_PAT4`, `:22`).

Present bit 0 and RW bit 1 are `:39-40`; `XE_PTE_PS64` is bit 8 `:36`; 2M PDE and 1G PDPE large-page bits are
bit 7 at `:28-29`. The THINK's "Gen9 encoders don't carry over" is consistent with this format. PASS.

**`COMPUTE_WALKER` is 40 dwords on Xe2.** `src/intel/genxml/xe2.xml:1507` is
`<instruction name="COMPUTE_WALKER" bias="2" length="40" engine="render|compute">`. `xe3.xml` imports it at
`xe3.xml:3-6` (the THINK says `:2-6`; line 2 is the `<genxml>` tag, so the citation is one line wide). `xe3.xml`
defines its own `COMPUTE_WALKER_BODY` at `:110` (length 39) and `INTERFACE_DESCRIPTOR_DATA` at `:43` (length 8);
because genxml import ignores an imported item when the importing file defines the same name
(`src/intel/genxml/intel_genxml.py:355-369`), the inherited instruction uses xe3's body. That is exactly the
THINK's "same instruction, Xe3 body" claim. `gen125.xml:1980` is 39 dwords, as the THINK says. PASS.

## 5. Licences — PASS with completeness notes

**`LICENSE.xe` text and terms.** The file is `LICENSES/LICENSE.xe` (39 lines, copyright 2024). The four terms the
THINK paraphrases are accurate:

- binary redistribution/use without modification, conditioned on reproducing the copyright notice and disclaimer
  (`:4-10`);
- no Intel-name endorsement (`:11-13`);
- no reverse engineering, decompilation or disassembly (`:14-15`);
- a limited patent licence for use alone or with an OSI-approved OS (`:17-26`); MPL-2.0 is OSI-approved.

Two terms are **not** in the THINK's summary: "All rights reserved" (`:2`) and "No hardware per se is licensed
hereunder" (`:25-26`). Neither contradicts the summary; the second is material to a GPU bring-up and should be
stated in the Q2 decision text.

**The GuC blob facts are exact.** At `f567178d07c4`:

| File | Size | SHA-256 | WHENCE |
|---|---:|---|---|
| `xe/ptl_guc_70.bin` | 369,472 | `b16050e2e2cab6de907f4bbfbb3b96481786e429486a77b7c38d9d54fab2d6af` | 70.83.0, `WHENCE:5984-5985` |
| `xe/ptl_huc.bin` | 651,264 | `93e9aaf15362630441042a31fe864f9e4df76b401ada91de6df64e0f6b8adbca` | 10.3.3, `WHENCE:5987-5988` |
| `xe/ptl_gsc_1.bin` | 1,171,456 | `76e77660fa1a492aeef256eba65078a76f6801a8827cfd0758e8669d7462a465` | 105.0.2.1397, `WHENCE:5981-5982` |

`WHENCE:6003-6004` is the licence line (`License: Redistributable. See LICENSE.xe for details` /
`SPDX-License-Identifier: LicenseRef-LICENSE.xe`), as the THINK says.

**Per-file SPDX of what the THINK reads/borrows.** All of these are `MIT` at line 1 of the file:
`xe_pci.c`, `xe_device.h`, `xe_uc.c`, `xe_huc.c`, `xe_gsc.c`, `xe_guc.c`, `xe_uc_fw.c`, `xe_ggtt.c`, `xe_wopcm.c`,
`regs/xe_gtt_defs.h`, `regs/xe_guc_regs.h`, `abi/guc_errors_abi.h`. The three directories the THINK counts are
exact: 425 of 441 top-level `.c`/`.h` files are MIT, all 21 `regs/` C/H files are MIT, and all 24 `abi/` C/H files
are MIT.

**GPL exclusions are correct for the top-level files.** `xe_pt_walk.c/h` are `GPL-2.0-only`;
`xe_trace*.c/h` are `GPL-2.0-only` (8 files); `xe_amc.c/h` and `xe_vsec.c/h` are `GPL-2.0`. The THINK excludes
all of them. The page-table walker's GPL status is correctly called out as the Q7 trap.

**The two dual-licensed files are counted but not named.** `xe_res_cursor.h` is `GPL-2.0-only OR MIT`; `xe_i2c.c`
is `GPL-2.0 OR MIT`. The THINK's "two files, which may be taken under MIT" is correct, but the per-file list should
name them.

**Missed GPL files.** The top-level GPL list is complete, but **29 files under `drivers/gpu/drm/xe/tests/` are
GPL-effective**: 21 are `GPL-2.0 AND MIT` (e.g. `tests/xe_bo.c`, `tests/xe_pci.c`, `tests/xe_kunit_helpers.c`), and
8 are `GPL-2.0` (`tests/xe_args_test.c`, `tests/xe_pci_test.c`, `tests/xe_rtp_test.c`, `tests/xe_wa_test.c`, and
four more). `GPL-2.0 AND MIT` is **not** a dual choice — both licences apply, so the effective terms are GPL. None
of the test files is a borrow candidate for G3-G6, which is why this is a completeness note, not a defect in the
recommendation. If Q7 is answered "MIT files only", the per-file check should still exclude `tests/` explicitly so
a future test import does not slip through.

**Counts.** 553 C/H files total: 508 MIT, 21 `GPL-2.0 AND MIT`, 12 `GPL-2.0`, 10 `GPL-2.0-only`, 1 `GPL-2.0 OR MIT`,
1 `GPL-2.0-only OR MIT`. The THINK's top-level numbers are exact; the omitted set is the `tests/` subtree.

## 6. Trap bank — FAIL (completeness); the 15 discriminators themselves pass

**The 15 rows are present and their status codes are right.** `X1`-`X15` are the 15 rows. The GuC load/bootrom
codes match `drivers/gpu/drm/xe/abi/guc_errors_abi.h`:

- `X1` GuC firmware-kernel status `0x02` device-ID build mismatch / `0x04` invalid GuC type: `:60-62`;
- `X2` boot ROM `0x50` RSA failed: `:90`;
- `X3` boot ROM `0x74` WOPCM failed / `0x75` load-location failed: `:92-93`;
- `X6` GuC firmware-kernel status `0x05` hwconfig start, `0x10`-`0x50` init stages, `0x60`/`0x70` errors: `:63-73`;
- `GUC_STATUS` carries both fields: `xe_guc.c:1099-1100`.

**No-serial observability.** The Zenbook's evidence channel is the framebuffer console and a photo; the runbook
says "There is no COM port" and "the screen is the log" (`docs/runbook-baremetal-zenbook-s14.md:23`,
`:65-68`). Every row's discriminator is a register/code, DMA bit, DMAR record, fault address or console state, so
all 15 can be delivered by that channel. Two are weaker than the rest:

- `X11` ("the unit hangs on disable") is a symptom, not a discriminator; the actual observable is the drain
  capability read that Linux uses at `iommu.c:974-976`. Say to log that capability before the disable.
- `X15` ("compare against `jay`'s output") is an off-machine comparison; on the machine the discriminator is the
  wrong result/hang, and the `jay` comparison is a host-side follow-up.

Neither is a serial dependency, so the 15-row requirement passes.

**Missing well-known trap: GuC CTB/G2H response timeout.** After `GUC_STATUS` reaches `READY`, the next bring-up
step is the host interface (G4), and the first failure there is a message that is written to the H2G CTB but never
answered on G2H. Linux's receive path waits 1 second at `xe_guc_ct.c:1444`
(`wait_event_timeout(ct->g2h_fence_wq, ..., HZ)`) and has a retry wait at `:1181`; the CTB registration is
`xe_guc_ct.c:473-525`, and the CTB control toggle is `:527`. A missing/incorrect CTB registration, an un-rung
doorbell, or a masked G2H interrupt leaves GuC `READY` and the driver stuck. The trap bank has no row for it.
Add, for example:

> **X16 — H2G message never gets a G2H response (CTB not registered, doorbell not rung, or G2H interrupt not
> enabled).** Where: G4. Discriminator: `xe_guc_ct_send_recv`/the first H2G times out after 1 s (`xe_guc_ct.c:1444`);
> `GUC_STATUS` still reads `READY`; the H2G/G2H descriptor head/tail is stuck at the written entry; the CTB
> control request at `:527` has no reply. Log all three on the fb console.

A second candidate, if the bank wants one row per interface layer: **GuC ADS/scheduling enable**. `xe_guc_ads_populate()`
runs before the upload (`xe_guc.c:1360`), and `xe_guc_submit_enable()` sets the submission-enabled state
(`xe_guc_submit.c:380`); GuC can be `READY` while no context runs if either is missing or the CTB scheduling
enable is not sent. The current `X6` covers GuC init errors but not "GuC is up and idle".

## 7. OT-132 dependency and RMRR — PASS (narrow)

**OT-132 is the right prerequisite, but it is not the graphics-domain build.** OT-132 is the open task to drive
VT-d in shipped images and fence USB (`docs/OPEN-THREADS.md:121`). Its design leaves the Zenbook iGPU at
`identity (or DID_GRAPHICS)` and assigns the graphics domain to OT-63
(`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:386`). So the THINK's "G2 depends on OT-132 (VT-d driven on
Intel)" is correct as a prerequisite, but OT-132 alone does not produce the graphics domain: G2 *is* that build,
following the OT-63/Gen9 Slice-5 `DID_GRAPHICS` pattern. The THINK should say that explicitly, so G2 is not
mistaken for "wait for OT-132 and the domain exists". The sequencing sentence ("if OT-132 hasn't landed when G5 is
ready, G5 can run under the fenced-arena rule for its byte-exact integer kernel, but not for real inference") is
consistent with I-14: an IOMMU present but not driven is treated like no IOMMU, arena-only with a notice, until
OT-132 lands (`CLAUDE.md:887-895`).

**RMRR: the conclusion is right; the rationale is the USB one.** `device_rmrr_is_relaxable()` returns true for
`IS_GFX_DEVICE` at `drivers/iommu/intel/iommu.c:1382-1393`, and `intel_iommu_get_resv_regions()` marks such an
RMRR `IOMMU_RESV_DIRECT_RELAXABLE` at `:3546-3547`. The THINK cites `:1376-1393` correctly. But the comment says
the "not actively used post boot" assumption is about **PCI USB** devices (`:1372-1374`); for graphics the same
exception is made **"with the requirement that any use of the RMRR regions will be torn down before assigning the
device to a guest"** (`:1376-1378`). It is not an assumption that the framebuffer is unused. The THINK's practical
point is still correct: the GOP framebuffer is live, so a narrowed `DID_GRAPHICS` must keep the graphics RMRR
mapped while the console scans out; dropping it is a black-screen/fault trap. The repo's OT-132 design already
treats a graphics RMRR above the identity coverage as a black-screen cause
(`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:484`). Fix the sentence to say "the Linux relaxation is for guest
assignment after teardown; our console has not torn it down", not "assumed unused after boot".

**One more check.** The THINK says "the GOP framebuffer *is* in use, by our console". That is the right
conservative assumption, but it is not yet a measured fact: G1 is the rung that reads the DMAR table and reports
whether the iGPU has a dedicated DRHD/RMRR (`THINK:48-49`). Phrase it as "must be checked in G1", not as a measured
fact. The OT-132 preflight already prints the framebuffer range and coverage
(`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:448`), so G1 can borrow that.

---

## What I would change before G3/G4

1. **§2 G3 item 3 / §4 table:** add the media-GT HuC **init** precondition. Keep "compute only needs `ptl_guc_70.bin`"
   for the primary-GT-only image, but state that a full mainline-xe-style two-GT init also needs `ptl_huc.bin`
   (`xe_huc.c:84-86` → `xe_uc.c:64-70` → `xe_device.c:1012-1015`), even though the HuC **upload** is optional.
2. **§3 trap bank:** add X16 (CTB/G2H timeout), with the 1 s wait and the descriptor/`GUC_STATUS` observables.
3. **§5 licences:** name `xe_res_cursor.h` and `xe_i2c.c` as the two dual-licensed files; note that the 29
   `tests/` files are GPL-effective and are excluded from any MIT borrow.
4. **§2 G2 / §7:** say OT-132 is the VT-d-in-images prerequisite and G2 is the `DID_GRAPHICS` build (OT-63
   pattern), and correct the RMRR rationale to Linux's graphics/guest-teardown sentence.
5. **§6 G3a:** add forcewake and the WOPCM register lock to G3a, and specify the two-leg DMA readback (or a
   known-good GuC boot) for the GGTT/WOPCM check.

**What would change a verdict:** if the team decides to bring up both GTs with mainline-xe's init order, item 2's
"PASS for primary-GT-only" becomes a FAIL for that image and `ptl_huc.bin` must join the firmware decision. If the
G3a check is meant to read WOPCM contents through the CPU, item 3's check is not implementable and needs the
two-leg DMA or a boot-based check.
