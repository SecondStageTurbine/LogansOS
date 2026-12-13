// SPDX-License-Identifier: MPL-2.0
//! PCI capability-list walk and extent checks, and the 16-bit configuration
//! write's access pattern, minus the hardware. Pure logic over a
//! configuration-space reader and a port abstraction; host-tested by
//! `tools/pci-logic-tests`.
//!
//! A capability's fields are reached as `cap + N` in the 8-bit configuration
//! offset space. The walk accepts any dword-aligned pointer from 0x40 to 0xfc,
//! so a function whose capability header sits near the top (0xfc, faulty or
//! hostile, reachable over Thunderbolt) would make `cap + N` overflow: a panic
//! in an overflow-checked build, or an offset that wraps into the header
//! (0xfc + 8 is COMMAND) in an unchecked one. Every caller therefore states
//! how many bytes from the header it touches (its extent), and a capability
//! that doesn't fit below 0x100 is refused and treated as absent.
//!
//! For a well-formed function, whose capabilities lie inside configuration
//! space by construction, the walk and its result are exactly the previous
//! code's (same start, mask, floor, loop guard and stop rules); the host KATs
//! hold the two against each other.

/// Status register bit 4: the function has a capability list.
pub const STATUS_CAPABILITIES_LIST: u16 = 1 << 4;
/// The capability-list pointer's offset in the header.
pub const CAP_POINTER: u8 = 0x34;
/// The lowest offset a capability may start at (the end of the header).
pub const CAP_FLOOR: u8 = 0x40;
/// Configuration space is 256 bytes: every field must end at or below this.
pub const CONFIG_END: u16 = 0x100;
/// The most capabilities the walk visits (a loop guard).
pub const MAX_CAPS: u8 = 48;

/// Bytes each caller touches, counted from the capability header.
pub mod extent {
    /// The header plus the 16-bit control word at +2 (MSI, MSI-X).
    pub const HEADER_AND_CONTROL: u8 = 4;
    /// PMCSR, the 16-bit register at +4 of the PM capability.
    pub const PM_PMCSR: u8 = 6;
    /// MSI-X control (+2) and the table offset/BIR dword (+4).
    pub const MSIX_TABLE: u8 = 8;
    /// The PCIe capability's Link Control, the 16-bit register at +0x10.
    pub const PCIE_LINK_CONTROL: u8 = 0x12;
}

/// Whether `extent` bytes from `ptr` lie inside configuration space.
pub const fn fits(ptr: u8, extent: u8) -> bool {
    ptr as u16 + extent as u16 <= CONFIG_END
}

/// The bytes the MSI setup touches, from its control word: the 32-bit form
/// writes the data at +8 (to +10), the 64-bit form at +12 (to +14); per-vector
/// masking adds the mask dword after the data (+12 or +16, four bytes).
pub const fn msi_extent(control: u16) -> u8 {
    let is_64_bit = control & (1 << 7) != 0;
    let has_mask_bits = control & (1 << 8) != 0;
    match (is_64_bit, has_mask_bits) {
        (false, false) => 10,
        (false, true) => 16,
        (true, false) => 14,
        (true, true) => 20,
    }
}

/// What a capability lookup found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    /// The capability's header offset; `extent` bytes from it fit.
    Found(u8),
    /// The function has no such capability (or no capability list).
    Absent,
    /// The capability is listed at `ptr`, but `extent` bytes from it would run
    /// past 0x100. Treated as absent.
    OutOfRange { ptr: u8, extent: u8 },
}

impl Lookup {
    /// The offset, when found and in range.
    pub fn ptr(self) -> Option<u8> {
        match self {
            Lookup::Found(p) => Some(p),
            _ => None,
        }
    }
}

