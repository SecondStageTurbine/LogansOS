<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay #566 — #136 narrow re-check (2026-12-06)

**Reviewer:** atlas. **Reviewed head:** `e3995cd25374715cd93cc6c74cbb4fe780d6eab5`.
**Dispatch:** `Plans/DISPATCH-2026-12-05-relay-521-pr136-arthur-gpu-think.md`.
**Previous RETURN:** `Plans/RETURN-2026-12-05-pr136-arthur-gpu-think-atlas.md`, reviewing `34d0b70d2`.
**Delivery:** relay #566's requested branch `codex/pr136-recheck-atlas` and RETURN filename supersede the original dispatch's delivery names.

Narrow re-check of the four previous FAIL items only, against the THINK and repository files at the reviewed head. Three closed; one open. Section references below are to `docs/THINK-2026-12-04-arthur-on-the-gpu.md` at that head. No benchmark rerun or new silicon validation is claimed.

## Measurements — CLOSED / PASS

§1.2 now identifies the timing image tag and commit (`zenbook-timing-2026-11-09`, `79d72ce2`), build feature, model quantisations, run count and output used for the medians. Its referenced runbook at that commit, “Q4_K_M vs Q8_0 reply speed (the timing image),” supplies the full invocation: `cargo xtask iso --with-model <q4_k_m.neom> --quant-timing <q8_0.neom>`, the Q8 import/pin workflow, the five prompts and alternating run order. The THINK's shorter `cargo xtask iso --quant-timing` is shorthand; the referenced runbook provides the required model arguments.

§1.3 now records the VM's reported Xeon family/model/stepping, CPU features, RAM, Linux version, Rust compiler and toolchain, feature flags and both benchmark commands. It explicitly allows shared-host timing variation. The host CPU's marketed SKU remains unspecified, but its reported identity and environment now permit a comparable run without implying an identical physical host. The previously unrepeatable 13.0 ms/token Zenbook result and host timing/bandwidth tables now have reproduction procedures. Inspection of `scale.rs` and `prefill_ceiling.rs` at this head confirms the stated synthetic Q8_0 shapes, production kernel calls, one-thread matrix timings and loop-order comparison; these remain kernel-work measurements and projections, rather than measured full-model inference.

## C1 byte identity — OPEN / FAIL

§1.3 retains the exact per-block integer-dot assertion, serial per-row `f32` accumulation order and exhaustive f16-conversion check. §6's C1 row now explicitly requires an integer accumulation/overflow, exact-scale and floating-point operation-order proof, but says it **is written out in the C1 PR and `mod vnni` doc comment**. Neither proof is present in this reviewed head; its inference ops tree has no `vnni` module. Naming the future proof does not supply the missing overflow bounds in the THINK.

Concrete unresolved proof case: a 32-element block with both operands all `-128` has exact signed dot `32 × 128 × 128 = 524,288`. The proposed unsigned-by-signed `vpdpbusd` form must explain its signed-input transformation/correction, bound each intermediate accumulator, and state where it resets before dequantisation. The THINK does not give those bounds or the resulting no-overflow argument. This is a missing equality proof, not evidence that a correctly designed C1 is impossible. Close by adding that argument (including correction intermediates and rounding/operation order), or by citing an actual pinned C1 proof and incorporating its bounds into the design.

## Per-rung kill-switch — CLOSED / PASS

§6 now has an explicit “The kill-switch of each rung, and what ‘off’ must equal” table, with disabled behavior, reference output and proof for C0, M0, C1, C2, C3, C3b, T0, G1 and G2–G7. In particular, C2 names token-at-a-time prefill and compares logits plus every layer's KV bytes; G2–G7 define the CPU fallback including C1–C2 and compare the switch-off build's logit/token bytes with the product kernel. Successive GPU on-states have a separate preceding-rung oracle, including the stated floating-point tolerance from G6. G0 is research-only. This closes the missing design specification; the table's future build checks and KATs still have to be executed in the implementation rungs.

## Prior-art survey — CLOSED / PASS

§5 now records `drivers/gpu/drm/xe` at `768b0a41`, 2026-12-02, and the containing Linux master at `28a23309`, 2026-12-04; `drivers/accel/ivpu` is pinned to `ce29b8f9`, 2026-11-21, in the same master. The survey's checked date is 2026-12-04. These fill the two missing last-commit date/SHA entries identified in the previous RETURN. Licences and borrow decisions remain explicit: `xe` stays principle-only pending the owner's decision, any future permissive copying requires a per-file check, and GPL sources stay principle-only. This closes the recorded omission under CLAUDE.md's survey rule; it does not claim a fresh upstream audit.

## Scope and verification

Read the original dispatch and RETURN, compared `34d0b70d2..e3995cd25`, and inspected the cited benchmark sources and timing runbook at their pinned revisions. That revision range changes only the THINK document, including the newly documented 2 GiB model-file cap dependency in §3; it changes no gate, kernel or userland file. Previously passing checklist items were not reopened. This RETURN is documentation only; no build or QEMU gate is needed for the re-check.
