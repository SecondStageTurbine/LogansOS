<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RESEARCH — Wi-Fi on the Zenbook S14: the Intel BE211 (8086:E340, CNVi), the firmware, and the path to a driver

**Date:** 2026-12-04 · **Dispatch:** relay 479 (OT-131, research only, no code) · **Branch:** `prometheus/zenbook-wifi-research`
**Status:** §1–2 complete; §3–8 in progress (each section committed as finished).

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

*§3 (host interface), §4 (smallest path), §5 (trap bank), §6 (containment), §7 (ladder and
cost), §8 (recommendation) follow, each committed on completion.*