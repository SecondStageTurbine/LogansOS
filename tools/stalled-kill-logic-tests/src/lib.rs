// SPDX-License-Identifier: MPL-2.0
//! Host tests for `kernel/src/sched/stalled_kill_logic.rs`: the kernel's own
//! functions, driven by a small model of threads that park and wake while a
//! checker runs. The model's clock is one the test advances, so an
//! interleaving is written down as a sequence of steps.

#[path = "../../../kernel/src/sched/stalled_kill_logic.rs"]
pub mod stalled_kill_logic;

#[cfg(test)]
mod tests;
