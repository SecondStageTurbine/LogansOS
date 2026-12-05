// SPDX-License-Identifier: MPL-2.0
//! The host oracle for OT-126 rung 1B's captured playback (design §4.2),
//! independent of the driver, of the guest's tone asset and of any guest
//! log: it parses the RIFF file QEMU's WAV backend wrote and measures it
//! against thresholds fixed in the design before the implementation was
//! tuned.
//!
//! Expected program, relative to one onset: left 1,000 Hz for 0.5 s, right
//! 1,500 Hz for 0.5 s, both for 0.5 s, then digital silence to the end.

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub frames: usize,
    pub onset_frames: usize,
    pub active_frames: usize,
    pub end_after_onset_frames: usize,
    pub rms: [(f64, f64); 3],
    pub peaks_hz: Vec<f64>,
    pub max_abs: i32,
}

pub const RATE: usize = 48_000;
const MS: usize = RATE / 1000;
const WINDOW: usize = 10 * MS;
const ONSET_RMS: f64 = 128.0;
const MAX_LEAD: usize = 250 * MS;
const SEG: usize = RATE / 2;
const EDGE: usize = 20 * MS;
const TOLERANCE: usize = 20 * MS;
const RMS_LO: f64 = 2750.0;
const RMS_HI: f64 = 2950.0;
const WINDOW_RMS_MIN: f64 = 2600.0;
const QUIET_RMS: f64 = 2.0;
const MAX_ABS: i32 = 4100;
const PEAK_TOL_HZ: f64 = 5.0;
const BAND_HZ: f64 = 10.0;
const BAND_FRACTION: f64 = 0.95;
const END_MIN: usize = 1980 * MS;
const END_MAX: usize = 2100 * MS;
const FFT_N: usize = 16_384;

fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Parse a canonical PCM WAV: checked chunk lengths and padding; require
/// PCM, stereo, 48 kHz, 16-bit, block align 4, byte rate 192,000, and a
/// RIFF size and data size that account for the whole file.
pub fn parse(bytes: &[u8]) -> Result<(Vec<i16>, Vec<i16>), String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let riff = le32(bytes, 4) as usize;
    if riff.checked_add(8) != Some(bytes.len()) {
        return Err(format!(
            "RIFF size {riff} does not match file length {}",
            bytes.len()
        ));
    }
    let mut off = 12;
    let mut fmt: Option<(u16, u16, u32, u32, u16, u16)> = None;
    let mut data: Option<&[u8]> = None;
    while off < bytes.len() {
        if off + 8 > bytes.len() {
            return Err("truncated chunk header".into());
        }
        let id = &bytes[off..off + 4];
        let len = le32(bytes, off + 4) as usize;
        let body = off + 8;
        let end = body.checked_add(len).ok_or("chunk length overflows")?;
        if end > bytes.len() {
            return Err(format!(
                "chunk {:?} runs past the file",
                String::from_utf8_lossy(id)
            ));
        }
        match id {
            b"fmt " => {
                if len < 16 {
                    return Err("fmt chunk too short".into());
                }
                fmt = Some((
                    le16(bytes, body),
                    le16(bytes, body + 2),
                    le32(bytes, body + 4),
                    le32(bytes, body + 8),
                    le16(bytes, body + 12),
                    le16(bytes, body + 14),
                ));
            }
            b"data" => data = Some(&bytes[body..end]),
            _ => {}
        }
        off = end + (len & 1);
    }
    if off != bytes.len() {
        return Err("padding runs past the file".into());
    }
    let (format, channels, rate, byte_rate, align, bits) = fmt.ok_or("no fmt chunk")?;
    if (format, channels, rate, byte_rate, align, bits) != (1, 2, 48_000, 192_000, 4, 16) {
        return Err(format!(
            "format {format} channels {channels} rate {rate} byte_rate {byte_rate} align {align} bits {bits}: want PCM 2ch 48000 Hz 192000 B/s align 4 16-bit"
        ));
    }
    let data = data.ok_or("no data chunk")?;
    if data.len() % 4 != 0 {
        return Err("data is not whole frames".into());
    }
    let mut l = Vec::with_capacity(data.len() / 4);
    let mut r = Vec::with_capacity(data.len() / 4);
    for f in data.chunks_exact(4) {
        l.push(i16::from_le_bytes([f[0], f[1]]));
        r.push(i16::from_le_bytes([f[2], f[3]]));
    }
    Ok((l, r))
}

fn rms(s: &[i16]) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    (s.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>() / s.len() as f64).sqrt()
}

