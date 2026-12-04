// SPDX-License-Identifier: MPL-2.0
//! The USB 2.0 hub class, as pure logic (OT-123 E2; design in
//! `docs/THINK-2026-12-04-ehci-80e3.md`). Shared by the xHCI and EHCI hub
//! drivers: the class requests, the hub descriptor, the port status words and
//! the decisions taken on them. No I/O; host-tested in `tools/ehci-logic-tests`.
//!
//! Values: USB 2.0 §11.23.2.1 (hub descriptor), §11.24.2 (class requests) and
//! §11.24.2.7 (port status), as two BSD-2-Clause headers spell them, fetched
//! raw: NetBSD `sys/dev/usb/usb.h` (trunk `9bb4f1d9e9dc`) and FreeBSD
//! `sys/dev/usb/usb.h` (main `fa195426bdfa`). Both agree on every value here.

/// bmRequestType: class request to the hub itself, device to host (0xA0).
pub const RT_READ_CLASS_DEVICE: u8 = 0xA0;
/// bmRequestType: class request to a hub port ("other"), device to host (0xA3).
pub const RT_READ_CLASS_OTHER: u8 = 0xA3;
/// bmRequestType: class request to a hub port, host to device (0x23).
pub const RT_WRITE_CLASS_OTHER: u8 = 0x23;

/// bRequest values (USB 2.0 table 9-4, used by the hub class too).
pub const REQ_GET_STATUS: u8 = 0x00;
pub const REQ_CLEAR_FEATURE: u8 = 0x01;
pub const REQ_SET_FEATURE: u8 = 0x03;
pub const REQ_GET_DESCRIPTOR: u8 = 0x06;

/// Descriptor type of the hub descriptor.
pub const DESC_HUB: u8 = 0x29;
/// Bytes of the hub descriptor we read: through `PortPowerCtrlMask[0]`, enough
/// for hubs of up to 7 ports (USB_HUB_DESCRIPTOR_SIZE in both headers).
pub const HUB_DESCRIPTOR_LEN: u16 = 9;
/// USB device class: hub.
pub const CLASS_HUB: u8 = 0x09;

/// Port feature selectors (USB 2.0 table 11-17).
pub const FEAT_PORT_ENABLE: u16 = 1;
pub const FEAT_PORT_RESET: u16 = 4;
pub const FEAT_PORT_POWER: u16 = 8;
pub const FEAT_C_PORT_CONNECTION: u16 = 16;
pub const FEAT_C_PORT_RESET: u16 = 20;

/// wPortStatus bits (USB 2.0 table 11-21).
pub const PS_CONNECTION: u16 = 0x0001;
pub const PS_ENABLE: u16 = 0x0002;
pub const PS_OVER_CURRENT: u16 = 0x0008;
pub const PS_RESET: u16 = 0x0010;
pub const PS_POWER: u16 = 0x0100;
pub const PS_LOW_SPEED: u16 = 0x0200;
pub const PS_HIGH_SPEED: u16 = 0x0400;
/// wPortChange bits (USB 2.0 table 11-22).
pub const PC_CONNECTION: u16 = 0x0001;
pub const PC_RESET: u16 = 0x0010;

/// We drive at most 15 downstream ports per hub (the xHCI route string's
/// 4-bit port field; every USB 2.0 hub we know of has fewer).
pub const MAX_PORTS: u8 = 15;
/// USB allows five tiers of hubs below the root (USB 2.0 §4.1.1).
pub const MAX_HUB_DEPTH: u8 = 5;
/// The power-on margin added to the hub's own bPwrOn2PwrGood (ms): some hubs
/// under-report it.
pub const POWER_GOOD_MARGIN_MS: u64 = 100;
/// The longest a port reset may take before we give up on it (ms). The hub
/// drives reset for 10–20 ms (USB 2.0 §11.5.1.5, TDRSTR); this is the bound.
pub const PORT_RESET_TIMEOUT_MS: u64 = 500;
/// Reset recovery after the port is enabled (USB 2.0 §7.1.7.5, TRSTRCY).
pub const RESET_RECOVERY_MS: u64 = 10;

/// One class request: the SETUP fields, plus the data length.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub bm_request_type: u8,
    pub b_request: u8,
    pub w_value: u16,
    pub w_index: u16,
    pub w_length: u16,
}

/// GET_DESCRIPTOR(HUB): bmRequestType 0xA0, wValue = type 0x29 in the high byte.
pub fn get_hub_descriptor() -> Request {
    Request {
        bm_request_type: RT_READ_CLASS_DEVICE,
        b_request: REQ_GET_DESCRIPTOR,
        w_value: u16::from(DESC_HUB) << 8,
        w_index: 0,
        w_length: HUB_DESCRIPTOR_LEN,
    }
}

/// SET_FEATURE(feature) on downstream `port` (1-based).
pub fn set_port_feature(port: u8, feature: u16) -> Request {
    Request {
        bm_request_type: RT_WRITE_CLASS_OTHER,
        b_request: REQ_SET_FEATURE,
        w_value: feature,
        w_index: u16::from(port),
        w_length: 0,
    }
}

