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
fn ehci_reaches_slower_children_through_the_tt() {
    assert_eq!(ehci_child_plan(ChildSpeed::High), ChildPlan::Direct);
    assert_eq!(
        ehci_child_plan(ChildSpeed::Full),
        ChildPlan::ThroughTt(ChildSpeed::Full)
    );
    assert_eq!(
        ehci_child_plan(ChildSpeed::Low),
        ChildPlan::ThroughTt(ChildSpeed::Low)
    );
    assert_eq!(ChildSpeed::Full.name(), "full-speed");
}

/// Relay 649 (A1): the port walk over a scripted hub. The fake models what the
/// requests do to each port, including a hub that acts on PORT_RESET and then
/// loses the status stage. The invariant checked at every enumeration: no
/// port other than the one being addressed is enabled and still unaddressed
/// (two devices would answer at address 0).
mod walk {
    use super::*;

    #[derive(Clone, Copy, Default)]
    struct Port {
        connected: bool,
        full_speed: bool,
        enabled: bool,
        addressed: bool,
        /// PORT_RESET is carried out, but the request reports an error (its
        /// status stage was lost).
        reset_lost_status: bool,
        /// PORT_RESET is refused without effect.
        reset_rejected: bool,
        /// The reset never leaves the port enabled.
        never_enables: bool,
        /// CLEAR_FEATURE(PORT_ENABLE) fails.
        disable_fails: bool,
        /// CLEAR_FEATURE(PORT_ENABLE) is accepted but the port stays enabled.
        disable_ignored: bool,
        /// Enumeration of the child fails (after the reset worked).
        enumeration_fails: bool,
    }

    #[derive(Debug, PartialEq, Eq, Clone, Copy)]
    enum Op {
        Status(u8),
        Reset(u8),
        Disable(u8),
        Enumerate(u8),
    }

    struct Hub {
        ports: Vec<Port>,
        now: u64,
        ops: Vec<Op>,
    }

    impl Hub {
        fn new(ports: Vec<Port>) -> Self {
            Hub {
                ports,
                now: 0,
                ops: Vec::new(),
            }
        }
        fn port(&mut self, p: u16) -> &mut Port {
            &mut self.ports[p as usize - 1]
        }
    }

