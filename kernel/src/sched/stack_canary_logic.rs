// SPDX-License-Identifier: MPL-2.0
//! The canary at the low end of a kernel thread's stack: the pattern, and
//! the test for it. Pure, so the host tests include this file
//! (`tools/kthread-stack-logic-tests`).
//!
//! A kernel thread's stack is a heap allocation with no unmapped page below
//! it, so a stack that grows past its low end writes into whatever the heap
//! put there, silently. The lowest [`WORDS`] words of every such stack hold
//! a pattern nothing else writes. A word that no longer holds it means the
//! stack reached its end.
//!
//! What this is not: a guard. It is looked at only at a context switch and
//! in the timer interrupt, so it reports an overflow after it happened, and
//! whatever was written below the stack before that look was written. A
//! frame large enough to step over all [`WORDS`] words without storing into
//! them is not seen at all.

/// How many 16-byte words the canary is: 64 bytes, the size the inference
/// stack's canary has.
pub const WORDS: usize = 4;

/// The canary's size in bytes.
#[allow(dead_code)] // the scenario's and the host tests' figure
pub const BYTES: usize = WORDS * 16;

/// ASCII "KSTACK CANARY!ZZ", most significant byte first. Not zero (a fresh
/// stack is zero), not a valid kernel address in either half.
const PATTERN: u128 = 0x4B53_5441_434B_2043_414E_4152_5921_5A5A;

/// The value word `index` holds: the pattern with the index folded in, so
/// one word copied over another is seen too.
pub const fn word(index: usize) -> u128 {
    PATTERN ^ (index as u128)
}

/// Write the canary into the low end of a new stack.
pub fn write(stack: &mut [u128]) {
    for (index, slot) in stack.iter_mut().take(WORDS).enumerate() {
        *slot = word(index);
    }
}

/// The highest damaged word of the canary and what it holds, or `None` if
/// all of it is intact. Highest first: a stack grows down, so that is the
/// word an overflow reaches first.
pub fn first_damaged(low: &[u128]) -> Option<(usize, u128)> {
    (0..WORDS.min(low.len()))
        .rev()
        .find(|&index| low[index] != word(index))
        .map(|index| (index, low[index]))
}
