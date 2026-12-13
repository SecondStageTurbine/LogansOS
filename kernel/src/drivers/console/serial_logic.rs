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
