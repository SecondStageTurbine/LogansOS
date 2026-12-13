// SPDX-License-Identifier: MPL-2.0
//! OT-123 E1: the EHCI host controller's register map and data-structure
//! encodings, as pure functions (`docs/THINK-2026-12-04-ehci-80e3.md`).
//! Host-tested by `tools/ehci-logic-tests` against hand-laid words.
//!
//! **Sources.** The Intel EHCI 1.0 specification could not be fetched from
//! this seat (www.intel.com is refused by the container's proxy), so, as the
//! PM ruled, every offset and bit below is taken from two independent
//! BSD-2-Clause headers, fetched raw with curl and read for values only (no
//! code is copied):
//! - NetBSD `sys/dev/usb/ehcireg.h` (The NetBSD Foundation), `trunk` at
//!   `9bb4f1d9e9dc`, 2026-12-04;
//! - FreeBSD `sys/dev/usb/controller/ehcireg.h` and `ehci.h`, `main` at
//!   `b82b4c2fab47`, 2026-12-04.
//!
//! The two agree on every value used here. They differ only in two places
//! that are driver policy, not hardware: the qTD "status errors" grouping
//! (NetBSD 0x3c, FreeBSD 0x74; we classify from the individual bits, which
//! agree) and allocation alignment (NetBSD 32, FreeBSD 64/128 bytes; the
//! structures need 32, and we give each its own page).
//!
//! Port numbers are 1-based, as both headers number them: `PORTSC(1)` is at
//! operational offset 0x44, right after `CONFIGFLAG` at 0x40.

// --- PCI configuration space -------------------------------------------------

/// The extended capability ID of USB Legacy Support (USBLEGSUP), found by
/// walking from HCCPARAMS.EECP in PCI configuration space.
pub const EC_ID_LEGACY: u8 = 0x01;
/// USBLEGSUP bit 16: the BIOS owns the controller (HC BIOS Owned Semaphore).
pub const LEGSUP_BIOS_OWNED: u32 = 1 << 16;
/// USBLEGSUP bit 24: the OS owns the controller (HC OS Owned Semaphore).
pub const LEGSUP_OS_OWNED: u32 = 1 << 24;
/// USBLEGCTLSTS, at USBLEGSUP + 4: the SMI enables and status (trap E2: we
/// write the enables to zero after the handoff).
pub const LEGCTLSTS_OFFSET: u8 = 0x04;
/// The byte of USBLEGSUP holding HC BIOS Owned (bit 16). The two semaphores
/// are adjacent bytes (EHCI 1.0 §2.1.7; §5.1).
pub const LEGSUP_BIOS_BYTE: u8 = 2;
/// The byte of USBLEGSUP holding HC OS Owned (bit 24).
pub const LEGSUP_OS_BYTE: u8 = 3;
/// The handoff touches USBLEGSUP and USBLEGCTLSTS: 8 bytes from the
/// capability, so it must start at 0xf8 or below.
pub const LEGACY_EXTENT: u8 = 8;
/// USBLEGCTLSTS written after the handoff: the SMI enables (15:0) off and
/// the change bits (31:29), which are write-one-to-clear, cleared.
pub const LEGCTLSTS_SMI_OFF: u32 = 0xe000_0000;

/// Where the extended-capability walk (HCCPARAMS.EECP, then each
/// capability's next pointer, bits 15:8) found USB Legacy Support.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegacyCap {
    /// USBLEGSUP at this configuration offset, with all [`LEGACY_EXTENT`]
    /// bytes inside configuration space.
    At(u8),
    /// A clean end of the chain (EECP 0, or a next pointer of 0) without a
    /// legacy capability: firmware has nothing to hand over.
    Absent,
    /// The chain is malformed: a pointer below 0x40 (other than 0), not
    /// dword-aligned, past 0xf8 for the legacy capability, seen twice (a
    /// loop), or more hops than configuration space holds. Nothing is
    /// written.
    Malformed,
}

/// The most capabilities the walk follows: 0x40..=0xfc holds 48 dwords.
pub const LEGACY_WALK_MAX_HOPS: usize = 48;

/// Walk the extended capabilities from `eecp`, reading each dword through
/// `read32(offset)`, to the legacy-support capability. Every pointer it
/// reads through is dword-aligned and in 0x40..=0xfc, so `read32` is never
/// asked for a misaligned or out-of-range dword, and the capability it
/// returns leaves room for USBLEGCTLSTS at +4.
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
        let slot = usize::from(offset >> 2);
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

/// Configuration space as the handoff uses it.
pub trait LegacyRegs {
    fn read32(&mut self, offset: u8) -> u32;
    /// A true 8-bit write (`pci::config_write8`).
    fn write8(&mut self, offset: u8, value: u8);
    fn write32(&mut self, offset: u8, value: u32);
    /// Wait up to `timeout_ms` for HC BIOS Owned at `offset` to clear.
    fn wait_released(&mut self, offset: u8, timeout_ms: u64) -> bool;
}

/// What the handoff found and did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handoff {
    /// No legacy capability: nothing to do.
    Absent,
    /// The capability chain is malformed: nothing was written.
    Malformed,
    /// The controller was taken: whether the BIOS owned it before, and
    /// whether it let go within the timeout (if not, its byte was cleared).
    Taken {
        at: u8,
        bios_before: bool,
        released: bool,
    },
}

