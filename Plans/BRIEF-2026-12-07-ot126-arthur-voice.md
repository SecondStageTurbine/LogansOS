<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Decision brief: Arthur's voice (OT-126, ladder rung 7)

**For J.c.** One question: which voice Arthur speaks with. Source: `docs/RESEARCH-2026-12-04-arthur-voice-FINDINGS.md`
§4 (synthesis, with the licence audit of each British voice).

**What exists now:** Arthur can play sound through the speaker (rungs 1 and 2), but he has no voice: nothing
turns text into speech yet. All speech must be generated on the machine; nothing goes to the cloud.

## The options

| | A. Kokoro, "George" | B. Kokoro, "Fable" | C. Piper, a British VCTK speaker | D. A fixed greeting first |
|---|---|---|---|---|
| **What you'd hear** | A natural British male voice (the more natural engine of the two) | Kokoro's other British male voice | A British male voice; less natural than Kokoro, simpler to run | Arthur says a few fixed lines ("Good afternoon, J.c., what's up?") in the chosen voice, before he can say anything else |
| **Licence** | Apache-2.0 for the code and the voice | Apache-2.0, the same | The training data is CC-BY-4.0 (attribution). The grant for the model weights themselves still has to be confirmed | The recordings are generated once from A or B, which are Apache-2.0 |
| **Size to ship** | About 82M parameters: about 328 MB as stored (F32). A quantized copy would be smaller (to be measured) | The same model; only the voice entry differs | About 77 MB | A few short audio files |
| **Speed (published, desktop i7-9700K, Python ONNX)** | About 3.7x faster than real time (RTF 0.273); a short sentence's first sound in 0.64 s, but a long paragraph's first sound took 5.1 s, so speech must be chunked. The Lenovo's speed is unknown | The same | 7x to 27x faster than real time (RTF 0.145 / 0.037), measured on US voices; the British voice and the Lenovo are unmeasured | Instant |
| **Build depth** | Large. A neural TTS runtime we don't have (attention, LSTM, a vocoder). **Plus a text-to-phonemes front end:** the usual one (eSpeak) is GPL and can't ship, so we need our own or a permissive one | Same as A | Large, and the same front-end problem | Small: play files through the existing playback path |
| **Not offered** | | | Piper "Alan": its card says all rights reserved, not for commercial use. eSpeak: GPL. Celebrity sound-alikes: never | |

## Recommendation
1. **Listen to George and Fable**, Kokoro's two British male voices, and pick one. You can hear them before we build
   anything: I can render the same five sentences in each, on a build machine, as audio files for you (a greeting, a
   number, an error, "I can't do that yet", and a long file name).
2. **Do D next, in the voice you pick.** Arthur greets you in that voice early, using the playback we already have,
   while the full speech engine (A or B) is built as rung 7. The greeting files are generated once, on a build
   machine, from the Apache-2.0 model.
3. **C stays the fallback** if Kokoro proves too slow on the Lenovo.

## What I need from you
1. **George, Fable, or neither?** (Recommended: listen to both, then decide.) May I render the five audition sentences
   for you?
2. **Yes or no to the fixed greeting (D) as the first thing Arthur says**, and its exact wording.
3. **On the front end:** using eSpeak (GPL) only as a tool on the build machine is allowed by our rules, because
   nothing of it ships. On the machine itself, we write or adopt a permissive one. No exception to the GPL rule is
   needed or asked for.
