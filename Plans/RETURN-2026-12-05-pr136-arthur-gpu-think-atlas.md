<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: #136 OT-128 Phase 1 THINK review (2026-12-05)

**Reviewer:** atlas. **Reviewed head:** `34d0b70d2` (`claude/ot128-arthur-gpu-think`).
**Dispatch:** `Plans/DISPATCH-2026-12-04-seat-n-arthur-gpu.md` on `main`.

## Checklist

- **FAIL — Measurements reproducible; benches measure their stated quantities.** The host harnesses do exercise the production Q8_0 path, and their source gives the model shapes, one-thread matrix timings, streaming-read method, and commands (`scale.rs:2-10,22-29,63-110`; `prefill_ceiling.rs:2-15,46-88`). But the measured host is identified only as a “4-vCPU Xeon at 2.1 GHz” (`THINK:82-84`), without a CPU SKU or run/build environment, so its numbers cannot be reproduced against the stated machine. The Zenbook run gives a release label, AVX2, 16 CPUs and run count but no invocation (`THINK:64-70`). Specifically, the 13.0 ms/token Zenbook figure and the host `scale`/`prefill_ceiling` timings and bandwidth figures are not fully reproducible from the THINK as written. The benchmark code measures synthetic weights and selected kernel work, rather than full-model end-to-end inference; the THINK generally labels these distinctions.

- **PASS, with scope — Bottleneck claim.** The 8-row row-outer and column-outer cases both take 71.4 ms even though the latter reuses each matrix row, while throughput is far below the stated streaming bandwidth and VNNI peak (`THINK:95-118`; `prefill_ceiling.rs:48-76`). This supports the conclusion that the current dot is not limited by weight-memory traffic in this test. The serial accumulation, horizontal reduction and software scale conversion described at `THINK:107-118` are a plausible instruction/dependency bottleneck. There are no hardware-counter measurements, so this demonstrates the benchmark’s behavior rather than proving the same bottleneck on the Zenbook.

- **PASS — Prefill projection.** The 7B estimate scales the 1,557 ms host decode result by the measured 13/90 ratio, yielding about 225 ms/token; 2,000 prompt tokens then yield 450 seconds, or 7.5 minutes (`THINK:90-94,120-134`). It is explicitly marked as a projection, not a measurement.

- **PASS — Route ranking and named hardware facts.** The THINK corrects the dispatch’s Lunar Lake/Xe2 identification to Panther Lake/Xe3 and cites the runbook and bring-up note (`THINK:49-60`); the Xe3 route is ranked from there. The Lenovo’s A8-6410 is correctly described as AVX1 without AVX2, so the scalar CPU path is the relevant comparison (`THINK:56,253-263`). Gen9’s lack of an int8 dot instruction and shared DDR4 support its low ranking (`THINK:237-250`). The performance figures remain estimates, explicitly marked as such (`THINK:173-184`).

- **FAIL — C1 byte-identical claim is not fully specified/proved.** The proposed design preserves each row’s serial `f32` accumulation order, identifies exact `f16`→`f32` conversion and proposes checking all 65,536 scales (`THINK:115-118,279-283,558`). However, it does not state the integer accumulator overflow semantics or establish bounds showing that the tiled `vpdpbusd` accumulation cannot overflow where the current per-block dot does not. The planned edge-block and scale KATs are useful, but the THINK does not yet explain that part of the equality proof.

- **FAIL — Kill-switch equivalence for every rung.** The GPU feature/runtime switch and an off-state QEMU byte comparison are described (`THINK:458`), and C1 names feature-off equivalence to today’s dot (`THINK:458,558`). The rung table says each rung has a kill-switch (`THINK:549-565`), but it does not specify a disabled mode and an equivalence proof against the preceding layer for each rung—for example C2 against token-at-a-time prefill or successive GPU rungs against the prior implementation.

- **FAIL — Prior-art survey completeness; GPL copying is correctly excluded.** The survey records licenses and commits for most candidates, and says GPL sources are principle-only (`THINK:483-547`). But the Linux `xe` row has no last-commit date or SHA (`THINK:514`), and the Linux `accel/ivpu` row has neither (`THINK:522`). CLAUDE.md requires every candidate’s last-commit date and SHA (`CLAUDE.md:987-1003`). No GPL code is proposed for copying; the stated borrow choices are design or individually checked permissive files.

- **PASS — Scope.** The reviewed PR changes only `docs/THINK-2026-12-04-arthur-on-the-gpu.md` (`git diff-tree` at `34d0b70d2`); it changes no gate, kernel or userland file.

