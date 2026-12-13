// SPDX-License-Identifier: MPL-2.0
//! Serial phase A (`docs/THINK-2026-12-13-serial-phase-a.md`): the pure
//! parts, host-tested in `tools/serial-logic-tests`. The UART presence
//! verdict, the print throttle's decision, and the timing summary's
//! cycle-to-microsecond conversion.

#![allow(dead_code)] // each piece is used by one feature

use core::sync::atomic::{AtomicU32, Ordering};

/// A 16550 answered: both scratch patterns read back, and the line-status
/// register did not read all ones (an I/O read nothing decodes).
pub const fn presence_verdict(scratch_ok: bool, lsr: u8) -> bool {
    scratch_ok && lsr != 0xff
}

/// The per-site budget the throttled sites use.
pub const SITE_LIMIT: u32 = 8;

/// What a throttled print site does this time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Print the line.
    Print,
    /// The limit was just reached: print one line saying the rest are
    /// suppressed (the site's counter keeps the total).
    Suppress,
    /// Print nothing.
    Silent,
}

/// A per-site print budget: the first `limit` calls print, the next prints
/// the suppression line, every later call is silent. Lock-free, so an ISR or
/// a holder of any lock may ask it.
pub struct Throttle {
    limit: u32,
    calls: AtomicU32,
}

impl Throttle {
    pub const fn new(limit: u32) -> Self {
        Self {
            limit,
            calls: AtomicU32::new(0),
        }
    }

    pub fn check(&self) -> Verdict {
        // Saturating: past u32::MAX calls the site is still silent.
        let n = self
            .calls
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                Some(n.saturating_add(1))
            })
            .unwrap_or(u32::MAX);
        verdict_for(n, self.limit)
    }

    /// The number of lines this site prints before its suppression line.
    pub const fn limit(&self) -> u32 {
        self.limit
    }

    /// How many times the site asked (printed or not).
    pub fn calls(&self) -> u32 {
        self.calls.load(Ordering::Relaxed)
    }
}

/// The verdict for the `n`-th call (0-based) under `limit`.
pub const fn verdict_for(n: u32, limit: u32) -> Verdict {
    if n < limit {
        Verdict::Print
    } else if n == limit {
        Verdict::Suppress
    } else {
        Verdict::Silent
    }
}

/// Cycles to whole microseconds at `hz`; `None` when the rate is unknown
/// (the summary then prints cycles, never an invented time).
pub const fn cycles_to_us(cycles: u64, hz: u64) -> Option<u64> {
    if hz == 0 {
        return None;
    }
    // u128: a long boot's total at a few GHz overflows u64 * 1e6.
    Some(((cycles as u128) * 1_000_000 / (hz as u128)) as u64)
}
