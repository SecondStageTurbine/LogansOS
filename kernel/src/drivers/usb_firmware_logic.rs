// SPDX-License-Identifier: MPL-2.0
//! OT-132 §4.1 (relay 788 F6): taking a withheld USB host controller from
//! firmware in PCI configuration space only, before its bus mastering is
//! cleared. Pure and host-tested (`tools/dma-isolation-logic-tests`).
//!
//! A withheld controller is never driven, so nothing here touches its
//! operational registers. What config space can do differs by kind:
//!
//! - **EHCI**: the USB Legacy Support capability (USBLEGSUP, EHCI 1.0 §2.1.7)
//!   carries the ownership semaphores, and USBLEGCTLSTS (§2.1.8) the legacy
//!   SMI enables. We set the HC OS Owned Semaphore with a one-byte write (byte
//!   3, `pci::config_write8` from #209; a dword write would write the BIOS
//!   semaphore in byte 2 back), wait a
//!   bounded time for firmware to clear the HC BIOS Owned Semaphore, then
//!   clear the SMI enables and read them back.
//! - **UHCI**: LEGSUP at config 0xC0 holds the legacy keyboard trap and
//!   SMI enables. We clear them (writing the status bits to clear too) and
//!   read them back. UHCI has no ownership semaphore.
//! - **OHCI**: its ownership change (HcControl.IR / HcCommandStatus.OCR) and
//!   its legacy emulation registers are in MMIO. Config space alone can't
//!   take it from firmware; the boot says so and never counts it as
//!   contained.
//!
//! What this does not prove: an SMI handler that ignores the semaphore and
//! the cleared enables can still run (on another SMI source) and set bus
//! mastering again. The second read of COMMAND (after VT-d init, and at the
//! census) reports such a controller UNCONTAINED; nothing prevents it.

/// The extended capability ID of USB Legacy Support (EHCI 1.0 Table 2-2).
pub const EC_ID_LEGACY: u8 = 0x01;
/// USBLEGSUP bit 16: HC BIOS Owned Semaphore.
pub const LEGSUP_BIOS_OWNED: u32 = 1 << 16;
/// USBLEGSUP byte 3 (bit 24 of the dword): HC OS Owned Semaphore, written
/// alone as a byte.
pub const LEGSUP_OS_OWNED_BYTE: u8 = 3;
/// USBLEGCTLSTS, at USBLEGSUP + 4.
pub const LEGCTLSTS_OFFSET: u8 = 0x04;
/// USBLEGCTLSTS bits 15:0: the SMI enables.
pub const LEGCTLSTS_ENABLES: u32 = 0xffff;
/// USBLEGCTLSTS bits 31:29: the SMI-on-change status bits, write 1 to clear.
pub const LEGCTLSTS_CHANGE_RWC: u32 = 0xe000_0000;
/// How long firmware gets to clear the BIOS semaphore. Firmware is given a
/// second, as the E1 driver gives it.
pub const EHCI_HANDOFF_TIMEOUT_MS: u64 = 1000;
/// The most capabilities the walk follows: 0x40..=0xfc holds 48 dwords.
pub const LEGACY_WALK_MAX_HOPS: usize = 48;
/// The take touches USBLEGSUP and USBLEGCTLSTS: 8 bytes from the capability,
/// which must therefore start at 0xf8 or below (#209's extent rule for the
/// byte write: dword-aligned, at least 0x40, eight bytes inside config space).
pub const LEGACY_EXTENT: u8 = 8;

/// UHCI LEGSUP, a 16-bit register at config 0xC0.
pub const UHCI_LEGSUP: u8 = 0xc0;
/// UHCI LEGSUP status bits, write 1 to clear: 15 (end of A20 pass-through)
/// and 11:8 (the port 60h/64h trap status).
pub const UHCI_LEGSUP_RWC: u16 = 0x8f00;
/// UHCI LEGSUP enables: 13 (USB PIRQ), 7 (SMI at end of pass-through),
/// 5 (A20 pass-through), 4 (USB SMI) and 3:0 (the port 60h/64h traps).
pub const UHCI_LEGSUP_ENABLES: u16 = 0x20bf;

/// The kind of USB 1.x/2.0 host controller, by programming interface.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Uhci,
    Ohci,
    Ehci,
}

impl Kind {
    /// From the serial-bus/USB programming interface; `None` for xHCI, USB4
    /// and anything else (they are not withheld).
    pub const fn from_prog_if(prog_if: u8) -> Option<Kind> {
        match prog_if {
            0x00 => Some(Kind::Uhci),
            0x10 => Some(Kind::Ohci),
            0x20 => Some(Kind::Ehci),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Kind::Uhci => "uhci",
            Kind::Ohci => "ohci",
            Kind::Ehci => "ehci",
        }
    }
}

