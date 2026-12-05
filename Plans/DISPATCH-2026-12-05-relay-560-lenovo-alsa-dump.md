<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — relay 560 (Prometheus, J.c.'s local Qwen model): fetch the Lenovo 80E3's ALSA dump and pull the codec facts (small, no code)

MODEL: J.c.'s local Qwen, run in OpenCode on his PC.
WORKTREE: `E:\AI Automation\workers\prometheus`.
BRANCH:   `prometheus/lenovo-alsa-facts` (`git fetch origin && git checkout -B prometheus/lenovo-alsa-facts origin/main`)
READ:     `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-05-relay-560-lenovo-alsa-dump.md`

## Why
Seat O's audio work for the Lenovo 80E3 (R2A) needs the real codec graph. A public ALSA report for this model is on
Launchpad, but the cloud seats' network refuses that site, so the test fixture is shape-only for now. J.c.'s PC can
reach it.

## Do
1. Fetch the raw file with curl, not through any summarizing tool:
   `curl -L -o AlsaInfo.txt "https://bugs.launchpad.net/bugs/1456656/+attachment/4402707/+files/AlsaInfo.txt"`
2. Check its SHA-256 equals `23b01a75cd591eb98904347d5707f56a140413ab38bb0fe25ac1d16bb4998cf2`
   (design §8 [H], `docs/THINK-2026-12-04-audio-rung0-hda-design.md`). If it differs, stop and report the hash you got.
3. **Do not commit the file.** It holds details of someone else's machine.
4. Write `docs/NOTE-2026-12-05-lenovo-80e3-codec-facts.md` (first line `<!-- SPDX-License-Identifier: CC-BY-4.0 -->`)
   with only the codec facts, copied exactly from the file:
   - the HDA controller's PCI vendor and device ID, and the codec's vendor ID, subsystem ID and revision;
   - for every widget node: its node ID, type, the widget-capabilities word, the pin-capabilities and pin default
     config words for pins, the amp capabilities (in and out), and the connection list;
   - the file's SHA-256 and the URL, as provenance.
   Nothing else: no host name, user name, kernel version, serial number, MAC address or other hardware.
5. At the end, say in one line which DAC the speaker pin `0x17` connects to, and which pin is the headphone.

## RETURN
Commit the note on your branch, push, and reply with the commit SHA.
