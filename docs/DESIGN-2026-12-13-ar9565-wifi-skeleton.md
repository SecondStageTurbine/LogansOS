<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DESIGN (skeleton): the AR9565 Wi-Fi driver for the Lenovo 80E3, the 802.11 side

**Status:** skeleton. No build. It states only what the sources below show, and marks what they don't.
**Seat:** R (the 802.11 side). **Date:** 2026-12-13.
**Read first:** Seat K's `docs/THINK-2026-12-13-lenovo-80e3-network.md` (branch `claude/lenovo-network-think`).
Seat K owns the machine and the run, and this note doesn't repeat that THINK. Its hardware identification (§1.1),
licence survey (§2.1), the gap list for the 802.11 side (§2.2), traps N1-N15 (§5) and fault containment (§6) stand
as written. This note adds what the scan layer's step 3 needs to decide, plus the 802.11-side traps.

**Sources.** All read raw (`curl` of `raw.githubusercontent.com`) from `torvalds/linux` at `09a36f3815fa`, the
commit Seat K's THINK uses: `drivers/net/wireless/ath/ath9k/` `ar9003_mac.h`, `ar9003_mac.c`, `mac.h`, `reg.h`,
`hw.h`, `hw.c`, `recv.c`, `common.c`, `calib.c`, `ar9003_calib.c`, `ar9003_eeprom.c`, `btcoex.c`, `btcoex.h`,
`init.c`, `pci.c`, `main.c`, `ar9003_phy.c`. Every one carries the ISC notice (THINK §2.1). Line numbers below are at that commit. Nothing is
copied here; the facts are restated in our words.

## 1. How the AR9565 reports received frames and signal strength

This decides the shape of step 3's `ScanRadio` trait (`Plans/NOTE-2026-12-13-wifi-scan-bss-layer.md` §2.4).

**The receive model is "EDMA": a pool of buffers, not a descriptor ring.**
- The AR9003 family, the AR9565 included, has `ATH9K_HW_CAP_EDMA` (`hw.c:2590`).
- The host hands the chip a whole receive buffer by writing the buffer's DMA address into one of two FIFO
  registers: `AR_HP_RXDP` (`0x0074`) for the high-priority queue or `AR_LP_RXDP` (`0x0078`) for the low-priority
  one (`reg.h:176-177`; `ath9k_hw_addrxbuf_edma`, `ar9003_mac.c:484-491`).
- The FIFOs hold 16 (high) and 128 (low) buffers (`ATH9K_HW_RX_HP_QDEPTH` / `_LP_QDEPTH`, `hw.h:198-199`).
- **Not established from these files:** which received frames the chip puts on the high-priority queue rather
  than the low. Linux fills both and services both. The build THINK must find this before it sizes the queues.

**Each buffer starts with the chip's status, and the frame follows it.**
- The status is `struct ar9003_rxs`: 12 little-endian 32-bit words, 48 bytes (`ar9003_mac.h`). Its length is the
  capability `rx_status_len = sizeof(struct ar9003_rxs)` (`hw.c:2597`).
- The 802.11 frame starts at buffer offset 48 (`recv.c:863`).
- The chip is told the usable length as the buffer size minus the status length (`ath9k_hw_set_rx_bufsize`,
  `recv.c:206-207`). Linux sizes a buffer at half the maximum MPDU plus the status (`recv.c:278-279`).
- The host zeroes the status area before handing a buffer back (`recv.c:127`). That zeroing is what makes the
  "done" bit trustworthy.

**A buffer is complete when** (`ath9k_hw_process_rxdesc_edma`, `ar9003_mac.c:494` onward):
- `status11` bit 0, `AR_RxDone`, is set (`mac.h:562`);
- the descriptor ID in `ds_info` bits 31:16 is `0x168c` (`AR_DescId`); otherwise the buffer is invalid;
- `ds_info`'s TxRxDesc and CtrlStat bits are clear; otherwise it isn't a receive status yet.

Then:
- the frame length is `status2` bits 11:0 (`AR_DataLen`, `mac.h:532`);
- "frame OK" is `status11` bit 1 (`AR_RxFrameOK`, `mac.h:563`). When it's clear, the error bits say whether it
  was a CRC, decrypt, MIC or PHY error;
- `status2`'s `AR_RxMore` marks a frame continued in the next buffer;
- Linux drops a frame whose length exceeds the buffer minus the status (`recv.c:844`).

**Signal strength:**
- The combined RSSI is `status5` bits 31:24 (`AR_RxRSSICombined`, `mac.h:555-556`). Per-chain values are in
  `status1` (control channel) and `status5` (extension channel).
