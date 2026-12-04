<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-124 — A8-6410 Radeon R5 / GCN findings

The expected A8-6410 GPU is **AMD `1002:9851`**, Beema at the APU/product level and **`CHIP_MULLINS`, second-generation GCN (GCN 1.1 / Sea Islands / CIK), GFX7.2, DCE 8.3** in the driver; LLVM calls its shader target `gfx703`. Recommend **rung 1: a default-off, decode-only identification and bounded register-read probe that preserves the firmware framebuffer**, followed by an AMD-Vi containment spike before acceleration. This first rung improves diagnosis, not drawing speed. **The firmware decision comes first for any acceleration:** preserving GOP and CPU drawing needs no OS-loaded AMD microcode; command-processor, compute, RLC and SDMA bring-up use AMD binary microcode with redistribution conditions, and there is no demonstrated blob-free acceleration route. The family implements an AMD IOMMU, but the laptop's firmware exposure and coverage of the actual GPU DMA paths are unproven. [PCI] [L-ids] [L-ip] [LLVM-cpus] [L-cik]

Research-only RETURN for relay 440, checked **2026-12-04**, based on repository commit
`69f7af346268d2d37e9e24c4713d715e95a6a376`. No driver, firmware package, ABI or register
writer is introduced. No laptop PCI/ACPI capture was supplied; **expected identity is not a
measurement of this particular machine**. OT-123's first boot remains independent of this work.

## 1. Identity and Linux binding

| Question | Finding and raw evidence |
|---|---|
| PCI vendor/device | Vendor `0x1002`; expected device `0x9851`. The raw PCI list labels it “Mullins [Radeon R4/R5 Graphics]”; both Linux ID tables map it to `CHIP_MULLINS` with integrated/APU and mobility flags. This is the relevant R5, not an arbitrary product bearing the R5 name. [PCI] [L-ids] [L-amdgpu] |
| Other IDs | The driver family table covers `0x9850`–`0x985f`, not sixteen alternative IDs for an A8-6410. In particular `0x9855` is listed as Radeon R6, not this R5. AMD's revision guide table 3 groups notebook/desktop and tablet variants. Record revision and subsystem IDs from the laptop; do not expand a future probe's allowlist from marketing names. [PCI] [L-ids] [AMD-errata] |
| Codename/generation | **Beema** is the A8-6410 APU/product codename in AMD's product specifications; Linux groups its graphics with **Mullins**. CIK/Sea Islands = GCN 1.1, also called GCN generation 2. Linux selects `gfx_v7_2_ip_block`, `gmc_v7_0_ip_block`, `cik_sdma_ip_block`, `dce_v8_3_ip_block`, `uvd_v4_2_ip_block`, `vce_v2_0_ip_block`. These IP revisions are separate numbering systems. [AMD-product] [L-ip] |
| Compiler identity | LLVM's literal processor alias is `mullins` → `gfx703` (also `kabini` → `gfx703`). Mesa maps `0x9851` to its **KABINI** family, so a Mesa Kabini workaround may apply even where Linux spells the ASIC Mullins. Do not substitute Hawaii's `gfx701`, or an RDNA/GCN3 instruction set. [LLVM-cpus] [M-pci] |
| Display | **DCE 8.3**, not DCN. Linux reports two CRTCs for Kabini/Mullins; that does not establish which connectors Lenovo wired. Haiku independently lists `0x9851` as DCE 8.3, although its marketing labels disagree with pci.ids; use IDs and IP blocks, not that label. [L-ip] [L-dce] [H-driver] |

**Default binding is version-dependent.** On the inspected upstream Linux tip
`007722b8211f7b34fdf21b1e6a9c32497633ea29`, `amdgpu_support_enabled()` sets
`support_by_default = true` for `CHIP_MULLINS`; `radeon_support_enabled()` sets it false
when amdgpu CIK support is built. Thus **current upstream defaults to `amdgpu` when
`CONFIG_DRM_AMDGPU_CIK` is enabled**. Its Kconfig help still says CIK APUs default to
radeon: that prose is stale relative to the actual probe functions. Mesa's current RADV
documentation dates the GFX7-APU default change to Linux 7.1. [L-amdgpu] [L-radeon] [L-kconfig] [M-radv]

For older kernels, including the raw Linux **v6.12** snapshot
`adc218676eef25575469234709c2d87185ca223a`, **`radeon` is the normal default** when
available, with optional amdgpu CIK support. Explicit switching uses
`radeon.cik_support=0 amdgpu.cik_support=1`; the reverse uses
`radeon.cik_support=1 amdgpu.cik_support=0`. Builds without the competing driver and
distribution options alter the result. Capture the control OS's kernel/config, command line
and `lspci -nnk` output before comparing its behavior to this research. Both drivers are
relevant prior art; “only radeon supports this chip” is false. [L-old-amdgpu] [L-amdgpu] [L-radeon]

## 2. Public AMD documentation and its limits

This is the relevant public driver-document inventory found in AMD's catalog and the X.Org
AMD archive: the generation's ISA/register material, the available acceleration/programming
guides, and APU-side references. Older-family documents below are explicitly marked as
background. This is not a claim to enumerate every x86 instruction manual or every SDK
release ever issued by AMD. The archive has **no separate complete Mullins driver PRM**.

