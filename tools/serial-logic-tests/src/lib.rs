// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/drivers/console/serial_logic.rs` (serial phase
//! A): the UART presence verdict, the print throttle, the timing conversion.

#[path = "../../../kernel/src/drivers/console/serial_logic.rs"]
mod serial_logic;

#[cfg(test)]
mod tests {
    use super::serial_logic::{Throttle, Verdict, cycles_to_us, presence_verdict, verdict_for};

    #[test]
    fn presence_needs_scratch_and_a_line_status_that_is_not_all_ones() {
        // QEMU's 16550 at rest: THRE and TEMT set.
        assert!(presence_verdict(true, 0x60));
        // Nothing decodes the port: every read is 0xff, so the scratch
        // readback of 0x5a fails too; either alone means absent.
        assert!(!presence_verdict(false, 0xff));
        assert!(!presence_verdict(true, 0xff));
        assert!(!presence_verdict(false, 0x60));
    }

    #[test]
    fn throttle_prints_the_limit_then_one_suppression_then_nothing() {
        let t = Throttle::new(8);
        let got: Vec<Verdict> = (0..32).map(|_| t.check()).collect();
        assert_eq!(got.iter().filter(|v| **v == Verdict::Print).count(), 8);
        assert_eq!(got[8], Verdict::Suppress);
        assert!(got[9..].iter().all(|v| *v == Verdict::Silent));
        assert!(got[..8].iter().all(|v| *v == Verdict::Print));
        assert_eq!(t.calls(), 32);
    }

    #[test]
    fn throttle_limit_zero_suppresses_at_once() {
        assert_eq!(verdict_for(0, 0), Verdict::Suppress);
        assert_eq!(verdict_for(1, 0), Verdict::Silent);
    }

    #[test]
    fn throttle_saturates_instead_of_wrapping() {
        assert_eq!(verdict_for(u32::MAX, 8), Verdict::Silent);
    }

    #[test]
    fn cycles_convert_to_microseconds_only_with_a_known_rate() {
        assert_eq!(cycles_to_us(2_400_000_000, 2_400_000_000), Some(1_000_000));
        assert_eq!(cycles_to_us(624, 2_400_000_000), Some(0));
        assert_eq!(cycles_to_us(2_400, 2_400_000_000), Some(1));
        assert_eq!(cycles_to_us(123, 0), None);
        // A long boot's total does not overflow.
        assert_eq!(cycles_to_us(u64::MAX, 1_000_000), Some(u64::MAX));
    }
}
