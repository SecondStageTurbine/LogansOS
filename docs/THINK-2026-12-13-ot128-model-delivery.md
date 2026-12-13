<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-128, per-hardware model delivery: which model build goes to which machine

**Status:** design only, branch-only (`backup/ot128-model-delivery-think`). No code. **Revision 2** answers relay
831 (Jarvis, `Plans/RETURN-2026-12-13-ot128-model-delivery-think-jarvis.md`); see "Relay 831, answered" at the end.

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
   - its engine is available: `cpu` always; `gpu:<family>` only if **that family** passed its logit oracle on this
     machine. T0b's usable GPU memory is one aggregate number, which can't say which family passed. So D4 adds a
     per-GPU table to the machine record (family id, oracle passed, memory), and the filter reads the row for the
     build's family. Until that table exists, the selector offers no GPU build at all, whatever the aggregate says.
     That is today: no family has passed G6;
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

**"Ready" only by a measurement on this machine's facts** (relay 831 item 2):
- **Auto:** `propose` returns `ready` only with a measured speed. T0c stores that speed with the facts it was taken
  under, and discards it when they change. So the picker never selects, or labels as ready, a build without a
  measurement on the current facts.
- **The owner's pin is the one deliberate exception, and it isn't "ready".** T0a's `resolve` runs a pinned tier that
  is present and fits, without consulting a measurement (`tier-core` `resolve`, the `Choice::Pin` arm). That is by
  design: an owner may choose a slower model on purpose (§2.10 of the GPU THINK).
  - It never marks the build ready, and never feeds the auto path.
  - The machine page shows it as "your choice, not yet measured on this machine" until its first use measures it.
  - The measurement is the first-use decode timing, as for any build. It is shown, and stored with the facts.
  - A pin still passes every filter above: engine, memory, features, presence. Only the speed bar is waived, and only
    because the owner chose.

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
- **The publication rule** (relay 831 item 3):
  - **A build's final file is written once and never changed in place:** never truncated, appended to or rewritten.
  - **A new version is a new file.** NeoFS's rename never replaces an existing name (`fs/neofs/dir_ops_logic.rs`), so
    a newer build of the same id is published under its own name, `<build id>-<sequence>.neom`, where the sequence
    is the catalog's. Names are at most 47 bytes, which bounds a build id to 36 bytes.
  - **The switch is one kernel write:** the admitted pin set's entry for the build id moves from the old file name and
    BLAKE3 to the new ones (§4). A load resolves the build id through that entry, so it sees the whole old file or the
    whole new one, never a mix.
  - **Open handles keep their generation.** A model loaded from the old file keeps it; NeoFS gives every rewrite a
    new generation, and the load's `recheck` refuses bytes that changed under it. The old file is removed only after
    the swap, and only once nothing holds it.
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
3. **A build file is admitted once, in one pass over one generation** (relay 831 item 4):
   1. Userland has finished writing the staged file and asks the kernel to admit it as a named artifact of the admitted
      catalog.
   2. The kernel opens the staged file and records its NeoFS generation.
   3. It reads every byte once, computing **SHA-512 and BLAKE3 in the same pass** over the same buffers, and counting
      the bytes.
   4. It checks the generation is still the one recorded (as `neofs_model::recheck` does), then:
      - the byte count equals the artifact's signed **length**;
      - the SHA-512 equals its signed digest.
      Any mismatch admits nothing.
   5. **Publication, then binding:** it renames the staged file to its final name (§3). The rename moves the inode, so
      the bytes and generation are the ones just hashed. Then, in one write to the kernel-private store, it records
      `build id → (file name, length, BLAKE3, catalog sequence)`.
   - **Where the binding lives:** in the kernel-private store beside the trust record (rung 2b.1a), written with the
     same two-copy, checksummed, generation-numbered discipline as `NEOTRUST1`. It never lives beside the build on
     the model volume, which userland can write.
   - **Why a later load can't use other bytes:**
     - Every load hashes the generation it reads and compares it with the bound BLAKE3 (today's `check`), and
       `recheck` refuses a generation that changed during the read.
     - Bytes changed on disk after admission are therefore never loaded: the load fails closed, and the build is
       shown as damaged.
     - The binding itself is in kernel-private storage that userland can't write.
     - That two-hash, one-pass binding is the whole link between the signed SHA-512 and the BLAKE3 the loader checks.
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

Read at raw source by shallow `git clone` on 2026-12-13. Each "last commit" is the repository's HEAD that day, with
its committer date in UTC (revision 1 gave two dates in the committers' own time zones; relay 831 item 6).

| Project | What it does | Fit for us | Take | Licence | Last commit |
|---|---|---|---|---|---|
| Canonical `inference-snaps` (docs and catalogue; `docs/explanations/engine-auto-selection.md`, `docs/reference/engine-manifest.md`, `model-manifest.md`) | One snap per model, holding several **engines** (runtime plus weights per hardware class). At install, `lscompute` lists the compute devices; engines whose `devices` (`allof`/`anyof`: CPU arch and ids, PCI vendor and device, GPU, NPU) aren't satisfied are filtered out; the rest are ranked, more specific matches scoring higher, discrete GPU preferred. Each model has a `model.yaml`: format (`GGUF`, `OpenVINO_IR`, …), quantization, `disk-size`, `required-memory` (compared with VRAM for a non-unified GPU), capabilities. | The closest design to ours. It selects by hardware match only, with no speed measurement, and installs whatever fits. | The design: requirements as hard filters, a specificity score, a model manifest with disk and memory needs, VRAM checked separately from RAM. | Docs: CC-BY-SA-3.0 (`docs/LICENSE`); the repository has no top-level licence | `a87dcc7`, 2026-12-12 21:20 UTC |
| Canonical `inference-snaps-cli` (the shared CLI) and `deepseek-r1-snap` (an example snap: `engines/*/engine.yaml`, `models/*/model.yaml`) | The CLI implements selection and serving; the snap holds the engine and model manifests and its components | GPL-3.0: read for the principle only, never copied | Nothing beyond the design above | GPL-3.0 | CLI `c13d9f0`, 2026-10-29 20:59 UTC; snap `42e450c`, 2026-12-11 02:11 UTC |
| Canonical `lscompute` | Lists CPUs, GPUs and NPUs with their ids for the selector | GPL-3.0; we already have our own measurements (T0b) | Nothing | GPL-3.0 | `478e6f8`, 2026-12-11 20:45 UTC |
| ollama (`manifest/manifest.go`, `manifest/layer.go`) | Content-addressed blobs (`sha256-<hex>` files, digest checked on write). A manifest (Docker distribution v2 media type) lists config and layers. A **manifest list** (`application/vnd.ollama.manifest.list.v2+json`) holds child manifests per runner (`mlx`, `ggml`, `llamacpp`) and format (`gguf`, `safetensors`), and the client picks the child for its runner (`ErrNoCompatibleManifest` if none). | Selection is by runner, not by measured hardware. Integrity is a hash with no signature; the registry is trusted over TLS. | The design: content-addressed files named by digest, and one name resolving to a per-runner child. Our build id plays the child's part. | MIT | `0befa6e`, 2026-12-13 03:44 UTC |
| ggml / llama.cpp: GGUF (`docs/gguf.md` in ggml) and the CPU backend score (`src/ggml-backend-reg.cpp`, `src/ggml-cpu/arch/x86/cpu-feats.cpp`) | GGUF is self-describing (`general.architecture`, `general.file_type`, `general.quantization_version`, `general.alignment`), with no hardware targeting and no integrity field in the file. With dynamic backends, each CPU variant exports a score: 0 if a required feature (FMA, F16C, SSE4.2, BMI2, AVX, AVX2, …) is missing, otherwise a sum of feature bits. The highest score loads. | We import GGUF into `.neom` (`neomc`), so its metadata feeds our catalog fields. The score is the same filter-then-rank shape, for code rather than weights. | The design: required features give zero, and the best score wins. Its lesson for us: ship one weights file and choose the *code* by CPU features, which our kernels already do. | MIT (both) | ggml `4b32604`, 2026-12-04 06:47 UTC; llama.cpp `6790357`, 2026-12-13 02:39 UTC |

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

## 7. Comparison with Ubuntu's inference snaps (relay 831 item 7)

**What this compares:** only what the inference-snaps README and docs (§5) say. Canonical's wider roadmap posts
weren't read at raw source.

**What it is not:** a claim that we match Ubuntu. Revision 1 said "Holds" where we have only part of a feature; each
row now says what we have and what is missing.

| Ubuntu (as its docs state) | Ours | Gap |
|---|---|---|
| One command installs a model, with the engine chosen for the hardware | The tier picker proposes, the owner accepts, and the build is delivered: a proposal plus an owner's choice, not one command | T0c (in review) and rungs D0 to D3 (this design); none is built |
| Several engines per model (CPU, GPU, NPU) | An engine class per build (§1) | Only CPU exists. GPU waits for G6 and the per-family table (§2). NPU is not planned (§2.5 of the GPU THINK). |
| Offline once installed | Inference never uses the network; only fetching does | None for inference. Fetching (D3) doesn't exist yet. |
| Runs inside Ubuntu's security sandbox | **Nothing equivalent.** Our pins and admission decide which bytes load; they don't confine inference. The model runs in the kernel's model object with the loading principal's ownership (Phase 7 BUILD-3), which is not an isolation boundary for the inference code. | **A named gap.** An isolation boundary for inference has to be designed and demonstrated before any row can claim it. |
| A local, standard API for applications | Arthur's own interface; no programmatic API | **A named gap,** separate from delivery |
| `status`: engine, model, endpoint | Settings' machine page: tier, build, measured speed, engine (T0c) | No endpoint, since there is no API |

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

## Relay 831, answered (revision 2)

| Item | Verdict | What changed |
|---|---|---|
| 1, one build per model and quantization | PASS | No change. |
| 2, selection | FAIL | §2: "ready" only with a measured speed on the current facts. The owner's pin is the one stated exception: it runs a present, fitting build without the speed bar, is never labelled ready, and is measured on first use. GPU builds filter on a per-family table D4 adds; until it exists, no GPU build is offered. |
| 3, storage | PASS | §3: the publication rule. The final file is never changed in place. A new version is a new file, `<build id>-<sequence>.neom`, because NeoFS rename never replaces. The switch is one kernel write of the pin-set entry. Open handles keep their generation. |
| 4, verification | FAIL | §4 step 3: one pass over one recorded generation computes SHA-512 and BLAKE3 together and counts the bytes. The generation is rechecked, and the signed length and SHA-512 are compared. The file is renamed, and the binding (name, length, BLAKE3, sequence) is written to the kernel-private store beside the trust record, never beside the build. Why later loads can't use other bytes is stated. |
| 5, GPU dependency | PASS | No change. |
| 6, licences and dates | PASS | §5: every last-commit date in UTC. |
| 7, comparison with Ubuntu | FAIL | §7 rewritten as a comparison with each row's gap. "Runs sandboxed" is now a named gap: integrity isn't isolation. The local API stays a named gap. |
| 8, rungs and decisions | PASS | No change; D2 now carries the length check and the publication rule. |