/// Walk the capability list for `cap_id`. `status` is the Status register;
/// `read8` reads one configuration byte. The walk is the previous code's:
/// start at the pointer at 0x34, mask the low two bits, stop below 0x40, after
/// [`MAX_CAPS`] steps, at a 0 next pointer or one that points at itself.
/// Reading a header at `ptr` touches `ptr` and `ptr + 1` only, which the
/// 0xfc ceiling of a masked pointer keeps inside configuration space.
pub fn find_capability(
    status: u16,
    mut read8: impl FnMut(u8) -> u8,
    cap_id: u8,
    extent: u8,
) -> Lookup {
    if status & STATUS_CAPABILITIES_LIST == 0 {
        return Lookup::Absent;
    }
    let mut ptr = read8(CAP_POINTER) & !0x03;
    let mut guard = 0u8;
    while ptr >= CAP_FLOOR && guard < MAX_CAPS {
        let current = read8(ptr);
        let next = read8(ptr + 1) & !0x03;
        if current == cap_id {
            return if fits(ptr, extent) {
                Lookup::Found(ptr)
            } else {
                Lookup::OutOfRange { ptr, extent }
            };
        }
        if next == 0 || next == ptr {
            break;
        }
        ptr = next;
        guard += 1;
    }
    Lookup::Absent
}

/// Every capability with `cap_id` (the virtio vendor-specific walk), in list
/// order, each with its header offset; the caller checks each one's extent
/// with [`fits`] before reading its fields. Same walk rules as
/// [`find_capability`].
pub fn for_each_capability(
    status: u16,
    mut read8: impl FnMut(u8) -> u8,
    cap_id: u8,
    mut f: impl FnMut(u8),
) {
    if status & STATUS_CAPABILITIES_LIST == 0 {
        return;
    }
    let mut ptr = read8(CAP_POINTER) & !0x03;
    let mut guard = 0u8;
    while ptr >= CAP_FLOOR && guard < MAX_CAPS {
        let current = read8(ptr);
        let next = read8(ptr + 1) & !0x03;
        if current == cap_id {
            f(ptr);
        }
        if next == 0 || next == ptr {
            break;
        }
        ptr = next;
        guard += 1;
    }
}

/// The bytes a virtio vendor-specific capability's fields span, from its
/// length byte: the common fields to +16, and the notify multiplier dword at
/// +16 when the capability is at least 20 bytes. `None` when it is too short
/// to carry the common fields (the walk skips it, as before).
pub const fn virtio_cap_extent(cap_len: u8) -> Option<u8> {
    if cap_len >= 20 {
        Some(20)
    } else if cap_len >= 16 {
        Some(16)
    } else {
        None
    }
}

/// Configuration mechanism #1's two ports, as the 16-bit write uses them.
pub trait ConfigPorts {
    /// Write CONFIG_ADDRESS (0xCF8) for the dword holding `offset`.
    fn select(&mut self, dword_offset: u8);
    /// A 16-bit write to CONFIG_DATA + `byte` (0xCFC or 0xCFE).
    fn write16(&mut self, byte: u8, value: u16);
    /// An 8-bit write to CONFIG_DATA + `byte` (0xCFC to 0xCFF).
    fn write8(&mut self, byte: u8, value: u8);
}

/// A configuration write whose offset isn't a multiple of its width. It
/// would alias: mechanism #1 drops the low address bits, so a 16-bit write at
/// 0x05 would land on COMMAND (0x04). Refused, never written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Misaligned {
    pub offset: u8,
    pub width: u8,
}

/// Whether `offset` is a multiple of `width` (1, 2 or 4 bytes). Every byte
/// offset is aligned for a byte access.
pub const fn aligned(offset: u8, width: u8) -> bool {
    offset & (width - 1) == 0
}

/// Refuse a `width`-byte access at an `offset` it doesn't divide.
pub const fn check_aligned(offset: u8, width: u8) -> Result<(), Misaligned> {
    if aligned(offset, width) {
        Ok(())
    } else {
        Err(Misaligned { offset, width })
    }
}

