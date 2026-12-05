<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Intel Wi-Fi firmware (OT-131, the Zenbook's BE211)

Shipped under J.c.'s rule of 2026-12-05 (CLAUDE.md, "Intel Wi-Fi firmware may be shipped").

| File | Source | Bytes | SHA-256 |
|---|---|---|---|
| `iwlwifi-sc-a0-wh-b0-c109.ucode` | `linux-firmware` `intel/iwlwifi/iwlwifi-sc-a0-wh-b0-c109.ucode` | 2140784 | `fe8e4cd484c6bfc402a4ef10c1fd6be31f5cc0067665ebe33c066f2f1dabddc8` |
| `LICENCE.iwlwifi_firmware` | `linux-firmware` `LICENSES/LICENCE.iwlwifi_firmware` | 2046 | `16d5040c7cf851fc693b7542e20870935b99802533ea1bfd231c377a2305e5c5` |

- **Pin:** `https://gitlab.com/kernel-firmware/linux-firmware` commit
  `f567178d07c4873df35be4c7ae6bf2f3d289e860` (committed 2026-12-04). Its `WHENCE` lists this file as
  version `109.b165461c.0` under `LicenseRef-LICENCE.iwlwifi_firmware`.
- **Fetched raw** with `curl` from `…/-/raw/<commit>/<path>`. The digests above were checked
  against the relay-492 fact-check's independent fetch. `SHA256SUMS` holds them; verify with
  `sha256sum -c SHA256SUMS` in this directory.
- **Licence:** binary redistribution only, without modification. The full text is kept here and
  must ship with the file in any image that carries it. Never modify, disassemble or decompile
  the file.
- **Which hardware:** Intel SC MAC A-step with WH RF B-step, not CDB. This is the BE211 in the
  Zenbook S14, if the identity probe (OT-131 item 1) reads `PINNED-IMAGE-MATCHES` there.
- **Loading:** only behind the BE211 driver's feature. No kernel or image references this file
  yet, so no image carries it. `tools/iwl-logic-tests` reads it on the host to check the
  container parser.
