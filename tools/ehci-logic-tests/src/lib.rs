// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/drivers/usb/ehci_logic.rs` (OT-123 E1) and,
//! in `hub_tests`, for the shared hub class `hub_logic.rs` (E2).
//!
//! The real module is mounted through `#[path]`, so these tests exercise the
//! exact code the kernel runs. Every expected word is laid out by hand from
//! the register and structure tables in two BSD-2-Clause headers, fetched raw
//! (NetBSD `sys/dev/usb/ehcireg.h`, trunk `9bb4f1d9e9dc`; FreeBSD
//! `sys/dev/usb/controller/ehcireg.h` and `ehci.h`, main `b82b4c2fab47`),
//! not computed from the code under test. The bit arithmetic is written out
//! next to each value.

#![allow(dead_code)]

#[path = "../../../kernel/src/drivers/usb/ehci_logic.rs"]
mod ehci_logic;

#[path = "../../../kernel/src/drivers/usb/hub_logic.rs"]
mod hub_logic;

#[cfg(test)]
mod hub_tests;

#[cfg(test)]
mod tests {
    use super::ehci_logic::*;

    #[test]
    fn register_offsets_and_bits() {
        assert_eq!(
            [OP_USBCMD, OP_USBSTS, OP_USBINTR, OP_FRINDEX],
            [0x00, 0x04, 0x08, 0x0c]
        );
        assert_eq!(
            [
                OP_CTRLDSSEGMENT,
                OP_PERIODICLISTBASE,
                OP_ASYNCLISTADDR,
                OP_CONFIGFLAG
            ],
            [0x10, 0x14, 0x18, 0x40]
        );
        // Ports are 1-based: port 1 right after CONFIGFLAG.
        assert_eq!(op_portsc(1), 0x44);
        assert_eq!(op_portsc(4), 0x50);
        assert_eq!(
            [CMD_RS, CMD_HCRESET, CMD_PSE, CMD_ASE, CMD_IAAD],
            [0x1, 0x2, 0x10, 0x20, 0x40]
        );
        assert_eq!(CMD_ITC_8, 0x0008_0000);
        assert_eq!([STS_HCH, STS_PSS, STS_ASS], [0x1000, 0x4000, 0x8000]);
        // INT | ERRINT | PCD | HSE | IAA = 0x01 | 0x02 | 0x04 | 0x10 | 0x20.
        assert_eq!(INTR_ENABLE, 0x37);
        assert_eq!(
            [PS_CS, PS_CSC, PS_PE, PS_PEC, PS_OCC],
            [0x1, 0x2, 0x4, 0x8, 0x20]
        );
        assert_eq!([PS_PR, PS_PP, PS_PO], [0x100, 0x1000, 0x2000]);
        assert_eq!(
            [LEGSUP_BIOS_OWNED, LEGSUP_OS_OWNED],
            [0x0001_0000, 0x0100_0000]
        );
    }

    #[test]
    fn capability_params() {
        // 0x14: N_PORTS = 4, PPC (bit 4) set, N_CC (15:12) = 0.
        assert_eq!(
            hcs_params(0x0000_0014),
            HcsParams {
                ports: 4,
                port_power_control: true,
                companions: 0
            }
        );
        // 0x0010_3206: N_PORTS = 6, bit 4 clear, N_CC = 3.
        assert_eq!(
            hcs_params(0x0010_3206),
            HcsParams {
                ports: 6,
                port_power_control: false,
                companions: 3
            }
        );
        // 0xA006: bit 0 clear, EECP (15:8) = 0xA0.
        assert_eq!(
            hcc_params(0x0000_A006),
            HccParams {
                addr64: false,
                eecp: 0xa0
            }
        );
        assert_eq!(
            hcc_params(0x0000_6871),
            HccParams {
                addr64: true,
                eecp: 0x68
            }
        );
    }

