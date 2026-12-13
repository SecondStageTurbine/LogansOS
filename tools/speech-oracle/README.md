<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Speech oracle (OT-126, slice S0)

The independent reference that the native speech-to-text work is checked against
(`docs/THINK-2026-12-13-ot126-speech.md` §5, §5a). Host only: nothing here runs in the kernel
or in a gate.

## What it holds
- `phrases.tsv`: the fixture phrases. Each transcript was **typed by hand from a human-written
  label** (the LibriSpeech transcript, or the speech's published text) before any engine ran on
  the phrase. Each clip is pinned by the SHA-256 of its samples (16-bit little-endian PCM, 16 kHz
  mono).
- `sources.tsv`: every file `fetch.sh` downloads, pinned by SHA-256, with its licence. **No audio
  or weights are committed.**
- `fetch.sh [cache]`: downloads `sources.tsv` into a cache directory (default
  `~/.cache/neo-speech-oracle`), refuses any file whose SHA-256 differs, and unpacks the model
  bundles.
- `run_ref.py [cache]`: runs the reference recognizers on every phrase, checks each transcript
  against the hand-typed one, and writes `expected/<engine>.tsv` (each engine's raw text). Exits
  1 on any miss, 2 if a clip's samples don't match their pin.
- `requirements.lock`: the Python packages it was run with (`sherpa-onnx` 2.0.4, ONNX Runtime
  1.32.0, NumPy, soundfile, PyArrow).
- `dropped.tsv`: phrases removed from the set, with why (below).

## The references
The two candidates slice S2 chooses between (THINK §4a), both run through `sherpa-onnx` 2.0.4's
Python package:
- **Moonshine Tiny (English)**: `sherpa-onnx-moonshine-tiny-en-int8` (MIT; int8 export).
- **Whisper `tiny.en`**: `sherpa-onnx-whisper-tiny.en`, the fp32 encoder and decoder (MIT).

Not used, and why:
- **The Zipformer en-20M** (the THINK's third reference) dropped the first one to three words of
  two of the first three clips in a trial run through `sherpa-onnx`'s streaming recognizer
  (endpoint detection off). The cause wasn't investigated: after §4a it isn't an S2 candidate.
- **whisper.cpp** (the THINK named it as a host reference) is not built here: building it from
  source wasn't available in this session. `sherpa-onnx`'s Whisper is the only Whisper
  implementation in S0, so there is no second implementation to cross-check it against yet.

## Normalisation (fixed before the phrases it applies to were run)
Lower case; apostrophes removed; every other character but a–z, 0–9 and space becomes a space;
the words `mr`, `mrs` and `dr` read as `mister`, `missus` and `doctor` (LibriSpeech spells them
out); runs of spaces collapsed. Nothing else: British and American spellings, and "for ever"
against "forever", are different words here.

## The rule for a miss
A phrase an engine gets wrong is **never relabelled** and the normalisation is never widened to
let it pass. The phrase moves from `phrases.tsv` to `dropped.tsv`, with the engine, its output and
the commit that dropped it, so the goldens never learn a mistake and the set's history stays
visible.

## Fixture-set log
| Commit | Change |
|---|---|
| (this commit) | The first set: p01–p12 (p01–p02 and p03 from single clips, p04–p12 from the LibriSpeech sample). |
