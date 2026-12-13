// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/net/wifi/scan_logic.rs`: hand-laid beacon and
//! probe-response bytes (`frames`), one test per malformed element shape, the
//! table's update and full policy, candidate order, the scan plan, and a
//! mutation sweep that must never panic.

#[path = "../../../kernel/src/net/wifi/scan_logic.rs"]
pub mod scan_logic;

pub mod frames;

#[cfg(test)]
mod tests;
