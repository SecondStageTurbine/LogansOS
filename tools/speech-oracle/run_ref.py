#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""OT-126 speech S0: run the reference recognizers on the fixture phrases.

Each engine's transcript must equal the phrase's hand-typed transcript after
normalisation, defined once and before the phrases it applies to were run:
lower case; apostrophes removed; anything else but a-z, 0-9 and spaces becomes a
space; "mr", "mrs" and "dr" read as "mister", "missus" and "doctor" (LibriSpeech
spells them out); runs of spaces collapsed. The transcripts in phrases.tsv were typed from human labels
before any engine ran, so an engine can't move the answer (THINK §5a, S0).

Writes expected/<engine>.tsv (phrase id, the engine's raw text) and exits 1 if
any engine misses any phrase. A phrase an engine gets wrong is never relabelled:
it is dropped from phrases.tsv and the drop recorded in README.md's fixture-set
log.

Usage: run_ref.py [cache-dir]   (the directory fetch.sh filled)
"""
import hashlib
import os
import re
import sys
import wave

import numpy as np
import sherpa_onnx

HERE = os.path.dirname(os.path.abspath(__file__))


ABBREVIATIONS = {"mr": "mister", "mrs": "missus", "dr": "doctor"}


def norm(text):
    text = re.sub(r"[^a-z0-9 ]", " ", text.lower().replace("'", "").replace("\u2019", ""))
    return " ".join(ABBREVIATIONS.get(w, w) for w in text.split())


def phrases():
    rows = []
    with open(os.path.join(HERE, "phrases.tsv"), encoding="utf-8") as f:
        for line in f:
            if not line.strip() or line.startswith("#"):
                continue
            pid, clip, pcm_sha, text = line.rstrip("\n").split("\t")
            rows.append((pid, clip, pcm_sha, text))
    return rows


def read_clip(cache, clip):
    """The clip's 16 kHz mono samples as int16: a WAV file, or a row of the
    LibriSpeech sample parquet (`file.parquet#utterance-id`, FLAC inside)."""
    if "#" in clip:
        import io

        import pyarrow.parquet as pq
        import soundfile as sf

        file, uid = clip.split("#", 1)
        table = pq.read_table(os.path.join(cache, file)).to_pylist()
        row = next(r for r in table if r["id"] == uid)
        pcm, rate = sf.read(io.BytesIO(row["audio"]["bytes"]), dtype="int16")
    else:
        with wave.open(os.path.join(cache, clip), "rb") as w:
            assert w.getnchannels() == 1 and w.getsampwidth() == 2, clip
            rate = w.getframerate()
            pcm = np.frombuffer(w.readframes(w.getnframes()), dtype="<i2")
    assert rate == 16000, (clip, rate)
    return pcm.astype("<i2")


def offline(recognizer):
    def run(rate, samples):
        s = recognizer.create_stream()
        s.accept_waveform(rate, samples)
        recognizer.decode_stream(s)
        return s.result.text
    return run


def engines(models):
    # The two S2 candidates (THINK §4a). The Zipformer is left out: see
    # README.md.
    m = os.path.join(models, "sherpa-onnx-moonshine-tiny-en-int8")
    w = os.path.join(models, "sherpa-onnx-whisper-tiny.en")
    return [
        ("moonshine-tiny", offline(sherpa_onnx.OfflineRecognizer.from_moonshine(
            preprocessor=os.path.join(m, "preprocess.onnx"),
            encoder=os.path.join(m, "encode.int8.onnx"),
            uncached_decoder=os.path.join(m, "uncached_decode.int8.onnx"),
            cached_decoder=os.path.join(m, "cached_decode.int8.onnx"),
            tokens=os.path.join(m, "tokens.txt"),
            num_threads=1,
        ))),
        ("whisper-tiny.en", offline(sherpa_onnx.OfflineRecognizer.from_whisper(
            encoder=os.path.join(w, "tiny.en-encoder.onnx"),
            decoder=os.path.join(w, "tiny.en-decoder.onnx"),
            tokens=os.path.join(w, "tiny.en-tokens.txt"),
            language="en",
            task="transcribe",
            num_threads=1,
        ))),
    ]


def main():
    cache = sys.argv[1] if len(sys.argv) > 1 else os.environ.get(
        "SPEECH_CACHE", os.path.expanduser("~/.cache/neo-speech-oracle"))
    rows = phrases()
    os.makedirs(os.path.join(HERE, "expected"), exist_ok=True)
    misses = 0
    clips = {}
    for pid, clip, pcm_sha, _ in rows:
        pcm = read_clip(cache, clip)
        got_sha = hashlib.sha256(pcm.tobytes()).hexdigest()
        if got_sha != pcm_sha:
            print(f"speech-oracle: {pid}: PCM SHA-256 {got_sha}, want {pcm_sha}")
            return 2
        clips[pid] = pcm.astype(np.float32) / 32768.0
    for name, run in engines(cache):
        out = []
        for pid, _clip, _sha, want in rows:
            got = run(16000, clips[pid]).strip()
            ok = norm(got) == norm(want)
            misses += not ok
            print(f"{name}\t{pid}\t{'PASS' if ok else 'MISS'}\t{got}")
            out.append(f"{pid}\t{got}\n")
        with open(os.path.join(HERE, "expected", f"{name}.tsv"), "w", encoding="utf-8") as f:
            f.write("# SPDX-License-Identifier: MPL-2.0\n")
            f.write(f"# {name}'s raw output on phrases.tsv (run_ref.py; requirements.lock)\n")
            f.writelines(out)
    print(f"speech-oracle: {misses} miss(es)")
    return 1 if misses else 0


if __name__ == "__main__":
    sys.exit(main())
