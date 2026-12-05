// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/drivers/usb/hub_logic.rs` (OT-123 E2).
//!
//! Every expected value is laid out by hand from the USB 2.0 hub-class tables
//! as two BSD-2-Clause headers spell them, fetched raw: NetBSD
//! `sys/dev/usb/usb.h` (trunk `9bb4f1d9e9dc`) and FreeBSD `sys/dev/usb/usb.h`
//! (main `fa195426bdfa`). The arithmetic is written next to each value.

use super::hub_logic::*;

#[test]
fn class_requests_match_the_setup_bytes() {
    // GET_DESCRIPTOR(HUB): UT_READ 0x80 | UT_CLASS 0x20 | UT_DEVICE 0x00 = 0xA0;
    // UR_GET_DESCRIPTOR 0x06; wValue = UDESC_HUB 0x29 << 8 = 0x2900; length 9.
    let d = get_hub_descriptor();
    assert_eq!(
        (
            d.bm_request_type,
            d.b_request,
            d.w_value,
            d.w_index,
            d.w_length
        ),
        (0xA0, 0x06, 0x2900, 0, 9)
    );
    // SET_FEATURE(PORT_POWER) on port 3: UT_WRITE 0x00 | UT_CLASS 0x20 |
    // UT_OTHER 0x03 = 0x23; UR_SET_FEATURE 0x03; UHF_PORT_POWER 8; wIndex 3.
    let p = set_port_feature(3, FEAT_PORT_POWER);
    assert_eq!(
        (
            p.bm_request_type,
            p.b_request,
            p.w_value,
            p.w_index,
            p.w_length
        ),
        (0x23, 0x03, 8, 3, 0)
    );
    // SET_FEATURE(PORT_RESET) on port 1: UHF_PORT_RESET 4.
    let r = set_port_feature(1, FEAT_PORT_RESET);
    assert_eq!(
        (r.bm_request_type, r.b_request, r.w_value, r.w_index),
        (0x23, 0x03, 4, 1)
    );
    // CLEAR_FEATURE(C_PORT_RESET) on port 4: UR_CLEAR_FEATURE 0x01; UHF_C_PORT_RESET 20.
    let c = clear_port_feature(4, FEAT_C_PORT_RESET);
    assert_eq!(
        (c.bm_request_type, c.b_request, c.w_value, c.w_index),
        (0x23, 0x01, 20, 4)
    );
    // CLEAR_FEATURE(PORT_ENABLE): UHF_PORT_ENABLE 1; C_PORT_CONNECTION is 16.
    assert_eq!(clear_port_feature(2, FEAT_PORT_ENABLE).w_value, 1);
    assert_eq!(FEAT_C_PORT_CONNECTION, 16);
    // GET_STATUS on port 2: UT_READ 0x80 | 0x20 | 0x03 = 0xA3; UR_GET_STATUS 0; 4 bytes.
    let s = get_port_status(2);
    assert_eq!(
        (
            s.bm_request_type,
            s.b_request,
            s.w_value,
            s.w_index,
            s.w_length
        ),
        (0xA3, 0x00, 0, 2, 4)
    );
}

#[test]
fn hub_descriptor_of_a_four_port_rate_matching_hub() {
    // A hand-laid 9-byte hub descriptor, the shape of the 80E3's 0438:7900:
    // bDescLength 9, type 0x29, 4 ports,
    // wHubCharacteristics 0x00a9 = individual power (bit 0 = 1, UHD_PWR_INDIVIDUAL)
    //   | individual over-current (0x0008, UHD_OC_INDIVIDUAL)
    //   | TT think 0x0020 (UHD_TT_THINK_16) | port indicators 0x0080,
    // bPwrOn2PwrGood 50 (100 ms), bHubContrCurrent 0, DeviceRemovable 0,
    // PortPowerCtrlMask 0xff.
    let raw = [9u8, 0x29, 4, 0xa9, 0x00, 50, 0, 0x00, 0xff];
    let d = HubDescriptor::parse(&raw).unwrap();
    assert_eq!(d.ports, 4);
    assert_eq!(d.ports_reported, 4);
    assert_eq!(d.characteristics, 0x00a9);
    assert_eq!(d.power_on_2ms, 50);
    // 50 × 2 ms = 100 ms, plus the 100 ms margin.
    assert_eq!(d.power_good_ms(), 200);
    // (0x00a9 >> 5) & 3 = 1 → (1 + 1) × 8 = 16 FS bit times (UHD_TT_THINK_16).
    assert_eq!(d.tt_think_bits(), 16);
}

