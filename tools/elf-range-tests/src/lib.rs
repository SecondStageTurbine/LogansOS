// SPDX-License-Identifier: MPL-2.0
//! Host KAT for B-22: where an ELF's loadable segments may lie
//! (`kernel/src/loader/elf_range.rs`, mounted unchanged). The guest side is
//! the `elf_reserved_range` scenario and its control.

#[path = "../../../kernel/src/loader/elf_range.rs"]
pub mod elf_range;

#[cfg(test)]
mod tests {
    use super::elf_range::{IMAGE_LIMIT, RangeError, USER_HALF_LIMIT, segment_pages};

    const PAGE: u64 = 0x1000;
    /// `pmap.rs` `USER_HEAP_LIMIT`; the kernel asserts the stack lies above it.
    const USER_HEAP_LIMIT: u64 = 0x0000_7000_0000_0000;
    const USER_STACK_TOP: u64 = 0x0000_7fff_ffff_f000;
    const USER_STACK_SIZE: u64 = 64 * 1024;

    #[test]
    fn an_ordinary_image_is_its_page_aligned_range() {
        assert_eq!(segment_pages(0x40_0000, 0x1234), Ok((0x40_0000, 0x40_2000)));
        assert_eq!(segment_pages(0x40_0010, 0x10), Ok((0x40_0000, 0x40_1000)));
    }

    #[test]
    fn a_segment_ending_exactly_at_the_limit_loads() {
        assert_eq!(
            segment_pages(IMAGE_LIMIT - PAGE, PAGE),
            Ok((IMAGE_LIMIT - PAGE, IMAGE_LIMIT))
        );
        // Its last byte is the page below the limit, even unaligned.
        assert_eq!(
            segment_pages(IMAGE_LIMIT - PAGE + 8, PAGE - 8),
            Ok((IMAGE_LIMIT - PAGE, IMAGE_LIMIT))
        );
    }

    #[test]
    fn one_byte_past_the_limit_is_refused() {
        assert_eq!(
            segment_pages(IMAGE_LIMIT - PAGE, PAGE + 1),
            Err(RangeError::Reserved)
        );
        assert_eq!(
            segment_pages(IMAGE_LIMIT - 1, 1),
            Ok((IMAGE_LIMIT - PAGE, IMAGE_LIMIT))
        );
        assert_eq!(segment_pages(IMAGE_LIMIT - 1, 2), Err(RangeError::Reserved));
    }

    #[test]
    fn every_reserved_part_is_refused() {
        for (what, va) in [
            ("heap base", IMAGE_LIMIT),
            ("heap end", USER_HEAP_LIMIT - PAGE),
            ("gap", USER_HEAP_LIMIT),
            (
                "guard below the stack",
                USER_STACK_TOP - USER_STACK_SIZE - PAGE,
            ),
            ("stack", USER_STACK_TOP - PAGE),
            ("page above the stack", USER_STACK_TOP),
        ] {
            assert_eq!(segment_pages(va, PAGE), Err(RangeError::Reserved), "{what}");
        }
    }

    #[test]
    fn an_empty_segment_in_the_reserved_part_is_refused_too() {
        assert_eq!(segment_pages(IMAGE_LIMIT, 0), Err(RangeError::Reserved));
        assert_eq!(segment_pages(0x40_0000, 0), Ok((0x40_0000, 0x40_0000)));
    }

    #[test]
    fn the_user_half_refusal_is_unchanged() {
        assert_eq!(
            segment_pages(USER_HALF_LIMIT, PAGE),
            Err(RangeError::OutsideUserHalf)
        );
        assert_eq!(
            segment_pages(USER_HALF_LIMIT - PAGE, PAGE + 1),
            Err(RangeError::OutsideUserHalf)
        );
        assert_eq!(
            segment_pages(u64::MAX - 4, 16),
            Err(RangeError::OutsideUserHalf)
        );
        // In the user half but above the limit: the new refusal, not the old.
        assert_eq!(
            segment_pages(USER_HALF_LIMIT - PAGE, PAGE),
            Err(RangeError::Reserved)
        );
    }

    /// The limit is a page boundary, so "below it" is exact at page grain.
    #[test]
    fn the_limits_are_page_aligned_and_ordered() {
        assert_eq!(IMAGE_LIMIT % PAGE, 0);
        const { assert!(IMAGE_LIMIT < USER_HEAP_LIMIT) };
        const { assert!(USER_STACK_TOP - USER_STACK_SIZE - PAGE >= USER_HEAP_LIMIT) };
        const { assert!(USER_STACK_TOP < USER_HALF_LIMIT) };
    }
}
