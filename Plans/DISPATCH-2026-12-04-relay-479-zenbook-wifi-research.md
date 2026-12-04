<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — relay 479 (Prometheus, J.c.'s local Qwen model): Wi-Fi on the Zenbook, the Intel BE211, research (OT-131, research only, no code)

MODEL: J.c.'s local Qwen (35B, mixture of experts), run in OpenCode on his PC. (Re-assigned from Jarvis on J.c.'s word, 2026-12-04.) A research job on a large firmware-driven driver, its licences, its protocol
and our network stack. It needs exact reading of source and specifications.

WORKTREE: `E:\AI Automation\workers\prometheus` (yours alone; never another coder's folder, never the repo root).
BRANCH:   `prometheus/zenbook-wifi-research` (`git fetch origin && git checkout -B prometheus/zenbook-wifi-research origin/main`)
READ:     `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-04-relay-479-zenbook-wifi-research.md`

## Why
J.c. (2026-12-04): *"How are we looking on Wi-Fi, especially for my Zenbook"*, then *"let's start"* the real driver.
The Zenbook S14 UX5406AA is the main bare-metal target. Its only network device is an **Intel Wi-Fi 7 BE211,
`8086:E340`, attached through CNVi** (`Plans/NOTE-2026-10-22-driver-coverage.md`); it has no Ethernet port. We have
no driver for it. Today the only Wi-Fi we drive is a USB MediaTek MT7601U dongle, with our own WPA2/WPA3
supplicant. Re-check the device ID against the runbook and the inventory before relying on it.

## Read first
- `CLAUDE.md`. Read closely: the driver trap-mining rule, the blind-hardware failure-mode and discriminator rule,
  I-14 (including J.c.'s 2026-12-04 rule for a machine with no IOMMU; the Zenbook has VT-d), the prior-art survey
  rule, the byte-oracle rule, the AMD firmware rule (as the model for shipping vendor firmware), and "No
  human-labor time estimates".
- `docs/runbook-baremetal-zenbook-s14.md` (photos of the screen are allowed evidence on this machine; the internal
  Windows NVMe is never written).
- `docs/ADR-017-wifi-support-strategy.md`, `docs/ADR-051-phase-7.5-wpa-crypto.md`,
  `Plans/RESEARCH-2026-06-13-wifi-target-fullmac-vs-softmac-FINDINGS.md`,
  `Plans/RESEARCH-2026-06-23-phase-7.5-closeout-wifi-trap-mine-FINDINGS.md`,
  `Plans/THINK-2026-06-20-w2-mt7601u-discriminator-bank-and-fault-containment.md`, and `kernel/src/drivers/usb/mt7601u/`.
- `docs/OPEN-THREADS.md`: OT-27, OT-39, OT-108, OT-96, OT-97 (the net stack's known gaps).

## Deliver
`docs/RESEARCH-2026-12-04-zenbook-wifi-FINDINGS.md`, first line `<!-- SPDX-License-Identifier: CC-BY-4.0 -->`.
Mark every claim as read in the source, taken from a summary, or unverified.

### 1. The device, exactly
- What CNVi means for the driver: which part is in the processor's chipset and which on the M.2 module, how it
  appears on PCI, what the platform firmware must have set up, and what ACPI objects or BIOS settings it depends on.
- The generation and family in Intel's own driver terms for the BE211 on this platform, and which firmware files
  and versions it loads.

### 2. The firmware
- Where the files come from (`linux-firmware`), the licence text that covers them (quote the redistribution
  terms), and whether our rule for AMD's firmware (pinned upstream commit and SHA-256, licence shipped, never
  disassembled, only behind the driver's feature) can be applied unchanged.
- How the firmware is loaded and started, and any signature or verification step on the device side.
- Any other blobs the device needs (regulatory data, calibration from the platform, a PNVM file, a SAR table from
  ACPI) and where each comes from.

### 3. The host interface
How the driver talks to the firmware, in enough detail to plan a build: the transport (the PCIe "gen2"/"gen3"
transport: context info, the rings, interrupts and their causes), the command and notification format, how the
firmware's API version is negotiated, and how stable it is across firmware releases. Name the best open sources to
read for each (Linux `iwlwifi`, BSD `iwx`/`iwm`, any other), with licence, last commit date and SHA. GPL code is
read for the principle only, never copied; say plainly where a BSD-licensed driver could be a source we may read
more closely, and what our licence rules let us take from it.

### 4. The smallest path, in dependency order
From nothing to: (1) the firmware alive and answering; (2) a scan that lists networks; (3) association with WPA2,
reusing our supplicant and crypto; (4) a DHCP lease over the link; (5) WPA3. Is the BE211's MLME in firmware (so
we hand it a connect request) or in the host (so our supplicant drives the frames)? That decides how much of the
MT7601U work carries over. Wi-Fi 7 features (multi-link operation, 320 MHz) are out of scope for the first rungs:
say how to keep them off.

### 5. Trap bank (the driver trap-mining rule)
The documented field traps for this device family, from the Linux and BSD drivers, their commit histories and bug
trackers, and OSDev: firmware load and ALIVE timing, the "NIC not ready" class, power and reset ordering, the
interaction with Bluetooth on the same module, regulatory and SAR, interrupt causes that must be acknowledged, and
anything specific to CNVi. Each trap with the discriminator a blind run would need. Pre-seed it here, before any
hardware run.

### 6. Containment
I-14 for this driver: the interrupt path takes no AI-governance lock; a firmware that storms or hangs degrades to
the documented backstop; every DMA buffer goes through `dma_arena::fence` under VT-d. Say what the device's DMA
needs (ring and buffer sizes, how many regions) and whether anything it requires is incompatible with the fenced
arena.

### 7. Ladder and cost
Rungs with their gates. QEMU can't emulate this device, so say for each rung what is host-testable (byte oracles
for the command formats, the transport's ring logic), what needs the Zenbook, and the failure-mode and
discriminator bank each hardware run needs (the Zenbook has no serial port; the progress console and photos are
the evidence). Expected build-gate-diagnose cycles and uncertainty per rung. No calendar or person-time estimates.
Say honestly how deep this is.

### 8. Recommendation and alternatives
The recommended route and what would prove it wrong. Compare with the cheaper ways to get the Zenbook online
meanwhile: a USB Ethernet adapter on the ASIX AX88179 (silicon-proven), and the MT7601U dongle (cold lease over
`wlan0` on bare metal still unproven): what each still needs to be a dependable daily path, and which the PM
should finish first. A purchase is J.c.'s decision.

## Rules
Research only: no code, no dependency changes. No names or personal details. No model identifiers in the document.
Exact bytes and identifiers come from the raw source.

## RETURN
Commit the findings on your branch, push, and reply with the commit SHA. Commit and push at every natural checkpoint too (a section done), so a crash loses nothing. If a source is too large to read whole, read the parts you need and say which you read.
