// SPDX-License-Identifier: MPL-2.0
//! Host tests for `kernel/src/sched/irq_tail_logic.rs` (OT-134 P0b): the
//! interrupt tail's result slot and its choice.

#[allow(dead_code)] // only the tests below use it
#[path = "../../../kernel/src/sched/irq_tail_logic.rs"]
mod irq_tail_logic;

#[cfg(test)]
mod tests {
    use super::irq_tail_logic::*;
    use core::mem::{align_of, offset_of, size_of};

    /// Note 19.1's table, word by word. The stub's assembly uses these
    /// offsets; a field moved or configured away fails here.
    #[test]
    fn the_slot_has_the_note_s_layout() {
        assert_eq!(size_of::<TailSlot>(), 56);
        assert_eq!(align_of::<TailSlot>(), 8);
        assert_eq!(offset_of!(TailSlot, action), 0);
        assert_eq!(offset_of!(TailSlot, prev_rsp_ptr), 8);
        assert_eq!(offset_of!(TailSlot, next_rsp), 16);
        assert_eq!(offset_of!(TailSlot, prev_fpu), 24);
        assert_eq!(offset_of!(TailSlot, next_fpu), 32);
        assert_eq!(offset_of!(TailSlot, release), 40);
        assert_eq!(offset_of!(TailSlot, release) + 8, 48);
        assert_eq!(TAIL_SLOT_RESERVE, 64);
    }

    #[test]
    fn the_tags_are_zero_to_four() {
        assert_eq!(
            [
                ACTION_NONE,
                ACTION_SWITCH,
                ACTION_SWITCH_RELEASE1,
                ACTION_SWITCH_RELEASE2,
                ACTION_EXIT
            ],
            [0, 1, 2, 3, 4]
        );
        let empty = TailSlot::EMPTY;
        assert_eq!(empty.action, ACTION_NONE);
    }

    /// An exit is chosen before a tick, and only for ring 3.
    #[test]
    fn exit_comes_before_the_tick_and_only_from_ring_3() {
        let both = REQ_TICK | REQ_EXIT_CHECK;
        assert_eq!(choose(both, 0, 3, || true), Choice::Exit);
        assert_eq!(choose(both, 0, 3, || false), Choice::Tick);
        // Ring 0: the exit query is not even asked.
        assert_eq!(choose(both, 0, 0, || panic!("asked")), Choice::Tick);
        // The macro's flag (1) counts as ring 3.
        assert_eq!(choose(REQ_EXIT_CHECK, 0, 1, || true), Choice::Exit);
        assert_eq!(choose(REQ_EXIT_CHECK, 0, 1, || false), Choice::Nothing);
        // No exit check asked for: no exit, whatever is wanted.
        assert_eq!(choose(REQ_TICK, 0, 3, || panic!("asked")), Choice::Tick);
        assert_eq!(choose(0, 0, 3, || panic!("asked")), Choice::Nothing);
    }

    /// A nested arrival's deferred request is acted on by the outermost one.
    #[test]
    fn a_deferred_request_is_folded_in() {
        assert_eq!(choose(0, REQ_TICK, 0, || false), Choice::Tick);
        assert_eq!(choose(REQ_EXIT_CHECK, REQ_TICK, 3, || false), Choice::Tick);
        assert_eq!(choose(0, REQ_EXIT_CHECK, 3, || true), Choice::Exit);
    }
}
