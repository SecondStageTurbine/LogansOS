<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# DISPATCH — relay 443 (Jarvis): Arthur's voice, research (OT-126, research only, no code)

MODEL: GPT-6.1-Sol. EFFORT: high. This is a broad research job across audio hardware, speech models and our
inference path. It needs careful reading of specs, models and licenses.

WORKTREE: your own worker folder (never another coder's, never the repo root).
BRANCH:   `codex/arthur-voice-research-jarvis` (`git fetch origin && git checkout -B codex/arthur-voice-research-jarvis origin/main`)
READ:     `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-04-relay-443-arthur-voice-research.md`

## Why
J.c. (2026-12-04): *"I sit down at my computer and say, 'Hey Arthur, wake up' or 'Computer, on' and I hear Arthur
say, 'Good afternoon JC, what's up?'"* Arthur has no voice today: there is no audio driver, no wake word, no speech
recognition and no speech synthesis. Seat L builds Arthur acting (OT-125, `Plans/DISPATCH-2026-12-04-seat-l-arthur-acts.md`).
This relay researches the voice half, so its build can be planned. **Write no code.**

## Read first (`git show origin/main:<path>`)
- `CLAUDE.md`: these sections:
  - "Unfamiliar features";
  - driver trap-mining;
  - I-14;
  - the byte-oracle rule;
  - "No human-labor time estimates".
- `docs/VISION-arthur.md` §3 item 3 (I/O modalities), `docs/VISION-arthur-persona.md`, and OT-46 in
  `docs/OPEN-THREADS.md` (Arthur is an understated English butler: that sets the voice).
- Our inference path: `kernel/src/` inference syscalls, the `.neom` format (`docs/ADR-028-*`), and `userland/neo-arthur/`.
  Find which tensor operations we support today.

## Checklist: answer each in the findings document, with sources
1. **The audio hardware on our two laptops.**
   - The **Lenovo 80E3** (AMD A8-6410): believed to be classic Intel HD Audio (HDA) with a Realtek codec. Confirm it
     from public Linux probes for 80E3 machines.
   - The **ASUS Zenbook S14 UX5406AA** (Intel Lunar Lake): likely a DSP (SOF) with SoundWire and digital mics, which
     is much harder.
   - For each: the controller, the codec, how the built-in microphone and speakers are wired, the firmware it needs
     and its license, and the Linux and BSD prior art.
   - Also cover USB audio (USB Audio Class 1/2) as a path that works on both, through our xHCI stack.
   - Recommend the first audio target.
2. **Wake word.** "Hey Arthur" and "Computer, on". Cover:
   - small always-on detectors (for example openWakeWord, microWakeWord, Porcupine), with license, model size,
     compute cost, and how a custom phrase is trained;
   - false-wake and missed-wake rates, if published;
   - what runs continuously, and at what CPU cost.
3. **Speech recognition.** Whisper (and whisper.cpp), Moonshine, Vosk, and others. For each, give:
   - the license, model sizes, accuracy, and latency on a laptop CPU;
   - the tensor operations it needs, against what our inference path supports today: what's missing?
4. **Speech synthesis, a British butler's voice.** Piper, Kokoro, and others. For each, give:
   - the code license **and each voice's license** (they often differ: check them);
   - the quality, and the speed on a laptop CPU;
   - the operations needed against ours;
   - whether a suitable British male voice exists under a license we can ship.
5. **The pipeline:** wake → listen → recognize → Arthur → speak. Cover the latency budget at each step, how audio
   buffers move between driver, process and model (fenced DMA, I-14(c)), and barge-in (talking over Arthur).
6. **Privacy.** The microphone must be a capability the owner grants. Cover:
   - a visible indicator whenever it's live;
   - nothing leaves the machine;
   - what the wake-word detector can and can't keep.
7. **"Computer, on" from off.** Waking from sleep or a screen-off idle state by voice. What needs sleep/wake
   support, and what can work from an idle, screen-off state instead?
8. **The capability ladder.** The rungs from "play a tone" up to the full scenario. For each rung give:
   - its dependencies;
   - how many uncertain build-and-test cycles it likely takes (no calendar or person-time estimates);
   - how it's gated: QEMU emulates HDA (`-device intel-hda -device hda-duplex`) and USB audio, so say what can be
     gated in CI.
9. **A recommendation:** the first rung, the models to pick, and the decisions J.c. needs to make (for example, which
   voice).

## Rules
- Exact values (IDs, register offsets, model hashes) come from raw files fetched with `curl` or `git`. Cite the URL
  and commit for each.
- The repo is public: no personal details, addresses or hostnames. Don't commit model weights or vendor binaries.
- No human-labor time estimates.

## RETURN
Push `docs/RESEARCH-2026-12-04-arthur-voice-FINDINGS.md` (first line `<!-- SPDX-License-Identifier: CC-BY-4.0 -->`)
on branch `codex/arthur-voice-research-jarvis`. Put a one-paragraph summary at the top. The PM banks it.

RAG (semantic code search) is available for this project. Use it for conceptual "where is X done?" questions; grep
still wins for exact symbols. Health-check first: `Invoke-RestMethod http://127.0.0.1:8404/health`. If it's down, note
that in your RETURN and use direct file reads. The PL manages the RAG. Example query:
`$body=@{query='inference syscall tensor operations matmul'; top_k=5}|ConvertTo-Json; Invoke-RestMethod -Uri http://127.0.0.1:8404/search -Method POST -Body $body -ContentType "application/json"`

**Disk reclaim:** this relay is docs only, so `cargo clean` isn't needed. Keep your folder.
