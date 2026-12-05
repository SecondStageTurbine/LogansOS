<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 492: Jarvis, a fact-check of the Zenbook Wi-Fi findings (OT-131) (2026-12-05)

**MODEL** GPT-6.1-Sol, **EFFORT** high.
Why: the findings were written by a different model family (J.c.'s local Qwen model, as Prometheus). Before the PM
acts on them, a Codex-family read checks the claims the plan rests on, against the raw sources.

**Read:** `docs/RESEARCH-2026-12-04-zenbook-wifi-FINDINGS.md` on `main` (1,495 lines; §0 explains its evidence
marks: [S] read in source, [SM] summary, [U] unverified). Fetch every source raw (`git`, `curl`); never through a
summarizing fetch.

For each claim below: CONFIRMED, WRONG (with the correct fact and its source) or UNVERIFIABLE (say why), with the
exact file, commit and line you read.
1. **The device:** the Zenbook's Wi-Fi `8086:E340` is the BE211 on CNVi, and the Linux driver identifies it through
   the two-table probe and family the findings name (§1.3, §1.4). Which `iwlwifi` device and config entries match.
2. **The firmware file** `iwlwifi-sc-a0-wh-b0-c109.ucode` (§2.1, §8.1) is the right one for this device and step,
   exists in `linux-firmware` at the pinned commit, and the other files it needs (PNVM, any others in §2.4) exist.
3. **The licence (§2.2):** quote the redistribution and patent clauses of the licence file that covers these
   files. **The findings say "LogansOS is not an OSI-licensed OS". That looks wrong:** our source is MPL-2.0
   (`LICENSE`, `CLAUDE.md` "Licensing"), and MPL-2.0 is OSI-approved. Read the exact patent-grant text and say
   whether an MPL-2.0 operating system falls inside "an operating system licensed under an approved Open Source
   license". Don't give legal advice beyond what the text says; say what's ambiguous.
4. **The MLME is in the host** (§4.1): the firmware API has no associate command, and the host drives
   authentication and association. Give the code that shows it.
5. **Image verification** (§8.2 F1): read `fw/img.c` (and anything it calls on load) at the pinned commit, and say
   whether the device verifies a signature on the uploaded image, and what the host has to do about it.
6. **No BSD coverage** (§3.7, F5): FreeBSD `iwx` (and OpenBSD's) has no support for this device generation.
   Confirm with the device tables at a named commit.
7. **The DMA sizing** (§6): about 40 MiB, dominated by receive buffers, and a 4 GiB placement requirement; and
   the "2^32 transfer-buffer boundary" hardware bug. Give the source for each.
8. **The ACPI dependency** (§1.5, F4): which `_DSM` functions the driver evaluates for regulatory and SAR data,
   and what Linux does when they are absent (does the device still work with defaults?).

Then: anything else in the document you found wrong on the way, and whether its recommendation (§8.4: the USB
Ethernet run first, the MT7601U run second, the BE211 prerequisites in parallel) still stands.

**RETURN:** `Plans/RETURN-2026-12-05-zenbook-wifi-factcheck-jarvis.md` on `codex/zenbook-wifi-factcheck-jarvis`
(`git fetch origin && git checkout -B codex/zenbook-wifi-factcheck-jarvis origin/main`).