/// Trap E2: take the controller from the BIOS, then turn its SMIs off.
///
/// The OS-owned semaphore is set with a byte write at USBLEGSUP + 3, so the
/// BIOS-owned byte at + 2 is never written back: a whole-dword write echoed
/// it, and a BIOS that released between our read and our write had it set
/// again (registers: EHCI 1.0 §2.1.7 USBLEGSUP, §2.1.8 USBLEGCTLSTS;
/// protocol: §5.1).
///
/// If the BIOS doesn't let go within [`HANDOFF_TIMEOUT_MS`], its byte is
/// cleared and the controller taken anyway. That is our policy, not the
/// specification's: §5.1 has the OS set OS Owned and wait for BIOS Owned to
/// clear, and leaves the wait to the OS. Drivers differ: NetBSD forces after
/// a one-second timeout; FreeBSD reports the timeout and leaves BIOS Owned
/// set. We force, keeping the previous code's behaviour, so a firmware that
/// never answers can't leave the controller unusable; the log line says
/// `released=false` when it happens.
pub fn handoff(regs: &mut impl LegacyRegs, eecp: u8) -> Handoff {
    let at = match find_legacy_cap(eecp, |o| regs.read32(o)) {
        LegacyCap::At(at) => at,
        LegacyCap::Absent => return Handoff::Absent,
        LegacyCap::Malformed => return Handoff::Malformed,
    };
    let bios_before = regs.read32(at) & LEGSUP_BIOS_OWNED != 0;
    regs.write8(at + LEGSUP_OS_BYTE, 1);
    let released = regs.wait_released(at, HANDOFF_TIMEOUT_MS);
    if !released {
        regs.write8(at + LEGSUP_BIOS_BYTE, 0);
    }
    regs.write32(at + LEGCTLSTS_OFFSET, LEGCTLSTS_SMI_OFF);
    Handoff::Taken {
        at,
        bios_before,
        released,
    }
}

// --- Capability registers (MMIO, from BAR0) ----------------------------------

/// CAPLENGTH (byte 0): where the operational registers start.
pub const CAP_CAPLENGTH: usize = 0x00;
pub const CAP_HCSPARAMS: usize = 0x04;
pub const CAP_HCCPARAMS: usize = 0x08;

/// HCSPARAMS, decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HcsParams {
    /// N_PORTS, bits 3:0.
    pub ports: u8,
    /// PPC, bit 4: the driver controls port power.
    pub port_power_control: bool,
    /// N_CC, bits 15:12: companion controllers (0 on the 80E3, trap E7).
    pub companions: u8,
}

pub const fn hcs_params(v: u32) -> HcsParams {
    HcsParams {
        ports: (v & 0xf) as u8,
        port_power_control: v & 0x10 != 0,
        companions: ((v >> 12) & 0xf) as u8,
    }
}

/// HCCPARAMS, decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HccParams {
    /// Bit 0: 64-bit addressing capable. We still keep every structure below
    /// 4 GiB and write CTRLDSSEGMENT = 0 (trap E6).
    pub addr64: bool,
    /// EECP, bits 15:8: PCI config offset of the first extended capability
    /// (0 = none).
    pub eecp: u8,
}

pub const fn hcc_params(v: u32) -> HccParams {
    HccParams {
        addr64: v & 1 != 0,
        eecp: ((v >> 8) & 0xff) as u8,
    }
}

// --- Operational registers (from BAR0 + CAPLENGTH) ---------------------------

pub const OP_USBCMD: usize = 0x00;
pub const OP_USBSTS: usize = 0x04;
pub const OP_USBINTR: usize = 0x08;
pub const OP_FRINDEX: usize = 0x0c;
pub const OP_CTRLDSSEGMENT: usize = 0x10;
pub const OP_PERIODICLISTBASE: usize = 0x14;
pub const OP_ASYNCLISTADDR: usize = 0x18;
pub const OP_CONFIGFLAG: usize = 0x40;

/// PORTSC for 1-based root port `port`.
pub const fn op_portsc(port: u8) -> usize {
    0x40 + 4 * port as usize
}

pub const CMD_RS: u32 = 1 << 0;
pub const CMD_HCRESET: u32 = 1 << 1;
/// Frame list size, bits 3:2; 0 = 1024 entries (the only size we use).
pub const CMD_FLS_MASK: u32 = 0b11 << 2;
pub const CMD_PSE: u32 = 1 << 4;
pub const CMD_ASE: u32 = 1 << 5;
pub const CMD_IAAD: u32 = 1 << 6;
/// Interrupt threshold, bits 23:16, in microframes. 8 (one frame) is the
/// spec's default; we keep it.
pub const CMD_ITC_MASK: u32 = 0xff << 16;
pub const CMD_ITC_8: u32 = 0x08 << 16;

pub const STS_INT: u32 = 1 << 0;
pub const STS_ERRINT: u32 = 1 << 1;
pub const STS_PCD: u32 = 1 << 2;
pub const STS_FLR: u32 = 1 << 3;
pub const STS_HSE: u32 = 1 << 4;
pub const STS_IAA: u32 = 1 << 5;
/// The write-1-to-clear interrupt bits, 5:0.
pub const STS_INTR_MASK: u32 = 0x3f;
pub const STS_HCH: u32 = 1 << 12;
pub const STS_PSS: u32 = 1 << 14;
pub const STS_ASS: u32 = 1 << 15;

/// USBINTR enables, same bit positions as the USBSTS interrupt bits.
pub const INTR_ENABLE: u32 = STS_INT | STS_ERRINT | STS_PCD | STS_HSE | STS_IAA;

pub const CONFIGFLAG_CF: u32 = 1;

pub const PS_CS: u32 = 1 << 0;
pub const PS_CSC: u32 = 1 << 1;
pub const PS_PE: u32 = 1 << 2;
pub const PS_PEC: u32 = 1 << 3;
pub const PS_OCA: u32 = 1 << 4;
pub const PS_OCC: u32 = 1 << 5;
pub const PS_SUSP: u32 = 1 << 7;
pub const PS_PR: u32 = 1 << 8;
/// Line status, bits 11:10. 0b01 (K-state) while disconnected-from-reset
/// means a low-speed device.
pub const PS_LS_MASK: u32 = 0b11 << 10;
pub const PS_LS_KSTATE: u32 = 0b01 << 10;
pub const PS_PP: u32 = 1 << 12;
/// Port owner: set hands the port to a companion. No companion here, so we
/// never set it.
pub const PS_PO: u32 = 1 << 13;
/// The write-1-to-clear change bits.
pub const PS_CHANGE_MASK: u32 = PS_CSC | PS_PEC | PS_OCC;

/// The value to write to PORTSC to change only the bits in `set`/`clear`,
/// from the value `read`: the write-1-to-clear change bits are written as 0,
/// so no pending change is lost by accident. To acknowledge changes, pass
/// them in `ack`.
pub const fn portsc_write(read: u32, set: u32, clear: u32, ack: u32) -> u32 {
    ((read & !PS_CHANGE_MASK) | set) & !clear | (ack & PS_CHANGE_MASK)
}

