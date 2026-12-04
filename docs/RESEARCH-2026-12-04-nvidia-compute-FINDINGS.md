<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-130: Arthur on a discrete NVIDIA GPU — research findings

[R] Research snapshot: 2026-12-04; repository base `e9357c33e`.
Scope: research only, with no driver, firmware, dependency or inference changes.

Provenance convention for **every claim**, including tables:

- **[R] Read:** inspected the original source, raw upstream file, API response, or vendor document. A reported benchmark is evidence of what its publisher measured, not an independently reproduced result.
- **[S] Summary:** taken from another research/design report; not independently measured or established here.
- **[U] Unverified:** an inference, calculation, proposed design/gate, estimate, or unresolved question. It is not a measured result or an upstream promise.

[U] Recommendation: give Arthur a larger CPU model first, with an integer-dot optimization and batched prefill. Develop discrete-GPU support through the existing accelerator abstraction. NVIDIA is feasible enough to investigate, but reaching useful inference on consumer Blackwell is a **many-cycle, high-uncertainty program**. An available GPU does not presently accelerate Arthur merely by being installed. The first NVIDIA rung should establish a reproducible compiler/reference artifact and an inert device inventory, not promise inference speed.

## 1. What is open

### Source, licence, and freshness

[R] These are observed upstream tips or latest commits affecting the named subtree, checked on 2026-12-04. Dates are commit timestamps, not claims that every file changed then. NVIDIA publishes processed release snapshots; its commit history is not its internal development history. Raw metadata: [NVIDIA commit API](https://api.github.com/repos/NVIDIA/open-gpu-kernel-modules/commits?per_page=1), [Linux commit API](https://api.github.com/repos/torvalds/linux/commits?per_page=1), [Mesa mirror commit API](https://api.github.com/repos/chaotic-cx/mesa-mirror/commits?per_page=1). The Mesa GitHub repository used for raw retrieval is a mirror; the canonical project is [Mesa on Freedesktop](https://gitlab.freedesktop.org/mesa/mesa).

| Provenance | Project / inspected revision | Last commit observed | Licence and intended use |
|---|---|---|---|
| [R] | NVIDIA `open-gpu-kernel-modules`, `f6913565e860631c94879f463d0f3e0a7e7da9e2`, release 620.85.02 | 2026-12-02 01:23:10 UTC | Default individual-file MIT; linked Linux modules advertised MIT/GPLv2; exceptions below. Read device-management design. |
| [R] | Linux, `5dff0c81e94cd72d52bdfbb6044462c1be10f8d0` | 2026-12-04 18:50:55 UTC | Mixed per-file licences. Inspect Nouveau/Nova; no GPL code copied. |
| [R] | Nouveau subtree, latest affecting commit `9a3415a159e7615a7043280ccc4ac310199df697` | 2026-11-27 21:32:02 UTC | Inspected `nouveau_drm.c` has an MIT notice; `nvkm/subdev/gsp/gb202.c` is SPDX MIT. Linux dependencies remain separately licensed; do not call the whole Linux stack MIT. |
| [R] | Nova-Core subtree, latest affecting commit `3e3404c52370595e37eb5b942df169884f38a124` | 2026-10-06 22:09:45 UTC | Inspected Rust files SPDX GPL-2.0. Principle only. Nova-DRM inspected at the Linux tip above; this subtree date is **not** its separate freshness claim. |
| [R] | Mesa mirror, `e29e7ce473e41c27519f9ff39380473c6d3d9868`; Nouveau userspace subtree latest `00b024220022fdc415574ab434a237270067d04a` | Tree: 2026-12-04 20:17:01 UTC; subtree: 2026-12-04 15:16:46 UTC | NVK device/dispatch files and NAK compiler entry have MIT identifiers. Mesa overall is mostly MIT, with per-file exceptions. |
| [R] | `linux-firmware`, `f567178d07c4873df35be4c7ae6bf2f3d289e860` | 2026-12-04 17:48:21 UTC | GSP entry: `LicenseRef-LICENCE.nvidia`, binary redistribution subject to its terms. Not open firmware source. |
| [R] | `ggml-org/llama.cpp`, `8b8de44c287ae2390adbb7a6d7e251f514602c43` | 2026-12-04 20:15:14 UTC | MIT project; tensor kernels/backend design and comparison harness, not a native driver. |

[R] NVIDIA's [COPYING](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/f6913565e860631c94879f463d0f3e0a7e7da9e2/COPYING) makes the **individual file** the licensing boundary. The following differing notices were read in the downloaded source archive; this is not permission to import an entire directory without a transitive audit.

| Provenance | File or explicitly bounded file family | Differing terms |
|---|---|---|
| [R] | `kernel-open/nvidia-uvm/uvm_common.c` | GPL version 2 **or later**, in its own header. Exclude from any code reuse. |
| [R] | `kernel-open/nvidia-peermem/nvidia-peermem.c` | Choice of GPLv2 or the embedded OpenIB BSD notice; module string says Dual BSD/GPL. |
| [R] | `kernel-open/nvidia-peermem/peer_mem.h` | SPDX `Linux-OpenIB`. |
| [R] | `src/common/inc/nvSha256.h`, `src/common/src/nvSha256.c` | Three-clause BSD-style notice. |
| [R] | Files under `src/common/softfloat/source/` bearing the SoftFloat notice; `src/common/softfloat/COPYING.txt` | Three-clause BSD terms, not the package's default MIT notice. |
| [R] | `src/nvidia/src/libraries/libspdm/3.5.0/` files, and associated `kernel-open/nvidia/{library,internal,hal/library/cryptlib}/` headers bearing the libspdm notice | BSD 3-Clause notice, sometimes expressed as a link to the upstream licence. Retain the full applicable notice on any later import. |
| [R] | `src/nvidia/inc/libraries/nvport/clang/stdatomic.h` | SPDX `Apache-2.0 WITH LLVM-exception`. |

[U] This survey does not certify unlisted generated files or the transitive dependency closure for vendoring. A later extraction must inventory **each selected file**, retain its notices, and exclude GPL-only material. No upstream source was copied into this repository.

### The published kernel modules

[R] The [release README](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/f6913565e860631c94879f463d0f3e0a7e7da9e2/README.md) supports Turing and later GPUs, encompassing the RTX 20, 30, 40 and 50 consumer generations and supported newer workstation/datacenter devices. It does not support the earlier Maxwell/Pascal/Volta generations through this module flavour. Its PCI table, rather than the marketing family alone, is the selection reference.

[R] The source contains Linux interface layers (`kernel-open/`) and substantial OS-agnostic Resource Manager code (`src/nvidia/`), including PCI/device handling, GPU memory-manager/MMU code, channels, interrupts and the host side of GSP communication. `kernel-open/nvidia-uvm/` implements unified-memory support, including GPU page tables, faults and migration machinery. Modeset/DRM and peer-memory interfaces are also present. Examples: [memory manager](https://github.com/NVIDIA/open-gpu-kernel-modules/tree/f6913565e860631c94879f463d0f3e0a7e7da9e2/src/nvidia/src/kernel/gpu/mem_mgr), [Blackwell FIFO](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/f6913565e860631c94879f463d0f3e0a7e7da9e2/src/nvidia/src/kernel/gpu/fifo/arch/blackwell/kernel_fifo_gb202.c), [UVM](https://github.com/NVIDIA/open-gpu-kernel-modules/tree/f6913565e860631c94879f463d0f3e0a7e7da9e2/kernel-open/nvidia-uvm).

[R] Missing from that release are GSP-RM firmware source and NVIDIA's proprietary userspace compute implementation: the CUDA driver/runtime implementation, CUDA compiler backend/assembler, and libraries such as cuBLAS. The release README explicitly requires corresponding firmware and NVIDIA userspace from the **same driver release**. Thus it is neither a complete open CUDA stack nor a portable GPU service for our kernel.

### GSP firmware, origin and redistribution

[R] NVIDIA distributes `gsp_*.bin` with its driver; release 620.85.02 installs them under `/lib/firmware/nvidia/620.85.02/` ([vendor GSP chapter](https://us.download.nvidia.com/XFree86/Linux-x86_64/620.85.02/README/gsp.html)). Separately, upstream [`WHENCE`](https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/linux-firmware/+/f567178d07c4873df35be4c7ae6bf2f3d289e860/WHENCE) records extracted Nouveau firmware, including GB202 bootloader/FMC 570.144 and a GB202 GSP symlink to the GA102 570.144 binary. The origin recorded for the latter is NVIDIA's 570.144 `.run` package. NVIDIA's `nouveau/` extraction tools expose the packaging procedure; they do not expose firmware implementation source.

[R] The applicable [`LICENSES/LICENCE.nvidia`](https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/linux-firmware/+/f567178d07c4873df35be4c7ae6bf2f3d289e860/LICENSES/LICENCE.nvidia) §2.1.2 permits redistribution of **unmodified binaries**, with the licence, solely for operating systems distributed under an OSI-approved open-source licence. Section 2.1.3 forbids reverse engineering/decompilation/disassembly, restricts execution to NVIDIA-designed/sold-or-licensed processors, and forbids translation. The licence also retains termination and export conditions. This is narrower than a permissive source licence.

[R] Our AMD rule in [`CLAUDE.md`](../CLAUDE.md), “Unfamiliar features,” requires a pinned upstream commit, per-file SHA-256, hermetic local storage, full licence in the image, no firmware modification/disassembly, and inclusion only behind the loading driver's feature. It specifically authorizes AMD binary firmware and all engines the supported chip needs.

[U] **The same packaging discipline appears permitted for the inspected NVIDIA blobs** on an OS shipped under MPL-2.0, subject to the additional OSI-OS and NVIDIA-processor restrictions. This is a reading of those terms, not a legal clearance or an extension of the AMD-specific project authorization. Before shipping, the PM must record NVIDIA's own firmware-policy decision and check the exact selected package's terms. The `.run` distribution's other components must not be assumed to have `LICENCE.nvidia` merely because these `linux-firmware` entries do.

[R] To make that distinction reproducible, these bytes were fetched directly from the pinned `linux-firmware` commit and hashed, without disassembly. **No binaries were added to the repository.** These are research reference pins, not a complete approved shipping manifest.

| Provenance | Raw upstream path | Bytes | SHA-256 |
|---|---|---:|---|
| [R] | `nvidia/gb202/gsp/bootloader-570.144.bin` | 200812 | `d40b48e431d1707dc77af3605db358ed7a32ebfc2830eb74de2eddb4d3025071` |
| [R] | `nvidia/gb202/gsp/fmc-570.144.bin` | 199820 | `cb59a35c1d4bd1274d7267fd10243c29f843ff41c851b9cbd59f5af2ddd7fece` |
| [R] | `nvidia/ga102/gsp/gsp-570.144.bin` — target of the GB202 symlink | 63571696 | `a8c3ebeed280323aedb51c061f321e73379cce7a9ae643a33dd03915df027f7f` |

### Loading and protocol boundary

[R] Consumer Blackwell must not be treated as a copy of Turing's boot sequence. [Nova's FSP source](https://github.com/torvalds/linux/blob/5dff0c81e94cd72d52bdfbb6044462c1be10f8d0/drivers/gpu/nova-core/fsp.rs) describes FSP secure boot, then a Chain-of-Trust request supplying GSP-FMC; FSP authenticates/starts FMC, which authenticates/starts GSP-RM. Host DMA allocations carry boot arguments and image descriptions. [Nova GSP](https://github.com/torvalds/linux/blob/5dff0c81e94cd72d52bdfbb6044462c1be10f8d0/drivers/gpu/nova-core/gsp.rs) allocates command queues, RM arguments and firmware-written logging buffers.

[R] Host RM operations and asynchronous firmware events travel through shared-memory queues with explicit message/RPC structures; this is distinct from the compute pushbuffer. Read NVIDIA's [message queue implementation](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/f6913565e860631c94879f463d0f3e0a7e7da9e2/src/nvidia/src/kernel/gpu/gsp/message_queue_cpu.c), [GSP client](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/f6913565e860631c94879f463d0f3e0a7e7da9e2/src/nvidia/src/kernel/gpu/gsp/kernel_gsp.c), and versioned RPC headers. Upstream [GB202 Nouveau binding](https://github.com/torvalds/linux/blob/5dff0c81e94cd72d52bdfbb6044462c1be10f8d0/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/gb202.c) explicitly selects `r570_rm_gb20x` with `570.144`.

[U] No stable, cross-release GSP ABI is established by these sources. Pin the driver-side schemas **and** firmware together. Do not pair the current 620.85.02 kernel snapshot with Nouveau's 570.144 firmware/schema and expect compatibility. Future version changes need a protocol review and hardware regression, including event handling and failure recovery.

### Userspace alternatives and their present limits

| Provenance | Route | Compute reach and limitation at this snapshot |
|---|---|---|
| [R] | CUDA and vendor libraries | Proprietary core components under the [CUDA SDK agreement, updated 2026-01-26](https://docs.nvidia.com/cuda/eula/index.html). Some samples, headers and libraries have separate open licences; this does not open `libcuda`, cuBLAS or the compiler backend. Offline compilation can be useful without installing a CUDA runtime in our OS. |
| [R] | Nouveau + Mesa NVK | [Pinned NVK documentation](https://github.com/chaotic-cx/mesa-mirror/blob/e29e7ce473e41c27519f9ff39380473c6d3d9868/docs/drivers/nvk.rst) explicitly includes consumer Blackwell and Vulkan 1.4 conformance on supported hardware. Its [dispatch implementation](https://github.com/chaotic-cx/mesa-mirror/blob/e29e7ce473e41c27519f9ff39380473c6d3d9868/src/nouveau/vulkan/nvk_cmd_dispatch.c) emits compute dispatch/QMD commands. Its generic minimum Linux version is not sufficient evidence that that oldest kernel supports Blackwell; use a kernel with the specific GB202 support. |
| [U] | NVK inference | A plausible Vulkan-compute backend, but conformance does not establish feature/performance parity with CUDA or fast quantized/tensor-core inference on every card. The NVIDIA Vulkan benchmarks in §3 do **not** establish that they used NVK. No matching Blackwell NVK Arthur-candidate benchmark was verified here. |
| [R] | Nova-Core / Nova-DRM | [Project architecture](https://rust-for-linux.com/nova-gpu-driver) separates core hardware/GSP support from the DRM frontend and targets Turing onward. The inspected [DRM driver](https://github.com/torvalds/linux/blob/5dff0c81e94cd72d52bdfbb6044462c1be10f8d0/drivers/gpu/drm/nova/driver.rs) declares INFO, GEM_CREATE and GEM_INFO ioctls; this file does not provide a working userspace compute-submission API. Rust/GPL-2.0; dates above. |
| [U] | Nova as a shortcut | Valuable boot/queue design reference, particularly Blackwell FSP. It is not demonstrated here as a ready replacement for Nouveau/NVK or CUDA for our inference workload. Waiting for Nova does not supply our PCI, DMA, firmware, compiler or inference integration. |

## 2. Smallest route to one matrix multiply

[R] [`ADR-077` §§2–3](ADR-077-gpu-p1-compute-service.md) specifies a manifest-only compute service and completion fences, not Vulkan. The pre-fence service is kernel internal; future queue/buffer/fence capabilities are explicitly separated. [`AccelDriver`](../kernel/src/drivers/accel/mod.rs) has allocation, transfer, dispatch, wait/poll, preemption and capacity seams. The current manifest enum supplies no-op and blur. Its default driver remains CPU. This is reusable plumbing, not a Blackwell implementation or a transformer backend.

[U] The dependency order below is a proposed minimal implementation, informed by the sources. Use **one exact GB202 board** initially; headless compute can preserve the boot display. No display driver or unified demand-paged memory is required for a first pinned-buffer kernel. Every firmware-visible host allocation must already satisfy the containment rules in §5.

| Provenance | Dependency | Minimum work and best open reference for the principle |
|---|---|---|
| [U] | 0. Reproducible executable | On a host, compile a tiny project-authored integer matmul, independently calculate output, record compiler revision/options, machine code, resource metadata and argument layout. Read Mesa NAK/NVK and NVIDIA's public class headers. This avoids discovering an executable-format gap after firmware bring-up. |
| [U] | 1. PCI / BAR / interrupts | Inventory PCI ID/revision/functions, 64-bit BAR sizes, MMIO bounds and power/reset state. Map register BAR and required memory apertures; arrange a bounded interrupt or polling path. Keep bus mastering off until a valid DMA domain and buffers exist. Read [`nv-pci.c`](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/f6913565e860631c94879f463d0f3e0a7e7da9e2/kernel-open/nvidia/nv-pci.c) and Nova `driver.rs`/`gpu.rs` for ordering. |
| [U] | 2. Power / firmware preparation | Read VBIOS/layout and chip capabilities, establish usable power state, select exact firmware/signatures and reserved memory. Wait for FSP secure boot; construct authenticated FMC/GSP boot inputs. Read Nova `firmware.rs`, `fsp.rs`, and NVIDIA [`kernel_gsp_gb202.c`](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/f6913565e860631c94879f463d0f3e0a7e7da9e2/src/nvidia/src/kernel/gpu/gsp/arch/blackwell/kernel_gsp_gb202.c). Do not blindly use a datacenter GB100 recipe on GB202. |
| [U] | 3. Firmware load / RPC | Stage images and boot arguments through DMA addresses; complete the FSP→FMC→GSP-RM sequence. Bring up command/event queues, sequence accounting, bounds checks, barriers, timeouts and firmware-log capture. Read Nova `gsp/{boot,cmdq,commands}.rs` and NVIDIA `message_queue_cpu.c` / `kernel_gsp.c`. Gate on a valid static-info reply, not merely a register changing. |
| [U] | 4. Memory and address spaces | Allocate VRAM and fenced pinned system buffers; create GPU VA spaces/page tables, correct system/VRAM apertures and access rights. Establish BAR mappings, copy paths, cache flushes and TLB invalidation. Read NVIDIA `mem_mgr/`, `gpu/mmu/arch/blackwell/` and `kernel-open/nvidia-uvm/uvm_blackwell_mmu.c`. Full UVM migration is optional and should remain disabled initially. |
| [U] | 5. Channel / engine context | Through the pinned RM protocol create the client/device/VA/context/channel objects and correct compute class, context backing, GPFIFO, USERD and runlist state. Gate on a harmless queued completion first. Read NVIDIA `gpu/fifo/arch/blackwell/kernel_fifo_gb202.c` and Nouveau's corresponding engine/channel code for the object lifetime and context principle. |
| [U] | 6. Submit work | Upload instructions, constants and inputs. Describe launch grid, registers, shared/local memory, arguments and code address in the correct QMD. Emit pushbuffer methods, publish GPFIFO entries and ring the appropriate doorbell with ordered writes. Read NVK `nvk_cmd_dispatch.c` and NVIDIA [`clcdc0.h`](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/f6913565e860631c94879f463d0f3e0a7e7da9e2/src/common/sdk/nvidia/inc/class/clcdc0.h); verify class selection for the exact chip. |
| [U] | 7. Retire / read back | Wait for a generation-tagged semaphore/fence under a deadline; synchronize caches and copy output to an independent CPU oracle. A completed command with unchanged output is a failure. On timeout, quarantine allocations until DMA is quiescent; do not return live DMA pages to the allocator. Read NVK dispatch/barrier code and our `gpu_compute.rs` fallback discipline. |

[R] The distinction between intermediate and native instructions is essential. [PTX](https://docs.nvidia.com/cuda/parallel-thread-execution/index.html) is a virtual ISA, translated to a target GPU ISA. [NVCC's compilation documentation](https://docs.nvidia.com/cuda/cuda-compiler-driver-nvcc/index.html) distinguishes host compilation, PTX and native cubin generation and describes NVIDIA's proprietary device compiler/assembler. A card does not consume arbitrary PTX text as a GPFIFO command.

[R] Mesa's MIT [NAK compiler](https://github.com/chaotic-cx/mesa-mirror/tree/e29e7ce473e41c27519f9ff39380473c6d3d9868/src/nouveau/compiler/nak) lowers from NIR and includes scheduling, register allocation, legalization and QMD construction. NVK translates a shader representation to native instructions and submits the required metadata. A Vulkan/SPIR-V route therefore has a compiler/backend, not just a portable bytecode upload.

[U] The least runtime surface for a first proof is an offline-produced native blob with a pinned ABI and resource manifest. A host NVCC/`ptxas` route may provide a reference cubin, but it does not provide our cubin parser/loader or launch ABI. An offline SPIR-V→NIR→NAK extraction could avoid the proprietary compiler, but its standalone build closure and exact GB202 kernel must be proved. Neither is claimed complete here. Read GPL implementation for principle only; build our encoders from documented interfaces and independently authored oracles.

## 3. What the hardware could buy Arthur

### Memory and arithmetic ceilings

[R] The following vendor reference figures come from the original [RTX Blackwell architecture whitepaper v1.1, appendices A–C](https://images.nvidia.com/aem-dam/Solutions/geforce/blackwell/nvidia-rtx-blackwell-gpu-architecture.pdf), tables comparing successive generations. Bandwidth is decimal GB/s; memory is the vendor's advertised GB. FP32 is peak non-tensor throughput, not a transformer benchmark.

| Provenance | Reference card / generation | VRAM | Peak bandwidth | Peak FP32 TFLOP/s |
|---|---|---:|---:|---:|
| [R] | RTX 3090 / Ampere | 24 GB | 936 | 35.6 |
| [R] | RTX 4090 / Ada | 24 GB | 1008 | 82.6 |
| [R] | RTX 5090 / Blackwell GB202 | 32 GB | 1792 | 104.8 |
| [R] | RTX 5080 / Blackwell GB203 | 16 GB | 960 | 56.3 |
| [R] | RTX 5070 Ti / Blackwell GB203 | 16 GB | 896 | 43.9 |
| [R] | RTX 5070 / Blackwell GB205 | 12 GB | 672 | 30.9 |

[U] Thus a newer generation is not automatically a larger-model machine: the 24 GB older cards hold more weights than a 16 GB newer card. Tensor FP4/FP8 advertising cannot be substituted for Q8_0 or Q4_K_M throughput: these are different representations, and usable tensor instructions require suitable kernels, conversions and error checks.

[R] [`THINK-2026-11-08-arthur-quantization-choice.md`](THINK-2026-11-08-arthur-quantization-choice.md) records Q8_0 as the selected shipping precision after its addenda; Q4_K_M remains the comparison. Raw [`ggml-common.h`](https://github.com/ggml-org/llama.cpp/blob/8b8de44c287ae2390adbb7a6d7e251f514602c43/ggml/src/ggml-common.h) encodes Q8_0 as 32 int8 values plus one 16-bit scale: 34 bytes/32 weights, or 8.5 bits/weight. Q4_K is 144 bytes/256 weights, 4.5 bits/weight. **Q4_K_M is a mixed tensor policy**, not a universal 4.5-bit storage rule.

[U] Payload calculations below use nominal decimal parameter counts and binary GiB, exclude container metadata, unquantized tensors, alignment, KV cache, scratch, firmware-reserved VRAM and display allocations, and are **not measured file sizes**. The Q4 column is a lower planning floor for a mixed Q4_K_M import. Actual admission must use the imported tensor inventory and measured peak live allocations.

| Provenance | Parameter class | Q8_0 payload, GiB | Pure Q4_K floor, GiB |
|---|---:|---:|---:|
| [U: calculation] | 0.5B | 0.49 | 0.26 |
| [U: calculation] | 1.5B | 1.48 | 0.79 |
| [U: calculation] | 3B | 2.97 | 1.57 |
| [U: calculation] | 4B | 3.96 | 2.10 |
| [U: calculation] | 7B | 6.93 | 3.67 |
| [U: calculation] | 8B | 7.92 | 4.19 |
| [U: calculation] | 14B | 13.85 | 7.33 |
| [U: calculation] | 27B | 26.72 | 14.14 |
| [U: calculation] | 32B | 31.66 | 16.76 |
| [U: calculation] | 70B | 69.27 | 36.67 |

[U] Reproduction: Q8 GiB = `parameters × 34 / 32 / 2^30`; Q4 floor = `parameters × 144 / 256 / 2^30`. For a full-attention decoder, cache bytes are `2 × layers × context_tokens × kv_heads × head_dim × bytes_per_cache_element`; our cache representation must be used, not assumed to match another runtime. Hybrid recurrent models need separate state accounting. Larger context can displace a model that fits at short context.

| Provenance | Nominal VRAM class | Conservative shortlist, conditional on actual peak allocation |
|---|---|---|
| [U] | 12 GB | 1.5–8B Q8_0; 14B at mixed Q4 with bounded context. |
| [U] | 16 GB | 8B Q8_0 comfortably relative to weight payload; 14B Q8_0 is tight and context-dependent. 14B mixed Q4 is easier. |
| [U] | 24 GB | 14B Q8_0; 27–32B mixed Q4 at bounded context. 27B Q8_0 exceeds capacity. |
| [U] | 32 GB | 14B Q8_0 with more cache headroom; 27B Q8_0 only after a full peak-memory check; 32B mixed Q4. 32B Q8_0 leaves inadequate overhead, and 70B mixed Q4 cannot fit. |

### Published speed, separated from our expectations

[R] Numbers below were read from **raw GitHub API bodies or immutable raw files**, not search summaries. `pp512` measures prompt processing, `tg128` generation; these are different workloads. The published runtimes are mature Linux/Windows stacks. A raw publisher report is not an independent replication, and none measures our kernel's NVIDIA backend, which does not exist.

| Provenance | Workload, device and stack | Published prompt tokens/s | Published generated tokens/s | Source and conditions |
|---|---|---:|---:|---|
| [R: publisher result] | 7B dense, Q4_0, RTX 5090, llama.cpp Vulkan | 10381.64 ± 508.84 | 263.63 ± 0.91 | [Discussion 10879](https://github.com/ggml-org/llama.cpp/discussions/10879), no-FA scoreboard, build `ca71fb9`, coopmat2. Driver implementation not identified by this row. |
| [R: publisher result] | Same reference, RTX 4090 | 9452.03 ± 187.70 | 187.97 ± 0.21 | Same raw scoreboard, `4ae88d0`, coopmat2. |
| [R: publisher result] | Same reference, RTX 3090 | 4666.15 ± 12.89 | 164.05 ± 0.89 | Same raw scoreboard, `d05fe1d`, coopmat2. |
| [R: publisher result] | 8B dense candidate class, Q8_0, RTX 5090, llama.cpp CUDA | — | 159.74 | [Original cross-engine report](https://github.com/kekzl/imp/blob/78c8058eae92692dab8bf7904079b1db65a894c4/docs/archive/BENCHMARKS_PRE_V0.44.md), competitive re-sweep 2026-08-21; llama.cpp build 10524 `9ee9fc04c`, full offload, FA on. This column is llama.cpp, not the other engine's speculative result. |
| [R: publisher result] | 4B dense candidate class, Q8_0, same reference RTX 5090, llama.cpp CUDA | 21337 | — | [Original historical prefill report](https://github.com/kekzl/imp/blob/78c8058eae92692dab8bf7904079b1db65a894c4/docs/archive/PERFORMANCE_2026_05.md), pp512, historical May 2026 comparison; not paired with the August decode run. |
| [R: publisher result] | 1.5B same-architecture candidate, Q4_K_M, RTX 3070 Ti, CUDA 12.6 | 13279.5 | 256.0 | [PR 31641](https://github.com/ggml-org/llama.cpp/pull/31641), master baseline, seven interleaved rounds, FA on/full offload; at depth 16384, generation is 204.4. This is not a 5090 or Q8 result. |
| [R: publisher result] | 30.53B total / about 3B active MoE, Q4_K_M, RTX 5090, CUDA | — | 352.06 ± 1.76 | [Original optimization report](https://github.com/ggml-org/llama.cpp/discussions/17621), initial post 2025-11-30; full offload, FA on, `GGML_CUDA_GRAPH_OPT=1`; baseline without those optimizations 246.96 ± 0.31. |
| [R: publisher result] | Same MoE, RTX 4090 | — | 271.04 ± 0.65 | Same original report; baseline 198.39 ± 0.05. |
| [R: publisher result] | 8B dense BF16, CPU EPYC 9004-series, 96 threads, llama-bench build 7134 | 423.40 CPU / 624.61 ZenDNN | 7.28 CPU / 10.53 ZenDNN | [PR 17690](https://github.com/ggml-org/llama.cpp/pull/17690), pp512/tg128, batch 4096. Modern many-core CPU reference; BF16, not Q8_0. |
| [R: publisher result] | 8B dense Q8_0, CPU report with 96 threads, BF16 KV | 450.86 CPU / 832.48 ZenDNN | 33.08 CPU / 33.14 ZenDNN | [PR 23414](https://github.com/ggml-org/llama.cpp/pull/23414). Exact CPU SKU, memory-channel population and compiler ISA path not specified in its body; do not present it as a matched desktop comparison. |

[S] Seat L's [candidate survey §5.3](THINK-2026-12-04-arthur-acts.md) spans same-architecture 1.5B and roughly 7–8B upgrades, newer dense 4B/8B candidates, hybrid models and alternative small families. Seat N's unmerged [THINK at `e61cce775`](https://github.com/SecondStageTurbine/LogansOS/blob/e61cce775/docs/THINK-2026-12-04-arthur-on-the-gpu.md) recommends CPU optimization and batching first. Its synthesized host measurements and hardware projections were **not rerun** here. No speed number for one checkpoint is silently assigned to a different candidate of the same size.

[U] **Expectation to test:** a well-optimized 5090 stack can plausibly put a suitable dense 4–8B model in the hundreds-of-tokens/s class at short context, supported by the published results above. The directly matched 8B Q8_0 comparison is about 160 tokens/s. This is a reference target for a mature backend, not the expected result of our first matmul. There is no verified matched Q8_0 measurement here for every 1.5B/3B/4B/hybrid candidate, and no defensible measured tokens/s for our future driver. In particular, do not scale 1.5B speed inversely with parameter count without accounting for launch overhead.

[U] A bandwidth ceiling illustrates the difference: 1792 GB/s divided by an ideal nominal 8B Q8_0 payload of 8.5 GB is about 211 tokens/s before KV reads, activations, synchronization and launch overhead. The raw 8B result being lower is plausible; it is not a calibration for other architectures. MoE total parameters determine capacity, while active experts determine much of each token's work; its 352-token/s result is not a dense 30B prediction.

[U] Plenty of CPU RAM allows larger resident models without a new device driver, but RAM **capacity** does not create memory **bandwidth**. A multi-channel server and a dual-channel desktop with equal RAM capacity can differ substantially. CPU Q8_0 results above show that interactive generation is possible on a strong stack; they do not establish our achievable speed or a desktop-vs-5090 multiplier. M0 must compare the actual candidates on the same prompts, context, quantization, thread count and precision, and record TTFT, decode, peak resident bytes and task success.

## 4. Alternatives worth weighing first

### CPU: the shortest new capability path

[R] Our [`ops/qk_matmul.rs`](../kernel/src/ai/ops/qk_matmul.rs) already has Q8_0 and Q4 kernels, scalar/AVX2 selection, and an all-CPU feature census. [`forward_logic.rs`](../kernel/src/ai/forward_logic.rs) and [`par_matmul.rs`](../kernel/src/ai/par_matmul.rs) provide the existing forward and threaded-matmul paths. No NVIDIA firmware or driver is needed to select a larger model that the importer, layer schedule and available RAM support.

[U] First improve the Q8 integer dot and process prompt rows in batches. AVX2 is the portable existing floor; AVX-VNNI can use integer dot instructions on suitable CPUs. AVX-512/VNNI is another specialization, not a capability all modern CPUs have. CPUID, OSXSAVE/XCR0, per-core capability and saved vector state must all agree; a wider kernel also needs correct opmask/ZMM context handling. Unsigned×signed dot instructions require correct handling of signed Q8 operands/compensation; saturating variants must not change arithmetic accidentally. Preserve accumulation order where byte identity is required, and prove every dispatched path against the existing scalar oracle.

[U] CPU admission is likely useful first for 1.5–4B, and worth measuring at 7–8B with ample RAM. Larger models and long-page prefill can still be too slow; the falsification is the M0 task/latency gate, not “it loads.” No numerical AVX2→VNNI or AVX-512 speedup is promised without a measurement. The CPU benchmark table also shows that a large prefill speedup need not improve decode materially.

[S] Seat N corrects the earlier dispatch's description of the primary laptop from Xe2/Lunar Lake to Xe3/Panther Lake using the runbook. Hardware identification, firmware and compiler target must follow that verified inventory; do not select an Xe2 blob solely from the older dispatch. Its proposed CPU-first rungs are consistent with this report's recommendation, but its performance projections remain summary evidence here.

### Other discrete GPUs

[R] “Fully open stack” needs qualification: AMD and Intel have open host drivers and compiler stacks/documentation, but recent cards still use binary firmware. There is no demonstrated firmware-free current high-performance choice in this survey. AMD's [RDNA performance/ISA resources](https://gpuopen.com/learn/rdna-performance-guide/) and Intel's [graphics developer documentation](https://www.intel.com/content/www/us/en/docs/graphics-for-linux/developer-reference/1-0/overview.html) are appropriate starting references, together with Linux `amdgpu`/`xe` and Mesa RADV/ANV. GPL files remain read-only references.

| Provenance | Card / open route | Capacity / vendor bandwidth | Relative implementation assessment |
|---|---|---|---|
| [R figures; U assessment] | Radeon RX 7900 XTX, RDNA3; amdgpu + RADV/ACO or LLVM | 24 GB / 960 GB/s; [vendor specifications](https://www.amd.com/en/support/downloads/drivers.html/graphics/radeon-rx/radeon-rx-7000-series/amd-radeon-rx-7900-xtx.html) | More public shader ISA/compiler and command-stream prior art. Still requires PCI, PSP/SMU/engine firmware, GPU VM, queues and recovery. Older in-tree GCN research is not an RDNA3 driver. Same memory shortlist as 24 GB NVIDIA. |
| [R figures; U assessment] | Radeon RX 9070 XT, RDNA4; amdgpu + RADV/ACO | 16 GB / 640 GB/s; [vendor quick-reference PDF](https://www.amd.com/content/dam/amd/en/documents/partner-hub/radeon/radeon-rx-9000-series-quick-reference-guide-non-competitive.pdf) | More transparent open software route than proprietary CUDA, but newest IP/firmware is another bring-up program. Same 16 GB admission limits; not automatically better for larger Q8 models than a 24 GB older card. |
| [R figures; U assessment] | Intel Arc A770 16 GB; i915/xe + ANV/IGC | 16 GB / 560 GB/s; [vendor family table](https://www.intel.com/content/www/us/en/ark/products/series/227960/intel-arc-dedicated-graphics-family.html) | Public PRMs and existing Intel compiler experience help. Discrete VRAM, GuC scheduling and newer ISA are additional work beyond our Gen9 path; not a PCI-ID allowlist extension. |
| [R figures; U assessment] | Intel Arc B580, Xe2; xe + ANV/IGC | 12 GB / 456 GB/s; [vendor specifications](https://www.intel.com/content/www/us/en/products/sku/241598/intel-arc-b580-graphics/specifications.html) | Some research overlap with newer Intel GPU work, but not proof that an Xe3 laptop driver supports this discrete Xe2 board. Lower capacity than the 16/24/32 GB options. |

[R] Raw Vulkan scoreboard 10879 supplies useful cross-vendor scale on the same 7B Q4_0/no-FA reference: RX 7900 XTX `304665f`, pp512 **3726.99 ± 22.09**, tg128 **182.63 ± 0.22**; RX 9070 XT `9a4580b`, **5201.65 ± 35.50** and **136.56 ± 0.04**; B580 `7f76692`, **620.94 ± 15.33** and **70.14 ± 0.28**. These are publisher measurements on full stacks, not matched Q8 candidate comparisons or our achievable speeds. [Raw thread](https://github.com/ggml-org/llama.cpp/discussions/10879).

[R] Licence/freshness supplement for these alternatives: inspected Linux `amdgpu_drv.c` has an MIT notice and `xe_module.c` is SPDX MIT at the Linux revision/date in §1; their Linux dependencies remain individually licensed. Mesa `radv_device.c` is SPDX MIT and `anv_device.c` has an MIT notice at the Mesa revision/date in §1. Intel's [graphics compiler](https://github.com/intel/intel-graphics-compiler/tree/619881d503a8ae547ef8c49e5f763788eebfeed7) tip is `619881d503a8ae547ef8c49e5f763788eebfeed7`, 2026-12-04 15:49:47 UTC, checked on 2026-12-04; its root `LICENSE.md` is SPDX MIT, with dependencies requiring their own audit. These are active reference trees, not proposed wholesale imports. No upstream contribution is part of this task.

[U] AMD/Intel should reduce the **unknown protocol/compiler portion** of the program. All still need most hardware rungs. No evidence here supports “half the work” or another numerical development multiplier. Rank a specific supported board using compiler closure, firmware legality, an IOMMU-positive host, hardware availability and diagnostics before choosing it. Any purchase remains the owner's decision.

### Vulkan as a shared route

[R] Vulkan compute offers a common application API with vendor-specific drivers beneath it. NVK, RADV and ANV provide that split on Linux; llama.cpp has a Vulkan backend. Our ADR-077 intentionally does not host those APIs, DRM userspace interfaces or a runtime shader compiler.

[U] Hosting Vulkan here would require a userspace loader/ICD ABI, sufficient C/C++/Rust runtime and OS services, memory/buffer mapping and lifetime APIs, synchronization and device-loss behavior, shader compilation/pipeline caches, and a backend for our capabilities instead of assuming Linux DRM ioctls. Each vendor still needs its own kernel-facing implementation, firmware and native compiler. Compute-only can omit presentation/swapchains, but not GPU memory management or queue correctness. A software Vulkan implementation or QEMU virtio path can test integration without proving physical GPU execution.

[U] Long-run value: one inference backend across vendors and reusable compute tooling. Near-term cost: a large host environment and authority translation before a first tensor result. The preferred first cut is vendor-specific accelerator backends with pinned kernels and a shared tensor contract. Reconsider a compute-only Vulkan ICD when a bounded shader set compiles and runs through one complete adapter without granting raw command-buffer authority to untrusted callers.

## 5. Containment and the card's memory model

[R] `CLAUDE.md`, “Connectivity / driver dispatches require a governance fault-containment analysis,” defines I-14: driver faults must not corrupt or stall governance. It requires (a) no AI-governance locks in the ISR path; (b) bounded liveness degradation with synchronous direct reclaim remaining correct; (c1) fenced DMA arena and (c2) IOMMU containment. Its 2026-12-04 rule distinguishes **three cases**, decided from firmware tables:

| Provenance | Machine state | Required behavior |
|---|---|---|
| [R] | Supported IOMMU present | Prove device remapping to the arena before DMA; refuse if that proof fails. |
| [R] | No IOMMU exposed at all: neither DMAR nor IVRS | DMA may run under c1 alone. State once in boot log and in Settings that the machine cannot isolate devices from memory. Full I-14(c2) protection cannot be claimed. |
| [R] | IOMMU present but unsupported, or table ownership ambiguous | Refuse DMA. It is not the “no IOMMU” exception, and a build flag cannot turn it into that exception. |

[R] NVIDIA's host code uses the Linux DMA API rather than universally assuming CPU physical addresses: see `nv-pci.c` above and Nova's coherent DMA boot allocations. The GPU has separate address translation and VRAM/system-memory apertures; UVM's MMU code describes these mappings. This provides the architectural ingredients for remapped system-memory access, not an already-established containment proof for our OS.

[U] **Yes, conventional PCIe DMA can be fenced by a host IOMMU**, provided every requester and host-visible path is correctly remapped. Local VRAM does not invalidate that fence: its GPU-internal accesses stay local, while accesses into system RAM traverse PCIe translation. Conversely, GPU page tables alone do not protect host RAM from a malicious/faulty device or firmware. Do not confuse GPU VA isolation, a CPU BAR mapping, and an IOMMU domain.

[U] For an initial driver, disable ATS/PRI/PASID/SVA, peer-to-peer and demand paging unless separately proved. Keep firmware images, logs, RPC queues, page tables, channel backing, command buffers, transfer staging and fence pages in accounted/fenced allocations, using the **DMA address**, not blindly the CPU physical address, in device-visible descriptors. Map only authorized tensor staging pages; never make all kernel/tensor/governance RAM reachable. Account device-local weights/KV/scratch to the submitting principal as well as host staging.

[U] Enumerate the board's other PCI functions and the upstream topology/IOMMU group: GPU, audio or other functions cannot gain uncontrolled bus-master access. Establish ACS/peer-routing behavior and translation policy rather than assuming the GPU function's domain fences the whole board. Restrict BAR1 mappings and VRAM sharing; scrub before reuse. Inject an out-of-domain DMA request and prove an IOMMU fault with intact canaries. This real-hardware negative control is required before asserting c2.

[U] ISR handling must avoid governance locks, mask storms and defer bounded work. An engine hang/firmware crash must time out, fall back to CPU and preserve direct reclaim/governance progress. Stop submission, reset or disable bus mastering, invalidate mappings only after quiescence, and quarantine storage when quiescence cannot be proved. A CPU fallback that frees still-active DMA buffers would itself violate containment. On a genuinely IOMMU-absent host, c1 constrains our programming only; it cannot physically stop an errant card. The owner-approved notice must describe that limitation plainly.

[U] GPU-disabled must execute the previous CPU path bit-for-bit. With GPU enabled, compare logits and task outputs against the CPU reference with a stated numerical tolerance; do not silently weaken the CPU equality gate to accommodate GPU rounding. Capability checks, residency/KV accounting and revocation must remain authoritative regardless of backend.

## 6. Ladder, gates and uncertain cycle cost

[U] A cycle means **build → relevant gate → inspect captured diagnostics → revise**. The following are planning ranges, not empirical estimates, commitments or calendar/person-time units. Dependencies can send later failures back to earlier rungs; a firmware-version or compiler change can invalidate previous results. This is a many-cycle, high-uncertainty hardware program, not a short driver port.

| Provenance | Rung, in dependency order | Gate and hardware | Expected cycles / uncertainty |
|---|---|---|---|
| [U] | C0. CPU comparison first, independent of NVIDIA | Host-build the actual 1.5B/4B/7–8B candidates; raw quality/TTFT/decode/peak-memory results at bounded contexts; run OS measurements on the available capable machine. Test optimized integer dots and batched prefill against current CPU output. | 2–5; lower uncertainty than device bring-up. |
| [U] | N0. Reference and identify-only artifact | Host: licences, exact firmware/schema/compiler pins, executable/metadata parser bounds and independent integer matmul oracle. If available, run the same kernel on an exact GB202 reference stack. Our OS probe inventories the chosen board with no DMA/initialization. QEMU proves absent-device/inert behavior only. | 2–4; medium. First rung proves that our chosen executable and hardware contract is concrete; it does not prove our OS can submit it. |
| [U] | N1. DMA containment before boot | Host/QEMU: allocation/address/lifetime and refusal-policy tests. Hardware: chosen GB202 in an IOMMU-positive host, supported remapper, topology/function audit, out-of-domain fault and intact canaries. Firmware queue allocations included. | 3–8; high, host-platform dependent. |
| [U] | N2. Secure boot and GSP static info | Host: parser bounds, queue wrap/message fixtures and error paths. GB202: FSP/FMC/GSP stage breadcrumbs, firmware versions/hashes, valid static-info RPC reply; cold and warm boot; deadline and failure capture. | 5–15+; very high, firmware/protocol boundary. |
| [U] | N3. Memory and copy proof | Host: GPU PTE/descriptor oracles from raw specs, address/overflow tests. GB202: VRAM allocation, host↔VRAM copy, cache/TLB invalidation, inaccessible-page fault, protected canaries and scrub/reuse. | 4–10; high. |
| [U] | N4. Channel and no-op retirement | Host: object teardown, GPFIFO/QMD/method-byte oracles and stale-fence rejection. GB202: no-op with actual device-written sequence, timeout/reset and bounded IRQ handling. | 4–10; high. |
| [U] | N5. One integer matmul | Host: independent literal inputs/output and argument layout; verify binary hash. GB202: execute the uploaded code, prove nonzero dispatch and changed output exactly equal to the oracle; negative kernel/address controls. | 3–8; high. This is the first native arithmetic proof. |
| [U] | N6. Quantized inference kernels | Host: Q8_0/Q4 decoding and accumulation/error bounds. GB202: matrix-vector and batched GEMM, then normalization, activation, positional transforms and attention; logits checked against CPU on identical weights/cache. Measure launch/copy/residency costs. | 6–15+; high; matching all required layer kinds can add rungs. |
| [U] | N7. Arthur integration and recovery | Host/QEMU: caps, accounting, cancellation, eviction and disabled-mode regression. GB202: resident end-to-end model, raw TTFT/decode/quality, long-context pressure, unauthorized access, reset during inference, firmware crash and CPU fallback. A second supported board/host is a separate portability gate. | 5–12+; high; no throughput promise before this gate. |

[U] Summing only the NVIDIA nominal ranges already suggests **32–82+ cycles**; feedback loops can exceed the upper figure. The sum is a scope warning, not a statistical forecast. AMD/Intel delete or simplify some unknowns, but cannot omit containment, memory, channel, arithmetic, inference and recovery gates.

[U] QEMU does not emulate a consumer Blackwell compute engine. `accel_sim`/virtio can prove our queue/capability/fallback wiring; a passed simulation must not be recorded as GSP boot, GPU ISA correctness, cache coherency or IOMMU proof on a real card. QEMU with VFIO passthrough still requires a physical supported card and an IOMMU-capable host; it is not a replacement for hardware availability. No test card was used in this research.

[U] Every future hardware dispatch should pre-seed the discriminator bank:

| Provenance | Likely failure | Capture before running |
|---|---|---|
| [U] | Wrong chip/firmware or failed authentication | Exact chip/revision and firmware hash; FSP status, COT response, FMC/GSP stage and firmware logs. |
| [U] | RPC queue layout/version/order mismatch | Header/type/sequence/length, queue producer/consumer offsets and bounded last-event history; no arbitrary host-memory dumps. |
| [U] | GPU VA versus host IOVA error | Address-space/aperture tag, GPU fault VA, requester ID and IOMMU fault IOVA/domain, relevant allocation identity. |
| [U] | Fence advances but work/output is wrong | Device dispatch/completion counters, input/kernel/output hashes and sentinel changes, CPU independent oracle, pre/post canaries. |
| [U] | Warm-reset state or unquiesced DMA | Reset/boot epochs, outstanding allocations and fence generations; cold-boot comparison, fault capture and quarantine count. |
| [U] | Benchmark looks fast but bypasses GPU, spills or changes numerics | Backend execution counters, residency/copy bytes, clocks, context/cache/quantization settings, no CPU overwrite after a successful GPU fence, output-quality/logit oracle. |

[R] These gates implement the repository's existing prior-art, raw-byte oracle, blind-hardware discriminator, I-14, kill-switch and concurrency-pitfall consultation rules. They do not authorize a build or purchase as part of this research dispatch.

## 7. Recommendation and what would overturn it

1. [U] **Soonest:** complete the CPU candidate/quality gate and optimize Q8 dots plus batched prefill on available capable hardware. Keep the small fast model as a selectable low-latency path; admit larger weights/cache under existing governance. This is wrong if measured quality requires a model or context that cannot fit RAM, or measured latency remains unacceptable after the bounded CPU work. Raw task results and TTFT/decode, not parameter count alone, decide.
2. [U] **First native GPU benefit:** continue the owned-hardware compute research, and use the existing accelerator service as the contract. For a discrete target, prefer the available AMD/Intel board whose firmware/compiler/queue closure is actually demonstrated. Public documentation makes those routes more inspectable, but this report does not authorize buying a board or claim their drivers are built. This ranking is wrong if a contained GB202 proof reaches N5 with fewer unresolved dependencies than the alternatives, or an alternative's firmware/compiler closure fails.
3. [U] **Long run:** support installed NVIDIA cards with a narrow, version-pinned native backend, because their VRAM/bandwidth can make substantially larger Arthur models useful. Start with one consumer Blackwell target and pinned kernels. Add multi-vendor Vulkan only after a one-vendor adapter demonstrates acceptable host/runtime size, capability enforcement and full inference closure. This is wrong if firmware terms/project policy prevent distribution, IOMMU containment cannot be proved on the supported topology, the versioned RM/ISA maintenance is unsustainable, or a bounded Vulkan host proves cheaper while retaining the same governance.
4. [U] The PM should take the CPU-first recommendation and report the driver ladder and its uncertainty. Hardware purchases and any relaxation of containment remain the owner's decisions. The no-IOMMU exception is already defined and must not be broadened. Research completion here means sourced findings and explicit unknowns, not a usable NVIDIA driver or a measured Arthur speedup.

[R] Research limitations: no hardware execution or new benchmark run, no licence-cleared import closure, no NVK-specific Blackwell candidate-performance proof. Local semantic-search health at `127.0.0.1:8404` returned connection refused; direct repository reads and raw upstream retrieval were used. Existing repository summaries are marked [S]; proposed numbers and gates are marked [U].
