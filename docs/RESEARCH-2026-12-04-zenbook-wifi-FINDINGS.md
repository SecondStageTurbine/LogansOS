<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RESEARCH — Wi-Fi on the Zenbook S14: the Intel BE211 (8086:E340, CNVi), the firmware, and the path to a driver

**Date:** 2026-12-04 · **Dispatch:** relay 479 (OT-131, research only, no code) · **Branch:** `prometheus/zenbook-wifi-research`
**Status:** §1–8 complete — document finished (relay 479, OT-131).

## 0. Method and evidence marking

Every claim below carries one of three marks, per the dispatch rule:

- **[S]** — read in the raw source. Citations are `file:line` in two pinned trees:
  - Linux `torvalds/linux`, sparse clone pinned at top commit `c3500c5`, cone-limited to
    `drivers/net/wireless/intel/iwlwifi/` (the top commit is a platform tag; do not infer a
    kernel version from it). Files are cited relative to that directory.
  - `linux-firmware` (git.kernel.org, branch `main`), HEAD at research time
    `f567178d07c4873df35be4c7ae6bf2f3d289e860`. WHENCE cited by line number.
- **[SM]** — taken from a summary: a repo document (`CLAUDE.md`, runbook, ADRs, NOTEs,
  FINDINGS) or a private-repo reference file. The document is cited; its claims were not
  re-derived from raw source here.
- **[U]** — unverified: inference, background knowledge, or a gap. Flagged as such wherever
  it appears.

Sources too large to read whole were read in the parts needed; each section names what it
read (dispatch rule). No code was written and no dependency changed (dispatch rule). This
document carries no names, personal details, or model identifiers (dispatch rule).

The device ID was re-checked against the runbook and the inventory before relying on it
(dispatch instruction): the runbook states the machine has no Ethernet port [SM
`docs/runbook-baremetal-zenbook-s14.md`] but does not carry the Wi-Fi chip ID; the ID comes
from the hardware inventory CSV (private repo, cited by the driver-coverage NOTE) [SM].

---

## 1. The device, exactly

### 1.1 Identity on this machine

- The Wi-Fi device is an **Intel Wi-Fi 7 BE211 320MHz**, PCI `8086:E340`, subsystem
  `8086:0114`, revision `00` [SM inventory CSV line 241, as cited by
  `Plans/NOTE-2026-10-22-driver-coverage.md`].
- The Windows instance path ends `...&A3`. Windows encodes a PCI instance id as
  `(device << 3) | function`; this encoding was cross-validated against seven other devices
  on the same machine (`B002`→00:00.0, `B0A0`→00:02.0, `E331`→00:0d.0, `E37D`→00:14.0,
  `E333`→00:0d.2, `E334`→00:0d.3, `E376`→00:14.7) [SM, derived method]. `0xA3` therefore
  decodes to **bus 00, device 0x14, function 3 → 00:14.3** [U — derived, not a raw
  observation; no Linux `lspci` output exists for this machine yet].
- **Bluetooth sits on the same physical module**: a second function `8086:E376` appears in
  the inventory at `...&A7` (→ 00:14.7 by the same method), enumerated under an Intel BT PCI
  bus path [SM inventory lines 117, 216]. Coexistence is a first-class constraint for this
  driver; see §1.5 and the trap bank (§5, when written).

### 1.2 CNVi: what lives where, and how the driver knows

CNVi (Converged I/O) splits an Intel Wi-Fi solution between the module and the SoC: the
radio/RF front end lives on the M.2 module, while the MAC-side integration (the "CNVIO"
block) lives in the platform [U — background; the split below is what the raw source
actually shows].

What the raw source shows about the split:

- The driver marks this MAC configuration **`integrated = true`** — the CNVi flag
  [S `cfg/sc.c:77`] — and reads the **MAC address from a device CSR** (`mac_addr_from_csr
  = 0x30`) rather than from a host-visible NVM blob [S `cfg/sc.c:31`].
- At probe the transport reads three identifiers from the device and logs them as
  `"Detected crf-id 0x%x, cnv-id 0x%x wfpm id 0x%x"` [S `pcie/trans.c:4038-4068`]:
  - **crf-id** — the RF (radio) configuration id, reported by the module side; mapped to an
    RF type by `map_crf_id()` [S `pcie/trans.c:4076-4139`]. For this machine the mapping is
    `REG_CRF_ID_TYPE_WHP → IWL_CFG_RF_TYPE_WH` [S `pcie/trans.c:4109-4111`]. When the part
    has no OTP programmed, this register-based mapping is the only RF identification
    available [S — the function is the no-OTP path].
  - **cnv-id** — the CNVIO (platform-side) id, read from `CNVI_AUX_MISC_CHIP` (`0xA200B0`)
    [S `iwl-prph.h:371-390`; read at `pcie/trans.c:4042`]. Product types encoded there:
    `PROD_TYPE_GL 0x910`, `PROD_TYPE_BZ_U 0x930`, `PROD_TYPE_BZ_I 0x900`,
    `PROD_TYPE_BZ_W 0x901` [S `iwl-prph.h`].
  - **wfpm id** — read from `WFPM_OTP_CFG1_ADDR` [S `pcie/trans.c:4066`].
- CNVIO bring-up sequencing constants live in the same register space: `CNVI_MBOX_C
  0xA3400C`, `FSEQ_CNVIO_INIT_VERSION 0xA3403C`, `FSEQ_CNVI_ID 0xA3408C`,
  `FSEQ_PREV_CNVIO_INIT_VERSION 0xA34084` [S `iwl-prph.h:496-506`]; the gen2 transport reads
  `CNVI_MBOX_C` during setup [S `pcie/trans-gen2.c:345`] and picks the PMU step-flow
  register `CNVI_PMU_STEP_FLOW_SC` vs `CNVI_PMU_STEP_FLOW_BZ` plus a force-URM bit
  [S `pcie/trans-gen2.c:412-414`, `iwl-prph.h:388-390`].
- **Control path over MEI**: because the part is integrated, control traffic goes through
  the Intel ME interface. The `mei/` subdirectory builds under `CONFIG_IWLMEI` [S `Makefile`];
  it binds an MEI client device with `MEI_WLAN_UUID` (`UUID_LE(0x13280904, ...)`), tracks a
  global `mei_cl_device`, a `SAP_CONNECTED` status bit exported as `iwl_mei_is_connected()`,
  shared-memory pointer tables (VER3/VER4 sizes), NVM access, and RCU-protected filters
  [S `mei/main.c:13,32,38,48-60,117-180` — constants and structures read; the full bind
  sequence was not read].

So on this machine: the **WH radio is on the M.2 module** (its type arrives via crf-id), and
the **SC-family MAC/CNVIO integration is on the SoC side** (its identity arrives via
cnv-id/CNVI registers) [S for the register evidence; the physical placement sentence is
[U] inference from that evidence plus the CNVi background].

### 1.3 How the Linux driver identifies it — a two-table probe

- **PCI table** (`iwl_hw_card_ids`, the driver's `.id_table` [S `pcie/drv.c:1347`]): under
  `/* Sc devices */` [S `pcie/drv.c:545-551`], the entry
  `{IWL_PCI_DEVICE(0xE340, PCI_ANY_ID, iwl_sc_mac_cfg)}` [S `pcie/drv.c:547`], compiled
  under `#if defined(CONFIG_IWLMVM) || defined(CONFIG_IWLMLD)` (`#endif` at :552).
  `PCI_ANY_ID` on the subdevice means subsystem `0x0114` is not filtered [S].
- **MAC configuration** `iwl_sc_mac_cfg` [S `cfg/sc.c:72-82`]:
  `device_family = IWL_DEVICE_FAMILY_SC`, `mq_rx_supported = true`, `gen2 = true`,
  `integrated = true`, `umac_prph_offset = 0x300000`, `xtal_latency = 12000`,
  `low_latency_xtal = true`, `ltr_delay = IWL_CFG_TRANS_LTR_DELAY_2500US`.
  Family base params [S `cfg/sc.c:24-70`]: 512 queues, `max_tfd_queue_size = 65536`,
  long watchdog timeout, shadow registers, PCIe L1 allowed, `apmg_not_supported = true`,
  D3 debug data at `0x401000` length 60 KiB, `min_txq_size = 128`,
  `min_ba_txq_size = IWL_DEFAULT_QUEUE_SIZE_EHT`, hardware checksum offload
  (`IWL_TX_CSUM_NETIF_FLAGS | NETIF_F_RXCSUM`), monitor registers for smem/dbgi/dram debug
  buffers, and the ucode API range (see §2.3).
- **RF/device-info table** (`iwl_dev_info_table`): the WH-RF section sits inside
  `#if IS_ENABLED(CONFIG_IWLMLD)` [S `pcie/drv.c:1046`], and the entry for this device is
  `IWL_DEV_INFO(iwl_rf_wh, iwl_be211_name, RF_TYPE(WH))` [S `pcie/drv.c:1070`] — no
  device or subdevice filter, matched on the runtime RF type. Siblings in the same section:
  `iwl_rf_wh_non_eht` for AX221 (SUBDEV 0x0514/0x4514) [S :1071-1074],
  `iwl_rf_wh_160mhz` (BW_LIMITED) for BE213 [S :1075], and Killer WH entries (SUBDEV
  0x1776/0x1775/0x1735/0x1736) [S :1085-1088].
- **The lookup** is `iwl_pci_find_dev_info(device, subsystem_device, rf_type, cdb, rf_id,
  bw_limit, discrete)` [S `pcie/drv.c:1104-1149`]: a first-match-wins linear scan over the
  table, applying each entry's filters only where its `match_*` flag is set (device, masked
  subdevice, rf_type, cdb, rf_id, bw_limit, discrete).
- **Net effect for 00:14.3**: PCI id `0xE340` → `iwl_sc_mac_cfg`; runtime RF type `WH`
  (from crf-id, §1.2) → the bare `RF_TYPE(WH)` entry → `iwl_rf_wh` plus the marketing name
  string `iwl_be211_name = "Intel(R) Wi-Fi 7 BE211 320MHz"` [S `cfg/rf-wh.c` name table].
- **Which stack binds**: `cfg/rf-wh.o` (and `rf-fm.o`, `rf-pe.o`) are built **only** under
  `CONFIG_IWLMLD`; `cfg/sc.o`/`cfg/bz.o` are built under both `IWLMVM` and `IWLMLD` [S
  `Makefile`]. `CONFIG_IWLMLD` is "Intel Wireless WiFi MLD Firmware support ... firmwares of
  MLD capable devices" [S `Kconfig`]. The single `iwlwifi` module composes the common core,
  the `pcie/` bus, and exactly the stack dirs enabled by config: `dvm/` (IWLDVM), `mvm/`
  (IWLMVM), `mld/` (IWLMLD), `mei/` (IWLMEI) [S `Makefile`]. So a WH-RF device is served by
  the **MLD stack** (`mld/`) [S for the build layout; the binding consequence is a direct
  reading of it]. Kconfig also warns "iwlwifi is useless without IWLDVM or IWLMVM or
  IWLMLD" [S `Kconfig`].

### 1.4 Generation and family in Intel's own driver terms

- **Device family: SC** (`IWL_DEVICE_FAMILY_SC` [S `cfg/sc.c:73`]); **MAC step: A** (the
  `sc-a0` in every firmware filename, §2.3); **RF type: WH** (`cfg/rf-wh.c`) [S].
- `IWL_DEVICE_WH` [S `cfg/rf-wh.c`]: STBC, LDPC, HT40 on 2.4+5 GHz, `led_mode =
  IWL_LED_RF_STATE`, `non_shared ANT_B`, `vht_mu_mimo_supported`, **`uhb_supported = true`**
  (320 MHz ultra-high-band), `num_rbds = IWL_NUM_RBDS_EHT`, `nvm_type = IWL_NVM_EXT`; a
  non-EHT variant `iwl_rf_wh_non_eht` sets `eht_supported = false` [S].
- Ucode core range for the family: **core 102 … core 109** (`IWL_SC_UCODE_CORE_MAX 109`,
  `IWL_SC_UCODE_CORE_MIN 102`) [S `cfg/sc.c:13,16`].
- **Firmware files this configuration loads** (WHENCE @ `f567178`): eight blobs under
  `intel/iwlwifi/` —
  `iwlwifi-sc-a0-wh-b0-101.ucode` (L1333), `-c101` (L1357), `-c102` (L1361), `-c103`
  (L1337), `-c106` (L1341), `-c107` (L1345), `-c108` (L1349), `-c109` (L1353) [S]. The
  driver requests the highest API first and falls back (§2.3), so on a current
  linux-firmware the file actually loaded is **`iwlwifi-sc-a0-wh-b0-c109.ucode`** [S for the
  names and the fallback logic; the "actually loaded" statement assumes an up-to-date
  firmware tree, [U] otherwise].
- The same SC MAC family also supports FM RF (`iwlwifi-sc-a0-fm-c0-c101..c109`, WHENCE
  L1369-1394), GF RF (`iwlwifi-sc-a0-gf-a0-100`, L1365), and an SC2 MAC variant with WH RF
  (`iwlwifi-sc2-a0-wh-b0-c107..c109`, L1413-1430) [S] — none of these is this machine's
  configuration; listed so the fetch list (§2.1) is complete and unambiguous.
- **Runtime step gates**: an A-step WH RF is rejected outright — `"WH A step is not
  supported"` [S `iwl-drv.c:342-346`] — so this device must present a WH **B-step or C-step**
  radio, consistent with every shipped `wh-b0`/`wh-c0` filename [S]. The separate
  "Only HW steps B and C are currently supported" check applies to `IWL_DEVICE_FAMILY_9000`
  only, not to SC [S `iwl-drv.c:333-340`].

### 1.5 What the platform firmware must have set up

