// SPDX-License-Identifier: MPL-2.0
//! OT-126 rung 3: what the bring-up step prints about a capture, without
//! printing a sample. Integer only.
//!
//! [`Measure`] takes one channel's samples and keeps the sum of squares
//! (for the RMS) and the correlation with one cycle of 1,000 Hz and of
//! 1,500 Hz, each at two phases a quarter cycle apart. A tone of amplitude
//! `A` at one of those frequencies, over `n` samples, correlates to about
//! `n * A * 4096 / 2` with the in-phase table (peak 4,096) at its best
//! phase, so `A ≈ 2 * sqrt(I² + Q²) / (n * 4096)` whatever its phase.
//! A tone at the other frequency correlates to about zero over whole
//! cycles of both (96 samples), so the two estimates separate the speaker's
//! 1 kHz from anything else.
//!
//! The Lenovo acceptance (rung-3 plan §7, PM decision D1) reads these lines;
//! QEMU's capture is digital silence, so there every figure is 0.

use crate::audio_fixture::{TONE_1000, TONE_1500};

/// Running sums over one channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measure {
    n: u64,
    squares: u128,
    i1000: i128,
    q1000: i128,
    i1500: i128,
    q1500: i128,
}

/// The printed summary: RMS and the two tone amplitudes, in sample units
/// (full scale 32,767).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub samples: u64,
    pub rms: u32,
    pub a1000: u32,
    pub a1500: u32,
}

impl Measure {
    pub const fn new() -> Self {
        Self {
            n: 0,
            squares: 0,
            i1000: 0,
            q1000: 0,
            i1500: 0,
            q1500: 0,
        }
    }

    /// Add one sample. `index` is the sample's position in the stream (the
    /// tables' phase follows it).
    pub fn add(&mut self, index: u64, x: i16) {
        let x = x as i128;
        self.n += 1;
        self.squares += (x * x) as u128;
        let p1000 = (index % 48) as usize;
        let p1500 = (index % 32) as usize;
        self.i1000 += x * TONE_1000[p1000] as i128;
        self.q1000 += x * TONE_1000[(p1000 + 12) % 48] as i128;
        self.i1500 += x * TONE_1500[p1500] as i128;
        self.q1500 += x * TONE_1500[(p1500 + 8) % 32] as i128;
    }

    /// Add the left channel of interleaved S16LE stereo `pcm`, whose first
    /// frame is frame `first` of the stream.
    pub fn add_left(&mut self, first: u64, pcm: &[u8]) {
        for (k, frame) in pcm.chunks_exact(4).enumerate() {
            self.add(first + k as u64, i16::from_le_bytes([frame[0], frame[1]]));
        }
    }

    pub fn summary(&self) -> Summary {
        if self.n == 0 {
            return Summary::default();
        }
        let amp = |i: i128, q: i128| -> u32 {
            let mag = isqrt((i * i + q * q) as u128);
            let a = 2 * mag / (self.n as u128 * 4096);
            a.min(u32::MAX as u128) as u32
        };
        Summary {
            samples: self.n,
            rms: isqrt(self.squares / self.n as u128).min(u32::MAX as u128) as u32,
            a1000: amp(self.i1000, self.q1000),
            a1500: amp(self.i1500, self.q1500),
        }
    }
}

/// The acceptance rule the bring-up step prints (plan §7): with the speaker
/// playing 1 kHz, the capture's 1 kHz amplitude is at least 8x (18 dB) what
/// it is with the speaker quiet, at least 4x (12 dB) its 1.5 kHz amplitude,
/// and not zero.
pub fn content_pass(tone: Summary, quiet: Summary) -> bool {
    tone.a1000 > 0
        && tone.a1000 >= quiet.a1000.saturating_mul(8)
        && tone.a1000 >= tone.a1500.saturating_mul(4)
}

/// Integer square root (floor).
pub fn isqrt(v: u128) -> u128 {
    if v < 2 {
        return v;
    }
    // Newton's method from an over-estimate.
    let mut x = 1u128 << (128 - v.leading_zeros()).div_ceil(2);
    loop {
        let y = (x + v / x) / 2;
        if y >= x {
            return x;
        }
        x = y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(table: &[i16], scale_num: i32, scale_den: i32, n: u64, phase: u64) -> Measure {
        let mut m = Measure::new();
        for i in 0..n {
            let s =
                table[((i + phase) % table.len() as u64) as usize] as i32 * scale_num / scale_den;
            m.add(i, s as i16);
        }
        m
    }

    #[test]
    fn isqrt_is_the_floor() {
        for v in [
            0u128,
            1,
            2,
            3,
            4,
            15,
            16,
            17,
            1 << 40,
            (1 << 40) + 1,
            u64::MAX as u128,
        ] {
            let r = isqrt(v);
            assert!(r * r <= v && (r + 1) * (r + 1) > v, "{v}");
        }
    }

    #[test]
    fn silence_measures_zero() {
        let mut m = Measure::new();
        for i in 0..96_000 {
            m.add(i, 0);
        }
        assert_eq!(
            m.summary(),
            Summary {
                samples: 96_000,
                rms: 0,
                a1000: 0,
                a1500: 0
            }
        );
        assert_eq!(Measure::new().summary(), Summary::default());
    }

    #[test]
    fn a_1khz_tone_reads_its_amplitude_at_any_phase() {
        // The fixture's own table: amplitude 4,096, RMS 4096/sqrt(2) = 2,896.
        for phase in [0, 5, 12, 31, 47] {
            let s = tone(&TONE_1000, 1, 1, 96_000, phase).summary();
            assert!((4090..=4096).contains(&s.a1000), "{phase}: {s:?}");
            assert!(s.a1500 <= 1, "{phase}: {s:?}");
            assert!((2890..=2900).contains(&s.rms), "{phase}: {s:?}");
        }
        // A quarter of the level reads a quarter.
        let s = tone(&TONE_1000, 1, 4, 96_000, 3).summary();
        assert!((1020..=1024).contains(&s.a1000), "{s:?}");
    }

    #[test]
    fn a_1500hz_tone_is_not_read_as_1khz() {
        let s = tone(&TONE_1500, 1, 1, 96_000, 7).summary();
        assert!((4090..=4096).contains(&s.a1500), "{s:?}");
        assert!(s.a1000 <= 1, "{s:?}");
    }

    #[test]
    fn left_channel_of_interleaved_pcm() {
        let mut pcm = [0u8; 48 * 4];
        for (k, frame) in pcm.chunks_exact_mut(4).enumerate() {
            frame[..2].copy_from_slice(&TONE_1000[k].to_le_bytes());
            frame[2..].copy_from_slice(&i16::MAX.to_le_bytes());
        }
        let mut m = Measure::new();
        for c in 0..1000u64 {
            m.add_left(c * 48, &pcm);
        }
        let s = m.summary();
        assert!((4090..=4096).contains(&s.a1000), "{s:?}");
        assert!((2890..=2900).contains(&s.rms), "{s:?}");
    }

    #[test]
    fn the_acceptance_rule() {
        let quiet = Summary {
            samples: 1,
            rms: 30,
            a1000: 10,
            a1500: 9,
        };
        let tone = Summary {
            samples: 1,
            rms: 900,
            a1000: 80,
            a1500: 20,
        };
        assert!(content_pass(tone, quiet));
        assert!(!content_pass(Summary { a1000: 79, ..tone }, quiet));
        assert!(!content_pass(Summary { a1500: 21, ..tone }, quiet));
        assert!(!content_pass(Summary::default(), Summary::default()));
    }
}