    #[test]
    fn portsc_writes_never_clear_a_change_by_accident() {
        // Read 0x100B = PP 0x1000 | PEC 0x8 | CSC 0x2 | CS 0x1.
        // Set PR, clear PE, ack nothing: change bits written as 0.
        // 0x100B & !0x2A = 0x1001; | 0x100 = 0x1101; & !0x4 = 0x1101.
        assert_eq!(portsc_write(0x100B, PS_PR, PS_PE, 0), 0x1101);
        // Ack only CSC: 0x1001 | 0x2 = 0x1003 (PEC stays pending).
        assert_eq!(portsc_write(0x100B, 0, 0, PS_CSC), 0x1003);
        // An ack outside the change bits is ignored.
        assert_eq!(portsc_write(0x1001, 0, 0, PS_PE), 0x1001);
    }

    #[test]
    fn port_states() {
        assert_eq!(port_state(0x0000_1000), PortState::Empty);
        // CS, line state 00 (SE0): connected, not reset yet.
        assert_eq!(port_state(0x0000_1001), PortState::Connected);
        // CS, line state 01 (K): low speed, which EHCI can't drive.
        assert_eq!(port_state(0x0000_1401), PortState::LowSpeed);
        // CS | PE: a high-speed device after reset.
        assert_eq!(port_state(0x0000_1005), PortState::Enabled);
    }

    /// Trap E1: no frame-list entry may be a bare terminate.
    #[test]
    fn every_frame_list_entry_points_at_the_dummy_qh() {
        assert_eq!(link_qh(0x1234_5680), 0x1234_5682);
        let mut list = [0u32; FRAME_LIST_ENTRIES];
        fill_frame_list(&mut list, 0x0010_0040);
        assert!(list.iter().all(|&e| e == 0x0010_0042));
        assert!(list.iter().all(|&e| e & LINK_TERMINATE == 0));
        assert_eq!(list.len(), 1024);
    }

    #[test]
    fn qtd_tokens() {
        // SETUP, 8 bytes, toggle 0, no IOC:
        // 8 << 16 = 0x0008_0000 | CERR 3 << 10 = 0xC00 | PID 2 << 8 = 0x200
        // | active 0x80 = 0x0008_0E80.
        assert_eq!(qtd_token(Pid::Setup, 8, false, false), 0x0008_0E80);
        // IN, 512 bytes, toggle 1, IOC:
        // 0x8000_0000 | 0x0200_0000 | 0x8000 | 0xC00 | 0x100 | 0x80.
        assert_eq!(qtd_token(Pid::In, 512, true, true), 0x8200_8D80);
        // OUT, 0 bytes (a status stage), toggle 1, IOC: 0x8000_8C80.
        assert_eq!(qtd_token(Pid::Out, 0, true, true), 0x8000_8C80);
        assert_eq!(qtd_residue(0x0100_0D00), 0x100);
    }

    #[test]
    fn qtd_completions_in_the_neutral_numbering() {
        // Still active.
        assert_eq!(qtd_completion(0x0008_0E80, 8), None);
        // Retired, residue 0: success (1).
        assert_eq!(qtd_completion(0x0000_0D00, 512), Some(1));
        // Retired, 256 of 512 left: short packet (13).
        assert_eq!(qtd_completion(0x0100_0D00, 512), Some(13));
        // A zero-length transfer is never short.
        assert_eq!(qtd_completion(0x0000_0D00, 0), Some(1));
        // Halted with no error bit: STALL (6).
        assert_eq!(qtd_completion(0x0000_0D40, 64), Some(6));
        // Halted + babble 0x10: 3. Halted + buffer error 0x20: 2.
        assert_eq!(qtd_completion(0x0000_0D50, 64), Some(3));
        assert_eq!(qtd_completion(0x0000_0D60, 64), Some(2));
        // Halted + transaction error 0x08, error counter run down to 0: 4.
        assert_eq!(qtd_completion(0x0000_0148, 64), Some(4));
    }

