// SPDX-License-Identifier: MPL-2.0
//! Whole-dword values for the two PCI config writes whose neighbour half has
//! write-one-to-clear bits (trap R14, `docs/NOTE-2026-12-05-be211-groundwork.md`).
//!
//! `pci::config_write_u16` goes through CF8/CFC as a read-modify-write of the
//! whole dword, so it writes the other half back with the value it just read.
//! Two neighbours make that a bug:
//!
//! - **STATUS** (0x06) sits beside **COMMAND** (0x04). Its error bits (8 and
//!   11–15) are write-one-to-clear, so replaying it clears any that are set.
//! - **Link Status** (PCIe capability + 0x12) sits beside **Link Control**
//!   (+ 0x10). Its bits 14 and 15 are write-one-to-clear.
//!
//! The fix is to write the dword with the neighbour half zero: a zero written
//! to a write-one-to-clear bit does nothing, and every other bit in those
//! halves is read-only. This file is pure so the host tests can check it.

/// Config offset of COMMAND (STATUS is the upper half of the same dword).
pub const COMMAND: u8 = 0x04;

/// Offset of Link Control inside the PCIe capability (Link Status is the
/// upper half of the same dword).
pub const PCIE_LINK_CONTROL: u8 = 0x10;

/// The dword to write at [`COMMAND`] to set COMMAND to `command` without
/// touching STATUS.
pub const fn command_dword(command: u16) -> u32 {
    command as u32
}

/// The dword to write at `pcie_cap + PCIE_LINK_CONTROL` to set Link Control
/// to `control` without touching Link Status.
#[cfg_attr(not(feature = "rtl8125"), allow(dead_code))]
pub const fn link_control_dword(control: u16) -> u32 {
    control as u32
}

/// The config offset of Link Control for a PCIe capability at `pcie_cap`.
/// `None` if the capability pointer isn't dword-aligned (its low two bits are
/// reserved, so a set bit means a bad pointer) or the register would fall
/// past the 256-byte config space.
#[cfg_attr(not(feature = "rtl8125"), allow(dead_code))]
pub const fn link_control_offset(pcie_cap: u8) -> Option<u8> {
    if pcie_cap & 0x3 != 0 {
        return None;
    }
    pcie_cap.checked_add(PCIE_LINK_CONTROL)
}
