<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Decision brief: how Arthur starts listening (OT-126, D3)

**For J.c.** One question: does Arthur listen only while you hold a key (push-to-talk), or all the time for a wake
phrase ("Computer, wake up")? Source: `docs/RESEARCH-2026-12-04-arthur-voice-FINDINGS.md` §2, §6 and §7.

**What exists now (rung 3):** the microphone works through a capability only test images hold. A red **MIC** strip,
drawn by the kernel, is on whenever the microphone is recording, and nothing can hide it. Capture can be converted to
the 16 kHz mono that speech models use (R3B). Nothing in a normal image can use the microphone yet; this decision
says who may.

## The options

| | A. Push-to-talk only | B. Wake phrase, always listening | C. Push-to-talk now, wake phrase as an opt-in later |
|---|---|---|---|
| **What you'd do** | Hold a key (say, Super+Space), speak, let go | Say "Computer, wake up", then speak | A at first; later, turn on B in Settings if you want it |
| **What you'd see** | The red MIC strip only while the key is held | A listening sign on screen whenever Arthur is listening, which is all the time unless you turn it off | As A, then as B once you turn it on |
| **Build depth** | Small. Arthur's listener holds the capture capability; the key starts and stops a bounded capture (30 s cap). No new model. | Large: rung 5. A wake-word frontend (feature extraction), an int8 streaming-convolution runtime we don't have, and a trained model for each phrase. Then measuring false wakes over about 30 hours of negative audio per phrase before it can be trusted | Small now; rung 5 later, unchanged |
| **Model or data to ship** | None | A small detector per phrase: microWakeWord (training code Apache-2.0), about 50 KB each. Training needs **licensed** speech and noise for negatives; the stock openWakeWord phrase models are non-commercial (CC-BY-NC-SA) and can't ship; Porcupine is a closed engine with an account key | None at first |
| **Privacy** | The microphone is open only while you hold the key | The microphone is open continuously. Only a 2-second rolling buffer is kept, in memory, and nothing leaves the machine. But "always listening" is the honest description | As A until you opt in |
| **Power** | None while idle | Continuous capture and detection; target under 5% of one core. It keeps the CPU from its deepest idle; the battery cost is to be measured | As A until you opt in |
| **Sleep and off** | n/a | Works with the screen off. Waking the machine from sleep or off by voice needs special low-power hardware and is a separate, uncertain feature | — |

## Recommendation: C
Push-to-talk gets Arthur's ears working soonest, with nothing always-on and no model to train. The wake phrase,
which is your vision ("Computer, wake up"), stays the goal. It is built as rung 5 and switched on by you, never on by
default.

## What I need from you
1. **A, B or C?** (Recommended: C.)
2. **If B or C:** while Arthur is only waiting for the wake phrase, may the screen show a calmer **"listening for
   'Computer, wake up'"** sign, with the red MIC strip reserved for when he is actually taking an utterance? Or must
   the red strip be on the whole time? Today's rule (rung 3) is: any capture means the red strip. A softer
   wake-only sign would be a deliberate change to that rule, so it is yours to make.
3. **The phrase or phrases:** "Computer, wake up", "Hey Arthur", or both. Each is a separately trained and tested
   model.
4. **The push-to-talk key:** a suggestion is Super+Space. Any key works.
