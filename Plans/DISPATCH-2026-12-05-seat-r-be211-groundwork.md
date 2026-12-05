<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH: Seat R — Wi-Fi on the Zenbook, the BE211 groundwork (OT-131) (2026-12-05)

**J.c. (2026-12-04):** start the real driver for the Zenbook's built-in Wi-Fi. The research and its fact-check are
banked; the PM took the recommendation. This seat does the host-side groundwork, which needs no hardware. Hardware
runs on the Zenbook come later, joint with J.c.

**Branch:** `claude/ot131-be211-groundwork` (one PR per item below is fine), from `origin/main`.

## Read first (`git fetch origin && git show origin/main:<path>`)
- `CLAUDE.md`. Read closely: the driver trap-mining rule, the blind-hardware failure-mode and discriminator rule,
  I-14 (including J.c.'s 2026-12-04 rule and the open `iommu-not-driven` question), the byte-oracle rule and its
  raw-source corollary, the prior-art rule (GPL code is read for the principle, never copied), the kill-switch,
  "No human-labor time estimates", and the close-gate.
- `docs/RESEARCH-2026-12-04-zenbook-wifi-FINDINGS.md` (the research) **and**
  `Plans/RETURN-2026-12-05-zenbook-wifi-factcheck-jarvis.md` (its fact-check). Where they disagree, the fact-check
  wins: no below-4-GiB requirement, embedded PNVM, the MPL-2.0 point, the BSD point, the ACPI point.
- `docs/OPEN-THREADS.md` OT-131; `docs/runbook-baremetal-zenbook-s14.md`; `kernel/src/drivers/usb/mt7601u/` (the
  supplicant and crypto you will reuse); `kernel/src/drivers/dma_arena.rs`; the device-isolation state in PR #171.

## Build, in this order (each host-tested; no device driver is loaded by any image yet)
1. **An identity probe for the first Zenbook run:** a feature-gated, read-only step that prints the BE211's PCI
   identity and the MAC/RF step registers the fact-check says decide the firmware image, on the progress console in
   a form a photo can capture. It writes nothing to the device beyond what reading those registers requires; say
   exactly what it touches. This is the one item that will run on the Zenbook; design its failure-mode and
   discriminator section now.
2. **The firmware container parser:** the `.ucode` TLV format, parsed and validated, with a byte oracle from the
   raw file (the pinned `linux-firmware` commit and SHA-256 the research names), and the embedded PNVM section
   located. The file itself is **not** committed yet: shipping Intel's firmware needs J.c.'s decision. Tests fetch
   it in CI by commit and hash, or use a hand-laid fixture.
3. **The command and notification formats** the first rungs use (ALIVE, the init commands, scan request and
   results), as encode/decode with hand-laid byte oracles from the raw headers.
4. **The transport's ring logic** (the context info, the TX and RX rings and their indexes) as pure logic with KATs,
   including the 2^32-boundary rule: no buffer may cross a 4 GiB boundary.
5. **A DMA allocation ledger:** every buffer the first rungs need, its size and its count, with the total, and how
   each comes from `dma_arena::fence`. Overflow-safe boundary checks. State the I-14 analysis for this driver.
6. **The platform data audit:** which UEFI and ACPI data the driver reads for regulatory and SAR settings, what the
   Linux driver does when each is missing, and what we can do without an AML interpreter. A short note, not code.

Keep the trap bank (the research's §5) as the seed for every item's failure modes, and add to it.

## What it must not do
- No driver bound to the device in any image; no write to the device beyond item 1's reads.
- No GPL code copied. The FreeBSD copy is Linux-derived and doesn't change that.
- No firmware file committed until J.c. decides.

## Gate
Host tests, `fmt`, both clippies, SPDX, `scripts/worker-close-gate.sh`; item 1 is kernel-touching (feature-gated):
the full tier on its own run. Report each PR's head and run URL; the PM routes a cross-family review.

**Disk reclaim:** you work in a cloud session, so there's nothing to reclaim on J.c.'s disk.
