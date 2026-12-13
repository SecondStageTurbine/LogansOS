<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-126: speech in and out for Arthur (prior-art survey and first slices)

**The question.** Audio capture now delivers 16 kHz mono speech to a process (`libneo::Capture16k`, R3/R3B). What
turns that into text for Arthur, and what turns Arthur's reply back into sound? This THINK surveys the four
speech-to-text (STT) and three text-to-speech (TTS) projects the PM named, records licence, last commit, model size
and what each needs from the OS, and proposes how speech runs on our kernel and which slices come first.

**What came before.** Relay 443's research (`docs/RESEARCH-2026-12-04-arthur-voice-FINDINGS.md`) already chose,
provisionally, English **Moonshine Tiny Streaming** for recognition, **Whisper `tiny.en`** as the reference, and an
audition of **Kokoro `bm_george` / `bm_fable`** for Arthur's voice, and it listed the operations our executor lacks.
This THINK does not reopen those choices. It adds what has changed since: there is now a real input (section 1),
the four STT candidates and three TTS candidates re-pinned today with their OS needs read from their build files
(sections 2 and 3), the runtime question answered against what userland can now run (section 4), and the first
build slices (section 5).

**Decisions that stay J.c.'s.** The voice itself (George or Fable, after an audition) and any exception to the
GPL rule for a phonemizer. Nothing here makes either choice. (r2, after relay 833: section 3 now finds a clean
phonemizer combination, so no GPL exception is needed for it.)

**Revision 2 (relay 833, Chad).** Commit dates are now UTC (two had been recorded in the committer's local time,
a day off); archived status and the Vosk model's size are filled in; section 3 is rewritten around per-asset
licences; section 4 counts the operations each candidate graph needs that our executor lacks; section 5 gives
each slice its oracle contract; section 4 states the speech process's network authority.

## 1. The input: what the capture client gives a recognizer

- `Capture16k::open(cap)` opens a 48 kHz stereo S16LE capture stream (480-frame periods, 4 periods) and
  `read(&mut [i16])` returns **16 kHz mono S16** samples through the polyphase decimator (`audio_resample`): worst
  passband ripple 0.0022 dB, measured.
- An overrun is reported once as `Err(-EPIPE)` (the ALSA convention), the decimator is reset, and the caller
  restarts the stream. A recognizer must treat `-EPIPE` as **a gap in the audio**: end or discard the current
  utterance; never stitch across it. `-EAGAIN` means no samples yet.
- Reading requires the `AudioCapture` capability, which can't be inherited, granted on or derived, and the kernel
  draws the mic indicator while the stream is open (R3).

Every candidate below takes 16 kHz mono input (Whisper, Moonshine, the Zipformer transducers, Vosk's small English
model), so no further resampling sits between the client and the model's frontend. The frontend (log-mel or
fbank features) is the first piece of model-specific code.

## 2. Speech-to-text candidates

Method for every row: HEAD SHA by `git ls-remote`, its commit date (UTC) by a shallow fetch and `git log -1`, the licence
read from the raw file at that SHA, model sizes from an HTTP HEAD on the model file (the final 200 response's
`content-length`), and OS needs read from the build files at the SHA. All read 2026-12-13.