- **It is relative to the noise floor, not dBm.** Linux reports `signal = ah->noise + rs_rssi` (`common.c:272`).
  `ah->noise` comes from the per-channel calibrated noise floor (`ath9k_hw_getchan_noise`, `calib.c:65`, set in
  reset at `hw.c:1894`). A value of `-128` is "no measurement" (`ATH9K_RSSI_BAD`, `hw.h:75`; `common.c:236`).

**Interrupts:** `AR_ISR_HP_RXOK` (bit 0) and `AR_ISR_LP_RXOK` (bit 1) (`reg.h:182-183`), with `RXERR` counted as
low-priority completion (`ar9003_mac.c:258-262`). `RXEOL` and `RXORN` report a FIFO that ran dry and an overrun
(`hw.c:939`, `recv.c:1232-1233`). Rung 1 is polled (THINK §6 (a)), so it reads the head buffer's `AR_RxDone`
instead.

**Consequence for step 3's trait.** This is the same shape as the MT7601U's USB bulk-in pool: buffers handed to
the device, completions found by polling, the frame at a fixed offset behind a chip-specific header. So the
two-call trait in the scan note fits both chips unchanged:
- `tune(channel)`;
- `dwell(step, sink(frame, rssi))`, where the driver drains completed buffers during the dwell and calls the sink
  with the frame slice at offset 48 and the RSSI.

**One addition to step 3:** the sink's RSSI should be dBm or `None`:
- the AR9565 driver adds its noise floor and maps `-128` to `None`;
- a driver with no noise floor yet passes `None`, not a relative value, so `Order::ByRssi` never compares
  relative values with absolute ones.

Interrupt-driven RX later changes how `dwell` waits, not its signature.

## 2. Reset and calibration, in outline

This is the order `ath9k_hw_reset` follows (`hw.c:1859` onward). The step list is the build THINK's starting point,
not a design.
1. **Wake.** `ath9k_hw_setpower(ATH9K_PM_AWAKE)`. A power-on reset forces the chip awake, pulses the RTC reset and
   waits for the RTC status to read "on", then does a warm reset (`ath9k_hw_set_reset_power_on`,
   `hw.c:1444-1480`). THINK trap N1 is the failure here.
2. **Noise floor** for the new channel (`hw.c:1894`), which §1's RSSI needs.
3. **Chip reset** (`ath9k_hw_chip_reset`, `hw.c:1514`), after marking the PHY inactive. The TSF is saved and
   restored around it.
4. **Initial values** (`ath9k_hw_process_ini`): the AR9565 tables are `ar9565_1p0_initvals.h` and
   `ar9565_1p1_initvals.h`, chosen by silicon revision. They are data, so they're host-testable.
5. **RF mode, MFP, delta slope, spur mitigation, operating mode, then the synthesizer** (`ath9k_hw_rf_set_freq`):
   the channel itself.
6. **Queues, interrupt masks, ANI's cached registers, QoS, the rfkill GPIO** if the EEPROM enables one (THINK trap
   N3), **global settings, DMA settings**.
7. **Baseband init, then calibration** (`ath9k_hw_init_bb`, `ath9k_hw_init_cal`). The AR9565 is a "PCOEM" part
   (`AR_SREV_9003_PCOEM` includes it, `reg.h:913-914`), so it takes `ar9003_hw_init_cal_pcoem`
   (`ar9003_calib.c:1389`, selected at `:1686-1687`). That path runs:
   - the AGC calibration: offset, filter and peak-detect;
   - carrier-leak calibration if enabled;
   - TX IQ calibration, which on AR9485 and later runs as part of the AGC calibration;
   - a poll for completion.
   The RTT (calibration save/restore) capability is set only for AR9462 2.0 and later (`hw.c:2660-2661`), not
   the AR9565.
8. **Chainmask restore, the LED/sleep clock, descriptors**, then Bluetooth coexistence if enabled (§3).

**The calibration data** (not the run-time calibration above) comes from the card's EEPROM, else its OTP, and a
block may be compressed (`ar9300_read_eeprom` `ar9003_eeprom.c:3042`, `ar9300_read_otp` `:3097`, decompression
`:3143-3221`). The base addresses tried, in order, are at `:3301-3331`. THINK trap N4 covers which source was
used. The parse is host-testable with a byte oracle.

## 2a. Changing channel during a scan

