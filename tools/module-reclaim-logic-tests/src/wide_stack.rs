// SPDX-License-Identifier: MPL-2.0
//! The inference stack's logic with 1 MiB, as a kernel with `inference-stack-wide-guard` has
//! below the stack.

pub const INFERENCE_STACK_GUARD_LOW: u64 = 1024 * 1024;

// Included twice on purpose, once per extent (see `lib.rs`).
#[allow(clippy::duplicate_mod)]
#[path = "../../../kernel/src/mm/inference_stack_logic.rs"]
pub mod inference_stack_logic;
