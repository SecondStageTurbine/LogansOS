// SPDX-License-Identifier: MPL-2.0
//! A scripted random source: each draw is laid out in advance, so a test
//! knows every "random" byte the group used, and can make exactly one draw
//! fail. Test-only.

use std::cell::RefCell;
use std::collections::VecDeque;

use pq_core::EntropyError;

/// One expected draw.
pub enum Draw {
    /// The draw succeeds with exactly these bytes.
    Bytes(Vec<u8>),
    /// The draw fails.
    Fail,
}

#[derive(Default)]
struct State {
    queue: VecDeque<Draw>,
    /// Draws made, by length, successful or not.
    taken: Vec<usize>,
    /// Draws asked for after the script ran out, or of the wrong length.
    unexpected: usize,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Replace this thread's script.
pub fn set(draws: Vec<Draw>) {
    STATE.with(|s| {
        *s.borrow_mut() = State {
            queue: draws.into(),
            ..State::default()
        }
    });
}

/// The lengths of the draws made since [`set`].
pub fn taken() -> Vec<usize> {
    STATE.with(|s| s.borrow().taken.clone())
}

/// Draws still in the script.
pub fn remaining() -> usize {
    STATE.with(|s| s.borrow().queue.len())
}

/// Draws the script did not allow for. A test asserts this is zero.
pub fn unexpected() -> usize {
    STATE.with(|s| s.borrow().unexpected)
}

/// The `Fill` the groups under test are built over.
pub fn fill(out: &mut [u8]) -> Result<(), EntropyError> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.taken.push(out.len());
        match s.queue.pop_front() {
            Some(Draw::Bytes(bytes)) if bytes.len() == out.len() => {
                out.copy_from_slice(&bytes);
                Ok(())
            }
            Some(Draw::Fail) => Err(EntropyError),
            // No script left, or a draw of a length the test did not expect:
            // fail it and count it, never hand out made-up bytes.
            _ => {
                s.unexpected += 1;
                Err(EntropyError)
            }
        }
    })
}