/// In-place iterative radix-2 FFT over `re`/`im` (length a power of two).
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * core::f64::consts::PI / len as f64;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f64, 0.0f64);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// The spectral peak of `s` (Hann-windowed, first `FFT_N` samples) and the
/// fraction of non-DC energy within `BAND_HZ` of `target`.
fn spectrum(s: &[i16], target: f64) -> (f64, f64) {
    let n = FFT_N.min(s.len()).next_power_of_two().min(FFT_N);
    let mut re: Vec<f64> = (0..n)
        .map(|i| {
            let w = 0.5 - 0.5 * (2.0 * core::f64::consts::PI * i as f64 / n as f64).cos();
            s.get(i).copied().unwrap_or(0) as f64 * w
        })
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    let bin_hz = RATE as f64 / n as f64;
    let power: Vec<f64> = (0..n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect();
    let (mut peak_k, mut peak_p) = (1, 0.0);
    for (k, &p) in power.iter().enumerate().skip(1) {
        if p > peak_p {
            peak_k = k;
            peak_p = p;
        }
    }
    // Non-DC: bins 3.. (the Hann window spreads DC over bins 0..=1).
    let total: f64 = power.iter().skip(3).sum();
    let band: f64 = power
        .iter()
        .enumerate()
        .skip(3)
        .filter(|(k, _)| ((*k as f64) * bin_hz - target).abs() <= BAND_HZ)
        .map(|(_, p)| p)
        .sum();
    let fraction = if total > 0.0 { band / total } else { 0.0 };
    (peak_k as f64 * bin_hz, fraction)
}

/// Check a captured WAV against the design §4.2 program and thresholds.
pub fn check(bytes: &[u8]) -> Result<Report, String> {
    let (l, r) = parse(bytes)?;
    let frames = l.len();
    let max_abs = l
        .iter()
        .chain(r.iter())
        .map(|&x| (x as i32).abs())
        .max()
        .unwrap_or(0);
    if max_abs > MAX_ABS {
        return Err(format!("sample magnitude {max_abs} > {MAX_ABS}"));
    }

    // One onset: the first 10 ms window (1 ms steps) at RMS >= 128 on
    // either channel, within the first 250 ms.
    let mut onset = None;
    let mut at = 0;
    while at + WINDOW <= frames && at <= MAX_LEAD {
        if rms(&l[at..at + WINDOW]) >= ONSET_RMS || rms(&r[at..at + WINDOW]) >= ONSET_RMS {
            onset = Some(at);
            break;
        }
        at += MS;
    }
    let onset = onset.ok_or("no onset within the first 250 ms")?;

    // The active program ends at the last 10 ms window (1 ms steps) above
    // the onset threshold.
    let mut last_active = onset;
    let mut at = onset;
    while at + WINDOW <= frames {
        if rms(&l[at..at + WINDOW]) >= ONSET_RMS || rms(&r[at..at + WINDOW]) >= ONSET_RMS {
            last_active = at + WINDOW;
        }
        at += MS;
    }
    let active = last_active - onset;
    if active.abs_diff(3 * SEG) > TOLERANCE + WINDOW {
        return Err(format!(
            "active program {:.3} s, want 1.500 s +/- 20 ms",
            active as f64 / RATE as f64
        ));
    }
    let end_after_onset = frames - onset;
    if !(END_MIN..=END_MAX).contains(&end_after_onset) {
        return Err(format!(
            "onset to end of file {:.3} s, want 1.980-2.100 s",
            end_after_onset as f64 / RATE as f64
        ));
    }

    // Segments: (left active, right active, left Hz, right Hz).
    let plan = [
        (true, false, 1000.0, 0.0),
        (false, true, 0.0, 1500.0),
        (true, true, 1000.0, 1500.0),
    ];
    let mut rms_out = [(0.0, 0.0); 3];
    let mut peaks = Vec::new();
    for (i, &(la, ra, lf, rf)) in plan.iter().enumerate() {
        let a = onset + i * SEG + EDGE;
        let b = onset + (i + 1) * SEG - EDGE;
        if b > frames {
            return Err(format!("segment {i} is cut short by the end of the file"));
        }
        let (ls, rs) = (&l[a..b], &r[a..b]);
        let (lr, rr) = (rms(ls), rms(rs));
        rms_out[i] = (lr, rr);
        for (name, s, active, hz, v) in [("left", ls, la, lf, lr), ("right", rs, ra, rf, rr)] {
            if active {
                if !(RMS_LO..=RMS_HI).contains(&v) {
                    return Err(format!(
                        "segment {i} {name} RMS {v:.1}, want {RMS_LO}-{RMS_HI}"
                    ));
                }
                for w in s.chunks_exact(WINDOW) {
                    let wr = rms(w);
                    if wr < WINDOW_RMS_MIN {
                        return Err(format!(
                            "segment {i} {name}: a 10 ms window at RMS {wr:.1} < {WINDOW_RMS_MIN} (a gap)"
                        ));
                    }
                }
                let (peak, fraction) = spectrum(s, hz);
                if (peak - hz).abs() > PEAK_TOL_HZ {
                    return Err(format!(
                        "segment {i} {name}: spectral peak {peak:.1} Hz, want {hz} +/- 5 Hz"
                    ));
                }
                if fraction < BAND_FRACTION {
                    return Err(format!(
                        "segment {i} {name}: {:.1}% of energy within 10 Hz of {hz} Hz, want >= 95%",
                        fraction * 100.0
                    ));
                }
                peaks.push(peak);
            } else if v > QUIET_RMS {
                return Err(format!(
                    "segment {i} {name} should be silent: RMS {v:.1} > {QUIET_RMS}"
                ));
            }
        }
    }
    // Everything after the active program (past the boundary tolerance) is
    // silent.
    let quiet_from = onset + 3 * SEG + EDGE;
    if quiet_from < frames
        && (rms(&l[quiet_from..]) > QUIET_RMS || rms(&r[quiet_from..]) > QUIET_RMS)
    {
        return Err("the tail after the program is not silent".into());
    }
    Ok(Report {
        frames,
        onset_frames: onset,
        active_frames: active,
        end_after_onset_frames: end_after_onset,
        rms: rms_out,
        peaks_hz: peaks,
        max_abs,
    })
}

/// A program of the recovery cell, generated here independently of the
/// guest's asset: `round(4096 sin(2 pi f n / 48000))` per channel (silent
/// when `f` is 0), 24,000 frames, with a 240-frame linear ramp at both ends
/// (floor division, as the design's integer program specifies).
pub fn recovery_program(left_hz: u32, right_hz: u32) -> Vec<(i16, i16)> {
    const N: i64 = 24_000;
    const RAMP: i64 = 240;
    let tone = |hz: u32, n: i64| -> i64 {
        if hz == 0 {
            return 0;
        }
        let phase = 2.0 * core::f64::consts::PI * hz as f64 * n as f64 / RATE as f64;
        (4096.0 * phase.sin()).round() as i64
    };
    (0..N)
        .map(|n| {
            let e = if n < RAMP {
                n
            } else if n >= N - RAMP {
                N - 1 - n
            } else {
                RAMP
            };
            let l = (tone(left_hz, n) * e).div_euclid(RAMP) as i16;
            let r = (tone(right_hz, n) * e).div_euclid(RAMP) as i16;
            (l, r)
        })
        .collect()
}

/// What the recovery cell captured of each program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryReport {
    pub frames: usize,
    pub b_frames: usize,
    pub d_frames: usize,
}

