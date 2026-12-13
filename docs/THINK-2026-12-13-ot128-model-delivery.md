<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-128, per-hardware model delivery: which model build goes to which machine

**Status:** design only, branch-only (`backup/ot128-model-delivery-think`). Written while relay 823 (the T0c
hardware-facts THINK) is out. No code.

**Why now.** J.c. (2026-12-13, through the PM): match the feature set Canonical announced for Ubuntu's AI plan, on our
own kernel. One gap is per-hardware model delivery. Ubuntu's inference snaps install the model build that fits the
machine. We pin one model for every machine.

**What it builds on:**
- the tier picker, T0a (`userland/tier-core`) and T0b (`SYS_MACHINE_REPORT`), on `claude/ot128-t0-tier-picker`;
- T0c's stored hardware facts: `docs/THINK-2026-12-07-ot128-t0c-hardware-facts.md` on `backup/ot128-t0c-think`
  (`9246d0d8c`), under review as relay 823;
- `docs/THINK-2026-12-04-arthur-on-the-gpu.md` §2.10 ("How a larger model reaches a machine with room for it") and
  §6 (the rungs);
- OT-129:
  - rung 2a, the signed release manifest (`userland/signed-manifest-core/src/release.rs` at `c5edbbf3b`);
  - rung 2b.1, the `NEOTRUST1` trust record (`docs/THINK-2026-12-07-ot129-2b1-trust-record.md` at `faf67bdd7`);
- today's model pins (`kernel/src/boot_model_logic.rs`, `kernel/src/neofs_model.rs`).

## 0. In one breath

- **A model build** is one weights file: a model, at one quantization, in one byte layout. The layout is chosen for
  an engine class (CPU, or a GPU family with a driver that passed its logit oracle).
- **It isn't** a copy per CPU feature level. One CPU build serves scalar, AVX2 and AVX-VNNI machines, because our
  kernels pick their instructions at run time over the same bytes (C1 is byte-identical by construction).
- **Which build a machine gets** is the tier picker's choice (T0) narrowed by one more filter, the engine. The
  facts it uses are the ones T0c freezes and stores.
- **Builds are named and hashed in a signed catalog:** OT-129 rung 2a's release manifest already has a `Model`
  artifact kind. Builds are stored on the model volume under their names, and refused at load unless their hash
  matches what the catalog admitted.
- **Before any GPU build can be delivered,** the G rungs must reach G6: a driver that passes its logit oracle on this
  machine. Until then, every machine gets CPU builds, and the design has a slot for GPU builds that nothing fills.

## 1. What a "model build" is

| Part | What it is | Where it is recorded |
|---|---|---|
| Model | The weights' source (repo, commit, file), the architecture and its licence | The build's catalog entry |
| Quantization | Q8_0, Q4_K_M and so on: decides size and quality | The `.neom` header, and the catalog |
| Layout | How the tensors are laid out for an engine. Today one layout, `.neom` v3 for the CPU engine. A GPU engine may need its own (tiled or repacked blocks) if G6 shows the CPU layout is slow on it. | The `.neom` header, and the catalog |
| Engine class | `cpu` (any x86-64 CPU), or `gpu:<family>` once a family has a passing driver | The catalog |
| Requirements | CPU features the build *needs*: none for a CPU build, since the kernels fall back. Resident memory (weights plus the KV budget it runs with), disk size, and for a GPU build the GPU memory | The catalog. These are T0a's `Candidate` fields. |
| Identity | A build id: `<model>-<size>-<quant>-<layout>`, e.g. `qwen2.5-7b-q8_0-cpu` | The catalog's artifact name |
| Integrity | The file's SHA-512 (the release manifest's digest) and BLAKE3 (NeoFS's content hash, today's pin) | The signed catalog (SHA-512), and the kernel's admitted pin set (BLAKE3) |

**Why not one build per CPU feature level, as Ubuntu does per accelerator.**
- Ubuntu's snaps ship different files per engine because the runtimes differ: OpenVINO IR for Intel GPUs and NPUs,
  GGUF for llama.cpp, and so on (§5).
- Our CPU paths read the same Q8_0 bytes whatever the instruction set. C1's AVX-VNNI matvec is byte-identical to the
  AVX2 and scalar paths, so a second CPU file would be the same weights twice.
