<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH: Seat O — Arthur's voice, audio rung 1 (OT-126) (2026-12-04)

**J.c. (2026-12-04):** yes to a build seat for the voice lane.

Seat O has one lane: sound out, then sound in, so Arthur can speak and listen. The owner's picture is: *"Computer,
on"*, and Arthur answers *"Good afternoon, J.c., what's up?"* This dispatch covers the first build rung only: an
HD Audio driver that plays a tone in QEMU, contained, behind a capability. Speech models come later.

**Branch:** `claude/ot126-audio-r1a`, from `origin/main`.

## Read first (`git fetch origin && git show origin/main:<path>`)
- `CLAUDE.md`. Read closely: the driver and blind-hardware rules, I-14 fault containment, the byte oracle, the
  kill-switch and invariant budget, the concurrency pitfall bank, the prior-art survey, "No human-labor time
  estimates", and the close-gate.
- **The design you build from:** `docs/THINK-2026-12-04-audio-rung0-hda-design.md` (all of it; §7 is the build
  plan, §2 the containment decision, §5 the trap bank).
- `docs/RESEARCH-2026-12-04-arthur-voice-FINDINGS.md` (the lane's whole ladder), and
  `docs/RESEARCH-2026-07-08-ot46-voice-substrate-FINDINGS.md`.
- `docs/concurrency-pitfalls.md`, `docs/complexity-governance.md`.
- The code you build beside: `kernel/src/drivers/` (PCI, the DMA arena, `iommu`), `kernel/src/acpi/dmar.rs`, the
  capability graph.
- `docs/OPEN-THREADS.md`: OT-126, OT-125 (Arthur acts; the wake intent and greeting meet you at its rung A3),
  OT-123 (the Lenovo).

## Phase 1: a short plan, before code
Post a plan as a comment on a draft PR (or a short THINK if you depart from the design):
- what R1A contains, file by file, and what you leave for R1B;
- the design's "pre-build dependency" (§2.1): how the audio admission check proves this device's requester is
  remapped to the arena, and what it refuses;
- anything in the design you think is wrong, with the `file:line` that shows it. The design came from a reviewer
  seat reading the code; you are the first to build against it.

Don't wait for an answer to start R1A unless you propose a departure.

## Phase 2: R1A, containment and the HDA transport (design §7, row 1)
- A default-off `audio-hda` kernel feature. Nothing compiles in without it.
- The audio admission check, the fenced CORB, RIRB and BDL, controller reset and codec discovery, and the bounded
  interrupt and service path.
- The gates the design names: literal byte fixtures for the command, response, buffer-descriptor and format words
  (hand-laid, from the raw specification, never through a summarizing fetch); ring, reset and timeout KATs; a QEMU
  scenario that reads the codec's identity through command DMA; the blocked-DMA cells for this device; the
  refusal when there is no IOMMU; the interrupt-storm cell; feature-off byte equality.
- **I-14, all three parts, in the PR body** as the design's §2.2 states them, each with its guard and its test.
- **The trap bank** (§5) in the PR body, each trap with its discriminator. Add any trap you find.
- **The pitfall table:** every CP row the interrupt path, the service thread and revocation touch.

Then R1B (the playback capability, the PCM calls and the tone, design §7 row 2) as its own PR after R1A lands. R1B
adds syscalls: stop and report the proposed ABI to the PM before building it.

## Containment on a machine with no IOMMU (amended 2026-12-04: J.c. decided)
The design's §2.1 refuses audio DMA on the Lenovo 80E3, which has no IOMMU. **J.c. relaxed that:** *"works with a
notice on machines with no IOMMU."* The rule is in `CLAUDE.md` (the I-14 section). For your build:
- The admission check has three outcomes, not two: **remapped** (an IOMMU we drive, proven for this device),
  **no IOMMU on this machine** (no DMAR and no IVRS: run under the fenced arena alone, and raise the notice), and
  **refused** (an IOMMU is present but unproven, undriven or ambiguous).
- The outcome comes from the firmware tables, never from a feature flag. A QEMU cell covers each of the three.
- The notice is one line in the boot log now. The Settings line is a later, small PR; say where its state lives.
- Update I-14's row in `docs/complexity-governance.md` in the same PR that implements this, with its guard and
  test (relax and re-prove).

## What it must not do
- No capture (microphone) activation in rung 1. The design keeps it for rung 3, with a live indicator.
- No new cross-cutting invariant. The design shows it fits I-14, I-15, I-13, I-12 and I-2.
- No vendored code without the survey: licence, last commit date and the commit you took. GPL driver source is
  read for the principle only, never copied.
- No scenario that depends on a host sound device. The gate is hermetic.

## Gate
- State what `gate-plan` says. It is kernel-touching: the full tier on the exact head, and
  `scripts/worker-close-gate.sh`.
- Commit and push at every checkpoint. Report the head, the run URL and the close-gate result to the PM.

## Review
This is a driver with DMA, so it gets a cross-family code review and a security read (a DeepSeek reviewer, or a
Codex reviewer on Daybreak Blue), and as a big rung a second reviewer from outside the standing pair. The PM
assigns the standing reviewer when you report.

**Disk reclaim:** you work in a cloud session, so there's nothing to reclaim on J.c.'s disk.
