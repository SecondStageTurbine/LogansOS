<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: networking on the Lenovo 80E3 (G50-45)

**Status:** design and facts. No driver is built here. **Seat:** K. **Date:** 2026-12-13.

J.c. (via the PM, 2026-12-13): *"Let's make sure we have drivers for the WiFi for the laptop, the power brick comes in on
Monday."* The first powered run is Monday, and he wants the machine on the network.

**In one paragraph:**
- **The Wi-Fi card** is a **Qualcomm Atheros QCNFA335**, read from the base label J.c. photographed. Qualcomm calls
  this module **WB335**. It is an **AR9565** (`168c:0036`), a SoftMAC 802.11n 1x1 chip with Bluetooth on a separate
  USB function. Its Linux driver, `ath9k`, is **ISC-licensed**, and a PCI AR9565 **needs no firmware**. That makes it
  the most tractable internal Wi-Fi chip we could have been given. It is still a from-scratch SoftMAC radio driver:
  many cycles, none of which fit before Monday.
- **The wired port** is a Realtek chip of the `r8169` family. Its exact model is unconfirmed (see §1.2). It is a
  sibling of our RTL8125 driver, a small separate driver rather than a big one, but it isn't built.
- **For Monday:** J.c.'s **AX88179 USB Ethernet adapter**, on a small hub in the USB 3.0 socket together with the
  boot stick. The product image already brings it up at boot (`boot-eth0`). The adapter has taken a real lease on
  silicon before. Today the same image took a lease in QEMU with the adapter behind a hub on xHCI.
- **The first photo** now names every network function (§4), which settles the wired chip and the Wi-Fi card's
  subsystem.

## 1. The hardware

### 1.1 Wi-Fi: QCNFA335 = AR9565 (`168c:0036`)

- **The card:** QCNFA335, from the base label (J.c., 2026-12-13, relayed by the PM): "Contains Transmitter Module:
  FCC ID: PPD-QCNFA335, IC: 4104A-QCNFA335". The serial number in
  that photo is not recorded anywhere. QCNFA335 is Qualcomm Atheros's half-size mini-PCIe **WB335** module.
- **The PCI ids, read raw from Linux** (`torvalds/linux` at `09a36f3815fa`, committer date 2026-12-12T18:30:45-08:00):
  - `drivers/net/wireless/ath/ath9k/hw.h:57`: `#define AR9300_DEVID_AR9565 0x0036`.
  - `drivers/net/wireless/ath/ath9k/pci.c:770-772`: `/* PCI-E AR9565 (WB335) */ { PCI_VDEVICE(ATHEROS, 0x0036),
    .driver_data = ATH9K_PCI_BT_ANT_DIV }`. The source itself names the WB335 card.
  - The same table has subsystem-specific entries for `168c:0036`. Two are Lenovo's, `17aa:3026` and `17aa:4026`
    (`pci.c:747-756`), and both carry `ATH9K_PCI_AR9565_2ANT | ATH9K_PCI_BT_ANT_DIV`. Several other vendors' entries
    carry `ATH9K_PCI_AR9565_1ANT`. They sit inside `#ifdef CONFIG_ATH9K_PCOEM` (`pci.c:316` onward).
  - **The subsystem id decides the antenna configuration** (one shared antenna or two, with Bluetooth). The card's
    subsystem is unknown until the first photo; §4 prints it.
- **Bluetooth:** on this combo card Bluetooth is a USB function, not part of the PCI device. It needs the AR3012
  `ar3k/*.dfu` firmware (`linux-firmware` `WHENCE`, "Licence: Redistributable. See LICENCE.atheros-firmware"). It is
  out of scope here.

### 1.2 Wired: a Realtek `r8169`-family chip, exact model unconfirmed

**I couldn't read Lenovo's own pages from this session.** `psref.lenovo.com`, `pcsupport.lenovo.com` and the copy of
the hardware maintenance manual are all refused by the network policy. A search summary says Lenovo's G50 spec lists
"10/100M or 100/1000M" Ethernet by model. That is a summary, not a primary read, and it is recorded as such.