    #[test]
    fn qh_endpoint_characteristics() {
        // High-speed bulk: address 5, endpoint 2, DTC, MPS 512, NAK reload 4.
        // 5 | 2 << 8 = 0x200 | 2 << 12 = 0x2000 | DTC 0x4000
        // | 512 << 16 = 0x0200_0000 | 4 << 28 = 0x4000_0000 = 0x4200_6205.
        let bulk = EndpointChars {
            address: 5,
            endpoint: 2,
            speed: Eps::High,
            toggle_from_qtd: true,
            head_of_list: false,
            max_packet: 512,
            nak_reload: 4,
        };
        assert_eq!(qh_chars(bulk), 0x4200_6205);
        // High-speed EP0 at address 0, head of the async list, MPS 64:
        // 0x2000 | 0x4000 | 0x8000 | 64 << 16 = 0x0040_0000 | 0x4000_0000.
        // No control bit: it is set only for non-high-speed control.
        let ep0 = EndpointChars {
            address: 0,
            endpoint: 0,
            speed: Eps::High,
            toggle_from_qtd: true,
            head_of_list: true,
            max_packet: 64,
            nak_reload: 4,
        };
        assert_eq!(qh_chars(ep0), 0x4040_E000);
        // Full-speed EP0 at address 3, MPS 8, no NAK reload (E3 shape):
        // 3 | 0 << 12 | 0x4000 | 8 << 16 = 0x0008_0000 | control 1 << 27.
        let fs = EndpointChars {
            address: 3,
            endpoint: 0,
            speed: Eps::Full,
            toggle_from_qtd: true,
            head_of_list: false,
            max_packet: 8,
            nak_reload: 0,
        };
        assert_eq!(qh_chars(fs), 0x0808_4003);
    }

    #[test]
    fn qh_endpoint_capabilities() {
        // High-speed interrupt, microframe 0, no hub: S-mask 1, mult 1 << 30.
        assert_eq!(qh_caps(HS_INTERRUPT_SMASK, 0, 0, 0), 0x4000_0001);
        // Split shape (E3): S-mask 0x01, C-mask 0x1C, hub 2, port 1:
        // 1 | 0x1C << 8 | 2 << 16 = 0x2_0000 | 1 << 23 = 0x80_0000 | 1 << 30.
        assert_eq!(qh_caps(0x01, 0x1c, 2, 1), 0x4082_1C01);
    }

    #[test]
    fn split_targets_name_their_tt() {
        // E3: a low-speed mouse on port 4 of the hub at address 1.
        let ls = Target {
            speed: Eps::Low,
            hub_addr: 1,
            hub_port: 4,
        };
        assert!(ls.split() && !Target::HIGH.split());
        // Interrupt: S-mask 0x01 | C-mask 0x1C << 8 = 0x1C00 | hub 1 << 16 =
        // 0x1_0000 | port 4 << 23 = 0x200_0000 | mult 1 << 30 = 0x4201_1C01.
        assert_eq!(ls.endpoint_caps(true), 0x4201_1C01);
        // Async (control/bulk): masks 0, the hub and port kept: 0x4201_0000.
        assert_eq!(ls.endpoint_caps(false), 0x4201_0000);
        // High speed: no hub fields; interrupt in microframe 0 only.
        assert_eq!(Target::HIGH.endpoint_caps(true), 0x4000_0001);
        assert_eq!(Target::HIGH.endpoint_caps(false), 0x4000_0000);
        // Low-speed EP0 at address 0, MPS 8, NAK reload 0:
        // Low 1 << 12 = 0x1000 | DTC 0x4000 | 8 << 16 = 0x8_0000
        // | control 1 << 27 = 0x0800_0000 = 0x0808_5000.
        let ep0 = EndpointChars {
            address: 0,
            endpoint: 0,
            speed: Eps::Low,
            toggle_from_qtd: true,
            head_of_list: false,
            max_packet: ls.ep0_initial_max_packet(),
            nak_reload: 0,
        };
        assert_eq!(qh_chars(ep0), 0x0808_5000);
        assert_eq!(Target::HIGH.ep0_initial_max_packet(), 64);
        // NAK reload: kept for high-speed async only.
        assert_eq!(Target::HIGH.nak_reload(false, 4), 4);
        assert_eq!(Target::HIGH.nak_reload(true, 4), 0);
        assert_eq!(ls.nak_reload(false, 4), 0);
    }