Step 3's `tune(channel)` is called once per channel of the scan plan, so its cost and failure modes set the
dwell. ath9k has two ways to change channel:
- **Fast channel change** (`ath9k_hw_do_fastcc`, `hw.c:1788-1843`, then `ath9k_hw_channel_change`,
  `hw.c:1543-1609`). The driver asks for it only for an off-channel hop, which is what a scan is
  (`ath_reset_internal`, `main.c:283-326`): a return to the operating channel always takes the full reset with
  the saved calibration. The fast path:
  1. refuses (and falls back to the full reset) when the chip is in full sleep, there is no current channel, the
     channel is the same, half or quarter rate is in use, the band or mode differs on a chip without cross-band
     support, or the chip isn't alive (`hw.c:1796-1818`; on revisions after the AR9285 the alive check is only
     "`AR_CFG` doesn't read `0xdeadbeef`", `hw.c:1641-1655`);
  2. also refuses when **any transmit queue still has frames pending** (`hw.c:1559-1565`), or the baseband
     doesn't grant the RF bus (`ar9003_hw_rfbus_req`, `ar9003_phy.c:1042-1047`);
  3. otherwise sets the channel registers and synthesizer, applies TX power, delta slope and spur mitigation,
     re-inits the baseband, waits the synthesizer settle time the chip reports (`ar9003_hw_rfbus_done`,
     `ar9003_phy.c:1053-1060`), then loads the noise-floor history and starts a new noise-floor calibration
     (`hw.c:1835-1837`).
- **Full reset** (the rest of `ath9k_hw_reset`, §2): every time it is used for a hop, the queues and the RX
  descriptors are set up again.

**What this means for the AR9565 driver:**
- A scan hop is a fast change, and a refused fast change costs a full reset. The driver counts both per scan,
  so a dwell that is all reset shows up as a number, not as a slow scan.
- The scan sends probe requests. One still queued at the hop refuses the fast change, so the driver waits for
  its TX completion (or drops it) before `tune` returns.
