// SPDX-License-Identifier: MPL-2.0
//! OT-126 R3B: capture's 48 kHz stereo S16LE to 16 kHz mono, the rate
//! recognition and wake models take. Pure and integer.
//!
//! The ratio is exactly 3:1, so there is no fractional phase: downmix each
//! frame (`(L + R) >> 1`), low-pass with one symmetric FIR, and compute the
//! filter only at every third input sample. Output `k` uses input samples up
//! to `3k + 2`:
//!
//! `y[k] = round((Σ_j TAPS[j] · x[3k + 2 − j]) / 32768)`, saturated to `i16`
//! (round half up: add 16,384, then shift right 15).
//!
//! [`TAPS`] is a 63-tap Kaiser-windowed sinc (cutoff 8 kHz, β for about
//! 70 dB), quantized to Q15 with its sum exactly 32,768, generated offline by
//! `tools/audio-hda-logic-tests/gen/decimator_taps.py`. Measured there: flat
//! within 0.002 dB to 6 kHz, at least 71.9 dB down from 10 kHz. Content at
//! 10 kHz and up would fold into 0–6 kHz and is removed; 8–10 kHz folds into
//! 6–8 kHz, above the passband.
//!
//! The filter keeps its history across calls, so the same samples give the
//! same output however they are split into reads.
//!
//! Prior art (R3B plan on #157): the design follows the windowed-sinc,
//! Q15-tap approach of speexdsp's resampler (BSD-3-Clause, read for the
//! approach only); no code is taken from it or any other project.

/// The decimation low-pass, Q15, symmetric, sum 32,768.
pub const TAPS: [i32; 63] = [
    2, 0, -7, -11, 0, 22, 30, 0, -52, -67, 0, 106, 130, 0, -193, -232, 0, 331, 392, 0, -548, -648,
    0, 915, 1099, 0, -1665, -2144, 0, 4459, 9004, 10922, 9004, 4459, 0, -2144, -1665, 0, 1099, 915,
    0, -648, -548, 0, 392, 331, 0, -232, -193, 0, 130, 106, 0, -67, -52, 0, 30, 22, 0, -11, -7, 0,
    2,
];

/// 48 kHz stereo in, 16 kHz mono out.
#[derive(Clone, Debug)]
pub struct Decimator {
    /// The last 63 mono samples, newest at `head`.
    hist: [i32; 63],
    head: usize,
    /// Input samples since the last output (0, 1 or 2).
    phase: u8,
}

impl Default for Decimator {
    fn default() -> Self {
        Self::new()
    }
}

impl Decimator {
    pub const fn new() -> Self {
        Self {
            hist: [0; 63],
            head: 0,
            phase: 0,
        }
    }

    /// Push one mono 48 kHz sample; every third returns a 16 kHz sample.
    pub fn push(&mut self, x: i32) -> Option<i16> {
        self.head = (self.head + 1) % TAPS.len();
        self.hist[self.head] = x;
        self.phase += 1;
        if self.phase < 3 {
            return None;
        }
        self.phase = 0;
        // TAPS[j] meets the sample j steps back from the newest.
        let mut acc: i64 = 0;
        for (j, &t) in TAPS.iter().enumerate() {
            let i = (self.head + TAPS.len() - j) % TAPS.len();
            acc += t as i64 * self.hist[i] as i64;
        }
        let y = (acc + 16_384) >> 15;
        Some(y.clamp(i16::MIN as i64, i16::MAX as i64) as i16)
    }

    /// Downmix and decimate interleaved S16LE stereo `pcm` (whole frames;
    /// a trailing partial frame is ignored) into `out`. Returns how many
    /// samples were written; `out` must hold `frames / 3 + 1` of them, or
    /// the rest are dropped (counted in the second value).
    pub fn process(&mut self, pcm: &[u8], out: &mut [i16]) -> (usize, usize) {
        let mut n = 0;
        let mut dropped = 0;
        for f in pcm.chunks_exact(4) {
            let l = i16::from_le_bytes([f[0], f[1]]) as i32;
            let r = i16::from_le_bytes([f[2], f[3]]) as i32;
            if let Some(y) = self.push((l + r) >> 1) {
                match out.get_mut(n) {
                    Some(slot) => {
                        *slot = y;
                        n += 1;
                    }
                    None => dropped += 1,
                }
            }
        }
        (n, dropped)
    }

    /// Outputs the next `frames` input frames produce (at most).
    pub const fn outputs_for(&self, frames: usize) -> usize {
        (self.phase as usize + frames) / 3
    }

    /// The most input frames whose outputs fit in `out_len` samples.
    pub const fn frames_fitting(&self, out_len: usize) -> usize {
        (out_len * 3 + 2).saturating_sub(self.phase as usize)
    }

