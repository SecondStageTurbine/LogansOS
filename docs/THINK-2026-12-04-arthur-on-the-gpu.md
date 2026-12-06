<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: Arthur on the GPU — a stronger model, fast enough to talk to (OT-128, Phase 1)

**Date:** 2026-12-04. **Seat:** N. **Dispatch:** `Plans/DISPATCH-2026-12-04-seat-n-arthur-gpu.md`.
**Branch:** `claude/ot128-arthur-gpu-think`.
**Read with:** ADR-029, ADR-058, ADR-070, ADR-072 (the CPU inference path); ADR-030, ADR-032, ADR-033, ADR-077 (the
accelerator class and the Gen9 compute service); `docs/RESEARCH-2026-12-04-radeon-r5-gcn-FINDINGS.md` (OT-124);
`docs/THINK-2026-11-08-arthur-quantization-choice.md` (the Zenbook timing run).
**Measurement tools added in this PR:** `tools/inference-latency-bench/src/bin/scale.rs` and
`tools/inference-latency-bench/src/bin/prefill_ceiling.rs` (host-only, outside the workspace, not a gate).

## 0. In one breath

**Target (J.c., 2026-12-04):** capable machines are the real target; the machines we own prove correctness. A
larger model is approved, with today's small one kept for quick replies (§2.7, §2.8).

The lane is named for the GPU, but **the measurements say the CPU wins first.** Arthur's quantized dot product is
limited by its own instructions, not by memory: on this host one core runs it at about **10–15 GOP/s**, and the
same core's AVX-VNNI peak is **285 GOP/s**. On the Zenbook, Arthur reads its weights at about **40 GB/s** of a
**136.5 GB/s** memory system. And prefill is one token at a time, so time to first token is
*prompt length × decode time*. For a 7B model and a 2,000-token web page, that is about **7.5 minutes** before the
first word.

So the ranking is:
1. **(d) CPU, AVX-VNNI/AVX2 int8 kernels plus a batched prefill.** Roughly 2–3× decode and 10–20× prefill on the
   Zenbook. No driver, no firmware, byte-identical to today's output, testable on the host and in QEMU. **First.**
2. **(b) A compute-only driver for the Zenbook's GPU** (it is **Xe3, Panther Lake**, not Xe2: see §1.1). It shares
   the CPU's memory, so for decode it adds only about 1.2× over a good CPU kernel. **For prefill it is about 10×
   over even the optimized CPU**, and prefill is what reading a website or a book chapter costs. This is the deep
   program, and it is why the lane exists. It starts in parallel, as research and an identify-only probe.
3. **(a) Gen9.** The driver exists, but a UHD 630 is slower than the CPU it ships with (no int8 dot instruction,
   about 0.4 fp32 TFLOPS, the same DDR4). Its value for Arthur is a rehearsal of the GPU governance and the logit
   oracle on silicon we already drive, and it has no box today (OT-110).
4. **(c) Radeon GCN on the Lenovo.** Compute dispatch is rung 5 of OT-124's ladder, and the whole APU has 12.8 GB/s
   of memory. The Lenovo's CPU has **no AVX2**, so Arthur there runs the scalar path. An SSE4/AVX1 dot matters more
   to Arthur on that machine than its GPU does.
5. **(e) The Zenbook's NPU.** See §2.5: the command format is reachable only through a compiler we would have to
   carry, and the decode gain is capped by the same shared memory.

