<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 802: audio R3B review (janus)

Branch reviewed: `claude/ot126-audio-r3b-b3cb05d`, exact range `b3cb05d13..2ac48e003` (tip `2ac48e003`).

## Verdict: FAIL (two remaining gaps)

1. **Resampler arithmetic, counts, and known-answer tests: PASS.** The Q15 accumulator uses `i64` at [audio_resample.rs](userland/libneo/src/audio_resample.rs:70); `Σ|tap| = 55,036`, so the worst-case absolute accumulator for any 16-bit mono input is 1,803,419,648, and adding the rounding bias still fits in `i32`. The downmix sum also fits in `i32` ([audio_resample.rs](userland/libneo/src/audio_resample.rs:87)). The phase is kept in 0..2 and emits once per three input frames ([audio_resample.rs](userland/libneo/src/audio_resample.rs:64)); `outputs_for` gives `(phase + frames) / 3` ([audio_resample.rs](userland/libneo/src/audio_resample.rs:102)). I independently computed all three impulse vectors with a scalar convolution from the documented equation and committed taps; they match the literal test vectors ([audio_resample.rs](userland/libneo/src/audio_resample.rs:158)). No accumulating fractional phase or long-run drift exists for this exact 3:1 ratio. A too-small output slice counts dropped outputs explicitly in `process` ([audio_resample.rs](userland/libneo/src/audio_resample.rs:83)).

2. **Capture client bounds, overrun reporting, indicator-off rule: FAIL.** Each client read requests at most `min(frames_fitting(out.len()), 480)` frames into a 1,920-byte buffer and processes only the returned frame count ([lib.rs](userland/libneo/src/lib.rs:1817)); the syscall caps reads at one period and validates the caller buffer before copying ([syscall.rs](kernel/src/arch/x86_64/syscall.rs:11062)). The indicator rule is enforced by the kernel lifecycle: capture is refused if the indicator is not visible, and staged samples are discarded before it can turn off ([capture.rs](kernel/src/drivers/audio/hda/capture.rs:660)); the regression cell checks that staged samples are unreadable after the indicator is hidden ([test_harness.rs](kernel/src/test_harness.rs:52104)). However, `Capture16k::read` only returns samples or the syscall errno and never queries/reports `QUERY_OVERRUNS` ([lib.rs](userland/libneo/src/lib.rs:1817)). On an overrun, the queue keeps already staged samples readable and explicitly returns them before draining ([capture_tests.rs](tools/audio-hda-logic-tests/src/capture_tests.rs:63)); this client can therefore return `Ok(n)` for staged data and later `EAGAIN` without telling its caller that an overrun occurred. The underlying query selector exists at [abi_logic.rs](kernel/src/drivers/audio/abi_logic.rs:238), but the client does not use it.

3. **Relay 714 findings: FAIL.** The panic wording finding is fixed: the client now explicitly says `Drop` does not run on panic and documents process teardown cleanup ([lib.rs](userland/libneo/src/lib.rs:1764)). The prior-art corrections are present: the survey now distinguishes the repository MIT license from the port crate's BSD-3-Clause declaration and lists rubato's corrected UTC timestamp ([PR-BODY-2026-12-07-ot126-r3b.md](Plans/PR-BODY-2026-12-07-ot126-r3b.md:23)). The precision-test finding remains open: the docs claim within 0.002 dB ([audio_resample.rs](userland/libneo/src/audio_resample.rs:15)), while the test assertion permits 0.0025 dB ([capture_tests.rs](tools/audio-hda-logic-tests/src/capture_tests.rs:874)). That assertion still allows a response outside the documented limit.

4. **Restack and framebuffer/watchdog scope: PASS.** `git diff 50d045696 b3cb05d13` contains only `Plans/PR-BODY-2026-12-06-ot126-r3.md` (one line changed). The R3B range touches no framebuffer writer or watchdog file; the only kernel file in the range is the capture test-count adjustment ([test_harness.rs](kernel/src/test_harness.rs:4985)).

5. **Prior-art survey licences and dates: PASS.** The only borrowed design is SpeexDSP's windowed-sinc/Q15 approach, explicitly marked as design-only with no code copied ([audio_resample.rs](userland/libneo/src/audio_resample.rs:23)); its BSD-3-Clause claim is consistent with Xiph's COPYING. The listed source commits' UTC timestamps match the survey entries, including rubato `f8711e22` at 2026-11-12 23:09 UTC ([PR-BODY-2026-12-07-ot126-r3b.md](Plans/PR-BODY-2026-12-07-ot126-r3b.md:21)). Nothing is vendored ([PR-BODY-2026-12-07-ot126-r3b.md](Plans/PR-BODY-2026-12-07-ot126-r3b.md:29)).

6. **Kill-switch / kernel unchanged with feature off: PASS.** The R3B kernel diff is confined to the `neo-test-audio-hda-capture`-gated expected counts ([test_harness.rs](kernel/src/test_harness.rs:4985)); there is no production kernel change in the range. The new resampler/client are in libneo and the added neo-init exercise is capture-test scoped ([main.rs](userland/neo-init/src/main.rs:11937)).

7. **Unrelated changes: PASS.** The range consists of the requested resampler/client, relay fixes, decision briefs, UAC1 survey, PR-body restack notes, and the capture-test count update; I found no unrelated change (`git diff --stat b3cb05d13..2ac48e003`).

## Verification

- Read the exact named range and the relay 714 RETURN on `origin/main`.
- Ran an independent scalar Python convolution for the three impulse vectors and computed the absolute accumulator bound. The results matched the committed known-answer vectors.
- Checked the five prior-art commit timestamps through their source repository commit metadata.
- Did not run Cargo tests, a build, or QEMU.

Cleanup: no throwaway worktrees or build outputs were created; nothing to remove.