/// Where the walk from EECP found the legacy capability.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LegacyCap {
    At(u8),
    /// A clean end of chain (EECP 0, or a next pointer of 0): firmware has
    /// nothing to hand over.
    Absent,
    /// A pointer below 0x40 (other than 0), not dword-aligned, past 0xf8 for
    /// the legacy capability, seen twice, or too many hops. Nothing is known
    /// and nothing is written.
    Malformed,
}

/// Walk the extended capabilities from `eecp`, reading each dword through
/// `read32(offset)`, to the legacy-support capability. The same walk as
/// `usb::ehci_logic::find_legacy_cap` (#209), which is compiled only with the
/// EHCI driver; this copy serves `vtd` builds without it.
pub fn find_legacy_cap(eecp: u8, mut read32: impl FnMut(u8) -> u32) -> LegacyCap {
    if eecp == 0 {
        return LegacyCap::Absent;
    }
    let mut seen = [false; 64];
    let mut offset = eecp;
    for _ in 0..LEGACY_WALK_MAX_HOPS {
        if offset < 0x40 || offset & 0x3 != 0 {
            return LegacyCap::Malformed;
        }
        let slot = (offset >> 2) as usize;
        if seen[slot] {
            return LegacyCap::Malformed;
        }
        seen[slot] = true;
        let cap = read32(offset);
        if (cap & 0xff) as u8 == EC_ID_LEGACY {
            return if u16::from(offset) + u16::from(LEGACY_EXTENT) <= 0x100 {
                LegacyCap::At(offset)
            } else {
                LegacyCap::Malformed
            };
        }
        let next = ((cap >> 8) & 0xff) as u8;
        if next == 0 {
            return LegacyCap::Absent;
        }
        offset = next;
    }
    LegacyCap::Malformed
}

/// Config space, as the firmware take sees it.
pub trait ConfigRegs {
    fn read16(&mut self, offset: u8) -> u16;
    fn write16(&mut self, offset: u8, value: u16);
    fn read32(&mut self, offset: u8) -> u32;
    fn write32(&mut self, offset: u8, value: u32);
    /// One byte, written alone.
    fn write8(&mut self, offset: u8, value: u8);
    /// Wait, bounded by `timeout_ms`, until `done` holds; whether it did.
    fn wait_until(&mut self, timeout_ms: u64, done: &mut dyn FnMut(&mut Self) -> bool) -> bool;
}

/// What the take found and did, per controller.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Take {
    /// EHCI with a legacy capability: the handoff's outcome.
    Ehci {
        at: u8,
        bios_before: bool,
        /// BIOS_OWNED cleared within the bound.
        released: bool,
        /// The SMI enables read back 0.
        smi_off: bool,
    },
    /// EHCI whose chain ends with no legacy capability (firmware has no
    /// handoff to make).
    EhciNoLegacy,
    /// EHCI whose capability chain is malformed, or whose EECP couldn't be
    /// read (BAR0 not memory-decoded): nothing was written.
    EhciUnknown,
    /// UHCI: the LEGSUP enables read back 0, or didn't.
    Uhci { smi_off: bool },
    /// OHCI: nothing config space can do.
    Ohci,
}

impl Take {
    /// Whether firmware's ownership was taken as far as config space can
    /// take it: the semaphore released and the SMI enables off (EHCI), the
    /// enables off (UHCI), or nothing to hand over. A function for which
    /// this is false is never counted as contained.
    pub const fn taken(self) -> bool {
        match self {
            Take::Ehci {
                released, smi_off, ..
            } => released && smi_off,
            Take::EhciNoLegacy => true,
            Take::Uhci { smi_off } => smi_off,
            Take::EhciUnknown | Take::Ohci => false,
        }
    }

    /// What the boot prints for it.
    pub const fn line(self) -> &'static str {
        match self {
            Take::Ehci {
                released: true,
                smi_off: true,
                ..
            } => "firmware=released smi=off",
            Take::Ehci {
                released: false,
                smi_off: true,
                ..
            } => "firmware=KEPT (no release within the bound) smi=off",
            Take::Ehci {
                released: true,
                smi_off: false,
                ..
            } => "firmware=released smi=STILL-ON",
            Take::Ehci { .. } => "firmware=KEPT (no release within the bound) smi=STILL-ON",
            Take::EhciNoLegacy => "firmware=none (no legacy capability)",
            Take::EhciUnknown => "firmware=UNKNOWN (no readable legacy capability)",
            Take::Uhci { smi_off: true } => "firmware=legsup-off",
            Take::Uhci { smi_off: false } => "firmware=legsup-STILL-ON",
            Take::Ohci => "firmware=KEPT (OHCI's handoff is not in config space)",
        }
    }
}

