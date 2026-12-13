<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 833 — OT-126 speech THINK design review

Reviewed `docs/THINK-2026-12-13-ot126-speech.md` at `dcb2ad8d3` on `claude/ot126-speech-think`, as dispatched. Design review only; no code, build, or tests run.

## 1. Survey licenses, pins, archive status, and Vosk model size — FAIL

Sections 2–3 and 7, and Sources, correctly identify the pinned repositories and most code/model license families. I checked the cited commit dates through GitHub's commit API and license files at the pins; I also checked each GitHub repository's archived flag and the Vosk model's raw download headers.

Two dates in the tables do not match the pinned commits: Vosk `7b0aeca69cd6` is dated **2026-12-10**, not 2026-12-11 (section 2, line 28); Moonshine `d8d8fa29d05c` is **2026-11-06**, not 2026-11-05 (section 2, line 31). Kaldi, whisper.cpp, sherpa-onnx, Piper (both repositories), eSpeak NG, Kokoro, tract, and candle match the reported dates. Of the surveyed repositories, `rhasspy/piper` is archived; the others are not archived as of this review. The exact Vosk small English model zip is **41,205,931 bytes** (`vosk-model-small-en-us-0.15.zip`, HTTP 200 Content-Length), resolving the size unknown in section 7, line 142.

The licenses checked support the stated MIT/Apache/GPL designations, subject to per-model/data terms. The rule in sections 3 and 6 is sound: do not copy eSpeak NG or `piper1-gpl` GPL material. The English Moonshine STT models are MIT; that does not grant MIT terms to Moonshine's separately licensed TTS/G2P assets (see item 2).

## 2. TTS phonemizers and Moonshine TTS/G2P data — FAIL

Section 3, lines 70–76 overstates the dependency: **not every TTS route reaches eSpeak NG**. Piper's phonemization path does. Kokoro's `misaki` English path can fall back to eSpeak for OOV words, but this is a dependency choice, not an unavoidable path for all inference. Moonshine's own English G2P bundle uses a CMU-style lexicon plus an OOV ONNX grapheme-to-phoneme model; its Kokoro runtime bundle accepts phoneme input and does not make eSpeak a universal inference dependency. The pinned Moonshine `core/moonshine-tts/data/en_us/README.md` documents those assets and their provenance.