/// What a root port shows, decoded from PORTSC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortState {
    /// No device.
    Empty,
    /// A device whose line state says low speed: an EHCI root port can't
    /// drive it, and there is no companion to hand it to (N_CC = 0).
    LowSpeed,
    /// A device that is connected but not yet reset.
    Connected,
    /// Reset done and enabled: a high-speed device (a full-speed one stays
    /// disabled after reset, which is `Connected` again).
    Enabled,
}

pub const fn port_state(v: u32) -> PortState {
    if v & PS_CS == 0 {
        PortState::Empty
    } else if v & PS_PE != 0 {
        PortState::Enabled
    } else if v & PS_LS_MASK == PS_LS_KSTATE {
        PortState::LowSpeed
    } else {
        PortState::Connected
    }
}

// --- Link pointers ------------------------------------------------------------

/// Link pointer bit 0: terminate (no next element).
pub const LINK_TERMINATE: u32 = 1;
/// Link pointer type, bits 2:1: a queue head.
pub const LINK_TYPE_QH: u32 = 0b01 << 1;

/// A link pointer to the queue head at physical `addr` (32-byte aligned, below
/// 4 GiB).
pub const fn link_qh(addr: u32) -> u32 {
    (addr & !0x1f) | LINK_TYPE_QH
}

/// Trap E1 (AMD SB700/SB800/Hudson EHCI, `1022:7808`): a frame-list entry with
/// only the terminate bit set can make the controller fetch outside its
/// memory, so every one of the 1024 entries points at an inactive dummy QH
/// instead. The dummy QH's own horizontal link terminates.
pub fn fill_frame_list(list: &mut [u32], dummy_qh: u32) {
    for entry in list.iter_mut() {
        *entry = link_qh(dummy_qh);
    }
}

/// The 1024-entry frame list.
pub const FRAME_LIST_ENTRIES: usize = 1024;

// --- qTD (queue element transfer descriptor) ---------------------------------

/// qTD token status bits 7:0.
pub const QTD_ACTIVE: u32 = 1 << 7;
pub const QTD_HALTED: u32 = 1 << 6;
pub const QTD_BUFERR: u32 = 1 << 5;
pub const QTD_BABBLE: u32 = 1 << 4;
pub const QTD_XACTERR: u32 = 1 << 3;
pub const QTD_MISSED_MICRO: u32 = 1 << 2;

/// PID code, bits 9:8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pid {
    Out = 0,
    In = 1,
    Setup = 2,
}

/// Bytes one qTD can move: five 4 KiB buffer pages, less the first page's
/// offset. We cap every qTD at 16 KiB with a page-aligned start, so the
/// limit never bites.
pub const QTD_MAX_BYTES: u32 = 0x7fff;

/// A qTD token: total bytes (30:16), IOC (15), error counter 3 (11:10), the
/// PID (9:8), active (7), and the data toggle (31).
pub const fn qtd_token(pid: Pid, bytes: u32, toggle: bool, ioc: bool) -> u32 {
    ((toggle as u32) << 31)
        | ((bytes & QTD_MAX_BYTES) << 16)
        | ((ioc as u32) << 15)
        | (3 << 10)
        | ((pid as u32) << 8)
        | QTD_ACTIVE
}

/// Bytes still to transfer, from a token the controller wrote back.
pub const fn qtd_residue(token: u32) -> u32 {
    (token >> 16) & QTD_MAX_BYTES
}

/// What a retired qTD means, in the neutral completion numbering the class
/// drivers use (`usb::host::CC_*`, xHCI §6.4.5 values): `None` while the qTD
/// is still active.
pub const fn qtd_completion(token: u32, posted: u32) -> Option<u32> {
    if token & QTD_ACTIVE != 0 {
        return None;
    }
    if token & QTD_HALTED == 0 {
        // Retired without a halt: success, or short if bytes remain.
        return Some(if qtd_residue(token) == 0 || posted == 0 {
            1 // CC_SUCCESS
        } else {
            13 // CC_SHORT_PACKET
        });
    }
    // Halted. With no error bit it is a STALL handshake from the device.
    Some(if token & QTD_BABBLE != 0 {
        3 // Babble Detected
    } else if token & QTD_BUFERR != 0 {
        2 // Data Buffer Error
    } else if token & (QTD_XACTERR | QTD_MISSED_MICRO) != 0 {
        4 // USB Transaction Error
    } else {
        6 // CC_STALL
    })
}

// --- QH (queue head) ----------------------------------------------------------

/// Endpoint speed field, bits 13:12 of the endpoint characteristics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eps {
    Full = 0,
    Low = 1,
    High = 2,
}

/// QH endpoint characteristics (dword 1):
/// device address 6:0, endpoint 11:8, speed 13:12, DTC 14 (toggle from the
/// qTD), head of reclamation 15, max packet 26:16, control endpoint 27 (only
/// for a non-high-speed control endpoint), NAK reload 31:28.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndpointChars {
    pub address: u8,
    pub endpoint: u8,
    pub speed: Eps,
    pub toggle_from_qtd: bool,
    pub head_of_list: bool,
    pub max_packet: u16,
    pub nak_reload: u8,
}

pub const fn qh_chars(c: EndpointChars) -> u32 {
    let control = c.endpoint == 0 && !matches!(c.speed, Eps::High);
    (c.address as u32 & 0x7f)
        | ((c.endpoint as u32 & 0xf) << 8)
        | ((c.speed as u32) << 12)
        | ((c.toggle_from_qtd as u32) << 14)
        | ((c.head_of_list as u32) << 15)
        | ((c.max_packet as u32 & 0x7ff) << 16)
        | ((control as u32) << 27)
        | ((c.nak_reload as u32 & 0xf) << 28)
}

/// QH endpoint capabilities (dword 2): S-mask 7:0, C-mask 15:8, hub address
/// 22:16, hub port 29:23, high-bandwidth multiplier 31:30 (1 transaction).
/// The hub fields name the high-speed hub whose transaction translator
/// carries a full- or low-speed endpoint's split transactions (E3).
pub const fn qh_caps(s_mask: u8, c_mask: u8, hub_addr: u8, hub_port: u8) -> u32 {
    s_mask as u32
        | ((c_mask as u32) << 8)
        | ((hub_addr as u32 & 0x7f) << 16)
        | ((hub_port as u32 & 0x7f) << 23)
        | (1 << 30)
}