/// CLEAR_FEATURE(feature) on downstream `port` (1-based).
pub fn clear_port_feature(port: u8, feature: u16) -> Request {
    Request {
        bm_request_type: RT_WRITE_CLASS_OTHER,
        b_request: REQ_CLEAR_FEATURE,
        w_value: feature,
        w_index: u16::from(port),
        w_length: 0,
    }
}

/// GET_STATUS on downstream `port`: four bytes, wPortStatus then wPortChange.
pub fn get_port_status(port: u8) -> Request {
    Request {
        bm_request_type: RT_READ_CLASS_OTHER,
        b_request: REQ_GET_STATUS,
        w_value: 0,
        w_index: u16::from(port),
        w_length: 4,
    }
}

/// The parts of the hub descriptor we act on.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct HubDescriptor {
    /// Downstream ports we drive: bNbrPorts, capped at [`MAX_PORTS`].
    pub ports: u8,
    /// bNbrPorts as the hub reported it.
    pub ports_reported: u8,
    /// wHubCharacteristics.
    pub characteristics: u16,
    /// bPwrOn2PwrGood, in 2 ms units.
    pub power_on_2ms: u8,
}

impl HubDescriptor {
    /// Parse the first bytes of a hub descriptor. Refuses a wrong type or a
    /// descriptor too short to hold bPwrOn2PwrGood (7 bytes).
    pub fn parse(raw: &[u8]) -> Result<Self, &'static str> {
        if raw.len() < 7 || raw[0] < 7 {
            return Err("hub descriptor too short");
        }
        if raw[1] != DESC_HUB {
            return Err("not a hub descriptor");
        }
        Ok(HubDescriptor {
            ports: raw[2].min(MAX_PORTS),
            ports_reported: raw[2],
            characteristics: u16::from_le_bytes([raw[3], raw[4]]),
            power_on_2ms: raw[5],
        })
    }

    /// How long to wait after powering the ports before reading them (ms):
    /// bPwrOn2PwrGood × 2, plus [`POWER_GOOD_MARGIN_MS`].
    pub fn power_good_ms(&self) -> u64 {
        u64::from(self.power_on_2ms) * 2 + POWER_GOOD_MARGIN_MS
    }

    /// TT think time in full-speed bit times (wHubCharacteristics bits 6:5):
    /// 8, 16, 24 or 32. E3 needs it; E2 only logs it.
    pub fn tt_think_bits(&self) -> u8 {
        (((self.characteristics >> 5) & 0x3) as u8 + 1) * 8
    }
}

/// The speed a hub reports for the device on one of its ports.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ChildSpeed {
    Low,
    Full,
    High,
}

impl ChildSpeed {
    pub fn name(self) -> &'static str {
        match self {
            ChildSpeed::Low => "low-speed",
            ChildSpeed::Full => "full-speed",
            ChildSpeed::High => "high-speed",
        }
    }
}

/// One GET_STATUS reply, decoded.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PortStatus {
    pub status: u16,
    pub change: u16,
}

impl PortStatus {
    pub fn from_bytes(raw: [u8; 4]) -> Self {
        PortStatus {
            status: u16::from_le_bytes([raw[0], raw[1]]),
            change: u16::from_le_bytes([raw[2], raw[3]]),
        }
    }

    pub fn connected(self) -> bool {
        self.status & PS_CONNECTION != 0
    }

    pub fn enabled(self) -> bool {
        self.status & PS_ENABLE != 0
    }

    pub fn over_current(self) -> bool {
        self.status & PS_OVER_CURRENT != 0
    }

    pub fn powered(self) -> bool {
        self.status & PS_POWER != 0
    }

    /// The attached device's speed (meaningful while the port is enabled):
    /// LOW_SPEED wins, then HIGH_SPEED, else full speed (USB 2.0 table 11-21).
    pub fn speed(self) -> ChildSpeed {
        if self.status & PS_LOW_SPEED != 0 {
            ChildSpeed::Low
        } else if self.status & PS_HIGH_SPEED != 0 {
            ChildSpeed::High
        } else {
            ChildSpeed::Full
        }
    }

    /// The reset we drove has finished and left the device usable: still
    /// connected, RESET no longer set, and the port enabled. `Some(speed)`
    /// then; `None` while the reset runs or if it failed.
    pub fn reset_done(self) -> Option<ChildSpeed> {
        if self.connected() && self.status & PS_RESET == 0 && self.enabled() {
            Some(self.speed())
        } else {
            None
        }
    }
}

/// What a hub driver does with a reset port's device.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ChildPlan {
    /// Address and describe it.
    Enumerate(ChildSpeed),
    /// A full- or low-speed device behind a high-speed hub on EHCI: it needs
    /// split transactions through the hub's TT (slice E3). Named, not driven.
    NeedsSplit(ChildSpeed),
}

/// The EHCI rule for a child of a high-speed hub: a high-speed child is driven
/// directly; anything slower goes through the TT, which is E3.
pub fn ehci_child_plan(speed: ChildSpeed) -> ChildPlan {
    match speed {
        ChildSpeed::High => ChildPlan::Enumerate(speed),
        other => ChildPlan::NeedsSplit(other),
    }
}