- The noise floor restarts on every hop. Until the new calibration completes, the RSSI is relative to the
  loaded history, not to this channel's floor. The sink gets `None` for frames received before the first
  completed calibration on that channel (§1's rule: dBm or `None`).
- RX buffers posted before the hop stay posted across a fast change. Frames already completed belong to the old
  channel: the driver drains them, and tags them with the old channel, before reprogramming.

## 3. Bluetooth coexistence (THINK §1.1, trap N14)

What the sources say, as Linux ships it by default:
- **Coexistence is off unless asked for.** The `btcoex_enable` module parameter defaults to 0 (`init.c:58-60`,
  read at `:700`). With it off, the coexistence scheme is "none" (`btcoex.c:135`).
- **MCI** (the AR9565's message-based coexistence interface) is used only when coexistence is on *and* the chip has
  the MCI capability (`ath9k_hw_mci_is_enabled`, `hw.h:1165`; the stub at `:1185` returns false when coexistence support isn't built). The AR9565 gets that capability unless its OTP
  disables 4.9 GHz (`hw.c:2656-2658`). With coexistence off, every MCI step in reset is skipped (`hw.c`: the
  `ath9k_hw_mci_is_enabled` checks around the chip reset, after the initial values and after calibration).
- **Antenna isolation calibration** (`ar9003_aic.c`) belongs to the MCI path, so it's off too.
- **The Lenovo subsystems.** `17aa:3026` and `17aa:4026` carry `ATH9K_PCI_AR9565_2ANT | ATH9K_PCI_BT_ANT_DIV`
  (`pci.c:749-756`).
  - `2ANT` with `BT_ANT_DIV` keeps the antenna-combining capability (`init.c:493-496`).
  - `BT_ANT_DIV` sets the BT/WLAN RX-diversity capability (`init.c:498-500`). Linux enables that diversity only
    when coexistence is off **and** the `bt_ant_diversity` parameter, default 0, is set (`init.c:62-63, 720-728`).
  - So by default a Lenovo 80E3 under Linux runs with coexistence off, MCI unused, and BT/WLAN diversity off.

**Rung 1 follows that default:** coexistence off, MCI never initialised, no BT/WLAN diversity, Bluetooth unpowered
(no BT driver, as THINK N14 says).

**Not established from these files:** whether a chip reset clears an MCI state the firmware left enabled.
Linux's default path doesn't touch MCI at all, so it gives no evidence either way. THINK N14's discriminator, the
MCI configuration bits logged at reset, is what settles it on the first run.

## 4. Traps for the 802.11 side, each with its discriminator

Seat K's N1-N15 (THINK §5) stand and aren't repeated. These are the receive and scan traps the sources above add.

| # | Trap | Source (principle) | Discriminator |
|---|---|---|---|
| W1 | A buffer re-posted without zeroing its status reads as "done" again, and an old frame is processed twice | `recv.c:127`; `ar9003_mac.c:494` onward (the `0x168c` ID check) | Zero the 48 status bytes before every post. Count completions whose descriptor ID isn't `0x168c`: it must be 0 |
| W2 | Polling too slowly empties the RX FIFO: the chip has nowhere to put frames, and beacons are lost silently | `RXEOL`/`RXORN` (`hw.c:939`, `recv.c:1232`) | Read and log the `RXEOL`/`RXORN` status bits each dwell, plus the low-water mark of posted buffers. "No beacons, RXEOL set" is this trap |
| W3 | The RSSI is treated as dBm, but it is relative to the noise floor | `common.c:272`; `hw.c:1894` | Log the noise floor per channel. The scan layer gets dBm or `None`; `-128` is `None` |
| W4 | The RX filter excludes beacons during a scan: the radio works, but only data/ACK frames arrive | `ath_calcrxfilter`, `recv.c:373-405` | Log the RX filter value at scan start. Count all frames received, by type: frames but no beacons is this trap |
| W5 | The buffer length programmed doesn't match the buffer, so the chip writes past it | `recv.c:206`; `recv.c:844` | Host oracle: programmed length = arena buffer size − 48. Drop and count any frame whose length exceeds it. The buffer is an arena span, so an overrun stays inside the arena (THINK N15) |
| W6 | The frame is read from offset 0 instead of 48: every frame fails to parse | `recv.c:863` | Count `scan_logic::ParseError::NotBeacon` against frames OK. A parse-failure rate near 100% is this trap |
| W7 | A frame split across buffers (`AR_RxMore`) is parsed as a whole beacon | `ar9003_mac.c` (`rs_more`) | Drop and count frames with `AR_RxMore`. A beacon fits in one buffer; a nonzero count during a scan is worth a line |
| W8 | The wrong calibration path for the silicon revision (PCOEM against SOC) | `ar9003_calib.c:1686-1689`; `reg.h:913` | Log the silicon revision and the calibration path taken. Log each calibration step's completion poll result |
| W9 | RX before calibration completes: poor sensitivity, so only the strongest AP or none is heard | `ar9003_calib.c:1389` onward | Scan only after the calibration poll reports done, and log the noise floor per channel. An unusually high noise floor points here |
| W11 | Every scan hop silently takes the full reset (the fast change refused), so dwells are short or RX setup races the hop | `hw.c:1796-1818`, `hw.c:1559-1565` | Count fast changes and full resets per scan, and log the first refusal's reason (TX pending, RF bus not granted, chip not alive). A scan with zero fast changes is this trap |
| W12 | Frames completed on the old channel are tagged with the new one after the hop | `hw.c:1543` onward (the hop doesn't flush RX) | Drain completed buffers before `tune` reprograms, and count frames drained at the hop. The scan layer's DS-channel rule (step 1) then catches any beacon still mis-tagged: log beacons whose DS channel differs from the tuned one |
| W10 | The high/low-priority queue split is unknown (§1), and beacons land on a queue that isn't serviced | `ar9003_mac.c:258-262` | Rung 1 posts to and drains both queues, and counts completions per queue. That count answers the open question on the first run |

## 5. What the build THINK still has to decide

- Port or rewrite the ISC hardware layer (THINK §7, item 3).
- The queue sizes once W10 is answered; interrupt-driven RX after rung 1.
- ANI (adaptive noise immunity): Linux caches its registers in reset (`hw.c`, after the queues). Whether rung 1 runs
  without ANI.
- Whether the noise-floor calibration's first value is good enough for `Order::ByRssi`, or the AR9565 keeps the
  MT7601U's "by channel" order at first. §2a adds that the floor restarts on every hop, so a short dwell may never
  complete one; the dwell length and this question are decided together.
- The hop's TX rule: wait for pending probe requests to complete, or drop them (§2a).
- Everything after the scan: association with our MLME, the AR9003 TX status ring (THINK N5), keys (THINK N8).

## 6. Licences

Every `ath9k` file named above carries the ISC notice at `09a36f3815fa` (checked for each file; THINK §2.1 lists
them too). A port keeps the copyright and notice under `third_party/` with the upstream URL and commit (the
vendoring rule). `mac80211` is GPL-2.0 and is not used.