/// NAK reload for high-speed control and bulk queue heads.
pub const ASYNC_NAK_RELOAD: u8 = 4;

/// The endpoint a queue head serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueEndpoint {
    /// EP0, at its first max packet for the target's speed.
    Control,
    Bulk {
        endpoint: u8,
        max_packet: u16,
    },
    Interrupt {
        endpoint: u8,
        max_packet: u16,
    },
}

/// A queue head's static words and its schedule, computed in one place
/// (relay 649 B2). The fields are private to this module, so the driver's
/// `Queue::new` can only take what [`queue_params`] computed: a call site
/// can't pass a hand-written caps word or the wrong schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueueParams {
    chars: u32,
    caps: u32,
    schedule: Schedule,
    tt_hub: Option<u8>,
}

impl QueueParams {
    pub const fn chars(self) -> u32 {
        self.chars
    }
    pub const fn caps(self) -> u32 {
        self.caps
    }
    pub const fn schedule(self) -> Schedule {
        self.schedule
    }
    /// The high-speed hub whose TT carries this queue's split transactions
    /// (`None` at high speed).
    pub const fn tt_hub(self) -> Option<u8> {
        self.tt_hub
    }
}

/// The queue head for endpoint `ep` of the device at `address`, reached as
/// `target` says: its characteristics word, its capabilities word (split
/// fields and masks for a full/low-speed device behind a TT), and its schedule
/// (interrupt endpoints on the periodic one, control and bulk on the async).
pub const fn queue_params(target: Target, address: u8, ep: QueueEndpoint) -> QueueParams {
    let (endpoint, max_packet, interrupt, toggle_from_qtd) = match ep {
        QueueEndpoint::Control => (0, target.ep0_initial_max_packet(), false, true),
        QueueEndpoint::Bulk {
            endpoint,
            max_packet,
        } => (endpoint, max_packet, false, false),
        QueueEndpoint::Interrupt {
            endpoint,
            max_packet,
        } => (endpoint, max_packet, true, false),
    };
    QueueParams {
        chars: qh_chars(EndpointChars {
            address,
            endpoint,
            speed: target.speed,
            toggle_from_qtd,
            head_of_list: false,
            max_packet: max_packet & 0x7ff,
            nak_reload: target.nak_reload(interrupt, ASYNC_NAK_RELOAD),
        }),
        caps: target.endpoint_caps(interrupt),
        schedule: if interrupt {
            Schedule::Periodic
        } else {
            Schedule::Async
        },
        tt_hub: if target.split() {
            Some(target.hub_addr)
        } else {
            None
        },
    }
}

/// What a control transfer's end needs (relay 656): reset the queue when work
/// is still in flight or the wait timed out; recover the TT on a split queue
/// whenever the transfer didn't simply succeed. That includes an error on the
/// last (status) qTD, which retires cleanly with nothing left in flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlEnd {
    pub reset_queue: bool,
    pub recover_tt: bool,
}

pub const fn control_end(
    split: bool,
    finished: bool,
    in_flight: usize,
    any_error: bool,
) -> ControlEnd {
    let reset_queue = !finished || in_flight != 0;
    ControlEnd {
        reset_queue,
        recover_tt: split && (reset_queue || any_error),
    }
}

/// Translators that may not be used: CLEAR_TT_BUFFER failed after an
/// interrupted split transaction through them (relay 649 B1). Keyed by
/// controller and hub address (every hub runs with a single TT). Fail
/// closed: once the table is full, every translator reads as blocked.
#[derive(Clone, Copy, Debug)]
pub struct TtBlocks {
    slots: [Option<(u8, u8)>; 16],
    saturated: bool,
}

impl TtBlocks {
    pub const fn new() -> Self {
        TtBlocks {
            slots: [None; 16],
            saturated: false,
        }
    }

    pub fn block(&mut self, ctrl: u8, hub: u8) {
        if self.is_blocked(ctrl, hub) {
            return;
        }
        match self.slots.iter_mut().find(|s| s.is_none()) {
            Some(slot) => *slot = Some((ctrl, hub)),
            None => self.saturated = true,
        }
    }

    pub fn is_blocked(&self, ctrl: u8, hub: u8) -> bool {
        self.saturated || self.slots.contains(&Some((ctrl, hub)))
    }
}

impl Default for TtBlocks {
    fn default() -> Self {
        Self::new()
    }
}

/// The S-mask for a high-speed interrupt endpoint polled once per frame:
/// microframe 0. (A poll interval below one frame is rounded up to a frame.)
pub const HS_INTERRUPT_SMASK: u8 = 0x01;

/// Split interrupt endpoints (E3, THINK E3 row): the start-split in
/// microframe 0, the complete-splits in microframes 2, 3 and 4.
pub const SPLIT_INTERRUPT_SMASK: u8 = 0x01;
pub const SPLIT_INTERRUPT_CMASK: u8 = 0x1c;

/// Where a device sits, as its queue heads need it: its speed and, for a
/// full- or low-speed device, the high-speed hub and port whose TT it is
/// reached through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub speed: Eps,
    pub hub_addr: u8,
    pub hub_port: u8,
}

impl Target {
    /// A target from the host seam's view of a device (`usb::host::Link`):
    /// its speed and, below high speed, its TT's hub address and port. A
    /// full/low-speed device with no TT has nowhere to be reached on EHCI
    /// without a companion controller; it maps to `None`.
    pub const fn from_link(speed: Eps, tt: Option<(u8, u8)>) -> Option<Target> {
        match (speed, tt) {
            (Eps::High, _) => Some(Target::HIGH),
            (_, Some((hub_addr, hub_port))) => Some(Target {
                speed,
                hub_addr,
                hub_port,
            }),
            (_, None) => None,
        }
    }

    /// A high-speed device (on a root port or behind a high-speed hub): no TT.
    pub const HIGH: Target = Target {
        speed: Eps::High,
        hub_addr: 0,
        hub_port: 0,
    };

