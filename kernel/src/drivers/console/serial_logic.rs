// SPDX-License-Identifier: MPL-2.0
//! Serial phase A (`docs/THINK-2026-12-13-serial-phase-a.md`): the pure
//! parts, host-tested in `tools/serial-logic-tests`. The UART presence
//! verdict and the timing summary's cycle-to-microsecond conversion.

#![allow(dead_code)] // each piece is used by one feature

/// A 16550 answered: both scratch patterns read back, and the line-status
/// register did not read all ones (an I/O read nothing decodes).
pub const fn presence_verdict(scratch_ok: bool, lsr: u8) -> bool {
    scratch_ok && lsr != 0xff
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

/// Print sites follow-up B (`docs/THINK-2026-12-13-print-sites-followup.md`
/// section B.2): what one completion line does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineVerdict {
    /// The first occurrence of its class: printed, whatever the budget.
    New,
    /// A repeat within the budget: printed.
    Repeat,
    /// The repeat that exhausts the budget: the suppression line instead.
    Suppress,
    /// Every later repeat: nothing.
    Silent,
}

/// Repeats printed per site before its suppression line.
pub const REPEATS_PRINTED: u32 = 8;

/// One site's throttle: a seen-class bitmap (256 classes) and a repeat
/// budget shared by all classes. Lock-free; no allocation.
pub struct CompletionThrottle {
    seen: [core::sync::atomic::AtomicU64; 4],
    repeats: core::sync::atomic::AtomicU32,
}

impl CompletionThrottle {
    pub const fn new() -> Self {
        use core::sync::atomic::{AtomicU32, AtomicU64};
        Self {
            seen: [
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
            ],
            repeats: AtomicU32::new(0),
        }
    }

    /// A line of class `class`: the caller that sets the class's bit owns the
    /// "new" line; otherwise it is a repeat.
    pub fn check(&self, class: u8) -> LineVerdict {
        use core::sync::atomic::Ordering;
        let bit = 1u64 << (class % 64);
        if self.seen[(class / 64) as usize].fetch_or(bit, Ordering::AcqRel) & bit == 0 {
            return LineVerdict::New;
        }
        self.repeat()
    }

    /// A repeat: the first `REPEATS_PRINTED` print, the next one is the
    /// suppression line (exactly one caller moves the count from 8 to 9),
    /// later ones are silent. The count saturates, so it never reopens.
    pub fn repeat(&self) -> LineVerdict {
        use core::sync::atomic::Ordering;
        let before = match self
            .repeats
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                Some(n.saturating_add(1))
            }) {
            Ok(n) | Err(n) => n,
        };
        if before < REPEATS_PRINTED {
            LineVerdict::Repeat
        } else if before == REPEATS_PRINTED {
            LineVerdict::Suppress
        } else {
            LineVerdict::Silent
        }
    }

    /// Test only: put the repeat count at `n` (the saturation KAT).
    #[cfg(test)]
    pub fn set_repeats(&self, n: u32) {
        self.repeats.store(n, core::sync::atomic::Ordering::Release);
    }
}

/// An xHCI completion code as a throttle class (the codes are 8-bit; a wider
/// value, which no xHCI produces, shares the last class).
pub fn usb_class(code: u32) -> u8 {
    u8::try_from(code).unwrap_or(u8::MAX)
}