    impl HubTransport for Hub {
        fn request(&mut self, req: Request, data: &mut [u8]) -> Result<(), &'static str> {
            let p = req.w_index;
            match (req.bm_request_type, req.b_request, req.w_value) {
                (RT_READ_CLASS_OTHER, REQ_GET_STATUS, 0) => {
                    self.ops.push(Op::Status(p as u8));
                    let port = *self.port(p);
                    let mut status = 0u16;
                    if port.connected {
                        status |= PS_CONNECTION | PS_POWER;
                        if !port.full_speed {
                            status |= PS_HIGH_SPEED;
                        }
                    }
                    if port.enabled {
                        status |= PS_ENABLE;
                    }
                    data[..2].copy_from_slice(&status.to_le_bytes());
                    data[2..4].copy_from_slice(&0u16.to_le_bytes());
                    Ok(())
                }
                (RT_WRITE_CLASS_OTHER, REQ_SET_FEATURE, FEAT_PORT_RESET) => {
                    self.ops.push(Op::Reset(p as u8));
                    let port = self.port(p);
                    if port.reset_rejected {
                        return Err("stall");
                    }
                    if port.connected && !port.never_enables {
                        port.enabled = true;
                        port.addressed = false;
                    }
                    if port.reset_lost_status {
                        Err("control transfer timed out")
                    } else {
                        Ok(())
                    }
                }
                (RT_WRITE_CLASS_OTHER, REQ_CLEAR_FEATURE, FEAT_PORT_ENABLE) => {
                    self.ops.push(Op::Disable(p as u8));
                    let port = self.port(p);
                    if port.disable_fails {
                        return Err("control transfer timed out");
                    }
                    if !port.disable_ignored {
                        port.enabled = false;
                    }
                    Ok(())
                }
                _ => Ok(()),
            }
        }
        fn delay_ms(&mut self, ms: u64) {
            self.now += ms;
        }
        fn now_ms(&mut self) -> u64 {
            self.now
        }
    }

    fn connected_hs() -> Port {
        Port {
            connected: true,
            ..Port::default()
        }
    }

    /// Run the walk; returns its result and every outcome.
    fn run(hub: &mut Hub) -> (Result<(), u8>, Vec<(u8, PortOutcome)>) {
        let mut outcomes = Vec::new();
        let n = hub.ports.len() as u8;
        let r = walk_ports(
            hub,
            n,
            |h, p, _| {
                h.ops.push(Op::Enumerate(p));
                // The invariant: nobody else waits at the default address.
                for (i, other) in h.ports.iter().enumerate() {
                    if i + 1 != p as usize {
                        assert!(
                            !other.enabled || other.addressed,
                            "port {} still at address 0 while port {p} is addressed",
                            i + 1
                        );
                    }
                }
                let port = &mut h.ports[p as usize - 1];
                if port.enumeration_fails {
                    return Err("descriptor read failed");
                }
                port.addressed = true;
                Ok(())
            },
            |p, o| outcomes.push((p, o)),
        );
        (r, outcomes)
    }

    #[test]
    fn a_reset_whose_status_was_lost_is_isolated_before_the_next_port() {
        // Jarvis's input: two high-speed children; port 1's hub does the
        // reset and enables the child, but the request's status stage is lost.
        let mut hub = Hub::new(vec![
            Port {
                reset_lost_status: true,
                ..connected_hs()
            },
            connected_hs(),
        ]);
        let (r, outcomes) = run(&mut hub);
        assert_eq!(r, Ok(()));
        assert_eq!(
            outcomes[0],
            (1, PortOutcome::ResetFailed { isolated: true })
        );
        assert_eq!(outcomes[1], (2, PortOutcome::Enumerated(ChildSpeed::High)));
        // Port 1 was disabled (and that confirmed) before port 2 was reset.
        let disable = hub.ops.iter().position(|o| *o == Op::Disable(1)).unwrap();
        let reset2 = hub.ops.iter().position(|o| *o == Op::Reset(2)).unwrap();
        assert!(disable < reset2);
        assert_eq!(hub.ops[disable + 1], Op::Status(1));
        assert!(!hub.ports[0].enabled);
    }

    #[test]
    fn an_unconfirmed_isolation_stops_the_walk() {
        // The same lost reset, and the disable can't be sent: port 2 is
        // never reset and nothing is enumerated.
        let mut hub = Hub::new(vec![
            Port {
                reset_lost_status: true,
                disable_fails: true,
                ..connected_hs()
            },
            connected_hs(),
        ]);
        let (r, outcomes) = run(&mut hub);
        assert_eq!(r, Err(1));
        assert_eq!(
            outcomes,
            vec![(1, PortOutcome::ResetFailed { isolated: false })]
        );
        assert!(!hub.ops.contains(&Op::Reset(2)));
        assert!(!hub.ops.iter().any(|o| matches!(o, Op::Enumerate(_))));
    }

    #[test]
    fn a_disable_the_hub_ignores_is_not_isolation() {
        // CLEAR_FEATURE(PORT_ENABLE) accepted, but GET_STATUS still shows the
        // port enabled: not isolated, so the walk stops.
        let mut hub = Hub::new(vec![
            Port {
                reset_lost_status: true,
                disable_ignored: true,
                ..connected_hs()
            },
            connected_hs(),
        ]);
        let (r, _) = run(&mut hub);
        assert_eq!(r, Err(1));
        assert!(!hub.ops.contains(&Op::Reset(2)));
    }

    #[test]
    fn a_failed_enumeration_is_isolated_or_stops_the_walk() {
        let mut hub = Hub::new(vec![
            Port {
                enumeration_fails: true,
                ..connected_hs()
            },
            connected_hs(),
        ]);
        let (r, outcomes) = run(&mut hub);
        assert_eq!(r, Ok(()));
        assert_eq!(
            outcomes[0],
            (1, PortOutcome::EnumerationFailed { isolated: true })
        );
        assert_eq!(outcomes[1], (2, PortOutcome::Enumerated(ChildSpeed::High)));

        let mut hub = Hub::new(vec![
            Port {
                enumeration_fails: true,
                disable_fails: true,
                ..connected_hs()
            },
            connected_hs(),
        ]);
        assert_eq!(run(&mut hub).0, Err(1));
        assert!(!hub.ops.contains(&Op::Reset(2)));
    }

    #[test]
    fn slower_children_are_enumerated_and_dead_resets_isolated() {
        // E3: a full-speed child goes through the TT, so it is enumerated
        // like any other. A reset that never enables is isolated, and the
        // high-speed child on port 3 is enumerated.
        let mut hub = Hub::new(vec![
            Port {
                full_speed: true,
                ..connected_hs()
            },
            Port {
                never_enables: true,
                ..connected_hs()
            },
            connected_hs(),
        ]);
        let (r, outcomes) = run(&mut hub);
        assert_eq!(r, Ok(()));
        assert_eq!(outcomes[0], (1, PortOutcome::Enumerated(ChildSpeed::Full)));
        assert!(matches!(
            outcomes[1],
            (2, PortOutcome::NotEnabled { isolated: true, .. })
        ));
        assert_eq!(outcomes[2], (3, PortOutcome::Enumerated(ChildSpeed::High)));
        // The dead reset waited out the bound, no longer.
        assert!(hub.now >= PORT_RESET_TIMEOUT_MS);
    }

    #[test]
    fn a_rejected_reset_with_no_effect_still_confirms_isolation() {
        // A stalled PORT_RESET left the port as it was (disabled): the
        // disable and the status read confirm that, and the walk goes on.
        let mut hub = Hub::new(vec![
            Port {
                reset_rejected: true,
                ..connected_hs()
            },
            connected_hs(),
        ]);
        let (r, outcomes) = run(&mut hub);
        assert_eq!(r, Ok(()));
        assert_eq!(
            outcomes[0],
            (1, PortOutcome::ResetFailed { isolated: true })
        );
    }
}

