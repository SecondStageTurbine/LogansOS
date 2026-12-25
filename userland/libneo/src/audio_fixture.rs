// SPDX-License-Identifier: MPL-2.0
//! The OT-126 rung 1B playback fixture (design §4.1): a 2.000 s program at
//! 48 kHz, stereo S16LE, peak 4,096, built from integer tables only.
//!
//! | frames | left | right |
//! |---|---|---|
//! | 0..24,000 | 1,000 Hz | silence |
//! | 24,000..48,000 | silence | 1,500 Hz |
//! | 48,000..72,000 | 1,000 Hz | 1,500 Hz |
//! | 72,000..96,000 | silence | silence |
//!
//! Each active segment ramps linearly over 240 frames (5 ms) at both ends.
//! One 1,000 Hz cycle is exactly 48 frames and one 1,500 Hz cycle exactly
//! 32, so the tables are whole cycles with continuous phase. The values are
//! `round(4096 * sin(2 pi k / N))`, computed offline; the ramp divides with
//! floor rounding (`div_euclid`). The whole program's bytes hash to
//! [`PROGRAM_SHA256`] (`tools/audio-wav-oracle` checks it).
//!
//! The host oracle never reads this file to decide a verdict: it measures
//! the captured WAV against the design's thresholds.

pub const FRAMES: u32 = 96_000;
pub const SEGMENT_FRAMES: u32 = 24_000;
pub const RAMP_FRAMES: i32 = 240;

/// One 1,000 Hz cycle at 48 kHz.
pub const TONE_1000: [i16; 48] = [
    0, 535, 1060, 1567, 2048, 2493, 2896, 3250, 3547, 3784, 3956, 4061, 4096, 4061, 3956, 3784,
    3547, 3250, 2896, 2493, 2048, 1567, 1060, 535, 0, -535, -1060, -1567, -2048, -2493, -2896,
    -3250, -3547, -3784, -3956, -4061, -4096, -4061, -3956, -3784, -3547, -3250, -2896, -2493,
    -2048, -1567, -1060, -535,
];

/// One 1,500 Hz cycle at 48 kHz.
pub const TONE_1500: [i16; 32] = [
    0, 799, 1567, 2276, 2896, 3406, 3784, 4017, 4096, 4017, 3784, 3406, 2896, 2276, 1567, 799, 0,
    -799, -1567, -2276, -2896, -3406, -3784, -4017, -4096, -4017, -3784, -3406, -2896, -2276,
    -1567, -799,
];

/// SHA-256 of the 384,000-byte program, computed offline.
pub const PROGRAM_SHA256: [u8; 32] = [
    0xcd, 0xe4, 0x91, 0x3f, 0x0e, 0xc9, 0x4e, 0x6c, 0x97, 0xcd, 0x41, 0x2d, 0x7a, 0x68, 0x8a, 0x51,
    0xa6, 0xd6, 0xc9, 0x12, 0x5c, 0x91, 0x33, 0x7e, 0x8e, 0x00, 0xf5, 0x80, 0x18, 0x52, 0x88, 0xeb,
];

fn envelope(i: u32) -> i32 {
    let i = i as i32;
    let seg = SEGMENT_FRAMES as i32;
    if i < RAMP_FRAMES {
        i
    } else if i >= seg - RAMP_FRAMES {
        seg - 1 - i
    } else {
        RAMP_FRAMES
    }
}

fn shaped(sample: i16, e: i32) -> i16 {
    (sample as i32 * e).div_euclid(RAMP_FRAMES) as i16
}

/// Frame `n` of the program as `(left, right)`; silence past the end.
pub fn frame(n: u32) -> (i16, i16) {
    if n >= FRAMES {
        return (0, 0);
    }
    let seg = n / SEGMENT_FRAMES;
    let e = envelope(n % SEGMENT_FRAMES);
    let l = TONE_1000[(n % 48) as usize];
    let r = TONE_1500[(n % 32) as usize];
    match seg {
        0 => (shaped(l, e), 0),
        1 => (0, shaped(r, e)),
        2 => (shaped(l, e), shaped(r, e)),
        _ => (0, 0),
    }
}

/// Fill `out` (whole frames) with the program from frame `start`. Returns
/// the frames written.
pub fn fill(start: u32, out: &mut [u8]) -> usize {
    let frames = out.len() / 4;
    for (i, chunk) in out.chunks_exact_mut(4).enumerate() {
        let (l, r) = frame(start + i as u32);
        chunk[0..2].copy_from_slice(&l.to_le_bytes());
        chunk[2..4].copy_from_slice(&r.to_le_bytes());
    }
    frames
}

/// A tone on one channel of a recovery-cell program.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Tone {
    Silent,
    Hz1000,
    Hz1500,
}

/// One 24,000-frame program of the recovery cell (`audio_hda_recovery`):
/// a tone per channel, with the same 5 ms ramps at both ends. Frame `n`'s
/// phase is `n` within the program.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Program {
    pub left: Tone,
    pub right: Tone,
}

/// The recovery cell's schedule (design §4.3, underflow and STOP/restart):
/// A plays whole and is starved into an underrun; B is stopped mid-tone; C
/// (a different program from B) plays whole and underruns; D is left
/// running when the process exits.
pub const RECOVERY_A: Program = Program {
    left: Tone::Hz1000,
    right: Tone::Silent,
};
pub const RECOVERY_B: Program = Program {
    left: Tone::Silent,
    right: Tone::Hz1500,
};
pub const RECOVERY_C: Program = Program {
    left: Tone::Hz1500,
    right: Tone::Hz1000,
};
pub const RECOVERY_D: Program = Program {
    left: Tone::Hz1000,
    right: Tone::Hz1500,
};
/// B is written up to this many frames and stopped once this many have
/// completed (so 9,600..=14,400 frames of B can be heard).
pub const RECOVERY_B_WRITTEN: u32 = 14_400;
pub const RECOVERY_B_STOP_AFTER: u32 = 9_600;
/// D is written up to this many frames before the process exits.
pub const RECOVERY_D_WRITTEN: u32 = 9_600;

fn tone(t: Tone, n: u32) -> i16 {
    match t {
        Tone::Silent => 0,
        Tone::Hz1000 => TONE_1000[(n % 48) as usize],
        Tone::Hz1500 => TONE_1500[(n % 32) as usize],
    }
}

/// Frame `n` of `p` (silence past 24,000).
pub fn program_frame(p: Program, n: u32) -> (i16, i16) {
    if n >= SEGMENT_FRAMES {
        return (0, 0);
    }
    let e = envelope(n);
    (shaped(tone(p.left, n), e), shaped(tone(p.right, n), e))
}

/// Fill `out` (whole frames) with `p` from frame `start`.
pub fn fill_program(p: Program, start: u32, out: &mut [u8]) -> usize {
    let frames = out.len() / 4;
    for (i, chunk) in out.chunks_exact_mut(4).enumerate() {
        let (l, r) = program_frame(p, start + i as u32);
        chunk[0..2].copy_from_slice(&l.to_le_bytes());
        chunk[2..4].copy_from_slice(&r.to_le_bytes());
    }
    frames
}