/// Write the 16-bit register at `offset` with a true halfword access, so the
/// other half of its dword is never written (relay 747 item 1a). A
/// read-modify-write of the whole dword would echo the neighbour back, and a
/// neighbour with write-one-to-clear bits (STATUS beside COMMAND, Link Status
/// beside Link Control, Device Status beside Device Control) would lose every
/// bit it had recorded. An odd offset is refused before any port is touched
/// (relay 780 item 1).
pub fn write_u16(ports: &mut impl ConfigPorts, offset: u8, value: u16) -> Result<(), Misaligned> {
    check_aligned(offset, 2)?;
    ports.select(offset & 0xfc);
    ports.write16(offset & 0x2, value);
    Ok(())
}

/// PMCSR PME_Status (bit 15): write-one-to-clear (PCI PM 1.2 §3.2.4).
pub const PMCSR_PME_STATUS: u16 = 1 << 15;

/// The value a PMCSR write sends for `value`: PME_Status written 0. Every
/// caller writes back what it read with the power state changed, and a 1
/// read in PME_Status would clear the pending wake it records. Clearing it
/// on purpose would need its own helper; no caller does.
pub const fn pmcsr_write_value(value: u16) -> u16 {
    value & !PMCSR_PME_STATUS
}

/// Write the byte at `offset` with a true 8-bit access: the other three bytes
/// of its dword are never written, so a neighbour's write-one-to-clear or
/// semaphore bits keep their value (the EHCI handoff sets USBLEGSUP's
/// OS-owned byte at +3 without echoing the BIOS-owned byte at +2). Every
/// offset is aligned for a byte; the caller proves it lies inside
/// configuration space (its extent).
pub fn write_u8(ports: &mut impl ConfigPorts, offset: u8, value: u8) {
    ports.select(offset & 0xfc);
    ports.write8(offset & 0x3, value);
}

/// MSI Control: MSI Enable (bit 0).
pub const MSI_ENABLE: u16 = 1 << 0;
/// MSI-X Control: MSI-X Enable (bit 15) and Function Mask (bit 14).
pub const MSIX_ENABLE: u16 = 1 << 15;
pub const MSIX_FUNCTION_MASK: u16 = 1 << 14;

/// What silencing a function's MSI or MSI-X did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quiet {
    /// The source was on before (MSI Enable set; MSI-X enabled).
    pub was_on: bool,
    /// Read back after: it can't signal (MSI Enable clear; MSI-X disabled or
    /// function-masked).
    pub quiet: bool,
}

/// Silence an MSI capability through its control word at `cap + 2` (in range
/// whenever the capability was found with [`extent::HEADER_AND_CONTROL`]):
/// clear MSI Enable if it is set, then read it back. Touches no other field.
/// The one procedure for the power-off path and a refused setup.
pub fn quiet_msi(
    mut read16: impl FnMut(u8) -> u16,
    mut write16: impl FnMut(u8, u16),
    cap: u8,
) -> Quiet {
    let control = read16(cap + 2);
    let was_on = control & MSI_ENABLE != 0;
    if was_on {
        write16(cap + 2, control & !MSI_ENABLE);
    }
    Quiet {
        was_on,
        quiet: read16(cap + 2) & MSI_ENABLE == 0,
    }
}

/// Silence an MSI-X capability through its control word at `cap + 2`: set the
/// Function Mask if MSI-X is enabled (as the power-off path always has), then
/// read it back. A masked function holds its messages pending and signals
/// none; MSI-X Enable is left as it was, and so is the table.
pub fn quiet_msix(
    mut read16: impl FnMut(u8) -> u16,
    mut write16: impl FnMut(u8, u16),
    cap: u8,
) -> Quiet {
    let control = read16(cap + 2);
    let was_on = control & MSIX_ENABLE != 0;
    if was_on {
        write16(cap + 2, control | MSIX_FUNCTION_MASK);
    }
    let after = read16(cap + 2);
    Quiet {
        was_on,
        quiet: after & MSIX_ENABLE == 0 || after & MSIX_FUNCTION_MASK != 0,
    }
}

