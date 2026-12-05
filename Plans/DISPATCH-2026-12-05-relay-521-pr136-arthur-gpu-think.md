<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 521: #136, the THINK for Arthur on the GPU (OT-128 Phase 1) (2026-12-05)

**MODEL** GPT-6-Luna, **EFFORT** high. Why: a design and measurement read of one subsystem (inference), no SMP core,
no new syscall.

Read the documents and code at the stated head, from the repo. Answer each item pass or fail with the section or
`file:line`, and give a concrete case for any fail. Push the RETURN to its branch
(`git fetch origin && git checkout -B codex/pr136-arthur-gpu-think-atlas origin/main`).

- **PR / head:** #136, `34d0b70d` on `claude/ot128-arthur-gpu-think`.
- **Files:** `docs/THINK-2026-12-04-arthur-on-the-gpu.md`; host benches
  `tools/inference-latency-bench/src/bin/scale.rs` and `prefill_ceiling.rs` (outside the workspace, not a gate).
- **Dispatch it answers:** `Plans/DISPATCH-2026-12-04-seat-n-arthur-gpu.md` on `main`.

## Checklist
- [ ] **The measurements** are reproducible from what the THINK states (machine, model, quantisation, thread count,
  command), and the benches measure what the THINK says they measure. Name any number that can't be reproduced.
- [ ] **The bottleneck claim:** the Q8_0 dot is instruction-bound, not memory-bound (loading rows once instead of 8
  times changes nothing). Say whether the experiment supports that conclusion or whether another explanation fits.
- [ ] **The prefill projection** (about 7.5 minutes for a 2,000-token page on 7B) follows from the measured numbers.
- [ ] **The route ranking** (CPU int8 + batched prefill; Xe3 compute-only; Gen9; Radeon GCN; NPU): the reasons hold
  for the named machines (Zenbook Panther Lake/Xe3; the Lenovo with no AVX2; the M710q Gen9). Name any route ranked on
  a wrong hardware fact.
- [ ] **Byte-identical claim for C1** (a tiled VNNI Q8_0 matvec whose output equals today's): the THINK says how
  equality is proved (integer accumulation order, overflow, rounding at dequantisation) and that it's achievable.
- [ ] **Kill-switch:** each rung has a disabled mode equal to the previous layer, and the THINK says how that's proved.
- [ ] **The prior-art survey** (§5): every candidate has a licence and a last-commit date with SHA; nothing GPL is
  proposed for copying; the borrow decisions follow the CLAUDE.md survey rule.
- [ ] Nothing in the PR changes a gate, the kernel or userland.
**RETURN:** `Plans/RETURN-2026-12-05-pr136-arthur-gpu-think-atlas.md` on `codex/pr136-arthur-gpu-think-atlas`.
