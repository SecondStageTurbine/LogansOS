// SPDX-License-Identifier: MPL-2.0
// Print sites follow-up B.3: the completion-code injection lists, shared by
// the kernel's decode hook (`test_harness::completion_inject`, by `include!`)
// and xtask's host replay of them through the real throttle (its
// `completion_controls_*` tests), so the host proof and the guest run use the
// same lists. Test-only data: no product code reads it.

/// The keyboard and mouse interrupt pipes: code 4 ten times (new, 8 repeats,
/// then the suppression line), code 6 (a new code: prints after the
/// suppression), code 4 21 more times (silent). 32 errors.
pub const HID: [u32; 32] = [
    4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 6, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4,
];

/// ECM bulk-in: code 4 eight times (new, 7 repeats), code 6 (new: it takes
/// no repeat), code 4 seven times (the 8th repeat, the suppression line,
/// five silent). 16 errors.
pub const RX: [u32; 16] = [4, 4, 4, 4, 4, 4, 4, 4, 6, 4, 4, 4, 4, 4, 4, 4];

/// ECM bulk-out: code 4 twelve times (new, 8 repeats, the suppression line,
/// two silent), then code 6, which prints only by the new-code rule. 13
/// errors.
pub const TX: [u32; 13] = [4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 6];

/// The accelerator legs: this many completions pass through first (eight
/// success lines, then the success suppression line).
pub const ACCEL_PASSES: usize = 12;

/// Then (status, added output length) per completion. Each leg first spends
/// the failure budget on status 1 (UNSUPPORTED_OP): new, 8 repeats, the
/// failure suppression line. Only then its own class, which prints only by
/// the new-class rule.
const UNSUPPORTED: (u32, u64) = (1, 0);
pub const ACCEL_SHAPE: [(u32, u64); 11] = [
    UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, UNSUPPORTED,
    UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, (4, 0),
];
/// Status OK with a wrong length: the malformed class.
pub const ACCEL_MALFORMED: [(u32, u64); 11] = [
    UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, UNSUPPORTED,
    UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, (0, 1),
];
/// Two unknown statuses: 256 is the unknown class's first line; 257 shares
/// the class, so it is a repeat past the budget and prints nothing.
pub const ACCEL_UNKNOWN: [(u32, u64); 12] = [
    UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, UNSUPPORTED,
    UNSUPPORTED, UNSUPPORTED, UNSUPPORTED, (256, 0), (257, 0),
];