/// Why an MSI or MSI-X setup was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The fields the setup writes would run `extent` bytes from the header,
    /// past 0x100 (relay 759 item 6).
    OutOfRange { extent: u8 },
    /// No message address for the boot CPU (CP-68: its APIC ID needs more
    /// than the 8-bit MSI destination).
    NoAddress,
    /// The MSI-X table entry asked for is past the table's size.
    BadEntry { entry: u16, size: u32 },
    /// The MSI-X table's BAR region couldn't be mapped.
    TableUnmapped,
    /// MSI setup: the function's MSI-X Enable wouldn't clear, and MSI and
    /// MSI-X must never both be enabled (PCI 3.0 §6.8.3.3).
    MsixStillOn,
}

/// A refused setup: why, and what silencing the source did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused {
    pub why: Refusal,
    pub quiet: Quiet,
}

/// A function's configuration registers, as the MSI setup uses them.
pub trait MsiConfig {
    fn read16(&self, offset: u8) -> u16;
    fn write16(&mut self, offset: u8, value: u16);
    fn read32(&self, offset: u8) -> u32;
    fn write32(&mut self, offset: u8, value: u32);
}

/// The MSI-X table, beside the configuration registers.
pub trait MsixTable: MsiConfig {
    /// Map `len` bytes at `offset` in BAR `bir`; `false` if it can't be.
    fn map_table(&mut self, bir: u8, offset: u32, len: u32) -> bool;
    /// Write the dword at byte `at` of the mapped table.
    fn table_write32(&mut self, at: usize, value: u32);
}

/// What MSI setup did to the function's MSI-X, first, before anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MsixBefore {
    /// The function has no MSI-X capability.
    None,
    /// MSI-X was already disabled; nothing was written.
    WasOff,
    /// MSI-X was enabled (by firmware, or left enabled and masked by a
    /// refused MSI-X setup) and is now disabled.
    TurnedOff,
    /// MSI-X was enabled and its Enable bit wouldn't clear: MSI is refused
    /// ([`Refusal::MsixStillOn`]).
    StuckOn,
}

/// Clear MSI-X Enable at `msix_cap` if it is set, and read it back. The
/// Function Mask and the table are left as they are.
pub fn msix_off(
    mut read16: impl FnMut(u8) -> u16,
    mut write16: impl FnMut(u8, u16),
    msix_cap: u8,
) -> MsixBefore {
    let control = read16(msix_cap + 2);
    if control & MSIX_ENABLE == 0 {
        return MsixBefore::WasOff;
    }
    write16(msix_cap + 2, control & !MSIX_ENABLE);
    if read16(msix_cap + 2) & MSIX_ENABLE != 0 {
        MsixBefore::StuckOn
    } else {
        MsixBefore::TurnedOff
    }
}

/// What [`setup_msi`] did: to MSI-X first, then to MSI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MsiSetup {
    pub msix: MsixBefore,
    pub result: Result<(), Refused>,
}

/// Program MSI at `cap` (found with [`extent::HEADER_AND_CONTROL`]) for
/// `vector` and enable it.
///
/// `msix_cap` is the function's MSI-X capability, if it has one (found with
/// the same extent). Its Enable is cleared first, before any check, so the
/// function never has both on (PCI 3.0 §6.8.3.3) and a refused MSI leaves
/// no MSI-X behind to block the INTx fallback. Firmware may have left
/// MSI-X on, or a refused MSI-X setup left it enabled and masked before this
/// fallback.
///
/// Every refusal goes through one exit, which silences MSI ([`quiet_msi`])
/// before returning, so "refused" always means "silenced, or reported as
/// not silenced" (relay 780 item 2).
pub fn setup_msi(
    d: &mut impl MsiConfig,
    cap: u8,
    msix_cap: Option<u8>,
    vector: u8,
    address: Option<u32>,
) -> MsiSetup {
    let msix = match msix_cap {
        None => MsixBefore::None,
        Some(x) => {
            let cell = core::cell::RefCell::new(&mut *d);
            msix_off(
                |o| cell.borrow().read16(o),
                |o, v| cell.borrow_mut().write16(o, v),
                x,
            )
        }
    };
    let programmed = if msix == MsixBefore::StuckOn {
        Err(Refusal::MsixStillOn)
    } else {
        program_msi(d, cap, vector, address)
    };
    let result = programmed.map_err(|why| {
        let cell = core::cell::RefCell::new(d);
        let quiet = quiet_msi(
            |o| cell.borrow().read16(o),
            |o, v| cell.borrow_mut().write16(o, v),
            cap,
        );
        Refused { why, quiet }
    });
    MsiSetup { msix, result }
}

