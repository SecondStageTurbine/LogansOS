// SPDX-License-Identifier: MPL-2.0
//! The oracle proves itself (design §4.2): the reference program is
//! accepted; silence, a 44.1 kHz label, wrong pitch, half duration,
//! swapped channels, dual mono, a gap, clipping and truncation are each
//! rejected. None of these WAVs comes from the driver under test.

use super::*;

#[allow(dead_code)]
#[path = "../../../userland/libneo/src/audio_fixture.rs"]
mod fixture;

/// A minimal stereo 48 kHz S16 WAV, laid out by hand: RIFF size 40
/// (36 + 4 data bytes), a 16-byte fmt chunk, one frame (1, -1).
const MINIMAL: [u8; 48] = [
    b'R', b'I', b'F', b'F', 0x28, 0x00, 0x00, 0x00, b'W', b'A', b'V', b'E', //
    b'f', b'm', b't', b' ', 0x10, 0x00, 0x00, 0x00, //
    0x01, 0x00, 0x02, 0x00, // PCM, 2 channels
    0x80, 0xbb, 0x00, 0x00, // 48,000 Hz
    0x00, 0xee, 0x02, 0x00, // 192,000 bytes/s
    0x04, 0x00, 0x10, 0x00, // block align 4, 16 bits
    b'd', b'a', b't', b'a', 0x04, 0x00, 0x00, 0x00, //
    0x01, 0x00, 0xff, 0xff, // left 1, right -1
];

#[test]
fn the_hand_laid_minimal_riff_parses() {
    assert_eq!(parse(&MINIMAL), Ok((vec![1], vec![-1])));
    // The RIFF size must account for the whole file.
    let mut bad = MINIMAL;
    bad[4] = 0x29;
    assert!(parse(&bad).is_err());
    // 44.1 kHz in the header.
    let mut bad = MINIMAL;
    bad[24..28].copy_from_slice(&44_100u32.to_le_bytes());
    assert!(parse(&bad).is_err());
    // Mono.
    let mut bad = MINIMAL;
    bad[22] = 1;
    assert!(parse(&bad).is_err());
}

fn wav(frames: &[(i16, i16)]) -> Vec<u8> {
    let data = frames.len() * 4;
    let mut b = Vec::with_capacity(44 + data);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&((36 + data) as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&[1, 0, 2, 0]);
    b.extend_from_slice(&48_000u32.to_le_bytes());
    b.extend_from_slice(&192_000u32.to_le_bytes());
    b.extend_from_slice(&[4, 0, 16, 0]);
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(data as u32).to_le_bytes());
    for &(l, r) in frames {
        b.extend_from_slice(&l.to_le_bytes());
        b.extend_from_slice(&r.to_le_bytes());
    }
    b
}

/// 100 ms of leading silence, the program, a 40 ms silent tail.
fn reference() -> Vec<(i16, i16)> {
    let mut v = vec![(0, 0); 4800];
    v.extend((0..fixture::FRAMES).map(fixture::frame));
    v.extend(std::iter::repeat_n((0, 0), 1920));
    v
}

#[test]
fn the_fixture_program_hashes_to_its_committed_digest() {
    use sha2::{Digest, Sha256};
    let mut bytes = vec![0u8; fixture::FRAMES as usize * 4];
    assert_eq!(fixture::fill(0, &mut bytes), fixture::FRAMES as usize);
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    assert_eq!(digest, fixture::PROGRAM_SHA256);
}

#[test]
fn the_reference_is_accepted() {
    let report = check(&wav(&reference())).unwrap();
    assert!(report.onset_frames.abs_diff(4800) <= 480, "{report:?}");
    for (l, _) in [report.rms[0], report.rms[2]] {
        assert!((2750.0..=2950.0).contains(&l), "{report:?}");
    }
    assert_eq!(report.peaks_hz.len(), 4);
}

fn rejected(frames: &[(i16, i16)], why: &str) {
    let r = check(&wav(frames));
    assert!(r.is_err(), "{why}: accepted {r:?}");
}

#[test]
fn silence_is_rejected() {
    rejected(&vec![(0, 0); 100_000], "silence");
}

#[test]
fn a_44_1_khz_capture_is_rejected() {
    let mut b = wav(&reference());
    b[24..28].copy_from_slice(&44_100u32.to_le_bytes());
    b[28..32].copy_from_slice(&176_400u32.to_le_bytes());
    assert!(check(&b).is_err());
}

#[test]
fn played_at_the_wrong_rate_is_rejected() {
    // The program resampled as if played at 44.1 kHz into 48 kHz: every
    // tone ~8% sharp and the segments ~8% short.
    let src = reference();
    let n = src.len() * 441 / 480;
    let v: Vec<_> = (0..n).map(|i| src[i * 480 / 441]).collect();
    rejected(&v, "wrong rate");
}

#[test]
fn wrong_pitch_is_rejected() {
    // 1,000 Hz table stepped 11 frames per 10 (1,100 Hz) on the left.
    let mut v = reference();
    for (i, f) in v.iter_mut().enumerate().skip(4800).take(24_000) {
        let n = (i - 4800) as u32;
        f.0 = fixture::frame(n * 11 / 10).0;
    }
    rejected(&v, "wrong pitch");
}

#[test]
fn half_duration_is_rejected() {
    let mut v = reference();
    v.truncate(4800 + 48_000);
    rejected(&v, "half duration");
}

