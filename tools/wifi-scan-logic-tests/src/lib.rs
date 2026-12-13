// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/net/wifi/scan_logic.rs`: hand-laid beacon and
//! probe-response bytes (`frames`), one test per malformed element shape, the
//! table's update and full policy, candidate order, the scan plan, and a
//! mutation sweep that must never panic. Step 2's replay (`old_path`,
//! `replay`, `corpus`): the frozen MT7601U scan path against the new one.

#[path = "../../../kernel/src/net/wifi/scan_logic.rs"]
pub mod scan_logic;

pub mod corpus;
pub mod frames;
pub mod old_path;
pub mod replay;

#[cfg(test)]
mod replay_tests;
#[cfg(test)]
mod tests;