    /// Forget the history (a new capture run).
    pub fn reset(&mut self) {
        *self = Self::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(samples: &[(i16, i16)]) -> alloc::vec::Vec<u8> {
        samples
            .iter()
            .flat_map(|(l, r)| {
                let mut b = [0u8; 4];
                b[..2].copy_from_slice(&l.to_le_bytes());
                b[2..].copy_from_slice(&r.to_le_bytes());
                b
            })
            .collect()
    }

    fn run(input: &[(i16, i16)]) -> alloc::vec::Vec<i16> {
        let mut d = Decimator::new();
        let mut out = alloc::vec![0i16; input.len() / 3 + 1];
        let (n, dropped) = d.process(&frames(input), &mut out);
        assert_eq!(dropped, 0);
        out.truncate(n);
        out
    }

    fn impulse(at: usize, v: i16, len: usize) -> alloc::vec::Vec<(i16, i16)> {
        let mut x = alloc::vec![(0i16, 0i16); len];
        x[at] = (v, v);
        x
    }

    #[test]
    fn the_taps_are_symmetric_odd_and_unity_at_dc() {
        assert_eq!(TAPS.len() % 2, 1);
        for j in 0..TAPS.len() {
            assert_eq!(TAPS[j], TAPS[TAPS.len() - 1 - j]);
        }
        assert_eq!(TAPS.iter().sum::<i32>(), 32_768);
    }

    // Hand oracle: the expected outputs below were computed by a separate
    // script from the committed table and the formula in the module docs,
    // not by this code.
    #[test]
    fn an_impulse_at_frame_0_gives_the_taps_at_2_5_8() {
        let y = run(&impulse(0, i16::MAX, 66));
        assert_eq!(
            y,
            [
                -7, 22, -52, 106, -193, 331, -548, 915, -1665, 4459, 9004, -2144, 1099, -648, 392,
                -232, 130, -67, 30, -11, 2, 0
            ]
        );
    }

    #[test]
    fn an_impulse_at_frame_1_meets_only_the_centre_tap() {
        let y = run(&impulse(1, i16::MAX, 66));
        let mut want = [0i16; 22];
        want[10] = 10_922;
        assert_eq!(y, want);
    }

    #[test]
    fn a_negative_impulse_at_frame_2_rounds_half_up() {
        let y = run(&impulse(2, i16::MIN, 66));
        assert_eq!(
            y,
            [
                -2, 11, -30, 67, -130, 232, -392, 648, -1099, 2144, -9004, -4459, 1665, -915, 548,
                -331, 193, -106, 52, -22, 7, 0
            ]
        );
    }

    #[test]
    fn the_downmix_averages_left_and_right() {
        // L = 30,000, R = −10,000: mono 10,000. Steady state is the DC gain
        // of 1, so the output settles to exactly 10,000.
        let y = run(&alloc::vec![(30_000, -10_000); 300]);
        assert!(y[30..].iter().all(|&v| v == 10_000), "{y:?}");
        // Opposite channels cancel.
        let y = run(&alloc::vec![(20_000, -20_000); 300]);
        assert!(y.iter().all(|&v| v == 0));
    }

    #[test]
    fn full_scale_saturates_and_never_wraps() {
        // A full-scale 500 Hz square (period 96) overshoots its edges
        // (about 9%, Gibbs), so the filter output passes full scale.
        let x: alloc::vec::Vec<(i16, i16)> = (0..960)
            .map(|n| {
                let v = if n % 96 < 48 { i16::MAX } else { i16::MIN };
                (v, v)
            })
            .collect();
        let y = run(&x);
        assert!(y.iter().any(|&v| v == i16::MAX || v == i16::MIN));
        // A wrap would put a large value next to one of the opposite sign
        // and similar size; the step between neighbours stays bounded.
        for w in y.windows(2) {
            assert!((w[0] as i32 - w[1] as i32).abs() < 65_000, "{w:?}");
        }
    }

    #[test]
    fn chunking_never_changes_the_output() {
        let x: alloc::vec::Vec<(i16, i16)> = (0..997)
            .map(|n| {
                let v = ((n * 7919) % 65_536) as i32 - 32_768;
                (v as i16, (v / 3) as i16)
            })
            .collect();
        let whole = run(&x);
        let bytes = frames(&x);
        for chunk in 1..=7usize {
            let mut d = Decimator::new();
            let mut got = alloc::vec::Vec::new();
            for part in bytes.chunks(chunk * 4) {
                let mut out = [0i16; 8];
                let (n, dropped) = d.process(part, &mut out);
                assert_eq!(dropped, 0);
                got.extend_from_slice(&out[..n]);
            }
            assert_eq!(got, whole, "chunk {chunk}");
        }
    }

    #[test]
    fn silence_stays_silent_and_outputs_are_counted() {
        let mut d = Decimator::new();
        assert_eq!(d.outputs_for(480), 160);
        let mut out = [1i16; 160];
        let (n, dropped) = d.process(&[0u8; 1920], &mut out);
        assert_eq!((n, dropped), (160, 0));
        assert!(out.iter().all(|&v| v == 0));
        // Two leftover samples carry into the next call's count.
        let (n, _) = d.process(&[0u8; 8], &mut out);
        assert_eq!(n, 0);
        assert_eq!(d.outputs_for(1), 1);
        // phase 2: 3·L + 2 − 2 frames give exactly L outputs.
        assert_eq!(d.frames_fitting(10), 30);
        assert_eq!(d.outputs_for(d.frames_fitting(10)), 10);
        // Too small an output buffer: the rest are counted, not written.
        let mut small = [0i16; 10];
        let (n, dropped) = d.process(&[0u8; 1920], &mut small);
        assert_eq!((n, dropped), (10, 150));
    }
}
