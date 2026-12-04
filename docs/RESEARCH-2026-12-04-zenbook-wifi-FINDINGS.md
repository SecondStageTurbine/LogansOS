<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RESEARCH — Wi-Fi on the Zenbook S14: the Intel BE211 (8086:E340, CNVi), the firmware, and the path to a driver

**Date:** 2026-12-04 · **Dispatch:** relay 479 (OT-131, research only, no code) · **Branch:** `prometheus/zenbook-wifi-research`
**Status:** §1–4 complete; §5–8 in progress (each section committed as finished).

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

*§5 (trap bank), §6 (containment), §7 (ladder and cost), §8
(recommendation) follow, each committed on completion.*