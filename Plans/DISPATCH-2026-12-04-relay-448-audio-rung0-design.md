<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — relay 448 (Jarvis): audio rung 0, the design THINK for Arthur's first sound (OT-126)

MODEL: GPT-6.1-Sol. EFFORT: high. This is a driver design with a DMA-containment decision in it, written by the
seat that did the research.

WORKTREE: your own worker folder (never another coder's, never the repo root).
BRANCH:   `codex/audio-rung0-design-jarvis` (`git fetch origin && git checkout -B codex/audio-rung0-design-jarvis origin/main`)
READ:     `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-04-relay-448-audio-rung0-design.md`

## Why
Your research (`docs/RESEARCH-2026-12-04-arthur-voice-FINDINGS.md`, relay 443) is banked on `main`. Its §9
recommends rung 0 (device identity and DMA design), then rung 1 (a capability-gated tone through QEMU HDA). This
relay writes the design those two rungs are built from, so a build seat can start without re-deriving it. **Write no
driver code.**

## Read first (`git show origin/main:<path>`)
- Your own findings, §1, §5, §6, §8.
- `CLAUDE.md`. Read these sections closely: the connectivity/driver fault-containment analysis (I-14), driver
  trap-mining, the blind-hardware failure-mode section, the byte oracle, the kill-switch and invariant-budget rules.
- `docs/complexity-governance.md` (the invariant ledger), `kernel/src/drivers/dma_arena.rs`,
  `kernel/src/drivers/iommu/`, and one existing driver of similar shape for the conventions (for example
  `kernel/src/drivers/block/ahci.rs` or the xHCI driver).
- `docs/THINK-2026-12-04-lenovo-80e3-bringup.md` §1.7: the Lenovo's IOMMU facts, as far as Seat K found them.

## Write `docs/THINK-2026-12-04-audio-rung0-hda-design.md`
1. **The device model.** Cover:
   - the HDA controller and codec bring-up sequence: reset, CORB/RIRB or immediate commands, codec discovery, the
     widget graph;
   - stream descriptors and the buffer descriptor list;
   - what is generic HDA and what is Conexant CX20751/2-specific on the Lenovo.

   Exact register offsets, verb encodings and widget IDs come from raw sources fetched with `curl` or `git`: the HDA
   specification, and permissively licensed drivers (FreeBSD or OpenBSD). Read Linux for behaviour and traps only.
2. **The containment decision (I-14).**
   - Every DMA buffer (BDL, CORB/RIRB, PCM) goes through `dma_arena::fence(...)`.
   - Our IOMMU code is Intel VT-d only. State what containment an HDA controller gets:
     - under QEMU;
     - on the Lenovo, where an AMD IOMMU may or may not be exposed;
     - on an Intel machine.
   - State what the driver does when there is no IOMMU: refuse, or run fenced-arena-only. Say which, and why. If
     that is a decision for J.c., put it as one plain question, with your recommendation.
   - Give the three I-14 answers explicitly: lock isolation in the ISR path, liveness under an interrupt storm, and
     memory isolation.
3. **The capability and PCM interface.** A playback capability and a separate capture capability, granted and
   revocable; the PCM buffer shape between driver and process; what revocation does to a stream in flight. Capture
   stays out of rung 1, but the interface must not have to change to add it. Any new syscall or struct ABI gets a
   hand-laid byte example (the byte-oracle rule).
4. **Rung 1's gate, exactly.** The QEMU arguments (`-device intel-hda -device hda-duplex` with a headless audio
   backend that writes a WAV), and the independent oracle: sample rate, duration, RMS and dominant frequency, and
   channel identity, checked on the captured file. Add underflow, stop/reset and feature-off cases. It must be
   deterministic on every runner (the hermeticity rule).
5. **The trap bank,** seeded from prior art: codec power states and amp unmute, stream reset ordering, position
   reporting quirks, interrupt status clearing, Conexant quirks. Each trap gets its discriminator.
6. **The kill-switch.** With the feature off, the kernel is bit-for-bit what it was. State any new invariant, with
   its guard.
7. **The build plan for rungs 1 and 2:** the PRs, each one's gate, and the review kind each needs.

## Rules
The repo is public: no personal details, addresses or hostnames. No vendor binaries. No human-labor time estimates.

## RETURN
Push the THINK (first line `<!-- SPDX-License-Identifier: CC-BY-4.0 -->`) on `codex/audio-rung0-design-jarvis`. Put
a one-paragraph summary at the top, with any question for J.c. The PM banks it.

RAG (semantic code search) is available for this project. Use it for conceptual "where is X done?" questions; grep
still wins for exact symbols. Health-check first: `curl --max-time 5 http://127.0.0.1:8404/health`. If it's down, note
that in your RETURN and use direct file reads. The PL manages the RAG.

**Disk reclaim:** this relay is docs only. Keep your folder.
