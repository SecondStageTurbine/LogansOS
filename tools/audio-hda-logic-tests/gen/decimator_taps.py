# SPDX-License-Identifier: MPL-2.0
"""OT-126 R3B: generate the 48 kHz -> 16 kHz decimation low-pass taps.

Kaiser-windowed sinc, 63 taps, cutoff 8 kHz (the 16 kHz Nyquist), beta for
about 70 dB. Passband is meant to 6 kHz, stopband from 10 kHz: content at
10 kHz and up folds into 0..6 kHz after 3:1 decimation and must be gone;
8..10 kHz folds into 6..8 kHz, outside the passband. Quantized to Q15 with the
sum forced to exactly 32768 (unity at DC) by adjusting the centre tap, which
keeps the taps symmetric. Standard library only; prints the Rust table and
the measured response. Run: python3 decimator_taps.py
"""
import math

N = 63
FS = 48000.0
FC = 8000.0
ATTEN = 70.0
BETA = 0.1102 * (ATTEN - 8.7)


def i0(x):
    s, t, k = 1.0, 1.0, 1
    while t > 1e-12 * s:
        t *= (x / (2 * k)) ** 2
        s += t
        k += 1
    return s


def taps():
    m = (N - 1) / 2
    w = 2 * FC / FS
    h = []
    for n in range(N):
        x = n - m
        sinc = w if x == 0 else math.sin(math.pi * w * x) / (math.pi * x)
        win = i0(BETA * math.sqrt(1 - (x / m) ** 2)) / i0(BETA)
        h.append(sinc * win)
    s = sum(h)
    q = [round(v / s * 32768) for v in h]
    q[N // 2] += 32768 - sum(q)
    return q


def response_db(q, f):
    re = sum(c * math.cos(2 * math.pi * f / FS * n) for n, c in enumerate(q))
    im = sum(c * math.sin(2 * math.pi * f / FS * n) for n, c in enumerate(q))
    return 20 * math.log10(max(math.hypot(re, im), 1e-9) / 32768)


if __name__ == "__main__":
    q = taps()
    assert q == q[::-1] and sum(q) == 32768
    print("pub const TAPS: [i32; %d] = [" % N)
    for i in range(0, N, 9):
        print("    " + ", ".join(str(v) for v in q[i:i + 9]) + ",")
    print("];")
    pb = max(abs(response_db(q, f)) for f in range(0, 6001, 50))
    sb = max(response_db(q, f) for f in range(10000, 24001, 50))
    print("passband max |dB| 0..6 kHz: %.3f" % pb)
    print("stopband max dB 10..24 kHz: %.1f" % sb)
    for f in (1000, 3000, 6000, 7000, 8000, 9000, 10000, 12000, 15000):
        print("  %5d Hz: %7.2f dB" % (f, response_db(q, f)))