**First rungs: M0's speed half** (per-candidate ms/token and prefill, host parity against llama.cpp; it tells us how
much the GPU matters) **and C0, a measurement probe that rides the next Zenbook run** (memory bandwidth by thread count, the
AVX-VNNI peak per core type, Arthur's per-piece split at Q8_0). Then **C1, the tiled VNNI Q8_0 matvec,
byte-identical to today's**. §6 has the rung list and §7 the questions for J.c.

---

## 1. The baseline, measured

### 1.1 The machines (as the repo records them)

| Machine | CPU | Memory | GPU | Arthur runs today? |
|---|---|---|---|---|
| **ASUS Zenbook S14 UX5406AA** | Core Ultra 9 386H, **Panther Lake**, 16 cores (P / E / LP-E), AVX2 + AVX-VNNI, no AVX-512 | 32 GB LPDDR5X-8533 (136.5 GB/s peak) | **Intel Xe3** (we drive only the GOP framebuffer) + NPU | **Yes**, measured |
| OptiPlex 7080 | Comet Lake (Gen9.5 iGPU), AVX2 | DDR4, dual channel | UHD 630, Gen9.5 | Yes on the Phase-6/7 images; no Q8_0 timing |
| M710q | Skylake/Kaby Lake class, AVX2 | DDR4 | HD/UHD 6x0, Gen9 | It is the always-on runner `m910q-1` now (OT-110) |
| Lenovo 80E3 (arriving) | A8-6410 (Puma), 4 cores, **AVX1, no AVX2** | DDR3L, single channel (12.8 GB/s) | Radeon R5, GCN 1.1, 2 CUs | Not yet (OT-123) |

**Correction to the dispatch:** the dispatch says the Zenbook is Lunar Lake with an Xe2 GPU. The runbook
(`docs/runbook-baremetal-zenbook-s14.md`) and the S2 bring-up note say **Panther Lake, Xe3**. Everything below uses
Xe3. The differences matter (§2.2): different firmware files, a newer ISA, and less prior art.

### 1.2 What Arthur does today, on the Zenbook

The last Zenbook timing run (2026-11-09, release `zenbook-timing-2026-11-09`, AVX2, 16 CPUs, 10 clean runs, five
short commands from the 30-prompt KAT, greedy, 32-token cap) measured, for **Qwen2.5-0.5B**:

*How to reproduce:* the image is tag `zenbook-timing-2026-11-09` (`79d72ce2`), built with `cargo xtask iso
--quant-timing` (feature `arthur-quant-timing`, the Q4_K_M and Q8_0 files pinned side by side) and booted on the
Zenbook per `docs/runbook-baremetal-zenbook-s14.md` (its timing-image section at that tag). Each run prints one
`TIMING model=… prompt=… prefill_ms=… tokens=… decode_ms=… ms_per_token=…` line; the medians below are over those
lines. Dispatch: `Plans/DISPATCH-2026-11-09-seat-f-arthur-q8-zenbook-timing.md`.

| Weights | Decode, median | Tokens per second | Time to first token, median |
|---|---:|---:|---:|
| Q4_K_M | 16.5 ms/token | 61 | 375.9 ms |
| **Q8_0 (shipped)** | **13.0 ms/token** | **77** | **279.2 ms** |

The 0.5B model reads 0.52 GB of weights per token (24 layers plus the tied lm_head), so 13.0 ms/token is an
effective **40 GB/s**, about **29%** of the memory system's 136.5 GB/s. That number is the first sign that decode
isn't memory-bound yet.

**Gap in the baseline:** there is no Q8_0 per-piece split from the Zenbook. The last split (`perf … lm= mv= sw= at=`)
was A8/A9 on Q4_K_M in October, before the hardware-float and attention levers: prefill 50 and decode 63 ms/token,
`sw=32% at=17%`. **C0 (§6) captures it.** Until then, the host split below stands in.

### 1.3 Where the time goes (host, measured today)

Host: a cloud VM, 4 vCPUs of an Intel Xeon reporting family 6, model 207 (0xCF, the Emerald Rapids family), stepping
2, "@ 2.10GHz", with AVX2, AVX-VNNI and AVX-512; 15 GB RAM; Linux 6.18; `rustc 1.97.0-nightly (e8e4541ff
2026-04-15)` (the repo's pinned toolchain). It is shared hardware, so repeat runs vary by roughly ±10–20%; tables
give one run, and the C1 PR gives alternating before/after runs. Commands, from `tools/inference-latency-bench/`:

```
F=phase9-avx2-matmul,phase9-quantized-matmul,phase9-real-quant
cargo run --release --features $F --bin scale -- all          # POS=32 by default
cargo run --release --features $F --bin prefill_ceiling
```

Every number is the **production kernel code** (the bench
`#[path]`-includes `forward_logic.rs` and `ops/`), one thread, opt-level 3, the boot-time AVX2 decision, synthetic
Q8_0 weights (timing doesn't depend on values), KV cache over positions 0..32.

`scale` (this PR):

| Shape (all-Q8_0) | Weights read / token | One layer (of which FFN) | Layers | lm_head | **ms/token, 1 thread** | Effective GB/s |
|---|---:|---:|---:|---:|---:|---:|
| Qwen2.5-0.5B | 0.52 GB | 2.6 ms (2.1) | 24 | 28 ms | **90** | 5.8 |
| Qwen2.5-1.5B | 1.64 GB | 9.9 ms (5.8) | 28 | 61 ms | **339** | 4.8 |
| Qwen2.5-3B | 3.28 GB | 20.8 ms (14.9) | 36 | 69 ms | **817** | 4.0 |
| Qwen2.5-7B | 7.51 GB | 51.0 ms (43.6) | 28 | 130 ms | **1,557** | 4.8 |

The host's streaming read is 8.3 GB/s on one thread and 32.7 GB/s on four. The matvec gets 4–6 GB/s on one thread,
so **one thread doesn't even reach one thread's memory bandwidth**.

`prefill_ceiling` (this PR), on a 7B FFN matrix (18,944 × 3,584 Q8_0, 72 MB, far larger than cache):

| Case | Time | vs one row | Rate |
|---|---:|---:|---:|
| 1 activation row (decode) | 14.2 ms | 1× | 5.1 GB/s, 9.6 GOP/s |
| 8 rows, today's row-outer loop | 71.4 ms | 5.0× | 15.2 GOP/s |
| 8 rows, column-outer (each weight row loaded once, dotted 8 times) | 71.4 ms | 5.0× | 15.2 GOP/s, **bytes identical** |
| AVX-VNNI peak, one core (`vpdpbusd`, 256-bit) | | | **285 GOP/s** |

What this says:
- **Loading each weight row once instead of eight times changed nothing.** So the dot is limited by its
  instructions, not by memory. The code shows why (`ops/qk_matmul.rs`, `vec_dot_q8_0_q8_0`): per 32-value block it
  widens to i16, multiplies, does a full horizontal sum to one `i32`, converts the f16 scale in software, and adds
  one `f32` to a serial running sum. That is about 6.7 ns per 32-value block.
- **The int8 peak is 20–30× above what the dot achieves.** A dot that keeps 4–8 rows in flight, uses `vpdpbusd`,
  defers the horizontal sums, and converts scales with F16C would stop being compute-bound for decode and would
  make prefill compute-bound at a much higher ceiling.
- **It can stay byte-identical.** The per-block integer dot is exact in both forms. If each output row keeps its own
  serial `f32` accumulation in today's order (rows in parallel, blocks in order), the bytes don't change. The
  f16→f32 conversion is exact, and the F16C instruction against today's software conversion can be checked over
  all 65,536 inputs.

### 1.4 What today's code gives at bigger sizes, on the Zenbook (projected, not measured)

The Zenbook runs the 0.5B at 13.0 ms/token, 6.9× faster than one host thread (90 ms). Today's dot is
compute-bound, so the work scales with the host's single-thread figures. Scaling by the same 6.9×:

| Model, Q8_0 | Decode ms/token | Tokens/s | Time to first token, 30-token chat prompt | **2,000-token page or document** |
|---|---:|---:|---:|---:|
| 0.5B (measured) | 13.0 | 77 | 0.28 s (measured) | ~26 s |
| 1.5B | ~49 | ~20 | ~1.5 s | **~98 s** |
| 3B | ~118 | ~8.5 | ~3.5 s | **~4 min** |
| 7B | ~225 | ~4.4 | ~6.8 s | **~7.5 min** |

These are projections from one measured point, and they assume today's 16-CPU split scales like the host's
single thread (the matvec share grows with model size, so this is if anything pessimistic for decode). C0
replaces the projection with a measurement.

**The headline:** today's path makes a 1.5B model chattable, and nothing bigger. The thing that kills J.c.'s
OT-125 scenarios ("work through a website", "pen that book") is **prefill**, since today it costs a full decode per
prompt token.

---

## 2. The routes, compared

Common ground first. Decode reads every weight once per token, so its floor is *weight bytes ÷ achieved
bandwidth*. Prefill does the same reads once per **batch** of tokens, so it is compute-bound, and its floor is
*2 × parameters × tokens ÷ achieved int8 ops/s*. On the Zenbook, the CPU, the GPU and the NPU **share the same
136.5 GB/s LPDDR5X**. No accelerator there can make decode faster than that memory allows. Only prefill, and the
CPU time freed for the rest of the system, separate them.

### 2.0 Seat L's claim, tested

Seat L's THINK (§3.5) says: *decode is memory-bandwidth-bound, so an integrated GPU on the same memory gains little
there; prefill is compute-bound and would gain a lot.*

- **Prefill: confirmed, and stronger than stated.** Prefill is compute-bound only once it is batched. **Today it
  isn't**: `next_logits` runs the prompt through `advance` one token at a time, so each prompt token costs a full
  decode. For an ~8B model and a 2,000-token page that is minutes (§1.4: ~7.5 min at 7B Q8_0), not "tens of seconds".
  A batched CPU prefill (C2) brings it to ~20 s; the GPU brings it to ~2 s.
- **Decode: right about the floor, wrong about today.** Today's decode is **not** bandwidth-bound. The Zenbook reads at
  ~40 GB/s of 136.5, and §1.3 shows the dot is limited by its instructions (reusing each weight row 8 times changed
  nothing). So against **today's** code a GPU would gain ~3.5× on decode at 7B. Against an **optimized** CPU dot
  (C1), decode does become bandwidth-bound, and then the GPU gains ~1.2× (better bandwidth use, not more bandwidth).
  The ~3× in between is available from the CPU, with no driver.
- **Seat L's decode projections** (linear in weight bytes at ~41 GB/s) agree with mine for today's code (7B Q8_0:
  their method ~200 ms/token, mine ~225). After C1 both fall by ~2–3×.
- **Consequence for Seat L's §3.5 test** ("if an ~8B model's step prefill on the CPU is under a few seconds with the
  KV cache, the GPU is an improvement, not a prerequisite"): with C2, a page step's prefill (2–5k tokens) at 8B is
  ~20–50 s on the CPU. **So for S2 the GPU stays a prerequisite for "bearable" page steps, while S1 (writing) needs
  only C1.** M0 measures this instead of projecting it.

### 2.1 Summary table

Decode bandwidth assumptions: CPU about 95 GB/s (70% of peak) once the dot is no longer the limit, the GPU about
115 GB/s (85%). Both are typical for this memory type, but **neither is measured on the Zenbook; C0 measures the
CPU one**. "7B" is Qwen2.5-7B Q8_0 (7.5 GB read per token).

| Route | Decode 7B Q8_0 | Prefill 7B, tokens/s | 2,000-token page, 7B | Depends on | Uncertain build-and-test cycles | Gate |
|---|---:|---:|---:|---|---|---|
| Today (CPU, projected) | ~225 ms (4.4 tok/s) | ~4.4 | ~7.5 min | — | — | — |
| **(d) CPU int8 + batched prefill** | **~80 ms (~12 tok/s)** | **~100** | **~20 s** | nothing new | **C1: 1–3. C2: 2–4.** Low uncertainty: the shapes are known and the oracle is byte equality | Host KAT (bytes), QEMU quick/full tier with `-cpu max`, Zenbook timing ride-along |
| **(b) Xe3 compute** | ~65 ms (~15 tok/s) | ~1,000+ (if ~15 TOPS sustained) | **~2 s** | GuC firmware + its licence; VT-d graphics domain; an Xe3 ISA code generator or an offline compiler; trap-mining | **Many and deep: 15–40+ across ~8 rungs**, high uncertainty (no driver, newest ISA, firmware-mediated submission, blind bare metal) | `accel_sim`/virtio-accel for the service wiring; **only the Zenbook proves anything about the GPU** |
| (a) Gen9 compute | no gain (slower than its CPU) | ~CPU or worse | — | Gen9 silicon proof (OT-110, no box) | 3–6 to a matmul kernel; the EU proof itself is still open | QEMU wiring via `accel_sim`; bare-metal OptiPlex |
| (c) Radeon GCN | n/a for 7B (RAM, 12.8 GB/s) | small | — | OT-124 rungs 1–5 | 15–30+ to compute dispatch | Lenovo only |
| (e) NPU | ≈ GPU at best (same memory) | high on paper | — | NPU firmware; carrying the open but very large MLIR NPU compiler offline | unknown depth; job format known only from the user-mode driver | Zenbook only |

### 2.2 (b) Xe3 on the Zenbook: what a compute-only driver needs

**Fit with ADR-030.** A new `AccelDriver` backend (`accel_intel_xe3`) next to `accel_intel` (Gen9). The class
already has what this needs: `alloc/free`, `copy_to/from_device`, `dispatch(OpBatch)`, `poll/wait` fences,
`submit_compute_pipeline`, `capacity_bytes` for residency, and ADR-033 accounting. Nothing in the class assumes Gen9.
The Gen9 code itself (execlists, Gen9 PPGTT encoders, the `ocloc` Gen9 binaries) **does not carry over**: keep the
encoders separate, as OT-124 §8 says for AMD.

**What it needs, in order:**
1. **Identify-only probe.** PCI ID, BAR inventory, GT/media tile layout, fuse registers for the Xe-core count.
   No writes. Keeps the GOP framebuffer. QEMU proves only that the probe stays inert on absent hardware.
2. **The VT-d graphics domain.** Today the iGPU sits in the VT-d **identity domain** (ADR-050, ADR-076): GPA ==
   HPA, no fence. ADR-077 amendment 2 already says a userland compute queue needs the graphics VT-d narrowing
   first. For inference the kernel is the only submitter (the same "kernel-trusted, manifest-only" stage as P1), but
   the weights and the KV cache are governance-adjacent memory, so **the narrowing should precede the first real
   inference dispatch**, not follow it. This is also a Panther Lake VT-d bring-up (the Zenbook's IOMMU has not been
   exercised for the GPU).
3. **GuC firmware.** On Xe2 and later, Intel's own driver submits through the GuC microcontroller: the CPU writes
   work to a GuC-managed queue and the GuC schedules the engines. The execlist path we use on Gen9 is legacy and
   not the supported path on these parts. So the first silicon rung is **loading and authenticating the GuC
   binary** (via the GSC/HuC chain, as required on this generation), then the GuC's host interface (CTB). This is
   the single largest uncertainty: it is firmware-mediated, blind, and the firmware has to be shipped. **The licence
   question for J.c. is §7 Q2** (the same shape as his AMD decision of 2026-12-04).
   - Can compute on Xe3 bypass the GuC with execlists? In mainline `xe`, `xe_device_uc_enabled()` returns `true`
     unconditionally: the execlist code exists but is unreachable (§5). Plan on GuC; trap-mining may still test
     whether execlists work, as a cheaper first submission path.
4. **Memory and fences.** Per-context PPGTT (Xe3 page-table format), a seqno fence via a post-sync write, all
   buffers from `dma_arena` under the narrowed domain. Integrated GPU: the weights stay where they are (same
   physical memory), mapped, not copied. This is the main thing an iGPU buys us.
5. **A compute walker.** `COMPUTE_WALKER` with an indirect state heap. **There is no public Xe2 or Xe3 PRM** (§5),
   so Mesa's `genxml/xe3.xml` and `intel_device_info_ptl` (MIT) are the reference for the encodings.
6. **Kernels.** The Gen9 path compiles OpenCL C with a pinned `ocloc`/IGC (ADR-032 D4). Whether a pinned IGC
   emits Xe3 is open (its README stops at Xe2; Xe3 appears in its source). Mesa's new `jay` compiler states Xe3
   support, and `src/intel/executor` shows how Mesa runs raw kernels. G0 picks one. So the matvec and GEMM kernels can be OpenCL C compiled offline to Xe3
   binaries, pinned by hash, exactly like the blur kernel. **XMX** (the int8 matrix units) are reached from OpenCL
   through Intel's subgroup matrix extensions; that is a later rung, after a plain int8 kernel is byte-correct.
7. **Inference ops.** Q8_0 matvec and GEMM first (the 90%+ of time), then attention, RMS norm, RoPE, SwiGLU as
   ordinary kernels. Until all are on the GPU, ops are split CPU/GPU on shared memory with fences between them.

**Compute without display: yes.** The render/compute engines are separate from the display engine. We never touch
display: the GOP framebuffer stays, and the compute path must never reach scanout (ADR-077 amendment 4 already
forbids it).

**Expected gain:** decode ~1.2× over an optimized CPU (and ~3.5× over today's), prefill ~10× over an optimized CPU.
The CPU is also freed for the desktop while Arthur thinks.

**Testing:** QEMU has no Xe3. The service seam (op batches, fences, the oracle, the kill-switch) is tested against
`accel_sim` and virtio-accel in QEMU, on the same `AccelDriver` trait. **Every claim about the GPU itself is a
Zenbook run**, so every GPU rung carries the blind-hardware failure-mode table and photo/log-sink evidence
(the Zenbook rule: photos allowed, the guard on, the Windows NVMe never written).

### 2.3 (a) Gen9 through the existing accel driver

**What's missing for a transformer:** int8/f16 matvec and GEMM kernels (OpenCL C through the pinned `ocloc`, the
proven path), buffer binding for large weight tensors, attention and the element-wise ops, and SLM/barriers, which
P1 deliberately avoided (ADR-077 §0, decision 3). The OT-110 carries (SIMD32 for matmul/add) apply here.

**Why it doesn't pay for Arthur:** a UHD 630 has 24 EUs, about 0.4–0.45 fp32 TFLOPS, and **no int8 dot
instruction** (DP4A arrives with Gen12). It shares DDR4 with an 8-core AVX2 CPU whose own fp32 peak is about
1 TFLOPS. So for Arthur, Gen9 is slower than the CPU beside it, for both decode and prefill.

**What it is worth:** a place to build and prove the **GPU inference governance** (fenced weight mapping, the
inference op batch, the logit oracle, the kill-switch) on a GPU we already drive. But that silicon proof has no box
(OT-110), and the same governance can be built against `accel_sim` in QEMU, then proven on Xe3. **Recommendation:
don't spend Arthur-lane cycles on Gen9.** If J.c. keeps the OptiPlex, the Slice-4 EU proof is OT-110's question, not
this lane's.

### 2.4 (c) Radeon GCN on the Lenovo

OT-124's ladder reaches **fixed compute dispatch at rung 5**, after identify (1–3 cycles), the AMD-Vi fence (3–8+),
SDMA (4–10+), 2D, and CP/MEC/RLC firmware. The APU has 2 CUs (128 lanes, about 0.2 fp32 TFLOPS) on single-channel
DDR3 at 12.8 GB/s. Even a perfect 0.5B Q8_0 decode there is ≥ 41 ms/token on bandwidth alone.

**The finding that matters more for the Lenovo:** Puma has **no AVX2**, so Arthur's `AutoAvx2` selection falls to
the **scalar** dot. The host scalar path measured 3.7–9.1 s/token (#94, at opt-level 0); even at opt-level 3 it is
far slower than the AVX2 path. **An SSE4.1/AVX1 Q8_0 dot is what makes Arthur usable on the Lenovo**, and it comes
out of C1's restructuring almost for free (the same tiling with 128-bit `pmaddubsw`). I'll tell the PM so Seat K can
plan around it.

### 2.5 (e) The Zenbook's NPU

On paper the Panther Lake NPU has high int8 throughput (see §5 for the stated figure). In practice:
- the host driver protocol is documented only through Intel's GPL kernel driver (`accel/ivpu`, principle only);
- the NPU runs Intel firmware that must be shipped (`vpu_50xx_v1.bin`, binary-only licence), and jobs are compiled
  blobs. The compiler is open source (`npu_compiler`, Apache-2.0, MLIR), and the user-mode driver (MIT) documents
  the job format. So it is reachable, but only by carrying a very large C++/MLIR compiler offline and its output
  format;
- decode is capped by the same shared memory as the CPU and the GPU.

**Not worth a rung now.** Revisit only if the Xe3 route stalls on firmware, since both need Intel firmware anyway.

### 2.6 (d) The CPU: AVX-VNNI / AVX2 int8 kernels (the floor, and the first rung)

1. **C1: a tiled Q8_0 matvec.** 4–8 weight rows in flight, `vpdpbusd` (AVX-VNNI) or `pmaddubsw`+`pmaddwd` (AVX2) per
   32-value block, horizontal sums deferred and done for several rows at once, F16C for the scale, and each row's
   `f32` sum in today's order so the bytes don't change. The same structure in 128-bit form covers SSE4.1 (the
   Lenovo). **Expected:** decode moves from instruction-bound toward the bandwidth roof: about 2–3× at 7B, less at
   0.5B where the serial non-matvec work is a bigger share.
2. **C2: batched prefill.** The prompt goes through each layer as a matrix: one weight-row load serves every prompt
   token. Attention for prompt position *p* is computed exactly as decode computes it (same order), so **logits and
   KV bytes equal token-at-a-time, bit for bit**. Prefill becomes compute-bound: at ~1.5 TOPS sustained across the
   Zenbook's 16 cores (to be measured by C0), a 7B prompt runs at ~100 tokens/s.
3. **C3: lm_head on the last prompt token only** (already the `fixed` path in the bench; check it is what the kernel
   ships), and the non-matvec serial work in parallel where it is big enough to pay.

**C1 byte identity, the argument.** The C1 code carries the same text (`mod vnni`'s doc comment in
`kernel/src/ai/ops/qk_matmul.rs`, PR #183), and relay 567 (Jarvis) passed the shape argument as item 2. The argument
has four parts.

*Today's computation.* For one output (activation row *r*, weight row *c*) the per-column path
(`vec_dot_block_q8_0_q8_0`, scalar and AVX2 alike) does, block by block in block order, starting from `sum = +0.0`:

```text
dot_b = Σ over the block's 32 lanes of (w as i8 as i32) * (a as i32)     an exact i32
d_b   = f16_to_f32(w.scale) * a.d                                         one f32 multiply
sum   = sum + d_b * (dot_b as f32)                                        one f32 multiply, then one f32 add
```

*1. `vpdpbusd` is unsigned × signed, so the weights are biased and corrected.* `vpdpbusd` multiplies an unsigned byte by
a signed byte, adds four adjacent products and adds that to an i32 lane, wrapping without saturation. The weight bytes
are signed, so the kernel flips their top bit: `w ^ 0x80` read as unsigned is `w + 128`, in 0..=255. Then
`Σ (w + 128)·a − 128·Σ a = Σ w·a`. The correction `128·Σ a` comes from one more `vpdpbusd` with an all-ones unsigned
operand (giving `Σ a` per four lanes), shifted left by 7. This holds for every byte value, `−128` included, so it doesn't
rely on the quantizer never producing `−128`. A host test checks the identity on all 65,536 (w, a) pairs.

*2. Bounds on every intermediate, none near i32's limits.*

| Intermediate | Range | Why |
|---|---|---|
| a `vpdpbusd` lane, biased weights (4 products) | −130,560 … 129,540 | 4 × 255 × (−128) and 4 × 255 × 127 |
| a correction lane, `Σ a` over 4 lanes, ×128 | −65,536 … 65,024 | 4 × (−128) × 128 and 4 × 127 × 128 |
| a corrected lane, `Σ w·a` over 4 lanes | −65,024 … 65,536 | 4 × (−128) × 127 and 4 × (−128) × (−128) |
| one block's dot after the two `vphaddd` stages and the half-add (32 products) | −520,192 … 524,288 | 32 × (−128) × 127 and 32 × (−128) × (−128) = 32 × 128 × 128 |

Every value fits in i32 with orders of magnitude to spare, so the wrapping `vpdpbusd` never wraps. Every block dot's
magnitude is at most 524,288 < 2^24, so `dot_b as f32` (`cvtdq2ps` here, `as f32` today) is exact: nothing rounds.

*3. The integer accumulator resets every block.* Each block's `vpdpbusd` starts from a zero vector, so no integer
carries from one block to the next; the bounds above are per block and don't grow with the row length. The block's
corrected dot is reduced to one i32 per output, converted to f32 once, scaled and added to the f32 running sum. Only
that f32 sum carries across blocks, as it does today.

*4. The f32 operations are today's, in today's order.* `f16_to_f32` is exact for every input; the vector form is an
integer bit rearrangement with one exact subtraction for subnormals, checked against the scalar conversion on all
65,536 inputs. Then, per output lane: `d_b = f16_to_f32(scale) * a.d` (one `mulps`), `d_b * (dot_b as f32)` (one
`mulps`), and `sum + that` (one `addps`). These are single IEEE-754 binary32 operations, rounded to nearest-even, with
no fused multiply-add, the same operands in the same order. Each SSE lane is one output with its own running sum,
starting from `+0.0`, so every output sees exactly today's sequence of roundings. Columns that don't fill a tile of
four use the per-column AVX2 dot itself.

The host KATs check the result: tiled vs scalar bytes over every model shape (0.5B to 7B, the 0.5B lm_head), 200
randomized shapes with edge scales, more than four rows, and `−128` activation bytes. The boot self-check repeats a
small case on the running machine and latches the kernel off for good on a mismatch.

**Testing:** all host KATs for bytes. QEMU's TCG implements AVX2 but **not AVX-VNNI**: QEMU 10.2.3, the gate's
version, leaves it out of `TCG_7_1_EAX_FEATURES` (`target/i386/cpu.c:1024`), so the gate's guest reports `vnni=no`
and runs the fallback. The VNNI form is covered by the host KATs (run on an AVX-VNNI host) and the Zenbook ride-along.

### 2.7 On a capable machine (J.c., 2026-12-04: the real target)

J.c.: *"the hope is that our OS is going on capable machines… we are just testing on old cheap ones because of
funds."* So the machines we own are where each route is **proven correct**; capable machines are where its speed
**matters**. The table gives roofline estimates (weight bytes ÷ bandwidth for decode; compute for prefill), not
measurements, for Qwen2.5-7B Q8_0 (7.5 GB per token) and a 2,000-token page.

| Machine class | Memory bandwidth | Best route | 7B Q8_0 decode | 2,000-token page | What we'd need that we don't have |
|---|---:|---|---:|---:|---|
| **Zenbook (ours)**: 4 Xe3-cores, LPDDR5X-8533 | 136.5 GB/s shared | CPU after C1–C2; Xe3 for prefill | ~80 ms CPU, ~65 ms GPU | ~20 s CPU, ~2 s GPU | §2.2 |
| Panther Lake with Arc B390 (12 Xe3-cores), LPDDR5X-9600 | 153.6 GB/s shared | same driver, 3× the GPU | ~55 ms | **~0.7 s** | nothing beyond §2.2: the same Xe3 driver, more cores |
| Desktop CPU, DDR5 dual channel | ~90 GB/s | CPU (C1–C2) | ~100 ms | ~10–20 s (more cores) | nothing: the CPU lane covers it |
| Large unified-memory APU (256-bit LPDDR5X) | ~250 GB/s | its iGPU | ~35 ms | ~1 s | a driver for that GPU family |
| **Desktop with a discrete GPU** (16–24 GB VRAM) | **450–1,000 GB/s** in VRAM | the dGPU | **~8–17 ms** | **< 1 s** | a dGPU driver (a new route, not in the dispatch) |

What this changes:
- **Seat L's decode conclusion is a property of shared-memory machines.** On a discrete GPU, decode is bound by VRAM
  bandwidth, 4–7× the system memory's, so there the GPU wins decode too, by that factor. That is the strongest
  case for GPU work on capable machines, and the iGPU routes in this THINK don't reach it.
- **The Xe3 driver carries straight to the bigger Panther Lake parts**: the same driver gives ~3× the prefill on a
  12-core part. That makes route (b) worth more on capable machines than on ours.
- **The CPU rungs pay everywhere**, capable or not, and they are the floor every GPU route falls back to.
- **The governance work transfers whole**: the fenced weight mapping, the inference op batch, the logit oracle and
  the kill-switch are per-`AccelDriver`, not per-vendor. Built once on Xe3, they are ready for a dGPU backend.
- **A discrete-GPU route** (which vendor and generation) is a decision for J.c. once a capable target machine is
  named. It isn't in this ladder; §7 Q8 asks.

### 2.8 Two models: small for quick replies, larger for writing and browsing

J.c. approved a larger, slower model with today's small one kept for quick replies (2026-12-04). Seat L owns which
model handles which task, and the routing. This lane owns making both run together:
- **Both resident.** On the Zenbook: 0.68 GB (0.5B Q8_0) + up to 8.1 GB (a 7B/8B Q8_0) + their KV caches fits easily
  in 32 GB. Both are arena-registered models under the residency rules (ADR-036–042). ADR-049's live swap is for
  machines where they don't both fit.
- **One generates at a time by default.** On a shared-memory machine both models draw on the same bandwidth, so
  running them together slows both. The quick-reply model **preempts** at token boundaries: a greeting or intent
  arriving mid-generation runs its few tokens, then the long generation resumes from its KV cache. This needs a
  token-boundary yield in the generate loop. It is a scheduler change, so it carries the concurrency pitfall-bank
  consult and a cross-family review.
- **Once the GPU works, a natural split:** the large model on the GPU, the small one on the CPU, so a greeting never
  waits for a page's prefill. On a discrete GPU the two don't even share bandwidth.
- **Measured per model:** M0 times both, alone and with the small one interleaved into the large one's generation,
  so the quick-reply latency under load is a number, not a hope.
- **Seat L's routing decision** (which intents go to which model) is the input; the two-model rung (C3b, §6) is the
  plumbing.

### 2.9 How far a capable CPU alone gets (no new driver)

J.c. (2026-12-04): *"when someone installs this on a regular computer with a good graphics card, like a 5090, then
Arthur would be a way more capable agent."* Before any driver, the CPU lane (C1–C2) already scales with the machine.
Roofline estimates, with decode at ~70% of peak bandwidth and prefill at ~50% of the int8 peak. File sizes are
approximate for Q8_0 (8.5 bits per weight) and Q4_K_M (~4.8):

| Machine | Peak bandwidth | 7B Q8_0 (7.5 GB) | 14B Q4_K_M (~9 GB) | 32B Q4_K_M (~19 GB) | 70B Q4_K_M (~42 GB) | 2,000-token page |
|---|---:|---:|---:|---:|---:|---|
| Zenbook (ours) | 136.5 GB/s | ~80 ms (12 tok/s) | ~95 ms (10) | ~200 ms (5) | — (32 GB) | 7B ~20 s |
| Desktop, 2-channel DDR5-6000 | 96 GB/s | ~110 ms (9) | ~135 ms (7) | ~280 ms (3.5) | needs 64 GB; ~620 ms | 7B ~10 s on 16 cores |
| Workstation, 8-channel DDR5 | ~300 GB/s | ~35 ms (28) | ~45 ms (22) | ~90 ms (11) | ~200 ms (5) | with AMX int8, 32B ~10 s |
| **Desktop + 32 GB discrete GPU (5090 class, OT-130)** | **~1.8 TB/s** VRAM | ~6 ms (170) | ~7 ms (140) | **~15 ms (65)** | doesn't fit in 32 GB; split with CPU | 32B **< 1 s** |

What it says:
- **A capable CPU alone makes a 14B model chattable** on a desktop, and a 32B model on a workstation. That needs C1–C2
  plus kernel forms for wider vectors (AVX-512 VNNI). **AMX** (Intel workstation tile units) is a big prefill lever,
  but it brings large extended register state the kernel must save and restore. That is a separate rung with its own
  concurrency pitfall-bank consult.
- **The 5090 is the step J.c. described:** a 32B-class model at ~65 tokens/s, with pages read in under a second.
  That is OT-130's driver. This lane makes sure the seam is ready for it (§4.1) and that the tier picker (§2.10)
  chooses it when it's there.

### 2.10 Model tiers: Arthur uses the most capable model the machine can run (B-12)

**The rule:** Arthur keeps the small model for wake and quick replies on every machine, and adds the largest
**working** model that the machine runs at ≥ 10 tokens/s, with room left over.

**The tiers** (candidates per tier come from M0 and Seat L; the sizes are classes, not final picks):

| Tier | Model class | Typical machine | Runs on |
|---|---|---|---|
| **Q** (always) | 0.5B Q8_0, today's | every machine | CPU |
| T1 | ~1.5–2B | no AVX2 (the Lenovo), or < 8 GB RAM | CPU (scalar/SSE) |
| T2 | ~4B (Seat L's floor for writing) | 16 GB, AVX2 | CPU |
| T3 | ~7–8B (Seat L's web-step class) | 16–32 GB, ≥ ~60 GB/s, or a working iGPU | CPU or iGPU |
| T4 | ~14B | ≥ 32 GB and ≥ ~150 GB/s, or a GPU with ≥ 12 GB | CPU or GPU |
| T5 | ~32B | a GPU with ≥ 24 GB (5090 class), or a workstation CPU (≥ 250 GB/s, ≥ 64 GB) | GPU or CPU |

**What is measured**, at install and again at each boot (cheap, and hardware can change):
- **Memory:** total RAM, what's free for models after the system's reserve, and VRAM per GPU.
- **Processor:** CPUID features (AVX2, AVX-VNNI, AVX-512 VNNI, AMX) and core counts by type.
- **Bandwidth:** C0's streaming-read probe (about a second).
- **Graphics:** each GPU's PCI vendor and device ID, and whether we have a driver for it that **passed its logit
  oracle on this machine** (§4). A GPU without a passing driver counts as no GPU.
- **Space on the model volume.**
- **Then a real measurement:** the chosen model's ms/token and prefill on a fixed prompt. Tables propose a tier;
  the measurement confirms it. A model below the bar drops one tier.

**Who decides:**
- **The OS proposes:** the kernel reports the measurements, and the setup and Settings UI (userland) applies the rule.
- **The owner decides:** they see the proposed tier with its measured speed and its size, and can pick up (slower,
  more capable) or down. The choice is a recorded setting, and Arthur never changes it silently. A later boot that
  finds the hardware changed proposes again.
- **Seat L decides** which tasks go to which model (§2.8). This lane supplies the measured speeds.

**How a larger model reaches a machine with room for it:**
1. **The image ships Q, and possibly T2,** so Arthur works offline from the first boot.
2. **A larger tier is a separate, pinned model file** (pre-converted `.neom`), with its BLAKE3 hash pinned in a
   manifest inside the image, in the same way `boot_model_logic.rs` pins today's model. Only weights under a
   licence we can ship (Apache-2.0 or MIT, per Seat L's survey).
3. **It arrives one of three ways, each started by the owner, with its size shown first:**
   - from extra installer media (a models volume);
   - from a USB stick;
   - downloaded through the fetch broker from the pinned source.
4. **Every path ends the same way:** verify the hash against the manifest, write it to the model volume (NeoFS
   large-file path), run the logit and parity checks, then swap it in (ADR-049).
5. **While it arrives, Arthur keeps working on Q.** Downloading is the only network use. Inference never uses the
   network.

---

## 3. The model plan

Seat L owns *which* model Arthur needs and the task half of M0 (the intent KAT, the writing rubric, web-task
success); this lane owns M0's speed half (rung M0, §6). Seat L's finding (`docs/THINK-2026-12-04-arthur-acts.md`
§3.6): the ~4B class for writing (S1), ~8B plus GPU prefill for websites (S2), and possibly two resident models. The
candidate list is agreed through the PM. What each route makes practical on the Zenbook (32 GB), with "chattable" taken as ≥ 10 tokens/s decode and
a short-prompt reply starting in ≤ 1 s:

| Model | Q8_0 file | Q4_K_M file | Today's CPU | After C1–C2 | With Xe3 |
|---|---:|---:|---|---|---|
| Qwen2.5-0.5B | 0.68 GB | 0.49 GB | yes (77 tok/s) | yes | yes |
| Qwen2.5-1.5B | 1.6 GB | 1.0 GB | yes (~20 tok/s), pages slow | yes, pages ~3 s | yes |
| Qwen2.5-3B | 3.3 GB | 2.0 GB | borderline (~8.5 tok/s) | **yes (~28 tok/s), pages ~8 s** | yes, pages ≤ 1 s |
| Qwen2.5-7B | 8.1 GB | 4.7 GB | no (~4 tok/s, pages ~7.5 min) | **Q8_0 ~12 tok/s; Q4_K_M ~20 tok/s; pages ~20 s** | **~15 tok/s; pages ~2 s** |
| 14B class | 15.7 GB | 9.0 GB | no | Q4_K_M ~10 tok/s; pages ~40 s | Q4_K_M ~12 tok/s; pages ~4 s |

(After-C1–C2 and Xe3 columns are bandwidth/compute roofs from §2.1, not measurements.)

What a bigger model needs beyond speed:
- **`.neom` has a 2 GiB cap (found during M0, 2026-12-05).** `NEOM_MAX_FILE_SIZE = 2 GiB` in
  `kernel/src/ai/model_logic.rs` is enforced by the validator, by the model-load syscall's buffer
  (`arch/x86_64/syscall.rs`) and by the test harness. Qwen2.5-1.5B Q8_0 (1.89 GB) fits; **every candidate from ~2B
  Q8_0 up does not** (3B 3.3 GB, 4B ~4.3 GB, 7–8B 8+ GB). Raising it is a kernel change with its own review: the
  load path reads the whole file into one buffer, so the cap also bounds that allocation. Until then, M0's host
  parity for the larger candidates reads their weights from the GGUF directly (as the harness's F32 control already
  does), and C3 carries the cap change.
- **`.neom`:** offsets are already `u64` and absolute (ADR-028), so >4 GB files are representable once the cap is raised. To check in the
  model rung: an **untied `output.weight`** (7B has one; 0.5B–3B tie it to the embedding), the 7B's different vocab
  size (152,064), `head_dim` 128 (the 0.5B is 64), and the importer's pins (BLAKE3, the boot-model pin in
  `boot_model_logic.rs`).
- **NeoFS:** a 4.7–8.1 GB file needs the double/triple-indirect path (ADR-064); triple-indirect is parsed but only
  direct, single and double are fixture-covered. A large-file read KAT is part of the model rung.
- **Memory:** model plus KV must fit the arena with the residency rules intact (ADR-036–042). The 7B Q8_0 is 8.1 GB.
- **KV cache:** f32 today (`kv_cache.rs`). Per token: 0.5B 12 KB, 3B 72 KB, 7B 112 KB. At the 2,048-token prompt cap
  (`MAX_GENERATE_PROMPT_TOKENS`), a 7B needs 230 MB; at 32K context, 3.7 GB. An f16 KV halves that but changes
  numerics, so it would be its own rung with its own drift measurement, not a silent switch.
- **Quality bar:** the quant-drift harness (`tools/quant-drift-tests/`, PR #84) applies unchanged to any new model:
  bar A against llama.cpp, bar B against the same checkpoint's F16.

---

## 4. Governance

GPU inference stays under the kernel's accelerator governance. None of this needs a new cross-cutting invariant.

| Requirement | How |
|---|---|
| **I-14(c1): fenced DMA** | Every buffer the GPU can reach (weights, activations, KV, the op batch) is allocated with `DmaBuffer::alloc_in_arena` and published with `dma_arena::fence(...)` before submission; `fence_refusals` stays 0. Same discipline as P1's four submit sites (OT-63 Slice-4 fix). |
| **I-14(c2): IOMMU** | The Xe3 iGPU moves from the VT-d identity domain to a translated graphics domain that maps only the arena, **before** the first inference dispatch on silicon. A negative control (an unmapped access faults and is logged, governance sentinels unchanged), like `accel_intel_blur_silicon_narrowed`. |
| **Cap-gated submission** | Inference stays kernel-internal: `sys_generate` / `sys_infer_run` hold the authority, and no process gets a GPU queue (ADR-077 amendment 4). The GPU path is chosen by the kernel's placement policy (ADR-036), never by the caller. |
| **Residency** | Weights are registered tensors with a device home; the residency daemon and the synchronous direct-reclaim backstop (I-2) work unchanged. On an iGPU "resident" means "mapped in the GPU's page tables", not copied. |
| **KV-cache governance** | KV tensors stay arena-registered fixed-footprint tensors (BUILD-8.5 Option A). The GPU path maps the same tensors; it does not get its own KV allocator. |
| **I-14(a), (b)** | No GPU interrupt handler takes a governance lock (completion by polled seqno first, as P1 does; an ISR later is gated on the OT-59 wake-race family per OT-63). A hung GPU job hits the submit deadline, the request degrades to the CPU path, and governance never waits on the GPU. |
| **Kill-switch** | GPU inference is a compile-time feature (default off) plus a runtime switch. Off ⇒ the CPU path, **bit for bit**: a QEMU scenario compares the full logit bytes and generated tokens of the GPU-feature-built kernel with the switch off against the product kernel. The CPU rungs have their own kill-switch (feature off ≡ today's dot), and in addition their **on** state is byte-identical, which is a stronger property. |
| **The logit oracle (GPU vs CPU)** | Same `.neom`, same prompts (the 30-prompt KAT). The GPU will not be bit-identical: it accumulates in a different order and the CPU's element-wise ops are soft-float. **Tolerance:** max \|Δlogit\| ≤ 0.05 at every position (the CPU path itself is within 0.054 of an independent float64 forward, so this keeps the GPU inside the same error budget), **and** identical top-1 wherever the CPU's top-two gap exceeds 0.5. Every greedy reply that differs must differ first at a near-tie (gap < 0.5). Fail-closed: a run that misses the bar disables the GPU path for that model and logs why. The oracle runs once per model load on silicon, on a pinned prompt, before Arthur uses the GPU. |

### 4.1 The seam to "a GPU" doesn't assume Intel

A second vendor's driver (OT-130's NVIDIA card, OT-124's Radeon) runs Arthur's kernels by implementing the existing
`AccelDriver` trait (`kernel/src/drivers/accel/mod.rs`) plus the inference contract below. Nothing in this contract
is Intel-specific: GuC, PPGTT, execlists and `ocloc` binaries stay inside `accel_intel*`.

| The driver must provide | Already in the trait? | Notes |
|---|---|---|
| `descriptor()`: device, memory kind (**shared** with the CPU, or **own VRAM**), and a bandwidth hint | partly: `AccelDescriptor` has `memory: AccelMemoryKind` (`HostRam` / `DeviceArena` / `DmaBuffer`), which says where storage lives, not whether the device shares the CPU's memory | add a shared-or-own-VRAM flag and a bandwidth hint, which the tier picker (§2.10) and the residency layer read |
| `capacity_bytes()` for residency | yes | VRAM size on a discrete GPU; `None` on shared memory |
| `alloc` / `free` / `copy_to_device` / `copy_from_device` | yes | on shared memory, the residency layer maps weights without copying; on VRAM it copies once at load |
| Submission **by operation, not by binary**: new `ComputePipeline` variants (`MatVecQ8_0`, `GemmQ8_0`, `RmsNorm`, `Rope`, `GqaAttentionCached`, `Swiglu`, `Add`, `Logits`), each defined by the CPU code as its reference | the mechanism yes (`submit_compute_pipeline`); the variants no | the existing `ComputePipeline` is already op-level (`SeparableBlur`), not a blob. Each driver ships its own pinned binaries for each op (OpenCL C via `ocloc` for Intel, its ISA for the others) |
| `poll` / `wait` on a seqno fence, with a deadline | yes | when the deadline passes, the request degrades to the CPU path |
| **Containment** before admission: its DMA is in a translated IOMMU domain (I-14(c2)), and every buffer is from `dma_arena` (c1) | a precondition, not a method | a discrete GPU also DMAs into system memory, so the same rule applies |
| The **logit oracle** passes at model load (§4) | no; it lives in the inference layer, not the driver | vendor-neutral; a driver that fails it is not used |
| ADR-033 accounting, and the kill-switch | yes | |

**What this lane builds is vendor-neutral by construction:** the inference op variants, the placement of ops on a
device, the logit oracle and the tier picker. The Xe3 driver is the first implementation of the contract, not its
definition. The first rung that adds the op variants (G5 or earlier, against `accel_sim`) puts this table in an ADR,
so OT-130 can build against it.

## 5. Prior-art survey

(Filled from primary sources; licences read from each project's LICENSE file, last commits read with `git` or the
host's API on 2026-12-04.)

All licences below were read from the LICENSE file at HEAD of a shallow clone, and each latest commit from
`git log -1` on that clone (2026-12-04). The GitHub API was not reachable from this session, so a project's
**archived** flag comes from its README. Nothing from these repos was built or run.

**LLM runtimes**

| Project | Licence | Latest commit | State | Relevant | What we'd take |
|---|---|---|---|---|---|
| llama.cpp (`ggml-org/llama.cpp`) | MIT | `59b7165`, 2026-12-03 | alive | Q8_0/Q4_K block layouts; the CPU AVX-VNNI Q8 dot (`_mm256_dpbusd_avx_epi32`); a Vulkan `mul_mat_vecq` using int8 dot-product (`dotPacked4x8EXT`) with Intel Xe and AMD GCN tuning; a SYCL backend for Intel iGPUs (its docs call iGPUs under 80 EUs "too slow"); OpenCL aimed at Adreno | **Design, and code where it fits** (the int8 dot structure for C1; the GPU matvec shape for G6) |
| ggml (`ggml-org/ggml`) | MIT | `dc99f96`, 2026-12-03 | alive | the tensor library under llama.cpp | as above |
| llamafile (`Mozilla-Ocho/llamafile`) | Apache-2.0 | `3c6f7c5`, 2026-12-01 | alive | tinyBLAS `sgemm.cpp`: tiled CPU GEMM for quantized prefill | **Design** for C2's tiling |
| candle (`huggingface/candle`) | MIT OR Apache-2.0 | `27c7147`, 2026-12-03 | alive | pure-Rust quantized kernels (`k_quants.rs`, `avx.rs`, `repack_x86.rs`, `fast_mmvq.rs`), GGUF reader | **Code** candidates for C1 (Rust, small), checked against our byte-equality bar |
| burn (`tracel-ai/burn`) | MIT OR Apache-2.0 | `3076eeb`, 2026-12-03 | alive | CubeCL GPU backends; `burn-flex` claims `no_std` | design reading |
| cubecl (`tracel-ai/cubecl`) | MIT OR Apache-2.0 | `23a5ea6`, 2026-12-03 | alive | Rust kernels emitted as SPIR-V | nothing now: it needs a Vulkan driver we don't have |

**Intel GPU**

| Project | Licence | Latest commit | State | Relevant | What we'd take |
|---|---|---|---|---|---|
| Mesa (`gitlab.freedesktop.org/mesa/mesa`) | MIT (`docs/license.rst`; `SPDX: MIT` in `src/intel`) | `88cac0c`, 2026-12-04 | alive | **Xe3:** `XE3_FEATURES` (ver 30) and `intel_device_info_ptl`; Panther Lake PCI IDs; `genxml/xe3.xml` (register and command layouts); the new `src/intel/compiler/jay` compiler ("supports Xe2 … and Xe3 (Pantherlake)"); `src/intel/executor`, a tool that runs raw kernels on Intel GPUs. **Gen9:** `gen90.xml` | **Code and design.** The register/command source of truth for Xe3, since there's no Xe3 PRM; `jay` or the executor's path as a possible kernel toolchain |
| compute-runtime (`intel/compute-runtime`) | MIT | `00942b8`, 2026-12-03 | alive | Panther Lake at production quality (`shared/source/xe3_core`); Gen8/9/11 frozen on the legacy 24.35 branch | design (command streamer setup, submission) |
| intel-graphics-compiler (`intel/intel-graphics-compiler`) | MIT | `6e4c45c`, 2026-12-04 | alive | README lists Gen9 to Xe2; Xe3 appears in source but not the README | **Open question for G0:** does a pinned `ocloc`/IGC emit Xe3 binaries? If yes, the ADR-032 D4 toolchain carries over |
| oneDNN (`uxlfoundation/oneDNN`) | Apache-2.0 | `57a00a6`, 2026-12-03 | alive | int8 GEMM on XMX (DPAS) | design, for the XMX rung |
| xetla (`intel/xetla`) | Apache-2.0 | `7a1acbd`, 2024-12-17 | **unmaintained** per README | XMX GEMM templates | design reading only |
| ipex-llm (`intel/ipex-llm`) | Apache-2.0 | `de6bce2`, 2026-01-28 | **archived** per README | iGPU int4/int8 LLM kernels | design reading only |
| OpenVINO (`openvinotoolkit/openvino`) | Apache-2.0 | `8a56a23`, 2026-12-04 | alive | GPU and NPU plugins | design |
| Linux `xe` driver | **MIT** on the files checked (`xe_device.h`, `xe_execlist.c`, `xe_guc.c`, `xe_exec_queue.c`, `xe_uc_fw.c`); per-file check required | `drivers/gpu/drm/xe`: `768b0a41`, 2026-12-02 (torvalds/linux master @ `28a23309`, 2026-12-04) | upstream, alive | `xe_device_uc_enabled()` returns `true` unconditionally: **submission is always through GuC**; the execlist code exists but is unreachable. `xe_uc_fw.c` pins Panther Lake GuC ≥ 70.54.0 with HuC and GSC | **Principle, per the dispatch**, until J.c. rules otherwise (§7 Q7): the files checked are MIT, which would make borrowing legal, file by file |

**Intel NPU**

| Project | Licence | Latest commit | State | Relevant |
|---|---|---|---|---|
| linux-npu-driver (`intel/linux-npu-driver`) | MIT | `ad10c53`, 2026-11-19 | alive | user-mode driver; Panther Lake (`0xb03e`, `vpu_50xx`) since v1.28.0; job and command-buffer format, ELF loading |
| npu_compiler (`openvinotoolkit/npu_compiler`) | Apache-2.0 | `0ce4ad6`, 2026-11-19 | alive | **the NPU compiler is open source** (MLIR); targets NPU 37xx–60xx |
| Linux `accel/ivpu` | GPL | `drivers/accel/ivpu`: `ce29b8f9`, 2026-11-21 (same master) | upstream, alive | boot and IPC protocol: principle only |

**Firmware** (`linux-firmware` @ `5ae5dd3`, 2026-12-03)

| Files | Licence file | Terms |
|---|---|---|
| `xe/ptl_guc_70.bin` (GuC 70.83.0), `xe/ptl_huc.bin`, `xe/ptl_gsc_1.bin` | `LICENSES/LICENSE.xe` | binary redistribution only, unmodified, notice kept, no reverse engineering |
| `intel/vpu/vpu_50xx_v1.bin` (NPU, Panther Lake) | `LICENSES/LICENSE.intel_vpu` | binary only, unmodified; the patent grant needs an OSI-approved open-source OS (MPL-2.0 qualifies) |
| `radeon/mullins_*.bin` | `LICENSE.radeon` | already approved by J.c. (2026-12-04) |

**Documentation** (search results only: intel.com and amd.com were not reachable from this session; to re-check in G0):
- Intel's graphics-for-linux reference lists PRMs up to Alchemist/Arctic Sound-M (2023). **No Xe2 or Xe3 PRM was
  found**, and an Intel community thread asks for one. So for Xe3, Mesa's `xe3.xml` and device info are the
  register reference.
- Core Ultra 9 386H: 4P + 8E + 4LP-E, **4 Xe3-cores** ("Intel Graphics", not the 12-core Arc B390), stated GPU
  40 TOPS and NPU 50 TOPS int8 (the GPU figure looks high for 4 Xe-cores; recheck on Intel's spec page). LLVM's
  `X86.td` models Panther Lake with AVX-VNNI (plus VNNI-INT8/INT16) and no AVX-512, which this THINK relies on.
- AMD: the Southern Islands (gfx6) ISA PDF is public; no primary link found for the Sea Islands (gfx7) one. Mesa ACO
  and radeonsi are the practical gfx7 references. No report found of llama.cpp's Vulkan backend on gfx7.

**AI-contribution policies:** nothing here is offered upstream, so no policy check is needed now. Any future
upstream offer checks the project's policy first (CLAUDE.md, survey rule 5).

**GPL code** (Linux's `i915`, `amdgpu`, `ivpu`, and any `xe` file without an MIT SPDX line) is read for principle only, never copied, per CLAUDE.md.
**Exact bytes** (register offsets, command encodings, firmware hashes) come from raw files fetched with `git`/`curl`,
never through a summarizing fetch.

## 6. The rungs

Each rung is one PR, with `scripts/worker-close-gate.sh`, the gate its `gate-plan` tier calls for, a kill-switch,
and the oracle that fits it.

**The kill-switch of each rung, and what "off" must equal.** Every rung's switch is a compile-time feature (off ⇒
not compiled) plus, where it runs on silicon, a runtime switch. "Off" is proven equal to the layer before it:

| Rung | Off means | Equals, bit for bit | Proof |
|---|---|---|---|
| C0 | feature `arthur-perf-probe` off | the product image, unchanged | product build hash/size check, as the timing image did |
| M0 | per-candidate import features off | today's single-model image | product build check; a variant's forward graph is selected by the model's metadata, and the shipped model's graph is untouched (its logit KAT unchanged) |
| C1 | feature `phase9-vnni-matmul` off, or the runtime switch off (`set_q8_0_vnni_enabled(false)`; a failed boot self-check latches it off for good) | today's per-column AVX2/scalar Q8_0 matmul | host KAT: off-path vs scalar bytes; **and** on-path vs scalar bytes over every model shape (the on-state is also byte-identical, so off ≡ on ≡ today) |
| C2 | feature off: prompts go through `advance` one token at a time | today's token-at-a-time prefill | host KAT and QEMU scenario: logits **and** every layer's KV bytes equal for every KAT prompt, batched vs token-at-a-time |
| C3 | the new model file absent | today's model, today's pins | boot reply and logit KAT unchanged |
| C3b | feature off: one model, no preemption | today's generate loop | each model's tokens identical to running alone; the off build's scheduler unchanged (product build check) |
| T0 | feature off: the boot model is today's fixed choice | today's model selection | product build check; same measurements ⇒ same tier (host KAT) |
| G1 | feature off: no probe | today's image (GOP only) | product build check; QEMU proves the probe inert |
| G2…G7 | feature off, or runtime GPU switch off, or the logit oracle failing at load | the CPU path at that point in the ladder (C1–C2 included) | QEMU scenario: logit and token bytes of the GPU-feature kernel with the switch off equal the product kernel's; each G rung's own on-state is checked against the previous rung's (G5's integer kernel byte-exact vs CPU, G6+ by the logit oracle within its stated tolerance) |

| Rung | What | Oracle | Gate tier | Review |
|---|---|---|---|---|
| **C0** | **Measurement probe, rides the next Zenbook run.** Default-off feature, not buildable into the product image. Prints: streaming read GB/s at 1, 4, 8, 16 threads and per core type; the `vpdpbusd` peak per core type; Arthur's Q8_0 per-piece split (`lm= mv= sw= at=`) at prompt lengths 30 and 512. Failure-mode/discriminator table per the blind-hardware rule. | Line format, in a QEMU scenario | quick | contained code (GPT-6-Luna, high) |
| **M0 (speed half)** | **Per-candidate speed, owned here (the task half is Seat L's).** Candidates agreed with Seat L through the PM (today's list: Qwen2.5-1.5B/7B, Qwen3.5-2B/4B, Qwen3-4B-Instruct-2507/8B, Phi-4-mini). For each: host-harness top-1 parity against llama.cpp (`tools/quant-drift-tests`), the importer and any forward-graph variant it needs (dense Qwen3's per-head q/k norm; Qwen3.5's hybrid at 2B/4B, run today at 0.8B; Phi-4-mini's architecture), then ms/token and prefill at 30 and 2,000 prompt tokens on the host and on the Zenbook (the same run as C0). Each variant is its own small PR. | llama.cpp top-1 parity (bar A) per candidate; the timing line format in QEMU | quick per variant; full-alone if the forward graph's core changes | contained code |
| **C1** | Tiled Q8_0 matvec (AVX-VNNI first; AVX2 and SSE4.1 forms later), exact f16 scales, rows in parallel, each row's sum in today's order. The byte-identity argument (the biased `vpdpbusd` and its correction, the bounds on every intermediate, the per-block reset, the f32 operation order) is in §2.6, and the same text is in `mod vnni`'s doc comment. | **Byte equality** with today's dot: host KAT over random and edge blocks, all 65,536 f16 scales, every shape Arthur uses; QEMU scenario on the real model logits | quick (full-alone if `par_matmul` changes) | contained code |
| **C2** | Batched prefill: the prompt as a matrix through each layer; causal attention per position in decode order. | **Logits and KV bytes** equal token-at-a-time, for every prompt in the KAT | full-alone if it touches the fork-join core | SMP/memory-core reviewer (GPT-6.1-Sol, high) if `par_matmul` changes |
| **C3** | Model scale-up, with Seat L's choice: import, pins, untied output, NeoFS large-file KAT, KV budget. | quant-drift bars A and B on the new model; the boot reply | full | contained code |
| **C3b** | Two resident models with token-boundary preemption: the quick-reply model interleaves into a long generation. | Each model's tokens byte-identical to running alone; quick-reply latency under load measured | full-alone (scheduler) | SMP/scheduler cross-family (GPT-6.1-Sol, high) |
| **T0** | The tier picker (B-12): kernel reports the measurements (§2.10), userland applies the rule, the owner sees and overrides. The first form picks between Q and one larger file. | Same inputs give the same tier (host KAT); the owner override is recorded | quick | contained code |
| **G0** | Xe3 research and trap-mining THINK: GuC load chain, CTB, PPGTT, `COMPUTE_WALKER`, VT-d for the iGPU on Panther Lake, the IGC/ocloc Xe3 target. Firmware licence decision (§7 Q2). No code. | — | — | cross-family review of the THINK |
| **G1** | Identify-only probe on the Zenbook (no writes, GOP kept). | log lines; QEMU proves it inert | quick + Zenbook run | contained code |
| **G2…G7** | VT-d graphics domain → GuC load → CTB → memory/fence → one integer kernel (byte-exact vs CPU) → Q8_0 matvec + logit oracle → GEMM prefill. | per rung; the logit oracle from G6 on | per rung | cross-family for every driver rung; Muse if the firmware loader is Claude-authored security-relevant code |

**Order:** C0 and M0's host parity start together (neither needs a GPU, and M0's numbers say how much the GPU
matters); the first Zenbook run carries C0 and M0's timing together. C1 and C2 follow, and M0 is re-timed after each
so the model choice sees the faster code. C3 is M0's chosen model going in.

**Lanes:** C0–C3 and M0 are one CPU lane. G0 can run in parallel now (no gate). G1 waits for a Zenbook run window. The CPU
lane takes the QEMU budget; the GPU lane is mostly bare-metal runs, so they don't compete for runners.

## 7. Questions for J.c.

1. **CPU first?** The measurements say the CPU gives 2–3× decode and 10–20× prefill with no driver and no firmware,
   byte-identical to today. The GPU gives the last ~10× on prefill. I'd start C0–C2 now and G0 in parallel. Yes or no?
2. **Intel GPU firmware.** The Xe3 route needs Intel's GuC (and the GSC/HuC chain it needs to authenticate) shipped in
   our images, under the `linux-firmware` licence for those files, with the same conditions as your AMD decision
   (pinned commit and hashes, unmodified, behind the driver's feature). OK to plan on that?
3. **A ride-along on the next Zenbook run** for C0 (a separate default-off image on the stick, a few minutes, photos
   and the log sink as usual). OK?
4. **Which Gen9 machine is still yours?** The OptiPlex 7080, the M710q (now runner `m910q-1`), both, neither? My
   recommendation is that Gen9 is not worth Arthur-lane work either way (§2.3).
5. **"Fast enough to talk to":** I've used ≥ 10 tokens/s and a reply starting within 1 s for chat, and a page read in
   under ~30 s. Are those your numbers?
6. **The Lenovo's RAM size**, when it arrives (it bounds which model Arthur can run there at all).
7. **The Linux `xe` driver's licence.** The dispatch says to read it for principle only. The upstream files I checked
   carry `SPDX-License-Identifier: MIT`, which would let us borrow its GuC loading and submission code file by file,
   with a per-file check. Keep it principle-only, or allow MIT files under the vendoring rule?
8. **A capable target machine.** Is there a specific capable machine (or class) you want Arthur tuned for? If it
   has a discrete GPU, that is a separate driver route (§2.7) worth more for decode than anything in this ladder.