- **ACPI `_DSM` is the platform interface** the driver uses — no WMI was found in the parts
  read (a tree-wide grep for `SAR|_DSM|WMI` returns only `_DSM`/SAR hits) [S-negative].
  The DSM GUID is `F21202BF-8F78-4DC6-A5B3-1F738E285ADE` [S `fw/acpi.c:11-13`], and the
  function table [S `fw/acpi.c:16-33`] covers: `QUERY`, `DISABLE_SRD`,
  `ENABLE_INDONESIA_5G2`, `ENABLE_6E`, `REGULATORY_CONFIG`, function 5 (explicitly "Not
  supported in driver"), `11AX_ENABLEMENT`, `ENABLE_UNII4_CHAN`, `ACTIVATE_CHANNEL`,
  `FORCE_DISABLE_CHANNELS`, `ENERGY_DETECTION_THRESHOLD`, `RFI_CONFIG`, **`ENABLE_11BE`**,
  `ENABLE_UNII_9`, `ENABLE_11BN`. `ENABLE_11BE` is the BIOS-side Wi-Fi 7 enablement switch
  [S constant; purpose is [U] inference from the name and table position].
- **SAR** comes from the platform: `ACPI_SAR_PROFILE_NUM 4` [S `fw/acpi.h:32`],
  `iwl_sar_geo_support()` [S `fw/regulatory.c:200`], a firmware TLV
  `IWL_UCODE_TLV_API_SAR_TABLE_VER` [S `fw/file.h:257`], and a capability gate
  `IWL_UCODE_TLV_CAPA_FW_ACCEPTS_RAW_DSM_TABLE` [S `fw/debugfs.c:397`]. See §2.4.
- `fw/acpi.o` builds under `CONFIG_ACPI`, `fw/uefi.o` under `CONFIG_EFI` [S `Makefile`].
- **Consequence for our kernel**: LogansOS has no ACPI AML interpreter today (only static
  FADT/HPET/DMAR/MADT parsing) [SM driver-coverage NOTE]. Every `_DSM` function above needs
  AML evaluation — or a pre-extracted static table per machine — before regulatory/SAR
  behaviour can be trusted. This is a hard dependency for the ladder in §7 and belongs in
  the cost analysis of §8.
- BIOS setup items and DSDT contents on this specific machine were **not** examined [U —
  gap; the runbook permits screen photos as evidence on this machine, which would cover a
  BIOS screen if a later dispatch wants it].

---

## 2. The firmware

*Read for this section: WHENCE (full grep over `iwlwifi-sc` entries), the licence file
`LICENSES/LICENCE.iwlwifi_firmware` (whole, 39 lines), `cfg/sc.c` (whole, 88 lines),
`iwl-drv.c:201-394` (name assembly, step gates, fallback), `iwl-config.h:214-240` (core/API
encoding), `mld/fw.c:95-169` (alive handling), `fw/acpi.c:1-120`, `mei/main.c` (constants
only). `fw/img.c`, `iwl-nvm-parse.c`, and `fw/regulatory.c` beyond the cited lines were
**not** read whole — claims touching them are marked.*

### 2.1 Where the files come from, and the pin

- Tree: `linux-firmware` (`git://git.kernel.org/pub/scm/linux/kernel/git/firmware/linux-firmware.git`),
  branch `main`, HEAD at research time **`f567178d07c4873df35be4c7ae6bf2f3d289e860`** [S —
  cgit page read during this research; re-verify at fetch time].
- Canonical paths are `intel/iwlwifi/<name>.ucode`, with WHENCE `Link:` entries confirming
  the flat-name symlinks [S WHENCE L1333-1430].
- Fetch rule for our tree (AMD-model analogue, §2.2): pin the commit, fetch each blob with
  git/curl, record per-file SHA-256, ship the licence text verbatim. **No blobs were
  fetched into this repo** — research only, and shipping vendor firmware is a PL decision
  [dispatch rule].

### 2.2 The licence text, quoted, and the AMD shipping model

The covering licence is `LICENSES/LICENCE.iwlwifi_firmware` (2046 bytes) [S — fetched from
cgit `plain/LICENSES/...?h=main`, full text held locally]. WHENCE marks every iwlwifi blob
`Licence: Redistributable. See LICENCE.iwlwifi_firmware for details` and
`SPDX-License-Identifier: LicenseRef-LICENCE.iwlwifi_firmware` [S WHENCE L1433-1434].
Key terms, verbatim [S]:

> Redistribution. Redistribution and use in binary form, without modification, are
> permitted provided that the following conditions are met:
>
> * Redistributions must reproduce the above copyright notice and the following disclaimer
>   in the documentation and/or other materials provided with the distribution.
> * Neither the name of Intel Corporation nor the names of its suppliers may be used to
>   endorse or promote products derived from this software without specific prior written
>   permission.
> * No reverse engineering, decompilation, or disassembly of this software is permitted.

> Limited patent license. Intel Corporation grants a world-wide, royalty-free,
> non-exclusive license under patents it now or hereafter owns or controls to make, have
> made, use, import, offer to sell and sell ("Utilize") this software, **but solely to the
> extent that any such patent is necessary to Utilize the software alone, or in combination
> with an operating system licensed under an approved Open Source license as listed by the
> Open Source Initiative** at http://opensource.org/licenses. The patent license shall not
> apply to any other combinations which include this software. No hardware per se is
> licensed hereunder.

Plus the standard AS-IS disclaimer [S, full text on file]. The licence is **not** OSI-approved
and is **not** on the MPL-compatible list in `CLAUDE.md` [SM] — so these blobs are not
"copiable code" under our rules; they ship as binary artefacts with the licence text, and
the driver *source* (dual `GPL-2.0 OR BSD-3-Clause`, e.g. [S `cfg/sc.c:1`, `cfg/rf-wh.c:1`,
`fw/acpi.c:1`]) stays read-for-principle-only per the prior-art rule [SM `CLAUDE.md`].

Applying the AMD firmware model [SM `CLAUDE.md`, PL 2026-12-04] to Intel, element by element:

| AMD-model element | Applies unchanged? | Notes |
|---|---|---|
| Pin upstream commit + per-file SHA-256 | **Yes** | Same mechanics as §2.1. |
| Fetch with git/curl, store under `third_party/firmware/` | **Yes** | Suggested path `third_party/firmware/intel/` mirrors the AMD one [U — naming proposal]. |
| Retain and ship the licence text | **Yes, and the licence requires it** | Condition 1 above: notice + disclaimer must accompany the distribution. |
| Never modify the blobs | **Yes, and the licence requires it** | "without modification" is in the redistribution grant itself. |
| Never disassemble/decompile | **Yes — licence-enforced, stronger than our policy** | Condition 3 forbids reverse engineering, decompilation, *or disassembly*. Our policy already forbids it; here it is a contract term. |
| Load only behind a driver feature (kill-switch) | **Yes** | Same feature-discipline precedent as other vendored artefacts [SM]. |
| Patent-grant scope check | **New — flag for PL** | The patent license covers use "alone, or in combination with an operating system licensed under an approved Open Source license"; it "shall not apply to any other combinations". LogansOS is not an OSI-licensed OS [SM]. Whether shipping these blobs on our OS falls inside or outside the grant is a **legal question this research does not answer** [U]; the copyright-notice conditions are unaffected. This did not arise for the AMD model in the same explicit form [SM]. |

### 2.3 How firmware is loaded and started

- **Filename assembly** (`iwl_drv_get_fwname_pre()`) [S `iwl-drv.c:255-293`]:
  `scnprintf(buf, ..., "iwlwifi-%s-%c0-%s%s-%c0", mac, mac_step, rf, cdb, rf_step)`.
  - `mac`: `"sc"` for `IWL_DEVICE_FAMILY_SC` [S `iwl-drv.c:201-278` name table; SC2/SC2F
    map to `"sc2"`].
  - `mac_step`: `'a'` for this part (every shipped SC filename is `sc-a0`) [S].
  - `rf`: RF-type → two-letter name; WH → `"wh"` [S `iwl-drv.c:255-293`; JF/HR/GF/FM/PE
    likewise].
  - `cdb`: `"4"` if `CSR_HW_RFID_IS_CDB(...)`, else `""` [S `iwl-drv.c:285`]; BE211 is not
    CDB → `""` [U — inferred from the absence of any `wh-b4`/`c10x-4` file for sc in
    WHENCE].
  - `rf_step`: from `CSR_HW_RFID_STEP` [S]; WH B-step → `'b'`, giving
    **`iwlwifi-sc-a0-wh-b0`** [S].
- **Version negotiation** [S]:
  - The family declares `.ucode_api_max = ENCODE_CORE_AS_API(109)` and
    `.ucode_api_min = ENCODE_CORE_AS_API(102)` [S `cfg/sc.c:68-69`].
  - `ENCODE_CORE_AS_API(core) = (1000 + core)` [S `iwl-config.h:214-240`], with the comment
    explaining the scheme: firmware is released as "core N", the old API numbering had a
    gap of 3 relative to the core number, and now the reported API is `1000 + core`,
    encoded in the filename as `c<core>` (`FW_API_ARG` emits the `c` prefix exactly for
    core numbers; `iwl_api_to_core()` inverts it) [S].
  - The driver requests from `api_max` downward on failure; at the
    `ENCODE_CORE_AS_API(100)` boundary it falls back to `102` — "last API scheme number
    below core 100" — and then tries the legacy bare-number names [S `iwl-drv.c:350-355`].
  - Net request order for this device: `c109, c108, c107, c106, c103, c102, c101, 101`
    [S logic; the exact set depends on which files exist, all eight do — §1.4].
- **Load call**: `request_firmware_nowait(...)` with callback `iwl_req_fw_callback`
  [S `iwl-drv.c:384-386`].
- **Start / ALIVE**: after the image is handed over, firmware signals readiness with
  `UCODE_ALIVE_NTFY`. The MLD handler `iwl_alive_fn()` [S `mld/fw.c:111-169`] accepts
  notification versions 7 and 8 (`struct iwl_alive_ntf_v7` / `struct iwl_alive_ntf`,
  defined at `fw/api/alive.h:100`), validates packet length, and extracts: the IMR
  (internal memory regions), `umac_data`, `lmac_data[0..1]`, a 16-bit status, a
  **3×32-bit `sku_id`** (stored in `struct iwl_mld_alive_data { __le32 sku_id[3]; bool
  valid; }` [S `mld/fw.c:106-109`]), and the LMAC error-event table pointers. Timeouts:
  `MLD_ALIVE_TIMEOUT (2*HZ)` and `MLD_INIT_COMPLETE_TIMEOUT` [S `mld/fw.c:202-203`]; the
  timeout path dumps UMAG/WFPM/HPM register state and OTP config words — a ready-made
  diagnostic bank for §5 [S `mld/fw.c:205+`].
- **Device-side signature or verification**: none found in the parts read. The
  linux-firmware blobs are plain `.ucode` files; no signature check appeared in
  `iwl-drv.c`'s load path [S-negative for the lines read]; `fw/img.c` was not read [U —
  gap; stated as "not found in what was read", not "does not exist"].
- **PNVM**: none for this family. A WHENCE-wide grep shows `.pnvm` files exist only for the
  `bz`, `gl`, `ma`, `so`, and `ty` prefixes — **no `sc`/`sc2` PNVM** [S-negative]. The
  earlier open question "does BE211 need a PNVM file" is resolved: **no** [S]. (`fw/pnvm.o`
  still builds unconditionally [S `Makefile`]; the sc flow simply never requests one
  [U — inference from the absence of any sc pnvm request in the lines read].)

### 2.4 Other blobs and data the device needs

- **Regulatory**: two sources. (a) The device's own **NVM** — `nvm_type = IWL_NVM_EXT`
  [S `cfg/rf-wh.c`], parsed by `iwl-nvm-parse.c` [U — file not read; existence and role
  from the Makefile line `iwlwifi-objs += ... iwl-nvm-parse.o` and the nvm type]. (b) The
  platform `_DSM`: `REGULATORY_CONFIG`, `ENERGY_DETECTION_THRESHOLD`, `DISABLE_SRD`,
  `FORCE_DISABLE_CHANNELS`, `ACTIVATE_CHANNEL`, plus per-band enablement functions
  [S `fw/acpi.c:16-33`].
- **SAR**: platform `_DSM` profiles (`ACPI_SAR_PROFILE_NUM 4` [S `fw/acpi.h:32`]) combined
  with a firmware-side SAR table when the TLV says the ucode supports it
  (`IWL_UCODE_TLV_API_SAR_TABLE_VER` [S `fw/file.h:257`]; geo support query
  `iwl_sar_geo_support()` [S `fw/regulatory.c:200`]; raw-DSM-table acceptance capability
  [S `fw/debugfs.c:397`]). No separate SAR blob file exists in linux-firmware for this
  family [S-negative from the sc grep — SAR is runtime data, not a shipped file].
- **Calibration**: per-unit calibration lives in the module's NVM (CNVi parts carry NVM on
  the module; `nvm_type IWL_NVM_EXT` [S]); no calibration blob is shipped per-device in
  linux-firmware [S-negative]. Contents of the NVM were not read [U].
- **MAC address**: read from device CSR `0x30` [S `cfg/sc.c:31`], not from a file.
- **Bluetooth**: a separate PCI function (§1.1); coexistence configuration reaches the Wi-Fi
  side through `_DSM RFI_CONFIG` [S constant] and firmware [U — mechanism not traced].

### 2.5 Naming traps found in source (pre-seed for §5)

- `sc.c` registers exactly five `MODULE_FIRMWARE` names via `IWL_CORE_FW(pfx, 109)`
  (= `MODULE_FIRMWARE(pfx "-c109.ucode")` [S `iwl-config.h` macro; used at `cfg/sc.c:84-88`]),
  with prefixes [S `cfg/sc.c:18-22`]:
  `iwlwifi-sc-a0-fm-b0`, `iwlwifi-sc-a0-fm-c0`, **`iwlwifi-sc-a0-wh-a0`**,
  **`iwlwifi-sc2-a0-fm-c0`**, **`iwlwifi-sc2-a0-wh-a0`**.
- Cross-checked against WHENCE @ `f567178`, **four of those five names do not exist** in
  linux-firmware [S vs S]:
  - `sc-a0-wh-a0-c109` — not shipped (only `wh-b0`; and WH A-step is rejected at runtime,
    §1.4) [S WHENCE L1333-1362; `iwl-drv.c:342-346`].
  - `sc-a0-fm-b0-c109` — not shipped (only `fm-c0-c101..c109`) [S WHENCE L1369-1394].
  - `sc2-a0-fm-c0-c109` — not shipped [S WHENCE L1413-1430 shows only `sc2-a0-wh-b0-*`].
  - `sc2-a0-wh-a0-c109` — not shipped (only `sc2-a0-wh-b0-c107..c109`) [S WHENCE
    L1413-1430].
  - The one that does exist: `sc-a0-fm-c0-c109` [S WHENCE L1393].
- These are legacy pre-core-numbering prefixes left in the metadata [S — the defines sit
  above the family params with no comment; the "legacy" characterisation is [U]].
- **Impact**: harmless for Linux runtime (the name actually requested is assembled from
  hardware, §2.3, and resolves to the shipped `iwlwifi-sc-a0-wh-b0-c109.ucode`), but any
  tooling that keys off `modinfo` firmware lists — initramfs generators above all — would
  bundle wrong or missing files [U — impact inference]. **Rule for our fetch tooling: take
  the file list from WHENCE, never from `MODULE_FIRMWARE` metadata.**

---

## 3. The host interface

*Read for this section: `fw/api/ctxt-info.h` (whole, 185 lines), `fw/api/ctxt-info-v2.h:1-120`
(of 328), `fw/api/cmdhdr.h` (whole, 156 lines), `fw/api/commands.h` (whole, 665 lines),
`fw/api/alive.h:1-130` (of 175), `pcie/iwl-context-info-v2.h` (whole, 28 lines),
`iwl-drv.c:294-403`, `pcie/tx-gen2.c:961-980`, `iwl-prph.h:482-494` (doorbell defines),
`iwl-csr.h:193-222` (interrupt bits, re-verified verbatim), plus greps over `iwl-csr.h`,
`pcie/internal.h`, `pcie/trans-gen2.c`, `pcie/trans.c`, `fw/pnvm.c`, `mld/*.c`. Not read:
`pcie/rx.c`, `pcie/tx-gen2.c` (body beyond the cited function), `pcie/trans.c` (body),
`iwl-fh.h`, `fw/img.c` — claims touching them are marked or limited to grep hits.*

### 3.1 Transport

- The SC family sets `gen2 = true` [S `cfg/sc.c:73-82`, §1.3] → the PCIe **gen2 transport**:
  `pcie/trans.c`, `pcie/trans-gen2.c`, `pcie/tx-gen2.c`, `pcie/rx.c`, `pcie/ctxt-info*.c`
  [S `Makefile`].
- Two register windows matter: the config-space CSR map (`CSR_BASE 0x000`,
  `CSR_HW_IF_CONFIG_REG` … `CSR_DBG_LINK_PWR_MGMT_REG` [S `iwl-csr.h:27-152`]) and the UMAC
  PRPH window at offset `0x300000` (`umac_prph_offset` [S `cfg/sc.c`]); the CNVi registers
  (`0xA200B0`, `0xA3400C`, …) also live in PRPH space [S `iwl-prph.h`, §1.2].
- **Doorbell register**: `UREG_DOORBELL_TO_ISR6 0xA05C04` [S `iwl-prph.h:482`], bits:
  `NMI_BIT BIT(0)`, `RESET_HANDSHAKE BIT(0)|BIT(1)`, `SUSPEND BIT(18)`, `RESUME BIT(19)`,
  `PNVM BIT(20)`, `SLEEP_CTRL BIT(31)` [S `iwl-prph.h:483-494`]. The CSR-side alias
  `CSR_DOORBELL_VECTOR (CSR_BASE+0x130)` carries the comment "Doorbell - since Bz / connected
  to UREG_DOORBELL_TO_ISR6 (lower 16 bits only)" [S `iwl-csr.h:122-125`].

### 3.2 Boot: context info, auto-function-init, and the ALIVE handshake

- The host builds a **context info** structure in host memory and hands the device its bus
  address. The structure is labelled `BOOT_LOADER_CONTEXT_INFO_S` and documented as "device
  INIT configuration" [S `fw/api/ctxt-info.h:155-183`].
- Handoff CSRs: v1 `CSR_CTXT_INFO_BA 0x40` [S `fw/api/ctxt-info.h:12`]; v2
  `CSR_CTXT_INFO_BOOT_CTRL 0x0`, `CSR_CTXT_INFO_ADDR 0x118`, plus IML registers
  `CSR_IML_DATA_ADDR 0x120`, `CSR_IML_SIZE_ADDR 0x128`, `CSR_IML_RESP_ADDR 0x12c`
  [S `fw/api/ctxt-info-v2.h:12-17`]. (The expansion of "IML" was not found in what was read
  [U].)
- **v1 control flags** [S `fw/api/ctxt-info.h:14-55`]: `IWL_CTXT_INFO_AUTO_FUNC_INIT 0x0001`
  — "If set, FW will not wait before interrupting the init done for driver command that
  configures several system modes" [S :16-17]; `EARLY_DEBUG 0x0002`; `ENABLE_CDMP 0x0004`
  (core dump); `RB_CB_SIZE 0x00f0` — the RBD cyclic-buffer size as an exponent, `2**value`,
  "valid sizes are 8-2048. The value is four bits long. Maximum valid exponent is 12"
  [S :20-22]; `TFD_FORMAT_LONG 0x0100` — "the default is short format - not supported by the
  driver" [S :23-24]; `RB_SIZE 0x1e00` — receive-buffer sizes 1K/2K/4K/8K/12K/16K/20K/24K/28K/32K
  [S :25-54].
