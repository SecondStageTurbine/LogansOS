<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: OT-128 T0, the tier picker (B-12)

**Status:** the design for T0 (`docs/THINK-2026-12-04-arthur-on-the-gpu.md` §2.10, §6), and its first sub-rung,
T0a. Branch `claude/ot128-t0-tier-picker`.

## What T0 does

Arthur always keeps Q (today's 0.5B Q8_0) for wake and quick replies. T0 adds the largest **working** model the
machine runs at 10 tokens/s or better, with memory left over (THINK §2.10):
- the OS proposes a tier;
- the owner sees it, with its measured speed and its size, and can pick up or down;
- the choice is a recorded setting that Arthur never changes silently;
- a boot that finds different hardware proposes again.

The first form chooses between Q and **one** larger file.

## Who does what

| Piece | Where | Sub-rung |
|---|---|---|
| The rule: propose a tier, settle it against the owner's choice | `userland/tier-core`, pure `no_std`, host KAT | **T0a** (this branch) |
| The measurements: RAM, free memory, CPU features, cores, bandwidth, usable GPUs | a kernel record behind a new syscall, with a byte oracle | **T0b** (this branch) |
| Free space on the model volume | a NeoFS query (today only a test-only path reads the free map) | T0b2 |
| The owner's choice and the machine's fingerprint | two `settings-core` keys behind a feature | T0c |
| Applying it: Q stays kernel-preloaded as today; userland loads the larger file through `SYS_MODEL_LOAD`, after the measurement confirms it | `neo-init` / Arthur | T0c |
| Showing it: proposed tier, measured speed, size; pick up or down | Settings and setup | T0c |
| A bandwidth probe in the product kernel (C0's is measurement-only) | `par_matmul` (full-alone) | T0d, when a T3+ tier needs it |

The kernel only measures. Every decision is userland's (THINK §2.10, "Who decides").

## The rule (T0a)

All integer, no clock, no I/O. The same inputs always give the same output, and that is the oracle.

**Inputs:**
- `Machine`: total RAM, the model budget (what the kernel lets models use), CPU features (AVX2, AVX-VNNI,
  AVX-512 VNNI, AMX-INT8), online cores, bandwidth (0 = not measured), usable GPU memory (0 = no GPU whose driver
  passed its logit oracle on this machine, which today is every machine), free space on the model volume.
- `Candidate`, one per model file in the pinned manifest: its tier, file size, resident size (weights plus the KV
  budget it will run with), the CPU features it needs, and whether the file is on the volume.
- The larger candidate's measured decode speed, in ms per token, once it has been measured.

**`propose`** checks the larger candidate in this order. The first failure decides, and the proposal says which:

| # | Check | Proposal if it fails |
|---|---|---|
| 1 | there is a larger candidate | Q, `no_larger` |
| 2 | the machine has every CPU feature it needs | Q, `missing_feature` |
| 3 | Q's resident size + its resident size + the headroom fit the model budget | Q, `no_memory` |
| 4 | the file is on the volume | the larger tier, **`needs_file`**, with its size; or Q, `no_space`, if the volume can't hold it |
| 5 | its speed has been measured | the larger tier, **`needs_measurement`** |
| 6 | the measured speed is at most 100 ms per token | Q, `too_slow`, with the speed |
| — | all pass | the larger tier, **`ready`**, with the speed |

**Headroom** is max(2 GiB, RAM / 8), so both models fit with room left over. The THINK says "with room left over"
without a number; this is my choice, recorded here and named in the code.

**The owner's choice** is `auto`, or a pinned tier. **`resolve`** settles it with the proposal and the stored
fingerprint, and says what runs this boot and whether to show the owner the proposal:
- **`auto`:** run the proposal if it is `ready`, else Q.
- **A pinned tier:** run it if its candidate is runnable (on the volume, fits, has its features). An owner may pick a
  slower tier on purpose, so the speed bar doesn't apply. If it isn't runnable, run Q, keep the setting, and say why.
  A pin on Q is always runnable.
- **Show the owner** when the fingerprint is new (first boot) or changed, or when a pinned tier can't run. Nothing
  changes the setting except the owner.

**The fingerprint** covers the facts that don't move between boots of the same machine: RAM in whole GiB, the CPU
feature bits, the core count, usable GPU memory in whole GiB. It leaves out free memory, free space and bandwidth,
which vary from boot to boot. It is FNV-1a over a fixed byte layout, never 0 (0 means "no fingerprint stored").

## T0b, as built

`SYS_MACHINE_REPORT` (`0x56`, feature `machine-report`) writes a 40-byte record, version 1. The layout table is in
`kernel/src/machine_report_logic.rs`; `tools/machine-report-logic-tests` checks it against hand-laid bytes. Its
fields come from:
- **CPU features usable now:** CPUID leaves 1, 7.0 and 7.1, AND'd with XCR0, so a feature whose register state the
  kernel hasn't enabled doesn't count. Today that rules out AVX-512 and AMX on every machine. The host KAT checks the
  bit positions against the SDM, including QEMU `-cpu max`'s logged registers.
- **Usable RAM:** the sum of Limine's usable memory-map entries. The frame allocator manages only the largest usable
  region (plus admitted boot-module zones), so this is the machine's figure, not the allocator's.
- **Free now:** free pages in every frame-allocator zone, read when the call is made.
- **CPUs up:** the caller and every reported CPU whose `tlb_shootdown_ready` bit is set, read once per call. An AP
  bring-up rejected isn't counted (Limine's reported count would include it). The bit can lag bring-up and quiesce
  withdraws it for a while, so the count is a snapshot, at least 1 and never more than reported; the scenario checks
  that range, not a recount. (Changed before review: the first cut used `reported_cpu_count`, the gap OT-128 C0's
  relay 749 found.)
- **Bandwidth and usable GPU memory:** 0 (T0d and G6 fill them).

The rule's **model budget** is then userland's to work out: free now, plus what the already-loaded Q holds. The
kernel reports facts and doesn't fold Q in.

The QEMU scenario `machine_report` runs on `-cpu max`. It checks:
- AVX2 is reported;
- free memory drops while a block is allocated, so the figure is measured live;
- the CPU count matches;
- no undefined feature bit is set;
- the syscall refuses a wrong length and a kernel address with nothing written.

The bad-user-buffer legs of the copy-out belong to `Pmap::write_user_bytes`, which `boot_time` already checks. This
syscall uses the same function.

**The number.** `0x56` was the next free number on `main` when this was written (2026-12-07). Another in-flight
branch could take it first. If one does, renumber at the rebase.

## Kill-switch

T0a is a crate nothing calls, so the product image is unchanged by construction. T0b and T0c each add a default-off
feature (`machine-report`, `tier-picker`). With `tier-picker` off, the boot model is today's fixed choice, and the
product build check proves the image unchanged (THINK §6, T0 row).

## Prior-art survey (the unfamiliar-feature rule)

| Project | What it does | Fit for us | Take | Licence | Last commit (checked 2026-12-07) |
|---|---|---|---|---|---|
| llama.cpp `common/fit.cpp` (`common_fit_params`) | Fits one given model's layers and context into free device memory, with a margin per device; can count a second model sharing the devices (a draft model) | C++; it assumes the model is already chosen and fits it, where we choose among files | The design: a margin per device, and counting the second model's memory together with the first (our Q plus the larger file) | MIT | `56354d9`, 2026-12-06, active |
| Ollama `server/sched.go` (`bestSingleGPUFit`, the GPU overhead setting) | Places a requested model on the GPU(s) with predicted VRAM plus an overhead allowance | Go; it places a model the user named, and it doesn't measure speed | The design: a fixed overhead allowance on top of predicted memory | MIT | `5823000`, 2026-12-04, active |

Neither picks a model **tier** for the machine, and neither confirms a choice with a timing measurement. We borrow no
code: the rule is a few comparisons. Both repositories were read by shallow `git clone`.

## Review

T0a is contained userland code with no kernel, no syscall and no SMP: GPT-6-Luna, high. T0b adds a syscall and a
byte layout, so it gets a byte oracle and the AAG. T0c touches the settings record (a byte layout), so it gets a
byte oracle too.
