<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relays 550-551: audio R1B (playback capability and PCM calls), reviewed before its PR opens

R1B is Seat O's (Claude-authored) second audio rung: the playback capability, four new syscalls and a 2-second
tone, behind `audio-hda`, default off. It sits on #157 (R1A, `c6507c62`) as branch `claude/ot126-audio-r1b` @
`ce1bea20f`, pushed with no PR yet (landing mode). Review the diff `c6507c62..ce1bea20f` only: about 4,900 lines, mainly
`kernel/src/drivers/audio/` (`abi_logic.rs`, `codec_logic.rs`, `stream.rs`, `hda.rs`), `kernel/src/arch/x86_64/syscall.rs`,
`kernel/src/sched/process.rs`, `kernel/src/errno.rs`, `tools/audio-hda-logic-tests` and `tools/audio-wav-oracle`.

The approved ABI, from Seat O's proposal and the PM's answers (#157 comments, 2026-12-05 07:16 and the PM reply):
- syscalls `0x1D0` audio_open, `0x1D1` audio_write, `0x1D2` audio_control, `0x1D3` audio_query; `0x1D4` reserved
  (not dispatched); all return ENOSYS with `audio-hda` off; nonzero unused argument registers give EINVAL;
- `Handle::AudioPlayback` (kernel-minted only, no create syscall) and `Handle::AudioStream` (installed as a child of
  the playback cap, so revoking the cap reaches every stream); rights SUBMIT 0x01, CONTROL 0x02, QUERY 0x04;
- `AudioConfigV1`, 32 bytes, with hand-laid byte fixtures (design §3.2); only 48 kHz / stereo / S16LE / 480 frames /
  4 periods is accepted, others ENOTSUP; ENODEV = -19 and ENOTSUP = -95;
- the root cap goes only to the neo-test fixture process;
- the PM's note-5 ruling: playback on no-iommu / iommu-not-driven machines runs under the fenced arena with the
  platform notice.

Read with:
```
git fetch origin
git show origin/main:Plans/DISPATCH-2026-12-05-relays-550-551-audio-r1b.md
git show origin/main:docs/THINK-2026-12-04-audio-rung0-hda-design.md
git fetch origin claude/ot126-audio-r1b && git diff c6507c622175f485bac0b289207cd9b6240ec5e7 ce1bea20f
```
Earlier reviews of R1A: `Plans/RETURN-2026-12-05-pr157-r1a-review-janus.md`, `...-pr157-r1a-security-depak.md`,
`...-pr157-recheck-janus.md` (all on main).

RAG is available (health: `http://127.0.0.1:8404/health`); if it's down, note it and read files directly.

Answer each item pass/fail with the enforcing `file:line`, and a concrete input for any fail. Push your RETURN
(docs-only: no close-gate run, no disk reclaim).

## Relay 550: code and syscall review (Chad, GPT-6.1-Sol, high)

BRANCH: `codex/r1b-review-chad` (`git checkout -B codex/r1b-review-chad origin/main`).
RETURN: `Plans/RETURN-2026-12-05-r1b-review-chad.md`.

1. The syscall numbers, arguments and results match the approved ABI above; 0x1D4 is not dispatched.
2. Every user pointer (config, PCM) is copied in with length and range checks before use; no kernel read past
   `config_len` or `frames * 4` bytes.
3. `AudioConfigV1` parsing matches the hand-laid fixture byte for byte; every malformed field gives EINVAL and every
   valid-but-unsupported one ENOTSUP.
4. The stream state machine (STOPPED/RUNNING/XRUN/FAILED) has no transition the design doesn't list, and START with
   fewer than two queued periods is refused.
5. One active stream: a second audio_open gives EBUSY, and closing the first allows a new one.
6. Depak's R1A notes 1-2 are closed: the BDL base is a `FencedDmaAddr` with the whole span checked, and each codec
   response is matched to its outstanding verb.
7. `stop()` returns failure if MSI Enable doesn't read back clear (Janus's note), and that leads to quarantine.
8. With `audio-hda` off, all five numbers give ENOSYS and nothing new is compiled in.
9. The byte oracles (config fixture, PCM fixture, the WAV oracle) are independent of the writer and reader code.

## Relay 551: capability and security review (Dexter, DeepSeek, high)

BRANCH: `codex/r1b-security-dexter` (`git checkout -B codex/r1b-security-dexter origin/main`).
RETURN: `Plans/RETURN-2026-12-05-r1b-security-dexter.md`.

1. Only the kernel mints `AudioPlayback`; no syscall path creates one or widens its rights.
2. A stream's rights are the intersection of the cap's rights and the stream mask; SUBMIT, CONTROL and QUERY are each
   enforced on the call that needs them.
3. Revoking the playback cap (or an ancestor) reaches every stream, wherever it's held, including during a write in
   progress: a copy racing a revoke loses and publishes nothing.
4. Teardown after revoke stops DMA within the design's 100 ms budget and leaves no PCM buffer reachable by the device.
5. Every PCM and BDL buffer comes from the fenced arena; no user address ever reaches a DMA register.
6. Locking: `AUDIO_STREAM` sits above `AUDIO_DRIVER`; no hardware access happens under `CAP_GRAPH`; the ISR takes
   neither. Name each pitfall-bank entry (`docs/concurrency-pitfalls.md`, including the new CP-117) the change touches
   and say whether it is guarded.
7. On no-iommu / iommu-not-driven machines, playback follows the PM's note-5 ruling and claims no isolation the
   platform doesn't give.
8. Anything a malicious holder of a stream handle can do beyond playing audio: list it.