| AMD publication / URL | Version checked | What it supplies; limitation |
|---|---|---|
| [Sea Islands Series Instruction Set Architecture][AMD-isa] | **1.3, December 2013**, 316 PDF pages | GCN shader instruction encodings, scalar/vector execution, memory operations, synchronization and resources. Shader ISA is not a GPU initialization manual. Raw AMD API PDF obtained; [alternate mirror][AMD-isa-mirror] is byte-identical. |
| [Radeon Sea Islands 3D/Compute Register Reference Guide][AMD-cik-reg] (AMD catalog **70660**) | **1.0, September 19, 2012**; filename `CIK_3D_registers_v2.pdf`, 238 pages | 3D/compute register fields; the filename's “v2” is not revision 2.0. Incomplete coverage of memory-controller, display, SMU and boot sequencing. |
| [Radeon Southern Islands Acceleration][AMD-si-guide] (AMD catalog **70669**) | **1.0, April 18, 2012**; filename `si_programming_guide_v2.pdf`, 49 pages | The published acceleration/programming guide: rings, PM4 packet forms, graphics/compute setup and command submission. Predecessor-generation baseline; validate every CIK difference against CIK source. No distinct public Mullins/CIK acceleration guide was found in the archive/catalog. |
| [Southern Islands 3D Register Reference][AMD-si-reg] and [Southern Islands ISA][AMD-si-isa] | Register guide **1.0, November 11, 2011**; ISA **1.0, August 2012**, raw covers | Earlier GCN background for the guide above, **not** authority for a differing CIK register/encoding. |
| [AMD APP SDK OpenCL Optimization Guide][AMD-opencl-opt] | **1.0, August 2015**, publisher-indexed cover | GCN/Sea Islands/Kabini programming, memory access, LDS, occupancy and optimization. This is application-level guidance, not KMD/firmware documentation. Publisher endpoint returned HTTP 401 during raw acquisition; no exact bytes in this report depend on it. |
| [AMD APP SDK OpenCL User Guide — historical publisher URL][AMD-opencl-user] | **1.0, August 2015** archived edition; raw publisher retrieval not verified | Runtime/programming model and SDK examples. Discovery reference only; not an exact-value authority here. The SDK's retirement and broken URLs do not remove LLVM/Mesa source availability. |
| [Family 16h Models 30h–3Fh BKDG, #52740][AMD-bkdg] | **3.06, March 18, 2016**, 999 PDF pages | CPU/NB/DRAM, PCI configuration, IOMMU, power/SMU-facing platform details. §2.12 covers IOMMU; §2.15 covers GPU memory. This is the Beema/Mullins BKDG; #48751 is the older 00h–0Fh family document. Raw [AMD-authored mirror][AMD-bkdg-mirror] read because the publisher download timed out. |
| [Family 16h Models 30h–3Fh Revision Guide, #53072][AMD-errata] | **3.00, April 2014**, 34 pages | Silicon revision/ID tables and CPU/platform errata; not a comprehensive public GPU errata list. Raw AMD publication read from the linked archive. |
| [Software Optimization Guide for AMD Family 16h, #52128][AMD-sog] | **1.1, March 2013** | CPU cache/execution/latency guidance for the software floor and host-side work. Does not specify GCN command submission. |
| [AMD I/O Virtualization Technology Specification, #48882][AMD-iommu] | **3.09-PUB, October 2023**, publisher-indexed revision | Device tables, translation, command/event buffers, invalidations and IVRS. BKDG also references the older #34434 specification. Later spec features are not automatically implemented by this older revision-2 unit; discover capabilities first. |
| [AMD HD Audio Vendor-Specific Verbs][AMD-hda] | **2.0, September 22, 2013**, raw cover | Supplemental HDMI/DP audio reference; irrelevant to initial graphics/compute and not a DCE modesetting guide. |
| [AMD-authored CIK register headers in Linux][L-gfx-reg], [GMC][L-gmc-reg], [OSS][L-oss-reg], [DCE][L-dce-reg], [AtomBIOS structures][L-atom-tables] | Source revision = pinned Linux commit above | Public, per-file permissive register/data definitions. These are essential companions where prose documentation is missing, not a substitute for ordering semantics. |

**Not publicly specified as a complete usable manual:** board-specific panel/encoder wiring and
power sequences; a complete DCE 8.3 programming/clock/link-training recipe; the full Mullins
SMU protocol and power-state policy; firmware internals/source; full RLC/CP/SDMA initialization
and all chip-specific workaround sequences. UVD/VCE firmware interfaces are implemented in
open drivers but not covered by the shader ISA. AtomBIOS data/command tables and Linux/Haiku
are the practical references for these gaps. No undocumented sequence is declared safe merely
because a register name is public. ISA/register PDFs retain AMD notices and are cited, not
relicensed into the kernel. [AMD-isa] [AMD-cik-reg] [L-ip] [L-dce] [L-kv] [L-atom] [H-atom]

## 3. Prior-art survey: freshness, licenses and what to take

Dates below are **UTC repository-tip commit dates observed on 2026-12-04**, not claims that
Mullins-specific code changed on those dates. SHA links identify immutable snapshots. Active
means the repository is not archived and has recent commits; it does not promise hardware
coverage or a maintainer for this exact ASIC. Licenses were read from the named raw files,
not inferred from GitHub's repository license badge. **Nothing is vendored in this RETURN.**

| Candidate | Last commit date and SHA | Status | License actually checked | Fit and proposed take |
|---|---|---|---|---|
| Mesa **radeonsi** | 2026-12-04 01:31:20; [`b7dbc3f59d2eb8781c8866ed7c8a7e1c6bdf01bb`][M-tip] | Active; legacy GFX7 represented | `si_pipe.c`: **MIT**; whole Mesa is mixed, see `docs/license.rst`. [M-si] [M-license] | C userspace Gallium/NIR driver; not a freestanding Rust KMD. **Design now** (state emission, cache rules, chip workarounds); **possible selected MIT code/data later** after per-file review. Full port is a separate userspace/rendering project. |
| Mesa **ACO** | Same Mesa tip/date above | Active | `aco_interface.cpp`: **MIT**. [M-aco] | NIR→GCN/RDNA compiler, including old GFX support; C++/Mesa dependencies. **Offline compiler candidate/design**, not runtime kernel code. Must prove `gfx703` generation and the kernel-argument/resource ABI before choosing it. |
| Mesa **radeon/amdgpu winsys** | Same Mesa tip/date above | Active | Both inspected `radeon_drm_winsys.c` and `amdgpu_winsys.c`: **MIT**. [M-radeon-ws] [M-amdgpu-ws] | BO allocation, command submission and fence design; depends on libdrm/ioctls/OS threads. **Design**, possibly a future Neo winsys backend; not a PCI initialization driver to transplant. |
| **LLVM AMDGPU** backend | 2026-12-04 02:21:04; [`6848dd71890aaccc282832edd53a6091230d6bb3`][LLVM-tip] | Active; literal `gfx703` alias still present | `GCNProcessors.td`, `GCNSubtarget.cpp`: **Apache-2.0 WITH LLVM-exception**; root `LICENSE.TXT` also retains historical license information. [LLVM-cpus] [LLVM-subtarget] [LLVM-license] | Best initial offline assembler/compiler/disassembler candidate. **Tools/design**, not LLVM in `no_std` kernel. Pin revision, CPU target, flags, output extraction and disassembly; a modern ROCm runtime is not implied. |
| Linux **radeon** | 2026-12-03 17:04:50; [`007722b8211f7b34fdf21b1e6a9c32497633ea29`][L-tip] | Active tree, legacy driver | `cik.c`, `cik_sdma.c`, `atom.c`, `radeon_drv.c`, `kv_dpm.c`: **MIT-style permission notices**, read individually. [L-cik] [L-radeon-sdma] [L-atom] [L-radeon] [L-kv] | Direct exact-family initialization/firmware/timeout reference. **Design**, and only separately audited permissive functions/data if later justified. Linux dependencies are not licensed away by a file header. |
| Linux **amdgpu** | Same Linux tip/date above | Active; current CIK binding path | `gfx_v7_0.c`, `gmc_v7_0.c`, `cik_sdma.c`, `atom.c`, `dce_v8_0.c`: **MIT-style notices**. [L-gfx] [L-gmc] [L-sdma] [L-amd-atom] [L-dce] | Modern IP-block/ring/GPUVM organization; **design first**. Selective permissive source is possible with notices and dependency audit. Do not import DRM/TTM/scheduler wholesale. |
| Linux **register headers / AMD-Vi contrast** | Same Linux tip/date above | Active tree | `gfx_7_2_d.h`, `gfx_7_2_sh_mask.h`, `gmc_7_1_d.h`, `oss_2_0_d.h`, `dce_8_0_d.h`: **MIT-style**. `drivers/iommu/amd/init.c`: **GPL-2.0-only**. [L-gfx-reg] [L-gfx-mask] [L-gmc-reg] [L-oss-reg] [L-dce-reg] [L-iommu] | **Specific register values/data** with provenance; no large header copies. AMD-Vi source: **principle only; never copy GPL code**. These distinct license cases are why “Linux is all GPL” is an inadequate survey result. |
| FreeBSD **drm-kmod** | 2026-11-18 11:12:18; [`98be24dc99949e0c040e02def52d125e6ddad179`][F-tip] | Active | `drivers/gpu/drm/radeon/atom.c`, `radeon_drv.c`, `amd/amdgpu/gfx_v7_0.c`: permissive **MIT-style**. `linuxkpi/gplv2/include/linux/dma-buf.h`: **GPLv2**. [F-atom] [F-radeon] [F-gfx] [F-gpl] | Linux DRM adapted through LinuxKPI, not an independently small BSD driver. **Design/portability lessons**, GPL parts principle only. It retains firmware needs; it is not a blob-free shortcut. [F-readme] |
| Haiku **radeon_hd** | 2026-12-03 22:56:28; [`aa1a2e466a7cdba963e6fa29cc35819f5d2b44b0`][H-tip] | Active tree; support is uneven by chip | `driver.cpp`: **MIT**; `atombios/atom.cpp`: AMD **MIT-style** permission block plus Haiku changes. [H-driver] [H-atom] | Strong non-Linux reference for display and a small Atom interpreter. **Design**, potential narrowly scoped permissive interpreter port later. Listing a Mullins PCI ID is not proof of complete acceleration on this laptop. |
| **Rust-GPU/rust-gpu** | 2026-12-01 03:26:59; [`e907ee281d65b3bc706ff57e287a3b1cb32c857f`][R-tip] | Active; README says early development | Workspace metadata + `LICENSE-MIT`: **MIT OR Apache-2.0**. [R-cargo] [R-license] [R-readme] | Rust→SPIR-V shader compiler, **not a Radeon KMD or AtomBIOS interpreter**. **Nothing on first-rung path**; optional future shader front end still needs GCN backend and runtime. |
| **Flakebi/amdgpu-rs / gpu-kernel** | 2026-11-13 10:19:28; [`64a90ea20acb14529f3aec8d0dcab299d0f7cda1`][A-tip] | Active | `gpu-kernel/Cargo.toml`: **MIT OR Apache-2.0**; `LICENSE-MIT` checked. [A-cargo] [A-license] | Rust AMD kernel/offload tooling; README requires ROCm and HIP. **Design/toolchain experiment only**; not evidence that ROCm supports this APU, and not a replacement for memory/firmware/ring bring-up. [A-readme] |
| **yiesko/polaris-vbios** (Rust AtomBIOS tooling) | 2026-08-18 16:44:24; [`233cfb60a3417792f86f49d8ba245adc8106d703`][P-tip] | Not archived; beta, less recent activity | Workspace `Cargo.toml`: **GPL-3.0**, full `LICENSE` checked. [P-cargo] [P-license] | Atom table parsing/disassembly for **Polaris**, not a validated Mullins runtime interpreter. **Principle only; no code copied**, no ROM patching/flashing proposed. |
| **Redox drivers** (Rust OS comparator) | 2025-11-29 16:22:25; [`20ffe4d7f4a85b7cc1f59495d7e6e355fed4cb06`][D-tip] | **Archived** | Root `LICENSE`: **MIT**. [D-license] | Inspected archived tree has framebuffer/virtio graphics, not a Mullins driver. **Nothing**; not an acceleration shortcut or an actively maintained Radeon source. |
| **coreboot** | 2026-12-03 19:42:44; [`51c18cbf0afd441f5b6778acfc7ee7109ab00fbf`][C-tip] | Active overall; relevant older AGESA code removed from current tree | Current common AMD `graphics.c`: **GPL-2.0-or-later**. Historical f16kb `GfxGmcInitKB.c` and `GfxIntegratedInfoTable.c` in **4.11**, [`ab8edda14a622ab46bdfd01b877d75c7bd385a4d`][C-old-tip], 2019-11-19: AMD **BSD-3-Clause-style** notices. [C-graphics] [C-old-gmc] [C-old-info] | Platform UMA/BIOS handoff reference, not an OS driver. **Design**; optional historical permissive data only after checking model applicability. GPL is principle only. Do not equate f16kb/Kabini initialization with complete Beema board support or propose replacing the laptop BIOS. |

The Mesa mirror's SHA/date were cross-checked through the canonical freedesktop GitLab
commit API. All raw GitHub source reads were pinned to the SHAs above. No suitable,
maintained, freestanding Rust **Mullins KMD plus AtomBIOS execution engine** was established
by this survey. That is a bounded search finding, not a claim that no Rust experiment exists.
No upstream submission is proposed; any later submission needs that project's AI policy check.

## 4. Firmware: exact names, engines and the redistribution decision

Canonical `linux-firmware` snapshot checked:
[`5ae5dd3d6a31683276d787cfb35e26fb18532ca9`, 2026-12-03 13:48:44 UTC][FW-tip].
Its raw `WHENCE` and license texts were fetched with `curl` (Gitiles base64 transport decoded
locally). Only text was downloaded for firmware research; no vendor firmware binaries are
committed. Names below come from the pinned Linux loader source, cross-checked with WHENCE.

| Engine/capability | Inspected amdgpu loader names | Legacy radeon loader names / qualification |
|---|---|---|
| Graphics CP: PFP, ME, CE | `amdgpu/mullins_pfp.bin`, `amdgpu/mullins_me.bin`, `amdgpu/mullins_ce.bin` | `radeon/mullins_pfp.bin`, `radeon/mullins_me.bin`, `radeon/mullins_ce.bin`; uppercase `radeon/MULLINS_pfp.bin`, `radeon/MULLINS_me.bin`, `radeon/MULLINS_ce.bin` are legacy-format fallbacks. **CE is graphics-only on CIK**, not a separate compute requirement. [L-gfx] [L-cik] |
| Compute MEC | `amdgpu/mullins_mec.bin` | `radeon/mullins_mec.bin`, fallback `radeon/MULLINS_mec.bin`. Mullins has one MEC in the driver; do **not** invent a `mullins_mec2.bin` dependency from Kaveri's two-MEC case. [L-gfx] [L-cik] |
| RLC: run-list / graphics state and gating support | `amdgpu/mullins_rlc.bin` | `radeon/mullins_rlc.bin`, fallback `radeon/MULLINS_rlc.bin`. Part of normal engine initialization even if power-saving policy is initially restricted. [L-gfx] [L-cik] |
| SDMA copy/fill | `amdgpu/mullins_sdma.bin`, `amdgpu/mullins_sdma1.bin` | `radeon/mullins_sdma.bin`, fallback `radeon/MULLINS_sdma.bin`. Legacy radeon uploads its one selected image to both engines; amdgpu requests an image per instance. [L-sdma] [L-radeon-sdma] [L-cik] |
| UVD 4.2 video decode | `amdgpu/mullins_uvd.bin` | Radeon actually selects **`radeon/bonaire_uvd.bin`**, falling back to **`radeon/BONAIRE_uvd.bin`** for `CHIP_MULLINS`. Do not derive a radeon request from the marketing name. [L-uvd] [L-radeon-uvd] |
| VCE 2.0 video encode | `amdgpu/mullins_vce.bin` | Radeon actually selects **`radeon/BONAIRE_vce.bin`** for Mullins. Video is optional and can remain disabled throughout 2D/compute work. [L-vce] [L-radeon-vce] |
| MC and power management / SMU | **No separate Mullins MC/SMC upload** in the inspected APU path | `cik_init_microcode()` explicitly skips MC/SMC firmware on integrated APUs. `kv_dpm.c` uses the APU SMU and firmware/BIOS-established platform state. This does **not** mean the platform SMU has no firmware, or that arbitrary clock/voltage changes are safe. No `MULLINS_mc.bin` / `MULLINS_smc.bin` dependency should be invented. [L-cik] [L-kv] |

**License text and conditions.** WHENCE maps the radeon collection to
[`LICENSES/LICENSE.radeon`][FW-radeon-license] and the amdgpu collection to
[`LICENSES/LICENSE.amdgpu`][FW-amdgpu-license]. Both grant fee-free installation, copying
and redistribution **in binary form only**, prohibit reverse engineering/decompilation/
disassembly of the microcode, require retention of copyright/permission/disclaimer notices
in accompanying materials, and contain warranty/liability and export provisions. These are
**redistributable proprietary firmware, not MIT-licensed source**. The linked full texts,
not this paraphrase, are the authority. Firmware licenses and permissive driver-source
licenses are separate. [FW-whence]

**Plain decision for J.c.:**

- **No added AMD blobs:** retain the firmware-initialized display mode, CPU-render into the
  inherited framebuffer, identify PCI resources, and perform a reviewed bounded read-only
  register inventory. A future CPU-programmed modesetting driver may also avoid CP/SDMA
  blobs, but still needs extensive display/AtomBIOS support and hardware proof.
- **Accept AMD binary redistribution:** enable a later driver to load the required engine
  images, with pinned provenance/hashes and the matching notices shipped in the image's
  firmware package. Package only the engines selected; video can stay out. This research
  does not approve or add that package.
- **Do not assume acceleration survives blob refusal:** there is no established equivalent
  of Intel's GuC-free path for CIK CP/MEC/SDMA. Firmware left behind by UEFI or a previous
  OS is neither a reproducible cold-boot dependency nor a blob-free implementation.

“No added blobs” here means **no OS-loaded GPU microcode**; the laptop still boots through
its existing platform/video firmware. This report makes no firmware-replacement proposal.

## 5. AtomBIOS and display ownership

For **native mode setting on this board**, plan on reading the video BIOS's AtomBIOS data
tables and executing its command tables: connectors/object paths, panel timings, clocks,
encoders/transmitters, link and power sequencing are not inferred from `1002:9851` alone.
Linux's `atombios_crtc.c` invokes Atom commands for CRTC timing, enable/blank and pixel-clock
setup. Haiku supplies an independent OS integration of the AMD interpreter. One could
eventually replace selected command tables with documented board-specific programming,
but **there is no demonstrated no-Atom native modesetting route for this laptop**. [L-atom-crtc] [H-atom]

Measured source footprint at the pinned commits (physical lines including comments/blanks;
`wc -l -c`, not executable size):

| Interpreter core | Lines | Source bytes |
|---|---:|---:|
| Linux radeon `atom.c` | 1,439 | 35,992 |
| Linux amdgpu `atom.c` | 1,739 | 43,291 |
| Haiku `atombios/atom.cpp` | 1,484 | 36,173 |

These figures exclude register callbacks, scratch storage, ROM acquisition, locking, headers
and the modesetting driver. For scale, Linux's inspected AMD `include/atombios.h` alone is
9,309 lines / 461,344 bytes. “A small interpreter” does not mean a small complete display
port. Bound every ROM offset, table length, operand and execution loop; the reference
interpreters contain jump-loop timeout handling. Do not execute a supplied table during a
read-only probe. Raw board ROMs should remain local unless separately cleared for publication.
[L-atom] [L-amd-atom] [H-atom] [L-atom-tables]

**Keeping GOP avoids this interpreter entirely.** Continue using the bootloader's framebuffer
base, pitch, dimensions and pixel format; do not re-POST, reset the GPU, reprogram MC/PLLs,
blank CRTCs or change clocks. It provides neither native mode changes nor reliable hotplug,
panel power management or resume. Off-screen acceleration could later coexist with the
inherited mode, but only after proving that memory/gating/reset operations leave scanout
and the laptop's evidence path usable.

## 6. Memory, GART/GPUVM and AMD IOMMU containment

### 6.1 UMA is system RAM, with a reserved framebuffer carve-out

There is no separate VRAM chip assumed here. Firmware dedicates part of system DRAM to the
GPU; CPU PCI framebuffer apertures and GPU-visible framebuffer addresses are different
views of that storage. The remaining RAM can be pinned and made GPU-accessible through
GART/GPUVM. BKDG §2.15 defines the framebuffer as system memory dedicated to display; its
capacity recommendations are **not proof of this laptop's actual reservation**. Preserve
the firmware memory-map exclusions, then correlate PCI BAR sizes, the framebuffer handoff,
Atom integrated-system information and memory-controller state before allocating anything.
Never lend the carve-out to the buddy allocator or assume the entire aperture is usable RAM.
[AMD-bkdg-mirror] [L-gmc]

The inspected `gmc_v7_0.c` describes **VMID 0** for the GART and **VMIDs 1–15** for GPUVM
contexts. GART entries are 64-bit (`table_size = num_gpu_pages * 8`), with 4-KiB GPU-page
addressing; the context-0 path is a flat table, while the context-1–15 setup selects a
page-directory/page-table walk. VM context roots and ranges, system-versus-local memory,
permissions and cache flags must be encoded for CIK, not borrowed from Intel's PPGTT.
Invalidate the GPU TLB after changing mappings; order CPU writes, HDP/cache flushes, ring
publication and completion readback explicitly. Shared DRAM does not establish Intel-style
LLC coherence. First buffers should be linear, with explicit CPU/GPU ownership transitions.
[L-gmc] [L-gfx]

Important exception: the source explicitly classifies **Kabini/Mullins UVD and VCE as not
supporting GPUVM**. They use the global/GART arrangement and require their own containment
review if enabled. A per-context graphics/compute mapping is not automatically a fence for
video, scanout, ring fetch, writeback or firmware-save buffers. [L-gmc]

### 6.2 The silicon has AMD-Vi; the laptop and our kernel are separate questions

**Yes at family/silicon level:** BKDG §2.12 says the processor includes an **IOMMU revision 2**.
It documents device 0 function 2, its configuration visibility control, MMIO state and BIOS
initialization. The function can be hidden, so an absent visible PCI function alone does not
prove the silicon lacks an IOMMU. AMD's A8-6410 product page independently lists IOMMU v2.0
among supported technologies. [AMD-product] **Unknown on this laptop:** whether its firmware enables
and describes it correctly, and whether the actual GPU requester paths are covered by a
usable IVRS unit. CPU AMD-V/SVM support alone does not answer either question. [AMD-bkdg-mirror]

Neo's `kernel/src/drivers/iommu/{mod.rs,vtd_logic.rs,vtd_regs.rs}` implements **Intel VT-d
only**: DMAR/DRHD discovery, Intel root/context tables, second-level PTEs and invalidations.
None programs an AMD IOMMU. An AMD backend needs IVRS/IVHD/IVMD parsing, requester/alias
resolution, device-table entries, translation tables, command/event buffers, invalidation
completion, fault draining and bounded failure behavior. The public AMD specification is
the authority; Linux AMD-Vi is **GPL principle-only** prior art. [AMD-iommu] [L-iommu]

For **I-14(c)**:

1. Reuse the **separate graphics arena** and checked allocation/range discipline for **c1**.
   Include **every** GPU-reachable allocation: ring/IB, GPU page tables, code, descriptors,
   data, fences/writeback, interrupt ring, RLC/MEC save areas and scanout if its ownership
   changes. Neither GPUVM nor a software allowlist closes **c2** against a malfunctioning
   DMA engine.
2. Before a new bus-mastering path, establish an AMD hardware domain mapping only that
   complete working set, accounting for firmware reservations/exclusions and inherited
   scanout. **Do not assume all integrated UMA paths traverse the same IOMMU translation**;
   prove GPU-originated accesses and examine any direct/local-memory aperture bypass.
3. Require a positive in-domain DMA and a deliberate out-of-domain DMA with genuine
   requester/address fault evidence and unchanged governance sentinels. A QEMU NVMe proxy
   proves remapper mechanics, **not** that the laptop's Radeon request path is fenced.
   Separately prove invalid-GPUVA and cross-context GPUVM faults; those test a different boundary.
4. If IVRS is absent/broken, an exclusion exposes unrelated RAM, or a relevant GPU path
   cannot be fenced, **keep acceleration unavailable**. Retain GOP/CPU drawing. No silent
   fallback to raw physical DMA, and no userland GPU queue before c2.

This is stricter than the historical pre-fence experimental stage allowed by ADR-077. The
current `graphics_arena.rs::arm_boot_containment()` and real-accelerator allocation/probe
gates already fail closed when containment is unarmed. Preserve that current behavior;
**do not transplant an older ADR's risk-accepted stage as permission to weaken today's gate**.
[ADR-077] [K-arena] [K-dma] [K-intel]

I-14(a)/(b) carry over: no AI-governance locks in GPU/fault IRQ handling, bounded waits and
fault draining, quarantine on timeout, and the CPU floor remains available. A possibly live
DMA allocation cannot be freed/reused merely because its software fence timed out.

## 7. Capability ladder and gates

The cycle ranges are **planning judgments**, not measured promises or additive totals.
One cycle means build → host/QEMU regression → laptop gate → diagnose; missing platform
evidence can expand a range. All new paths start default-off with an off-state equality
regression. “No firmware” below means no added OS-loaded GPU blob.

| Rung | Delivers / dependencies | Firmware | Uncertain cycles, incremental | Host / QEMU gate | Laptop-only acceptance |
|---|---|---|---|---|---|
| **0 — inherited GOP** (existing floor) | Software drawing in the firmware-set mode; boot handoff and reserved-memory correctness | None added | 0 driver cycles; OT-123 owns first-boot diagnosis | Pixel/stride/range oracles, ordinary framebuffer regression | Display legibility and handoff match; no Radeon acceleration claim |
| **1 — identify + bounded reads** (**first build**) | PCI ID/revision/BAR inventory; selected safe status/VRAM/GPUVM reads and IVRS availability report. Preserve PCI command state; no BAR-sizing writes on the live GPU, engine start, reset or Atom execution | None | **1–3**, low/moderate; unknown firmware state | Exact ID allowlist; checked BAR arithmetic/read offsets; mock all-ones/missing-device responses; off ≡ existing boot | Actual ID/subsystem, mapped register bounds, repeatable status, unchanged GOP; proof that probe caused no state-changing writes |
| **2 — AMD-Vi graphics fence** | Necessary new platform backend; preserve scanout and reservations, route all new working-set memory through the graphics arena. No accelerator admission until armed | No GPU microcode; platform firmware/IVRS required | **3–8+**, high; integrated request-path coverage is a blocking uncertainty | Raw-spec byte fixtures for IVRS/device/PTE/command layouts; fake-MMIO ordering/fault tests; QEMU AMD-IOMMU model if available, DMA-master proxy positives/negatives | Real Radeon requester mapping, fault address/type, no aperture bypass; preserved scanout; IRQ/liveness and governance sentinel checks |
| **3 — memory + SDMA ring proof** | Pin bounded buffers; CIK GART/GPUVM encoders, SDMA initialization and a copy/fill + fence into **off-screen** memory, after rung 2 | SDMA image(s); any supporting initialization images must be established by the spike, not guessed unnecessary | **4–10+**, high; first true GPU DMA/firmware sequence | Firmware-header malformed-input tests; exact packet/PTE/endian oracles; ring wrap and fence lifecycle models | Cold-boot firmware load/readback, ring/IB tests, exact copy bytes + canaries, genuine fault negative; repeated submits without corrupting display |
| **4 — trusted accelerated 2D** | Linear fills/blits for compositor-owned buffers; bounds/overlap handling, cache barriers, CPU-floor degradation and separate present authority. Depends on rung 3; no new modesetting required | Same selected SDMA firmware; shader-based blend would also need CP/RLC/compiler | **2–5+**, moderate after ring proof | CPU image/overlap/stride/damage byte oracles; timeout/quarantine/fallback regressions | Correct pixels, unchanged GOP scanout, measured CPU/bandwidth benefit; no assumption that a copy ring implements alpha blend or 3D |
| **5 — fixed compute dispatch** | One project-authored add/copy, then integer blur through `AccelDriver`/manifest API. Rungs 2–3 memory/fence work; CP/MEC/RLC initialization and a separately proven `gfx703` offline compiler/ABI | CP/MEC/RLC; CE for graphics path; SDMA only if selected for staging | **4–10+**, high; ABI, resource programming, cache/wait semantics new | Pinned compiler + independent disassembly; literal instruction/PM4/register fixtures; CPU-vs-GPU output oracle; partial-workgroup bounds tests | No-op → store/add → two-pass blur; real GPU admit/complete counters, no CPU overwrite disguising failure; per-context and IOMMU negatives |
| **D — native display / flip** (side branch) | New modes, panel/HDMI, vblank/pageflip, later hotplug. Atom data/interpreter + DCE 8.3 clocks, encoders, watermarks and fenced new scanout; depends on rungs 1–2, not necessarily compute | CP/SDMA blobs not intrinsically needed for CPU-programmed display; existing VBIOS data/commands required by proposed approach | **5–12+**, high; laptop panel/link/power details | Bounds-checked ROM fixtures and interpreter budgets; EDID/mode/stride validation; mocked register transactions | Real panel and external connector, pitch/format/tiling, watermarks under memory load; blank/recovery without losing durable diagnostics |
| **6 — general 3D / userspace stack** | Command validation/scheduling/VM/fence lifecycle plus Mesa userspace/Neo winsys or DRM-compatible personality; shaders, textures, render targets and conformance. Reuse lower engine proofs; arbitrary user submissions require containment | Selected graphics CP/RLC and usually SDMA; video still optional | **10–25+ exploratory cycles, open-ended**, very high; port/API and shader closure are independent spikes | Userspace build, compiler/unit/image oracles, command validation fuzzing, capability/quota tests and existing QEMU regression | Real rendering/conformance, fault isolation, context lifetime, reset/quarantine and visual tests. No QEMU result proves Radeon execution |

**QEMU limit:** the normal project machine has no emulated Radeon. Mock MMIO, byte
encoders, firmware parsing, capabilities, timeout logic and the CPU/`accel-sim` floor are
testable off hardware. QEMU's `amd-iommu` device is a potential backend test fixture whose
available model/features must be checked at that build; current QEMU documentation requires
`q35` and describes a `dma-remap` option, so merely adding the model's name is insufficient
evidence of a translation test. [QEMU-iommu] It cannot certify this APU or a real Radeon
requester. PCI passthrough would require additional host hardware and is not
an available gate assumed here. Keep merge/regression evidence separate from silicon acceptance.

Before rung 3, a host-only toolchain spike can independently demonstrate that a selected
LLVM/ACO revision emits the needed `gfx703` instructions. Do not confuse that proof with
having a supported HSA/ROCm runtime or a working ring/descriptor ABI on Neo.

## 8. Trap-bank seed: source facts and discriminators

These are documented family/driver traps and known sequencing hazards, not reports that
this laptop has already failed. Suggested detections are future build requirements. Exact
register examples in §11 are diagnostic anchors, not permission for unreviewed reads/writes.

| Trap / prior-art anchor | Detect it before or on a failing run; initial posture |
|---|---|
| **R5 marketing/ASIC mismatch; Mesa Kabini alias**. Raw PCI/driver/compiler tables differ in naming. [PCI] [M-pci] [LLVM-cpus] [L-ip] | Log IDs/revision/IP selection and compiler target. Reject unrecognized IDs; do not use a shared marketing label to select register tables. |
| **Register units**. AMD generated `mm*` values are DWORD indices; byte MMIO access requires scaling. [L-gfx-reg] [L-gmc-reg] | Host oracle asserts index→byte conversion once; checked BAR containment before access; all-ones reads are a failure discriminator, not hardware capability bits. |
| **Firmware format/name mismatch**. Radeon supports header-bearing lowercase images and uppercase legacy formats with different validation/endianness handling. [L-cik] [L-radeon-sdma] | Record requested name, file hash, header/length/version, selected format and per-stage load marker. Reject malformed or mixed-size data before upload. |
| **Firmware/engine startup ordering**. The reference path initializes state/VM, resumes RLC/CP and tests rings; ringing a doorbell first is not initialization. [L-gfx] [L-cik] [L-sdma] | Durable breadcrumbs before each halt/upload/start/test; independent SDMA copy and CP scratch/IB tests. Localize a stationary ring before trying a shader. |
| **Clock/power gating order**. `gfx_v7_0_set_clockgating_state()` explicitly orders MGCG/CGCG operations in opposite directions for gate/ungate. [L-gfx] | Snapshot clock/engine status before/after bounded ungate; compare idle→submit and cold/warm boots. Start with conservative firmware clocks, no new dynamic gating policy. |
| **Ring test passes but IB/fence fails**. Drivers have separate scratch-ring and indirect-buffer tests. [L-gfx] [L-sdma] | Record RPTR/WPTR, scratch value, fence expected/observed and engine status at pre-kick/mid-wait/timeout. Distinguish ring execution, IB fetch, shader execution and visibility. |
| **Stale GPUVM mappings or wrong address space**. Context selection, PTE flags and invalidations are explicit in `gmc_v7_0.c`. [L-gmc] | Log GPU VA/root/leaf, translated backing and complete invalidation; capture fault address/status/client/VMID before acknowledging. Use positive mapped, absent-page and cross-context negatives. |
| **UMA overlap or unsafe physical DMA**. Firmware reserves DRAM; GPUVM and AMD-Vi are distinct. [AMD-bkdg-mirror] [L-gmc] | Prove carve-out/arena disjointness and actual AMD-Vi domain/faults. Gate bus mastering on containment; no “shared memory means safe” assumption. |
| **Video bypasses GPUVM on KB/ML**. Explicit UVD/VCE exception in GMC code. [L-gmc] | Keep video blocks disabled until separately mapped/fenced; graphics GPUVM negative tests do not count as video containment proof. |
| **Display underflow/corruption under bandwidth/clock change**. DCE code computes high/low watermarks and line-buffer/bandwidth budgets; surface setup programs tiling and pitch. [L-dce] | Preserve inherited mode initially; later test patterned pixels under simultaneous memory/copy load, with CRTC/surface/pitch/clock snapshots and underflow evidence. Separate fence completion from visible present. |
| **Atom command loops / malformed ROM**. Interpreters bound repeated jumps and access table operands through callbacks. [L-atom] [H-atom] | Host malformed-ROM fixtures, instruction/loop/deadline budget, recorded command-table index and last operation. Probe parses at most validated metadata; no command execution at rung 1. |
| **GDS ordered-append deadlock / wave-ID mismatch**. GFX7 source documents possible ME/GDS ID mismatch, including after suspend; resets counters for the selected case. [L-gfx] | First kernels use no GDS/ordered append; record shader/no-op fence contrast. A later GDS gate must include repeated multi-pipe submissions and post-resume tests before enabling the feature. |
| **Compute indirect-argument alignment**. Mesa marks GFX7 compute indirect arguments as needing **32-byte alignment**. [M-info] | Compile-time/host placement assertions and negative descriptor rejection; distinguish aligned direct and indirect dispatch before generalizing. |
| **SMEM bounds are not a safe null guard**. Mesa records GFX6–7 scalar memory accesses even for zero-sized/out-of-range descriptors. [M-info] | Use mapped safe null descriptors and explicit valid-range checks; page-edge shader tests plus captured GPUVM faults. No untrusted descriptor stream. |
| **Compute register-allocation hang with large workgroups**. Mesa marks Kabini; its PCI table includes Mullins under that family. [M-info] [M-pci] | Begin at ≤256 work-items per group; resource/occupancy assertions and exact output/fence checks; separately validate any larger-group or concurrent-queue support. |
| **CLEAR_STATE hangs on the legacy radeon path**. Mesa's GFX7 feature comment distinguishes amdgpu from radeon behavior. [M-info] | Do not copy a newer user-mode initialization packet into a minimal KMD without matching state setup; isolate first packet/state preamble in host bytes and a ring-only hardware discriminator. |
| **GPU reset can destroy the display/evidence path; timeout is not DMA completion**. Existing Intel service quarantines and retains possibly live working sets. [K-compute] [K-intel] | Persist breadcrumbs through an OT-123-approved durable channel before risky steps; bounded deadline → refuse further work, retain DMA memory, CPU floor. Do not attempt an unproven full-chip reset as automatic recovery. |
| **APU CPU-side WC/locked-instruction hang**, revision-guide erratum **793**. [AMD-errata] | Seat K's platform audit should verify BIOS-workaround state before WC framebuffer stress. Record stepping and last durable breadcrumb; a whole-core hang need not be a CP timeout. Research only: no MSR change is authorized here. |

The bank must grow from each conclusive laptop run. A hard hang without a prior durable
breadcrumb is an observability failure, not evidence for one guessed GPU cause. OT-123's
no-serial/photo workflow and a separately validated durable log sink must be ready before
engine/clock work; neither a photo nor a CPU-computed correct image alone proves GPU execution.

## 9. Fit with ADR-030, ADR-032 and ADR-077

| Carries over unchanged | New AMD-specific work / boundary |
|---|---|
| `AccelDriver`, `AccelDescriptor`, explicit `Device::Accel(n)` residency, alloc/free and explicit copies, supported-op/dtype discovery, `DispatchToken`/poll/deadline wait, truthful `preemptible()` | A Radeon backend chooses a non-conflicting device identity and implements only supported operations. Do not advertise compute while only a register probe exists. [K-accel] [ADR-030] |
| CPU reference/fallback, accounting and quotas, `ComputePipeline` fixed manifests and `ComputeBindings`, integer blur oracle and admit/dispatch/degrade evidence | New offline **GCN** code, register/resource/argument ABI, PM4/MEC packets and AMD cache barriers. Intel EU/ocloc blobs, CURBE, walkers, `PIPE_CONTROL`, ELSP/LRC and PPGTT encoders do not carry over. [K-compute] [K-accel] [ADR-032] [ADR-077] |
| The complete graphics arena, allocation/range validation, fail-closed “hardware domain armed” admission and lifetime/quarantine discipline | AMD-Vi backend and ownership of reserved UMA/scanout; per-engine GPUVM, GART and save-area inventory. Current arena boot arming and DMA backing cfgs are Intel-specific in places; extend them deliberately, never set an Intel-ready boolean for AMD without real AMD fence evidence. [K-arena] [K-dma] |
| I-14 lock isolation, bounded fault/IRQ work, deadlines and fallback; default-off compile/runtime kill-switch with equality test | AMD IRQ/doorbell/fault decode, firmware loading and rollback, gating/SMU interactions. Start polling; do not introduce an ISR that takes governance locks. |
| Separate buffer/queue/fence capabilities and separate compositor present authority | GPU execution fence still does not authorize scanout. Native display is a separate class/surface; ADR-030 explicitly excludes KMS/3D from the compute trait. Do not inflate `AccelDriver` into DRM. [ADR-030] [ADR-077] |

**One shared design is worthwhile at the service/ownership boundary, not at the register
protocol.** Keep common capability, residency, arena, deadline/fence lifecycle, accounting
and CPU-oracle policy. Add a small vendor-neutral DMA-domain operation surface when the
AMD-Vi spike establishes its actual needs (discover/attach/map/invalidate/fault/armed).
Keep independent Intel and AMD command/VM/display encoders. Reusing Intel address-bit
assumptions or forcewake mechanisms behind a generic name would hide hardware differences.
No abstraction or public ABI is changed in this research.

There is also an in-tree chronology warning: ADR-077 describes an earlier trusted pre-fence
bring-up stage; the current graphics-arena boot gate enforces a stronger condition. Future
dispatches must reference the **current code's** admission rule. An old doc is not grounds
to weaken a guard or mark AMD containment proven because Intel's QEMU tests pass.

## 10. Recommendation and decisions to bank

**Build rung 1 first, after this research is banked and the PM chooses a build.** It should
produce an auditable hardware knowledge pack: expected/observed identity, BAR mapping,
safe bounded status reads, actual reserved-memory layout, IVRS availability and a clear
reason acceleration is unavailable. It gives users more reliable diagnosis and keeps the
first-boot/software desktop floor; **it adds no modes, frame rate or shader acceleration**.
No new bus mastering, firmware loading, Atom execution, resets or clock policy belongs there.

The first likely visible acceleration payoff is **bounded SDMA fills/copies into existing
linear compositor buffers**, followed by a pinned integer blur. Measure benefit on the
laptop before claiming speed or energy gains: shared DDR3 bandwidth, CPU submission/copy
cost and fences can erase the gain for small rectangles. Native modesetting is a separate
user-visible benefit (mode/hotplug control), with a different display/AtomBIOS dependency chain.

J.c.'s decisions, in dependency order:

1. **Firmware policy:** permit redistribution of the selected AMD binary-only microcode
   under the linked licenses, or retain the no-added-blob/GOP/CPU scope. A local-user-supplied
   package could change distribution mechanics, but does not make execution blob-free.
2. **Containment scope:** choose an AMD-Vi implementation/verification spike before any
   acceleration. If this laptop cannot expose/fence the GPU adequately, keep it at the floor;
   do not relax I-14(c) to get a ring demo.
3. **Payoff order:** after containment, choose SDMA 2D and fixed compute, or native display
   as the next product benefit. General 3D/Mesa integration remains a separately scoped lane.
4. **Hardware evidence:** arrange the OT-123-compatible laptop knowledge pack and diagnostic
   capture needed to resolve unknown identity/firmware/IVRS/panel details. No calendar estimate
   or full-driver delivery promise is supported by the current evidence.

## 11. Acquisition ledger, exact values and reproducibility

All ID, firmware-name and register-value claims above were checked in **literal raw files
downloaded with `curl`**, not a summarizing web fetch. GitHub commit metadata used
`https://api.github.com/repos/<owner>/<repo>/commits/<default-branch>` and raw content used
`https://raw.githubusercontent.com/<owner>/<repo>/<40-character-sha>/<path>`. Repository
archive state came from the repository API. The per-file links below are immutable pins.
Mesa canonical SHA/date was checked at the freedesktop GitLab commit API for that exact SHA.

Example exact-source acquisition (no generated header is copied into this repo):

```sh
curl -fLsS https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/include/drm/drm_pciids.h
curl -fLsS https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/include/asic_reg/gca/gfx_7_2_d.h
curl -fLsS 'https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/linux-firmware/+/5ae5dd3d6a31683276d787cfb35e26fb18532ca9/WHENCE?format=TEXT' | base64 -d
```

Specific minimal diagnostic values, transcribed from [the GFX header][L-gfx-reg] and
[the GMC header][L-gmc-reg] at Linux `007722b8211f7b34fdf21b1e6a9c32497633ea29`:

| Symbol | Raw DWORD index | Derived byte offset (`index × 4`) |
|---|---:|---:|
| `mmGRBM_STATUS` | `0x2004` | `0x8010` |
| `mmCP_RB0_RPTR` | `0x21c0` | `0x8700` |
| `mmCP_RB0_WPTR` | `0x3045` | `0xc114` |
| `mmMC_VM_FB_LOCATION` | `0x0809` | `0x2024` |
| `mmVM_INVALIDATE_REQUEST` | `0x051e` | `0x1478` |
| `mmVM_CONTEXT1_PROTECTION_FAULT_STATUS` | `0x0537` | `0x14dc` |
| `mmVM_CONTEXT1_PROTECTION_FAULT_ADDR` | `0x053f` | `0x14fc` |

These are provenance anchors, **not a ready-to-run register script**. In particular, an
invalidate request is not a harmless probe read/write, and fault-register capture/ack rules
must be reviewed before use. A later implementation must pair each selected encoder/layout
with an independent hand-laid byte oracle, per CLAUDE.md; a round-trip encoder/decoder test
alone is insufficient. No packet/PTE ABI is specified or implemented by this RETURN.

Raw PDF acquisition fingerprints (SHA-256; PDFs stayed outside the repository):

| File / source | SHA-256 |
|---|---|
| Sea Islands ISA, AMD API and byte-identical alternate mirror | `a62ed1c0c1fb3f3215ed6cf45218c70d4caf059398906f645d6a366a70abde98` |
| CIK register guide, X.Org AMD archive | `3322089c5d6b5f211a15bdad30b72f18d48ad48e05207241cc9d398bd20a59d3` |
| SI acceleration guide, X.Org AMD archive | `a28d3cc773435ca41dfde89c1691a6f21cb864f46e825c99bf8614270bdd2254` |
| BKDG #52740, AMD-authored 15h archive copy | `1aaeb108fe91fc8ca1fe2bfe02511ac90bbd1fa5e84b4d098e2179e1ef421a7b` |
| Revision guide #53072, AMD-authored 15h archive copy | `1b16bceafff3f5d3e8870beeec3633d3c28c298ebbbdc8dcb0e598ad0e2f730c` |

Directly reviewed local authorities: the requested CLAUDE.md survey/trap-mining/I-14/
byte-oracle/no-human-time sections; ADR-030, ADR-032 and ADR-077; OT-123/124 in
`docs/OPEN-THREADS.md`; accelerator trait/service and Intel/PPGTT/execlist substrate;
VT-d modules; graphics arena and GPU DMA allocation gate. The RAG health check at
`127.0.0.1:8404/health` returned **connection refused** this session; discovery continued
with direct file reads and exact-symbol `rg`. No RAG infrastructure was modified.

Confidence: **high** in raw-source identity/IP mapping, firmware names and inspected license
text; **high** in the family IOMMU statement; **unproven on the laptop** for actual PCI
identity, BIOS/IVRS correctness, GPU DMA coverage, panel/ROM details and any accelerated
result. The next build's tests must resolve those facts rather than silently promote them
from family-level inference to hardware evidence.

<!-- Immutable raw-source references; local links resolve at the research base above. -->

[L-ids]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/include/drm/drm_pciids.h
[L-amdgpu]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/amdgpu/amdgpu_drv.c
[L-radeon]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/radeon/radeon_drv.c
[L-ip]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/amdgpu/cik.c
[L-kconfig]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/amdgpu/Kconfig
[L-cik]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/radeon/cik.c
[L-gfx]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/amdgpu/gfx_v7_0.c
[L-gmc]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/amdgpu/gmc_v7_0.c
[L-dce]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/amdgpu/dce_v8_0.c
[L-kv]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/radeon/kv_dpm.c
[L-atom]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/radeon/atom.c
[L-amd-atom]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/amdgpu/atom.c
[L-atom-tables]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/include/atombios.h
[L-atom-crtc]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/radeon/atombios_crtc.c
[L-radeon-sdma]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/radeon/cik_sdma.c
[L-sdma]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/amdgpu/cik_sdma.c
[L-uvd]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/amdgpu/amdgpu_uvd.c
[L-vce]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/amdgpu/amdgpu_vce.c
[L-radeon-uvd]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/radeon/radeon_uvd.c
[L-radeon-vce]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/radeon/radeon_vce.c
[L-gfx-reg]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/include/asic_reg/gca/gfx_7_2_d.h
[L-gfx-mask]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/include/asic_reg/gca/gfx_7_2_sh_mask.h
[L-gmc-reg]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/include/asic_reg/gmc/gmc_7_1_d.h
[L-oss-reg]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/include/asic_reg/oss/oss_2_0_d.h
[L-dce-reg]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/gpu/drm/amd/include/asic_reg/dce/dce_8_0_d.h
[L-iommu]: https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/drivers/iommu/amd/init.c
[L-old-amdgpu]: https://raw.githubusercontent.com/torvalds/linux/adc218676eef25575469234709c2d87185ca223a/drivers/gpu/drm/amd/amdgpu/amdgpu_drv.c
[PCI]: https://raw.githubusercontent.com/pciutils/pciids/1db1c0716e3622a2176e3c120538a22e01e3d366/pci.ids
[M-si]: https://raw.githubusercontent.com/chaotic-cx/mesa-mirror/b7dbc3f59d2eb8781c8866ed7c8a7e1c6bdf01bb/src/gallium/drivers/radeonsi/si_pipe.c
[M-license]: https://raw.githubusercontent.com/chaotic-cx/mesa-mirror/b7dbc3f59d2eb8781c8866ed7c8a7e1c6bdf01bb/docs/license.rst
[M-aco]: https://raw.githubusercontent.com/chaotic-cx/mesa-mirror/b7dbc3f59d2eb8781c8866ed7c8a7e1c6bdf01bb/src/amd/compiler/aco_interface.cpp
[M-radeon-ws]: https://raw.githubusercontent.com/chaotic-cx/mesa-mirror/b7dbc3f59d2eb8781c8866ed7c8a7e1c6bdf01bb/src/gallium/winsys/radeon/drm/radeon_drm_winsys.c
[M-amdgpu-ws]: https://raw.githubusercontent.com/chaotic-cx/mesa-mirror/b7dbc3f59d2eb8781c8866ed7c8a7e1c6bdf01bb/src/gallium/winsys/amdgpu/drm/amdgpu_winsys.c
[M-info]: https://raw.githubusercontent.com/chaotic-cx/mesa-mirror/b7dbc3f59d2eb8781c8866ed7c8a7e1c6bdf01bb/src/amd/common/ac_gpu_info.c
[M-pci]: https://raw.githubusercontent.com/chaotic-cx/mesa-mirror/b7dbc3f59d2eb8781c8866ed7c8a7e1c6bdf01bb/include/pci_ids/radeonsi_pci_ids.h
[M-radv]: https://docs.mesa3d.org/drivers/radv.html
[LLVM-cpus]: https://raw.githubusercontent.com/llvm/llvm-project/6848dd71890aaccc282832edd53a6091230d6bb3/llvm/lib/Target/AMDGPU/GCNProcessors.td
[LLVM-subtarget]: https://raw.githubusercontent.com/llvm/llvm-project/6848dd71890aaccc282832edd53a6091230d6bb3/llvm/lib/Target/AMDGPU/GCNSubtarget.cpp
[LLVM-license]: https://raw.githubusercontent.com/llvm/llvm-project/6848dd71890aaccc282832edd53a6091230d6bb3/LICENSE.TXT
[F-atom]: https://raw.githubusercontent.com/freebsd/drm-kmod/98be24dc99949e0c040e02def52d125e6ddad179/drivers/gpu/drm/radeon/atom.c
[F-radeon]: https://raw.githubusercontent.com/freebsd/drm-kmod/98be24dc99949e0c040e02def52d125e6ddad179/drivers/gpu/drm/radeon/radeon_drv.c
[F-gfx]: https://raw.githubusercontent.com/freebsd/drm-kmod/98be24dc99949e0c040e02def52d125e6ddad179/drivers/gpu/drm/amd/amdgpu/gfx_v7_0.c
[F-gpl]: https://raw.githubusercontent.com/freebsd/drm-kmod/98be24dc99949e0c040e02def52d125e6ddad179/linuxkpi/gplv2/include/linux/dma-buf.h
[F-readme]: https://raw.githubusercontent.com/freebsd/drm-kmod/98be24dc99949e0c040e02def52d125e6ddad179/README.md
[H-driver]: https://raw.githubusercontent.com/haiku/haiku/aa1a2e466a7cdba963e6fa29cc35819f5d2b44b0/src/add-ons/kernel/drivers/graphics/radeon_hd/driver.cpp
[H-atom]: https://raw.githubusercontent.com/haiku/haiku/aa1a2e466a7cdba963e6fa29cc35819f5d2b44b0/src/add-ons/accelerants/radeon_hd/atombios/atom.cpp
[R-cargo]: https://raw.githubusercontent.com/Rust-GPU/rust-gpu/e907ee281d65b3bc706ff57e287a3b1cb32c857f/Cargo.toml
[R-license]: https://raw.githubusercontent.com/Rust-GPU/rust-gpu/e907ee281d65b3bc706ff57e287a3b1cb32c857f/LICENSE-MIT
[R-readme]: https://raw.githubusercontent.com/Rust-GPU/rust-gpu/e907ee281d65b3bc706ff57e287a3b1cb32c857f/README.md
[A-cargo]: https://raw.githubusercontent.com/Flakebi/amdgpu-rs/64a90ea20acb14529f3aec8d0dcab299d0f7cda1/gpu-kernel/Cargo.toml
[A-license]: https://raw.githubusercontent.com/Flakebi/amdgpu-rs/64a90ea20acb14529f3aec8d0dcab299d0f7cda1/LICENSE-MIT
[A-readme]: https://raw.githubusercontent.com/Flakebi/amdgpu-rs/64a90ea20acb14529f3aec8d0dcab299d0f7cda1/README.md
[P-cargo]: https://raw.githubusercontent.com/yiesko/polaris-vbios/233cfb60a3417792f86f49d8ba245adc8106d703/Cargo.toml
[P-license]: https://raw.githubusercontent.com/yiesko/polaris-vbios/233cfb60a3417792f86f49d8ba245adc8106d703/LICENSE
[D-license]: https://raw.githubusercontent.com/redox-os/drivers/20ffe4d7f4a85b7cc1f59495d7e6e355fed4cb06/LICENSE
[C-graphics]: https://raw.githubusercontent.com/coreboot/coreboot/51c18cbf0afd441f5b6778acfc7ee7109ab00fbf/src/soc/amd/common/block/graphics/graphics.c
[C-old-gmc]: https://raw.githubusercontent.com/coreboot/coreboot/ab8edda14a622ab46bdfd01b877d75c7bd385a4d/src/vendorcode/amd/agesa/f16kb/Proc/GNB/Modules/GnbInitKB/GfxGmcInitKB.c
[C-old-info]: https://raw.githubusercontent.com/coreboot/coreboot/ab8edda14a622ab46bdfd01b877d75c7bd385a4d/src/vendorcode/amd/agesa/f16kb/Proc/GNB/Modules/GnbGfxIntTableV3/GfxIntegratedInfoTable.c
[L-tip]: https://github.com/torvalds/linux/commit/007722b8211f7b34fdf21b1e6a9c32497633ea29
[M-tip]: https://github.com/chaotic-cx/mesa-mirror/commit/b7dbc3f59d2eb8781c8866ed7c8a7e1c6bdf01bb
[LLVM-tip]: https://github.com/llvm/llvm-project/commit/6848dd71890aaccc282832edd53a6091230d6bb3
[F-tip]: https://github.com/freebsd/drm-kmod/commit/98be24dc99949e0c040e02def52d125e6ddad179
[H-tip]: https://github.com/haiku/haiku/commit/aa1a2e466a7cdba963e6fa29cc35819f5d2b44b0
[R-tip]: https://github.com/Rust-GPU/rust-gpu/commit/e907ee281d65b3bc706ff57e287a3b1cb32c857f
[A-tip]: https://github.com/Flakebi/amdgpu-rs/commit/64a90ea20acb14529f3aec8d0dcab299d0f7cda1
[P-tip]: https://github.com/yiesko/polaris-vbios/commit/233cfb60a3417792f86f49d8ba245adc8106d703
[D-tip]: https://github.com/redox-os/drivers/commit/20ffe4d7f4a85b7cc1f59495d7e6e355fed4cb06
[C-tip]: https://github.com/coreboot/coreboot/commit/51c18cbf0afd441f5b6778acfc7ee7109ab00fbf
[C-old-tip]: https://github.com/coreboot/coreboot/commit/ab8edda14a622ab46bdfd01b877d75c7bd385a4d
[FW-tip]: https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/linux-firmware/+/5ae5dd3d6a31683276d787cfb35e26fb18532ca9
[FW-whence]: https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/linux-firmware/+/5ae5dd3d6a31683276d787cfb35e26fb18532ca9/WHENCE
[FW-radeon-license]: https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/linux-firmware/+/5ae5dd3d6a31683276d787cfb35e26fb18532ca9/LICENSES/LICENSE.radeon
[FW-amdgpu-license]: https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/linux-firmware/+/5ae5dd3d6a31683276d787cfb35e26fb18532ca9/LICENSES/LICENSE.amdgpu
[AMD-isa]: https://docs.amd.com/api/khub/documents/YO8RUh~LIQ5Cx3M_Kq9qkg/content
[AMD-isa-mirror]: https://docs.alexrp.com/amdgcn/r1100.pdf
[AMD-cik-reg]: https://www.x.org/docs/AMD/old/CIK_3D_registers_v2.pdf
[AMD-si-guide]: https://www.x.org/docs/AMD/old/si_programming_guide_v2.pdf
[AMD-si-reg]: https://www.x.org/docs/AMD/old/SI_3D_registers.pdf
[AMD-si-isa]: https://www.x.org/docs/AMD/old/AMD_Southern_Islands_Instruction_Set_Architecture.pdf
[AMD-opencl-opt]: https://docs.amd.com/api/khub/documents/VeItSxvoJNzy28rl~JwEAQ/content
[AMD-opencl-user]: http://developer.amd.com/wordpress/media/2013/12/AMD_OpenCL_Programming_User_Guide2.pdf
[AMD-bkdg]: https://www.amd.com/content/dam/amd/en/documents/archived-tech-docs/programmer-references/52740_16h_Models_30h-3Fh_BKDG.pdf
[AMD-bkdg-mirror]: https://15h.org/images/6/61/52740_16h_Models_30h-3Fh_BKDG.pdf
[AMD-errata]: https://15h.org/images/a/aa/53072_Rev_Guide_16h_Models_30h-3Fh.pdf
[AMD-sog]: https://yurichev.com/mirrors/AMD/SOG_16h_52128_PUB_Rev1_1.pdf
[AMD-iommu]: https://www.amd.com/content/dam/amd/en/documents/processor-tech-docs/specifications/48882_IOMMU.pdf
[AMD-hda]: https://www.x.org/docs/AMD/old/AMD_HDA_verbs_v2.pdf
[ADR-030]: ADR-030-phase-6-accelerator-driver-class-substrate.md
[ADR-032]: ADR-032-phase-6-intel-gen9-gpu-compute-driver.md
[ADR-077]: ADR-077-gpu-p1-compute-service.md
[K-accel]: ../kernel/src/drivers/accel/mod.rs
[K-compute]: ../kernel/src/drivers/accel/gpu_compute.rs
[K-intel]: ../kernel/src/drivers/accel/accel_intel.rs
[K-arena]: ../kernel/src/drivers/graphics_arena.rs
[K-dma]: ../kernel/src/drivers/block/dma.rs
[AMD-product]: https://www.amd.com/en/support/downloads/drivers.html/processors/a-series/a8-series-apu-for-aios/a8-6410-with-radeon-r5-graphics.html
[QEMU-iommu]: https://www.qemu.org/docs/master/system/qemu-manpage.html