The two candidates are both `r8169`-family Realtek PCIe chips (Linux `drivers/net/ethernet/realtek/r8169_main.c` at
`09a36f3815fa`, read raw):
- **Fast Ethernet: RTL8101/8102/8103/8105/8106 family, `10ec:8136`.** The id table entry is
  `{ PCI_VDEVICE(REALTEK, 0x8136), .driver_data = RTL_CFG_NO_GBIT }` (`:269`). The RTL8106E is identified by its TxConfig
  XID: `{ 0x7c8, 0x448, RTL_GIGA_MAC_VER_39, "RTL8106e", FIRMWARE_8106E_1 }` (`:230`).
- **Gigabit: RTL8111/8168 family, `10ec:8168`** (`:273`).

**The first photo settles it** (§4): the `pci: network` line gives the device id, the subsystem and the revision.
Nothing needs J.c. to open the machine for this.

## 2. Each candidate: driver, MAC type, firmware, size

| Chip | Linux / BSD driver | Type | Firmware, and may we ship it? | Our driver: size in our terms |
|---|---|---|---|---|
| AR9565 (QCNFA335) | Linux `ath9k` (ISC); FreeBSD `ath(4)` with the `ath_hal` AR9300 HAL (ISC) | **SoftMAC.** The host runs 802.11 MLME, rate control and crypto (or loads keys into the chip's key cache) | **None for a PCI card.** `ath9k` asks for an EEPROM file only for platform devices (`init.c:535-641`); a PCI card's calibration is on the card. `linux-firmware` has an `ath9k_htc` (USB) entry but none for PCI `ath9k` | **Large and many-cycle.** Depth: PCI bind → wake and reset → read calibration (EEPROM or OTP) → init values, PHY and RF programming, calibration → the AR9003 RX/TX status rings → scan → our existing MLME → our existing WPA → DHCP. The relevant Linux files total about **29,400 lines** (`hw.c`, `mac.c`, `calib.c`, `ar9003_*.c`, `ar9565_1p{0,1}_initvals.h`, plus the driver glue `init.c`, `main.c`, `recv.c`, `xmit.c`, `beacon.c`, `pci.c`, `eeprom.c`; counted at `09a36f3815fa`), and much of it serves other AR9003 chips. **Host-testable:** EEPROM/OTP parsing, the init-value tables, descriptor and status-ring formats, and our MLME and WPA (already tested). **Machine only:** wake/reset, RF and calibration, the first beacon received, the first frame acknowledged. Expect a long blind loop, each cycle needing J.c.'s photos |
| RTL8106E / RTL810x (`10ec:8136`) | Linux `r8169` (GPL-2.0: principle only); FreeBSD `re(4)` and OpenBSD `re(4)` (BSD) | NIC | `rtl_nic/rtl8106e-1.fw` / `-2.fw`, a PHY patch. "Licence: Redistributable. See LICENSE.r8169" (`linux-firmware` `WHENCE:3929`). In `r8169` a failed firmware load is not fatal (`rtl_request_firmware`, `r8169_main.c:2905-2927`) | **Small; a sibling of `rtl8125`.** It shares the XID decode, the 16-byte descriptor format, the polled service, the storm detector and the DMA containment. New: its own start sequence and register differences (the older interrupt registers, the 10/100 PHY), plus an XID allow-list entry. A few cycles; the descriptor and XID logic are host-testable with our existing oracles |
| RTL8111/8168 (`10ec:8168`) | the same | NIC | Several `rtl_nic/rtl8168*.fw` by revision, same licence | As above, gigabit |
| MT7601U (J.c.'s USB dongle) | ours, `kernel/src/drivers/usb/mt7601u/` | SoftMAC (USB) | `mediatek/mt7601u.bin`, "Licence: Redistributable. See LICENCE.ralink-a-mediatek-company-firmware" (`WHENCE:1774-1781`) | Built (see §3) |
| AX88179 (J.c.'s USB Ethernet) | ours, `cdc_ecm.rs` and `boot_eth0.rs` | NIC (USB, CDC-ECM) | none | Built (see §3) |

### 2.1 The licence, file by file (AR9565)

Each file's header was read raw at `torvalds/linux` `09a36f3815fa` (2026-12-12).

**ISC** (the "Permission to use, copy, modify, and/or distribute…" notice), every file we would read or borrow from:
- `ath9k/`: `hw.c`, `mac.c`, `calib.c`, `eeprom.c`, `init.c`, `main.c`, `recv.c`, `xmit.c`, `beacon.c`, `pci.c`,
  `gpio.c`, `btcoex.c`;
- `ath9k/` AR9003: `ar9003_hw.c`, `ar9003_mac.c`, `ar9003_phy.c`, `ar9003_calib.c`, `ar9003_eeprom.c`,
  `ar9003_paprd.c`, `ar9003_rtt.c`, `ar9003_mci.c` (Bluetooth coexistence, 1,583 lines), `ar9003_aic.c` (antenna
  isolation, 598 lines);
- `ath9k/` headers and tables: `ar9003_mac.h`, `ar9003_phy.h`, `reg.h`, `ar9565_1p0_initvals.h`,
  `ar9565_1p1_initvals.h`;
- the shared `ath/`: `hw.c`, `key.c`, `main.c`, `ath.h`, `regd.c` and `regd_common.h` (the regulatory tables).

**Not ISC:** **`net/mac80211/` is `GPL-2.0-only`** (`mlme.c`'s SPDX line). `ath9k` leans on mac80211 for the 802.11
state machine, rate-control framework, aggregation sessions and power save. None of that can be copied; we supply our
own (§2.2).

So under the survey rule (ISC is on the vendoring list) the `ath9k` hardware layer may be read closely and ported,
keeping the copyright and notice and recording the upstream URL and commit under `third_party/`. Whether to port or
rewrite is the build THINK's decision.

### 2.2 What `main` has for the 802.11 side, and what's missing

From the MT7601U lane (W0, W0b, W2, CB-5a). `iwl` is the BE211's identity probe only, with no 802.11.

**What `main` has:**
- **Frames and the STA state machine:** `kernel/src/net/wifi/mlme_logic.rs` (566 lines, pure). It covers the
  management header, open and SAE authentication, the WPA2-PSK and WPA3-SAE RSN elements, the association request
  and response, EAPOL-in-data, data frames, and `mlme_next`, the STA state machine.
- **WPA3-SAE connect:** `sae_connect.rs` drives the whole sequence over an abstract `ConnectSeam` (management/EAPOL
  TX and RX, key install, CSPRNG). A new radio implements the seam, not the protocol.
- **Crypto,** all RustCrypto-backed and tested against published vectors (I-12), never round-trip:
  - `kdf.rs` (PRF, PTK, PMK);
  - `eapol.rs` (EAPOL-Key parse and MIC; vectors from IWD `unit/test-eapol.c`);
  - `keywrap.rs` (the GTK unwrap);
  - `ccmp.rs` (CCMP, which can run in software);
  - `bip.rs` (802.11w BIP in software);
  - `sae.rs` and `sae_sm.rs` (SAE H2E over P-256).
- **Tests:** these modules are mounted into `tools/ai-ops-tests` (`lib.rs:119-161`) and run against hand-laid frame
  fixtures. That crate has 267 tests, the WPA and MLME KATs among them.
- **Proven on silicon:** WPA2 association with the MT7601U (OT-27). Not yet a cold `wlan0` lease (OT-39).

**Missing for the AR9565** (each is our own code, since mac80211 is GPL):
- **A chip-independent scan and BSS layer.** Beacon and probe-response parsing, channel dwell and BSS selection live
  inside the MT7601U driver today (`mt7601u/mod.rs:3180`). They need lifting into `net/wifi` so a second radio can
  share them.
- **HT (802.11n).** `AssocReqParams` carries SSID, rates, capability, listen interval and the RSN element, but no HT
  Capabilities element. Without it the AR9565 associates at legacy 802.11g rates. HT is a later rung; legacy rates are
  enough for a first lease.
- **Rate control:** none (mac80211 has minstrel). A fixed rate with a simple fallback is enough for rung 1.
- **Aggregation (A-MPDU, Block Ack), power save, beacon-loss detection and roaming:** none. All optional for a first
  lease, and all left out of rung 1.
- **The regulatory domain:** the AR9565's EEPROM carries a regulatory domain code. The channel and power limits come
  from the ISC `ath/regd.c` tables. Rung 1 scans the 2.4 GHz channels 1 to 11 only, which every domain allows.

### Prior-art survey (the 2026-10-27 rule)

Each source was read raw (`curl` of `raw.githubusercontent.com`, or `git` for `linux-firmware`) at the commit named.
**The last commit to each file or directory could not be determined from this session:** `github.com`'s web feeds and
API are refused by the network policy here. The commit read and its date are given instead. All three upstreams
committed within the last day.

| Project | What it gives us | Licence | Read at (commit, committer date) | Fit |
|---|---|---|---|---|
| Linux `ath9k` | AR9565 id table, chip flags, AR9003 reset, calibration, init values | **ISC** (the files' headers, e.g. `pci.c:1-14`) | `09a36f3815fa`, 2026-12-12 | **The reference.** ISC is on our vendoring list, so code may be ported with the notice kept (`third_party/<name>/`, upstream URL and commit). A port of `ath9k` would still be a large adaptation to our kernel; the THINK for the build decides port versus rewrite |
| FreeBSD `ath(4)` + `ath_hal` AR9300 | A second complete AR9300-family implementation. `sys/contrib/dev/ath/ath_hal/ar9300/ar9300_attach.c` is "Copyright (c) 2013 Qualcomm Atheros", ISC | ISC (HAL) | `fc71b89d21ee`, 2026-12-13 | The cross-check for the register sequences; the same vendor's code |
| OpenBSD `athn(4)` | — | ISC | `0e4e76f4286b`, 2026-12-13 | **No AR9565.** `sys/dev/pci/if_athn_pci.c` lists AR5416 through AR9287 only |
| Linux `r8169` | RTL8106E XID, start sequence, firmware names | GPL-2.0: **principle only, nothing copied** | `09a36f3815fa`, 2026-12-12 | Facts and traps |
| FreeBSD `re(4)` | RTL8106E support (`if_re.c:236`, `RL_HWREV_8106E`) | BSD (with the original 4-clause advertising notice: read for principle) | `fc71b89d21ee`, 2026-12-13 | Cross-check |
| OpenBSD `re(4)` | RTL8106E (`sys/dev/ic/re.c:233`) | BSD | `0e4e76f4286b`, 2026-12-13 | Cross-check |
| `linux-firmware` | Firmware licences (`WHENCE`) | per file | `7d1d3d659ed5`, 2026-12-12 | The RTL8106E patch and the MT7601U blob are redistributable; AR9565 PCI has no firmware |
| Our `rtl8125` | The sibling driver to extend (XID, rings, polling, containment) | MPL-2.0 | Its last change on `main`: `c3fcd11e093d`, 2026-11-18T16:08:21Z (`git log -1 -- kernel/src/drivers/net/rtl8125*.rs`); read on `main` at `5397dd384`, 2026-12-13 | Prior art OpenBSD `rge(4)` (ISC) and `r8169`, already surveyed in its own header |

## 3. The cheap paths for Monday

### 3.1 The wired port

There is no driver on `main`, and `rtl8125` refuses every XID that is not an RTL8125 (`rtl8125_logic.rs:130-169`). The
chip is unconfirmed (§1.2), so nothing can be built for it before the photo. After the photo it is a small sibling
driver (§2), not something for Monday.

### 3.2 J.c.'s USB adapters

**AX88179 (USB Ethernet, CDC-ECM).** This is the Monday path.
- **On `main` and in the Lenovo run image:** `boot-eth0` is in `product` (`kernel/Cargo.toml:164, 177`). At boot it
  finds a bound CDC-ECM device and runs DHCP (`kernel/src/drivers/usb/boot_eth0.rs:44` onward). It runs after
  `ehci::init()` (`kernel/src/drivers/usb/mod.rs:355-367`).
- **Proven on silicon:** a real LAN lease and DNS through an AX88179 on an xHCI root port (BUILD-7.5-B;
  `docs/OPEN-THREADS.md` OT-10).
- **Proven today, in QEMU only:** the Lenovo run image (`cargo xtask iso --with-model … --usb-ehci`, at `5397dd384`),
  with QEMU's CDC Ethernet device behind a USB hub on xHCI. That is the Lenovo's layout with the stick and the adapter
  on one hub. QEMU 8.2.2 printed:
  - `cdc-ecm: binding vid=0525 pid=a4a2 … data_alt=1`;
  - `eth0: CDC-ECM device found …`;
  - `eth0: link up ip=10.0.2.15 router=Some([10, 0, 2, 2]) dns=Some([10, 0, 2, 3]) fence_refusals=0`.

  A hub child takes the same enumeration path to the class drivers as a root-port device
  (`kernel/src/drivers/usb/xhci.rs:1343-1619`, `offer_device` at `:1615`). QEMU 8.2.2 was used because the scratch
  QEMU 10.2.3 build has no user-mode networking.
- **Never proven:**
  - (a) Behind a hub on silicon.
  - (b) On this AMD machine's xHCI.
  - (c) **On EHCI at all, not even in QEMU.** EHCI hands devices to the class drivers (`ehci.rs:1321`) and CDC-ECM's
    data path is the generic `host::Pipe` (`cdc_ecm.rs:35`, `:547-806`), so the code path exists. But QEMU's CDC
    device is full-speed, which EHCI can't take, so it can't be exercised here.
  - (d) The OT-77(a) posture: ASIX vendor init keyed on the vendor id alone.
- **What the run needs:** a small USB hub in the **USB 3.0 socket** with the boot stick and the AX88179 both in it,
  the adapter **plugged in before power-on** (`boot-eth0` runs once, at boot), and a cable to a router that serves
  DHCP. The lease shows on screen as `eth0: link up ip=… router=… dns=…`, mirrored by the progress console like every
  kernel line.

**MT7601U (USB Wi-Fi dongle).** Not for Monday.
- **On `main`:** the driver, our MLME and WPA (`kernel/src/net/wifi`, `kernel/src/net/wpa`). It is **not in the
  product image**: the `mt7601u` feature is in no image list, and xtask stages its firmware only for the bare-metal
  scenario images (`tools/xtask/src/main.rs:13512-13597`).
- **It is xHCI-only:** 38 xHCI-specific references in `kernel/src/drivers/usb/mt7601u/mod.rs`, so it couldn't use the
  EHCI sockets.
- **Proven on silicon (OptiPlex):** cold firmware upload, a 12-BSSID scan, and association (OT-27).
- **Never proven on silicon:** the cold `wlan0` DHCP lease (OT-39).
- **What the Lenovo image would need:** the `mt7601u` feature, the firmware module staged into the image, credentials
  at boot, and the `wlan0` bring-up. That is a new image variant and a never-proven lease, so not Monday.

### 3.3 Seeing why it failed, and the fallback ladder (relay 877 item 4)

**The honest answer first: Monday may end with photos and no lease.**
- The adapter path has never run behind a hub on silicon, on this AMD xHCI, or on EHCI.
- The internal NICs have no driver.
- The MT7601U is not in the image.
- **Without a change, the photos would not say why it failed** (below).

#### a. What reaches the screen today

The progress console draws every kernel line (`serial_println!`) until the desktop takes the framebuffer
(`kernel/src/drivers/fb/progress.rs:1-5`; stopped at `kernel/src/main.rs:1111-1113`). `usb::init`, and with it
`boot-eth0`, runs at `main.rs:830`, after the console starts (`:746`). **Every stage prints a line, and every line is
drawn.** These are the lines from today's QEMU run of the Lenovo image with the adapter behind a hub:

| Stage | Line(s) | Source |
|---|---|---|
| Controller and ports | `xhci: census …`, `xhci: running — scanning N ports`, `xhci: portsc[N] … ccs=…` | `xhci.rs` |
| The hub | `xhci: hub slot=… vid=… pid=… downstream_ports=…`, `xhci: hub slot=… port=… connected …; resetting` | `xhci.rs` |
| The adapter enumerated | `usb: enumerated port=… slot=… speed=… vid=0b95 pid=1790 class=…` (an AX88179: `0b95:1790`, read raw from Linux `drivers/net/usb/ax88179_178a.c:1881` at `09a36f3815fa`) | `usb/mod.rs:248` |
| The CDC-ECM bind | `cdc-ecm: binding vid=… config=… data_alt=1 …`, `cdc-ecm: up mac=…`, `usb: device vid=… pid=… claimed by 'cdc-ecm'` | `cdc_ecm.rs`, `usb/mod.rs:279` |
| eth0 found, or not | `eth0: CDC-ECM device found mac=…`, or `eth0: no device (no CDC-ECM/AX88179 bound); boot continues` | `boot_eth0.rs` |
| Link | `cdc-ecm: link notification connected=…`, or `eth0: no link after bounded settle; boot continues` | `cdc_ecm.rs`, `boot_eth0.rs` |
| The lease | `eth0: dhcp discover attempt=N/4 …`, `eth0: dhcp attempt=N ended state=… offer=… ack=…`, then `eth0: link up ip=… router=… dns=… fence_refusals=…` or `eth0: no lease after 4 bounded attempts; … offer=… ack=… fence_refusals=…` | `boot_eth0.rs` |

**But none of them stays on screen long enough for a photo:**
- After the lease attempt, the boot goes on to SMP bring-up and the model preload, and dozens of lines scroll the
  `eth0:` block away. In today's QEMU log, more than 40 lines followed the lease line.
- The product image has no evidence hold. `boot-evidence-holds` is not in `PRODUCT_IMAGE_KERNEL_FEATURES`
  (`tools/xtask/src/main.rs:9548-9551`), and `iso --with-model` takes only `--boot-time` and `--usb-ehci`
  (`:10054-10075`). So the `usb-summary` block prints and the desktop replaces it at once (`main.rs:1076-1081`).
- After the desktop starts nothing shows the result either:
  - the eth0 status line in `init::boot_frame` is drawn only after `neo-init` exits (`main.rs:1147`);
  - the setup menu's Network page needs `net-info`, which is not in the product image.

**Proposed code, its own small commit and review, not on #234:**
- **C1. `boot_eth0::evidence_summary()`** at the evidence point, beside `rtl8125::evidence_summary()`
  (`main.rs:1084`), which already re-prints the RTL8125's lines for this same reason. It prints:
  - the status line (`eth0: link up ip=…` / `no lease` / `no link` / `no device`);
  - the stage reached;
  - the adapter's `vid:pid` and route (xHCI root port, hub port, or EHCI);
  - the DHCP counts (attempts, offers, acks) and the I/O counters (`urb_completed`, `tx_complete`,
    `fence_refusals`);
  - for `no device`, every USB device enumerated with what claimed it. That separates "adapter not seen" from "seen
    but not bound".
- **C2. A hold in the Lenovo run image.** A new `iso` flag (for example `--evidence-holds`) that adds
  `boot-evidence-holds`.
  - The existing input hold then keeps the summary up to 30 s (`usb/mod.rs:471-483`), because this laptop's keyboard
    and touchpad aren't USB.
  - It's an xtask change (`GATE_PATHS`), so the PR is full-alone.
  - The workflow and the runbook would name the flag.
- **If C1 and C2 don't land before Monday**, the fallback is a **phone video of the screen from power-on to the
  desktop**. The lines are drawn; they only scroll. Frames of a video are photos of the screen.

#### b. The fallback ladder

Each rung is something J.c. can do at the machine with what he has: the stick, the AX88179, a hub, a cable, the
router. For each, the line (from C1's summary, or the video) that says to move to the next rung.

| Rung | Setup | Proven? | Move on when the screen says |
|---|---|---|---|
| 1 | The hub in the **USB 3.0 socket**, holding the stick and the adapter. Adapter in before power-on. Cable to the router; its link light on | The stick and adapter behind a hub on xHCI: QEMU only (today). The adapter's lease: silicon, on a root port | `eth0: no device` with no `usb: enumerated … vid=0b95` → the hub or adapter wasn't enumerated: rung 2. `… claimed by` missing for the adapter → the bind failed: stop and photograph (trap N12, OT-77(a)). `no link` → check the cable and the link light, then rung 3. `no lease … offer=0` → rung 3. `offer>0 ack=0` → rung 3, then a different router port |
| 2 | **The adapter directly in the USB 3.0 socket, the stick in a USB 2.0 socket** | **This is the layout proven on silicon:** the adapter on an xHCI root port (BUILD-7.5-B). Booting from a USB 2.0 socket is the firmware's job: it loads Limine, the kernel and its modules into memory, and the kernel needs nothing more from the stick. **Not proven on this laptop:** whether its firmware boot menu lists the stick in a USB 2.0 socket. If the F12 menu doesn't show it, this rung is out | The F12 menu doesn't list the stick → stay on rung 1 or 3. `eth0: no device` → the adapter on this machine's xHCI isn't enumerating: photograph `usb-summary` and the `xhci:` lines; that's the next image's work. `no link` / `no lease` → rung 3 |
| 3 | **A second boot** of the same rung, then a different router port or cable | — | The same line twice → it isn't transient: stop. The photos or video are the evidence for the next image |
| — | The adapter in a USB 2.0 socket (EHCI) | **Never run, not even in QEMU** (§3.2 (c)) | Only if rungs 1 and 2 both fail to enumerate the adapter. `ehci: … port N … high-speed` then no `cdc-ecm: binding` → expected; not a fix for Monday |

#### c. What the photos must contain to make the next image conclusive

If Monday ends without a lease, these make the next build a fix rather than a guess:
1. The identity lines: `build: id=…`, `cpu:`, `fb:`, and every `pci: network …` line (the Wi-Fi card's `subsys=`
   and the wired chip).
2. C1's summary (or the video frames) for each rung tried: the stage reached, the adapter's `vid:pid` and route, and
   the DHCP and I/O counts.
3. The `usb-summary` block: the controllers, which one was chosen, and the EHCI controllers' state.
4. Written down by J.c. for each rung: which socket held the stick, which held the adapter, whether a hub was used,
   whether the adapter's link light was on, and which router port it was in.

## 4. The first photo names every network function

**This was missing, and is now added to the run image** (PR #234, commit `4e364f633`, a separate small commit for its
own re-check):
- `scan_network_devices` logged only virtio-net, so the Wi-Fi card (class `0x0280`) and an unknown wired chip left no
  line. `rtl8125` prints only `absent`, and `iwl` is not in the product image.
- Now each network-class function without a driver prints one line:

      [ kernel ] pci: network BB:DD.F vendor=0x.... device=0x.... subsys=0x....:0x.... class=0x...... rev=0x..

- `net::init` runs after the progress console starts mirroring (`kernel/src/main.rs:828` vs `:746`), so the line is on
  the screen.
- QEMU with an `e1000e` and an `rtl8139` printed `pci: network 00:02.0 vendor=0x8086 device=0x10d3 …` and
  `pci: network 00:03.0 vendor=0x10ec device=0x8139 subsys=0x1af4:0x1100 class=0x020000 rev=0x20`.

**What the Lenovo photo should show:**
- `vendor=0x168c device=0x0036 class=0x028000`, the Wi-Fi card, with its `subsys=`, which picks the antenna
  configuration (§1.1);
- `vendor=0x10ec device=0x8136` or `0x8168` with `class=0x020000`, the wired chip.

## 5. Traps and discriminators

| # | Trap | Source (principle) | Discriminator |
|---|---|---|---|
| N1 | The AR9565 is asleep: register reads return garbage until the chip is forced awake | `ath9k` `hw.c` (power/wake) | Log the silicon revision read after wake; a value other than AR9565's is "not awake" |
| N2 | The wrong antenna / Bluetooth-coexistence configuration (1-antenna vs 2-antenna, shared with BT) leaves RX deaf | `pci.c` subsystem flags (`ATH9K_PCI_AR9565_1ANT/2ANT`, `BT_ANT_DIV`) | The photo's `subsys=` mapped through the table; log the configuration chosen |
| N3 | The radio is switched off: the IdeaPad's airplane key (via the embedded controller) or a hardware GPIO | Linux `ideapad-laptop`, `ath9k` rfkill GPIO (principle) | Log the GPIO rfkill state and the EC's radio state before scanning; "no beacons, rfkill on" is this trap |
| N4 | Calibration in OTP, not EEPROM, and possibly compressed | `ar9003_eeprom.c` (restore from EEPROM, then OTP) | Log which source was used and its checksum |
| N5 | AR9003 RX and TX completion come through separate status rings, not inline descriptors | `ar9003_mac.c` | Host oracles for the status-ring formats before the first run |
| N6 | PCIe ASPM / L0s hangs | `ath9k` ASPM handling (principle) | Run with ASPM off first (as `rtl8125` trap 7); log the link-control state |
| N7 | Weak or no TX without calibration and power tables | `ar9003_calib.c`, `ar9003_paprd.c` | Probe responses and ACK counts against a known AP |
| N8 | Key cache vs software CCMP | `ath9k` key cache (principle) | Start with software CCMP (`net/wpa/ccmp.rs`); log decrypt counters |
| N9 | The RTL8106E's XID is refused by the RTL8125 allow-list | `rtl8125_logic.rs:130-169`; `r8169_main.c:230` | The photo's device id and the XID line on first bind |
| N10 | The RTL8106E PHY patch is missing | `r8169_main.c:2905-2927` (non-fatal there) | Link comes up at 100 Mb/s without it; log `phy_fw=absent` |
| N11 | The USB adapter is plugged in after boot and never brought up | `boot_eth0.rs` (runs once) | `eth0: no device …` on screen; the runbook says plug in before power-on |
| N12 | Adapter behind a hub on silicon, or on this AMD xHCI, behaves differently from QEMU | §3.2 | The `cdc-ecm:` and `eth0:` lines; `eth0: dhcp discover attempt=N/4` with no `link up` points at the wire or the router, `no device` at enumeration |
| N13 | The AX88179 in a USB 2.0 (EHCI) socket | §3.2 (never exercised) | Use the USB 3.0 socket and hub. If tried on EHCI, the `ehci:` lines show whether it enumerated |
| N14 | **Bluetooth coexistence:** the AR9565 shares its radio with the card's Bluetooth through MCI and antenna-isolation calibration (`ar9003_mci.c`, `ar9003_aic.c`, `btcoex.c`). If MCI is set up wrongly, or left in the firmware's state, Wi-Fi TX can be blocked or garbled while Bluetooth is idle | `ath9k` MCI/AIC (ISC) | Rung 1 leaves Bluetooth unpowered (no BT driver) and logs the MCI configuration bits read at reset. "TX completes but no ACKs on a clean channel" with MCI enabled points here |
| N15 | **No IOMMU:** nothing stops the card's DMA from reaching any physical page except our own discipline | PL rule 2026-12-04; `dma: isolation=no-iommu` on this machine | Every ring and buffer from the fenced arena, every address a `FencedDmaAddr`; log `fence_refusals=` (must be 0), as `rtl8125` and the USB path do |

## 6. Fault containment (I-14) for the drivers to build

The same posture as `rtl8125` rung 1, for both the wired sibling and the AR9565 driver:
- **(a) Lock isolation.** One device lock at `lock_order::NET_DRIVER`, above the AI-governance band. It's never held
  across anything but the device's MMIO and the arena span table. Rung 1 runs **polled**: IMR zero and INTx disabled,
  so there is no ISR to take any lock. Interrupts come later, with an ISR that only acknowledges and defers.
- **(b) Liveness.** A per-pass budget in the service path. A storm detector masks a status bit that re-asserts with no
  progress. Every wait is bounded, so a wedged ring reports and refuses. The governance kill-switch path is untouched.
- **(c) DMA.** Every ring and buffer comes from the fenced arena, every address given to the chip is a `FencedDmaAddr`,
  and bus mastering is granted after the rings are programmed. **This machine has no IOMMU**: the first boot prints
  `dma: isolation=no-iommu`, and the runbook expects `dmar=false ivrs=false`. Under the PL's 2026-12-04 rule a driver
  may run its DMA under (c1) alone there, with the plain notice already shown. We claim the full I-14 guarantee only
  where (c2) exists.

## 7. The plan

1. **Before Monday, if they can land:** C1 (the eth0 summary at the evidence point) and C2 (the evidence hold in the
   Lenovo image), §3.3 a. Otherwise J.c. films the screen.
2. **Monday:** the ladder in §3.3 b, starting with the AX88179 on a hub in the USB 3.0 socket with the stick,
   plugged in before power-on, cable to the router. Expected on screen: `eth0: link up ip=…`. The same photos name the Wi-Fi card's subsystem and the wired
   chip (§4). If the lease doesn't come, traps N11-N13 say where.
3. **Next build: the wired port**, a sibling of `rtl8125` for the chip the photo names. It is small, reuses
   `rtl8125_logic`, runs polled with arena DMA (no IOMMU), and the XID decode gets host oracles. It gives the machine
   a native wired link without the adapter.
4. **Then: the AR9565 Wi-Fi driver**, behind its own THINK:
   - port versus rewrite of `ath9k`'s ISC code;
   - the init-value tables and calibration as host-tested data;
   - our existing MLME and WPA on top, starting with software CCMP;
   - traps N1-N8 pre-seeded.

   This is the long one: SoftMAC radio bring-up on blind hardware, each cycle a photo round with J.c.

**Nothing here needs J.c. to look at the machine before Monday.** The first photo gives every id we need. For the run
itself he needs a small USB hub, the AX88179, and an Ethernet cable to the router.
