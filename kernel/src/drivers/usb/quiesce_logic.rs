// SPDX-License-Identifier: MPL-2.0
//! The early USB quiesce's decisions (OT-132,
//! `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md` §4.1): what each step's
//! read-back must show, and what the controller is afterwards.
//!
//! Pure and kernel-free: `tools/vtd-state-logic-tests` path-includes it.
//!
//! PCI facts: COMMAND (config 0x04) bit 1 is memory decode, bit 2 bus
//! mastering, bit 10 INTx disable; STATUS is the upper half of the same
//! dword and is written as zero (trap R14). xHCI USBLEGSUP and USBLEGCTLSTS
//! bits are `xhci_silicon_logic`'s.

/// COMMAND: memory space decode.
pub const CMD_MEMORY: u16 = 1 << 1;
/// COMMAND: bus master enable.
pub const CMD_BUS_MASTER: u16 = 1 << 2;
/// COMMAND: INTx disable.
pub const CMD_INTX_DISABLE: u16 = 1 << 10;

/// A quiesce step (the `quiesce: <step>` failure line).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Q1: map the BAR with memory decode on.
    Bar,
    /// Q2: the BIOS-to-OS handoff.
    Handoff,
    /// Q3: SMI sources off.
    Smi,
    /// Q4: halted.
    Halt,
    /// Q5: bus mastering, MSI and MSI-X off.
    Bme,
}

impl Step {
    pub const fn name(self) -> &'static str {
        match self {
            Step::Bar => "bar",
            Step::Handoff => "handoff",
            Step::Smi => "smi",
            Step::Halt => "halt",
            Step::Bme => "bme",
        }
    }
}

/// How Q2 ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Handoff {
    /// The firmware released it.
    OsOwned,
    /// It didn't within the wait; ownership was forced and then read back.
    Forced,
    /// The controller has no legacy-support capability.
    NoLegacyCap,
}

impl Handoff {
    pub const fn name(self) -> &'static str {
        match self {
            Handoff::OsOwned => "os-owned",
            Handoff::Forced => "forced",
            Handoff::NoLegacyCap => "no-legacy-cap",
        }
    }
}

/// What a controller is after the quiesce (§4.1's outcome table).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Q1-Q5 passed: halted, SMIs off, bus mastering, MSI and MSI-X off.
    Quiesced(Handoff),
    /// A step failed; the Q5 cleanup read bus mastering back as 0. Never
    /// bound, keeps identity and its RMRRs, not counted as contained.
    Failed(Step),
    /// Bus mastering won't clear, or COMMAND reads all ones: identity, no
    /// I-14(c2) claim.
    Uncontained,
}

impl Outcome {
    /// Whether the controller may be bound or blocked: only a full quiesce.
    pub const fn quiesced(self) -> bool {
        matches!(self, Outcome::Quiesced(_))
    }
}

/// USBLEGSUP read back as released: BIOS-owned clear, OS-owned set.
pub const fn handoff_released(legsup: u32, bios_owned: u32, os_owned: u32) -> bool {
    legsup & bios_owned == 0 && legsup & os_owned != 0
}

/// The COMMAND value Q5 writes: bus mastering off, INTx off, everything
/// else (memory decode included) as it was.
pub const fn q5_command(command: u16) -> u16 {
    (command & !CMD_BUS_MASTER) | CMD_INTX_DISABLE
}

/// The outcome from the first failed step (if any) and Q5's read-back,
/// which runs whatever failed before it. `command_after` is COMMAND read
/// back after the Q5 write; `msi_off` and `msix_off` whether their enables
/// read back clear (true when the capability is absent).
pub const fn outcome(
    first_failure: Option<Step>,
    handoff: Handoff,
    command_after: u16,
    msi_off: bool,
    msix_off: bool,
) -> Outcome {
    if command_after == 0xffff || command_after & CMD_BUS_MASTER != 0 {
        return Outcome::Uncontained;
    }
    match first_failure {
        Some(step) => Outcome::Failed(step),
        None if !msi_off || !msix_off => Outcome::Failed(Step::Bme),
        None => Outcome::Quiesced(handoff),
    }
}

/// The controller's programming interface, for the class-0C03 census.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Xhci,
    /// EHCI: Seat K's E11 path clears its bus mastering before VT-d and
    /// brings it up behind the fence afterwards.
    Ehci,
    /// USB4 host router (0x40): identity until its own design (§7).
    Usb4,
    /// UHCI, OHCI, 0x80, 0xFE or anything else: skipped.
    Other(u8),
}

pub const fn kind(prog_if: u8) -> Kind {
    match prog_if {
        0x30 => Kind::Xhci,
        0x20 => Kind::Ehci,
        0x40 => Kind::Usb4,
        other => Kind::Other(other),
    }
}

/// Q2/Q3's evidence (relay 706 F7): the extended-capability walk must have
/// finished for "no legacy capability" to mean absence. A walk that stopped
/// early (left the BAR window, too many entries) proves nothing: the handoff
/// step fails, and Q5 still runs.
pub const fn legacy_evidence(
    walk_complete: bool,
    legacy: Option<u64>,
) -> Result<Option<u64>, Step> {
    if !walk_complete {
        return Err(Step::Handoff);
    }
    Ok(legacy)
}

/// A register read that came back all ones: the function stopped answering
/// (removed, powered down, or its BAR is gone). Never evidence of a state.
pub const fn unreadable(value: u32) -> bool {
    value == u32::MAX
}

/// Q4's read (relay 706 F7): `Some(halted)` from USBSTS, or `None` when the
/// read came back all ones, which is no proof of HCHalted.
pub const fn halted(usbsts: u32) -> Option<bool> {
    if unreadable(usbsts) {
        None
    } else {
        Some(usbsts & 1 != 0)
    }
}