    /// True when transfers to this device are split transactions.
    pub const fn split(self) -> bool {
        !matches!(self.speed, Eps::High)
    }

    /// EP0's max packet size before the device descriptor says otherwise
    /// (USB 2.0 §5.5.3): 64 at high speed, 8 below it.
    pub const fn ep0_initial_max_packet(self) -> u16 {
        if self.split() { 8 } else { 64 }
    }

    /// NAK reload for one of this device's queue heads: `async_reload` for a
    /// high-speed control or bulk endpoint, 0 for an interrupt endpoint and
    /// for every split endpoint (NAK throttling applies to high-speed
    /// transactions only; NetBSD `ehci.c` does the same, read for principle).
    pub const fn nak_reload(self, interrupt: bool, async_reload: u8) -> u8 {
        if interrupt || self.split() {
            0
        } else {
            async_reload
        }
    }

    /// The capabilities word for one of this device's endpoints. A high-speed
    /// interrupt endpoint is polled in microframe 0; a split one starts in
    /// microframe 0 and completes in 2–4. Async (control and bulk) endpoints
    /// have zero masks; a split one still names its hub and port.
    pub const fn endpoint_caps(self, interrupt: bool) -> u32 {
        match (self.split(), interrupt) {
            (false, false) => qh_caps(0, 0, 0, 0),
            (false, true) => qh_caps(HS_INTERRUPT_SMASK, 0, 0, 0),
            (true, false) => qh_caps(0, 0, self.hub_addr, self.hub_port),
            (true, true) => qh_caps(
                SPLIT_INTERRUPT_SMASK,
                SPLIT_INTERRUPT_CMASK,
                self.hub_addr,
                self.hub_port,
            ),
        }
    }
}

/// bMaxPacketSize0 from the first 8 bytes of a device descriptor, as EP0's
/// max packet: 8, 16, 32 or 64 at full speed; always 8 at low speed (USB 2.0
/// §5.5.3). Anything else is taken as 8.
pub const fn ep0_max_packet(speed: Eps, b_max_packet_size0: u8) -> u16 {
    match (speed, b_max_packet_size0) {
        (Eps::Low, _) => 8,
        (Eps::High, _) => 64,
        (Eps::Full, 8 | 16 | 32 | 64) => b_max_packet_size0 as u16,
        (Eps::Full, _) => 8,
    }
}

/// Byte offsets inside a QH: horizontal link, characteristics, capabilities,
/// current qTD, then the overlay (a qTD image) from 0x10.
pub const QH_HLINK: usize = 0x00;
pub const QH_CHARS: usize = 0x04;
pub const QH_CAPS: usize = 0x08;
pub const QH_CUR_QTD: usize = 0x0c;
pub const QH_OVERLAY: usize = 0x10;
/// Byte offsets inside a qTD (and the QH overlay): next qTD, alternate next
/// qTD, token, then five buffer pointers.
pub const QTD_NEXT: usize = 0x00;
pub const QTD_ALT_NEXT: usize = 0x04;
pub const QTD_TOKEN: usize = 0x08;
pub const QTD_BUFFER0: usize = 0x0c;

/// The high dwords of the five buffer pointers, used when the controller is
/// 64-bit capable (HCCPARAMS bit 0): both headers lay them out after the five
/// low words (`qtd_buffer_hi[5]`), so a qTD is 0x34 bytes and the QH overlay's
/// high words start at QH + 0x30. A 32-bit controller ignores them; we always
/// write them (zero when addressing is low).
pub const QTD_BUFFER_HI0: usize = 0x20;
/// Bytes one qTD occupies with the 64-bit words: 13 dwords.
pub const QTD_BYTES_64: usize = 0x34;
/// Bytes one QH occupies with the 64-bit overlay: 4 dwords plus a qTD.
pub const QH_BYTES_64: usize = QH_OVERLAY + QTD_BYTES_64;

/// How the controller reaches the DMA arena (trap E6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Addressing {
    /// The whole arena is below 4 GiB: 32-bit pointers, CTRLDSSEGMENT 0.
    Low,
    /// The arena is in the 4 GiB segment whose upper 32 bits these are; the
    /// controller is 64-bit capable, so CTRLDSSEGMENT takes them and every
    /// buffer pointer's high word is set to them.
    Segment(u32),
}

/// Why the controller can't reach the arena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressingRefusal {
    /// The arena is above 4 GiB and the controller has only 32-bit pointers.
    AboveFourGib,
    /// The arena spans a 4 GiB boundary: no single segment covers it.
    SpansSegments,
}

/// Decide the addressing for an arena of `len` bytes at physical `base`.
pub const fn addressing(
    base: u64,
    len: u64,
    addr64: bool,
) -> Result<Addressing, AddressingRefusal> {
    let last = base + len - 1;
    if last < (1u64 << 32) {
        return Ok(Addressing::Low);
    }
    if !addr64 {
        return Err(AddressingRefusal::AboveFourGib);
    }
    if base >> 32 != last >> 32 {
        return Err(AddressingRefusal::SpansSegments);
    }
    Ok(Addressing::Segment((base >> 32) as u32))
}

/// Where the qTD ring starts in an endpoint's page: past the QH with its
/// 64-bit overlay (0x44 bytes), at the next 64-byte boundary. (Review 508 on
/// #168: at 0x40 the overlay's last high word landed on qTD 0's next pointer
/// on a 64-bit controller.)
pub const QH_PAGE_QTD_BASE: usize = 0x80;
/// The qTD stride in that page: 64 bytes holds a 64-bit qTD (0x34) at the
/// 32-byte alignment both need.
pub const QH_PAGE_QTD_STRIDE: usize = 0x40;