    #[test]
    fn targets_from_the_seams_link() {
        // Review 485: the QH fields come from the seam's Link. A low-speed
        // device behind the hub at address 1, port 4:
        assert_eq!(
            Target::from_link(Eps::Low, Some((1, 4))),
            Some(Target {
                speed: Eps::Low,
                hub_addr: 1,
                hub_port: 4
            })
        );
        // High speed never uses a TT, even if one is named.
        assert_eq!(
            Target::from_link(Eps::High, Some((1, 4))),
            Some(Target::HIGH)
        );
        assert_eq!(Target::from_link(Eps::High, None), Some(Target::HIGH));
        // Full speed with no TT can't be reached on EHCI (no companion).
        assert_eq!(Target::from_link(Eps::Full, None), None);
    }

    #[test]
    fn ep0_max_packet_from_the_device_descriptor() {
        // USB 2.0 §5.5.3: full speed 8/16/32/64; low speed always 8.
        assert_eq!(ep0_max_packet(Eps::Full, 64), 64);
        assert_eq!(ep0_max_packet(Eps::Full, 16), 16);
        assert_eq!(ep0_max_packet(Eps::Full, 9), 8);
        assert_eq!(ep0_max_packet(Eps::Full, 0), 8);
        assert_eq!(ep0_max_packet(Eps::Low, 64), 8);
        assert_eq!(ep0_max_packet(Eps::High, 8), 64);
    }

    #[test]
    fn structure_offsets_and_buffer_pages() {
        assert_eq!(
            [QH_HLINK, QH_CHARS, QH_CAPS, QH_CUR_QTD, QH_OVERLAY],
            [0, 4, 8, 0xc, 0x10]
        );
        assert_eq!(
            [QTD_NEXT, QTD_ALT_NEXT, QTD_TOKEN, QTD_BUFFER0],
            [0, 4, 8, 0xc]
        );
        // Page 0 carries the offset; pages 1-4 are the next page boundaries.
        assert_eq!(
            qtd_buffers(0x0012_3456),
            [
                0x0012_3456,
                0x0012_4000,
                0x0012_5000,
                0x0012_6000,
                0x0012_7000
            ]
        );
    }

    #[test]
    fn sixty_four_bit_layout() {
        // qtd_next, qtd_altnext, qtd_status, buffer[5], buffer_hi[5]:
        // 3 + 5 = 8 dwords = 0x20 before the high words; 13 dwords = 0x34.
        assert_eq!(QTD_BUFFER_HI0, 0x20);
        assert_eq!(QTD_BYTES_64, 0x34);
        // A QH: link, endp, endphub, curqtd (0x10), then the overlay qTD.
        assert_eq!(QH_BYTES_64, 0x44);
    }

    /// Trap E6: the controller must reach the whole arena.
    #[test]
    fn arena_addressing() {
        // A 512 KiB arena at 0x7F80_0000 ends at 0x7FFF_FFFF: low.
        assert_eq!(
            addressing(0x7f80_0000, 0x8_0000, false),
            Ok(Addressing::Low)
        );
        // Ending exactly at 4 GiB - 1 is still low.
        assert_eq!(
            addressing(0xfff8_0000, 0x8_0000, false),
            Ok(Addressing::Low)
        );
        // At 0x1_2000_0000 (6 GB machine, high allocation): 32-bit refuses,
        // a 64-bit controller takes segment 1.
        assert_eq!(
            addressing(0x1_2000_0000, 0x8_0000, false),
            Err(AddressingRefusal::AboveFourGib)
        );
        assert_eq!(
            addressing(0x1_2000_0000, 0x8_0000, true),
            Ok(Addressing::Segment(1))
        );
        // Straddling 4 GiB: 0xFFFC_0000 + 0x8_0000 ends at 0x1_0003_FFFF.
        assert_eq!(
            addressing(0xfffc_0000, 0x8_0000, true),
            Err(AddressingRefusal::SpansSegments)
        );
    }

    #[test]
    fn ehci_slot_ids_stay_clear_of_xhci_slots() {
        // 0x80 | 0 << 6 | 1 = 0x81; 0x80 | 1 << 6 | 63 = 0xFF.
        assert_eq!(host_slot_id(0, 1), 0x81);
        assert_eq!(host_slot_id(0, 63), 0xbf);
        assert_eq!(host_slot_id(1, 1), 0xc1);
        assert_eq!(host_slot_id(1, 63), 0xff);
    }
}