/// The recovery cell's schedule (design §4.3): A (1 kHz left) whole, then a
/// prefix of B (1.5 kHz right) of 9,600..=14,400 frames, then C (1.5 kHz
/// left, 1 kHz right) whole, then a prefix of D (both tones) of at most
/// 9,600 frames; only silence between them and after. Anything else (a
/// replayed period, B resuming after C, a missing tail) fails.
pub fn check_recovery(bytes: &[u8]) -> Result<RecoveryReport, String> {
    let (l, r) = parse(bytes)?;
    let frames: Vec<(i16, i16)> = l.into_iter().zip(r).collect();
    let a = recovery_program(1000, 0);
    let b = recovery_program(0, 1500);
    let c = recovery_program(1500, 1000);
    let d = recovery_program(1000, 1500);
    let mut pos = 0;
    // Each program's frame 0 is silent (the ramp starts at 0), so a
    // program is found at its first non-silent frame, frame 1.
    let skip_silence = |pos: &mut usize| {
        while *pos < frames.len() && frames[*pos] == (0, 0) {
            *pos += 1;
        }
    };
    let matched = |pos: usize, p: &[(i16, i16)]| -> usize {
        frames[pos..]
            .iter()
            .zip(&p[1..])
            .take_while(|(x, y)| x == y)
            .count()
    };
    let mut take = |name: &str, p: &[(i16, i16)], min: usize, max: usize| {
        skip_silence(&mut pos);
        let n = matched(pos, p);
        // Frames heard, counting the silent frame 0.
        let heard = n + 1;
        if n == 0 || heard < min || heard > max {
            return Err(format!(
                "program {name} at frame {pos}: {heard} frames match, want {min}..={max}"
            ));
        }
        pos += n;
        Ok(heard)
    };
    take("A", &a, 24_000, 24_000)?;
    let b_frames = take("B", &b, 9_600, 14_400)?;
    take("C", &c, 24_000, 24_000)?;
    let d_frames = take("D", &d, 1, 9_600)?;
    skip_silence(&mut pos);
    if pos != frames.len() {
        return Err(format!(
            "non-silent audio at frame {pos} after D (of {})",
            frames.len()
        ));
    }
    Ok(RecoveryReport {
        frames: frames.len(),
        b_frames,
        d_frames,
    })
}

#[cfg(test)]
mod tests;
