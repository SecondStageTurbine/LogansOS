<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 492 / OT-131: Zenbook Wi-Fi fact-check (Jarvis)

**Date:** 2026-12-05. **Branch:** `codex/zenbook-wifi-factcheck-jarvis`.
**Dispatch:** `Plans/DISPATCH-2026-12-05-relay-492-zenbook-wifi-factcheck.md`.
**Reviewed:** `docs/RESEARCH-2026-12-04-zenbook-wifi-FINDINGS.md`, all sections,
from LogansOS commit `426df948493a60e0e3520424daec79ef1f9fbf12`.

The USB Ethernet run first / MT7601U run second recommendation still stands as a
planning judgement, conditional on adapter availability and the existing run gates.
The BE211 research needs material corrections before becoming an implementation
specification: LogansOS is MPL-2.0; PNVM is embedded, not absent; DMA need not be
below 4 GiB; missing ACPI data does not categorically prevent Linux operation; and
Bluetooth E376 is a separate PCIe DMA device, not an internal USB device. The
research's core SC/WH identification and host MLME conclusion hold.

## Evidence and pins

These abbreviations identify exact commits throughout this RETURN. Paths and line
numbers below refer to the fetched raw files at those commits, not moving branches.

| Mark | Repository and exact commit | Path convention |
|---|---|---|
| L | `torvalds/linux` **`c3500c5ef648855b0063e763d3847688fe68711d`** | Unless explicitly qualified, paths are under `drivers/net/wireless/intel/iwlwifi/`. |
| F | `kernel-firmware/linux-firmware` **`f567178d07c4873df35be4c7ae6bf2f3d289e860`** | Repository-relative paths. |
| FB | `freebsd/freebsd-src` **`4e4ae3cc74b0c0a4e9c08d2d250fc7445e7e1e74`** | Repository-relative paths; HEAD resolved during this audit. |
| OB | `openbsd/src` **`228a9ef5ec9d0fb5024c1cd1fc8a422e970b2da5`** | Repository-relative paths; HEAD resolved during this audit. |
| R | `SecondStageTurbine/LogansOS` **`426df948493a60e0e3520424daec79ef1f9fbf12`** | Repository-relative paths. |

Acquisition: `curl -fLsS` / raw GitHub HTTP responses pinned to full SHAs for
Linux and BSD; `git fetch origin f567178...` and `git show <SHA>:<path>` from the
GitLab linux-firmware mirror for firmware and licence. The Linux short pin was
resolved through GitHub's raw commit JSON. No summarizing fetch was used as
fact-check evidence. OSI's licence page was additionally fetched as raw HTML.
Working evidence is under `/tmp/relay492/`; this RETURN contains the durable pins,
paths, lines, binary digest and reproduction instructions. No firmware was added
to LogansOS and no driver code was copied or changed.

For direct retrieval, use these immutable roots plus the paths below:

- [Linux L](https://github.com/torvalds/linux/tree/c3500c5ef648855b0063e763d3847688fe68711d/drivers/net/wireless/intel/iwlwifi)
  / raw: `https://raw.githubusercontent.com/torvalds/linux/<L>/<full-repository-path>`.
- [Firmware F](https://gitlab.com/kernel-firmware/linux-firmware/-/tree/f567178d07c4873df35be4c7ae6bf2f3d289e860).
- [FreeBSD FB](https://github.com/freebsd/freebsd-src/tree/4e4ae3cc74b0c0a4e9c08d2d250fc7445e7e1e74).
- [OpenBSD OB](https://github.com/openbsd/src/tree/228a9ef5ec9d0fb5024c1cd1fc8a422e970b2da5).

## 1. Device and the two-table probe

**CONFIRMED, with runtime-identity limits.** L `pcie/drv.c:545–551` contains
`IWL_PCI_DEVICE(0xE340, PCI_ANY_ID, iwl_sc_mac_cfg)` at line 547. L
`cfg/sc.c:72–82` assigns `IWL_DEVICE_FAMILY_SC`, `gen2 = true`,
`mq_rx_supported = true`, and `integrated = true`. This supports the integrated
CNVi/SC classification. L `pcie/drv.c:1046–1092` gates the WH entries on
`CONFIG_IWLMLD`; line 1070 is
`IWL_DEV_INFO(iwl_rf_wh, iwl_be211_name, RF_TYPE(WH))`.
L `cfg/rf-wh.c:35` supplies `Intel(R) Wi-Fi 7 BE211 320MHz`.
[Device entry](https://github.com/torvalds/linux/blob/c3500c5ef648855b0063e763d3847688fe68711d/drivers/net/wireless/intel/iwlwifi/pcie/drv.c#L547).

For the reported subsystem `0114`, a WH radio without the bandwidth-limited bit
matches that BE211 entry. The RF and bandwidth inputs are runtime inputs, not
facts encoded entirely by PCI E340. L `pcie/trans.c:4233–4268` reads
`CSR_HW_RF_ID`, optionally derives the type from CRF registers for blank OTP,
and passes the subsystem, RF type, CDB, RF-id and bandwidth limitation to the
second lookup. L `pcie/trans.c:4251–4258` explicitly rejects Wi-Fi 7 operation
when IWLMLD was not compiled. L `iwl-config.h:752–753` aliases `iwl_rf_wh` and
`iwl_rf_wh_160mhz` to the corresponding FM configs; `cfg/rf-wh.c:21` says so too.

**WRONG: the lookup priority in §1.3.** L `pcie/drv.c:1114` iterates
`for (i = num_devices - 1; i >= 0; i--)`. It returns the first match **when scanning
backwards**, so later table entries override earlier generic ones. A forward
first-match implementation would incorrectly swallow the AX221/BE213/Killer
specializations after the generic WH entry. Device/subdevice use `IWL_CFG_ANY`
sentinels; the other tests use `match_*` flags (`:1118–1144`).

**UNVERIFIABLE: this physical machine's RF step/MAC step and BDF.** No live CSR
read, PCI dump or raw private inventory was supplied. The source confirms the
mapping conditional on the reported identifiers, not a measurement of this
Zenbook. PCI revision `00` does not establish the internal RF stepping. Preserve
the findings' uncertainty about the derived `00:14.3` address; read the actual
PCI/CSR identity before hard-coding a requester ID or firmware prefix.

## 2. Firmware file, PNVM and other data

**CONFIRMED: the file exists at F and is the highest supported candidate for
SC-A0 / WH-B0.** F `WHENCE:1353–1355` lists
`intel/iwlwifi/iwlwifi-sc-a0-wh-b0-c109.ucode`, its flat-name link, and version
`109.b165461c.0`. I fetched the actual binary with `git show`, rather than relying
on WHENCE alone:

```text
path:   intel/iwlwifi/iwlwifi-sc-a0-wh-b0-c109.ucode
bytes:  2140784
SHA256: fe8e4cd484c6bfc402a4ef10c1fd6be31f5cc0067665ebe33c066f2f1dabddc8
```

L `cfg/sc.c:13–16,68–69` sets the supported range to cores 102 through 109.
L `iwl-drv.c:172–199,237–239,255–289` constructs the prefix from hardware MAC/RF
identity and stepping; `:350–386` requests the maximum version first.
**UNVERIFIABLE for this particular machine's step:** without the hardware values,
WH-B0 is a supported candidate, not a demonstrated runtime choice. The A-step
rejection (`iwl-drv.c:342–346`) does not prove that the installed radio is B rather
than C, nor force C to use a B filename.

**WRONG: “PNVM: none for this family” and “the sc flow simply never requests one.”**
There is no separately shipped SC/SC2 `.pnvm` file at F, but that is because the
normal SC path uses **embedded PNVM**:

- L `fw/pnvm.c:297–317`: a non-Intel SKU first selects BIOS PNVM; an Intel SKU
  newer than AX210 selects `IWL_PNVM_SOURCE_EMBEDDED`. SC is newer than AX210.
- L `fw/pnvm.c:333–365`: missing BIOS PNVM falls back to the Intel selection;
  embedded PNVM comes from `fw->pnvm_data`. L `iwl-drv.c:1453–1461` fills that
  field from `IWL_UCODE_TLV_PNVM_DATA`.
- L `mld/fw.c:290–299` calls `iwl_pnvm_load()` after ALIVE and propagates its timeout.
  L `fw/pnvm.c:476–492` skips only an all-zero SKU ID; otherwise it loads PNVM and
  reduced-power data, rings the PNVM doorbell and waits for the notification.
  [PNVM source selection](https://github.com/torvalds/linux/blob/c3500c5ef648855b0063e763d3847688fe68711d/drivers/net/wireless/intel/iwlwifi/fw/pnvm.c#L297).

The actual F binary contains a type-74 PNVM TLV: header byte offset **1971440**,
payload **169336 bytes**. It also contains the type-52 IML TLV: header offset
**658164**, payload **13944 bytes**. These are container metadata, read using the
public header/TLV framing in L `fw/file.h:128–159` and type definitions at
`:91,108–109`, not disassembly or analysis of firmware instructions.
Reproduce by starting at the 88-byte `iwl_tlv_ucode_header`, reading each little
endian `(u32 type, u32 length)`, bounds-checking, and advancing by
`8 + ALIGN(length, 4)` until the end of the above SHA-256-identified file.
Binary byte offsets replace line numbers for this evidence.

**Other data:** IML and default PNVM are present inside that same file; no separate
IML download is needed. OEM PNVM and reduced-power data may come from UEFI
(L `fw/uefi.c:78–98,382–409`; `fw/pnvm.c:420–465`). Missing reduced-power data is
recorded and skipped by that latter path. SAR/regulatory/antenna data are platform
inputs, discussed in §8 below, not additional SC files in linux-firmware. The
absence of a calibration file does **not** establish where all per-unit
calibration is physically stored; `IWL_NVM_EXT` alone is not proof of storage on
the detachable module. That physical-storage assertion in §2.4 is **UNVERIFIABLE**
from the cited configuration constant.

## 3. Covering licence and the MPL correction

**CONFIRMED: coverage and the quoted terms.** F `WHENCE:1433–1434` assigns these
entries `LicenseRef-LICENCE.iwlwifi_firmware`. I read all 39 lines of
F `LICENSES/LICENCE.iwlwifi_firmware` (2046 bytes). Its redistribution clauses,
lines 4–15, are:

> Redistribution.  Redistribution and use in binary form, without
> modification, are permitted provided that the following conditions are
> met:
>
> * Redistributions must reproduce the above copyright notice and the
>   following disclaimer in the documentation and/or other materials
>   provided with the distribution.
> * Neither the name of Intel Corporation nor the names of its suppliers
>   may be used to endorse or promote products derived from this software
>   without specific prior written permission.
> * No reverse engineering, decompilation, or disassembly of this software
>   is permitted.

Its patent clause, lines 17–26, is:

> Limited patent license.  Intel Corporation grants a world-wide,
> royalty-free, non-exclusive license under patents it now or hereafter
> owns or controls to make, have made, use, import, offer to sell and
> sell ("Utilize") this software, but solely to the extent that any
> such patent is necessary to Utilize the software alone, or in
> combination with an operating system licensed under an approved Open
> Source license as listed by the Open Source Initiative at
> http://opensource.org/licenses.  The patent license shall not apply to
> any other combinations which include this software.  No hardware per
> se is licensed hereunder.

[Exact licence at F](https://gitlab.com/kernel-firmware/linux-firmware/-/blob/f567178d07c4873df35be4c7ae6bf2f3d289e860/LICENSES/LICENCE.iwlwifi_firmware).
The copyright notice is at lines 1–2 and disclaimer at lines 28–39; retain those
when distributing. This is a binary redistribution licence, not permission to
modify or copy the firmware's source.

**WRONG: “LogansOS is not an OSI-licensed OS.”** R `LICENSE:1` is “Mozilla Public
License Version 2.0”; R `CLAUDE.md:771–773` explicitly licenses project source
under MPL-2.0 and docs/Plans under CC-BY-4.0. The
[OSI MPL-2.0 entry](https://opensource.org/license/mpl-2.0) lists the licence as
approved, with SPDX identifier MPL-2.0 (raw HTML fetched during this audit,
lines 1145 and 1150–1152; this live web page has no Git commit pin).

On the wording quoted above, **an operating system licensed under MPL-2.0 falls
within that description**. An OS need not be Linux or GPL-licensed to satisfy
it. The “non-OSI OS” premise of §2.2 and falsifier F6 should be removed.
This is a reading of the stated licence categories, not a patent clearance or
legal opinion. The text limits the grant to necessary Intel-controlled patents,
excludes hardware per se and other combinations, and does not precisely define
where an OS ends and other combined components begin. Those limits remain;
MPL-2.0 approval does not erase them. R `CLAUDE.md:998–1007` authorizes **AMD**
firmware shipping specifically; applying its packaging mechanics to Intel does
not itself authorize an Intel firmware shipment. This audit ships none.

## 4. Host MLME

**CONFIRMED.** Positive host code is stronger evidence than absence of a command
name:

- L **`net/mac80211/mlme.c:2583–2799`**, outside the iwlwifi path prefix, builds
  the association request and sends it via `ieee80211_tx_skb()` at line 2796.
  `:9040–9043` calls `ieee80211_send_auth()` with the host authentication
  transaction/algorithm/data. `:9962` and `:10385` are the managed auth and assoc
  entry points. [Host association TX](https://github.com/torvalds/linux/blob/c3500c5ef648855b0063e763d3847688fe68711d/net/mac80211/mlme.c#L2583).
- L `mld/mac80211.c:1578–1630` surrounds host management transmission with session
  protection. It explicitly retains protection after successful AUTH for the
  upcoming association, then checks that association state was pushed before
  protection is removed. The op table at `:2920–2999` registers management TX,
  station-state and configuration hooks, not a full connection offload.
- L `fw/api/mac-cfg.h:284–311` describes `is_assoc` and the AP-assigned `assoc_id`
  as configuration state. They do not ask firmware to authenticate/associate.

I fetched all **37** L `fw/api/` files and checked their command registries and
AUTH/ASSOC/CONNECT/MLME/JOIN hits. There is no exposed full auth/association
“connect” command in this host API. Firmware assists timing, scan, key handling
and state, while mac80211/host userspace drive connection management. This does
not claim that every possible internal firmware facility is known.

## 5. Image verification / F1

**WRONG: `fw/img.c` is “the .ucode parser” or the missing place that will decide
whether a host must sign its upload.** I read L `fw/img.c:1–125` in full: it contains
command/notification/BIOS-revision lookups and assertion-description lookup.
The loader callback and TLV parser are in L `iwl-drv.c:792–1510,1651–1980`;
`:1695–1705` dispatches parsing and `:1730–1735` checks supported firmware core.
These perform structural/capability/version checks, not cryptographic signature
verification or creation. `fw/img.c` does not call an image loader.

**CONFIRMED: the host supplies vendor image bytes and IML, not a new host signature.**
L `iwl-drv.c:1287–1292` extracts IML; L `pcie/ctxt-info-v2.c:201–204,274–284`
allocates/copies sections and IML. `:311–323` programs the context and IML DMA
addresses/size and enables firmware self-load. L `pcie/trans-gen2.c:576–601`
uses that v2 route for SC and sets `CSR_GP_CNTRL_REG_FLAG_ROM_START`.
L `mld/fw.c:234–271` waits for ALIVE and checks validity.
[Host boot handoff](https://github.com/torvalds/linux/blob/c3500c5ef648855b0063e763d3847688fe68711d/drivers/net/wireless/intel/iwlwifi/pcie/ctxt-info-v2.c#L311).

**UNVERIFIABLE: the exact BE211 ROM/IML signature verification procedure from the
pinned host source alone.** Device secure boot is visible: L `mld/fw.c:211–215`
prints **SecBoot CPU1/CPU2 Status**, and L `fw/dump.c:296–325` dumps IML/ROM
error/state and `WFPM_AUTH_KEY_0`. This is positive evidence of device-side
secure boot/authentication, not evidence that a `.ucode` suffix means unsigned
firmware. The host tree does not contain the SC ROM/IML verifier implementation,
algorithm, key policy, or a hardware observation of this device rejecting a bad
signature. I therefore do not certify those hidden internals, or infer them from
older-family loading code (`pcie/trans.c:972–1006`).

**Planning consequence:** use the unmodified vendor blob, preserve its loader and
section contents, implement the host's documented handoff, and instrument device
secure-boot status on ALIVE failure. Nothing in this path requires LogansOS to
obtain Intel's signing key or have Intel sign the host driver. Device verification
of vendor bytes would not by itself falsify the route; that F1 implication is
wrong. Actual ALIVE on the correct hardware remains untested, so this is not a
hardware pass or a proof of every device authentication condition.

## 6. BSD coverage / F5

**CONFIRMED for `iwx` at the named pins.** FB
`sys/dev/iwx/if_iwx.c:202–241` defines and lists AX200/AX201/AX210/AX211 IDs;
`:10238–10255` probes that table. There is no E340 entry. OB
`sys/dev/pci/if_iwx.c:11669–11688` likewise lists only `WL_22500_1` through
`WL_22500_18`; `:11691–11720` matches those. I resolved the symbolic constants
against OB `sys/dev/pci/pcidevs` (e.g. `:4917–4919`, `:6475`, `:7251`): none is
E340. Its `WL_22500_18` is 7740/AX211, not BE211. SC/WH/BE211 is not supported
by either of those **iwx** device tables.
[FB table](https://github.com/freebsd/freebsd-src/blob/4e4ae3cc74b0c0a4e9c08d2d250fc7445e7e1e74/sys/dev/iwx/if_iwx.c#L202),
[OB table](https://github.com/openbsd/src/blob/228a9ef5ec9d0fb5024c1cd1fc8a422e970b2da5/sys/dev/pci/if_iwx.c#L11669).

**WRONG if expanded to “no BSD source covers this device.”** FreeBSD also has a
separate LinuxKPI/imported iwlwifi tree: FB
`sys/contrib/dev/iwlwifi/pcie/drv.c:550–555` includes E340 → `iwl_sc_mac_cfg`
at line 552, and `:1070–1075` contains WH/BE211/AX221/BE213 entries.
[FB imported table](https://github.com/freebsd/freebsd-src/blob/4e4ae3cc74b0c0a4e9c08d2d250fc7445e7e1e74/sys/contrib/dev/iwlwifi/pcie/drv.c#L552).
That is source coverage, not proof of working FreeBSD hardware support or enabled
build configurations. It also derives from Linux, so it does not supply the
independent SC implementation the research wanted. Keep F5 as an independence
risk, with this narrower wording.

## 7. DMA sizing and the 2^32 bug

**CONFIRMED: RX dominates a Linux-like default allocation.** The missing 4 KiB
mapping can be resolved from raw code:

| Quantity | Fact and source at L |
|---|---|
| Base RBD count | WH uses `IWL_NUM_RBDS_EHT` (`cfg/rf-wh.c:18`), defined as `512 * 8 = 4096` (`iwl-config.h:382`). |
| SC RBD count | `iwl_trans_get_num_rbds()` doubles this for AX210 and later, hence **8192** (`iwl-trans.h:1164–1174`); probe stores it in `num_rx_bufs` (`pcie/trans.c:4294–4301`). |
| Default buffer size | `iwl-drv.c:2058–2065` leaves `amsdu_size` zero; `iwl-modparams.h:109–125` maps the default to 4K. `iwl-trans.h:313–341` maps that to **4096 bytes**. MLD selects it at `mld/mld.c:376`. |
| Nominal RX data | `8192 * 4096 = 32 MiB`. Actual pool accounting includes extra allocator buffers: `iwl-fh.h:558–560`, `pcie/rx.c:777–782,1144–1159`. It is not an exact 8192-allocation total. |
| RX descriptor storage | 16-byte free descriptor and 4-byte BZ+ completion descriptor (`pcie/internal.h:91–95,119–123`; selection at `pcie/rx.c:660–677`), times 8192 = **160 KiB per RX queue**; allocation at `:715–749`. |

**UNVERIFIABLE as a sufficient total: “arena ≥ ~40 MiB.”** It is a plausible
rough budget for a selected small/default configuration, not a derived upper
bound or hardware minimum. RX queue count, TX queue/slot counts, firmware/paging,
IML, PNVM, optional tracing and peak buffer ownership all matter. 8K and 12K
module choices are supported (`iwl-modparams.h:113–117`); the latter allocates
16 KiB per receive buffer (`iwl-trans.h:322–323,340–341`), making a universal
40 MiB claim plainly insufficient. A from-scratch driver needs its own bounded
allocation ledger and peak-lifetime calculation before fixing an arena size.

**WRONG: “must sit entirely below 4 GiB.”** L `pcie/trans.c:3784–3787` gives gen2
64-bit addresses; `:3878–3887` tries that DMA mask and falls back to 32 bits only
if needed. L `pcie/ctxt-info.c:13–40` retries allocations crossing a **2^32 boundary**;
it does not reject allocations whose starting address is above 2^32. A buffer can
live wholly within any permitted 4-GiB window. With an IOMMU, these restrictions
apply to the device-visible DMA address/IOVA, which need not equal CPU physical
memory. A low arena is a possible implementation choice, not a silicon demand.

**CONFIRMED: the boundary hardware bug, including an endpoint subtlety.**
L `pcie/internal.h:748–755` tests
`upper_32_bits(phys) != upper_32_bits(phys + len)` — the **end address**, not
`phys + len - 1`. Thus a TB ending exactly at a boundary is also problematic.
L `pcie/tx-gen2.c:86–92` says that the next TB may be accessed at the wrong
address. `:100–129` copies the offending TB to a workaround page and remaps it;
it does **not** split that TB as the findings say.
[Boundary helper](https://github.com/torvalds/linux/blob/c3500c5ef648855b0063e763d3847688fe68711d/drivers/net/wireless/intel/iwlwifi/pcie/internal.h#L748).

The proposed §6.3 assertion on `base + len - 1` neither proves “below 4 GiB” nor
protects a last TB ending exactly at the next boundary. Use overflow-checked
**device-visible** ranges and the actual endpoint rule, or implement the
workaround. If a buddy allocator supplies one power-of-two contiguous allocation,
order 13 at 4 KiB/page is only 32 MiB; a 40 MiB request rounds up to order 14 /
64 MiB. Linux's separate coherent allocations do not demand one contiguous
40 MiB physical block. The shared fenced arena is a LogansOS design constraint.

## 8. ACPI, regulatory data and defaults / F4

**CONFIRMED: these `_DSM` functions exist; WRONG: SAR profiles are those `_DSM`
functions, or every function must be evaluated before Linux can start.**
L `fw/acpi.c:12–33` gives GUID
`F21202BF-8F78-4DC6-A5B3-1F738E285ADE` and expected response sizes.
L `fw/regulatory.h:134–149` supplies the function numbers:

| Function | Meaning |
|---|---|
| 0 | QUERY / supported-function bitmap |
| 1 | DISABLE_SRD |
| 2 | ENABLE_INDONESIA_5G2 |
| 3 | ENABLE_6E |
| 4 | REGULATORY_CONFIG |
| 5 | Unsupported/reserved in this driver |
| 6 | 11AX_ENABLEMENT |
| 7 | ENABLE_UNII4_CHAN |
| 8 | ACTIVATE_CHANNEL |
| 9 | FORCE_DISABLE_CHANNELS |
| 10 | ENERGY_DETECTION_THRESHOLD |
| 11 | RFI_CONFIG |
| 12 | ENABLE_11BE |
| 13 | ENABLE_11BN |
| 14 | ENABLE_UNII_9 |

L `fw/acpi.c:165–222` evaluates QUERY first, then only functions advertised as
valid and having a supported size. Individual read failures are skipped.
L `mld/regulatory.c:392–405,431–496` consumes the regulatory values for LARI;
L `fw/regulatory.c:447–475` consumes RFI and defaults to disabled if absent.
Function 2 appears in the generic ACPI cache, although the MLD LARI builder above
does not separately request it. This is not a requirement to invoke every entry
regardless of the platform bitmap.

**SAR uses named tables/methods:** WRDS for basic profiles; EWRD for extensions;
WGDS for geographic limits; WSSS/EWSS for standalone profiles. See L
`fw/acpi.c:612,728,824,899,980`, where those objects are obtained, and the
no-argument method evaluator at `:57–75`. PPAG and WTAS provide related antenna
gain/TAS data (`fw/acpi.c:1130,337`). They are not all functions under the above
_DSM GUID.

**CONFIRMED: UEFI first, ACPI fallback.** L `fw/regulatory.c:12–43,424–429`
implements `GET_BIOS_TABLE`: try `iwl_uefi_get_*`, then `iwl_acpi_get_*` on a
negative result. L `fw/uefi.c:1128–1208` gets equivalent DSM data from a validated
UEFI variable and records its source/revision; `:598–646` implements UEFI WRDS.
Trust/lock checks are part of that path; simply fabricating a variable is not an
equivalent implementation. A full AML interpreter is not the only platform-data
route in this pinned driver.

**CONFIRMED: absence is explicitly nonfatal in the normal Linux paths.**
L `mld/regulatory.c:35–106` says missing WRDS must not fail, permits missing EWRD
and WGDS, and logs unavailable tables. Runtime initialization zeroes profile state
(L `fw/init.c:25`); disabled profiles return positive 1 rather than a fatal error
(`fw/regulatory.c:289–300`), and `mld/regulatory.c:257–264` translates that into
success. Missing geographic SAR likewise skips the command (`:141–148`).
L `mld/regulatory.c:411–413,431–516` zero-initializes LARI fields, fills only
successfully retrieved values, and sends nothing when all relevant fields are
zero. This retains firmware/default behaviour rather than requiring AML data.
[Missing-SAR handling](https://github.com/torvalds/linux/blob/c3500c5ef648855b0063e763d3847688fe68711d/drivers/net/wireless/intel/iwlwifi/mld/regulatory.c#L48).

Thus **Linux can continue with firmware/NVM/default behaviour when these optional
inputs are genuinely absent**. That is a source-level fact, not a claim that this
particular OEM platform needs no limits. Ignoring tables that exist and impose
restrictions is different from the platform having no tables. The Zenbook's
actual AML/UEFI data, allowed channels/power, and behaviour with missing inputs
remain **UNVERIFIABLE** without extraction/hardware evidence. Replace “AML is a
hard dependency for every rung” with a platform-data/defaults audit and a
restricted initial channel/power plan. A BIOS screen photograph alone does not
supply the WRDS/WGDS payloads or establish regulatory/SAR compliance.

## Additional corrections encountered

1. **Bluetooth containment (§6.1) — WRONG and safety-relevant.** L
   **`drivers/bluetooth/btintel_pcie.c:45–54`** explicitly lists **E376** as
   Scorpious/Panther Lake-H484 PCIe Bluetooth. Its `:2854–2864` enables bus
   mastering and configures a 64-bit DMA mask with 32-bit fallback. The findings'
   assertion that this Bluetooth device is internal USB and therefore fenced
   through xHCI conflicts with both its own PCI inventory and this driver.
   Fence the actual Bluetooth PCI requester separately before enabling its DMA;
   do not treat the Wi-Fi or xHCI domain as covering it.
   [E376 table](https://github.com/torvalds/linux/blob/c3500c5ef648855b0063e763d3847688fe68711d/drivers/bluetooth/btintel_pcie.c#L45).
   Also write device 0x14 as `0x14` in any future Rust `sid(...)` call; decimal
   `14` names device 0x0e, not the proposed 00:14.3.
2. **“Control traffic goes through MEI because integrated” (§1.2) — WRONG.**
   The normal command path is the PCIe DMA/command queues described above.
   L `Kconfig:160–180` describes optional AMT/CSME cooperation, depends on
   `BROKEN`, and says it is useless when AMT does not use wireless. L
   `mei/iwl-mei.h:484–504` provides disabled-feature stubs. CNVi integration
   does not imply that host Wi-Fi commands require an MEI transport.
3. **Firmware fallback order (§2.3) — WRONG at this pin.** The loop decrements
   through **c109, c108, c107, c106, c105, c104, c103, c102**, including attempts
   for files that are not installed, and stops below c102 (L
   `iwl-drv.c:350–379`; `cfg/sc.c:68–69`). It never reaches c101 or legacy 101
   for this range. F `WHENCE:1333–1362` retaining older files does not make them
   supported by L. This also corrects the “eight blobs this configuration loads”
   phrasing: it is a list of shipped historical files, not the supported set.
4. **UHB versus 320 MHz (§1.4, §4.5) — WRONG conflation.** L
   `iwl-nvm-parse.c:339–341,367–369,1209–1215` uses UHB for the **6 GHz band**;
   320 MHz is a separate EHT width bit at `:915–919`. Enumerating 2.4/5/**6** GHz
   does touch UHB. Keep initial operation to 2.4/5 GHz if excluding UHB, and
   separately suppress wider-band/MLO capability advertising as intended.
5. **Short TFD “driver default” (§3.4) — WRONG reading.** L
   `fw/api/ctxt-info.h:23–24` says the hardware default short format is **not
   supported by the driver**. SC follows v2; do not translate the old header's
   default into the SC transport design.
6. **Four sections / API negotiation (§4.3, ladder) — WRONG generalization.**
   L `iwl-drv.c:1514–1534` allocates a dynamic `sec_counter`-sized section list;
   `pcie/ctxt-info.c:97–105` counts LMAC/UMAC/paging sections using separators.
   The old four-value section enum is not a four-section limit for modern
   images. Command versions come from file TLVs (`iwl-drv.c:1404–1422` and
   `fw/img.c:39–83`), not a negotiation performed by ALIVE. A pinned-image
   implementation can fix its supported versions, but must derive and check
   the version/capability requirements from that image.
7. **“cmdhdr status byte” and “PNVM checksum notification” discriminators —
   unsupported wording.** L `fw/api/cmdhdr.h:148–154` defines a generic
   **little-endian 32-bit status** payload, not a header status byte.
   L `fw/pnvm.c:24–40` logs a PNVM completion status; it does not identify that
   field as a checksum or reject a specific checksum value. Record actual
   per-command response/status contracts rather than promising those diagnoses.
8. **Kernel version “not inferable” — avoidable gap.** L repository-root
   `Makefile:2–5` says **7.4.0-rc5**. The platform-tag merge subject is not a
   reason to omit the version when the source tree provides it. The full SHA,
   not a guessed release, remains the reproducibility anchor.

## Recommendation after corrections

**Keep §8.4's ordering:** verify the existing USB Ethernet path on the Zenbook,
then run the MT7601U cold-lease path in the same hardware window if practical;
continue BE211 preparation in parallel. These are planning recommendations, not
new confirmations of either adapter's current hardware success or availability.
This dispatch did not rerun their network gates or re-audit all OPEN-THREADS state.

Revise the BE211 prerequisite work to these concrete outputs:

- Capture actual PCI/CSR MAC/RF identity and step before choosing the fixed image
  and requester IDs. Keep the verified c109 artifact/digest as the SC-A0/WH-B0
  candidate, with the covering licence and a separate Intel shipping decision.
- Design the loader from `iwl-drv.c` and v2 context-info code, including IML,
  **embedded PNVM**, SKU handling and PNVM completion. Instrument ROM/SecBoot
  status; do not make the project depend on creating a new firmware signature.
- Replace the alleged sub-4 GiB silicon prerequisite with a peak DMA allocation
  ledger, overflow-safe IOVA boundary checks and arena/IOMMU containment for
  **each** actual requester. Include the endpoint bug and Bluetooth correction.
- Extract/audit the actual platform's UEFI/ACPI data and missing-data defaults;
  do not assert that a complete AML interpreter, every DSM function, or a BIOS
  photograph is categorically required/sufficient for rung 1.
- Retain host byte-oracle work and silicon ALIVE/scan/association/lease gates.
  Host MLME reuse is supported by the reference, but no BE211 hardware gate has
  been passed by this research or this fact-check.

**Validation of this RETURN:** raw source comparison at the recorded commits;
actual firmware object fetched and SHA-256 checked; documented TLV framing checked
to EOF; both BSD device tables examined with numeric ID resolution; licence and
OSI category checked. No kernel build or QEMU test applies to this documentation
change. The remaining hardware and ROM-verifier uncertainties are explicitly
marked above rather than treated as passes.
