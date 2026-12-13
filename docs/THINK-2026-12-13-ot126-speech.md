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
GPL rule for a phonemizer. Nothing here makes either choice.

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

Method for every row: HEAD SHA by `git ls-remote`, its commit date by a shallow fetch and `git log -1`, the licence
read from the raw file at that SHA, model sizes from an HTTP HEAD on the model file (the final 200 response's
`content-length`), and OS needs read from the build files at the SHA. All read 2026-12-13.

| Project | Commit (date) | Licence: code / weights | Smallest useful English model | What it needs from the OS |
|---|---|---|---|---|
| **whisper.cpp** (`ggml-org/whisper.cpp`) | `c331e9ca30b5` (2026-12-11) | MIT / MIT (model card) | `ggml-tiny.en.bin` 77,704,715 B; `base.en` 147,964,211 B (tiny 39M parameters per Whisper's README, via relay 443) | C++17, `Threads` (`std::thread` workers), file streams; AVX/AVX2 optional (build flag). No `mmap`. README: no dependencies, no allocations at run time. |
| **Vosk** (`alphacep/vosk-api`) on **Kaldi** (`kaldi-asr/kaldi`) | Vosk `7b0aeca69cd6` (2026-12-11); Kaldi `e02e35f0254b` (2025-09-22) | Apache-2.0 (Vosk `COPYING`, Kaldi `COPYING`, OpenFST Apache-2.0) | `vosk-model-small-en-us-0.15`: size **not verified** (the host was refused by this session's proxy) | C++17; links Kaldi's static libraries, OpenFST, and **OpenBLAS + LAPACK + libf2c** (or MKL) as hard dependencies. |
| **sherpa-onnx** (`k2-fsa/sherpa-onnx`) | `bac966d783e4` (2026-12-12) | Apache-2.0 / Apache-2.0 (model card) | Streaming Zipformer en 20M, int8: encoder 42,845,182 + decoder 539,499 + joiner 259,572 = 43,644,253 B (fp32 encoder 88,804,590 B); the README lists it for Cortex-A7 | C++17, **ONNX Runtime** (prebuilt per platform), `-lstdc++ -lm -pthread -ldl`; vendors kaldi-native-fbank, kaldifst, OpenFST, Eigen, kissfft. |
| **Moonshine** (`moonshine-ai/moonshine`) | `d8d8fa29d05c` (2026-11-05) | MIT code; English and all streaming models MIT; legacy non-English non-streaming models under the non-commercial Moonshine Community License | `moonshine-tiny` safetensors 108,389,192 B (27M parameters, card); `base` 246,079,928 B (61M). Streaming Tiny is 34M parameters (relay 443). Quantized ONNX base: encoder 20,513,063 + decoder 42,498,870 B (from the file listing, not HEAD-checked). | C++20, pthreads; inference through **ONNX Runtime**. |

Notes:
- **Kaldi's last commit is 15 months old.** That is inside the two-year line for "abandoned", but Vosk's only
  route to Kaldi is a heavy static-library build and a BLAS, which we would have to port; it also brings a
  decoding graph (OpenFST) rather than a neural decoder our executor already resembles. Vosk is not a candidate for
  the native path; relay 443 reached the same verdict.
- **sherpa-onnx is new to this lane** and is the strongest *second* candidate: the smallest streaming model
  (about 44 MB int8), Apache throughout, and a transducer whose encoder is attention and convolution. It also lists
  Whisper, Moonshine, Piper and Kokoro models, so it is a convenient host harness for all of them.
- **Moonshine stays first.** It is MIT end to end for English, streaming, and its published final-latency numbers
  are the lowest (relay 443's caveats on those numbers stand). Pin the language and the architecture: only the
  English models are MIT.

## 3. Text-to-speech candidates

| Project | Commit (date) | Licence: code / weights | Model | What it needs from the OS |
|---|---|---|---|---|
| **Piper**, original (`rhasspy/piper`) | `73c04d81d559` (2025-08-26) | MIT (`LICENSE.md`); the README now says only "Development has moved" | `en_US-lessac-medium.onnx` 63,201,294 B; the voices repo's card says MIT, but each voice has its own dataset terms (relay 443's voice table: the British "Alan" voices are all rights reserved, excluded) | C++17, fmt, spdlog, **piper-phonemize** (which brings **eSpeak NG** and ONNX Runtime). |
| **Piper**, successor (`OHF-Voice/piper1-gpl`) | `f75591b90419` (2026-12-11) | **GPL-3.0** | same voices | C++17; builds eSpeak NG statically, open_jtalk, ONNX Runtime 1.22.0. README asks for maintainers. |
| **eSpeak NG** (`espeak-ng/espeak-ng`) | `5790a03d4477` (2026-12-10) | **GPL-3.0-or-later** (`getopt.c` BSD-2-Clause) | formant synthesis, data in `espeak-ng-data` | Not assessed: **read-only**, never vendored. |
| **Kokoro** (`hexgrad/kokoro`) | `dfb907a02bba` (2025-08-06) | Apache-2.0 / Apache-2.0 (`hexgrad/Kokoro-82M` card); training audio under various CC licences | `kokoro-v1_0.pth` 327,212,226 B, 82M parameters (card). No ONNX file in the official repo. | Python 3.10–3.13, **PyTorch**, and the **misaki** G2P. sherpa-onnx lists Kokoro models for its C++ runtime. |

Notes:
- **The phonemizer is the TTS blocker, not the network.** Piper (both lines) and Kokoro's pip install all reach
  eSpeak NG, which is GPL and can't be copied. Kokoro's own G2P (misaki) is Apache, but its English fallback for
  words outside its lexicon is eSpeak (relay 443, [T3]). Two ways forward that keep to the rules: a
  lexicon-plus-rules G2P of our own (a permissively licensed pronouncing dictionary, plus a fallback for unknown
  words), or a small neural G2P model under a permissive licence. Moonshine ships TTS and G2P models whose data
  licence (`core/moonshine-tts/data/README.md`) **was not read**; that file is the first thing to read before the
  TTS lane.
- **Kokoro's code has not moved in 16 months.** Inside the two-year line; its weights are what we would ship, and
  they are a fixed artifact, so a stale training repo matters less than a stale runtime would.
- **Piper's MIT line is superseded by a GPL line.** The MIT code can still be read and its voices used where the
  voice's own terms allow, but nothing from `piper1-gpl` is copied.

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
change to Article 2.4 and is not proposed. If native Moonshine proves too deep, the fallback is the *other native
candidate* (the sherpa Zipformer, whose op set is similar and smaller), not a userland runtime.

**What the OS must add for route A**, by layer:
- **Userland, in the speech process:** the log-mel (Whisper, Moonshine) or fbank (Zipformer) frontend over
  `Capture16k`, the tokenizer and the decoding loop, endpointing (when an utterance ends), and the `-EPIPE` gap
  rule. All pure code with host tests.
- **Kernel executor:** the missing operations and a streaming state the model keeps between calls, behind a
  feature that is off by default (the kill-switch: with it off, the executor's op table and every existing
  `.neom` result are byte-identical).
- **Model delivery:** 44 MB (Zipformer int8) to 108 MB (Moonshine Tiny f32) for STT, about 330 MB for Kokoro f32,
  loaded through `SYS_MODEL_LOAD` from NeoFS. Quantizing changes these; measure before choosing.
- **Byte layouts:** any `.neom` extension for the new ops carries a hand-laid byte example (the oracle rule).

## 5. First slices

Each slice is host-only until slice 3; counts are cycles (build, gate, diagnose, rerun), not calendar time.

| Slice | What | Gate | Cycles |
|---|---|---|---|
| **S0. Pin the references** | Fetch Moonshine Tiny (English), Whisper `tiny.en` and the sherpa Zipformer 20M with `curl`, record each file's SHA-256 and the commit, run them on the host on a fixed set of WAV files (including the R1B oracle tones and a few spoken phrases), and save the transcripts and intermediate tensors as goldens. Weights are not committed: a fetch script with pinned hashes is. | Host only; hashes verified on fetch. | 1–2 |
| **S1. Frontend** | The log-mel frontend in userland, host-tested against S0's features byte-for-byte where the math allows, with a stated tolerance where it doesn't. Fed from `Capture16k` in a QEMU cell that plays a known WAV into the HDA input. | Host tests; one QEMU cell. | 2–3 |
| **S2. Graph inventory** | Export Moonshine Tiny Streaming's graph, list every op with shapes, and mark which our executor has, which it has in a narrower form, and which are missing. The same for the Zipformer, so the choice between them rests on counted ops. | A document; no code. | 1 |
| **S3. Ops, one at a time** | Each missing op behind the speech feature, with its oracle from S0's tensors and the kill-switch regression. | Quick tier per op PR; full tier where the executor's hot path changes. | 4–8, graph-dependent |
| **S4. Text to Arthur** | The decoding loop and Arthur's existing text path. A QEMU cell that plays a fixed phrase and asserts the transcript. | Full tier. | 2–4 |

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

- **Archived status for every repository:** github.com pages were refused by this session's proxy, so only README
  evidence is recorded (Piper's "Development has moved").
- **The Vosk small English model's size** (its download host was refused).
- **Parameter counts not on the cards:** the whisper.cpp ggml files, the sherpa Zipformer (only its name says 20M),
  Piper lessac-medium.
- **Not read:** Moonshine's TTS/G2P data licence, the lessac dataset licence page, eSpeak NG's `COPYING.APACHE`
  and `COPYING.UCD`, and the sherpa-onnx release tarball (sizes came from the Hugging Face mirror).
- **Moonshine's ONNX sizes** came from a file listing, not a HEAD; the safetensors sizes were HEAD-checked.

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
| hexgrad/kokoro | `dfb907a02bba8152ca444717ca5d78747ccb4bec` | `LICENSE` (Apache-2.0) |
| sonos/tract | `f370faa13ba10cf586b66b51e437ff72de4a8388` | `LICENSE`, `LICENSE-MIT`, `LICENSE-APACHE` |
| huggingface/candle | `e3e84bdddd7166561f862054a54a82fa49bde1b8` | `LICENSE-MIT`, `LICENSE-APACHE` |

Model cards read: `ggerganov/whisper.cpp`, `csukuangfj/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17`,
`UsefulSensors/moonshine-tiny`, `UsefulSensors/moonshine-base`, `rhasspy/piper-voices`, `hexgrad/Kokoro-82M`
(each `README.md` at `main`, read 2026-12-13).