#[test]
fn swapped_channels_are_rejected() {
    let v: Vec<_> = reference().into_iter().map(|(l, r)| (r, l)).collect();
    rejected(&v, "swapped");
}

#[test]
fn dual_mono_is_rejected() {
    let v: Vec<_> = reference()
        .into_iter()
        .map(|(l, r)| {
            let m = ((l as i32 + r as i32) / 2) as i16;
            (m, m)
        })
        .collect();
    rejected(&v, "dual mono");
}

#[test]
fn a_gap_is_rejected() {
    let mut v = reference();
    for f in v.iter_mut().skip(4800 + 10_000).take(1_500) {
        *f = (0, 0);
    }
    rejected(&v, "gap");
}

#[test]
fn clipping_is_rejected() {
    let v: Vec<_> = reference()
        .into_iter()
        .map(|(l, r)| (l.saturating_mul(2), r.saturating_mul(2)))
        .collect();
    rejected(&v, "clipping");
}

#[test]
fn truncation_is_rejected() {
    let b = wav(&reference());
    // The file cut mid-data: the RIFF and data sizes no longer match.
    assert!(check(&b[..b.len() - 1000]).is_err());
    // Sizes patched to match a file cut before the silence ends.
    let mut v = reference();
    v.truncate(4800 + 72_000 + 12_000);
    rejected(&v, "cut silence");
}

#[test]
fn a_long_lead_or_a_long_tail_is_rejected() {
    let mut v = vec![(0, 0); 12_000];
    v.extend(reference());
    rejected(&v, "lead > 250 ms");
    let mut v = reference();
    v.extend(std::iter::repeat_n((0, 0), 4800));
    rejected(&v, "tail > 100 ms");
}

#[test]
fn audio_in_the_silence_is_rejected() {
    let mut v = reference();
    for (i, f) in v
        .iter_mut()
        .enumerate()
        .skip(4800 + 72_000 + 6_000)
        .take(4_800)
    {
        f.0 = fixture::TONE_1000[i % 48];
    }
    rejected(&v, "tone in the silence");
}

fn program_from_fixture(p: fixture::Program) -> Vec<(i16, i16)> {
    (0..fixture::SEGMENT_FRAMES)
        .map(|n| fixture::program_frame(p, n))
        .collect()
}

#[test]
fn the_independent_generator_agrees_with_the_fixture() {
    assert_eq!(
        recovery_program(1000, 0),
        program_from_fixture(fixture::RECOVERY_A)
    );
    assert_eq!(
        recovery_program(0, 1500),
        program_from_fixture(fixture::RECOVERY_B)
    );
    assert_eq!(
        recovery_program(1500, 1000),
        program_from_fixture(fixture::RECOVERY_C)
    );
    assert_eq!(
        recovery_program(1000, 1500),
        program_from_fixture(fixture::RECOVERY_D)
    );
}

/// A plausible capture: A whole, a silent drain, 12,000 frames of B, C
/// whole, a drain, 3,000 frames of D, a short tail.
fn recovery_reference() -> Vec<(i16, i16)> {
    let mut v = Vec::new();
    v.extend(recovery_program(1000, 0));
    v.extend(std::iter::repeat_n((0, 0), 480));
    v.extend(recovery_program(0, 1500).into_iter().take(12_000));
    v.extend(recovery_program(1500, 1000));
    v.extend(std::iter::repeat_n((0, 0), 480));
    v.extend(recovery_program(1000, 1500).into_iter().take(3_000));
    v.extend(std::iter::repeat_n((0, 0), 48));
    v
}

#[test]
fn the_recovery_reference_is_accepted() {
    let r = check_recovery(&wav(&recovery_reference())).unwrap();
    // A prefix's length is known to one frame: B's frame 12,000 is (0, 0)
    // (the 1.5 kHz table is 0 at n % 32 == 0), as is C's frame 0.
    assert!((12_000..=12_001).contains(&r.b_frames), "{r:?}");
    assert_eq!(r.d_frames, 3_000);
}

#[test]
fn recovery_rejects_a_replay_a_resume_a_cut_and_noise() {
    let reference = recovery_reference();
    // A replayed period after A (stale audio after the underrun).
    let mut v = reference.clone();
    let replay: Vec<_> = recovery_program(1000, 0)[12_000..12_480].to_vec();
    v.splice(24_000..24_000, replay);
    assert!(check_recovery(&wav(&v)).is_err());
    // B resuming after C.
    let mut v = reference.clone();
    let n = v.len() - 48;
    v.splice(
        n..n,
        recovery_program(0, 1500).into_iter().skip(12_000).take(480),
    );
    assert!(check_recovery(&wav(&v)).is_err());
    // A missing its tail.
    let mut v = reference.clone();
    v.drain(23_000..24_000);
    assert!(check_recovery(&wav(&v)).is_err());
    // B too short (stopped before 9,600 frames).
    let mut v = recovery_program(1000, 0);
    v.extend(recovery_program(0, 1500).into_iter().take(5_000));
    v.extend(recovery_program(1500, 1000));
    v.extend(recovery_program(1000, 1500).into_iter().take(3_000));
    assert!(check_recovery(&wav(&v)).is_err());
    // A sample off by one in C.
    let mut v = reference.clone();
    v[24_000 + 480 + 12_000 + 5_000].0 += 1;
    assert!(check_recovery(&wav(&v)).is_err());
}
