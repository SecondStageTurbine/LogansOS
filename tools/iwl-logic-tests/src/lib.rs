// SPDX-License-Identifier: MPL-2.0
//! Host KATs for the BE211 (Intel Wi-Fi 7, 8086:E340) groundwork, OT-131
//! (`Plans/DISPATCH-2026-12-05-seat-r-be211-groundwork.md`). The modules
//! are mounted by `#[path]`, so these run the exact code the kernel will.
//!
//! The byte oracles are independent of the code under test: every fixture
//! and expected byte string below is laid out by hand, offset by offset,
//! from the layouts in the pinned Linux headers (`torvalds/linux` @
//! `c3500c5ef648855b0063e763d3847688fe68711d`, fetched raw with `curl`).
//! Nothing here is produced by an encoder and fed back to its decoder.
//!
//! The real firmware file is **not** in this repository. `real_image` runs
//! only when `IWL_UCODE_PATH` names a copy; see that module.

#![allow(dead_code)]

#[path = "../../../kernel/src/drivers/net/iwl/ucode_logic.rs"]
pub mod ucode_logic;

#[path = "../../../kernel/src/drivers/net/iwl/cmd_logic.rs"]
pub mod cmd_logic;

#[path = "../../../kernel/src/drivers/net/iwl/ring_logic.rs"]
pub mod ring_logic;

#[path = "../../../kernel/src/drivers/net/iwl/dma_ledger_logic.rs"]
pub mod dma_ledger_logic;

#[path = "../../../kernel/src/drivers/net/iwl/probe_logic.rs"]
pub mod probe_logic;

#[cfg(test)]
mod ucode_tests;

#[cfg(test)]
mod cmd_tests;

#[cfg(test)]
mod ring_tests;

#[cfg(test)]
mod ledger_tests;

#[cfg(test)]
mod probe_tests;

#[cfg(test)]
mod real_image;
