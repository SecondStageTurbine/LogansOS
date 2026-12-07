<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 717: audio R3B narrow re-check (Chad)

Branch checked: `claude/ot126-audio-r3b`, fix `4c92c95ad` on `0357ca30b`.

## Result

PASS — all three requested relay-714 points are fixed.

1. **Documented response and unchanged taps: PASS.** The new
   `decimator_taps_meet_the_documented_limits_across_the_band` test computes a
   float DFT of `TAPS`, sweeps 0..6 kHz and 10..24 kHz every 10 Hz, and asserts
   `<= 0.0025 dB` passband ripple and `<= -71.8 dB` stopband response. It
   passed with `cargo test -p audio-hda-logic-tests
   decimator_taps_meet_the_documented_limits_across_the_band`. The fix changes
   only the response documentation line in `audio_resample.rs`; the committed
   tap literals are unchanged. See
   [capture_tests.rs](tools/audio-hda-logic-tests/src/capture_tests.rs:528),
   [audio_resample.rs](userland/libneo/src/audio_resample.rs:13).

2. **`Capture16k` panic behavior and kernel path: PASS.** Both the API doc and
   PR body say that `panic = "abort"` means `Drop` does not run, `neo-init`
   calls `sys_exit(255)`, and process teardown ends the stream. The named path
   is present: `Detached::release` calls `HandleTable::release_audio`, the
   last table entry calls `AudioStream::release` → `kill`, and the capture
   service's next pass calls `capture::teardown`. See
   [lib.rs](userland/libneo/src/lib.rs:1764),
   [PR body](Plans/PR-BODY-2026-12-07-ot126-r3b.md:14),
   [neo-init panic handler](userland/neo-init/src/main.rs:9329),
   [abort profiles](Cargo.toml:185),
   [process release](kernel/src/sched/process.rs:2125),
   [audio release](kernel/src/sched/process.rs:2372),
   [stream kill](kernel/src/drivers/audio/stream.rs:92), and
   [capture teardown](kernel/src/drivers/audio/hda/capture.rs:257).

3. **Prior-art licences and UTC dates: PASS.** The table now records rubato
   `f8711e22` as 2026-11-12 23:09 UTC, and rust-av/speexdsp-rs `7c67def4` as
   2026-02-02 13:14 UTC. It correctly distinguishes the repository's MIT
   licence from the resampler crate's BSD-3-Clause declaration. The table
   identifies the licence files/manifests used. See
   [PR body](Plans/PR-BODY-2026-12-07-ot126-r3b.md:21).