| Project | Commit (date) | Licence: code / weights | Smallest useful English model | What it needs from the OS |
|---|---|---|---|---|
| **whisper.cpp** (`ggml-org/whisper.cpp`) | `c331e9ca30b5` (2026-12-11) | MIT / MIT (model card) | `ggml-tiny.en.bin` 77,704,715 B; `base.en` 147,964,211 B (tiny 39M parameters per Whisper's README, via relay 443) | C++17, `Threads` (`std::thread` workers), file streams; AVX/AVX2 optional (build flag). No `mmap`. README: no dependencies, no allocations at run time. |
| **Vosk** (`alphacep/vosk-api`) on **Kaldi** (`kaldi-asr/kaldi`) | Vosk `7b0aeca69cd6` (2026-12-10); Kaldi `e02e35f0254b` (2025-09-22) | Apache-2.0 (Vosk `COPYING`, Kaldi `COPYING`, OpenFST Apache-2.0) | `vosk-model-small-en-us-0.15.zip` 41,205,931 B (relay 833's HTTP check) | C++17; links Kaldi's static libraries, OpenFST, and **OpenBLAS + LAPACK + libf2c** (or MKL) as hard dependencies. |
| **sherpa-onnx** (`k2-fsa/sherpa-onnx`) | `bac966d783e4` (2026-12-12) | Apache-2.0 / Apache-2.0 (model card) | Streaming Zipformer en 20M, int8: encoder 42,845,182 + decoder 539,499 + joiner 259,572 = 43,644,253 B (fp32 encoder 88,804,590 B); the README lists it for Cortex-A7 | C++17, **ONNX Runtime** (prebuilt per platform), `-lstdc++ -lm -pthread -ldl`; vendors kaldi-native-fbank, kaldifst, OpenFST, Eigen, kissfft. |
| **Moonshine** (`moonshine-ai/moonshine`) | `d8d8fa29d05c` (2026-11-06) | MIT code; English and all streaming models MIT; legacy non-English non-streaming models under the non-commercial Moonshine Community License | `moonshine-tiny` safetensors 108,389,192 B (27M parameters, card); `base` 246,079,928 B (61M). Streaming Tiny is 34M parameters (relay 443). Quantized ONNX base: encoder 20,513,063 + decoder 42,498,870 B (from the file listing, not HEAD-checked). | C++20, pthreads; inference through **ONNX Runtime**. |

Notes:
- **Kaldi's last commit is 15 months old.** That is inside the two-year line for "abandoned", but Vosk's only
  route to Kaldi is a heavy static-library build and a BLAS, which we would have to port; it also brings a
  decoding graph (OpenFST) rather than a neural decoder our executor already resembles. Vosk is not a candidate for
  the native path; relay 443 reached the same verdict.
- **sherpa-onnx is new to this lane**: the smallest streaming model (about 44 MB int8), Apache throughout, a
  transducer whose encoder is attention and convolution. Section 4a's count makes it a weaker *native* target
  than first thought (the most nodes, 35 streaming state tensors), so it stays a host reference. It also lists
  Whisper, Moonshine, Piper and Kokoro models, so it is a convenient host harness for all of them.
- **Moonshine stays first.** It is MIT end to end for English, streaming, and its published final-latency numbers
  are the lowest (relay 443's caveats on those numbers stand). Pin the language and the architecture: only the
  English models are MIT.

## 3. Text-to-speech candidates

| Project | Commit (date) | Licence: code / weights | Model | What it needs from the OS |
|---|---|---|---|---|
| **Piper**, original (`rhasspy/piper`) | `73c04d81d559` (2025-08-26) | MIT (`LICENSE.md`); **archived** (relay 833); the README now says only "Development has moved" | `en_US-lessac-medium.onnx` 63,201,294 B; the voices repo's card says MIT, but each voice has its own dataset terms (relay 443's voice table: the British "Alan" voices are all rights reserved, excluded) | C++17, fmt, spdlog, **piper-phonemize** (which brings **eSpeak NG** and ONNX Runtime). |
| **Piper**, successor (`OHF-Voice/piper1-gpl`) | `f75591b90419` (2026-12-11) | **GPL-3.0** | same voices | C++17; builds eSpeak NG statically, open_jtalk, ONNX Runtime 1.22.0. README asks for maintainers. |
| **eSpeak NG** (`espeak-ng/espeak-ng`) | `5790a03d4477` (2026-12-10) | **GPL-3.0-or-later** (`getopt.c` BSD-2-Clause) | formant synthesis, data in `espeak-ng-data` | Not assessed: **read-only**, never vendored. |
| **Kokoro** (`hexgrad/kokoro`) | `dfb907a02bba` (2025-08-06) | Apache-2.0 / Apache-2.0 (`hexgrad/Kokoro-82M` card); training audio under various CC licences | `kokoro-v1_0.pth` 327,212,226 B, 82M parameters (card). No ONNX file in the official repo. | Python 3.10–3.13, **PyTorch**, and the **misaki** G2P. sherpa-onnx lists Kokoro models for its C++ runtime. |

Notes:
- **Kokoro's code has not moved in 16 months.** Inside the two-year line; its weights are what we would ship, and
  they are a fixed artifact, so a stale training repo matters less than a stale runtime would.
- **Piper's MIT line is archived and superseded by a GPL line.** The MIT code can still be read and its voices used
  where the voice's own terms allow, but nothing from `piper1-gpl` is copied.

### 3a. What a voice is made of, one licence per asset (r2)

The first version said every TTS route reaches eSpeak NG. That was too broad (relay 833): Piper's phonemizer does;
Kokoro's `misaki` uses eSpeak only as an optional fallback for unknown words; Moonshine's own English G2P is a
lexicon plus a small model. So the question is not "which route avoids eSpeak" but **which assets each route ships,
and whether each one has its own grant**. Kokoro needs phonemes in misaki's alphabet (it was trained on them), so
every row below is read as "can this produce misaki phonemes for English, and may we ship it?". Each licence was
read at its raw source on 2026-12-13.

| Asset | What it is | Source (commit, UTC date) | Licence read | Shippable? |
|---|---|---|---|---|
| Kokoro-82M weights | the acoustic model and vocoder | `hexgrad/Kokoro-82M` card (relay 443, rev `f3ff3571791e`) | Apache-2.0 | **Yes** (Apache; keep the notice; training-audio terms are on the card) |
| `bm_george`, `bm_fable` voice packs | the British male speaker embeddings | same repository, `voices/` | Apache-2.0, no per-voice exception (relay 443) | **Yes**; which one is J.c.'s choice |
| misaki core and its lexicons `us_gold.json`, `us_silver.json`, `gb_gold.json`, `gb_silver.json` | English word → phoneme dictionaries in Kokoro's alphabet | `hexgrad/misaki` `fba1236595f2` (2025-08-11) | Apache-2.0 (`LICENSE`); the README states no other terms for `misaki/data/` | **Yes**, under the repository's Apache grant. Provenance of the entries isn't documented; recorded as a known gap. |
| misaki's `en` extras | number spelling, POS tagging, fallback | same `pyproject.toml`: `num2words`, `spacy`, `phonemizer-fork`, `espeakng-loader`, `torch`, `transformers` | `num2words` is **LGPL-2.1** (`savoirfairelinux/num2words` `07814cb11415`, 2025-05-30, `COPYING`); `phonemizer-fork`/`espeakng-loader` load **GPL** eSpeak NG | **No.** We don't take the extras: number and abbreviation spelling is written here; no POS tagger at first (homographs take the first reading, as Moonshine's English G2P does). |
| CMU Pronouncing Dictionary | 135k English words in ARPAbet | `cmusphinx/cmudict` `74790861f652` (2025-10-24) | BSD-2-Clause (`LICENSE`, "Copyright (C) 1993-2015 Carnegie Mellon University") | **Yes**, with the notice. Needs an ARPAbet → misaki mapping (our code). |
| Kyubyong `g2p_en` | an Apache neural G2P for out-of-vocabulary words: a small GRU seq2seq (`checkpoint20.npz`) trained on CMUdict, plus a homograph list | `Kyubyong/g2p` `c6439c274c42` (2019-12-31) | Apache-2.0 (`LICENSE.txt`); the checkpoint ships inside the Apache repository | **Yes**, but abandoned (no commit for 6 years); our vendored copy is maintained by the OT-126 speech lane (§3b). Its Python package also pulls `nltk` and its tagger data, which we don't take. |
| Moonshine English G2P bundle | `dict_filtered_heteronyms.tsv` (CMUdict-derived, filtered with eSpeak NG) and `oov/model.onnx` (trained in their repository) | `moonshine-ai/moonshine` `d8d8fa29d05c`, `core/moonshine-tts/data/en_us/README.md` | **None stated.** `docs/license.md`: TTS and G2P models and data are "licensed under the terms listed in their readmes and their source repositories"; the en_us README lists provenance only | **No**, until a grant exists. Nobody here asks upstream (lane rule), so this is treated as unavailable. |
| `roedoejet/g2p` | a rule-mapping G2P toolkit; its English mapping is an aligned CMUdict lookup | `roedoejet/g2p` `1031728f77b0` (2026-12-08) | MIT | Shippable, but adds nothing for English beyond CMUdict itself; no out-of-vocabulary model. Not needed. |
| eSpeak NG and its data | formant synthesis and rule phonemes | `espeak-ng/espeak-ng` `5790a03d4477` | GPL-3.0-or-later | **No** (read only). |
| Piper voices | per-voice ONNX | relay 443's voice table | per voice (British "Alan": all rights reserved; others CC-BY / CC-BY-SA datasets) | Not needed for the Kokoro route. |

**A combination that is clean to ship:** Kokoro-82M weights + `bm_george` or `bm_fable` (Apache-2.0) + misaki's
gold and silver lexicons (Apache-2.0) + CMUdict (BSD-2-Clause) for words misaki lacks + Kyubyong's `g2p_en`
checkpoint (Apache-2.0) for words in neither + our own number, date and abbreviation spelling. No GPL or LGPL
asset is in it, so the phonemizer needs no exception. Its costs:
- an ARPAbet → misaki phoneme mapping, host-tested against words that appear in both lexicons;
- maintaining our copy of the abandoned `g2p_en` (§3b);
- homographs read wrong at first ("read", "lead"), as in Moonshine's own English G2P.

If J.c. later prefers Moonshine's G2P bundle, it would need a written grant first.

### 3b. Who maintains the vendored `g2p_en` (PM ruling, relay 868)

The OT-126 speech lane (the seat holding OT-126, under the PM) maintains our vendored copy. That means:
- **We own the fixes.** A wrong pronunciation, a crash on odd input or a security issue in the copy is fixed in
  our tree, by this lane, with a test for the case. There is no upstream to wait for.
- **The upstream commit is pinned.** The copy records `Kyubyong/g2p` at `c6439c274c42b9724a7fee1dc07ca6a4c68a0538`
  and the SHA-256 of `checkpoint20.npz`; our changes sit on top as separate commits, so what we changed stays
  visible against the pin.
- **Nothing is filed upstream** (the lane's standing rule), and the copy is not re-synced from upstream without a
  reason recorded in the PR.
- The Apache-2.0 licence file and copyright stay with the copy under `third_party/`.

## 4. How speech runs on this kernel

Every candidate's runtime is C++ (whisper.cpp; ONNX Runtime under sherpa-onnx, Moonshine and Piper) or Python
(Kokoro). Userland can now run C and C++: `neo-crt` (a musl-derived libc with pthreads) and libc++ over the std
bottom half (`cxx-runtime-smoke`, OT-61 C3a). So porting whisper.cpp into a userland process is **technically
open** in a way it wasn't when relay 443 wrote. Three routes:

| Route | What it costs | What it breaks |
|---|---|---|
| **A. Native: convert the model to `.neom`, add the missing operations to the kernel executor** | The op list in relay 443 §3 (Conv1D, encoder self-attention and decoder cross-attention, stateful streaming cache, positional handling; for TTS also transposed convolution, LSTM and an iSTFT vocoder), each with an independent byte or tolerance oracle, plus a converter. Many cycles; graph-dependent. | Nothing. Inference stays a syscall family under the kernel's residency and governance (Bible Article 2.4, ADR-001). |
| **B. Port whisper.cpp (or ONNX Runtime) into a userland process** | A C++17 build on `neo-crt`/libc++, threads, file loading; fewer new kernel ops. | Article 2.4: a process doing its own inference is the "AI as a service" model the Bible rejects; its memory and compute sit outside the residency governor and its kill-switch. Changing that is J.c.'s, not this lane's. |
| **C. A Rust runtime (`sonos/tract` `f370faa13ba1`, 2026-12-12; `huggingface/candle` `e3e84bdddd71`, 2026-12-12; both MIT OR Apache-2.0) in userland** | Rust std on our target; no C++ port. | Same as B. |

**Recommendation: route A for the product, with whisper.cpp and sherpa-onnx as host-side references only.** The
host references produce the intermediate tensors (features, encoder output, logits) that each native op is
checked against, the same way the existing ai-ops tests check against a host reference. Route B or C would be a
change to Article 2.4 and is not proposed. If native Moonshine proves too deep, the fallback is another *native* candidate
(Whisper `tiny.en`, the smallest by section 4a's count), not a userland runtime.

### 4a. The cost of route A, counted (r2, relay 833 item 3)

Each candidate's ONNX export was parsed with the `onnx` package and compared with our executor's general route
(`kernel/src/ai/exec_ops.rs:32-102`: Identity, Relu, last-axis Softmax, tanh Gelu, Reshape, rank-2 Transpose,
F32 rank-2 Add/Mul/Matmul, LayerNorm with eps 1e-5, RmsNorm, I32 rank-1 Embedding; Silu/Swiglu/Rope/GqaAttention
exist only on the real-LM path and are rejected on the general route, `exec_ops.rs:98`). Files, all fp32,
fetched with `curl` and SHA-256 recorded:
- Moonshine Tiny: `onnx-community/moonshine-tiny-ONNX` @ `a6da1241cd30`, encoder + merged decoder. **This is the
  non-streaming model.** The official streaming Tiny (`moonshine-ai/moonshine-streaming` @ `da30bae71491`,
  `onnx/tiny/`) is published only as `.ort` (ONNX Runtime's flatbuffer format), which the `onnx` package can't
  read, so it isn't counted here. A third-party streaming export was parsed as a proxy and is noted below.
- Zipformer en-20M: `csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17` @ `d42f2d9f7ca2`, encoder,
  decoder, joiner.
- Whisper `tiny.en`: `onnx-community/whisper-tiny.en` @ `794207fec276`, encoder + merged decoder.
- Kokoro-82M v1.0: `onnx-community/Kokoro-82M-v1.0-ONNX` @ `1939ad2a8e41`, `model.onnx`.

Node counts include both branches of a merged decoder's `If`.

| Model | Graph nodes | Op types | Fully supported today | Ours, but narrower | Missing | of which: shape bookkeeping | elementwise and reductions | heavy |
|---|---:|---:|---|---|---:|---:|---:|---|
| Moonshine Tiny (non-streaming) | 2,433 | 34 | Softmax | Add, Mul, MatMul, Transpose, Reshape, Gather | 27 | 14 | 11 (Sub, Div, Pow, Sqrt, ReduceMean, Erf, Neg, Sigmoid, Tanh, Sin, Cos) | 2: Conv (3 Conv1d: k127/s64, k7/s3, k3/s2), InstanceNormalization |
| Zipformer en-20M | 4,058 | 35 | Relu | the six, plus Softmax (5 nodes on axis 1) | 27 | 14 | 10 (Sub, Div, Pow, ReduceMean, ReduceSum, Reciprocal, Neg, Sigmoid, Tanh, Gemm) | 3: Conv (40 pointwise, 20 depthwise k31, 3 Conv2d 3×3), CumSum, GatherElements |
| Whisper `tiny.en` | 2,315 | 28 | Softmax | the six | 21 | 14 | 6 (Sub, Div, Pow, Sqrt, ReduceMean, Erf) | 1: Conv (2 Conv1d k3) |
| Kokoro-82M | 2,463 | 49 | Softmax | the six, plus LayerNormalization (25 of 31 use eps 1e-12) | 41 | 15 | 17 | 9: Conv (88, dilated), ConvTranspose (6), LSTM (6, bidirectional), STFT, Resize, Pad, CumSum, NonZero, ScatterND (a data-dependent output length) |

How to read it:
- **"Shape bookkeeping"** (Shape, Unsqueeze, Concat, Slice, Cast, Range, ConstantOfShape, Equal, Where, Expand,
  Constant, Squeeze, If and their kind) is INT64 arithmetic on tensor shapes. With the input shapes fixed at
  import, a converter folds it away; it is converter work, not kernel ops. That assumes the shapes are fixed
  at import (one fixed input length per graph, or a small set); how much would fold was **not measured** here
  (slice S2 measures it).
- **Every graph is exported decomposed.** LayerNorm appears as ReduceMean/Sub/Pow/Add/Sqrt/Div; GELU as
  Div/Erf/Add/Mul; SiLU as Sigmoid+Mul; RoPE as Sin/Cos/Neg/Slice/Concat. A converter that fuses those patterns
  maps most of the "elementwise" column onto ops we have, with two gaps: our Gelu is the tanh approximation and
  Moonshine and Whisper use the exact erf form, and our LayerNorm's eps is fixed at 1e-5.
- **The "narrower" six** need widening in every model: Add/Mul broadcast at rank 3–4, batched MatMul (rank 3–4),
  Transpose with rank-3/4 permutations, Reshape from a runtime shape, and Gather with INT64 indices.

So the native work, per model, is:

| Model | Widen | New compute ops after pattern fusion | Heavy ops | Converter work |
|---|---|---|---|---|
| Whisper `tiny.en` | 6 | erf Gelu, LayerNorm eps | Conv1d | fold shapes, fuse norms and GELU, the `If` of the merged decoder (or export two decoders) |
| Moonshine Tiny (non-streaming) | 6 | erf Gelu, Sigmoid, Tanh, Sin/Cos (RoPE, or map to our Rope) | strided Conv1d, InstanceNorm | as Whisper; the raw-sample front end means no log-mel |
| Zipformer en-20M | 7 | Sigmoid, Tanh, Reciprocal, ReduceSum, Gemm | pointwise and depthwise Conv1d, Conv2d, CumSum, GatherElements | 35 streaming state tensors in and out per chunk |
| Kokoro-82M | 7 | Sigmoid, Tanh, Exp, Atan, LeakyRelu, Clip, Floor, Round, Sin/Cos | dilated Conv1d, ConvTranspose, bidirectional LSTM, STFT, Resize, Pad, CumSum/NonZero/ScatterND (length expansion) | a data-dependent output length the executor has never had |

**What this changes in the plan.** Whisper `tiny.en` is the smallest native target by every count (21 missing
types, one heavy op); non-streaming Moonshine Tiny is close behind (27, two heavy ops) and is the better
recognizer. The streaming Moonshine that relay 443 preferred can't be counted from ONNX at all, because it ships
only as `.ort`. A third-party ONNX export of it has 46 op types, including IsNaN, Asinh and Mod in its streaming
front end, so it is likely the most expensive STT target. S2 therefore chooses between **non-streaming Moonshine
Tiny with our own endpointing** (utterances are short and arrive whole after the endpoint) and Whisper `tiny.en`,
unless the official streaming graph can be read. Kokoro is a much larger job than any STT model: nine heavy ops,
an LSTM, a vocoder with an STFT, and an output whose length depends on the data.

The full per-graph tables (op counts, opsets, file sizes and hashes) are in
`Plans/NOTES-2026-12-13-ot126-speech-graph-inventory.md` on this branch.

**What the OS must add for route A**, by layer:
- **Userland, in the speech process:** the log-mel frontend for Whisper (Moonshine takes raw samples; its front end is convolutions in the graph) over
  `Capture16k`, the tokenizer and the decoding loop, endpointing (when an utterance ends), and the `-EPIPE` gap
  rule. All pure code with host tests.
- **Kernel executor:** the missing operations and a streaming state the model keeps between calls, behind a
  feature that is off by default (the kill-switch: with it off, the executor's op table and every existing
  `.neom` result are byte-identical).
- **Model delivery:** 44 MB (Zipformer int8) to 108 MB (Moonshine Tiny f32) for STT, about 330 MB for Kokoro f32,
  loaded through `SYS_MODEL_LOAD` from NeoFS. Quantizing changes these; measure before choosing.
- **Byte layouts:** any `.neom` extension for the new ops carries a hand-laid byte example (the oracle rule).
- **No network (r2, relay 833 item 5):** the speech process is spawned with no network capability (no
  `NetDialCap`, no fetch broker channel), so audio and transcripts can't leave the machine from it. Text reaches
  Arthur over a local channel; whatever Arthur may do with text is Arthur's existing grant, unchanged by this
  lane. A QEMU cell in S4 checks the spawned process holds no network cap.

## 5. First slices

Each slice is host-only until slice 3; counts are cycles (build, gate, diagnose, rerun), not calendar time.

| Slice | What | Gate | Cycles |
|---|---|---|---|
| **S0. Pin the references** | Fetch Moonshine Tiny (English), Whisper `tiny.en` and the sherpa Zipformer 20M with `curl`, record each file's SHA-256 and the commit, run them on the host on a fixed set of WAV files, and save the transcripts and intermediate tensors as goldens. Weights are not committed: a fetch script with pinned hashes is. | Host only; hashes verified on fetch. | 1–2 |
| **S1. Frontend** | The log-mel frontend in userland if S2 picks Whisper (Moonshine takes raw samples, so S1 is then only the sample path and the endpointer), host-tested, then fed from `Capture16k` in a QEMU cell. | Host tests; one QEMU cell. | 2–3 |
| **S2. Graph inventory** | Section 4a's count, re-run on the exact files S0 pins, with shapes and after constant folding at fixed shapes (how much bookkeeping folds away was not measured). It chooses between non-streaming Moonshine Tiny (with our own endpointing) and Whisper `tiny.en`, and records whether the official streaming Moonshine's `.ort` graph can be read. | A document and its script; no kernel code. | 1 |
| **S3. Ops, one at a time** | The six widened ops, then the new compute ops and the heavy ops for the model S2 picks (for Whisper `tiny.en`: erf Gelu, the LayerNorm eps, Conv1d), each behind the speech feature with its oracle and the kill-switch regression; plus the converter (shape folding, pattern fusion). | Quick tier per op PR; full tier where the executor's hot path changes. | 4–8 for the STT models above; TTS (Kokoro) is a separate, larger count |
| **S4. Text to Arthur** | The decoding loop and Arthur's existing text path. A QEMU cell that feeds a fixed phrase and asserts the transcript. | Full tier. | 2–4 |

### 5a. The oracle contract for each slice (r2)

Relay 833 was right that a reference engine's own output is not an independent oracle for itself. Each slice below
names the thing it is checked against that **was not produced by the code under test**, and the tolerance.

| Slice | Checked against | Independent because | Tolerance |
|---|---|---|---|
| **S0** | (a) **Hand-written transcripts**: a fixture set of spoken phrases (recorded, or synthesized by a permitted voice), each with its expected text typed before any model runs, in `fixtures/speech/*.txt`. (b) The pinned files: each WAV's and each weight file's SHA-256, the reference runtime's version (whisper.cpp at `c331e9ca30b5`, `onnxruntime` pinned in a lock file), and the exact command. | The text is authored by a person, not by the engines; the hashes make the inputs reproducible. | Each reference engine must produce the hand-written text after normalisation (lower case, punctuation stripped); a phrase it gets wrong is dropped from the fixture set rather than its text changed, so the goldens never learn a mistake. A dropped phrase is recorded as a fixture-set change (the phrase, the engine that failed it, and the commit), never removed silently. The R1B tones are kept as transport fixtures only, not as speech labels. |
| **S1** | (a) A **hand-computed frame**: a pure 1 kHz tone at a stated amplitude, whose expected peak bin and log-energy are worked out on paper from the published formula (window, FFT size, mel filter edges) and written into the test. (b) The upstream reference implementation of the same frontend (Whisper's `log_mel_spectrogram` at the pinned `openai/whisper` commit; `kaldi-native-fbank` for the Zipformer) on the S0 WAVs. | (a) needs no engine; (b) is upstream code, not ours. | (a) peak bin exact, energy within 0.01 dB. (b) max absolute error ≤ 1e-4 per log-mel value (f32), stated per feature type. The QEMU cell's input comes from a neo-test seam that stages the S0 WAV's samples (stock QEMU has no deterministic audio input), and its features must match the host's bit for bit, since the code is the same. |
| **S2** | The ONNX files themselves (SHA-256 pinned), parsed by the `onnx` package; the op list is reproducible by a script in the PR. | A mechanical count of a pinned file. | Exact: same op types and node counts on re-run. |
| **S3** | Per op: (a) a **hand-laid example** (e.g. a 1-channel Conv1D on 5 values with a 3-tap kernel, worked on paper), and for any new `.neom` layout a hand-laid byte example (the oracle rule); (b) the op's output under `onnxruntime` (pinned version, CPU execution provider) on the real input tensors captured from the S0 run. | (a) is by hand; (b) is a different implementation. | (a) exact. (b) elementwise ops max abs error ≤ 1e-6; reductions, MatMul and Conv relative error ≤ 1e-4 of the output's max magnitude; stated per op in its PR, never loosened without a stated reason. |
| **S4** | The S0 hand-written transcripts. | Same as S0. | The QEMU cell's transcript equals the hand-written text after normalisation, for every phrase in the cell's set. Equality with the host reference's transcript is also checked, but it is the secondary check, not the oracle. |

TTS follows the same shape once the phonemizer question (section 3) has an answer. Its output (24 kHz for Kokoro)
is upsampled to the 48 kHz playback stream in userland, and a short, properly licensed
fixed greeting can play through the existing playback path before any TTS model runs.

## 6. Rules this THINK applied

- **Prior-art survey (CLAUDE.md, unfamiliar features):** sections 2 and 3, with licences and dates read today.
  Nothing is borrowed yet; when weights are fetched, they come from the raw source by `curl`/`git` with pinned
  hashes (the byte-oracle rule).
- **GPL:** eSpeak NG and `piper1-gpl` are read for principle only.
- **Upstream:** nothing is offered upstream from this lane.
- **Concurrency pitfall bank:** not touched by this THINK. Slice S3 adds executor ops; if an op adds cross-CPU or
  scheduler work, its dispatch consults `docs/concurrency-pitfalls.md`.

## 7. What this survey could not check

- **Archived status** was checked by relay 833 through GitHub's API: `rhasspy/piper` is archived; the others are
  not (2026-12-13). This session's proxy refuses github.com pages, so it wasn't re-checked here.
- **Parameter counts not on the cards:** the whisper.cpp ggml files, the sherpa Zipformer (only its name says 20M),
  Piper lessac-medium.
- **Not read:** the lessac dataset licence page, eSpeak NG's `COPYING.APACHE` and `COPYING.UCD`, and the
  sherpa-onnx release tarball (sizes came from the Hugging Face mirror).
- **misaki's lexicon provenance:** the repository's Apache licence covers its data files, but where the entries came
  from is not documented.
- **Moonshine's ONNX sizes** in section 2 came from a file listing, not a HEAD; the safetensors sizes were
  HEAD-checked. Section 4's inventory records the size and SHA-256 of each graph it parsed.

## Sources (pinned)

| Repository | Commit | Licence file read |
|---|---|---|
| ggml-org/whisper.cpp | `c331e9ca30b539cb5104150cabd654b6d6cd011c` | `LICENSE` (MIT) |
| alphacep/vosk-api | `7b0aeca69cd6867b7251be47fc6221f0bdf29f4b` | `COPYING` (Apache-2.0) |
| kaldi-asr/kaldi | `e02e35f0254bb033fab73d1df99fc34123e31d56` | `COPYING` (Apache-2.0) |
| k2-fsa/sherpa-onnx | `bac966d783e45b7661235bae406a0a38232cb3c4` | `LICENSE` (Apache-2.0) |
| moonshine-ai/moonshine | `d8d8fa29d05ca67441a7719e70099f9f48917a93` | `LICENSE` (MIT; Community License for legacy non-English) |
| rhasspy/piper | `73c04d81d5590ecc46e522de3601ce7fb29fc2be` | `LICENSE.md` (MIT) |
| OHF-Voice/piper1-gpl | `f75591b90419460f8ae6414389ebe313b6cfbe73` | `COPYING` (GPL-3.0) |
| espeak-ng/espeak-ng | `5790a03d44774e3dcc7f6c4bff81ed2e663cece4` | `COPYING` (GPL-3.0), `COPYING.BSD2` |
| hexgrad/misaki | `fba1236595f2d2bf21d414ba6e57d25256afada3` | `LICENSE` (Apache-2.0), `pyproject.toml` |
| savoirfairelinux/num2words | `07814cb114157f582c40a00119c2e9faba8dcee2` | `COPYING` (LGPL-2.1) |
| cmusphinx/cmudict | `74790861f652b15e4ac49015a90074ad62a27690` | `LICENSE` (BSD-2-Clause) |
| Kyubyong/g2p | `c6439c274c42b9724a7fee1dc07ca6a4c68a0538` | `LICENSE.txt` (Apache-2.0), `setup.py` |
| roedoejet/g2p | `1031728f77b06e01158f8cc1538af2cb387d472d` | `LICENSE` (MIT), `g2p/mappings/langs/eng/README.md` |
| hexgrad/kokoro | `dfb907a02bba8152ca444717ca5d78747ccb4bec` | `LICENSE` (Apache-2.0) |
| sonos/tract | `f370faa13ba10cf586b66b51e437ff72de4a8388` | `LICENSE`, `LICENSE-MIT`, `LICENSE-APACHE` |
| huggingface/candle | `e3e84bdddd7166561f862054a54a82fa49bde1b8` | `LICENSE-MIT`, `LICENSE-APACHE` |

Model cards read: `ggerganov/whisper.cpp`, `csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17`,
`UsefulSensors/moonshine-tiny`, `UsefulSensors/moonshine-base`, `rhasspy/piper-voices`, `hexgrad/Kokoro-82M`
(each `README.md` at `main`, read 2026-12-13). Moonshine's `docs/license.md`, `core/moonshine-tts/data/README.md` and `core/moonshine-tts/data/en_us/README.md` were read at `d8d8fa29d05c` (r2).
