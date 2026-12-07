<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 704 — OT-128 G0 Xe3 THINK revision re-check (Dexter)

**MODEL:** DeepSeek (Dexter), medium. Narrow re-check only: no code, no build, no QEMU, no close-gate (docs-only
RETURN). It re-checks the relay-698 revisions against the same pinned sources; it is not a fresh design read.

- **Reviewed:** `docs/THINK-2026-12-07-ot128-g0-xe3.md` on `claude/ot128-g0-xe3-think` @
  `3bd67c0175928a861918749d960b26532cf5d97a`, range
  `64ea6ad4d03719b192e9907f50757453cab44e96..3bd67c017` (one docs commit, 83 insertions/27 deletions, that file
  only). All THINK line numbers below are the revised file.
- **RETURN branch:** `deepseek/g0-xe3-think-recheck-dexter`, based on `origin/main` @
  `a81bae2c244f6b38e077d33c8fe46f40d53588fd`.
- **Relay / dispatch:** RELAY 704, `Plans/RELAY-QUEUE.md:542`. The queue line names
  `Plans/DISPATCH-2026-12-06-relay-636-m1d-m1e-m1h-workingset.md`; that file is relay 636 (M1d/M1e/M1h) and
  does not contain relay 704, so the queue line is the task text (the same dispatch-path defect noted in relay
  698). The PM should fix the 704 dispatch path.
- **RAG:** `curl --max-time 5 http://127.0.0.1:8404/health` was unreachable (curl exit 7). Fell back to
  `git show`/grep/read, as the relay allows. Not a blocker.

## Sources read with git

Every citation below is from the raw tree at the pinned commit, not from a summary:

| Source | Full commit | Read from |
|---|---|---|
| Linux `drivers/gpu/drm/xe`, `drivers/iommu/intel` | `292ac9b693fa0ccb541abb54c60a8507507ce364` | `torvalds/linux` |
| Mesa `src/intel/genxml` | `5c23a0adeddf2638eb8359271d6d881b8f695659` | `mesa/mesa` |
| `linux-firmware` `xe/`, `WHENCE`, `LICENSES/LICENSE.xe` | `f567178d07c4873df35be4c7ae6bf2f3d289e860` | `gitlab.com/kernel-firmware` mirror |
| IGC `README.md`, `LICENSE.md` | `b076401c1d35127def8a35b71b868756be348e0a` | `intel/intel-graphics-compiler` |

The Linux, Mesa and linux-firmware pins are the same ones relay 698 used; the IGC pin is also unchanged, and its
README still lists Xe2 as the newest target (`README.md:57`), but none of the six revised items depends on IGC.

## One working-tree hazard (matters for item 4)

`/tmp/mesa-src` has `M src/intel/genxml/xe3.xml`; the working file is the *flattened* genxml (the import is
expanded and the structs move to later lines). **Every Mesa citation below is from `git show
5c23a0adedd:<path>`, not the working file.** At the pin, `xe3.xml:3-6` is the `<import name="xe2.xml">` block;
the dirty file has an `<enum>` at line 3. Reading the dirty file would make the revision look wrong when it is
right; the pinned blob is authoritative.

## Verdict

| # | Revision | Verdict |
|---|---|---|
| 2 | HuC precondition; GT0-only plan and its stated cost | **CLOSED** |
| 3 | G3a forcewake, WOPCM lock, two-leg DMA | **CLOSED** (one precision note) |
| 5 | Two added `LICENSE.xe` terms; two dual-licensed files; `tests/` excluded by path | **CLOSED** (one count note) |
| 6 | New traps X16 (CTB/G2H reply timeout) and X17 (GuC READY but idle) | **CLOSED** (one discriminator note) |
| 7 | Graphics RMRR reason (`iommu.c:1376-1378`), distinct from USB's | **CLOSED** |
| 4 | `xe3.xml` citation | **CLOSED** |

**Overall:** all six revisions are closed; no new FAIL. The four precision notes below are for the G1/G3a/G4-G6
rung dispatches and the Q7 licence text, not THINK blockers. Revision 2 clears relay-698's findings as far as
this narrow re-check goes.

---

## 2. HuC precondition, GT0-only plan and its stated cost — CLOSED

