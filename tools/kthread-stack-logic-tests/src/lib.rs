// SPDX-License-Identifier: MPL-2.0
//! Host tests for `kernel/src/sched/stack_canary_logic.rs`: the canary at
//! the low end of a kernel thread's stack.

#[allow(dead_code)] // only the tests below use it
#[path = "../../../kernel/src/sched/stack_canary_logic.rs"]
mod stack_canary_logic;

#[cfg(test)]
mod tests {
    use super::stack_canary_logic::{BYTES, WORDS, first_damaged, word, write};

    fn fresh() -> Vec<u128> {
        let mut stack = vec![0u128; 32];
        write(&mut stack);
        stack
    }

    /// The bytes by hand: "KSTACK CANARY!ZZ", stored little-endian, so the
    /// lowest address holds the last letter; word 1 differs in one bit.
    #[test]
    fn the_pattern_as_bytes() {
        assert_eq!(
            word(0).to_le_bytes(),
            *b"ZZ!YRANAC KCATSK",
            "word 0, lowest address first"
        );
        assert_eq!(word(1).to_le_bytes(), *b"[Z!YRANAC KCATSK");
        assert_eq!((WORDS, BYTES), (4, 64));
    }

    #[test]
    fn a_fresh_stack_is_intact_and_only_its_low_end_is_written() {
        let stack = fresh();
        assert_eq!(first_damaged(&stack), None);
        assert!(stack[..WORDS].iter().all(|w| *w != 0));
        assert!(stack[WORDS..].iter().all(|w| *w == 0));
    }

    #[test]
    fn a_zeroed_stack_is_not_intact() {
        // What a stack with no canary written looks like.
        assert_eq!(first_damaged(&[0u128; 8]), Some((WORDS - 1, 0)));
    }

    #[test]
    fn the_highest_damaged_word_is_reported() {
        // A push that reached the top word only.
        let mut stack = fresh();
        stack[3] = 0xdead;
        assert_eq!(first_damaged(&stack), Some((3, 0xdead)));
        // Deeper: words 3, 2 and 1 gone. Still the one reached first.
        stack[2] = 1;
        stack[1] = 2;
        assert_eq!(first_damaged(&stack), Some((3, 0xdead)));
        // Only the lowest word (a write from below, or a skipped frame
        // that stored at its far end).
        let mut stack = fresh();
        stack[0] ^= 1;
        assert_eq!(first_damaged(&stack), Some((0, word(0) ^ 1)));
    }

    #[test]
    fn one_changed_bit_anywhere_is_seen() {
        for index in 0..WORDS {
            for bit in [0, 63, 64, 127] {
                let mut stack = fresh();
                stack[index] ^= 1u128 << bit;
                assert_eq!(first_damaged(&stack).map(|d| d.0), Some(index));
            }
        }
    }

    #[test]
    fn one_canary_word_copied_over_another_is_seen() {
        let mut stack = fresh();
        stack[2] = stack[1];
        assert_eq!(first_damaged(&stack), Some((2, word(1))));
    }

    #[test]
    fn words_above_the_canary_do_not_matter() {
        let mut stack = fresh();
        for slot in &mut stack[WORDS..] {
            *slot = u128::MAX;
        }
        assert_eq!(first_damaged(&stack), None);
    }
}