- **v2 ("PRPH scratch")** adds [S `fw/api/ctxt-info-v2.h:26-96`]: IMR debug enable;
  early-debug destination (DRAM / internal SRAM / st-arbiter / TB22DTF); `RB_SIZE_4K` bit plus
  extended sizes 8K/12K/16K; `MTR_MODE` and `MTR_FORMAT` (TFD width 16/32/64/256 bit);
  `SCU_FORCE_ACTIVE`; `TOP_RESET`; extended flags `EXT_FSEQ` ("external FSEQ image
  provided"), `URM_FW`/`URM_PERM` (URM mode), `32KHZ_CLK_VALID`. Kick bits:
  `CSR_AUTO_FUNC_BOOT_ENA BIT(1)`, `CSR_AUTO_FUNC_INIT BIT(7)` [S :21-24].
- **What context info carries** [S `fw/api/ctxt-info.h:57-183`]:
  - version header `{mac_id ("SKU and revision id"), version, size in DWs}` [S :57-69];
  - **DRAM image map**: `umac_img[64]`, `lmac_img[64]`, `virtual_img[64]` (`__le64` each) —
    "each entry in the map represents a DRAM chunk of up to 32 KB", `IWL_MAX_DRAM_ENTRY 64`
    [S :10-11, 81-92];
  - **default-queue RBD configuration**: `{free_rbd_addr, used_rbd_addr, status_wr_ptr}`
    [S :94-104];
  - **command queue**: `{cmd_queue_addr, cmd_queue_size}` [S :106-116];
  - core-dump, early-debug, and platform-NVM regions [S :118-153].
- v2 lifecycle API: `iwl_pcie_ctxt_info_v2_alloc` / `_kick` / `_free`, `..._load_pnvm` /
  `_set_pnvm`, `..._load_reduce_power` / `_set_reduce_power` [S `pcie/iwl-context-info-v2.h:10-27`].
  The PNVM path exists but is dormant for this device (no sc/sc2 PNVM file, §2.3) [S + inference].
- **Boot sequencing as read**: gen2 `apm_init` programs the `L1A_NO_L0S_RX` chicken bit,
  `CSR_DBG_HPET_MEM_REG`, and HAP-wake, runs `iwl_pcie_apm_config`, activates the NIC, and
  sets `STATUS_DEVICE_ENABLED`; `FW_RESET_TIMEOUT (HZ/5)` bounds the reset wait
  [S `pcie/trans-gen2.c:13,20-60`]. After a top reset the host rings
  `UREG_DOORBELL_TO_ISR6_RESET_HANDSHAKE` [S `pcie/trans-gen2.c:111-115`], and the interrupt
  it waits for is selected by `top_reset ? CSR_MSIX_HW_INT_CAUSES_REG_RESET_DONE :
  ..._REG_ALIVE` [S `pcie/internal.h:1049-1050`]. Suspend/resume ring the SUSPEND/RESUME bits
  [S `pcie/trans.c:1495-1497`]; PNVM load rings the PNVM bit [S `fw/pnvm.c:488-489`].
- **Init handshake commands**: `INIT_EXTENDED_CFG_CMD` (system group, id `0x03`) tells the
  uCode which commands to wait for before finishing init — `IWL_INIT_DEBUG_CFG`,
  `IWL_INIT_NVM`, `IWL_INIT_PHY` [S `fw/api/alive.h:110-130`; `fw/api/commands.h:607-610`];
  `INIT_COMPLETE_NOTIF = 0x4` (legacy group) signals completion [S `fw/api/commands.h:74-77`].

### 3.3 Command and notification format

- **Command-id encoding**: `cmdid = opcode | (group << 8) | (version << 16)`, with helpers
  `iwl_cmd_opcode/groupid/version()` and `WIDE_ID(grp, opcode)` [S `fw/api/cmdhdr.h:18-57`].
- **Headers**: short (4 bytes) `{u8 cmd, u8 group_id, __le16 sequence}` [S :59-98]; wide
  (8 bytes) `{cmd, group_id, sequence, __le16 length, u8 reserved, u8 version}` [S :100-122].
  "The transport layer is completely agnostic to these differences" [S :10-17].
- **Sequence number**: driver-chosen, echoed back by the uCode to match responses. Linux
  format: bits 0:7 TFD index within the TX queue, 8:12 TX queue id, 13:14 reserved, and
  **bit 15 set by the uCode on unsolicited RX/notifications** [S :74-97];
  `SEQ_RX_FRAME = cpu_to_le16(0x8000)` [S :22].
- **Generic response**: `{__le32 status}` [S :148-154].
- **Command groups (13)** [S `fw/api/commands.h:37-51`]: LEGACY `0x0`, LONG `0x1`, SYSTEM
  `0x2`, MAC_CONF `0x3`, PHY_OPS `0x4`, DATA_PATH `0x5`, SCAN `0x6`, LOCATION `0x8`,
  BT_COEX `0x9`, PROT_OFFLOAD `0xb`, REGULATORY_AND_NVM `0xc`, DEBUG `0xf`, STATISTICS `0x10`.
- **Key legacy ids** [S `fw/api/commands.h:56-589`]: `UCODE_ALIVE_NTFY 0x1`; **`ECHO_CMD 0x3`
  — "Send data to the device to have it returned immediately"** [S :69-72], a ready-made
  byte-oracle for the §7 ladder; `INIT_COMPLETE_NOTIF 0x4`; `ADD_STA_KEY 0x17`; `ADD_STA 0x18`;
  `REMOVE_STA 0x19`; `TX_CMD 0x1c`; `SCD_QUEUE_CFG 0x1d`; `MGMT_MCAST_KEY 0x1f`;
  `SHARED_MEM_CFG 0x25`; `PHY_CONFIGURATION_CMD 0x6a`; `NVM_ACCESS_CMD 0x88`;
  `STATISTICS_CMD 0x9c`; `D3_CONFIG_CMD 0xd3`; `D0I3_END_CMD 0xed`. System group:
  `SHARED_MEM_CFG_CMD 0x0`, `SOC_CONFIGURATION_CMD 0x01`, `INIT_EXTENDED_CFG_CMD 0x03`,
  `FW_ERROR_RECOVERY_CMD 0x07`, `RFI_CONFIG_CMD 0x0b`, `SYSTEM_FEATURES_CONTROL_CMD 0x0d`
  [S :594-646].
- **ALIVE notification format** [S `fw/api/alive.h:36-108`]: status `0xCAFE` (OK) / `0xDEAD`
  (error); RFKILL flags `ALIVE_RESP_RFKILL BIT(1)` and `IWL_ALIVE_FLG_RFKILL BIT(0)`;
  `ver_type` ∈ {HW, PROT, AP, WOWLAN, TIMING, WIPAN} and `ver_subtype` ∈ {FULL_FEATURE,
  BOOTSRAP ("Not valid"), REDUCED, ALIVE_ONLY, WOWLAN, AP, WIPAN, INITIALIZE} [S :10-34].
  v3 `{status, flags, lmac_data, umac_data}` [S :78-83]; v7 adds `sku_id[3]` and
  `imr {base_addr, size, enabled}` [S :85-98]; v8 adds `platform_id` [S :100-108].
  `lmac_alive` carries `ucode_major/minor`, `ver_subtype/type`, `mac`, `opt`, `timestamp`, and
  SRAM debug pointers (error/log event tables, CPU registers, debug config, alive counter,
  SCD base, store-and-forward region) [S :41-61]; `umac_alive` carries `umac_major/minor` plus
  debug pointers [S :63-72].
- **Per-command versioning**: the driver resolves command and notification versions from
  tables parsed out of the firmware image's TLVs — `iwl_fw_lookup_cmd_ver` /
  `iwl_fw_lookup_notif_ver` [S usage sites `mvm/sta.c:3554`, `mld/fw.c:119`, `mld/mcc.c:119`;
  the table machinery itself in `fw/` was not read — [U] for its internals]. The wide header's
  `version` byte and the multi-version structs (ADD_STA "or v7", TX_CMD v6/v9/current, alive
  v3/v7/v8, scan config v1/v2) make the wire format explicitly multi-version
  [S `fw/api/commands.h:133-150`, `fw/api/alive.h`].
- **HOST_VERSION: absent from this tree.** No host-version header exists among the 37 files
  in `fw/api/` [S directory listing]; the fully-read command registry contains no
  `HOST_VERSION` entry [S-negative `fw/api/commands.h`]; a case-insensitive grep for
  `host_version` across the whole driver returns zero hits [S-negative]. The MLD stack still
  reports a firmware version to mac80211 via `wiphy->fw_version` [S grep hit
  `mld/mac80211.c:313`; content not read]. **Planning consequence**: at this pin, runtime
  version knowledge comes from the ALIVE notification (major/minor fields) and from the static
  TLV tables — not from a version-query command [S for the three sources; the negative
  conclusion is scoped to the driver tree]. Older trees used a HOST_VERSION command
  [U — background knowledge, not re-verified here].

### 3.4 Rings and queues

- **RX**: the default-queue RBD configuration is handed over at boot
  (`free_rbd_addr`, `used_rbd_addr`, `status_wr_ptr` [S `fw/api/ctxt-info.h:94-104`]); RB
  sizes 1K..32K and the RBD cyclic-buffer exponent are set via context flags [S :20-54]; the
  short TFD format is the driver default [S :23-24]. WH uses
  `num_rbds = IWL_NUM_RBDS_EHT` [S `cfg/rf-wh.c`, §1.4]. The driver manages RBDs as lists
  (`rbd_allocated`, `rbd_empty`) with `bd`/`used_bd` plus DMA-address pairs and `rx_free` /
  `rx_used` lists [S `pcie/internal.h:128-193` — kernel-doc comments read; struct bodies only
  partially]. RX descriptor parsing (`pcie/rx.c`) was not read [U — gap].
- **TX**: queues are allocated at runtime by command — `iwl_pcie_txq_alloc_response()` parses
  `struct iwl_tx_queue_cfg_rsp` from the command response [S `pcie/tx-gen2.c:965-980`]; the
  registry documents `SCD_QUEUE_CFG 0x1d` as "iwl_scd_txq_cfg_cmd for older hardware,
  iwl_tx_queue_cfg_cmd with iwl_tx_queue_cfg_rsp for newer (22000) hardware"
  [S `fw/api/commands.h:165-171`]. Queue geometry for this family: 512 queues,
  `max_tfd_queue_size = 65536`, `min_txq_size = 128` [S `cfg/sc.c:24-70`, §1.3]. Doorbells
  ring `UREG_DOORBELL_TO_ISR6` [S `iwl-prph.h:482-494`]; the exact per-queue doorbell payload
  in the TX-ring body was not read [U].
- **Command queue**: a single host-command queue whose address and size are handed over in
  context info [S `fw/api/ctxt-info.h:106-116`]; commands carry the wide header with length
  and version [S `fw/api/cmdhdr.h:100-122`].
- **IMR** (internal memory regions): reported by ALIVE as `{base_addr, size, enabled}`
  [S `fw/api/alive.h:85-89`] and extracted by the MLD alive handler [S `mld/fw.c:111-169`,
  §2.3]; a chicken register `IMR_UREG_CHICK 0x00d05c00` exists [S `iwl-fh.h:615`]. IMR
  contents were not examined [U].

### 3.5 Interrupts and their causes

- The header comment states the ack rule verbatim: "interrupt flags in INTA, set by uCode or
  hardware (e.g. dma), **acknowledged (reset) by host writing "1" to flagged bits**"
  [S `iwl-csr.h:194-195`]. Cause bits of `CSR_INT (CSR_BASE+0x008)` "host interrupt
  status/ack" [S :31] [S :196-207]:

| Bit | Cause (comment verbatim where quoted) |
|---|---|
| `1<<31` | `FH_RX` — "Rx DMA, cmd responses, FH_INT[17:16]" |
| `1<<29` | `HW_ERR` — "DMA hardware error FH_INT[31]" |
| `1<<28` | `RX_PERIODIC` — "Rx periodic" |
| `1<<27` | `FH_TX` — "Tx DMA FH_INT[1:0]" |
| `1<<26` | `SCD` — "TXQ pointer advanced" |
| `1<<25` | `SW_ERR` — "uCode error" |
| `1<<7` | `RF_KILL` — "HW RFKILL switch GP_CNTRL[27] toggled" |
| `1<<6` | `CT_KILL` — "Critical temp (chip too hot) rfkill" |
| `1<<3` | `SW_RX` — "Rx, command responses" |
| `1<<2` | `RESET_DONE` — "reset handshake with firmware is done" |
| `1<<1` | `WAKEUP` — "NIC controller waking up (pwr mgmt)" |
| `1<<0` | `ALIVE` — "uCode interrupts once it initializes" |

  `CSR_INI_SET_MASK` [S :209-218] enables at init: FH_RX, HW_ERR, FH_TX, SW_ERR, RF_KILL,
  SW_RX, WAKEUP, RESET_DONE, ALIVE, RX_PERIODIC — notably **excluding SCD and CT_KILL**
  [S by set difference]. Flow-handler (busmaster DMA) interrupt bits begin
  `CSR_FH_INT_BIT_ERR (1<<31)` "Error" and `CSR_FH_INT_BIT_HI_PRIOR (1<<30)` "High priority
  Rx, bypass coalescing" [S :220-222; rest not read].
- **Coalescing and masking**: `CSR_INT_COALESCING (+0x004)` "accum ints, 32-usec units"
  [S :30]; `CSR_INT_MASK (+0x00c)` "host interrupt enable" [S :32]; `CSR_FH_INT_STATUS
  (+0x010)` "busmaster int status/ack" [S :33]; `CSR_INT_PERIODIC_REG (+0x005)` [S :40].
- **MSI-X**: extended cause registers `CSR_MSIX_FH_INT_CAUSES_AD (CSR_MSIX_BASE+0x800)` and
  `CSR_MSIX_HW_INT_CAUSES_AD (+0x808)` [S `iwl-csr.h:600-602`]; FH causes include per-queue
  interrupts (Q0/Q1), D2S channel 0/1 (`BIT(16)`/`BIT(17)`), S2D (`BIT(19)`), and `FH_ERR`
  (`BIT(21)`) [S `iwl-csr.h:600-626`]. HW causes include `..._REG_RESET_DONE` and
  `..._REG_ALIVE` (selected by `top_reset` [S `pcie/internal.h:1049-1050`]); an RF_KILL-related
  handling site exists at [S `pcie/internal.h:1100`].
- **Traps visible here for §5**: every cause is write-1-to-clear [S :194-195] — an
  unacknowledged bit re-fires or blocks the next event [U — inference from the ack rule];
  RF_KILL and CT_KILL are hardware-driven causes (switch toggle, over-temperature) that the
  driver must handle, not ignore [S bit comments; handling code not read — [U]]; SW_ERR/HW_ERR
  mark the uCode-error and DMA-error failure classes [S bit names]; ALIVE/RESET_DONE bracket
  the boot handshake [S §3.2].

### 3.6 API version negotiation, and stability across firmware releases

- **Selection (host side, at load time)**: the family (MAC) and the RF each declare a ucode
  API range; `iwl_get_ucode_api_versions()` intersects them — if one side declares no range,
  or its range lies beyond the other's, the other side's range wins; otherwise the result is
  `[max(min), min(max)]` [S `iwl-drv.c:298-323`]. The driver requests from `api_max`
  downward on failure, with the documented `100`-boundary → `102` fallback, and prints both
  bounds in the "no suitable firmware found" error [S `iwl-drv.c:350-375`; §2.3].
- **Runtime (device side)**: the only runtime version report found is the ALIVE notification
  (`ucode_major/minor`, `umac_major/minor`, `ver_type/subtype`) [S `fw/api/alive.h:52-72`];
  there is no version-query command at this pin [S-negative, §3.3]. Per-command struct
  versions come from the image's TLV tables [S usage sites; mechanism [U]].
- **Stability assessment**: the interface is deliberately multi-version — every command
  carries a version byte and the driver ships multiple struct versions per command (ADD_STA
  v7, TX_CMD v6/v9, alive v3/v7/v8, scan config v1/v2, … [S `fw/api/commands.h`,
  `fw/api/alive.h`]); the core-numbering scheme (`1000 + core`, replacing an older API
  numbering with a documented gap of 3) shows the numbering itself was re-based once
  [S `iwl-config.h:214-240`, §2.3]. **Planning consequence**: a from-scratch host should pin
  one firmware file (here `iwlwifi-sc-a0-wh-b0-c109.ucode`, §1.4) and implement only the
  struct versions that firmware accepts, rather than reimplementing the TLV
  version-selection machinery [U — planning inference; the alternative is parsing the image
  TLVs as Linux does].

### 3.7 Open sources per part — licences, pins, and what our rules allow

| Source | Covers | Licence | Pin / dates | BE211 (WH/SC) support |
|---|---|---|---|---|
| Linux `iwlwifi` (`drivers/net/wireless/intel/iwlwifi/`) | everything: transport, context info, commands, MLD stack | **GPL-2.0 OR BSD-3-Clause** (dual; SPDX line 1 of every file read, e.g. `fw/api/cmdhdr.h:1`, `pcie/iwl-context-info-v2.h:1`) | pinned clone top commit `c3500c5` (a platform tag; kernel version not inferable [S]) | **Yes** — the only open-source support found |
| FreeBSD `if_iwx` / `if_iwxreg` | older Intel PCIe drivers (7265…22000 lineage) | collected earlier as `(GPL-2.0-only OR BSD-3-Clause) AND ISC` [SM — collected from the FreeBSD tree during this research; re-verify before relying on it] | recent commits `6edecf52def6`, `aa38b28dddec`, `b28bab975e2e` (2026-11-22); `6f5803e375fe` (2026-10-08, OpenBSD sync) [SM] | **No** — zero `E340`/`BE211` hits in the fetched copies [S-negative] |
| Any other open driver | — | — | — | none found [U — gap: only Linux and FreeBSD were searched] |

- **Where we may read more closely than "principle only"**: the dispatch rule treats GPL code
  as read-for-principle-only [SM `CLAUDE.md`]. But `iwlwifi` is **dual-licensed**, and the
  BSD-3-Clause branch *is* on the MPL-compatible allow-list [SM `CLAUDE.md`; S SPDX lines].
  Under that branch, close reading — and potentially taking code, with the BSD-3-Clause
  copyright and disclaimer retained — appears permitted by our own rules. **This is a legal
  interpretation, not a verified fact [U]; the decision belongs to PL.** The firmware blobs
  remain governed by `LICENCE.iwlwifi_firmware` regardless of the source licence (§2.2),
  including its no-reverse-engineering term.
- Note for §8: because iwx does not cover this device, the Linux MLD stack is the sole open
  reference for the BE211 host interface; there is no second independent implementation to
  cross-check against [S-negative + gap].

---

## 4. The smallest path, in dependency order

*Read for this section (all iwlwifi paths are from the sparse clone of `torvalds/linux`
@ `c3500c5`, cone-limited to `drivers/net/wireless/intel/iwlwifi/`):*
- `mld/mac80211.c:2915–2999` (the complete `ieee80211_ops` table, read whole) and the
  bodies of `iwl_mld_mac80211_mgd_prepare_tx` (:1578) / `iwl_mld_mac_mgd_complete_tx`
  (:1600) via context grep.
- `mld/tx.c:734–829` (`iwl_mld_get_tx_queue_id`, read whole) plus the mgmt-queue grep
  hits from §3 (:200, :218, :688, :771, :1299–1318).
- `mld/key.c` cipher-flag switch (:22–36) and `SEC_KEY_CMD` send sites (:160–216,
  :404–418) via grep; `mld/sta.c` (`iwl_mld_add_sta` :815, `iwl_mld_remove_sta` :893,
  `iwl_remove_sta_cmd` :654) via grep; `mld/scan.c` (`SCAN_REQ_UMAC` :1559, :1751,
  `SCAN_ABORT_UMAC` :1649, `SCAN_COMPLETE_UMAC` waiter :1715, `iwl_scan_req_umac_v17/v18`
  :1212, :1240) via grep.
- `mld/session-protect.c:20–219` via grep (command build, `SESSION_PROTECT_CONF_ASSOC`,
  `SESSION_PROTECTION_NOTIF`).
- `fw/api/commands.h` (read whole in §3; re-grepped for AUTH/ASSOC/CONNECT/MLME — zero
  hits outside SCAN); then **every** header under `fw/api/` grepped for
  `AUTH|ASSOC|CONNECT_CMD|MLME|_JOIN`: `datapath.h` (:90–92, :679, :698–742),
  `mac-cfg.h` (:32–34, :270–314 read whole), `sta.h` (:18–19), `time-event.h`
  (:433–447), `mac.h` (:153–174), `scan.h`, `tx.h`, `power.h` (:285–287), `stats.h`,
  `filter.h`, `location.h`, `ctxt-info-v2.h`, `dbg-tlv.h`.
- `fw/api/alive.h:1–60` (re-read for the ALIVE gate constants).
- `fw/img.h:11–159` via grep (section enumeration, TLV bitmaps).
- `iwl-config.h` (:417, :453), `cfg/rf-wh.c` (:17, :29–35), `iwl-nvm-parse.c` (:367,
  :1461, :1528, :1762), `mvm/fw.c:460–489` — the `uhb_supported` gating chain.
- Our repo: `kernel/src/net/wifi/mlme_logic.rs:1–70`; directory listings of
  `kernel/src/net/`, `kernel/src/net/wifi/`, `kernel/src/net/wpa/`,
  `kernel/src/drivers/usb/mt7601u/`.
- **Not read for this section** (relied on only where marked [U]): `mld/rx.c`,
  `mld/d3.c`, `mld/link.c`, `mld/mlo.c`, `mld/iface.c`, `mld/notif.c`, `mld/agg.c`,
  `mld/power.c` bodies; `fw/img.c` (the `.ucode` parser — the one large unread reference
  for this section).

### 4.1 The decisive question: MLME is in the host, not the firmware

The dispatch asks whether the BE211's MLME is in firmware (we hand it a "connect
request") or in the host (our supplicant drives the frames). The raw source answers
unambiguously: **host-side**. Four independent lines of evidence:

1. **No association command exists in the firmware API.** Grepping every header under
   `fw/api/` for `AUTH`, `ASSOC`, `CONNECT`, `MLME`, `JOIN` finds no command that
   initiates or carries out authentication or association. Every "assoc" hit is a
   *state field the host pushes to the firmware after the fact*:
   `iwl_mac_client_data.is_assoc` / `.assoc_id` — "unique ID assigned by the AP during
   association" (`mac-cfg.h:284–311`, `MAC_CONTEXT_CONFIG_CLIENT_DATA_API_S_VER_2`);
   station-table flags `STA_FLG_CLASS_AUTH` / `STA_FLG_CLASS_ASSOC` (`sta.h:18–19`);
   `assoc_id` / `assoc_beacon_arrive_time` in the VIF/beacon configuration
   (`mac.h:153–174`). [S-negative across all of `fw/api/` + S-positive state fields]
2. **The driver's mac80211 op table has no association ops.** `iwl_mld_hw_ops`
   (`mld/mac80211.c:2920–2999`) implements `.tx`, `.start`, `.stop`, `.config`,
   `.hw_scan`, `.set_key`, `.sta_state`, `.mgd_prepare_tx`/`.mgd_complete_tx`, the
   channel-context ops, AMPDU ops, and the MLO link ops (`.can_activate_links`,
   `.change_vif_links`, `.change_sta_links`, :2969–2971) — there is no `.auth`/`.assoc`
   anywhere in the table. The driver is a data-path and offload engine; frame-level
   connection logic lives above it. [S]
3. **The management-TX hooks exist precisely because the host sends the frames.**
   `iwl_mld_mac80211_mgd_prepare_tx` (:1578) and `iwl_mld_mac_mgd_complete_tx` (:1600)
   wrap *association management-frame transmission* with a firmware **session
   protection** window. The completion handler's comment states that successful
   authentication is "the only case that requires to let the session protection go.
   We'll need it for the upcoming association", and it `WARN_ON`s when
   `info->subtype == IEEE80211_STYPE_ASSOC_REQ || IEEE80211_STYPE_REASSOC_REQ`
   succeeds without `vif->cfg.assoc` — i.e. the host builds and transmits ASSOC_REQ
   itself; the firmware only guarantees a protected window around it. [S]
4. **The session-protection command is a window request, not a connect request.**
   `SESSION_PROTECTION_CMD` (`mac-cfg.h:32–34`, value `0x5`, MAC_CONF group) is sent
   with `conf_id = SESSION_PROTECT_CONF_ASSOC` (`mld/session-protect.c:54–57, :79–80,
   :192, :210–212`); `time-event.h:433–447` describes it as "Start a session protection
   for association … association should complete within this first event". The
   firmware tracks the window and its expiry; the host drives the exchange. [S]

**Consequence for us:** the association rung reuses our existing architecture — our
in-kernel supplicant builds AUTH/ASSOC/EAPOL frames and the BE211 driver transports
them. There is no "connect offload" to integrate with, and none to work around.

### 4.2 What the firmware *does* offload

The same greps that prove MLME is host-side also map the offload surface our driver
must speak:

- **Scan is fully firmware-driven.** `SCAN_REQ_UMAC` is sent as
  `WIDE_ID(LONG_GROUP, SCAN_REQ_UMAC)` (`mld/scan.c:1559`; scheduled-scan variant
  :1751) with `iwl_scan_req_umac_v17`/`v18` request structs (:1212, :1240 — version
  selected from the negotiated API, §3.6); abort is `SCAN_ABORT_UMAC` (:1649); results
  arrive as `SCAN_COMPLETE_UMAC` notifications (:1715) and `MATCH_FOUND_NOTIFICATION`
  (`fw/api/commands.h` registry, §3). The host does not hop channels or transmit probe
  requests for scan. [S]
- **Crypto is firmware-offloaded.** Keys are installed with `SEC_KEY_CMD`
  (`WIDE_ID(DATA_PATH_GROUP, ...)`, `mld/key.c:193, :216, :418`; `SEC_KEY_CMD = 0x18`,
  `fw/api/datapath.h:90–92`, struct `iwl_sec_key_cmd` :698–742) carrying cipher flags
  `IWL_SEC_KEY_FLAG_CIPHER_CCMP` / `_GCMP` / `_TKIP` (`mld/key.c:22–36`) and
  `IWL_SEC_KEY_FLAG_ASSOC_ENC` for (Re)Assoc Req/Resp encryption (`datapath.h:679`).
  After key installation the data plane is encrypted/decrypted by firmware; the host
  never sees plaintext↔ciphertext transitions for data frames. [S]
- **The station table is host-pushed.** `iwl_mld_add_sta` (`mld/sta.c:815`),
  `iwl_mld_remove_sta` (:893), `iwl_remove_sta_cmd` (:654); registry entries
  `ADD_STA_KEY = 0x17`, `ADD_STA = 0x18`, `REMOVE_STA = 0x19`, `TX_CMD = 0x1c`
  (`fw/api/commands.h:131–150`). [S]
- **Beacons, power save, timing, TX scheduling** live in firmware: beacon/DTIM/
  listen-interval configuration (`mac.h:153–174`), uAPSD notes (`power.h:285–287`),
  PS-Poll AID duration handling (`tx.h:38`). Our first rungs implement none of this;
  the firmware handles beacon reception and PS internally once associated. [S for the
  configuration surface; U for internal behaviour we have not read]
- **Management frames TX on dedicated queues.** `iwl_mld_get_tx_queue_id`
  (`mld/tx.c:743–829`) routes mgmt frames per vif type/link (unbuffered MMPDU,
  deauth, disassoc go to the link's broadcast-STA queue, :771–774;
  `WARN_ON(!ieee80211_is_mgmt(fc))` guards at :794, :813, :816); queue sizing uses
  `IWL_MGMT_TID` / `IWL_MGMT_QUEUE_SIZE` (`mld/tx.c:200, :218`); rate info for mgmt
  and data comes from firmware ("For data and mgmt packets rate info comes from the
  fw", :688). [S]

### 4.3 What carries over from the MT7601U work, and what is new

Our Wi-Fi stack is already split into device-independent protocol layers and a
device-specific driver layer, and the split holds for the BE211.

**Carries over essentially unchanged** [S — directory listings + `mlme_logic.rs` header]:

- `kernel/src/net/wifi/mlme_logic.rs` — 802.11 management-frame build/parse plus the
  minimal STA MLME state machine (AUTH_OPEN = 0 :44, AUTH_SAE = 3 :46,
  STYPE_ASSOC_REQ :33, STYPE_AUTH :39, RSN element IDs, capability bits,
  `FCTL_PROTECTED` :28). Its header documents it as pure `no_std`, byte-faithful,
  verified against the v6.6 in-kernel `ieee80211.h` and host-oracle-tested against
  hand-laid frame fixtures. It builds exactly the frames the BE211 path needs.
- `kernel/src/net/wifi/sae_connect.rs` and `kernel/src/net/wpa/`
  (`eapol.rs`, `kdf.rs`, `ccmp.rs`, `sae.rs`, `sae_sm.rs`, `bip.rs`, `keywrap.rs`) —
  4-way handshake orchestration, PTK derivation, CCMP, the SAE state machine, BIP,
  key wrap. All device-independent.
- `kernel/src/net/dhcpv4.rs` — the in-kernel DHCPv4 client already used on the wired
  paths; rung 4 reuses it over the Wi-Fi interface. [S — listing]

**Changes shape, not substance:**

- *Scan*: on the MT7601U (SoftMAC) the driver hops channels and transmits probe
  requests; on the BE211 the host sends `SCAN_REQ_UMAC` and parses result
  notifications instead. The probe builders in `mlme_logic.rs` stay useful for
  off-channel/ROC TX but are off the first-rung scan path. [S both sides; U for the
  notification-parsing code we will write]
- *Crypto placement*: with firmware CCMP offload, `ccmp.rs` leaves the data path (the
  firmware encrypts); it remains as a host-side oracle/verification tool and for a
  non-offload fallback. SAE (ECC) and PTK derivation (KDF) stay host-side regardless.
  `bip.rs` may become unnecessary if we rely on firmware BIP key offload
  (`datapath.h:679`, `mld/key.c:30–36`) — a rung-3+ decision. [U — planning]

**Entirely new (no MT7601U analogue):**

- The PCIe host driver itself: transport (CSR/PRPH MMIO, context info, rings,
  interrupts, doorbells — §3), the command/notification layer (cmdhdr framing,
  per-group command IDs, notification waiters), firmware image placement (the `.ucode`
  is section- and TLV-based: up to 4 sections with DATA first, `fw/img.h:35–43`;
  TLV api/capa bitmaps and a command-version table, :58–64 — but the reference parser
  `fw/img.c` is **unread**, [U] making it the largest piece with no read reference
  yet), NVM/PNVM handling (§2), and the ALIVE/READY handshake (§3.2).
- The MT7601U driver directory (`kernel/src/drivers/usb/mt7601u/`: `upload_logic`,
  `regs`, `phy`, `initvals*`, `mcu_logic`, `wedge_logic`, etc. — [S — listing]) is all
  USB/SoftMAC-specific and does not carry over. The BE211 driver will be a sibling
  module under `kernel/src/drivers/` reusing `net/wifi` + `net/wpa` + `net/dhcpv4`.

### 4.4 The five rungs, in dependency order

Each rung: what gets built, its gate, what is host-testable without the Zenbook, and
the blind-run failure mode with its discriminator (full trap bank: §5).

**Rung 1 — firmware alive and answering.**
- *Build*: transport bring-up per §3 (context info with the DRAM image map, rings, the
  interrupt-ack discipline of §3.5), firmware load per §2, ALIVE wait, `ECHO_CMD`
  round-trip.
- *Gate*: the ALIVE notification carries `IWL_ALIVE_STATUS_OK` (`0xCAFE`;
  `fw/api/alive.h:34`, with `IWL_ALIVE_STATUS_ERR 0xDEAD` :33) and `is_valid` shows
  `ALIVE_RESP_UCODE_OK` and not `ALIVE_RESP_RFKILL` (:10–11); the ALIVE struct's
  `ucode_major/minor`, `ver_type`, `ver_subtype` (:49–60) feed the §3.6 version
  negotiation. **And** `ECHO_CMD` returns the bytes we sent — the ready-made byte
  oracle (§3.3, §7).
- *Host-testable*: command/notification framing, ring logic, image placement against
  fixtures (byte oracles). ALIVE timing itself needs hardware.
- *Failure mode + discriminator*: firmware never goes ALIVE → discriminate (a) image
  misplaced (verify DRAM-map section addresses against the ALIVE debug pointers /
  `iwl_lmac_debug_addrs`, `alive.h:49–60`), (b) transport wrong (check the RF_KILL /
  SW_ERR interrupt bits, §3.5 — note `CSR_INI_SET_MASK` excludes SCD and CT_KILL, so
  those causes need separate handling), (c) firmware API version mismatch with our
  command table (§3.6).

**Rung 2 — a scan that lists networks.**
- *Build*: `SCAN_REQ_UMAC` request construction (v17/v18 struct chosen by negotiated
  API version), notification waiters for `MATCH_FOUND_NOTIFICATION` /
  `SCAN_COMPLETE_UMAC`, result parsing into our scan-result type.
- *Gate*: scanning from the Zenbook lists a known AP's SSID/BSSID/RSSI.
- *Host-testable*: request-struct layout and result parsing against fixtures (exact
  field offsets come from the `fw/api/scan.h` headers, [S]); notification dispatch
  logic.
- *Failure mode + discriminator*: scan returns nothing → discriminate (a) malformed
  request (firmware NAKs with a cmdhdr status byte, §3.3), (b) regulatory channel mask
  rejects our channels (PNVM/regulatory load per §2 — a PNVM checksum failure
  notification discriminates), (c) RF not calibrated (same PNVM path).

**Rung 3 — WPA2 association, reusing our supplicant and crypto.**
- *Build*: TX_CMD path for mgmt frames (queue selection per §4.2, mgmt-queue sizing);
  AUTH/ASSOC frames from `mlme_logic.rs`; session protection around association
  (`SESSION_PROTECTION_CMD`, §4.1); ASSOC_RESP parsing; 4-way EAPOL via
  `net/wpa/eapol.rs` + `kdf.rs`; key install via `SEC_KEY_CMD`; `ADD_STA` state push;
  post-association state push (`iwl_mac_client_data.is_assoc/assoc_id`,
  `mac-cfg.h:284–311`); data TX/RX with firmware CCMP.
- *Gate*: association to a WPA2-PSK AP, EAPOL M1–M4 success, and an IP packet (ARP or
  ICMP) crossing the data path both ways.
- *Host-testable*: every frame builder/parser (the existing oracle fixtures), the
  `SEC_KEY_CMD` struct layout, TX_CMD descriptor construction — all against fixtures.
  The EAPOL exchange timing and firmware key acceptance need hardware.
- *Failure mode + discriminator*: 4-way timeout → discriminate (a) our PTK derivation
  wrong (compare the M2 MIC against a known-good capture; `mlme_logic.rs` is already
  host-oracle-tested), (b) key install rejected (NAK status on `SEC_KEY_CMD`),
  (c) association itself failed (ASSOC_RESP status code — parsed before crypto ever
  matters), (d) session protection not granted (mgmt frames dropped — check the
  `SESSION_PROTECTION_NOTIF` path, `mld/session-protect.c:151`).

**Rung 4 — a DHCP lease over the link.**
- *Build*: nothing new in the driver — attach `net/dhcpv4.rs` to the Wi-Fi interface
  through the existing interface abstraction; verify the EAPOL→data transition (after
  the 4-way, data frames carry the Protected bit — `FCTL_PROTECTED`,
  `mlme_logic.rs:28`).
- *Gate*: a DHCP lease (OFFER→REQUEST→ACK) and a usable default route on the Zenbook's
  Wi-Fi.
- *Host-testable*: the DHCP client is already proven on wired paths [SM — confirm
  against the net-stack docs before §7/§8].
- *Failure mode + discriminator*: lease fails → discriminate (a) data path down (TX_CMD
  completion notifications — RX/TX ring stalls), (b) firmware power-save dropping
  frames (disable PS for the first rungs; the listen/DTIM configuration surface is
  `mac.h:153–174`; [U] which exact knob), (c) the interface abstraction not passing
  Ethernet frames correctly.

**Rung 5 — WPA3.**
- *Build*: SAE commit/confirm via `sae.rs`/`sae_sm.rs` (host-side ECC), AUTH_SAE frames
  from `mlme_logic.rs` (:46), then the same 4-way with the SAE-derived PMK; optionally
  BIP/FMF mgmt protection (firmware key offload or host `bip.rs` — the §4.3 decision).
- *Gate*: association to a WPA3-SAE AP, 4-way success, IP traffic.
- *Host-testable*: the SAE state machine and frame builders (existing tests); everything
  else needs hardware.
- *Failure mode + discriminator*: SAE fails → discriminate (a) group/network parameters
  not parsed from the beacon/PROBE_RESP (element parsing — the `mlme_logic.rs` EID
  table), (b) our ECC wrong (known-answer tests against standard vectors —
  host-testable), (c) the AP requires PMF and we did not negotiate it (capability bits
  in ASSOC_RESP — `mlme_logic.rs` capability section).

### 4.5 Keeping the Wi-Fi 7 features off for the first rungs

- **Multi-link operation (MLO): do not implement it.** The Linux MLD stack shows
  single-link is the default path: with no active-links mask, `link_id = 0`
  (`mld/tx.c:734–737`), and the MLO-specific ops (`.can_activate_links`,
  `.change_vif_links`, `.change_sta_links`, `mld/mac80211.c:2969–2971`) plus the 37 KB
  `mld/mlo.c` are separable machinery we simply do not build. A single-link association
  — to a non-MLD AP, or to the primary link of an MLD AP — is within first-rung scope.
  [S for the default-link path and op separability; U for full single-link-with-MLD-AP
  behaviour, which we have not read]
- **320 MHz (UHB): keep UHB channels out of the channel plan.** In Linux,
  `uhb_supported` is a per-family RF-config flag (`cfg/rf-wh.c:17` for the BE211
  family; declared `iwl-config.h:417, :453`) that gates NVM band initialisation
  (`iwl-nvm-parse.c:367, :1461, :1528, :1762`) and the UATS feature (`mvm/fw.c:473–477`
  — UATS is skipped entirely when `!uhb_supported`). A from-scratch driver that
  enumerates only 2.4/5/6 GHz bands never touches UHB; the BE213's `BW_LIMITED`
  dev_info variant (§1.3) additionally shows bandwidth limiting is an established
  device-level mechanism if we ever need it. Our MLME capability/element construction
  should not advertise 160/320 MHz support in rungs 3–5 either — the first rungs are
  2.4/5 GHz only. [S for the gating mechanism; U for the channel-plan code we will
  write]

### 4.6 Honest depth assessment

The supplicant, MLME, crypto, and DHCP layers carry over — that is the expensive
protocol-correctness work, already done and oracle-tested for the MT7601U path. What is
new is the **entire host driver**: PCIe transport, firmware image placement (with the
one unread reference parser, `fw/img.c`, the riskiest piece), the command/notification
layer, and the five-rung bring-up. Rungs 1–2 are transport-and-offload work with no
protocol ambiguity; rung 3 is mostly integration of existing pieces plus firmware
key-install quirks (the classic "associates but the 4-way fails" class); rungs 4–5 are
small deltas on a proven data path. The dispatch's framing holds: this is a
firmware-driver project, not a protocol project — but the firmware-driver part is the
larger half. [U — planning judgement from the reads above]

---

## 5. Trap bank (the driver trap-mining rule)

Documented field traps for this device family, pre-seeded before any hardware run, each
with the discriminator a blind run would need (dispatch §5; CLAUDE.md trap-mining and
blind-hardware rules). Traps are gathered from the Linux `iwlwifi` source at the pinned
commit, its commit history (GitHub API, `torvalds/linux`, path-filtered listings for
`cfg/sc.c` — all 40 returned — and `mld/` — the 100 most recent, keyword-filtered), and
the negative BSD result of §3.7. Bug trackers were not searched directly; recent fix
commits stand in as the proxy [U gap]. OSDev was attempted and is **blocked**: both the
wiki search page and its MediaWiki API returned HTTP 403 on 2026-12-04, so no OSDev
material is included [S for the 403 observation; U gap for the source itself].

*Read for this section:* `cfg/sc.c` (whole); `mld/fw.c` (:105–264), `mld/iface.c`
(:778–867), `mld/coex.c` (:1–28), `mld/d3.c` (:1606, :1629–1650, :1690–1702),
`mld/tx.c` (:734–737, :1317–1318), `mld/tlc.c` (:497–518), `mld/mac80211.c`
(:1510–1521, :1541–1552, :1925, :2920–2999 from §4); `pcie/rx.c` (:1952–1993),
`pcie/trans-gen2.c` (:345, :398–472, :487–560), `pcie/tx.c` (:1005–1034),
`pcie/trans.c` (:1009–1059), `pcie/internal.h` (:1109–1132), `pcie/drv.c`
(:1291–1308), `pcie/tx-gen2.c` (:18–77); `dvm/mac80211.c` (:104–120), `dvm/main.c`
(:801–809), `dvm/tx.c` (:336–338, :1294–1321), `dvm/rxon.c` (:1395–1406),
`dvm/ucode.c` (:288–320 from §4); `iwl-nvm-parse.c` (:393–399, :1113–1117,
:1417–1437); `iwl-prph.h` (:371–385); `iwl-config.h` (:87, :417, :453). Grep-hit only
(context unread — claims are limited to the matched line): `ctxt-info-v2.h`, `uefi.c`,
`uefi.h`, `dump.c`, `devinfo.c`, `fw.c`, `debug.h`, `dhc.h`, `nvm-reg.h`, `power.h`,
`cfg/22000.c`, `cfg/ax210.c`, `cfg/9000.c`, `cfg/7000.c`, `cfg/bz.c`. Not read:
`fw/img.c`, `mvm/` bodies, full `dvm/` files, full `pcie/trans.c` (4386 lines), full
`iwl-nvm-parse.c`, full `iwl-drv.c`.

Stack applicability key (see §2.5 for the tree layout): **mld** = the MLO-capable stack
the BE211 uses; **pcie** = the shared transport; **dvm/mvm** = legacy generations —
traps read there are historical or pattern-level unless noted.

### 5.A Firmware load and ALIVE timing

**A1. ALIVE is a notification delivered on the RX path, with a 2-second budget.**
`MLD_ALIVE_TIMEOUT (2 * HZ)` and `MLD_INIT_COMPLETE_TIMEOUT (2 * HZ)` — [S
`mld/fw.c:202–203`]; the wait is a notification wait around `iwl_trans_start_fw` — [S
`mld/fw.c:234–264`]; and "Alive notification via Rx interrupt will do the real work" —
[S `pcie/rx.c:2005`, `:2426`]. Legacy `dvm` used a 1-second timeout (`UCODE_ALIVE_TIMEOUT
HZ` — [S `dvm/ucode.c:288`]). *Stack:* mld + pcie (ours). *Trap:* treating ALIVE as a
pure register/doorbell wait; if the RX interrupt path is broken, ALIVE times out even
though firmware came up. *Discriminator:* on ALIVE timeout read the SecBoot status
registers Linux prints — `UMAG_SB_CPU_1_STATUS` / `UMAG_SB_CPU_2_STATUS`,
`WFPM_LMAC1_PD_NOTIFICATION`, `HPM_SECONDARY_DEVICE_STATE`, OTP `WFPM_MAC_OTP_CFG7_ADDR`
/ `_DATA` — [S `mld/fw.c:211–225`]. Non-zero CPU1/2 status: firmware itself failed to
boot. All quiet: the host RX/interrupt path is the suspect, not the silicon.

**A2. The ALIVE notification is versioned, size-checked, and carries the SKU ID and
error-table pointers.** Version 7 vs 8 dispatch with size validation and rejection on
mismatch — [S `mld/fw.c:130–142`]; `sku_id[3]` copied with a `BUILD_BUG_ON` size check —
[S `mld/fw.c:106–109`, `:153–161`]; LMAC1/LMAC2 error-event tables — [S
`mld/fw.c:163–169`]; the UMAC error-table address is masked with
`& ~FW_ADDR_CACHE_CONTROL` before use — [S `mld/fw.c:171–172`]; validity is
`status == IWL_ALIVE_STATUS_OK` — [S `mld/fw.c:176`]. *Stack:* mld (ours). *Trap:*
using the error-table pointer raw — it carries a cache-control bit that must be masked;
or accepting a version-7 notification with version-8 layout. *Discriminator:* ALIVE
received but rejected → check `status` first, then version/size; a bogus error-table
address → mask the cache-control bits before dereferencing.

**A3. The IML spin timeout is deliberately non-fatal.** The boot spin polls
`CSR_LTR_LAST_MSG` to "keep the CPU and device busy" — [S
`pcie/trans-gen2.c:488–490`] — and the code states: "We don't fail here even if we timed
out - maybe we get lucky and the interrupt comes in later (and we get alive from
firmware) and then we're all happy - but if not we'll fail on alive timeout or get some
other error out" — [S `pcie/trans-gen2.c:497–501`]. *Stack:* pcie (shared). *Trap:*
aborting the boot on an IML spin timeout. *Discriminator:* IML spin timeout alone is not
a failure signal; the authoritative verdict is the subsequent ALIVE wait (A1). A blind
run must carry through to ALIVE before declaring the boot dead.

**A4. Stale rfkill/CMD_BLOCKED handshake bits must be cleared before start.**
"make sure rfkill handshake bits are cleared": `CSR_UCODE_DRV_GP1_CLR` is written with
`CSR_UCODE_SW_BIT_RFKILL` and `CSR_UCODE_DRV_GP1_BIT_CMD_BLOCKED` — [S
`pcie/trans-gen2.c:552–555`]. *Stack:* pcie (shared). *Trap:* leftovers from a previous
session (or a crashed driver) blocking the new boot. *Discriminator:* start hangs or
firmware never sees commands → read `CSR_UCODE_DRV_GP1` before clearing; a set
SW_BIT_RFKILL or CMD_BLOCKED bit explains it.

**A5. AMT can own the device; card preparation then fails.** "This may fail if AMT took
ownership of the device": `iwl_pcie_prepare_card_hw` failure logs "Exit HW not ready" and
returns `-EIO` — [S `pcie/trans-gen2.c:516–521`]. *Stack:* pcie (shared). *Trap:*
debugging silicon when platform management technology holds the CNV. *Discriminator:*
HW-not-ready at boot on a machine whose BIOS enables AMT/ME Wi-Fi ownership → check
platform AMT state first. [U] whether this Zenbook's BIOS exposes AMT for the CNV — not
checked.

**A6. Stop/start race: never start firmware after `stop_device`.** "Someone called
stop_device, don't try to start_fw" — the `trans_pcie->is_down` check — [S
`pcie/trans-gen2.c:544–550`]. *Stack:* pcie (shared). *Discriminator:* a start that fails
immediately after a reset/recovery sequence → check the down flag, not the hardware.

**A7. The cfg firmware prefixes are not the loaded file names.** `cfg/sc.c` still
declares `iwlwifi-sc-a0-wh-a0` and `iwlwifi-sc2-a0-wh-a0` prefixes — [S
`cfg/sc.c:20`, `:22`] — but the driver rejects WH A-step RF outright ("WH A step is not
supported" — [S `iwl-drv.c:342–346`, §1.4]) and the files that actually ship are the
`wh-b0`/`wh-c0` names (§1.4, linux-firmware). Commit history confirms a scheme change:
`5f708ccc "wifi: iwlwifi: add a new FW file numbering scheme"` (cfg/sc.c path history,
GitHub API). *Stack:* naming trap, any stack. *Discriminator:* firmware-file-not-found at
load → enumerate the actual directory names (`…-wh-b0-c109` class), never the cfg table.

### 5.B The "NIC not ready" class

**B1. An all-ones register read means hardware gone.** `inta == 0xFFFFFFFF` → "HARDWARE
GONE??" — [S `pcie/rx.c:1954`]. *Stack:* pcie (shared). *Discriminator:* any register
read returning `0xFFFFFFFF` on this bus → the device is off the bus (power, reset, or
link down); stop reading and escalate, do not spin retrying.

**B2. Host commands are gated on a dead-transport status; FW state is never cleaned up
on a dead device.** `STATUS_TRANS_DEAD` → `-ENODEV` before any host command — [S
`pcie/tx.c:1009–1011`]. D3 resume failure: "Avoid sending commands if the FW is dead" →
`iwl_trans_notify_fw_error` instead of commands — [S `mld/d3.c:1637–1643`]. D3 suspend
failure: "We are going to stop the FW. Avoid sending commands in that flow" — [S
`mld/d3.c:1691–1696`]. Commit `1c031ac5 "wifi: iwlwifi: mld: Do not cleanup FW state
when the device is dead"` (mld/ history, GitHub API). *Stack:* mld + pcie (ours).
*Discriminator:* command timeouts during recovery → check the dead/status bits before
sending anything; a recovery path that touches FW state on a dead device is itself a bug
class with a recorded fix.

**B3. RFKILL is an inverted CSR bit read, with a debug override and a lock discipline.**
`iwl_is_rfkill_set`: `debug_rfkill == 1` forces true; otherwise the result is
`!(CSR_GP_CNTRL & CSR_GP_CNTRL_REG_FLAG_HW_RF_KILL_SW)` — note the inversion, the flag
set means *not* killed — [S `pcie/internal.h:1116–1127`]. `iwl_pcie_check_hw_rf_kill`
edge-detects `STATUS_RFKILL_OPMODE` and reports transitions — [S `pcie/trans.c:1009–1031`];
it runs at boot after interrupts are enabled, returning `-ERFKILL` when the platform
switch is set and `run_in_rfkill` is false — [S `pcie/trans-gen2.c:537–542`]. Enabling
the rfkill interrupt "must be locked to avoid processing a possible rfkill interrupt
while in iwl_pcie_check_hw_rf_kill()" — [S `pcie/drv.c:1297–1305`]. On SC the APMG-register
RFKILL read is skipped entirely (gated by `!apmg_not_supported` — [S
`pcie/rx.c:1694–1698`]), so the CSR read is the path. *Stack:* pcie (shared) + mld.
*Discriminator:* `-ERFKILL` at boot → read `CSR_GP_CNTRL` bit `HW_RF_KILL_SW`; also check
for a stale rfkill handshake bit (A4) before believing the platform switch.

**B4. The interrupt-cause table is the contract for causes that must be acknowledged.**
The common causes list: FH level — `D2S_CH0`, `D2S_CH1`, `S2D`, `FH_ERR`; HW level —
`ALIVE`, `WAKEUP`, `RESET_DONE`, `TOP_FATAL_ERR`, `CT_KILL` (thermal), `RF_KILL` — [S
`pcie/trans.c:1049–1059`]. *Stack:* pcie (shared). *Discriminator:* an unhandled cause
storms (D2); a blind run should enumerate this table and verify each cause is read and
acknowledged, including the FH-level ones that do not appear in the HW mask.

### 5.C Power and reset ordering

**C1. SC has no APMG: do not copy the APMG power sequence.**
`apmg_not_supported = true` — [S `cfg/sc.c:30`]. Consequences in source: the
`apmg_wake_up_wa` flag is set only for 7000-family parts [S-grep `cfg/7000.c:59`], and
the wake path is a no-op when unset — [S `pcie/tx.c:1013–1014`]; the
`cmd_hold_nic_awake` machinery exists only for `apmg_wake_up_wa` families — [S
`pcie/tx.c:1016–1033`, `pcie/internal.h:427`, `:550` grep]; APMG-register RFKILL reads
are skipped (B3); VAUX/VMAIN power-source handling is gated [S-grep `pcie/trans.c:187–197`].
*Stack:* pcie (shared), SC-specific effect. *Trap:* on APMG families the NIC must be
woken before every host command "to make sure that the firmware will see the host
command" [S `pcie/tx.c:1016–1021`]; SC has a different power model (PCIe L1 + LTR, C2)
and this machinery is absent — copying it imports dead code and false diagnoses.
*Discriminator:* a host command invisible to firmware on SC → do not debug APMG; check
L1 entry/LTR state and the GP1 handshake bits (A4) instead.

**C2. SC's power-timing knobs are family-specific, and the LTR boot workaround is not
one of them for SC.** `pcie_l1_allowed = true` — [S `cfg/sc.c:29`];
`ltr_delay = IWL_CFG_TRANS_LTR_DELAY_2500US` — [S `cfg/sc.c:81`]; `xtal_latency = 12000`
and `low_latency_xtal = true` — [S `cfg/sc.c:79–80`]; `integrated = true` — [S
`cfg/sc.c:77`]. The ~250 µs LTR boot workaround ("To workaround hardware latency issues
during the boot process, initialize the LTR to ~250 usec. Firmware initializes this again
later") is applied only to AX210/22000-class parts — [S `pcie/trans-gen2.c:417–443`].
`xtal_latency` varies per family and variant: 22000 carries 500/1820/12000 — [S-grep
`cfg/22000.c:74`, `:84`, `:94`]; ax210 500 — [S-grep `cfg/ax210.c:85`, `:96`]; 9000
650/2820/670 — [S-grep `cfg/9000.c:79`, `:87`, `:95`]. *Stack:* cfg + pcie. *Trap:*
copying another family's LTR/xtal timings, or applying the non-integrated AX210
workaround to an integrated CNV part. *Discriminator:* timing-dependent boot or L1-exit
failures → compare the family's `ltr_delay`/`xtal_latency` against whatever was copied;
SC's 12000 / 2500 µs are the largest values seen in this tree.

**C3. The watchdog budget on SC is the long one.** `wd_timeout = IWL_LONG_WD_TIMEOUT`
— [S `cfg/sc.c:27`] — defined as `10000` — [S `iwl-config.h:87`]. *Stack:* cfg.
*Discriminator:* firmware self-recovery windows on SC are ~10 s; a blind run's
command/recovery timeouts must not be shorter than the family's watchdog budget, or the
driver will declare dead a device that is still recovering.

**C4. D3 suspend/resume ordering traps.** Resume: the notification wait is registered
*before* `iwl_trans_d3_resume`, failure routes to `notify_fw_error` (not commands), and
the d3 notification is awaited with `IWL_MLD_D3_NOTIF_TIMEOUT (HZ / 3)` ≈ 333 ms — [S
`mld/d3.c:1629–1648`, `:1606`]. Suspend: on success, async notifications are cancelled —
"Async notification might send hcmds, which is not allowed in suspend" — and
`fw_status.in_d3` is set — [S `mld/d3.c:1696–1700`]. Resume-data traps (grep-hit only,
context unread): resume data carries gtk/igtk/bigtk from FW — [S-grep `mld/d3.c:123–125`];
"v5 format - validate before conversion" — [S-grep `mld/d3.c:709`]; SSIDs inverted in
scan results — [S-grep `mld/d3.c:1444`]; suspend if FW sent frames — [S-grep
`mld/d3.c:1359`]. *Stack:* mld (ours). *Discriminator:* D3 resume failure → was the d3
notification received within ~333 ms? was the resume-data version validated before
conversion? were async notifications cancelled before suspend? Each is a distinct cause.

**C5. The boot interrupt dance is an ordered sequence, not a list.** In `start_fw`
[S `pcie/trans-gen2.c:523–560`]: enable the rfkill interrupt → write `CSR_INT =
0xFFFFFFFF` (clear all) → disable interrupts, because the rfkill handler "may very well
be running" → `iwl_pcie_synchronize_irqs` → check hw rfkill → check `is_down` → clear the
GP1 handshake bits (A4) → clear `CSR_INT` **again** → enable host interrupts →
`nic_init`. *Stack:* pcie (shared). *Discriminator:* an interrupt storm or a missed cause
during boot → verify the driver followed this exact order, especially the two `CSR_INT`
clears and the synchronize step between enabling and disabling.

### 5.D Interrupt discipline

**D1. `CSR_INT` is an OR of FH and HW status bits.** "some bits of CSR_INT are the OR of
bits of CSR_FH_INT_STATUS" — [S `pcie/rx.c:1964–1966`]. *Stack:* pcie (shared).
*Discriminator:* a cause appears in `CSR_INT` but not in the HW mask registers → check
the FH-level status before concluding a spurious interrupt.

**D2. Hardware bug in the interrupt mask: masked causes can fire; the workaround ACKs
everything.** Two recorded bugs: e.g. `CSR_INT_BIT_SCD` can fire even when disabled in
`CSR_INT_MASK`, and an ICT-handling bug can cause unmasked interrupts not to be detected;
the workaround writes `CSR_INT = inta | ~inta_mask` — acknowledge every possible
interrupt, masked or not — [S `pcie/rx.c:1967–1975`]. *Stack:* pcie (shared). *Trap:*
"fixing" the mask programming instead of ACKing; or chasing a storm as a driver bug.
*Discriminator:* an interrupt storm from a cause the mask should block → this is the
recorded hardware bug; ACK the full inverse mask and move on.

**D3. HW_ERR handling order: disable interrupts first.** On `CSR_INT_BIT_HW_ERR`,
interrupts are disabled *before* the error is handled — [S `pcie/rx.c:1984–1991`].
*Stack:* pcie (shared). *Discriminator:* errors escalating or state corrupting during
HW_ERR handling → interrupts were not quiesced first; the order is part of the fix.

**D4. The cause table includes fatal and thermal causes.** `TOP_FATAL_ERR` and `CT_KILL`
(critical-temperature kill) are in the common list — [S `pcie/trans.c:1057–1058`].
*Stack:* pcie (shared). *Discriminator:* `CT_KILL` → thermal event, not a driver bug;
`TOP_FATAL_ERR` → full reset required, no in-place recovery. [U] whether CT_KILL is
wired on this specific module — not checked.

### 5.E TX-path hardware bugs

**E1. FH hardware bug: transmit blocks crossing the 4 GB boundary.**
`iwl_txq_crosses_4g_boundary` — [S `pcie/tx-gen2.c:73`]; a workaround page is allocated,
DMA-mapped, and chained — [S `pcie/tx-gen2.c:18–51`]; `iwl_txq_gen2_set_tb_with_wa`
applies "FH HW bug workaround if necessary" — [S `pcie/tx-gen2.c:53–77`]. *Stack:* pcie
(ours — the BE211 uses the gen2 transport, §3). *Discriminator:* TX hangs or corrupted
frames only with large buffers or high-memory addresses → check the 4 GB boundary
condition; the workaround is address-dependent, not queue-dependent.

**E2. Aggregation limits can crash some APs.** `max_tx_aggregation_subframes =
LINK_QUAL_AGG_FRAME_LIMIT_DEF` is commented out: "Including the following line will crash
some AP's" — [S `dvm/mac80211.c:104–109`]. *Stack:* legacy dvm — pattern-level, but the
AP side tolerating only some aggregation configurations is a current-class risk.
*Discriminator:* association succeeds but throughput collapses or the AP deauthenticates
under load → lower the advertised aggregation limit and retest; never assume the
firmware default is safe against every AP.

**E3. Firmware queue-mapping bug in the block-ack response (tolerated uCode bug).**
When `scd_flow != agg->txq_id`: "FIXME: this is a uCode bug which need to be addressed,
log the information and return for now. Since it is can possibly happen very often and in
order not to fill the syslog, don't use IWL_ERR or IWL_WARN" — [S `dvm/tx.c:1302–1314`].
*Stack:* legacy dvm; pattern-level. *Discriminator:* block-ack handling seeing a
queue-ID mismatch → tolerate and log at debug level; this is a known firmware bug class,
not host-side corruption. [U] whether the same bug persists in SC-era firmware — not read.

**E4. Management-TX failure triggers an antenna toggle.** `iwl_mld_toggle_tx_ant` is
called on mgmt TX failure — [S `mld/tx.c:1317–1318`]. *Stack:* mld (ours). *Discriminator:*
management frames fail while data works → suspect antenna/path selection; the driver's
own recovery is an antenna toggle, so a blind run should observe both paths before
concluding a firmware fault.

**E5. 11w/MFP is unsafe with software crypto.** MFP is enabled only if firmware
advertises it *and* software crypto is disabled: "firmware will interpret some mgmt
packets, so enabling it with software crypto isn't safe" — [S
`dvm/mac80211.c:115–120`]. *Stack:* legacy dvm; directly relevant to the §4.3
supplicant/crypto decision. *Discriminator:* a PMF-protected network fails to associate →
check (a) the firmware capability advertisement and (b) whether key handling is host-side;
the combination of firmware mgmt interpretation with host crypto is the known-unsafe one.

### 5.F Bluetooth coexistence on the same module

**F1. In mld, coexistence is firmware-managed with a host profile command.**
`iwl_bt_coex_cmd` sends mode `BT_COEX_NW` with
`enabled_modules = BT_COEX_MPLUT_ENABLED | BT_COEX_HIGH_BAND_RET` — [S `mld/coex.c:6–24`];
`iwl_mld_handle_bt_coex_notif` handles firmware coexistence notifications — [S
`mld/coex.c:24–28`]. *Stack:* mld (ours). *Discriminator:* BT audio degrades under Wi-Fi
load → verify the coex profile command was sent and notifications are being handled; if
firmware manages coexistence, host-side BT scheduling is not the fix.

**F2. Legacy trick: kick the firmware's BT state machine.** The iwlagn-era workaround
sends `IWL_BT_COEX_ENV_OPEN` then `IWL_BT_COEX_ENV_CLOSE` with
`BT_COEX_PRIO_TBL_EVT_INIT_CALIB2` to force the uCode BT state machine to change — [S
`dvm/main.c:801–809`] (marked FIXME in source). *Stack:* legacy dvm — historical,
pattern-level. *Discriminator:* (pattern) coexistence stuck at a bad profile → a
state-machine reset command may unstick it; do not copy the exact legacy sequence.

**F3. Same-module topology.** The BE211's Bluetooth is a separate PCI function
(`8086:E376`, 00:14.7 — §1): Wi-Fi and BT share the module and antenna path, so
coexistence handling is not optional even though BT is a different function. [SM §1; U]
the BT transport details for this module are not read.

### 5.G Regulatory and SAR

**G1. Indonesia SKU: a wrong OTP reg domain makes firmware sysassert.** The OTP reg
domain erroneously allows wide channels in 5 GHz and "firmware throws a sysassert"; the
SKU is bits 1–4 of the subsystem ID (5 or 9); the NVM hw section is big-endian — [S
`iwl-nvm-parse.c:1417–1437`] (a 7000-family workaround, but the class — OTP/reg-domain
mismatch crashing firmware — is family-independent). *Stack:* NVM parse (pattern-level
for us). *Discriminator:* firmware crash right after regulatory/NVM init on a specific
subsystem ID → check SKU-bits workaround tables; and verify endianness of the hw NVM
section before parsing — a classic misread.

**G2. `NO_WIDE_IN_5GHZ` strips wide-channel flags.** `IWL_NVM_SBANDS_FLAGS_NO_WIDE_IN_5GHZ`
strips 40/80/160 MHz flags in 5 GHz — [S `iwl-nvm-parse.c:393–399`]. *Stack:* NVM parse
(pattern-level). *Discriminator:* 5 GHz shows only 20 MHz channels → check this NVM band
flag before blaming the AP or the radio.

**G3. Band-dependent capability bits copied across bands.** "NAN HE capabilities copied
from 2.4GHz have band-dependent bits" — [S `iwl-nvm-parse.c:1113–1117`] (FIXME in
source). *Stack:* NVM parse (pattern-level). *Discriminator:* odd capability
advertisements on one band → audit band-dependent bits in the parsed NVM.

**G4. CCA 40 MHz workaround: an AP width change forces a disconnect.** When a 2.4 GHz AP
drops from 40 MHz, the driver strips the HT `IEEE80211_HT_CAP_SUP_WIDTH_20_40` and HE
`CHANNEL_WIDTH_SET_40MHZ_IN_2G` capability bits and calls `ieee80211_disconnect` — [S
`mld/iface.c:778–822`]; the state machine is `CCA_40_MHZ_WA_NONE/RECONNECT/RESET` — [S
`mld/iface.h:135–137`, `:175`, `:288`], reset from the mac80211 path — [S
`mld/mac80211.c:1925`]; an MVM twin exists — [S-grep `mvm/mac80211.c:3528+`]. *Stack:*
mld (ours). *Trap:* treating the resulting disconnect as a fault. *Discriminator:* a
2.4 GHz connection drops exactly when the AP changes channel width → this workaround
class; in Linux the disconnect is expected WA-driven behavior.

**G5. SAR/TAS limits come from BIOS/NVM/firmware, not the host.** Grep-hit only
(context unread): per-lmac `sar_limit` and `TAS_DISABLED_DUE_TO_SAR_6DBM` — [S-grep
`debug.h`]; `sar_limit_ant_a`/`sar_limit_ant_b` — [S-grep `dhc.h`];
`SAR_OFFSET_MAPPING_TABLE_CMD 0x4` — [S-grep `nvm-reg.h`];
`IWL_TX_POWER_MODE_SET_SAR_TIMER` plus BIOS values — [S-grep `power.h`]. *Stack:*
pattern-level. *Discriminator:* TX power capped below the module's rating → SAR/TAS
state; query the firmware's power-mode/SAR tables rather than overriding host-side.

**G6. The regulatory command API is versioned.** Commit `974cbad4 "wifi: iwlwifi:
regulatory: add LARI_CONFIG_CHANGE command v14 support"` and `ac8227e3 "wifi: iwlwifi:
mld: add debug log after AP type command"` (mld/ history, GitHub API). *Stack:* mld +
command layer. *Discriminator:* a regulatory command rejected → check the command version
against the firmware API version negotiated at ALIVE (§3); regulatory commands gain
versions and AP types over time.

### 5.H CNVi-specific traps

**H1. The CNVi aux-chip register carries the product identity.** `CNVI_AUX_MISC_CHIP`
0xA200B0 holds the MAC_STEP bits and PROD_TYPE (GL 0x910 / BZ_U 0x930 / BZ_I 0x900 /
BZ_W 0x901) — [S `iwl-prph.h:371–377`]; `hw_cnv_id` and the BZ MAC step are read from it
— [S-grep `pcie/trans.c:4042–4054`]. *Stack:* pcie/CNVi (ours). *Discriminator:*
family/step misdetection → read 0xA200B0 first; PROD_TYPE distinguishes U/I/W variants
that share a PCI ID.

**H2. SC reads a step-flow register after ALIVE.** For family ≥ BZ, `trans->step_urm` is
read from `CNVI_PMU_STEP_FLOW_SC` (family ≥ SC) or `_BZ`, plus the `FORCE_URM` bit — [S
`pcie/trans-gen2.c:408–414`]. *Stack:* pcie/CNVi (ours). *Discriminator:* URM-flow
issues on SC → check `CNVI_PMU_STEP_FLOW_SC`; the register choice is family-gated (SC vs
BZ), so a copied BZ flow reads the wrong register.

**H3. CNVi mailbox and sequence registers.** `CNVI_MBOX_C` 0xA3400C — version read at
boot — [S-grep `pcie/trans-gen2.c:345`]; `CNVI_SCU_SEQ_DATA_DW9` 0xA27488 — [S-grep
`iwl-prph.h:382`, printed in the FW dump — S-grep `fw.c:340–341`];
`CNVI_SCU_REG_FOR_ECO_1` 0xA26EF8 with WIAMT_KNOWN/PRESENT — [S-grep
`iwl-prph.h:384–385`], ECO check — [S-grep `pcie/trans.c:4167–4170`]. *Stack:*
pcie/CNVi (ours). *Discriminator:* boot failure on a CNV platform → dump these three
registers; a WIAMT "known" flag indicates a silicon-ECO condition the driver must honor.

**H4. CNVi channel lengths and equivalence.** `cnvi_to_cnvr` / `cnvr_to_cnvi` channel
lengths — [S-grep `ctxt-info-v2.h:181–182`]; `cnvi_eq_channel` equivalence check —
[S-grep `uefi.c:420`, `uefi.h:77`]. *Stack:* pcie/CNVi (ours). *Discriminator:* context
or channel misalignment between host and CNVi → verify the channel-length constants
before debugging the ring logic.

**H5. Pre-CNVI debug assumptions are traps on CNVi.** "check below only works for old
(pre-CNVI) devices" — [S-grep `devinfo.c:279`]; the FSEQ dump order includes CNVI IDs
(`FSEQ_CNVIO_INIT_VERSION`, `FSEQ_CNVI_ID`, `CNVI_AUX_MISC_CHIP`,
`FSEQ_PREV_CNVIO_INIT_VERSION`) — [S-grep `dump.c:340–350`]. *Stack:* debug/dump
(pattern-level). *Discriminator:* a debug register read returns garbage on this module →
check whether the register is pre-CNVI-only before concluding corruption.

**H6. SC is integrated: non-integrated workarounds do not apply.** `integrated = true` —
[S `cfg/sc.c:77`]; the LTR boot workaround is gated on AX210/22000-class non-integrated
parts (C2). *Stack:* cfg. *Discriminator:* copying a workaround table from another
family → check the `integrated` flag and the gating condition first.

### 5.I Scan and lifecycle races

**I1. Scan stop/cancel after driver self-stop must be a no-op.** `cancel_hw_scan` and
`sched_scan_stop` may arrive after the driver already stopped the scan; the code "simply
return[s] if the scan is not running" — [S `mld/mac80211.c:1510–1521`, `:1541–1552`]
(two recorded race sites). *Stack:* mld (ours). *Discriminator:* a scan-stop error when
no scan is running → check scan-running state first; this is a documented race, not a
fault.

**I2. Error-recovery buffers can be missing or leak.** Commits `d9504926 "wifi: iwlwifi:
mld: avoid leaking error recovery buffer"` and `c5dda123 "wifi: iwlwifi: mld: log error
when missing a recovery buffer"` (mld/ history, GitHub API). *Stack:* mld (ours).
*Discriminator:* an incomplete error dump after a firmware error → the recovery-buffer
path failed; log it and do not assume the dump is complete.

**I3. Notification parsing is a live fix site: validation fallbacks and boundary checks.**
Commits `c5aeb114 "fix read in wake packet notification handler"`, `405ff50b "fix
validation fallback in iwl_mld_notif_is_valid"`, `402620cd "fix an off-by-1 boundary
check"` (mld/ history, GitHub API). *Stack:* mld (ours). *Discriminator:* a notification
mishandled → validate version, size, and the fallback path; these bug classes are still
being fixed in current code, so a from-scratch parser should assume the first
implementation will have them and instrument accordingly.

### 5.J Naming and structural traps (cross-reference §2.5)

**J1. Three driver generations live in one tree.** `dvm/` (iwlagn-era legacy), `mvm/`
(older MVM), `mld/` (current, MLO-capable — the BE211's stack); `pcie/` is the shared
transport. Traps read from `dvm/` or `mvm/` are historical or pattern-level unless marked
shared (E2, E3, F2, E5 are examples). [S tree layout; §2.5 detail.]

**J2. cfg prefixes vs loaded names.** See A7 — the cfg table and the filesystem disagree
by design after the numbering-scheme change.

**J3. Core-version support ranges move; old firmware files get rejected.** Commits
`719d11f5 "stop supporting core101"`, `982b8a36 "stop supporting cores 97 to 100"`,
`5d94c61c "remove SC2F firmware support"`, `f4cc1930 "bump maximum core version for
BZ/SC/DR to 109"` (cfg/sc.c history, GitHub API). SC's range is min API 102 / max 109 —
[S `cfg/sc.c:13–16`]. *Discriminator:* an old firmware file is rejected → check the
supported core range, not the file's existence; pinning a firmware version (the AMD-model
rule, §2) must pin inside the supported range.

**J4. No BSD source covers this device.** `iwx` does not support SC/BE211 (§3.7), so the
trap bank for this family is Linux-only; there is no second-vendor cross-check available
for SC-era traps. [SM §3.7.]

---

## 6. Containment (I-14)

*Read for this section: `CLAUDE.md:785–823` (I-14 in full, incl. the 2026-12-04 no-IOMMU ruling at :809); `kernel/src/drivers/dma_arena.rs` (all 207 lines); `kernel/src/drivers/iommu/mod.rs:1–120, 515–600` (header, public API, `enabled`/`fence_source_id`/`fence_connectivity` bodies) and the caps at `:60, :63`; `kernel/src/drivers/pci.rs:74–107` (`IommuClass`); `kernel/src/drivers/net/rtl8125.rs` (fence plumbing at :53, :144, :381–405, :1035–1043, :1068, :1364); `kernel/src/test_harness.rs:871, 1082, 17596` (fence test scenarios); iwlwifi @ `c3500c5`: `pcie/ctxt-info.c:13–160`, `pcie/ctxt-info-v2.c:120–270`, `pcie/tx.c:54–75, 740–790`, `pcie/rx.c:355–390, 655–775`, `pcie/trans.c:1934–1945, 3660–3700, 3770–3800, 3860–3890, 4290–4310`, `pcie/internal.h:85–135, 270–290, 660–690, 745–760`, `pcie/tx-gen2.c:73–88` (grep-verified), `iwl-fh.h:559–600, 707`, `iwl-config.h:20–42, 380–382`, `iwl-trans.h:278, 1164–1175`, `cfg/sc.c`, `cfg/rf-wh.c:18`, `fw/api/txq.h:85–95`, `fw/api/ctxt-info-v2.h:165–245`, `mld/mld.c:376`. Not read: `iommu/vtd_logic.rs` and `vtd_regs.rs` bodies, `dma_arena_logic.rs`, the full `rtl8125.rs`, `iwl_amsdu_size_to_rxb_size()` body, the `iwl_tfh_tb` definition, the full `iwl_context_info_v2` field layout.*

### 6.1 The invariant and the three vectors

I-14 (`CLAUDE.md:786–807`, detailed in `docs/complexity-governance.md`): a driver fault — interrupt storm, firmware crash, errant DMA — must not mutate or stall the AI-governance invariants I-1…I-13. Three vectors, each with a guard:

**(a) Lock isolation.** The driver's IRQ/ISR path acquires no AI-governance lock — `INFLIGHT`/`RECENCY`/`ARENA`/the reservation/`TABLE` (`CLAUDE.md:796–798`); the rule is grep-checkable and runtime-asserted. Design for this driver: the MSI-X ISR does bounded work and hands events off lock-free to the Wi-Fi daemon; ring processing and commands live on the daemon side. The fence gate itself is ISR-safe by construction — bounds live in atomics and fail CLOSED (`ArenaUnset`), never open (`dma_arena.rs:17, 142–158`) — but the span table takes one leaf `SwitchMutex`, never held across another acquisition or park (`dma_arena.rs:54, 163–201`), so every arena allocation happens at init/probe time, never in an ISR. Precedent already in tree: the VT-d fault path acquires no governance lock, touching only its own MMIO and local atomics (`iommu/mod.rs:13–18`). *Discriminator:* grep the ISR path for the five lock names (zero hits required) plus a runtime assertion at vector registration; a storm test asserting governance counters do not move while the ISR is saturated.

**(b) Liveness degradation.** If the driver can monopolize a CPU, the residency daemon degrades to P4b's synchronous direct-reclaim backstop (the I-2 kill-switch): correctness preserved, governance never *fails*, only slows (`CLAUDE.md:799–801`). Storm/hang sources specific to this device, from the §5 bank: the D2 interrupt-mask hardware bug, firmware loops, the ALIVE-timeout path (`mld/fw.c:202–203, 234–264` — bounded retries then device-down), and the IML spin, which is deliberately bounded and does not fail on alive timeout (`pcie/trans-gen2.c:488–501`). Caps already in tree: the VT-d fault drain is bounded per call at `MAX_FAULTS_PER_DRAIN = 64` (`iommu/mod.rs:63`) and the poll spin at `SPIN_MAX = 50_000_000` (`iommu/mod.rs:60, 264`); a dead transport refuses further commands (`pcie/tx.c:1010–1011`). *Discriminator:* inject a synthetic interrupt storm (or hang the firmware via the §5 ALIVE-timeout trap) and assert the residency daemon reaches P4b and the system still boots to a shell; fence/VT-d counters move, governance counters do not.

**(c) Memory isolation.** Every DMA buffer goes through the fence. I-14(c1) is the fenced DMA arena, I-14(c2) is VT-d/IOMMU; both are proven (`CLAUDE.md:802–804`). This machine has VT-d, so (c2) binds in full: a driver whose device cannot be proven remapped into the arena refuses to start its DMA (`CLAUDE.md:811–812`); the 2026-12-04 no-IOMMU relaxation (`CLAUDE.md:809`) is J.c.-only and does not apply here. The BE211 is PCI class `0x02` (network) → auto-classified `IommuClass::Connectivity` (`pci.rs:89–107`) → covered by `fence_connectivity()` (`iommu/mod.rs:558–577`), which narrows every connectivity-class device to the fence domain mapping only the DMA arena's physical range (`iommu/mod.rs:47–51`). The Bluetooth co-processor on the same module is internal USB — fenced through the xHCI controller (class `0x0C` subclass `0x03` → Connectivity, `pci.rs:94–98`), not through its own source-id. *Discriminator:* the in-tree `neo-test-vtd-fence` scenario (`test_harness.rs:1082, 17596`) — poke DMA outside the arena, expect a recorded fault, a wrong-source-id check, and an intact sentinel; plus a probe run with VT-d disabled expecting a refusal log and no DMA start.

### 6.2 What the device's DMA needs

Every host-DMA region below must be arena memory in our design: the device DMAs into them, and descriptor programming accepts only the `FencedDmaAddr` witness (`dma_arena.rs:83–105`; precedent `rtl8125.rs:10, 1068`).

| # | Region | Size / source |
|---|--------|---------------|
| 1 | `iwl_context_info_v2` struct | `dma_alloc_coherent(sizeof(...))` (`pcie/ctxt-info-v2.c:225`); holds the prph_info base, cr/tr head/tail indices, mtr/mcr rings (`fw/api/ctxt-info-v2.h:211–245`). Exact sizeof [U] — full layout not read. |
| 2 | `prph_info` page | One `PAGE_SIZE` block; `BUILD_BUG_ON(sizeof > PAGE_SIZE/2)`; three sub-structures at +0, +PAGE/2, +3·PAGE/4 (`pcie/ctxt-info-v2.c:215–217, 234–235, 258–260`). |
| 3 | `prph_scratch` | `dma_alloc_coherent(sizeof(*prph_scratch))` (`pcie/ctxt-info-v2.c:154`); carries `rbd_cfg` whose CB size is `RX_QUEUE_CB_SIZE(num_rbds)` (`pcie/ctxt-info-v2.c:268`) and `step_cfg` with the CNVi mailbox channel lengths cnvi_to_cnvr / cnvr_to_cnvi (`fw/api/ctxt-info-v2.h:178–189`). |
| 4 | Firmware image sections (lmac/umac/paging) | Each section a separate `dma_alloc_coherent` block, le64 physical addresses stored in ctxt_dram (`pcie/ctxt-info.c:85–160`). Each block must not cross 2^32: the allocator retries to depth 2, then WARNs and fails (`pcie/ctxt-info.c:13–40`). Paging is freed only at device-down, FW sections at alive (`pcie/ctxt-info.c:64–83, 141–150`). Exact section count for the SC/WH image [U] (`fw/img.c` unread). |
| 5 | Per-TXQ TFD ring | `dma_alloc_coherent(tfd_sz)` (`pcie/tx.c:757–763`); entry = `struct iwl_tfh_tfd` = num_tbs (2 B) + 25 × `iwl_tfh_tb` + pad (4 B), packed (`iwl-fh.h:707, 599`). sizeof(`iwl_tfh_tb`) [U] — definition not read. Queue sizes: default 256, HE 1024, EHT 2048 (`fw/api/txq.h:89–91`); SC `min_ba_txq_size` = EHT (`cfg/sc.c:46`), `min_txq_size` 128 (`cfg/sc.c:44`), hardware max 65536 entries × 512 queues (`cfg/sc.c:25–26`). |
| 6 | Per-TXQ first-TB buffers | `ALIGN(IWL_FIRST_TB_SIZE, 64) × slots_num` (`pcie/internal.h:273, 284`; `pcie/tx.c:765–771`, `BUILD_BUG_ON` at :765) — command headers plus scratch. |
| 7 | RX RBD ring | `free_size × queue_size` (`pcie/rx.c:736–737`); AX210+ `free_size` = `sizeof(struct iwl_rx_transfer_desc)` = 16 B packed (`pcie/rx.c:660–666`; `pcie/internal.h:91–95`) → 16 B × 8192 = 128 KiB per RXQ. |
| 8 | RX used-BD ring (mq_rx) | BZ+ = `sizeof(struct iwl_rx_completion_desc_bz)` = 4 B packed (`pcie/rx.c:669–676`; `pcie/internal.h:119–123`) → 4 B × 8192 = 32 KiB per RXQ (`pcie/rx.c:741–748`). |
| 9 | `rb_stts` | Per-RXQ slice of a shared base block (`pcie/rx.c:751–753, 704–712`). |
| 10 | **RX data buffers** | `num_rx_bufs` = `num_rbds` = 2 × 4096 = **8192** (`pcie/trans.c:4294–4302`; the AX210+ doubling — "the device cannot put multiple frames into the same buffer" — `iwl-trans.h:1164–1175`; `cfg/rf-wh.c:18` = `IWL_NUM_RBDS_EHT`; `iwl-config.h:382` = 512×8; family order SC(41) ≥ AX210(39), `iwl-config.h:39–41`). Buffer size = `rx_buf_bytes` from `conf.rx_buf_size = iwl_amsdu_size_to_rxb_size()` (`mld/mld.c:376`; `pcie/trans.c:1941–1944`; pool carved from `PAGE_SIZE << rx_page_order`, `pcie/rx.c:360–386`) → ~4 KiB each; exact mapping [U]. **≈ 32 MiB — the dominant arena requirement.** |
| 11 | TX command pool (`dev_cmd_pool`) | Command header + 36 B (biggest 802.11 header), aligned 64 (gen2 v9) or 128; gen2 WARNs if the size ≥ the alignment — it must not reach or cross a page boundary (`pcie/trans.c:3662–3691`). The device reads these → arena memory in our design. |
| 12 | TSO header pages | Per-CPU; the info struct is placed last so no TB referencing the page can trigger the 32-bit-boundary bug (`pcie/internal.h:664–683, 669–673`). |

Device-side regions that are **not** host DMA and need no arena: SRAM/FH registers via MMIO (`supported_dma_mask` 12/11 bits is for SRAM access, `pcie/trans.c:3794–3796`; `iwl-fh.h:443` comment); `d3_debug_data` at device address 0x401000, 60 KiB (`cfg/sc.c:32–33`); the CNVi mailbox channels (lengths encoded in `step_cfg`, `fw/api/ctxt-info-v2.h:181–182`) — device-internal, not host-physical.

DMA masks: gen2 → TFD address size 64 (`pcie/trans.c:3784–3785`); `dma_set_mask_and_coherent(DMA_BIT_MASK(64))` with a 32-bit fallback (`pcie/trans.c:3878–3887`); `IWL_TX_DMA_MASK` 36 is the gen1 mask (`iwl-fh.h:597`). CNVi: `integrated = true` (`cfg/sc.c:77`) → the PCIe link-status read is skipped (`pcie/trans.c:4304–4310`); DMA is still host-physical through PCI function 00:14.3 and is remapped by source-id like any other connectivity device.

### 6.3 Compatibility with the fenced arena

**Compatible in shape, with the rtl8125 precedent.** The arena's span allocator hands out contiguous page spans (`dma_arena.rs:163–201`) — exactly what `dma_alloc_coherent` requires; the span table handles many regions; the fence gate is lock-free and fails closed; the `FencedDmaAddr` witness enforces "descriptor programming accepts only validated addresses" (`dma_arena.rs:6–13, 83–105`). rtl8125 proves the pattern end-to-end for a connectivity NIC: arena init plus a bounds check (`rtl8125.rs:393–394`), VT-d check then `fence_source_id(sid)` (`rtl8125.rs:401–405`), every ring/buffer allocation via `alloc_in_arena` (`rtl8125.rs:1035–1043`), ring-base writes taking `FencedDmaAddr` (`rtl8125.rs:1068`), refusal counters consumed at teardown (`rtl8125.rs:1364`).

Five constraints; three are real obligations, one is a noted bound, one is a non-issue:

**Constraint 1 — the 4 GiB boundary (the one genuine incompatibility risk).** Two independent mechanisms: (i) context-info blocks must not cross 2^32 — the allocator retries, then fails loudly (`pcie/ctxt-info.c:13–40`); (ii) TX transfer blocks crossing 4 GiB trigger a hardware bug — Linux works around it by splitting TBs at the boundary (`pcie/tx-gen2.c:73, 88`) and by placing the TSO header page last (`pcie/internal.h:669–673, 748–756`; the boundary test at `pcie/internal.h:753–755`). **Obligation:** the shared connectivity arena must sit entirely below 4 GiB, asserted at arena init (`upper_32_bits(base) == upper_32_bits(base + len − 1)`); the Wi-Fi driver then never needs the TB-splitting workaround, and the fence domain maps one sub-4G range. *Discriminator:* TX with TBs straddling 4 GiB on an above-4G arena → expect corruption or hang (the §5 E1 trap); on a below-4G arena → clean. A boot-time assertion turns this from a field trap into a build gate.

**Constraint 2 — arena size.** RX data buffers alone ≈ 32 MiB (8192 × ~4 KiB, §6.2 row 10); rings add ~160 KiB per RXQ (rows 7–8) plus TFD rings, context-info pages, FW image sections, and the command pool. Estimate: **arena ≥ ~40 MiB** (arithmetic from [S] sizes; the exact rxb mapping is [U]). The rtl8125 precedent's 64-page (256 KiB) arena (`rtl8125.rs:144`) is two orders of magnitude too small. Arena init is a boot-time fact — the fence "is supposed to be a boot-time fact, not a movable target" (`dma_arena.rs:107–131`) — so the shared arena must be sized for the Wi-Fi worst case from boot, and the frame allocator must satisfy a contiguous order-13+ block below 4 GiB early. *Obligation + discriminator:* if the buddy cannot satisfy it, `init` fails closed (`ArenaUnset`) and every connectivity driver refuses — a visible, testable failure, not silent corruption.

**Constraint 3 — refuse-to-start under (c2).** This machine has VT-d, so `CLAUDE.md:811–812` binds: probe must call `iommu::enabled()` then `fence_source_id(sid(0,14,3))` before any DMA start; on failure, refuse and log the reason (rtl8125 precedent, `rtl8125.rs:401–405`). The fence domain is built from the arena bounds on first use (`iommu/mod.rs:536–553`), so arena init must precede probe. `fence_source_id` prints "fence requested but arena unset" when the arena is missing — the refusal is observable. *Discriminator:* `neo-test-vtd-fence` (`test_harness.rs:1082, 17596`) for the fault path; a kill-switch run (`vtd` feature off) expecting refusal, not unfenced DMA.

**Constraint 4 — interrupts are not remapped (a noted bound, not a blocker).** The VT-d driver does DMA remapping only; interrupt remapping is out of scope (`iommu/mod.rs:9–11`). The BE211 uses up to 16 MSI-X vectors (`pcie/internal.h:552`; `iwl-trans.h:278`, `IWL_MAX_RX_HW_QUEUES`). A device sending bogus MSI addresses is therefore outside (c2)'s containment — noted honestly; interrupt storms are handled by vector (b)'s backstop, not by VT-d. This does not block the driver (MSI delivery works unremapped today for rtl8125/USB), but it bounds what (c2) guarantees.

**Constraint 5 — fault storms degrade VT-d handling, never governance.** A misbehaving device DMAing outside the arena faults (c2); the fault path takes no governance lock and is bounded per drain (`iommu/mod.rs:13–18, 63`). The (c1)+(c2) combination is what makes "errant DMA" containable in both directions: our own bad descriptor programming (c1, proven by the `FencedDmaAddr` witness) and the device's invented addresses (c2, proven by the fence domain) — `dma_arena.rs:21–26`.

**Non-issues.** The 64-bit DMA mask needs no arena placement trick beyond Constraint 1; the SRAM/FH and CNVi-mailbox regions are device-internal; the mld stack's RX buffer pool is carved from pre-allocated pages (`pcie/rx.c:360–386`), which maps cleanly onto arena spans.

### 6.4 What I-14 does not cover

- Compromised or malicious vendor firmware is out of scope for containment — the blob ships under its licence (§2), is never disassembled (the AMD-model rule), and (c2) contains its DMA, not its code.
- A firmware hang without a storm: the ALIVE-timeout path takes the device down and refuses further commands (`pcie/tx.c:1010–1011`; `mld/fw.c:202–203, 234–264`); governance is unaffected, the network device is simply gone until re-probe.
- The no-IOMMU relaxation (`CLAUDE.md:809`) is J.c.-only and does not apply to the Zenbook; the full I-14 guarantee is claimed only on (c2) machines (`CLAUDE.md:818`) — this is one.

---

## 7. Ladder and cost

*Read for this section: §4.4–4.6 of this document (rungs, gates, depth assessment); §5 trap-bank categories A–J (the committed bank; per-rung mapping below); `CLAUDE.md:331–340` (estimate rules — no calendar/person-time figures; dependency depth, iteration cycles, gate/verification cost, uncertainty tier, lane parallelism; "hard is still hard"), `CLAUDE.md:825–856` (byte-oracle rule: hand-laid-out byte examples independent of writer and reader; exact bytes from raw source, never a summarizing fetch), `CLAUDE.md:968` (the trap bank shortens the search but does not replace the AAG / QEMU gate / byte-oracle / kill-switch); `docs/OPEN-THREADS.md` rows OT-27, OT-39, OT-96, OT-97, OT-108, OT-131 (each read to ~900 characters); `dispatch479.md:77–82`. Not read: the OT rows past their first 900 characters; `docs/DESIGN-2026-10-29-ot96-wire-rx.md`; the §5 bodies beyond the category headers.*

### 7.1 The QEMU asymmetry — why every rung ends on silicon

The MT7601U lane had an emulation path: its cold lease is QEMU/slirp-proven and WPA3/SAE is proven only in QEMU (OT-39, OT-108 [SM]). The BE211 has none — there is no QEMU device model for this PCIe/CNVi part, so the whole driver is blind-hardware work in the `CLAUDE.md:335` sense, where "the next run reveals the next layer."

Each rung therefore splits in two:

- **Host half** — runnable anywhere, no Zenbook: byte-oracle fixtures for the command/notification/context-info/scan structs (hand-laid-out, independent of the writer and reader, exact bytes from the raw `fw/api` headers — `CLAUDE.md:825–842`; acquisition from raw source only, `:844–856`), the ring state machine, DRAM image-map placement, and EAPOL/SAE known-answer vectors (the existing `mlme_logic.rs` fixtures already follow this).
- **Silicon half** — one blind run on the Zenbook with a pre-registered discriminator bank from §5. The machine has no serial port: progress-console lines and photos are the evidence (dispatch rule); the ISC-4 breadcrumb style makes each run self-diagnosing (OT-39 precedent [SM]). The bank shortens the search but does not replace the gates (`CLAUDE.md:968`).

Cycle counts below are a priori expectations from bank breadth, not schedules — no calendar or person-time figures appear anywhere in this section (`CLAUDE.md:331`).

### 7.2 Per-rung cycles and uncertainty (building on §4.4)

**Rung 1 — firmware alive and answering.**

- *Host half:* context-info layout, image placement against fixtures, ring logic, command framing — all byte-oracle-able.
- *Silicon half:* ALIVE (`0xCAFE`, the §4.4 gate) plus the `ECHO_CMD` round-trip.
- *Bank:* §5.A (load/ALIVE timing), §5.B ("NIC not ready"), §5.C (power/reset ordering), §5.D (interrupt discipline — `CSR_INI_SET_MASK` excludes SCD and CT_KILL), §5.H (CNVi-specific).
- *Cycles:* the highest-variance rung — a from-scratch transport meeting vendor firmware for the first time; `CLAUDE.md:335` names the from-scratch driver as inherently many-cycle with unknown depth. Expect many cycles until first ALIVE; the count is unknown a priori.
- *Uncertainty:* high — this rung carries the riskiest unread parser (`fw/img.c`, §4.6) and the §3.6 API-version negotiation. The gate is binary; there is no partial credit.

**Rung 2 — scan.**

- *Host half:* `SCAN_REQ_UMAC` layout (v17/v18 by negotiated API), result-parsing fixtures, notification dispatch.
- *Silicon half:* one scan that lists a known AP's SSID/BSSID/RSSI.
- *Bank:* §5.G (regulatory/SAR — the PNVM checksum notification is the discriminator), §5.I (scan/lifecycle races).
- *Cycles:* expect few (1–2) — the failure surface is narrow and pre-registered: NAK status vs PNVM notification vs empty result.
- *Uncertainty:* medium — the regulatory-load path (§2) is shared machinery with rung 1.

**Rung 3 — WPA2 association.**

- *Host half:* every frame builder/parser (`mlme_logic.rs` is already oracle-tested), `SEC_KEY_CMD` layout, TX_CMD descriptor construction, EAPOL vectors.
- *Silicon half:* association + EAPOL M1–M4 + the first IP packet both ways.
- *Bank:* §5.B, §5.E (TX-path hardware bugs — the §6 constraint-1 sub-4 GiB arena obligation must land before this rung can pass cleanly), §5.I; plus the session-protection surface (`mld`).
- *Cycles:* expect several (2–4) — the classic "associates but 4-way fails" class (§4.6) splits layer by layer: PTK derivation vs key-install NAK vs session protection vs ASSOC_RESP status.
- *Uncertainty:* medium — integration-heavy; the protocol parts are proven.

**Rung 4 — DHCP lease.**

- *Host half:* nothing new in the driver. The confirmation §4.4 deferred to §7: the DHCP client is QEMU/slirp-proven on virtio-net (OT-39 [SM]); the bare-metal `wlan0` DORA is still unproven (OT-39, OT-27(b) [SM]) — so "proven on the wired path" means proven *under emulation*, and the bare-metal proof is itself pending on the USB lane.
- *Silicon half:* lease (OFFER→REQUEST→ACK) plus default route.
- *Bank:* §5.D, §5.E, plus the OT-39 bare-metal-untested paths (broadcast-RX filter, GTK decryption of the broadcast Offer, the non-zero `interface_id` TX branch), which exercise on any new NIC. On the BE211 decryption is firmware-side (§4.2), so the MT7601U hardware-filter trap does not port directly, but "does broadcast data RX work" stays a gate discriminator; [U] which firmware path handles GTK broadcast.
- *Cross-thread dependencies:* OT-96 — inbound RX landed as the `wire-rx` feature (R1 bounded demux, R2 the `net-rx` thread); R3 (DHCP renewal) and the image-A integration are open [SM], and the lease gate needs both. OT-97 — the net tables sit in plain `spin::Mutex` kept IRQ-safe by caller discipline; the Wi-Fi ISR/daemon paths must follow the same rule or land the `IrqSafeMutex` conversion first, else the CP-37 risk extends to the new device [SM] (this interacts with §6.1(a)'s lock-free handoff design).
- *Cycles:* expect few (1–2) if the dependencies land; uncoupled from driver quality.
- *Uncertainty:* low-to-medium, dependency-dominated.

**Rung 5 — WPA3.**

- *Host half:* the SAE state machine and frame builders (QEMU-proven per OT-108 [SM]); ECC known-answer vectors are host-testable from raw standard vectors.
- *Silicon half:* SAE association + 4-way over the air.
- *Bank:* §5.G, §5.I; this overlaps OT-108 CB-5 (WPA3/SAE over the air — proven only in QEMU today).
- *Cycles:* expect few (1–2) — a delta on top of rung 3's data path.
- *Uncertainty:* low.

### 7.3 Dependency ledger outside the driver

What this ladder rides on, per the OT rows read:

- **OT-96** (wire-rx): rung 4's inbound-RX plumbing — R3 renewal plus image-A integration open.
- **OT-97** (net locks): the `IrqSafeMutex` conversion — a precondition for any new device's ISR-adjacent paths under I-14(a).
- **OT-39** (CB-1b carry-forward): the bare-metal-untested RX/TX paths exercise at the rung 3/4 gates on the new device; plus the kill-switch memory-ordering nit (`set_rx_demux_enabled` Release asymmetry) [SM].
- **OT-108**: CB-5 (WPA3 over the air) overlaps rung 5's evidence; CB-4 (the xHCI endpoint-reset refactor, 14-channel survey) is the USB/MT7601U lane — relevant to §8's dongle alternative, not to the BE211 (PCIe).
- **OT-27(b)**: the MT7601U bare-metal cold lease still awaits a PL hardware proof — the dongle alternative is not yet a proven bare-metal path either (§8).
- **OT-131** (this thread): findings, then a build seat; every hardware run needs J.c.'s Zenbook; meanwhile the machine goes online via USB (§8).

### 7.4 Depth, honestly

Per `CLAUDE.md:340` — hard is still hard. The ladder is **many-cycle and high-uncertainty at rung 1** (from-scratch transport, the unread `fw/img.c` parser, first contact with vendor firmware, the CNVi-specific surface of §5.H), **medium at rungs 2–3** (pre-registered narrow failure surfaces; integration of proven protocol code), **thin at rungs 4–5** (deltas on a proven data path, dominated by external dependencies). Gate structure: rungs 1–3 each end at one Zenbook session with a pre-registered bank and console/photo evidence; rungs 4–5 are small. Lane parallelism (`CLAUDE.md:338`): the host halves of rungs 1–3 are fixture work that parallelizes with the silicon runs; the silicon halves serialize on one machine (J.c.'s Zenbook) and on the merge funnel.

Two §6 obligations land before rung 1 can even refuse-to-start correctly: the sub-4 GiB arena-placement assertion and the ~40 MiB sizing (§6.3 constraints 1–2). They are kernel-infrastructure work, parallel to the driver's host half.

The honest bottom line, extending §4.6: the expensive half is not protocol — supplicant, MLME, crypto, and DHCP carry over oracle-tested — but the firmware-driver surface, and within it rung 1's first contact. That is where the unknown depth lives; rungs 2–5 inherit it once ALIVE answers. [U — planning judgement from the reads above]

---

## 8. Recommendation and alternatives

*Read for this section: §1.2–1.5, §2.2–2.4, §3.6–3.7, §4.3, §4.5–4.6, §6.3–6.4, §7 of this document; `docs/ADR-047-phase-7.5-usb-ethernet-cdc-ecm.md:126–166` (the AX88179 episode, read whole); `docs/OPEN-THREADS.md` the OT-77 row in full (1931 characters, read whole) plus the OT-27/39/96/97/108/131 rows (each to ~900 characters, read in §7); `docs/runbook-baremetal-zenbook-s14.md:129–139` and `docs/bible.md:240`, `docs/BACKLOG.md:25`, `Plans/BOUNCE-2026-08-01-*.md`, `Plans/BREAK-GATE-2026-08-01-open-lane-closeout.md:42` (grep hits, lines quoted); `dispatch479.md:84–88`; `kernel/src/drivers/usb/cdc_ecm.rs` existence checked in-tree. Not read: the BOUNCE/BREAK-GATE documents beyond the grep-hit lines; `Plans/NOTE-2026-10-22-zenbook-usb-input.md`; `docs/DESIGN-2026-10-29-ot96-wire-rx.md`; the current `default`/`product` feature-flag configuration (OT-77 describes the 2026-08-02 merge state).*

### 8.1 The recommended route: the BE211 firmware driver, in ladder order

The recommended route is the one J.c. asked to start (dispatch:11): a from-scratch host driver for the built-in BE211, climbing the §4.4 five-rung ladder in dependency order, host halves first (§7.1), Wi-Fi 7 features kept off (§4.5), containment per §6, and the firmware shipped on the AMD model — which the §2.2 table concludes applies unchanged to every element except the patent-grant scope check, flagged for PL (§2.2 last row [U]).

Three prerequisites must be scheduled **alongside** the build seat, because they gate trust rather than code:

- **ACPI `_DSM`/SAR.** LogansOS has no AML interpreter (only static FADT/HPET/DMAR/MADT parsing) [SM — driver-coverage NOTE, via §1.5]. Every `_DSM` function — regulatory config, SAR, `ENABLE_11BE` — needs AML evaluation or a pre-extracted static table per machine before regulatory/SAR behaviour can be trusted; §1.5 calls this a hard dependency for the ladder. This machine's BIOS setup items and DSDT were not examined [U — gap; the runbook permits screen photos as evidence].
- **The §6 arena obligations.** The sub-4 GiB placement assertion and the ~40 MiB sizing must land before rung 1 can refuse-to-start correctly (§7.4); whether the frame/buddy allocator can guarantee a contiguous sub-4 GiB block at boot is [U] (§6's open question).
- **The firmware pin.** One file, `iwlwifi-sc-a0-wh-b0-c109.ucode`, with only the struct versions that file accepts implemented — not the TLV version-selection machinery (§3.6 planning consequence [U]).

### 8.2 What would prove the recommended route wrong

Each falsifier paired with where it surfaces and how cheaply it can be killed:

- **F1 — device-side image verification.** No signature check was found in the load-path parts read, but `fw/img.c` is unread (§2.3 [U — gap]). If a verification step blocks a plain self-uploaded `.ucode`, rung 1 dies at first ALIVE. *Killed cheaply:* read `img.c` before any hardware run.
- **F2 — CNVi platform state.** If the SC MAC/CNVIO integration needs chipset initialisation that platform firmware provides only in a Windows/ME context, the gen2 transport's `CNVI_MBOX_C` read and the step-flow sequencing (§1.2) fail in a way identifiable as platform-state dependence. *Surfaces:* rung 1's silicon half; discriminator bank §5.H.
- **F3 — arena infeasibility.** If the allocator cannot guarantee a contiguous sub-4 GiB ~40 MiB block at boot (§6 constraints 1–2) and refuse-to-start becomes permanent on this machine, the route needs an allocator change first. *Surfaces:* the §6 obligation work, before hardware.
- **F4 — regulatory/SAR untrustable.** If `_DSM` demands a full AML interpreter and per-machine static extraction proves infeasible, the device cannot be brought up compliant — the hardware-default regulatory posture (bible:240 [SM — grep hit]) does not extend to the platform SAR data this family needs (§2.4). *Surfaces:* the §1.5 follow-up; a BIOS screen photo is the cheapest first probe (runbook rule).
- **F5 — sole-reference risk.** The Linux MLD stack is the only open reference; FreeBSD `iwx` has zero coverage of this device (§3.7 [S-negative]). A systematic misreading propagates silently. This does not falsify the route but raises the value of the byte oracles (§7.1) and of PL's dual-licence close-reading decision (§3.7 [U]).
- **F6 — patent-grant scope.** If PL rules that shipping the blobs on a non-OSI OS falls outside the patent grant (§2.2 last row [U]), the shipping model changes — a legal question, not a technical one.

Note the asymmetry: F1/F3/F4 are cheap to kill **before** hardware (read `img.c`; the allocator experiment; a BIOS photo); F2/F5 surface only at the first silicon run. That is the structural argument for doing the host halves first (§7.1).

### 8.3 The meanwhile options: getting the Zenbook online today

**Option A — AX88179 USB Ethernet over the CDC-ECM class driver.**

- *State:* the stack is complete and proven end-to-end on bare metal — on the **OptiPlex**, not the Zenbook: a real LAN lease, DNS round-trip over USB, wire-confirmed full DORA plus post-lease gratuitous ARP (`NEO_TEST PASS: adapter=claimed, lease=real_lan, dns_roundtrip=ok`) [S `ADR-047:132–136`]; the eth0 boot product flow is merged and PM-verified per-shard on the exact SHA [SM — BREAK-GATE-2026-08-01:42 grep hit]. The eight blind iterations that got there were, on the honest record, two of our own bugs and not the silicon's (ADR-047:136–157 [S]). The class driver is in tree (`kernel/src/drivers/usb/cdc_ecm.rs` [S — existence]).
- *What it still needs to be a dependable daily path on this machine:* (1) one verification run — the adapter must enumerate on the Zenbook's xHCI; the runbook records port/controller-selection quirks for USB input devices (USB-C vs USB-A, controller choice) [SM — runbook:129–139], and the same discriminator applies to a NIC: record which port the run used. (2) OT-77(a): the ASIX vendor-init gating is on vendor ID alone (`0x0b95`, no product-ID check) — a rejecting chip degrades safely, but a product-ID allowlist is wanted once a second ASIX dongle exists [S — OT-77 full row]. (3) OT-77(b): the product boot runs the USB exchange **pre-IOMMU**, and `vtd` was in neither `default` nor `product` at the 2026-08-02 merge — containment there rested on (c1) alone; the Zenbook has VT-d, so the daily image should enable `vtd` for (c1)+(c2) containment [S — OT-77 full row; U — the current feature configuration was not verified]. (4) The ADR-047 follow-on obligation: the CDC union descriptor is not parsed — single-function ECM only, fine for this adapter; a composite ECM+ACM device needs union pairing [S `ADR-047:126–128`].
- *Cost:* one hardware run plus posture checks; no new driver code expected. *Limit:* wired-only via an adapter; the Zenbook has no Ethernet port, so a USB-C adapter is needed regardless.

**Option B — the MT7601U dongle (the Wi-Fi we drive today).**

- *State:* in-tree driver and our own WPA2/WPA3 supplicant exist (dispatch:14 [S]); QEMU/slirp has closed most paths (CB-1/CB-1b) [SM — OT-27(b)]; WPA3/SAE is proven only in QEMU [SM — OT-108].
- *What it still needs:* (1) the bare-metal cold-lease proof — OT-27(b) still awaits a PL hardware run [SM]; (2) the OT-39 bare-metal-untested paths: broadcast-RX hardware filter (T-046/T-047), GTK decryption of the broadcast Offer, the real RX descriptor ring, the non-zero `interface_id` TX branch — the ISC-4 breadcrumbs make the run self-diagnosing [SM]; (3) OT-108 CB-5: WPA3 over the air; (4) OT-108 CB-4: the 14-channel survey plus the xHCI endpoint-reset/error-type refactor (USB-lane hygiene); (5) the same Zenbook port/controller discriminator as Option A.
- *Cost:* one to two hardware runs (cold lease; WPA3 over the air) and possibly small fixes; no new driver. *Value:* a wireless daily path on hardware we already have.

**Option C — straight to the BE211, no meanwhile.** Rejected: rung 1 is many-cycle with unknown depth (§7.2/§7.4) and carries four cheaply-killable prerequisites (§8.2); the machine stays offline for all of it. The USB options are runs, not projects.

### 8.4 Which the PM should finish first

The PM decides; a purchase is J.c.'s decision — OT-131 plans the meanwhile around both adapters [SM], but whether each is physically at hand is J.c.'s to confirm, and no purchase is assumed here. The recommendation, in order:

1. **Option A's verification run first** — the cheapest dependable daily path: proven stack, proven silicon, one run plus posture checks (OT-77(a)/(b); `vtd` enabled on the Zenbook image). The run also exercises the Zenbook run protocol (console + photo evidence, port discriminator) that the BE211 silicon runs will reuse.
2. **Option B's cold-lease run second** — same machine, same protocol, piggybackable on the same run window; it turns the existing Wi-Fi driver into a proven daily path and exercises the OT-39/ISC-4 breadcrumb machinery the BE211 rungs will need anyway.
3. **In parallel: the BE211 prerequisites** — read `fw/img.c` (kill F1 cheaply), the allocator sub-4 GiB experiment (F3), a BIOS screen photo (F4's first probe); then the rung 1 host-half build seat (byte oracles, ring logic, image placement) — none of which needs hardware (§7.1).

Ordering rationale: A before B because A's stack is wire-proven end-to-end while B still carries four open OT items; B before BE211 silicon because B's run validates the run protocol and breadcrumbs the BE211 hardware runs need anyway. The order flips if the Zenbook's USB-C ports prove unusable for a NIC (A drops, B first), or if J.c. wants wireless daily before wired.

### 8.5 Verdict

Only the BE211 route removes the dongle; everything else is meanwhile. The research says the route is viable but deep where it counts — a firmware-driver project whose larger half is the driver (§4.6), with rung 1 carrying the unknown depth (§7.4) — and that the honest sequencing is: kill F1/F3/F4 cheaply, prove the two USB meanwhile paths with runs rather than builds, and let the BE211 build seat start from a machine that is already online. [U — recommendation; the facts underneath are marked above]

---

*End of findings — relay 479 (OT-131). §1–8 complete.*