A missed permissive option is [Kyubyong/g2p](https://github.com/Kyubyong/g2p): Apache-2.0 English G2P, using CMUdict for known words and a neural model for OOV words. It is a candidate for study, not a license-complete product choice; its full dependency and model/data provenance still need review. The project also has an MIT rule-based multilingual G2P option at [roedoejet/g2p](https://github.com/roedoejet/g2p), whose language coverage/rules should be checked against the selected voice.

I read the pinned Moonshine `LICENSE`, `docs/license.md`, and `core/moonshine-tts/data/README.md`, plus the English and Kokoro asset READMEs. Moonshine explicitly says TTS/G2P models and data are **not covered by the repository's MIT default**; each asset follows its own README and source terms. The aggregate data README is provenance/layout documentation, not an umbrella license. The English README identifies CMUdict-derived pronunciations, an eSpeak-based filtering step, and an OOV model trained in-repository, but does not state an explicit license grant for the shipped English bundle. The Kokoro README points back to the upstream Kokoro model/voice assets, but likewise is not a blanket license for every item under Moonshine's data tree. Therefore the TTS/G2P bundle's distribution license is **unresolved**; do not treat Moonshine's code or STT MIT license as covering it.

## 3. Native model plus executor ops versus a ported inference engine — FAIL (architecture sound; cost not counted)

Section 4, lines 89–107 is consistent with Bible Article 2.4 and its clarification in Article 2.5 (`docs/bible.md:50-51`; `docs/ADR-001-monolithic-kernel-reaffirmation.md:26-30`). The speech process may do capture handling, frontend work, endpointing, tokenization, and decode control while model inference is invoked through the kernel syscall/executor. A userland whisper.cpp/ONNX/tract/candle inference runtime would move inference out of the governed syscall path; the THINK correctly labels that as requiring a J.c. architecture decision. This is also consistent with relay 443's boundary (`docs/RESEARCH-2026-12-04-arthur-voice-FINDINGS.md:126`). The native route is therefore the sound recommendation under the current invariant.

The implementation cost is only a family-level sketch, not a count. For STT, section 4, lines 91 and 101–110 names Conv1D, encoder self-attention, decoder cross-attention, streaming cache/state, positional handling, plus the log-mel/fbank frontend and userland decode/tokenizer. TTS adds transposed convolution, LSTM, and an iSTFT vocoder. The number of missing op *types*, variants, and graph nodes is not established; S2 (section 5, lines 120–121) is the planned graph inventory, so a reliable count cannot precede it. The stated S3 estimate of 4–8 cycles is explicitly graph-dependent. Record the item as unresolved sizing, not a measured estimate.

## 4. S0–S4 slices, independent oracles, and order — FAIL (testability mostly present; oracle contract incomplete)

Section 5, lines 116–126 gives bounded gates for each slice, and the sequence is broadly sensible: pin references, validate the frontend/capture path, inventory graphs before committing to ops, add ops incrementally, then integrate with Arthur. In particular S2 precedes S3, so model choice and op work can be based on counted graph coverage.

The independent-oracle claim is not fully established. S0's fixed WAVs and pinned weight hashes are useful, but generated reference transcripts/intermediate tensors alone are outputs of the same host engines being used as references; the few spoken phrases have no stated independently authored expected transcripts, and neither reference executable/build nor WAV hashes are specified (section 5, line 118). R1B oracle tones are useful capture/transport fixtures but are not speech-recognition correctness labels. S1 can independently check frontend math against pinned reference features, with a declared tolerance (line 119); S2 is an auditable graph inventory (line 120); S3 can compare each op to separately implemented host-runtime tensors and retain the hand-laid `.neom` byte example (section 4, line 110; section 5, line 121). S4's fixed-phrase QEMU assertion needs its expected transcript fixed independently of the tested decoder (line 122). Add hashes for the audio/reference artifacts, labeled transcripts for each speech fixture, and a stated numerical tolerance/oracle provenance before calling all slices independently oracle-backed.

## 5. Privacy and capture — PASS, with one policy detail to make explicit

Sections 1, 4, and 5 describe local capture, inference, models from NeoFS, and local host references; there is no design path sending audio or recognized text off-device. The capture client requires `AudioCapture`, cannot inherit/grant/derive that capability, and the mic indicator is lit while the stream is open (section 1, lines 9–16). This agrees with the audio R3 indicator-before-capture rule (`docs/THINK-2026-12-04-audio-rung0-hda-design.md:124-126,181`). The design does not propose always-on capture or network upload.

For a product-level guarantee, the speech process's network authority should remain absent (or be explicitly denied) and the privacy statement should say that no audio/transcript egress is part of this feature; the THINK currently establishes this by omission of an egress path rather than a separate policy statement.

## 6. J.c. decisions and invariants — PASS

The THINK explicitly leaves the audition choice between Kokoro George and Fable, and any GPL exception for a phonemizer, to J.c. (opening, lines 9–11). The current Moonshine TTS/G2P license gap is an additional shipping blocker that should be surfaced for a decision only after the per-asset grants are established. The product STT choice is described as retaining relay 443's provisional Moonshine-first/Whisper-reference position, with Zipformer as second candidate; S2 and actual measurements remain necessary before implementation selection (sections 1–2 and 5).

Nothing in the recommendation relaxes an invariant: route A keeps model inference in the governed kernel executor; the speech feature is default-off; GPL sources are read-only; capture remains capability-gated and indicated. Routes B/C are described as architecture changes requiring J.c.'s direction, not silently adopted. The per-process network restriction noted above would make the local-only promise explicit.

## Sources checked

Primary-source checks used the pinned upstream commits and raw files, GitHub repository metadata (`archived`), and the Vosk model host's HTTP headers. Relevant raw paths include `LICENSE`/`COPYING` for each pinned repo; Moonshine `LICENSE`, `docs/license.md`, `core/moonshine-tts/data/README.md`, and `core/moonshine-tts/data/en_us/README.md`; [Moonshine TTS data README](https://github.com/moonshine-ai/moonshine/blob/d8d8fa29d05ca67441a7719e70099f9f48917a93/core/moonshine-tts/data/README.md); [Vosk model archive](https://alphacephei.com/vosk/models/vosk-model-small-en-us-0.15.zip); and [Kyubyong/g2p](https://github.com/Kyubyong/g2p).

**Cleanup:** no throwaway checkout/worktree or build output was created; nothing was removed.