fn program_msi(
    d: &mut impl MsiConfig,
    cap: u8,
    vector: u8,
    address: Option<u32>,
) -> Result<(), Refusal> {
    let control = d.read16(cap + 2);
    let span = msi_extent(control);
    if !fits(cap, span) {
        return Err(Refusal::OutOfRange { extent: span });
    }
    let address = address.ok_or(Refusal::NoAddress)?;
    let is_64_bit = control & (1 << 7) != 0;
    let has_mask_bits = control & (1 << 8) != 0;
    d.write32(cap + 4, address);
    if is_64_bit {
        d.write32(cap + 8, 0);
        d.write16(cap + 12, vector as u16);
        if has_mask_bits {
            d.write32(cap + 16, 0);
        }
    } else {
        d.write16(cap + 8, vector as u16);
        if has_mask_bits {
            d.write32(cap + 12, 0);
        }
    }
    // One message (Multiple Message Enable, bits 6:4, = 0), then Enable.
    d.write16(cap + 2, (control & !(0x7 << 4)) | MSI_ENABLE);
    Ok(())
}

/// Program MSI-X table entry `entry` at `cap` (found with
/// [`extent::HEADER_AND_CONTROL`]) for `vector` and enable the function,
/// unmasked. As [`setup_msi`], every refusal silences the source
/// ([`quiet_msix`]) on its way out.
pub fn setup_msix(
    d: &mut impl MsixTable,
    cap: u8,
    vector: u8,
    entry: u16,
    address: Option<u32>,
) -> Result<(), Refused> {
    program_msix(d, cap, vector, entry, address).map_err(|why| {
        let cell = core::cell::RefCell::new(d);
        let quiet = quiet_msix(
            |o| cell.borrow().read16(o),
            |o, v| cell.borrow_mut().write16(o, v),
            cap,
        );
        Refused { why, quiet }
    })
}

fn program_msix(
    d: &mut impl MsixTable,
    cap: u8,
    vector: u8,
    entry: u16,
    address: Option<u32>,
) -> Result<(), Refusal> {
    if !fits(cap, extent::MSIX_TABLE) {
        return Err(Refusal::OutOfRange {
            extent: extent::MSIX_TABLE,
        });
    }
    let control = d.read16(cap + 2);
    let size = u32::from(control & 0x07ff) + 1;
    if u32::from(entry) >= size {
        return Err(Refusal::BadEntry { entry, size });
    }
    let address = address.ok_or(Refusal::NoAddress)?;
    let table = d.read32(cap + 4);
    if !d.map_table((table & 0x7) as u8, table & !0x7, size * 16) {
        return Err(Refusal::TableUnmapped);
    }
    let at = usize::from(entry) * 16;
    d.table_write32(at + 12, 1); // vector control: masked while written
    d.table_write32(at, address);
    d.table_write32(at + 4, 0);
    d.table_write32(at + 8, u32::from(vector));
    d.table_write32(at + 12, 0);
    d.write16(cap + 2, (control | MSIX_ENABLE) & !MSIX_FUNCTION_MASK);
    Ok(())
}