- **A separate build exists only where the bytes must differ:**
  - a smaller quantization, for memory;
  - a GPU layout, if G6 needs one.
  This keeps the catalog small and the download to one file per machine.

## 2. How the stored facts select a build

T0a already chooses a **tier** from candidates, and T0c freezes the facts it decides on. Build selection is one more
filter in front of T0a's `propose`, plus a ranking among the builds that pass.

1. **Filter** each catalog build against the frozen facts:
   - its engine is available: `cpu` always; `gpu:<family>` only if usable GPU memory is non-zero, meaning a driver
     of that family passed its logit oracle on this machine;
   - its resident size fits T0a's memory check (Q plus the build plus the headroom), against GPU memory for a GPU
     build without unified memory;
   - its required CPU features are a subset of the frozen feature set;
   - it fits on the model volume (T0b2, the free-space query), or is already there.
2. **Rank** the builds of each tier that passed:
   - a measured build ranks by its measured ms/token;
   - an unmeasured one ranks by engine preference, a GPU build ahead of a CPU build of the same tier, as a
     proposal only. A GPU build isn't assumed faster: T0c's rule holds, and nothing is `ready` until it is measured
     on this machine.
3. **Hand T0a the best build of each tier as that tier's `Candidate`.** T0a's `propose` and `resolve` run unchanged:
   the larger tier, its speed bar, the owner's pin, and never a silent change.

**This is the same filter-then-rank shape Ubuntu's engine auto-selection and ggml's CPU-backend scoring use (§5):**
a hard requirement that fails removes a candidate, and a score orders the rest. What we add is the measured speed as
the final word.

## 3. Where builds live on the volume

```
/neofs/models/
    catalog/<sequence>.neosig      the signed release manifest each catalog came from (kept: the current, the previous)
    <build id>.neom                 a build, under the artifact name the catalog gives it
    .staging/<build id>.part        a download or copy in progress, never loadable
```

