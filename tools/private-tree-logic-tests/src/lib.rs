// SPDX-License-Identifier: MPL-2.0
//! Host KATs for the `.arthur` gate's rules
//! (`kernel/src/fs/private_tree_logic.rs`, mounted through `#[path]`), per
//! `docs/THINK-2026-12-04-arthur-private-tree-gate.md` §6.

extern crate alloc;

#[path = "../../../kernel/src/fs/private_tree_logic.rs"]
pub mod logic;

#[cfg(test)]
mod tests;