#[test]
fn hub_descriptor_caps_and_refusals() {
    // 0x60 in wHubCharacteristics is UHD_TT_THINK_32; 0 in bits 6:5 is 8.
    let mut raw = [9u8, 0x29, 200, 0x60, 0x00, 0, 0, 0, 0xff];
    let d = HubDescriptor::parse(&raw).unwrap();
    assert_eq!((d.ports, d.ports_reported), (15, 200));
    assert_eq!(d.tt_think_bits(), 32);
    assert_eq!(d.power_good_ms(), 100);
    raw[3] = 0;
    assert_eq!(HubDescriptor::parse(&raw).unwrap().tt_think_bits(), 8);
    // A device descriptor (type 1) is refused; so is a 6-byte reply.
    assert_eq!(
        HubDescriptor::parse(&[18u8, 0x01, 4, 0, 0, 0, 0, 0, 0]),
        Err("not a hub descriptor")
    );
    assert_eq!(
        HubDescriptor::parse(&[9u8, 0x29, 4, 0, 0, 0]),
        Err("hub descriptor too short")
    );
    assert_eq!(
        HubDescriptor::parse(&[6u8, 0x29, 4, 0, 0, 0, 0]),
        Err("hub descriptor too short")
    );
}

#[test]
fn port_status_words_decode() {
    // wPortStatus 0x0503 = POWER 0x0100 | HIGH_SPEED 0x0400 | ENABLED 0x0002 |
    // CONNECT 0x0001; wPortChange 0x0011 = C_CONNECT 0x0001 | C_PORT_RESET 0x0010.
    let s = PortStatus::from_bytes([0x03, 0x05, 0x11, 0x00]);
    assert_eq!((s.status, s.change), (0x0503, 0x0011));
    assert!(s.connected() && s.enabled() && s.powered() && !s.over_current());
    assert_eq!(s.speed(), ChildSpeed::High);
    assert_eq!(s.reset_done(), Some(ChildSpeed::High));
    assert_eq!(s.change & PC_RESET, PC_RESET);
    assert_eq!(s.change & PC_CONNECTION, PC_CONNECTION);

    // 0x0303 = POWER | LOW_SPEED 0x0200 | ENABLED | CONNECT.
    assert_eq!(
        PortStatus::from_bytes([0x03, 0x03, 0, 0]).reset_done(),
        Some(ChildSpeed::Low)
    );
    // 0x0103 = POWER | ENABLED | CONNECT, no speed bit: full speed.
    assert_eq!(
        PortStatus::from_bytes([0x03, 0x01, 0, 0]).reset_done(),
        Some(ChildSpeed::Full)
    );
    // LOW_SPEED and HIGH_SPEED both set (0x0703): low wins, as table 11-21 reads.
    assert_eq!(
        PortStatus::from_bytes([0x03, 0x07, 0, 0]).speed(),
        ChildSpeed::Low
    );
}

#[test]
fn reset_is_done_only_when_connected_enabled_and_out_of_reset() {
    // 0x0111 = POWER | RESET 0x0010 | CONNECT: reset still running.
    assert_eq!(
        PortStatus::from_bytes([0x11, 0x01, 0, 0]).reset_done(),
        None
    );
    // 0x0101 = POWER | CONNECT, not enabled: the reset failed to enable it.
    assert_eq!(
        PortStatus::from_bytes([0x01, 0x01, 0, 0]).reset_done(),
        None
    );
    // 0x0502 = POWER | HIGH | ENABLED, not connected: the device left.
    assert_eq!(
        PortStatus::from_bytes([0x02, 0x05, 0, 0]).reset_done(),
        None
    );
    // 0x0109 = POWER | OVER_CURRENT 0x0008 | CONNECT.
    let oc = PortStatus::from_bytes([0x09, 0x01, 0, 0]);
    assert!(oc.over_current() && oc.reset_done().is_none());
    // An unpowered empty port.
    let off = PortStatus::from_bytes([0, 0, 0, 0]);
    assert!(!off.powered() && !off.connected());
}

#[test]
fn ehci_drives_only_high_speed_children_directly() {
    assert_eq!(
        ehci_child_plan(ChildSpeed::High),
        ChildPlan::Enumerate(ChildSpeed::High)
    );
    assert_eq!(
        ehci_child_plan(ChildSpeed::Full),
        ChildPlan::NeedsSplit(ChildSpeed::Full)
    );
    assert_eq!(
        ehci_child_plan(ChildSpeed::Low),
        ChildPlan::NeedsSplit(ChildSpeed::Low)
    );
    assert_eq!(ChildSpeed::Full.name(), "full-speed");
}
