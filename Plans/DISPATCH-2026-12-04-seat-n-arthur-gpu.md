<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — Seat N: Arthur on the GPU (OT-128)

**J.c. (2026-12-04):** *"Start the Arthur on GPU also."*

Seat N has one lane: let Arthur run a stronger model, fast enough to talk to, on the machines we own. Today Arthur
runs Qwen2.5-0.5B (Q8_0) on the CPU, through the kernel's inference syscalls. That's enough to chat, but not to
write a book or work through a website (OT-125, J.c.'s scenarios). Seat L is measuring which model Arthur needs.
This lane makes that model run.

## The machines and their GPUs
- **ASUS Zenbook S14 UX5406AA**, the main bare-metal target: Intel Lunar Lake. It has an Xe2 integrated GPU (Arc
  140V), an NPU, and a CPU with AVX-VNNI. **We have no driver for Xe2.**
- **The OptiPlex 7080 / M710q class:** Intel Gen9 (UHD 630). **We have a working Gen9 compute path**: the Phase-6
  `accel` driver, the GPU P1 compute service (ADR-077), slice 4's EU kernels
  (`docs/runbook-gpu-p1-slice4-optiplex.md`). Confirm with J.c. which of these machines is still available.
- **The Lenovo 80E3** (arriving): AMD Radeon R5, GCN 1.1. The research is banked (OT-124), and J.c. approved
  shipping AMD's firmware. The driver is not built.

## Read first (`git fetch origin && git show origin/main:<path>`)
- `CLAUDE.md`. Read these sections closely: the driver and blind-hardware rules, the concurrency pitfall bank, I-14,
  the byte oracle, the prior-art survey, and "No human-labor time estimates".
- The inference path:
  - `docs/ADR-029-phase-5-layer-2-cpu-inference-design.md`, `docs/ADR-058-phase-9-scalar-quantized-matmul.md`,
    `docs/ADR-070-threaded-forward-matmul.md`, `docs/ADR-072-neom-v3-layer-kind-schedule.md`,
    `docs/THINK-2026-11-08-arthur-quantization-choice.md`;
  - `kernel/src/ai/`.
- The GPU path: `docs/ADR-030-*`, `docs/ADR-032-*`, `docs/ADR-033-*`, `docs/ADR-077-gpu-p1-compute-service.md`,
  `kernel/src/drivers/accel/`, `docs/RESEARCH-2026-12-04-radeon-r5-gcn-FINDINGS.md`.
- `docs/OPEN-THREADS.md`: OT-63, OT-123, OT-124, OT-125, OT-128.

## Phase 1: the THINK (measure first)
Write `docs/THINK-2026-12-04-arthur-on-the-gpu.md`. It has five parts.

1. **The baseline, measured.** Give Arthur's tokens per second and time to first token today, on each machine we
   can run on, and where the time goes (matmul, attention, memory bandwidth).
2. **Every route to a stronger, faster Arthur, compared honestly.** The lane is named for the GPU, but the goal is
   Arthur's speed and size. If a CPU route wins first on the Zenbook, say so.
   - **(a) Gen9 compute** through the existing accel driver: what's missing to run a transformer's matmuls and
     attention on the EUs.
   - **(b) Xe2 on the Zenbook:** what a compute-only Xe2 driver needs. Prior art: Intel's public PRMs; Mesa's `iris`,
     `anv` and `intel/compiler` (MIT); Linux's `xe` driver (read for principle only, never copied). Cover the GuC
     firmware question, whether compute can run without display, and how it fits ADR-030's class.
   - **(c) Radeon GCN on the Lenovo:** OT-124's ladder up to compute dispatch.
   - **(d) The CPU:** AVX-VNNI / AVX2 int8 kernels on the Zenbook's cores, as the comparison floor.
   - **(e) The Zenbook's NPU:** what it would take, and whether it's documented well enough to try.

   For each route give the expected speedup, its dependencies, the uncertain build-and-test cycles it likely takes
   (no calendar or person-time estimates), and how it's gated. QEMU has no real GPU, so say what can be tested on the
   host or with `virtio-accel`, and what needs bare metal.
3. **The model plan.** Which model sizes each route makes practical (for example 1.5B, 3B and 7B at Q8_0 or Q4), and
   what that needs from `.neom` and the KV-cache governance. Coordinate with Seat L's model finding through the PM.
4. **Governance.** GPU inference has to stay under the kernel's accelerator governance:
   - I-14(c): every DMA buffer through `dma_arena::fence(...)`, under the IOMMU;
   - cap-gated submission;
   - residency and KV-cache governance;
   - the kill-switch: GPU disabled must be bit-for-bit the CPU path.

   And the oracle: GPU logits checked against the CPU path's on the same input, within a stated tolerance.
5. **The prior-art survey:** llama.cpp and ggml (MIT) and their GPU backends, Mesa, candle and burn (Rust), and the
   vendors' public docs. Give the license and last-commit date for each, and what we'd take.

End with your recommended first route and first rung, and questions for J.c.

## Phase 2: build
Each rung is one PR, with the close-gate and full-tier gate, a kill-switch, and the logit oracle. Driver rungs carry
trap-mining, I-14 analysis, the pitfall-bank table, and for bare-metal runs, the failure-mode and discriminator
section. Report which review each needs; the PM queues it. SMP, timer and memory-core changes need a review from a
different model family.

## Rules
- Commit and push at every checkpoint.
- No model identifiers in commits or PR text, and no personal details in anything you push.
- Never push to `main`, never force-push a branch that isn't yours, and don't merge. The PM lands PRs.
- Don't ask J.c. to run things on his PC. A bare-metal run is the exception, planned with him.

## Report
After Phase 1, report:
- the THINK's PR number and head SHA;
- the measured baseline;
- the routes ranked;
- the first rung;
- your questions for J.c.
