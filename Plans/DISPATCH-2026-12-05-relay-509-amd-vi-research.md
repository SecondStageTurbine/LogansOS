<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — relay 509 (Prometheus, J.c.'s local Qwen model): an AMD IOMMU (AMD-Vi) driver, research (backlog B-4, research only, no code)

MODEL: J.c.'s local Qwen (35B, mixture of experts), run in OpenCode on his PC.
WORKTREE: `E:\AI Automation\workers\prometheus` (yours alone; never another coder's folder, never the repo root).
BRANCH:   `prometheus/amd-vi-research` (`git fetch origin && git checkout -B prometheus/amd-vi-research origin/main`)
READ:     `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-05-relay-509-amd-vi-research.md`

## Why
We drive only Intel's IOMMU (VT-d). Every modern AMD machine has an AMD IOMMU we can't drive, so the OS can't
isolate devices from memory there, and the rule for that case is waiting on J.c. (`Plans/PM-STATE.md`, open
questions). Building the AMD-Vi driver removes the case instead of relaxing a rule for it. Your research on the
Zenbook's Wi-Fi was thorough and well-marked; this asks the same of you here.

## Read first
- `CLAUDE.md`: I-14 (including J.c.'s 2026-12-04 rule and the open `iommu-not-driven` question), the driver
  trap-mining rule, the byte-oracle rule and its raw-source corollary, the prior-art rule (GPL code is read for the
  principle, never copied), "No human-labor time estimates".
- Our VT-d design and code, the model to follow: `docs/ADR-050-phase-7.5-vtd-iommu.md`,
  `docs/ADR-045-phase-7.5-fenced-dma-arena.md`, `kernel/src/drivers/iommu/`.
- PR #171 (`claude/ot123-iommu-platform`): the machine-wide device-isolation state, including the IVRS check.
- `docs/RESEARCH-2026-12-04-bare-metal-laptop-pick` is not on main; the AMD notes you need are summarised here: the
  ThinkPad T14 Gen 1 AMD (Ryzen 4000 "Renoir") had IOMMU and interrupt remapping working in a Qubes report; the
  Ryzen 2000 generation has known wrong IVRS tables (the Linux quirk table in `drivers/iommu/amd/quirks.c`).

## Deliver
`docs/RESEARCH-2026-12-05-amd-vi-FINDINGS.md`, first line `<!-- SPDX-License-Identifier: CC-BY-4.0 -->`. Mark every
claim as read in the source, taken from a summary, or unverified, as you did before. Exact values come from the raw
specification or source, fetched with `git` or `curl`.

1. **The specification:** AMD's IOMMU specification (document number, revision, date, where it is published). The
   IVRS table's layout (the IVHD block types 10h, 11h, 40h, and the device entries), the MMIO register block, the
   device table, the command buffer, the event log, and the page-table format. Hand-laid byte examples for the IVRS
   header, one IVHD block and one device table entry, from the raw spec.
2. **The smallest path to containment, in dependency order:** find the IOMMU from IVRS (and its PCI function),
   set up a device table where every device starts blocked, map only our fenced DMA arena for the devices we drive,
   invalidate, enable, and prove a device's out-of-arena DMA is blocked. Compare each step with what our VT-d driver
   already does, and say what can be shared (the arena, the admission check, the fault gate).
3. **Interrupt remapping:** what it is on AMD, whether our containment needs it on day one, and what Linux does when
   the IVRS table is wrong about it.
4. **Trap bank:** the documented field traps (wrong or missing IVRS entries, the Ryzen 2000 quirks, aliases and
   special devices such as the IOAPIC and HPET entries, command-buffer completion-wait, event-log overflow, the
   "IOMMU disabled in firmware setup" case), each with a discriminator.
5. **QEMU:** what QEMU's `amd-iommu` device emulates and doesn't, so we know what the gate can prove without hardware.
6. **Prior art:** Linux (`drivers/iommu/amd/`), the BSDs, any Rust or permissively licensed implementation, with
   licence and last commit date for each.
7. **A ladder and its cost** in our units (dependency depth, expected cycles, gates, uncertainty), and the hardware it
   needs (J.c. would have to buy an AMD test machine; that's his decision).
8. **Recommendation** and what would prove it wrong.

## Rules
Research only: no code, no dependency changes. No names or personal details. No model identifiers in the document.
Commit and push after each section.

## RETURN
Commit the findings on your branch, push, and reply with the commit SHA.