/// The five qTD buffer-pointer words for a transfer of `len` bytes starting
/// at physical `addr` (below 4 GiB): page 0 carries the offset, and each
/// following page boundary the transfer actually reaches is the next word.
/// Words for pages it doesn't reach are 0, so no pointer ever leaves the
/// buffer the caller fenced (review 508 on #168). `None` when the transfer
/// doesn't fit five pages from its offset (EHCI 1.0: at most 20 KiB, less
/// the offset into page 0).
pub const fn qtd_buffers(addr: u32, len: u32) -> Option<[u32; 5]> {
    let offset = addr & 0xfff;
    if len > 0x5000 - offset {
        return None;
    }
    // Pages touched: the one holding `addr`, plus each boundary crossed
    // before the last byte. A zero-length transfer touches none past page 0.
    let pages = if len == 0 {
        1
    } else {
        (offset + len - 1) / 0x1000 + 1
    };
    let page = addr & !0xfff;
    let mut out = [addr, 0, 0, 0, 0];
    let mut k = 1;
    while k < pages as usize {
        out[k] = page.wrapping_add(0x1000 * k as u32);
        k += 1;
    }
    Some(out)
}

/// The buffer words for a transfer of `len` bytes into a fenced buffer of
/// `fenced_len` bytes at `addr`: `None` when the transfer would run past the
/// fenced buffer (review 508 on #168: `submit(addr, 4096)` on an 8-byte
/// witness) or past one qTD's reach. Every word it returns names a page
/// inside the fenced span.
pub const fn transfer_buffers(fenced_len: u64, addr: u32, len: u32) -> Option<[u32; 5]> {
    if len as u64 > fenced_len {
        return None;
    }
    qtd_buffers(addr, len)
}

// --- Timing (trap E5 and the handoff) ----------------------------------------

/// Port reset is held this long (USB 2.0 §7.1.7.5: at least 10 ms from a
/// root port; 50 ms is the conservative value every driver uses).
pub const PORT_RESET_MS: u64 = 50;
/// The BIOS gets this long to release the controller after we set OS-owned.
pub const HANDOFF_TIMEOUT_MS: u64 = 1000;
/// HCHalted and the schedule-status bits must follow their command within
/// 16 microframes (2 ms); we allow ten times that.
pub const HALT_TIMEOUT_MS: u64 = 20;

/// The `UsbDevice::slot_id` for an EHCI device: xHCI numbers its slots from
/// 1 up (a few dozen at most), so EHCI devices take 0x80 and above, 0x40 per
/// controller: controller 0 addresses 1-63 are 0x81-0xBF, controller 1's
/// 0xC1-0xFF. The device lists, claims and disk bindings key on it.
pub const fn host_slot_id(controller: u8, address: u8) -> u8 {
    0x80 | ((controller & 1) << 6) | (address & 0x3f)
}

// --- Bring-up sequence (trap E5, and the failure state) ------------------------

/// HCRESET must clear itself within this long.
pub const RESET_TIMEOUT_MS: u64 = 250;
/// PORTSC.PR must read back 0 within this long after software writes it 0
/// (USB 2.0 root ports: 2 ms; we allow five times that).
pub const PORT_RESET_CLEAR_MS: u64 = 10;
/// Reset recovery before the first transfer (USB 2.0 §7.1.7.5).
pub const PORT_RESET_RECOVERY_MS: u64 = 10;

/// The operational registers the bring-up sequence touches, plus a bounded
/// wait and a delay. The kernel implements it over MMIO and the TSC; the host
/// KATs over a scripted controller, so every failure point is tested.
pub trait OpRegs {
    fn read(&mut self, offset: usize) -> u32;
    fn write(&mut self, offset: usize, value: u32);
    /// Poll until `read(offset) & mask == want`, for at most `ms`; true once
    /// it held.
    fn wait(&mut self, ms: u64, offset: usize, mask: u32, want: u32) -> bool;
    fn delay(&mut self, ms: u64);
}

/// The bring-up step that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartStep {
    /// HCHalted never followed RS = 0, before the reset.
    Halt,
    /// HCRESET never cleared itself.
    Reset,
    /// HCHalted never cleared after RS = 1.
    Run,
    /// ASS and PSS never both followed ASE and PSE.
    Schedules,
}

/// A failed bring-up: the step, and whether the controller was then
/// confirmed halted (RS, ASE and PSE clear and HCHalted read back set).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartFailure {
    pub step: StartStep,
    pub halted: bool,
}

impl StartFailure {
    /// The refusal the driver returns, naming the step and the state it
    /// left the controller in.
    pub const fn message(self) -> &'static str {
        match (self.step, self.halted) {
            (StartStep::Halt, _) => "controller would not halt",
            (StartStep::Reset, true) => "controller reset timed out; left halted",
            (StartStep::Reset, false) => "controller reset timed out; halt not confirmed",
            (StartStep::Run, true) => "controller would not run; left halted",
            (StartStep::Run, false) => "controller would not run; halt not confirmed",
            (StartStep::Schedules, true) => "schedules would not start; left halted",
            (StartStep::Schedules, false) => "schedules would not start; halt not confirmed",
        }
    }
}

/// Stop the controller: clear RS, ASE and PSE in one write (the other
/// command bits kept), then wait, bounded, for HCHalted. True once it is
/// confirmed halted.
pub fn stop<R: OpRegs>(r: &mut R) -> bool {
    let cmd = r.read(OP_USBCMD);
    r.write(OP_USBCMD, cmd & !(CMD_RS | CMD_ASE | CMD_PSE));
    r.wait(HALT_TIMEOUT_MS, OP_USBSTS, STS_HCH, STS_HCH)
}

/// Which schedule a queue head is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Schedule {
    /// Control and bulk: the asynchronous ring (ASE / ASS).
    Async,
    /// Interrupt: the periodic frame list (PSE / PSS).
    Periodic,
}

impl Schedule {
    const fn bits(self) -> (u32, u32) {
        match self {
            Schedule::Async => (CMD_ASE, STS_ASS),
            Schedule::Periodic => (CMD_PSE, STS_PSS),
        }
    }
}

/// Turn `schedule` off and wait, bounded, for its status bit to read 0.
/// Once it does, the controller no longer reads or writes any queue head or
/// qTD on that schedule, so software may rewrite them (review 508 on #168:
/// never rewrite an active queue). False when the status bit never cleared:
/// the caller must not touch the descriptors, and stops the controller.
pub fn pause<R: OpRegs>(r: &mut R, schedule: Schedule) -> bool {
    let (cmd_bit, sts_bit) = schedule.bits();
    let cmd = r.read(OP_USBCMD);
    r.write(OP_USBCMD, cmd & !cmd_bit);
    r.wait(HALT_TIMEOUT_MS, OP_USBSTS, sts_bit, 0)
}

