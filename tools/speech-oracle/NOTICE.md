<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Speech oracle: third-party material

Nothing below is committed as audio. `fetch.sh` downloads it into a cache. The transcripts in
`phrases.tsv` and `dropped.tsv` are typed from the corpus's own transcripts, so they are
LibriSpeech material and carry its attribution.

## LibriSpeech
- **Title:** LibriSpeech ASR corpus ("Librispeech: an ASR corpus based on public domain audio
  books", ICASSP 2015).
- **Creators:** Vassil Panayotov, Guoguo Chen, Daniel Povey and Sanjeev Khudanpur.
- **Licence:** Creative Commons Attribution 4.0 International (CC BY 4.0),
  https://creativecommons.org/licenses/by/4.0/
- **Where the licence is stated:** the corpus's dataset card, read raw at a pinned revision:
  https://huggingface.co/datasets/openslr/librispeech_asr/raw/71cacbfb7e2354c4226d01e70d77d5fca3d04ba1/README.md
  ("Licensing Information: CC BY 4.0"; "Dataset Curators": the four creators above; the
  citation). The corpus's home is https://www.openslr.org/12/. The recordings it is cut from
  are LibriVox's public-domain audiobooks.
- **Changes:** none to the audio. The transcripts here are lower-cased and normalised as
  `README.md` describes.

| File | What it is | How it was identified |
|---|---|---|
| `libri-0.wav` | test-clean `1089-134686-0001` | Its 16-bit samples hash to the same SHA-256 (`2aa0a48c…`) as `test_wavs/1089-134686-0001.wav` in `csukuangfj/icefall-asr-librispeech-pruned-transducer-stateless3-2022-05-13` @ `b1e1c26cc58e6399912d4b50bef92139efa5eb73`, which names the file by its utterance id. The repo it is fetched from (`sherpa-onnx-streaming-zipformer-en-20M-2023-02-17`, Apache-2.0 for the model) names it `0.wav` and states no licence for it. |
| `libri-1.wav` | test-clean `1221-135766-0001` | Same check against that repo's `test_wavs/1221-135766-0001.wav` (`662b170e…`). |
| `librispeech-dummy.parquet` | 73 dev-clean utterances (`hf-internal-testing/librispeech_asr_dummy`) | Every row carries its speaker, chapter and utterance id; the phrases use `1272-128104-0000` to `-0010`. The sample's own card states no licence; the licence is LibriSpeech's, above. |

## Not used for its licence
`jfk.wav` (whisper.cpp's `samples/`) was fetched in the first run as p03. No source states the
recording's licence: whisper.cpp's MIT licence covers its code, and `samples/README.md` says only
"public audio files". It was dropped (`dropped.tsv`) and is no longer fetched.

## Models
The Moonshine Tiny and Whisper `tiny.en` exports are fetched from `k2-fsa/sherpa-onnx`'s
`asr-models` release and run, not redistributed. Moonshine Tiny: MIT, from the `LICENSE` inside
the pinned archive (Copyright (c) 2024 Useful Sensors). Whisper `tiny.en`: Apache-2.0, stated by
OpenAI's model card at a pinned revision (`sources.tsv`); the archive carries no licence file.
The first S0 commit recorded Whisper as MIT (the licence of OpenAI's code, not the weights' card).