**The precondition is real and correctly cited.** `xe_huc_init()` returns `xe_uc_fw_init()`'s error at
`drivers/gpu/drm/xe/xe_huc.c:84-86` (call, `if (ret)`, `goto out`). On PTL the *media* GT is not short-circuited
by the `NOT_SUPPORTED` branch (`xe_huc.c:79-82` applies only to a non-media GT above graphics 12.55), so
`xe_uc_fw_init()` runs and `uc_fw_request()` returns `-ENOENT` for a missing file: the request is
`drivers/gpu/drm/xe/xe_uc_fw.c:755-757`, the `fail:` path records `XE_UC_FIRMWARE_MISSING` and returns the error
at `:779-795`. `xe_uc_init()` propagates the HuC init error at `xe_uc.c:64-67`, and the per-GT loop in
`xe_device.c:1012-1015` returns the first error, failing probe. `xe_gt_init()` reaches `xe_uc_init()` through
`gt_init_with_gt_forcewake` (`xe_gt.c:760-762` → `:574-576`). A missing `ptl_huc.bin` therefore does fail a
two-GT, mainline-style init even though `xe_huc_upload()` is optional (`xe_huc.c:128-133`). The THINK's
statement is correct.

**GT0 is the primary GT; GT1 is the media GT.** `alloc_primary_gt()` sets `XE_GT_TYPE_MAIN` and id
`tile->id * max_gt_per_tile` (`xe_pci.c:893-894`); `alloc_media_gt()` sets `XE_GT_TYPE_MEDIA` and id
`tile->id * max_gt_per_tile + 1` (`xe_pci.c:944-945`). On PTL `max_gt_per_tile = 2` (`xe_pci.c:449`), so GT0 is
the render/compute GT and GT1 the media GT. The plan's "bring up GT0 only" is the right lever to avoid the HuC
init.

**The stated cost is right on the first three items, and honestly hedged on the fourth.**
- Video encode/decode: the VCS/VECS/GSCCS engines are in the media descriptor
  (`media_xelpmp`, `xe_pci.c:152-157`); a GT0-only driver never brings them up.
- HuC: on Xe3 the primary GT's HuC is `NOT_SUPPORTED` (`xe_huc.c:79-82`), so a GT0-only driver has none.
- PXP: `xe_pxp_init()` takes `tiles[0].media_gt` and returns 0 without a media GT or GSCCS
  (`xe_pxp.c:408`, `:416-422`), and needs the GSC/HuC firmware (`:424-433`). No media GT means no PXP.
- Media GT power: "left as the firmware set it" is a design assumption the THINK itself marks "a cost to
  measure ... not one we know" (`THINK:97-99`). That is the right status. One measurement note: reading the
  media GT's power-well state may itself need forcewake, so G1 should sample before and after GT0 bring-up and
  say what it did; "without changing it" (`THINK:99`) is not guaranteed by a register read.

**Note:** the THINK says "A missing GSC file is tolerated from Battlemage on (`xe_gsc.c:423-427`)." That is
exact: `xe_uc_fw_init()` runs, a disabled GSC returns 0, and `platform >= XE_BATTLEMAGE && !available` returns 0
(`xe_gsc.c:423-427`). No fail.

## 3. G3a forcewake, WOPCM lock, two-leg DMA — CLOSED

**Forcewake.** The DMA path asserts it at `drivers/gpu/drm/xe/xe_uc_fw.c:875`, and WOPCM setup asserts it at
`xe_wopcm.c:228`. The revision's `THINK:106-107` is correct.

**The WOPCM program-and-lock.** `__wopcm_init_regs()` writes `GUC_WOPCM_SIZE` with the mask `SIZE_MASK |
LOCKED` and verifies `size | LOCKED` (`xe_wopcm.c:152-156`), then writes `DMA_GUC_WOPCM_OFFSET` with
`OFFSET_MASK | OFFSET_VALID | huc_agent` and verifies `base | huc_agent | OFFSET_VALID` (`:158-164`). The
revision's `xe_wopcm.c:138-177` is correct.

**Read before write.** `__wopcm_regs_locked()` reads `DMA_GUC_WOPCM_OFFSET` and `GUC_WOPCM_SIZE`
(`xe_wopcm.c:126-127`), and adopts the locked layout only when **both** `GUC_WOPCM_SIZE_LOCKED` **and**
`GUC_WOPCM_OFFSET_VALID` are set (`:129-131`), copying the masked base/size at `:133-135`. `xe_wopcm_init()`
calls it at `:233`, takes the `locked` branch at `:234-248`, and skips the write when locked (`:282-283`). The
revision's "reads both registers ... adopts the locked values instead of writing" is right in substance.

**Precision note for G3a:** the THINK sentence names only `GUC_WOPCM_SIZE_LOCKED` (`THINK:109`), but the code
also requires `GUC_WOPCM_OFFSET_VALID` (`xe_wopcm.c:129-131`). A lone size-lock with an invalid offset is **not**
a usable locked layout: `__wopcm_init_regs()` then tries to write a size register whose lock is already set, and
the write-and-verify can fail (it succeeds only if the computed size happens to equal the locked value). G3a
should adopt only on both bits, and its failure path should say which bit was missing. The cited range shows
this; the prose should too.