/// Turn `schedule` back on and wait, bounded, for its status bit to follow
/// (trap E5: never change an enable while its status disagrees).
pub fn resume<R: OpRegs>(r: &mut R, schedule: Schedule) -> bool {
    let (cmd_bit, sts_bit) = schedule.bits();
    let cmd = r.read(OP_USBCMD);
    r.write(OP_USBCMD, cmd | cmd_bit);
    r.wait(HALT_TIMEOUT_MS, OP_USBSTS, sts_bit, sts_bit)
}

/// Whether a running controller has failed: USBSTS.HSE (host system error,
/// after which the controller halts itself) or HCHalted set while it should
/// be running. The driver then stops it and drives nothing more on it.
pub const fn failed(usbsts: u32) -> bool {
    usbsts & (STS_HSE | STS_HCH) != 0
}

/// Halt, then reset (EHCI requires a halted controller before HCRESET). A
/// reset leaves the controller halted with every schedule off.
pub fn halt_and_reset<R: OpRegs>(r: &mut R) -> Result<(), StartFailure> {
    if !stop(r) {
        return Err(StartFailure {
            step: StartStep::Halt,
            halted: false,
        });
    }
    r.write(OP_USBCMD, CMD_HCRESET);
    if !r.wait(RESET_TIMEOUT_MS, OP_USBCMD, CMD_HCRESET, 0) {
        let halted = stop(r);
        return Err(StartFailure {
            step: StartStep::Reset,
            halted,
        });
    }
    Ok(())
}

/// Run, then both schedules, each confirmed by its status bit before going
/// on (trap E5). The lists and their base registers must already be valid.
/// Any failure stops the controller again before returning, so a refused
/// bring-up never leaves it running.
pub fn start<R: OpRegs>(r: &mut R) -> Result<(), StartFailure> {
    // Run, 1024-entry frame list, threshold one frame.
    r.write(OP_USBCMD, CMD_ITC_8 | CMD_RS);
    if !r.wait(HALT_TIMEOUT_MS, OP_USBSTS, STS_HCH, 0) {
        let halted = stop(r);
        return Err(StartFailure {
            step: StartStep::Run,
            halted,
        });
    }
    let cmd = r.read(OP_USBCMD);
    r.write(OP_USBCMD, cmd | CMD_ASE | CMD_PSE);
    if !r.wait(
        HALT_TIMEOUT_MS,
        OP_USBSTS,
        STS_ASS | STS_PSS,
        STS_ASS | STS_PSS,
    ) {
        let halted = stop(r);
        return Err(StartFailure {
            step: StartStep::Schedules,
            halted,
        });
    }
    Ok(())
}

/// How a root-port reset ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortReset {
    /// The port came out enabled: a high-speed device.
    Enabled,
    /// The reset completed but the port stayed disabled: a full-speed device,
    /// which only a companion controller could drive.
    NotEnabled,
    /// PR never read back 0: the reset did not complete, so the port is
    /// skipped, never enumerated.
    Stuck,
}

/// Reset root port `port`: PR on (PE off, the change bits cleared), hold,
/// PR off, confirm PR reads 0, recover, then read the port's state.
pub fn reset_port<R: OpRegs>(r: &mut R, port: u8) -> PortReset {
    let reg = op_portsc(port);
    let v = r.read(reg);
    r.write(reg, portsc_write(v, PS_PR, PS_PE, PS_CHANGE_MASK));
    r.delay(PORT_RESET_MS);
    let v = r.read(reg);
    r.write(reg, portsc_write(v, 0, PS_PR, 0));
    if !r.wait(PORT_RESET_CLEAR_MS, reg, PS_PR, 0) {
        return PortReset::Stuck;
    }
    r.delay(PORT_RESET_RECOVERY_MS);
    if port_state(r.read(reg)) == PortState::Enabled {
        PortReset::Enabled
    } else {
        PortReset::NotEnabled
    }
}

// --- Device isolation (review 508 item 4 on #168) ---------------------------

use crate::drivers::dma_isolation_logic::Isolation;

/// Whether EHCI may take bus mastering on this machine, from the machine-wide
/// isolation state (`drivers::dma_isolation`, CLAUDE.md I-14): `Err` names
/// the refusal. `NoIommu` and `NotDriven` run, in the fenced arena alone,
/// under the plain notice (J.c., 2026-12-05: an IOMMU present but not driven
/// is treated like none, until OT-132 and the AMD-Vi work close the gap).
/// `Remapping` is refused until EHCI proves its function is in the fence
/// domain after VT-d init (trap E11). `Unreadable` and `Unknown` can't tell
/// whether an IOMMU is present, and refuse.
pub const fn isolation_verdict(state: Isolation) -> Result<(), &'static str> {
    match state {
        Isolation::NoIommu | Isolation::NotDriven => Ok(()),
        Isolation::Remapping => Err(
            "isolation=remapping: EHCI does not yet prove its function is in the fence domain (trap E11)",
        ),
        Isolation::Unreadable => {
            Err("isolation=tables-unreadable: cannot tell whether an IOMMU is present")
        }
        Isolation::Unknown => Err("isolation=unknown: the firmware tables have not been read"),
        #[cfg(feature = "vtd")]
        Isolation::RemapFailed => Err(
            "isolation=remap-failed: an IOMMU unit may still translate with tables we don't vouch for",
        ),
    }
}

// --- Trap E11: EHCI on a machine with a driven IOMMU ------------------------------
// The design is `docs/THINK-2026-12-06-ehci-e11-remapping.md` (rev 2, relay 647):
// on `remapping` the controller is deferred until VT-d is up, with bus mastering
// cleared first; companions are quiesced; it runs only once its requester is in
// the fence domain and the BIOS handoff is confirmed.

/// After VT-d init: a deferred controller may continue only if translation is
/// on and its own requester was moved into the fence domain.
pub const fn fence_verdict(vtd_enabled: bool, fenced: bool) -> Result<(), &'static str> {
    match (vtd_enabled, fenced) {
        (false, _) => Err("fence=vtd-off: translation did not enable"),
        (true, false) => Err("fence=failed: the requester is not in the fence domain"),
        (true, true) => Ok(()),
    }
}