- **One installed build per tier** plus Q, as T0's NOTE says. Replacing a build keeps the old one until the new one
  has passed its checks and run (ADR-049's swap), then offers its space back. Nothing is deleted without the owner
  seeing the size.
- **`.staging` is outside the pin set** (§4), so a partial file can't be loaded even if a bug renames it early.
- **Today's paths keep working.** `/boot/models/` (boot modules) and today's pinned NeoFS names stay as they are.
  Q keeps its compiled-in pin, so the first boot and the offline case never depend on a catalog.

## 4. Verified before load: the OT-129 chain

**Today:**
- `SYS_MODEL_LOAD` holds a NeoFS model to a compiled-in BLAKE3 pin (`neofs_model::pin_for` and `check`). A file whose
  verified content hash doesn't match is refused, and the bytes read are the generation that passed (`recheck`).
- A new model therefore needs a new kernel.

**With delivery, the pin set grows from a signed catalog:**
1. **The catalog is a release manifest** (rung 2a, `NEOSIG1`, Ed25519 and ML-DSA-87, both required). It carries one
   `Model` artifact per build: kind, name (the build id), length and SHA-512. Its `sequence` and `policy_epoch` come
   under the trust record's rules (rung 2b.1, `NEOTRUST1`): no rollback to an older catalog, and no lowering of the
   policy floor.
2. **Admission is the kernel's.** The record is kernel-private (2b.1a), and signed admission is rung 2b's job. The
   kernel verifies the catalog's signatures against the root in the trust record, and checks its sequence against
   the record. Only then does it admit the model artifacts into a pin set, which survives reboots beside the
   record.
3. **A build file is admitted once.**
   - When it is written (download, USB or installer media), the kernel hashes it: SHA-512 for the catalog, and
     BLAKE3, which NeoFS computes anyway.
   - Only if the SHA-512 matches the catalog's artifact does it record the pair, `name → BLAKE3`, in the admitted pin
     set. This binds the two hashes over the same bytes once, so every later load is today's BLAKE3 check, unchanged.
4. **Load stays fail-closed.** `pin_for` consults the compiled-in pins, then the admitted ones. A name in neither is
   refused, as it is today.

**Gating.** Delivery of any build beyond the image's own waits for rung 2b's signed admission. Until then the only
models are compiled-in pins, which is today. No unsigned path is added in between: a "temporary" unsigned catalog is
exactly the downgrade OT-129's decision 2 forbids.

**What userland does:**
- shows the size and asks the owner first;
- fetches the bytes into `.staging` through the fetch broker, or copies them from media;
- asks the kernel to admit them.

It never decides a hash is good. Inference never uses the network; only fetching does.

## 5. Prior art

Read at raw source by shallow `git clone` on 2026-12-13. Each "last commit" is the repository's HEAD that day.

| Project | What it does | Fit for us | Take | Licence | Last commit |
|---|---|---|---|---|---|
| Canonical `inference-snaps` (docs and catalogue; `docs/explanations/engine-auto-selection.md`, `docs/reference/engine-manifest.md`, `model-manifest.md`) | One snap per model, holding several **engines** (runtime plus weights per hardware class). At install, `lscompute` lists the compute devices; engines whose `devices` (`allof`/`anyof`: CPU arch and ids, PCI vendor and device, GPU, NPU) aren't satisfied are filtered out; the rest are ranked, more specific matches scoring higher, discrete GPU preferred. Each model has a `model.yaml`: format (`GGUF`, `OpenVINO_IR`, …), quantization, `disk-size`, `required-memory` (compared with VRAM for a non-unified GPU), capabilities. | The closest design to ours. It selects by hardware match only, with no speed measurement, and installs whatever fits. | The design: requirements as hard filters, a specificity score, a model manifest with disk and memory needs, VRAM checked separately from RAM. | Docs: CC-BY-SA-3.0 (`docs/LICENSE`); the repository has no top-level licence | `a87dcc7`, 2026-12-12 |
| Canonical `inference-snaps-cli` (the shared CLI) and `deepseek-r1-snap` (an example snap: `engines/*/engine.yaml`, `models/*/model.yaml`) | The CLI implements selection and serving; the snap holds the engine and model manifests and its components | GPL-3.0: read for the principle only, never copied | Nothing beyond the design above | GPL-3.0 | CLI `c13d9f0`, 2026-10-29; snap `42e450c`, 2026-12-11 |
| Canonical `lscompute` | Lists CPUs, GPUs and NPUs with their ids for the selector | GPL-3.0; we already have our own measurements (T0b) | Nothing | GPL-3.0 | `478e6f8`, 2026-12-11 |
| ollama (`manifest/manifest.go`, `manifest/layer.go`) | Content-addressed blobs (`sha256-<hex>` files, digest checked on write). A manifest (Docker distribution v2 media type) lists config and layers. A **manifest list** (`application/vnd.ollama.manifest.list.v2+json`) holds child manifests per runner (`mlx`, `ggml`, `llamacpp`) and format (`gguf`, `safetensors`), and the client picks the child for its runner (`ErrNoCompatibleManifest` if none). | Selection is by runner, not by measured hardware. Integrity is a hash with no signature; the registry is trusted over TLS. | The design: content-addressed files named by digest, and one name resolving to a per-runner child. Our build id plays the child's part. | MIT | `0befa6e`, 2026-12-12 |
| ggml / llama.cpp: GGUF (`docs/gguf.md` in ggml) and the CPU backend score (`src/ggml-backend-reg.cpp`, `src/ggml-cpu/arch/x86/cpu-feats.cpp`) | GGUF is self-describing (`general.architecture`, `general.file_type`, `general.quantization_version`, `general.alignment`), with no hardware targeting and no integrity field in the file. With dynamic backends, each CPU variant exports a score: 0 if a required feature (FMA, F16C, SSE4.2, BMI2, AVX, AVX2, …) is missing, otherwise a sum of feature bits. The highest score loads. | We import GGUF into `.neom` (`neomc`), so its metadata feeds our catalog fields. The score is the same filter-then-rank shape, for code rather than weights. | The design: required features give zero, and the best score wins. Its lesson for us: ship one weights file and choose the *code* by CPU features, which our kernels already do. | MIT (both) | ggml `4b32604`, 2026-12-04; llama.cpp `6790357`, 2026-12-12 |

- **We borrow no code.** The selection is a few comparisons over T0b's facts and the catalog.
- **The GPL-3.0 projects** (the inference-snaps CLI, the example snap, lscompute) were read for their principle only.
- **The snap store's own signing** (snapd assertions) wasn't read for this THINK, so nothing here relies on how it
  works. Our signing is OT-129's.

## 6. What GPU inference on real hardware must exist first

A GPU build is delivered only to a machine where all of the following hold:
1. **A driver for that GPU family passed its logit oracle on this machine** (THINK 2026-12-04 §4, rung G6). That is
   what makes T0b's usable GPU memory non-zero, and T0b reports 0 everywhere today.
2. **Its rungs before G6 are merged and proven on the hardware:**
   - G2, the VT-d graphics domain;
   - G3, GuC firmware load;
   - G4, the command transport;
   - G5, memory and fences, and one integer kernel byte-exact against the CPU.
   For the Zenbook's Xe3 that is the G ladder, which today is at G1 (config-space identify, cleared). For the
   Lenovo's Radeon it is the separate GCN route (§2.4 of that THINK).
3. **A GPU layout decision.** G6 measures whether the CPU `.neom` layout runs well on that engine. If it does, the
   GPU build is the CPU build, and only the engine class differs. If not, `neomc` gets a layout option, and the
   build gets its own id and hash.
4. **T0c's measured speed on the GPU engine.** A GPU build becomes `ready` only by measurement, like any other.

Until then the catalog's GPU slots are empty, and the selector's GPU branch is tested only on host KATs with a
synthetic machine.

## 7. Mapping to Ubuntu's AI feature set

What Canonical's materials describe, and where each lands here. This is from the inference-snaps README and docs
above. Canonical's wider roadmap posts weren't read at raw source, so this table covers only what those docs show.

| Ubuntu | Ours | State |
|---|---|---|
| Install a model with one command, matched to the hardware | The tier picker proposes, the owner accepts, the build is delivered (this THINK) | T0a and T0b cleared; T0c in review; delivery is this design |
| Several engines per model (CPU, GPU, NPU) | Engine class per build (§1) | CPU now; GPU after G6; NPU not planned (§2.5 of the GPU THINK) |
| Offline once installed | Inference never uses the network; only fetching does | Holds today |
| Runs sandboxed | The model runs in our kernel's model object, loaded only from pinned or admitted files | Holds for pinned files today; admission is rung 2b |
| A local API for applications | Arthur's own interface; a programmatic API isn't designed | Not covered here: a separate gap |
| `status` (engine, model, endpoint) | Settings' machine page: tier, build, measured speed, engine | T0c |

## 8. Rungs this implies

| Rung | What | Depends on | Oracle |
|---|---|---|---|
| D0 | The catalog's model fields: what a `Model` artifact's name encodes, plus a small companion record (resident size, engine class, required features, tier). The record is signed in the same manifest, or the manifest gains fields; the PM chooses, with rung 2a's owner. | Rung 2a | Byte oracle (hand-laid) |
| D1 | The selector: filter and rank over T0c's facts, feeding T0a (`tier-core`, host-only) | T0a, T0c | Host KATs: every filter, the ranking, the GPU branch on a synthetic machine |
| D2 | Kernel admission of model artifacts into a persisted pin set; `pin_for` consults it | Rung 2b (signed admission, the kernel-private store) | QEMU: an admitted build loads; a tampered byte, an unadmitted name, a rolled-back catalog and a `.staging` path are each refused |
| D3 | Fetching into `.staging` through the fetch broker, and copying from media, with the size shown first | D2, the fetch broker's TLS (OT-111) | QEMU with a local fixture server; no live internet in the gate (hermeticity) |
| D4 | GPU builds | G6 on that family | The logit oracle, then the measured speed |

## 9. Decisions, with recommendations

| # | Decision | Recommendation | Why |
|---|---|---|---|
| 1 | Builds per CPU feature level | No: one CPU build per model and quantization; code chosen at run time | Our kernels are byte-identical across instruction sets; a second file is waste |
| 2 | Who verifies a build | The kernel, at admission (SHA-512 against the signed catalog), binding the BLAKE3 used at every load | Userland never decides a hash is good; load stays today's check |
| 3 | Delivery before signed admission | No unsigned path; compiled-in pins only until rung 2b | An unsigned interim is the downgrade OT-129 forbids |
| 4 | GPU builds | Designed now, delivered after G6, by measurement only | No assumption that a GPU is faster |
| 5 | Storage | `/neofs/models/<build id>.neom`, staging outside the pin set, one build per tier plus Q | Simple, recoverable, nothing half-written is loadable |

None of these relaxes an invariant, spends money or publishes anything, so all fall under the PM's standing
authority to take the recommendation. One possible exception is the choice of model weights a catalog carries: the
model licence rule (Apache-2.0 or MIT, per Seat L's survey) is already decided and is unchanged here.
