// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/drivers/console/serial_logic.rs` (serial phase
//! A): the UART presence verdict and the timing conversion.

#[path = "../../../kernel/src/drivers/console/serial_logic.rs"]
mod serial_logic;

#[cfg(test)]
mod tests {
    use super::serial_logic::{
        CompletionThrottle, LineVerdict, cycles_to_us, presence_verdict, usb_class,
    };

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
    fn cycles_convert_to_microseconds_only_with_a_known_rate() {
        assert_eq!(cycles_to_us(2_400_000_000, 2_400_000_000), Some(1_000_000));
        assert_eq!(cycles_to_us(624, 2_400_000_000), Some(0));
        assert_eq!(cycles_to_us(2_400, 2_400_000_000), Some(1));
        assert_eq!(cycles_to_us(123, 0), None);
        // A long boot's total does not overflow.
        assert_eq!(cycles_to_us(u64::MAX, 1_000_000), Some(u64::MAX));
    }

    fn run(t: &CompletionThrottle, codes: &[u8]) -> Vec<LineVerdict> {
        codes.iter().map(|&c| t.check(c)).collect()
    }

    #[test]
    fn a_one_code_storm_prints_nine_then_one_suppression_line() {
        use LineVerdict::*;
        let t = CompletionThrottle::new();
        let v = run(&t, &[4; 12]);
        assert_eq!(v[0], New);
        assert!(v[1..9].iter().all(|&x| x == Repeat));
        assert_eq!(v[9], Suppress);
        assert_eq!(&v[10..], &[Silent, Silent]);
    }

    #[test]
    fn a_new_code_prints_after_suppression() {
        use LineVerdict::*;
        let t = CompletionThrottle::new();
        // The keyboard and mouse legs' list: 4x10, 6, 4x21.
        let mut codes = vec![4u8; 10];
        codes.push(6);
        codes.extend([4u8; 21]);
        let v = run(&t, &codes);
        let printed = v.iter().filter(|&&x| x == New || x == Repeat).count();
        assert_eq!(printed, 10); // code 4 new + 8 repeats, code 6 new
        assert_eq!(v.iter().filter(|&&x| x == Suppress).count(), 1);
        assert_eq!(v[10], New);
        // The ECM RX list: 4x8, 6, 4x7: new, 7 repeats, new 6, 1 repeat, suppress.
        let t = CompletionThrottle::new();
        let mut codes = vec![4u8; 8];
        codes.push(6);
        codes.extend([4u8; 7]);
        let v = run(&t, &codes);
        assert_eq!(v.iter().filter(|&&x| x != Silent).count(), 11);
        assert_eq!(v[8], New);
        assert_eq!(v[10], Suppress);
        // The ECM TX list: 4x8, 6: nine lines, no suppression yet.
        let t = CompletionThrottle::new();
        let mut codes = vec![4u8; 8];
        codes.push(6);
        let v = run(&t, &codes);
        assert!(v.iter().all(|&x| x == New || x == Repeat));
    }

    #[test]
    fn the_budget_saturates_and_never_reopens() {
        use LineVerdict::*;
        let t = CompletionThrottle::new();
        t.check(4);
        t.set_repeats(u32::MAX - 1);
        assert_eq!(t.check(4), Silent);
        assert_eq!(t.check(4), Silent);
        assert_eq!(t.check(4), Silent);
        // A new class still prints.
        assert_eq!(t.check(200), New);
    }

    #[test]
    fn exactly_one_suppression_line_under_contention() {
        use LineVerdict::*;
        let t = std::sync::Arc::new(CompletionThrottle::new());
        t.check(4);
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let t = t.clone();
                std::thread::spawn(move || (0..1000).map(|_| t.check(4)).collect::<Vec<_>>())
            })
            .collect();
        let all: Vec<LineVerdict> = handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect();
        assert_eq!(all.iter().filter(|&&x| x == Suppress).count(), 1);
        assert_eq!(all.iter().filter(|&&x| x == Repeat).count(), 8);
        assert_eq!(all.iter().filter(|&&x| x == New).count(), 0);
    }

    #[test]
    fn usb_codes_map_to_their_own_class() {
        assert_eq!(usb_class(6), 6);
        assert_eq!(usb_class(255), 255);
        assert_eq!(usb_class(4096), 255);
    }
}