/// EHCI: request OS ownership (one byte), wait for firmware to release it,
/// then clear the SMI enables and read them back. A malformed chain writes
/// nothing. Unlike the E1 driver, a timeout does not force-clear the BIOS
/// semaphore: firmware that kept it is reported, not overridden.
pub fn take_ehci<R: ConfigRegs>(r: &mut R, eecp: u8) -> Take {
    let at = match find_legacy_cap(eecp, |o| r.read32(o)) {
        LegacyCap::At(at) => at,
        LegacyCap::Absent => return Take::EhciNoLegacy,
        LegacyCap::Malformed => return Take::EhciUnknown,
    };
    let bios_before = r.read32(at) & LEGSUP_BIOS_OWNED != 0;
    r.write8(at + LEGSUP_OS_OWNED_BYTE, 1);
    let released = r.wait_until(EHCI_HANDOFF_TIMEOUT_MS, &mut |r: &mut R| {
        r.read32(at) & LEGSUP_BIOS_OWNED == 0
    });
    r.write32(at + LEGCTLSTS_OFFSET, LEGCTLSTS_CHANGE_RWC);
    let smi_off = r.read32(at + LEGCTLSTS_OFFSET) & LEGCTLSTS_ENABLES == 0;
    Take::Ehci {
        at,
        bios_before,
        released,
        smi_off,
    }
}

/// UHCI: clear every LEGSUP enable (and the status bits), read back.
pub fn take_uhci<R: ConfigRegs>(r: &mut R) -> Take {
    r.write16(UHCI_LEGSUP, UHCI_LEGSUP_RWC);
    Take::Uhci {
        smi_off: r.read16(UHCI_LEGSUP) & UHCI_LEGSUP_ENABLES == 0,
    }
}

/// One withheld function's record.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Withheld {
    pub bdf: (u8, u8, u8),
    pub kind: Kind,
    pub take: Take,
    /// Bus mastering read back off right after the clear.
    pub off_early: bool,
    /// The clear ran before VT-d's first write.
    pub before_vtd: bool,
}

/// Whether the blocked domain is in force for one function (relay 843
/// R4-1): every condition, read from the live VT-d state, not the stored
/// table entry alone.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Blocking {
    /// Translation is on: this kernel holds the VT-d state and every unit
    /// reports GSTS.TES, read when the verdict is taken (relay 865).
    pub translating: bool,
    /// The context entry the hardware walks reads back `DID_BLOCKED`.
    pub entry_blocked: bool,
    /// A unit's scope covers the requester (it is not a coverage gap).
    pub covered: bool,
    /// No update for it is unconfirmed (`vtd-unconfirmed`).
    pub confirmed: bool,
}

impl Blocking {
    /// None of the four: no blocked domain.
    pub const NONE: Blocking = Blocking {
        translating: false,
        entry_blocked: false,
        covered: false,
        confirmed: false,
    };

    pub const fn in_force(self) -> bool {
        self.translating && self.entry_blocked && self.covered && self.confirmed
    }
}

/// What one withheld function adds up to, for the boot line and the count.
/// "Contained" only from exactly: the blocked domain in force
/// ([`Blocking::in_force`]), the take completed, and bus mastering read back
/// off at the early clear and now (relay 788 (c), relay 843 R4-1). A
/// function missing any of them is never counted as contained.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Contained,
    /// Bus mastering read on at a sample (or never cleared): UNCONTAINED.
    Uncontained,
    /// Bus mastering is off, but the take didn't complete (or can't, OHCI):
    /// firmware may still own it. Not counted as contained.
    FirmwareKept,
    /// Taken and bus mastering off, but no blocked domain in force (no
    /// translation, an entry that isn't blocked, no covering unit, or an
    /// unconfirmed update): not driven by this kernel, not counted as
    /// contained.
    NotDriven,
}

pub const fn verdict(w: Withheld, bme_now: bool, b: Blocking) -> Verdict {
    if bme_now || !w.off_early {
        return Verdict::Uncontained;
    }
    if !w.take.taken() {
        return Verdict::FirmwareKept;
    }
    if !b.in_force() {
        return Verdict::NotDriven;
    }
    Verdict::Contained
}

impl Verdict {
    pub const fn name(self) -> &'static str {
        match self {
            Verdict::Contained => "contained (blocked domain in force)",
            Verdict::Uncontained => "UNCONTAINED",
            Verdict::FirmwareKept => "firmware may still own it (not counted as contained)",
            Verdict::NotDriven => {
                "not driven by this kernel (no blocked domain in force; not counted as contained)"
            }
        }
    }
}