**Two-leg DMA.** The DMA address-space field is shared by both address registers
(`regs/xe_guc_regs.h:72-78`), so a WOPCM→GGTT leg is expressible in the same registers; Linux only exercises
GGTT→WOPCM (`xe_uc_fw.c:878-885`). There is therefore no mainline precedent for copying **out of** WOPCM, which
is exactly why the revision's named fallback (G3b: a GuC that boots to `READY` proves the chain, `THINK:244-245`)
is the right hedge. The check is a two-leg DMA with a boot-based fallback; no fail.

## 4. `xe3.xml` citation — CLOSED

At `5c23a0adedd`, `src/intel/genxml/xe3.xml:3-6` is exactly:

```
3  <import name="xe2.xml">
4    <exclude name="CPS_STATE" />
5    <exclude name="3DSTATE_CPS_POINTERS" />
6  </import>
```

Line 2 is `<genxml name="XE3" gen="30">`; the revision's `xe3.xml:3-6` is right and the original `:2-6` was off
by one. The other citations in the same paragraph also check at the pin: `COMPUTE_WALKER` is
`xe2.xml:1507` (40 dwords), `INTERFACE_DESCRIPTOR_DATA` is `xe3.xml:43` (length 8), and `COMPUTE_WALKER_BODY` is
`xe3.xml:110` (length 39). The import mapping is also declared in `src/intel/genxml/intel_genxml.py:211`, but
the file's own `<import>` is the authoritative citation. CLOSED.

## 5. Licence facts — CLOSED

**The two added `LICENSE.xe` terms are quoted exactly.** At `f567178d07c4`:
- `LICENSES/LICENSE.xe:2` is `All rights reserved.` — the THINK's `"All rights reserved"` (`THINK:201-202`) is
  exact.
- `:25-26` is `... No hardware per` / `se is licensed hereunder.` — the THINK's `"No hardware per se is licensed
  hereunder"` (`THINK:208`) is exact, line-wrap aside.

The other four paraphrased terms remain accurate: binary redistribution/use without modification with the
copyright and disclaimer (`:4-10`), no Intel-name endorsement (`:11-13`), no reverse engineering (`:14-15`), and
the limited patent licence for use alone or with an OSI-approved OS (`:17-26`). No term is misquoted.

**The two dual-licensed files are named correctly.**
- `drivers/gpu/drm/xe/xe_res_cursor.h:1` = `GPL-2.0-only OR MIT`.
- `drivers/gpu/drm/xe/xe_i2c.c:1` = `GPL-2.0 OR MIT`.
A full SPDX census at the pin finds exactly those two OR expressions, so "the two dual-licensed files" is exact.

**`tests/` is excluded by path, and the count is right.** `drivers/gpu/drm/xe/tests/` holds 30 C/H files: 21 are
`GPL-2.0 AND MIT`, 8 are `GPL-2.0`, and 1 is MIT (`tests/xe_migrate.c:1`). The THINK's "29 files ... are GPL in
effect" (`THINK:226`) is correct as a count of GPL-effective files; "the per-file check excludes `tests/` by
path" (`THINK:227-228`) also covers the one MIT file conservatively. That is safe, not a defect. If the prose
means "the directory has 29 files", it should say 30 with one MIT; if it means "29 GPL-effective files", it is
already right.

**The whole-tree count is exact.** 553 C/H files = 508 MIT + 21 `GPL-2.0 AND MIT` + 12 `GPL-2.0` + 10
`GPL-2.0-only` + 1 `GPL-2.0 OR MIT` + 1 `GPL-2.0-only OR MIT` (`THINK:229-230`). The arithmetic and the SPDX
census agree.

## 6. X16 and X17 — CLOSED

**X16 (CTB/G2H reply timeout) is correctly sourced and console-observable.**
- Registration: `guc_ct_ctb_h2g_register()` at `drivers/gpu/drm/xe/xe_guc_ct.c:473`, G2H twin at `:500`.
- Control request: `guc_ct_control_toggle()` at `:527`.
- One-second wait: `wait_event_timeout(..., HZ)` at `:1444`.
- The H2G descriptor's `head`/`tail` are the first two u32s of `struct guc_ct_buffer_desc`
  (`drivers/gpu/drm/xe/abi/guc_communication_ctb_abi.h:47-58`), and the H2G descriptor is mapped in GGTT memory
  (`xe_guc_ct.c:449-452`), so the driver can read the stuck head/tail and print them.
- `GUC_STATUS` still `READY` is readable through the two fields at `xe_guc.c:1099-1100`.
All three observables are register/memory values the driver can put on the fb console. On the Zenbook there is
no COM port and "the screen is the log" (`docs/runbook-baremetal-zenbook-s14.md:23`, `:65-68`), so the row
passes the no-serial requirement. No fail.