/// After the fence, the BIOS handoff (trap E12). An RMRR scoped to the
/// controller is never mapped, so a controller with one runs only when the
/// BIOS has demonstrably let go: BIOS_OWNED clear and the SMI enables read
/// back 0. Without an RMRR an unconfirmed handoff keeps E1's behaviour (take
/// it anyway): nothing in the fence domain is owed to firmware.
pub const fn handoff_verdict(
    rmrr_scoped: bool,
    released: bool,
    smi_off: bool,
) -> Result<(), &'static str> {
    if rmrr_scoped && !(released && smi_off) {
        Err("rmrr=scoped handoff=unconfirmed: firmware may still use its reserved memory")
    } else {
        Ok(())
    }
}

/// PCI configuration space, as the deferred path sees it: the only access it
/// has before the fence (trap E11). The fake in the host KATs records every
/// call, so the order is checked there.
pub trait ConfigSpace {
    fn read16(&mut self, bus: u8, device: u8, function: u8, offset: u8) -> u16;
    fn write16(&mut self, bus: u8, device: u8, function: u8, offset: u8, value: u16);
    fn read32(&mut self, bus: u8, device: u8, function: u8, offset: u8) -> u32;
}

pub const PCI_VENDOR: u8 = 0x00;
pub const PCI_COMMAND: u8 = 0x04;
pub const PCI_CLASS_REV: u8 = 0x08;
pub const COMMAND_BUS_MASTER: u16 = 1 << 2;
/// Serial bus controller (0x0C), USB (0x03).
pub const CLASS_USB: u16 = 0x0c03;
pub const PROG_IF_UHCI: u8 = 0x00;
pub const PROG_IF_OHCI: u8 = 0x10;
pub const PROG_IF_EHCI: u8 = 0x20;

/// A companion controller of an EHCI (trap E13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Companion {
    Uhci,
    Ohci,
}

impl Companion {
    pub const fn name(self) -> &'static str {
        match self {
            Companion::Uhci => "uhci",
            Companion::Ohci => "ohci",
        }
    }
}

/// Whether the function at `(bus, device, function)` with class/revision word
/// `class_rev` (config 0x08) is a companion of the EHCI at
/// `(ehci_bus, ehci_device, ehci_function)`: another function of the same PCI
/// device, a USB controller with UHCI or OHCI's programming interface. The
/// EHCI itself, and an EHCI or xHCI function, never is.
pub const fn companion(
    ehci: (u8, u8, u8),
    candidate: (u8, u8, u8),
    class_rev: u32,
) -> Option<Companion> {
    if candidate.0 != ehci.0 || candidate.1 != ehci.1 || candidate.2 == ehci.2 {
        return None;
    }
    if (class_rev >> 16) as u16 != CLASS_USB {
        return None;
    }
    match (class_rev >> 8) as u8 {
        PROG_IF_UHCI => Some(Companion::Uhci),
        PROG_IF_OHCI => Some(Companion::Ohci),
        _ => None,
    }
}

/// Why the deferred path refused a controller before the fence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuiesceRefusal {
    /// The EHCI's bus mastering still read 1 after being cleared.
    EhciBmeStuck,
    /// A companion's bus mastering still read 1 (function number given).
    CompanionBmeStuck(u8),
}

/// Clear one function's Bus Master Enable and read it back. Returns whether it
/// now reads 0. Only COMMAND is touched (memory and I/O decode keep their
/// values).
pub fn clear_bus_master<C: ConfigSpace>(c: &mut C, f: (u8, u8, u8)) -> bool {
    let command = c.read16(f.0, f.1, f.2, PCI_COMMAND);
    c.write16(f.0, f.1, f.2, PCI_COMMAND, command & !COMMAND_BUS_MASTER);
    c.read16(f.0, f.1, f.2, PCI_COMMAND) & COMMAND_BUS_MASTER == 0
}

/// The deferred path's work before the fence (trap E11 rev 2), in this
/// order and through config space only:
/// 1. the EHCI's bus mastering cleared and read back (first, before
///    anything else);
/// 2. every other function of the same device read for a companion (E13),
///    and each companion's bus mastering cleared and read back.
///
/// Returns the companions quiesced, `(function, kind)`, up to 7.
pub fn quiesce_for_defer<C: ConfigSpace>(
    c: &mut C,
    ehci: (u8, u8, u8),
) -> Result<([(u8, Companion); 7], usize), QuiesceRefusal> {
    if !clear_bus_master(c, ehci) {
        return Err(QuiesceRefusal::EhciBmeStuck);
    }
    let mut found = [(0u8, Companion::Uhci); 7];
    let mut n = 0;
    let mut function = 0u8;
    while function < 8 {
        if function != ehci.2 {
            let f = (ehci.0, ehci.1, function);
            if c.read16(f.0, f.1, f.2, PCI_VENDOR) != 0xffff {
                let class_rev = c.read32(f.0, f.1, f.2, PCI_CLASS_REV);
                if let Some(kind) = companion(ehci, f, class_rev) {
                    if !clear_bus_master(c, f) {
                        return Err(QuiesceRefusal::CompanionBmeStuck(function));
                    }
                    if n < found.len() {
                        found[n] = (function, kind);
                        n += 1;
                    }
                }
            }
        }
        function += 1;
    }
    Ok((found, n))
}

/// The deferred path's whole pre-fence step for every controller found, in
/// order (relay 654 coverage note): each one through [`quiesce_for_defer`],
/// its outcome handed to `on` (which logs and records; no hardware access).
/// Generic over the config bus so the host KATs drive this exact loop
/// through the recording fake: the only hardware it can reach is `c`.
pub fn defer_all<C: ConfigSpace>(
    c: &mut C,
    ehcis: &[(u8, u8, u8)],
    mut on: impl FnMut((u8, u8, u8), Result<([(u8, Companion); 7], usize), QuiesceRefusal>),
) {
    for &bdf in ehcis {
        let outcome = quiesce_for_defer(c, bdf);
        on(bdf, outcome);
    }
}