/// Relay 649 B1: CLEAR_TT_BUFFER after an interrupted split transaction.
/// Values from USB 2.0 §11.24.2.3 (table 11-18), cross-checked against Linux
/// `drivers/usb/core/hub.c` (master d14d00a5fea1, read for the bit layout):
/// endpoint 3:0, device address 10:4, type 12:11, direction 15.
mod tt_clear {
    use super::*;

    #[test]
    fn the_request_bytes() {
        // Bulk IN EP1 of device 7: 0x1 | 7 << 4 (0x70) | 2 << 11 (0x1000) |
        // 1 << 15 (0x8000) = 0x9071.
        assert_eq!(tt_buffer_value(7, 1, TT_EP_BULK, true), 0x9071);
        // Bulk OUT EP2 of device 7: 0x2 | 0x70 | 0x1000 = 0x1072.
        assert_eq!(tt_buffer_value(7, 2, TT_EP_BULK, false), 0x1072);
        // Control EP0 of device 0x7f, IN: 0x7f << 4 = 0x7f0 | 0x8000 = 0x87f0.
        assert_eq!(tt_buffer_value(0x7f, 0, TT_EP_CONTROL, true), 0x87f0);
        // Out-of-range fields are masked, never spill into a neighbour.
        assert_eq!(tt_buffer_value(0xff, 0x1f, 0x7, false), 0x1fff);
        // UT_WRITE_CLASS_OTHER 0x23, UR_CLEAR_TT_BUFFER 0x08, wIndex 1 (a
        // single TT), no data.
        let r = clear_tt_buffer(0x9071);
        assert_eq!(
            (
                r.bm_request_type,
                r.b_request,
                r.w_value,
                r.w_index,
                r.w_length
            ),
            (0x23, 0x08, 0x9071, 1, 0)
        );
    }

    struct Fake {
        accept: bool,
        sent: Vec<Request>,
    }

    impl HubTransport for Fake {
        fn request(&mut self, req: Request, _: &mut [u8]) -> Result<(), &'static str> {
            self.sent.push(req);
            if self.accept { Ok(()) } else { Err("stall") }
        }
        fn delay_ms(&mut self, _: u64) {}
        fn now_ms(&mut self) -> u64 {
            0
        }
    }

    #[test]
    fn a_control_transfer_clears_both_directions() {
        // Relay 656 input: FS device 7 behind single-TT hub 1,
        // SET_CONFIGURATION(1) (no data stage; setup OUT, status IN). The
        // old code sent only 0x0070 (OUT). Both: 0x0070 and 0x8070 (IN).
        let (v, n) = tt_clear_values(7, 0, true, false);
        assert_eq!(&v[..n], &[0x0070, 0x8070]);
        // The setup direction doesn't matter for control: same pair.
        let (v2, n2) = tt_clear_values(7, 0, true, true);
        assert_eq!(&v2[..n2], &v[..n]);
        // Bulk: its one direction (IN EP1 of device 7: 0x9071).
        let (v, n) = tt_clear_values(7, 1, false, true);
        assert_eq!(&v[..n], &[0x9071]);
    }

    /// A hub that accepts only the clears listed.
    struct Picky {
        accepts: Vec<u16>,
        sent: Vec<u16>,
    }

    impl HubTransport for Picky {
        fn request(&mut self, req: Request, _: &mut [u8]) -> Result<(), &'static str> {
            self.sent.push(req.w_value);
            if self.accepts.contains(&req.w_value) {
                Ok(())
            } else {
                Err("stall")
            }
        }
        fn delay_ms(&mut self, _: u64) {}
        fn now_ms(&mut self) -> u64 {
            0
        }
    }

    #[test]
    fn both_control_clears_must_succeed() {
        let (v, n) = tt_clear_values(7, 0, true, false);
        let mut both = Picky {
            accepts: vec![0x0070, 0x8070],
            sent: Vec::new(),
        };
        assert!(clear_tt_all(&mut both, &v[..n]));
        // Only the OUT one accepted: not cleared, so the TT gets blocked.
        // Both are still sent.
        let mut out_only = Picky {
            accepts: vec![0x0070],
            sent: Vec::new(),
        };
        assert!(!clear_tt_all(&mut out_only, &v[..n]));
        assert_eq!(out_only.sent, vec![0x0070, 0x8070]);
    }

    #[test]
    fn clear_tt_reports_whether_the_hub_accepted() {
        let mut ok = Fake {
            accept: true,
            sent: Vec::new(),
        };
        assert!(clear_tt(&mut ok, 0x9071));
        assert_eq!(ok.sent, vec![clear_tt_buffer(0x9071)]);
        let mut refused = Fake {
            accept: false,
            sent: Vec::new(),
        };
        assert!(!clear_tt(&mut refused, 0x9071));
        assert_eq!(refused.sent.len(), 1);
    }
}
