<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 511-512: #172 (OT-131), the BE211 groundwork (2026-12-05)

Read the code at the stated head, from the repo. Answer each item pass or fail with the enforcing `file:line`, and
give a concrete input for any fail. Push each RETURN to its named branch
(`git fetch origin && git checkout -B <branch> origin/main`).

- **Head:** `8e0db9cf` on Seat R's branch for #172. Full tier green on all 4 shards: run 47456616524.
- **Design:** `Plans/DISPATCH-2026-12-05-seat-r-be211-groundwork.md`, the research
  `docs/RESEARCH-2026-12-04-zenbook-wifi-FINDINGS.md` and its fact-check
  `Plans/RETURN-2026-12-05-zenbook-wifi-factcheck-jarvis.md` (where they disagree, the fact-check wins). The seat's
  report and its note `docs/NOTE-2026-12-05-be211-groundwork.md` are in the PR.
- **What it is:** host-side groundwork for the Zenbook's Intel BE211 Wi-Fi: a read-only identity probe (feature
  `iwl-be211-probe`, in no image yet), the firmware container parser, the command formats, the ring logic, a DMA
  ledger and a platform-data note. No driver is bound to the device.

## Section 511: Jarvis, the code
**MODEL** GPT-6-Luna, **EFFORT** high. You wrote the fact-check, so you know the source.
- [ ] **The identity probe touches only what it says:** list every register it reads or writes, and confirm nothing
  else is written. The device is left as the firmware left it. The scenario `iwl_be211_absent` can fail, and its
  control (it must fail `command_not_restored`) is designed correctly, though CI doesn't run controls.
- [ ] **The firmware parser:** the TLV container and the embedded PNVM section are parsed with every length and
  bound checked; hand-laid byte oracles from the raw file; a truncated or malformed file is refused, never read past.
- [ ] **The command formats and ring logic** match the raw headers at the pinned commit, with hand-laid oracles; the
  2^32-boundary rule is enforced, overflow-safe.
- [ ] **The DMA ledger:** the seat finds today's arena too small (xHCI takes it at 128 pages; the BE211 boot image
  alone needs 293, the peak 1,077, or 8,795 with Linux's buffer counts). Check the arithmetic, and say whether the
  counts we would actually use are justified.
- [ ] **No GPL code copied:** spot-check the parser and formats against Linux `iwlwifi`.
- [ ] **Kill-switch:** with `iwl-be211-probe` off, nothing compiles in. Nothing weakened.
**RETURN:** `Plans/RETURN-2026-12-05-pr172-be211-review-jarvis.md` on `codex/pr172-be211-review-jarvis`.

## Section 512: Dexter, the probe's safety on real hardware
**MODEL** DeepSeek. This probe will run on J.c.'s Zenbook, his daily machine, whose internal disk must never be
written. Start the RETURN with one line saying this is the safety read.
1. The probe can't write to storage, change the Wi-Fi card's state persistently, or wedge the machine: name every
   MMIO or PCI config write, and what happens if the card doesn't answer.
2. If the card is absent, powered off, or behind a different identity, the probe reports it and does nothing else.
3. Its output on the progress console names the case unambiguously (the note's P1-P15), so one photo is conclusive.
**RETURN:** `Plans/RETURN-2026-12-05-pr172-probe-safety-dexter.md` on `codex/pr172-probe-safety-dexter`.