**X17 (GuC READY but idle) is correctly sourced, with one discriminator note.**
- ADS populated before upload: `xe_guc_ads_populate()` at `xe_guc.c:1360` inside `xe_guc_upload()`.
- Submission enabled after: `xe_guc_submit_enable()` at `xe_guc_submit.c:380-390` (sets
  `submission_state.enabled = true` at `:388`).
Both lines are right. The "READY + CTB replies work, but no context runs" state is a hang at the first walker,
visible on the console as the last line (and, if the rung polls with a bound, as a timeout line). **Note:** that
hang symptom is shared with X13 (a Gen9 walker/PTE encoding), so the separator must be the two log lines the
THINK asks for ("ADS populated" and "submission enabled", `THINK:182`); the G4/G6 rung should print them
explicitly and add a bounded post-sync timeout line. With those lines the discriminator is visible without a
serial port; without them it is only "hung at the first walker", which X13 also produces. The revision's
instruction to log both steps is the right fix; make it explicit in the rung dispatch.

## 7. Graphics RMRR and OT-132 — CLOSED

**The graphics reason is the right one and is kept distinct from USB's.** At `292ac9b693fa`:
- USB assumption: the comment at `drivers/iommu/intel/iommu.c:1372-1374` says PCI USB RMRRs are largely
  historical and "the RMRR space is not actively used post boot".
- Graphics reason: the very next sentence, `:1376-1378`, says the same exception is made for graphics "with the
  requirement that any use of the RMRR regions will be torn down before assigning the device to a guest".
- The function returns true for either `IS_USB_DEVICE` or `IS_GFX_DEVICE` (`:1382-1393`), and
  `intel_iommu_get_resv_regions()` marks such an RMRR `IOMMU_RESV_DIRECT_RELAXABLE` (`:3546-3547`).

The THINK's revised sentence (`THINK:50-58`) quotes the graphics/guest-teardown reason, not the USB
"unused after boot" reason, and draws the correct practical conclusion: our GOP console is still scanning out,
we never tear the region down, so the narrowed domain must keep the graphics RMRR mapped. It also correctly
demotes "the Zenbook has one" to G1's read-and-print, citing the OT-132 preflight that prints the framebuffer
range/coverage (`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:448`) and the black-screen cause at `:484`. No
fail.

**OT-132's role.** The revision's `OT-132 is a prerequisite, not the graphics domain itself` is right:
`docs/OPEN-THREADS.md:121` is the VT-d-in-images task, and the OT-132 design leaves the iGPU at identity (or
`DID_GRAPHICS`) and assigns the graphics domain to OT-63 (`docs/DESIGN-2026-12-05-ot132-vtd-in-images.md:386`).
"G2 is that build" is the correct reading. No fail.

---

## Precision notes for the rungs and Q7 (not THINK blockers)

1. **G3a lock condition (item 3):** adopt the locked WOPCM layout only when both `GUC_WOPCM_SIZE_LOCKED` and
   `GUC_WOPCM_OFFSET_VALID` are set (`xe_wopcm.c:129-131`); a lone size-lock is a write-failure path, not a
   usable layout. The THINK's prose names only the size lock.
2. **Media GT power measurement (item 2):** sample the media GT's power-well state before and after GT0 bring-up,
   and say whether the read needed forcewake; "without changing it" (`THINK:99`) is not guaranteed.
3. **`tests/` count (item 5):** the directory holds 30 C/H files; 29 are GPL-effective (21 `GPL-2.0 AND MIT` + 8
   `GPL-2.0`), and the 30th is MIT (`tests/xe_migrate.c`). Excluding the path still covers all 30 safely.
4. **X17 discriminator (item 6):** print the ADS-populated and submission-enabled lines, plus a bounded
   post-sync timeout, so a photo separates X17 from X13's first-walker hang.

## What would reopen a closed item

- **Item 3:** if G3a adopts the locked WOPCM layout on `GUC_WOPCM_SIZE_LOCKED` alone, or treats the two-leg DMA
  as proven when the WOPCM→GGTT leg has no mainline precedent. The boot-to-`READY` fallback is the proof.
- **Item 6:** if the G4/G6 rung does not print the ADS-populated and submission-enabled lines (or a bounded
  post-sync timeout), X17 is only "hung at the first walker" and cannot be separated from X13 on a photo.
- **Item 2:** if G1's media-GT power measurement shows that GT0 bring-up changes the media GT's power state; then
  "left as the firmware set it" is not true and the cost statement needs the measured value.

## Scope boundary

I re-checked only the six revisions the relay names ((2), (3), (5), (6), (7), (4)) against the pinned sources.
Item (1) device facts and the unchanged remainder of the THINK were covered in relay 698 at `64ea6ad4d` and are
not re-reviewed here. The revision diff (`git diff 64ea6ad4d..3bd67c017`) touches only
`docs/THINK-2026-12-07-ot128-g0-xe3.md`; there is no code in the range.
