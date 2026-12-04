// SPDX-License-Identifier: MPL-2.0
//! OT-127 I5a: input-to-present latency samples and their summary
//! (`docs/THINK-2026-12-04-interface-gap-and-ladder.md` §2, I5). The WM
//! stamps a keystroke when it receives it and again when the present that
//! shows it has completed (its fence signalled); this keeps the last
//! [`MAX_SAMPLES`] differences and summarises them by nearest rank.
//!
//! What it measures is honest and partial: from the WM's receive to present
//! completion. It leaves out the kernel's input queue (I5b stamps the event in
//! the kernel) and the display's scanout.

/// Samples kept (the oldest is dropped past this).
pub const MAX_SAMPLES: usize = 64;

#[derive(Clone, Debug)]
pub struct Samples {
    buf: [u64; MAX_SAMPLES],
    /// Samples ever pushed; the newest is at `(pushed - 1) % MAX_SAMPLES`.
    pushed: u64,
}

impl Default for Samples {
    fn default() -> Self {
        Self {
            buf: [0; MAX_SAMPLES],
            pushed: 0,
        }
    }
}

/// A summary by nearest rank (the smallest sample with at least that share of
/// samples at or below it).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Summary {
    /// Samples summarised (at most [`MAX_SAMPLES`]).
    pub count: usize,
    pub p50: u64,
    pub p99: u64,
    pub max: u64,
}

impl Samples {
    /// One sample, in whatever unit the caller keeps (the WM pushes TSC
    /// cycles; the summary is in the same unit).
    pub fn push(&mut self, sample: u64) {
        self.buf[(self.pushed % MAX_SAMPLES as u64) as usize] = sample;
        self.pushed += 1;
    }

    /// Samples ever pushed (including any dropped).
    pub fn pushed(&self) -> u64 {
        self.pushed
    }

    /// The kept samples' summary, or `None` before the first.
    pub fn summary(&self) -> Option<Summary> {
        let count = (self.pushed as usize).min(MAX_SAMPLES);
        if count == 0 {
            return None;
        }
        let mut sorted = self.buf;
        let kept = &mut sorted[..count];
        kept.sort_unstable();
        let rank = |pct: usize| kept[(count * pct).div_ceil(100) - 1];
        Some(Summary {
            count,
            p50: rank(50),
            p99: rank(99),
            max: kept[count - 1],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_SAMPLES, Samples, Summary};

    /// Hand-ranked: 1..=10 ms. Nearest rank: p50 is the 5th smallest
    /// (ceil(10·50/100) = 5), p99 the 10th (ceil(9.9) = 10).
    #[test]
    fn nearest_rank_by_hand() {
        let mut s = Samples::default();
        assert_eq!(s.summary(), None);
        for ms in [7u64, 3, 10, 1, 5, 2, 9, 4, 8, 6] {
            s.push(ms * 1_000_000);
        }
        assert_eq!(
            s.summary(),
            Some(Summary {
                count: 10,
                p50: 5_000_000,
                p99: 10_000_000,
                max: 10_000_000,
            })
        );
        let mut one = Samples::default();
        one.push(42);
        assert_eq!(
            one.summary(),
            Some(Summary {
                count: 1,
                p50: 42,
                p99: 42,
                max: 42,
            })
        );
    }

    /// Past MAX_SAMPLES the oldest are dropped: 1..=100 keeps 37..=100.
    /// p50 = 32nd of those (ceil(64·0.5)) = 68; p99 = 64th (ceil(63.36)) = 100.
    #[test]
    fn keeps_the_newest() {
        let mut s = Samples::default();
        for v in 1..=100u64 {
            s.push(v);
        }
        assert_eq!(s.pushed(), 100);
        let sum = s.summary().unwrap();
        assert_eq!(sum.count, MAX_SAMPLES);
        assert_eq!((sum.p50, sum.p99, sum.max), (68, 100, 100));
    }
}
