<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 557: audio R2A review (Janus, GPT-6.1-Sol, high)

MODEL: GPT-6.1-Sol, EFFORT: high. A contained-driver review that touches DMA coherence (the controller's snoop
write), so the higher model.

BRANCH: `codex/r2a-review-janus` (`git fetch origin && git checkout -B codex/r2a-review-janus origin/main`).
RETURN: `Plans/RETURN-2026-12-05-r2a-review-janus.md`.

R2A is Seat O's (Claude-authored) third audio rung: the Lenovo 80E3's route (AMD `1022:780d` controller, Conexant
CX20751/2 codec), diagnostics and the bare-metal runbook section. It is on `claude/ot126-audio-r2a` @ `eba97888e`,
stacked on R1B `84da0ea74` (both pushed with no PR, landing mode). Review `84da0ea74..eba97888e` only: 5 commits,
14 files, ~1,500 lines.

Read with:
```
git fetch origin
git show origin/main:Plans/DISPATCH-2026-12-05-relay-557-audio-r2a.md
git show origin/main:docs/THINK-2026-12-04-audio-rung0-hda-design.md      # §7 row 3
git fetch origin claude/ot126-audio-r2a && git diff 84da0ea74 eba97888e
```
Seat O's plan, the PM's decisions (A, B, C) and its build report are comments on PR #157 (2026-12-05 21:09, 21:29,
21:55 UTC). RAG: `http://127.0.0.1:8404/health`; if it's down, note it and read files directly.

The PM's decisions to check against:
- A: feature `audio-bringup` pulls `audio-playback-root`; a `compile_error!` forbids it with `product`; the root
  goes only to a fixed bring-up process that plays the program and exits.
- B: the codec fixture is shape-only (no raw ALSA dump) and says so; the first boot's inventory is the gate.
- C: the snoop register value comes from FreeBSD with commit and SHA in a comment.

## Checklist (pass/fail with file:line; a concrete input for any fail)

1. The snoop write applies only to AMD/ATI vendor IDs, touches only the documented bits (keeps 7:3), reads back, and
   refuses (`snoop-not-set`) on mismatch. No other config-space write is added.
2. Route selection on the CX20751/2 shape picks speaker `0x17` from DAC `0x11` and headphone `0x16`, and refuses
   cleanly on every negative graph in the plan (no speaker, HDMI-only, too deep, shared or separate DACs).
3. Gain: starts at -20 dB on a real image; 0 dB is reachable only under neo-test; the attenuation step arithmetic is
   right for 0.25 dB steps and for amps without a 0 dB point.
4. EAPD on at START and off at STOP, in an order that can't pop or leave the amp on after a failure.
5. Jack polling is bounded and debounced; a route switch can't race a running stream into a state the R1B machine
   doesn't allow.
6. No private or vendor verb is sent (only the generic verb table); TCSEL is never written.
7. Decision A holds: `audio-bringup` and `product` can't build together, no user-run image holds the root, and the
   bring-up process exits after its program (including the XRUN-restart loop being bounded).
8. Decision B and C are written into the fixture, the source comments and the PR body draft.
9. With audio off, nothing new is compiled in (the kill-switch claim).
10. Prior art: the survey table (Linux conexant.c and intel.c read for behavior only, FreeBSD hdac/hdaa, OpenBSD
    azalia) is present, licences and dates hold, and no GPL code is copied.

RETURN is docs-only: no close-gate run and no disk reclaim.
