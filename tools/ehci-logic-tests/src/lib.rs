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

/// `ehci_logic` reads the isolation state's type at its kernel path,
/// `crate::drivers::dma_isolation_logic`; the same file is mounted there.
#[path = "../../../kernel/src/drivers/dma_isolation_logic.rs"]
mod dma_isolation_logic;
mod drivers {
    pub(crate) use super::dma_isolation_logic;
}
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
        // Page 0 carries the offset; each later word is a page boundary the
        // transfer reaches, and words for pages it doesn't reach are 0.
        // 0x0012_3456 is 0x456 into its page: 0x1000 - 0x456 = 0xbaa bytes
        // fit page 0.
        assert_eq!(
            qtd_buffers(0x0012_3456, 0xbaa),
            Some([0x0012_3456, 0, 0, 0, 0])
        );
        // One byte more crosses into 0x0012_4000.
        assert_eq!(
            qtd_buffers(0x0012_3456, 0xbab),
            Some([0x0012_3456, 0x0012_4000, 0, 0, 0])
        );
        // The most a qTD reaches from this offset: 0x5000 - 0x456 = 0x4baa
        // bytes, every page.
        assert_eq!(
            qtd_buffers(0x0012_3456, 0x4baa),
            Some([
                0x0012_3456,
                0x0012_4000,
                0x0012_5000,
                0x0012_6000,
                0x0012_7000
            ])
        );
        assert_eq!(qtd_buffers(0x0012_3456, 0x4bab), None);
        // Zero length (a status stage): page 0 only.
        assert_eq!(qtd_buffers(0x0012_3000, 0), Some([0x0012_3000, 0, 0, 0, 0]));
        // Review 508's case: 8 bytes in the arena's last page (0x7f000 into a
        // 128-page arena at 0x7f80_0000) name that page only, never
        // 0x7f88_0000 and beyond.
        assert_eq!(qtd_buffers(0x7f87_f000, 8), Some([0x7f87_f000, 0, 0, 0, 0]));
    }

    #[test]
    fn a_transfer_stays_inside_its_fenced_buffer() {
        // Review 508 on #168: a FencedDmaAddr of 8 bytes in the arena's last
        // page; submit(addr, 4096) must be refused, submit(addr, 8) names
        // that page only.
        assert_eq!(transfer_buffers(8, 0x7f87_f000, 4096), None);
        assert_eq!(
            transfer_buffers(8, 0x7f87_f000, 8),
            Some([0x7f87_f000, 0, 0, 0, 0])
        );
        // Exactly the fenced length is allowed; one byte more is not.
        assert_eq!(
            transfer_buffers(0x1000, 0x0012_3000, 0x1000),
            Some([0x0012_3000, 0, 0, 0, 0])
        );
        assert_eq!(transfer_buffers(0x1000, 0x0012_3000, 0x1001), None);
        // A fenced buffer bigger than a qTD's reach still caps at five pages.
        assert_eq!(transfer_buffers(0x10000, 0x0012_3000, 0x5001), None);
    }

    #[test]
    fn sixty_four_bit_layout() {
        // qtd_next, qtd_altnext, qtd_status, buffer[5], buffer_hi[5]:
        // 3 + 5 = 8 dwords = 0x20 before the high words; 13 dwords = 0x34.
        assert_eq!(QTD_BUFFER_HI0, 0x20);
        assert_eq!(QTD_BYTES_64, 0x34);
        // A QH: link, endp, endphub, curqtd (0x10), then the overlay qTD.
        assert_eq!(QH_BYTES_64, 0x44);
        // The qTD ring starts past it, 64-byte aligned (review 508: at 0x40
        // the overlay's last high word, 0x40-0x43, was qTD 0's next pointer).
        assert_eq!(QH_PAGE_QTD_BASE, 0x80);
        assert_eq!(QH_PAGE_QTD_STRIDE, 0x40);
        const { assert!(QH_BYTES_64 <= QH_PAGE_QTD_BASE) };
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

/// A scripted EHCI controller for the bring-up KATs. It models only what the
/// sequence depends on: HCHalted follows RS (when `obeys_rs`; RS = 0 is ignored when
/// `ignores_stop`), HCRESET
/// clears itself (when `resets`), ASS/PSS follow ASE/PSE (when `schedules`),
/// and PORTSC.PR clears and the port enables (per the port fields). Waits
/// and delays take no time: each wait reads the register once, after the
/// writes it follows have taken effect.
#[cfg(test)]
struct Fake {
    usbcmd: u32,
    usbsts: u32,
    portsc: u32,
    obeys_rs: bool,
    ignores_stop: bool,
    resets: bool,
    schedules: bool,
    pr_clears: bool,
    high_speed: bool,
    /// Status bits that stay set whatever the command says.
    sticky_status: u32,
    writes: Vec<(usize, u32)>,
}

#[cfg(test)]
impl Fake {
    /// A controller the BIOS left running with both schedules on.
    fn running() -> Self {
        Fake {
            usbcmd: 0x0008_0031,
            usbsts: 0x0000_c000,
            portsc: 0x0000_1003, // PP | CSC | CS
            obeys_rs: true,
            ignores_stop: false,
            resets: true,
            schedules: true,
            pr_clears: true,
            high_speed: true,
            sticky_status: 0,
            writes: Vec::new(),
        }
    }
    fn settle(&mut self) {
        use ehci_logic::*;
        let rs = self.usbcmd & CMD_RS != 0;
        if self.obeys_rs {
            if rs {
                self.usbsts &= !STS_HCH;
            } else if !self.ignores_stop {
                self.usbsts |= STS_HCH;
            }
        }
        let running = self.usbsts & STS_HCH == 0;
        for (cmd, sts) in [(CMD_ASE, STS_ASS), (CMD_PSE, STS_PSS)] {
            if self.usbcmd & cmd != 0 && running && self.schedules {
                self.usbsts |= sts;
            } else if self.usbcmd & cmd == 0 || !running {
                self.usbsts &= !sts;
            }
        }
        self.usbsts |= self.sticky_status;
    }
}

#[cfg(test)]
impl ehci_logic::OpRegs for Fake {
    fn read(&mut self, offset: usize) -> u32 {
        match offset {
            ehci_logic::OP_USBCMD => self.usbcmd,
            ehci_logic::OP_USBSTS => self.usbsts,
            0x44 => self.portsc,
            _ => panic!("unexpected read {offset:#x}"),
        }
    }
    fn write(&mut self, offset: usize, value: u32) {
        use ehci_logic::*;
        self.writes.push((offset, value));
        match offset {
            OP_USBCMD => {
                self.usbcmd = value;
                if value & CMD_HCRESET != 0 && self.resets {
                    // Reset: every command bit back to its default (ITC 8),
                    // halted, schedules off.
                    self.usbcmd = 0x0008_0000;
                    self.usbsts = STS_HCH;
                }
            }
            0x44 => {
                // Change bits are write-1-to-clear; PR and PE as written,
                // except that PR clears itself and enables a high-speed port.
                let ack = value & PS_CHANGE_MASK;
                let mut v = (self.portsc & !ack & PS_CHANGE_MASK) | (value & !PS_CHANGE_MASK);
                if value & PS_PR == 0 && self.portsc & PS_PR != 0 {
                    if self.pr_clears {
                        if self.high_speed {
                            v |= PS_PE;
                        }
                    } else {
                        v |= PS_PR;
                    }
                }
                self.portsc = v;
            }
            _ => panic!("unexpected write {offset:#x}"),
        }
        self.settle();
    }
    fn wait(&mut self, _ms: u64, offset: usize, mask: u32, want: u32) -> bool {
        self.read(offset) & mask == want
    }
    fn delay(&mut self, _ms: u64) {}
}

#[cfg(test)]
mod bring_up {
    use super::Fake;
    use super::ehci_logic::*;

    /// Halted, by the registers: RS, ASE and PSE all clear in USBCMD and
    /// HCHalted (bit 12, 0x1000) set in USBSTS.
    fn left_halted(f: &Fake) -> bool {
        f.usbcmd & 0x31 == 0 && f.usbsts & 0x1000 != 0
    }

    #[test]
    fn success_writes_the_hand_laid_command_words() {
        let mut f = Fake::running();
        assert_eq!(halt_and_reset(&mut f), Ok(()));
        assert_eq!(start(&mut f), Ok(()));
        // 0x0008_0031 & !0x31 = 0x0008_0000 (stop);
        // 0x0000_0002 (HCRESET alone);
        // 0x0008_0001 (ITC = 8 in bits 23:16, RS);
        // 0x0008_0031 (+ ASE bit 5, PSE bit 4).
        assert_eq!(
            f.writes,
            [
                (0x00, 0x0008_0000),
                (0x00, 0x0000_0002),
                (0x00, 0x0008_0001),
                (0x00, 0x0008_0031),
            ]
        );
        // Running, both schedules confirmed: HCH clear, ASS (bit 15) and
        // PSS (bit 14) set.
        assert_eq!(f.usbsts & 0xd000, 0xc000);
    }

    #[test]
    fn would_not_halt_before_reset_is_reported_unconfirmed() {
        let mut f = Fake::running();
        f.obeys_rs = false;
        let e = halt_and_reset(&mut f).unwrap_err();
        assert_eq!(
            e,
            StartFailure {
                step: StartStep::Halt,
                halted: false
            }
        );
        // Never reset a controller that hasn't halted: one write, the stop.
        assert_eq!(f.writes, [(0x00, 0x0008_0000)]);
        assert_eq!(e.message(), "controller would not halt");
    }

    #[test]
    fn reset_timeout_stops_and_confirms_the_halt() {
        let mut f = Fake::running();
        f.resets = false;
        let e = halt_and_reset(&mut f).unwrap_err();
        assert_eq!(
            e,
            StartFailure {
                step: StartStep::Reset,
                halted: true
            }
        );
        assert!(left_halted(&f));
        assert_eq!(e.message(), "controller reset timed out; left halted");
    }

    #[test]
    fn would_not_run_stops_again() {
        let mut f = Fake::running();
        halt_and_reset(&mut f).unwrap();
        // RS accepted, but HCHalted never clears.
        f.obeys_rs = false;
        let e = start(&mut f).unwrap_err();
        assert_eq!(
            e,
            StartFailure {
                step: StartStep::Run,
                halted: true
            }
        );
        // The last write takes RS back off: 0x0008_0001 & !0x31.
        assert_eq!(f.writes.last(), Some(&(0x00, 0x0008_0000)));
        assert!(left_halted(&f));
    }

    #[test]
    fn schedules_that_never_start_leave_the_controller_halted() {
        // Atlas's case on #168: RS accepted, HCH clears, PSS never asserts.
        let mut f = Fake::running();
        halt_and_reset(&mut f).unwrap();
        f.schedules = false;
        let e = start(&mut f).unwrap_err();
        assert_eq!(
            e,
            StartFailure {
                step: StartStep::Schedules,
                halted: true
            }
        );
        // The stop clears RS, ASE and PSE in one write: 0x0008_0031 & !0x31.
        assert_eq!(f.writes.last(), Some(&(0x00, 0x0008_0000)));
        assert!(left_halted(&f));
        assert_eq!(e.message(), "schedules would not start; left halted");
    }

    #[test]
    fn a_stop_that_never_halts_is_reported_unconfirmed() {
        // Runs, schedules never start, and RS = 0 is then ignored: the
        // command bits are still cleared, and the refusal says the halt was
        // not confirmed.
        let mut f = Fake::running();
        halt_and_reset(&mut f).unwrap();
        f.schedules = false;
        f.ignores_stop = true;
        let e = start(&mut f).unwrap_err();
        assert_eq!(
            e,
            StartFailure {
                step: StartStep::Schedules,
                halted: false
            }
        );
        assert_eq!(f.usbcmd & 0x31, 0);
        assert_eq!(f.usbsts & 0x1000, 0);
        assert_eq!(e.message(), "schedules would not start; halt not confirmed");
    }

    #[test]
    fn pause_and_resume_each_schedule() {
        let mut f = Fake::running();
        halt_and_reset(&mut f).unwrap();
        start(&mut f).unwrap();
        f.writes.clear();
        // Async: ASE (bit 5) off -> 0x0008_0011; ASS (bit 15) follows.
        assert!(pause(&mut f, Schedule::Async));
        assert_eq!(f.usbsts & 0x8000, 0);
        assert!(resume(&mut f, Schedule::Async));
        assert_eq!(f.usbsts & 0x8000, 0x8000);
        // Periodic: PSE (bit 4) off -> 0x0008_0021; PSS (bit 14) follows.
        assert!(pause(&mut f, Schedule::Periodic));
        assert_eq!(f.usbsts & 0x4000, 0);
        assert!(resume(&mut f, Schedule::Periodic));
        assert_eq!(
            f.writes,
            [
                (0x00, 0x0008_0011),
                (0x00, 0x0008_0031),
                (0x00, 0x0008_0021),
                (0x00, 0x0008_0031),
            ]
        );
    }

    #[test]
    fn a_schedule_that_wont_pause_is_reported() {
        let mut f = Fake::running();
        halt_and_reset(&mut f).unwrap();
        start(&mut f).unwrap();
        // ASS stuck at 1 after ASE is cleared: the caller must not touch the
        // descriptors.
        f.sticky_status = 0x8000;
        assert!(!pause(&mut f, Schedule::Async));
    }

    #[test]
    fn failed_reads_hse_and_a_self_halt() {
        // Running with both schedules: 0xc000. HSE is bit 4 (0x10), HCHalted
        // bit 12 (0x1000).
        assert!(!failed(0x0000_c000));
        assert!(failed(0x0000_c010));
        assert!(failed(0x0000_1000));
        // The other interrupt bits (USBINT, ERRINT, PCD, FLR, IAA) are not
        // failures.
        assert!(!failed(0x0000_c02f));
    }

    /// Without `vtd`, E1's verdict: remapping, unreadable and unknown
    /// refuse; no IOMMU or one not driven run. The `vtd` rows (remapping
    /// defers until fenced) are the §6 table's, tested with it
    /// (`dma-isolation-logic-tests`, `the_design_table_cell_by_cell`).
    #[test]
    fn remapping_refuses_without_vtd() {
        use crate::dma_isolation_logic::Isolation;
        assert!(isolation_verdict(Isolation::Remapping).is_err());
        assert!(isolation_verdict(Isolation::NoIommu).is_ok());
        assert!(isolation_verdict(Isolation::NotDriven).is_ok());
        assert!(isolation_verdict(Isolation::Unreadable).is_err());
        assert!(isolation_verdict(Isolation::Unknown).is_err());
    }

    #[test]
    fn a_deferred_controller_runs_only_once_fenced() {
        assert!(fence_verdict(true, true).is_ok());
        assert!(
            fence_verdict(true, false)
                .unwrap_err()
                .contains("fence=failed")
        );
        assert!(fence_verdict(false, true).unwrap_err().contains("vtd-off"));
        assert!(fence_verdict(false, false).is_err());
    }

    #[test]
    fn an_rmrr_requires_a_confirmed_handoff() {
        // With an RMRR scoped to the controller: both halves of the handoff.
        assert!(handoff_verdict(true, true, true).is_ok());
        assert!(handoff_verdict(true, false, true).is_err());
        assert!(handoff_verdict(true, true, false).is_err());
        assert!(handoff_verdict(true, false, false).is_err());
        // Without one, E1's behaviour: an unconfirmed handoff still runs.
        for released in [false, true] {
            for smi_off in [false, true] {
                assert!(handoff_verdict(false, released, smi_off).is_ok());
            }
        }
    }

    #[test]
    fn isolation_state_decides_whether_ehci_runs() {
        use crate::drivers::dma_isolation_logic::Isolation;
        // Review 508 item 4 on #168, with J.c.'s rule of 2026-12-05
        // (CLAUDE.md I-14): no-iommu and iommu-not-driven run under the
        // fenced arena and the notice; the rest refuse.
        assert_eq!(isolation_verdict(Isolation::NoIommu), Ok(()));
        assert_eq!(isolation_verdict(Isolation::NotDriven), Ok(()));
        for refused in [
            Isolation::Remapping,
            Isolation::Unreadable,
            Isolation::Unknown,
        ] {
            assert!(
                isolation_verdict(refused).is_err(),
                "{refused:?} must refuse"
            );
        }
        assert!(
            isolation_verdict(Isolation::Remapping)
                .unwrap_err()
                .contains("trap E11")
        );
    }

    #[test]
    fn port_reset_outcomes() {
        // High speed: PR on with PE off and every change bit acked, then PR
        // off. From 0x1003 (PP bit 12 | CSC bit 1 | CS bit 0): change bits
        // dropped -> 0x1001; PR (bit 8) set -> 0x1101; the three change bits
        // written 1 to clear (CSC 0x02 | PEC 0x08 | OCC 0x20 = 0x2a) ->
        // 0x112b. Then PR off, change bits written 0 -> 0x1001.
        let mut f = Fake::running();
        assert_eq!(reset_port(&mut f, 1), PortReset::Enabled);
        assert_eq!(f.writes, [(0x44, 0x0000_112b), (0x44, 0x0000_1001)]);

        let mut f = Fake::running();
        f.high_speed = false;
        assert_eq!(reset_port(&mut f, 1), PortReset::NotEnabled);

        // PR stuck at 1: the port is skipped, never enumerated.
        let mut f = Fake::running();
        f.pr_clears = false;
        assert_eq!(reset_port(&mut f, 1), PortReset::Stuck);
    }
}

/// Relay 649 B2: `queue_params` is the only way the driver's `Queue::new` gets
/// a queue head's words and schedule (its fields are private to
/// `ehci_logic`). Every expected word is laid out by hand from the EHCI 1.0
/// QH layout (§3.6.2): characteristics = address 6:0 | endpoint 11:8 |
/// EPS 13:12 (full 0, low 1, high 2) | DTC 14 | H 15 | max packet 26:16 |
/// C 27 (non-high-speed control) | RL 31:28; capabilities = S-mask 7:0 |
/// C-mask 15:8 | hub address 22:16 | hub port 29:23 | Mult 31:30 (1).
#[cfg(test)]
mod queue_params_tests {
    use super::ehci_logic::*;

    fn fs(hub_addr: u8, hub_port: u8) -> Target {
        Target {
            speed: Eps::Full,
            hub_addr,
            hub_port,
        }
    }
    fn ls(hub_addr: u8, hub_port: u8) -> Target {
        Target {
            speed: Eps::Low,
            hub_addr,
            hub_port,
        }
    }
    fn words(t: Target, address: u8, ep: QueueEndpoint) -> (u32, u32, Schedule) {
        let p = queue_params(t, address, ep);
        (p.chars(), p.caps(), p.schedule())
    }

    #[test]
    fn high_speed_queue_heads() {
        // EP0 at address 0: EPS 2 (0x2000) | DTC (0x4000) | max packet 64
        // (0x40 << 16) | RL 4 (0x4 << 28) = 0x4040_6000. Caps: Mult 1 only.
        assert_eq!(
            words(Target::HIGH, 0, QueueEndpoint::Control),
            (0x4040_6000, 0x4000_0000, Schedule::Async)
        );
        // Bulk EP2, 512 bytes, address 5: 0x05 | 0x200 | 0x2000 |
        // 0x0200_0000 | RL 4 = 0x4200_2205.
        assert_eq!(
            words(
                Target::HIGH,
                5,
                QueueEndpoint::Bulk {
                    endpoint: 2,
                    max_packet: 512
                }
            ),
            (0x4200_2205, 0x4000_0000, Schedule::Async)
        );
        // Interrupt EP1, 8 bytes: 0x05 | 0x100 | 0x2000 | 0x8 << 16, RL 0 =
        // 0x0008_2105. Caps: S-mask 0x01 (microframe 0) | Mult = 0x4000_0001.
        assert_eq!(
            words(
                Target::HIGH,
                5,
                QueueEndpoint::Interrupt {
                    endpoint: 1,
                    max_packet: 8
                }
            ),
            (0x0008_2105, 0x4000_0001, Schedule::Periodic)
        );
    }

    #[test]
    fn full_speed_queue_heads_split_through_the_tt() {
        // Behind hub 3, port 2: caps hub 3 << 16 = 0x3_0000, port 2 << 23 =
        // 0x100_0000, Mult 0x4000_0000 = 0x4103_0000 (async: no masks).
        // EP0: EPS 0 | DTC 0x4000 | max packet 8 (0x8 << 16) | C 0x0800_0000,
        // RL 0 (split) = 0x0808_4000.
        assert_eq!(
            words(fs(3, 2), 0, QueueEndpoint::Control),
            (0x0808_4000, 0x4103_0000, Schedule::Async)
        );
        // Bulk EP1, 64 bytes, address 7: 0x07 | 0x100 | 0x40 << 16 =
        // 0x0040_0107 (no C bit: not a control endpoint).
        assert_eq!(
            words(
                fs(3, 2),
                7,
                QueueEndpoint::Bulk {
                    endpoint: 1,
                    max_packet: 64
                }
            ),
            (0x0040_0107, 0x4103_0000, Schedule::Async)
        );
        // Interrupt EP1, 4 bytes: 0x07 | 0x100 | 0x4 << 16 = 0x0004_0107.
        // Caps: S-mask 0x01 | C-mask 0x1c << 8 = 0x1c00 | 0x4103_0000 =
        // 0x4103_1c01.
        assert_eq!(
            words(
                fs(3, 2),
                7,
                QueueEndpoint::Interrupt {
                    endpoint: 1,
                    max_packet: 4
                }
            ),
            (0x0004_0107, 0x4103_1c01, Schedule::Periodic)
        );
    }

    #[test]
    fn low_speed_queue_heads_split_through_the_tt() {
        // Behind hub 3, port 4: port 4 << 23 = 0x200_0000, so caps
        // 0x4203_0000. EP0: EPS 1 (0x1000) | DTC 0x4000 | 8 << 16 | C bit =
        // 0x0808_5000.
        assert_eq!(
            words(ls(3, 4), 0, QueueEndpoint::Control),
            (0x0808_5000, 0x4203_0000, Schedule::Async)
        );
        // Interrupt EP1, 8 bytes, address 9: 0x09 | 0x100 | 0x1000 |
        // 0x8 << 16 = 0x0008_1109; caps 0x1c01 | 0x4203_0000 = 0x4203_1c01.
        assert_eq!(
            words(
                ls(3, 4),
                9,
                QueueEndpoint::Interrupt {
                    endpoint: 1,
                    max_packet: 8
                }
            ),
            (0x0008_1109, 0x4203_1c01, Schedule::Periodic)
        );
    }

    #[test]
    fn max_packet_is_masked_to_eleven_bits() {
        // A wMaxPacketSize with high-bandwidth bits set (12:11) keeps only
        // the size: 0x1400 & 0x7ff = 0x400 (1024).
        let p = queue_params(
            Target::HIGH,
            1,
            QueueEndpoint::Bulk {
                endpoint: 1,
                max_packet: 0x1400,
            },
        );
        assert_eq!((p.chars() >> 16) & 0x7ff, 0x400);
    }
}

/// Relay 649 B1: which queues have a TT to clear, and the blocked set.
#[cfg(test)]
mod tt_block_tests {
    use super::ehci_logic::*;

    #[test]
    fn only_split_queues_name_a_tt_hub() {
        let bulk = QueueEndpoint::Bulk {
            endpoint: 1,
            max_packet: 64,
        };
        assert_eq!(queue_params(Target::HIGH, 2, bulk).tt_hub(), None);
        let fs = Target {
            speed: Eps::Full,
            hub_addr: 3,
            hub_port: 2,
        };
        assert_eq!(queue_params(fs, 7, bulk).tt_hub(), Some(3));
        assert_eq!(
            queue_params(fs, 0, QueueEndpoint::Control).tt_hub(),
            Some(3)
        );
    }

    #[test]
    fn an_error_on_the_status_stage_still_recovers_the_tt() {
        // Relay 656 input: the status qTD retired with HALTED|XACTERR, so
        // the wait finished and nothing is in flight, but the transfer
        // failed. The queue needs no reset; the TT still needs clearing.
        assert_eq!(
            control_end(true, true, 0, true),
            ControlEnd {
                reset_queue: false,
                recover_tt: true
            }
        );
        // A timeout, or work left in flight: reset and recover.
        assert_eq!(
            control_end(true, false, 1, false),
            ControlEnd {
                reset_queue: true,
                recover_tt: true
            }
        );
        assert_eq!(
            control_end(true, true, 2, false),
            ControlEnd {
                reset_queue: true,
                recover_tt: true
            }
        );
        // Success on a split queue: nothing to do.
        assert_eq!(
            control_end(true, true, 0, false),
            ControlEnd {
                reset_queue: false,
                recover_tt: false
            }
        );
        // High speed: never a TT to recover, even on an error.
        assert!(!control_end(false, true, 0, true).recover_tt);
        assert!(control_end(false, false, 1, false).reset_queue);
    }

    #[test]
    fn a_blocked_translator_stays_blocked_and_only_it() {
        let mut b = TtBlocks::new();
        assert!(!b.is_blocked(0, 3));
        b.block(0, 3);
        assert!(b.is_blocked(0, 3));
        // Another hub, or the same address on another controller: not blocked.
        assert!(!b.is_blocked(0, 4));
        assert!(!b.is_blocked(1, 3));
        // Blocking twice takes one slot.
        b.block(0, 3);
        for hub in 10..25 {
            b.block(0, hub);
        }
        assert!(!b.is_blocked(1, 99), "15 more fit in 16 slots");
    }

    #[test]
    fn a_full_table_fails_closed() {
        let mut b = TtBlocks::new();
        for hub in 0..17 {
            b.block(0, hub);
        }
        // The 17th didn't fit: every translator now reads as blocked.
        assert!(b.is_blocked(0, 16));
        assert!(b.is_blocked(1, 99));
    }
}

/// The BIOS handoff (trap E2): the bounded walk and the byte-wide semaphore.
#[cfg(test)]
mod handoff_tests {
    use super::ehci_logic::*;

    /// A function's configuration space, dword by dword, with a model of a
    /// BIOS that lets go when the OS-owned bit is set (or never, or only
    /// after a delay), and a record of every write.
    struct Space {
        dw: [u32; 64],
        /// The BIOS clears its bit once it sees OS-owned set.
        bios_lets_go: bool,
        writes: Vec<(u8, u8, u32)>,
        reads: Vec<u8>,
    }

    impl Space {
        fn new() -> Self {
            Space {
                dw: [0; 64],
                bios_lets_go: true,
                writes: Vec::new(),
                reads: Vec::new(),
            }
        }
        /// An extended capability at `off`: id, next pointer, and the upper
        /// half (for USBLEGSUP, the semaphores).
        fn cap(&mut self, off: u8, id: u8, next: u8, upper: u32) {
            self.dw[usize::from(off >> 2)] = u32::from(id) | u32::from(next) << 8 | upper;
        }
        fn get(&self, off: u8) -> u32 {
            self.dw[usize::from(off >> 2)]
        }
    }

    impl LegacyRegs for Space {
        fn read32(&mut self, offset: u8) -> u32 {
            assert_eq!(offset & 3, 0, "only aligned dwords are read");
            self.reads.push(offset);
            self.get(offset)
        }
        fn write8(&mut self, offset: u8, value: u8) {
            self.writes.push((offset, 1, u32::from(value)));
            let shift = u32::from(offset & 3) * 8;
            let d = &mut self.dw[usize::from(offset >> 2)];
            *d = (*d & !(0xff << shift)) | u32::from(value) << shift;
        }
        fn write32(&mut self, offset: u8, value: u32) {
            assert_eq!(offset & 3, 0);
            self.writes.push((offset, 4, value));
            self.dw[usize::from(offset >> 2)] = value;
        }
        fn wait_released(&mut self, offset: u8, _timeout_ms: u64) -> bool {
            let d = &mut self.dw[usize::from(offset >> 2)];
            if self.bios_lets_go && *d & LEGSUP_OS_OWNED != 0 {
                *d &= !LEGSUP_BIOS_OWNED;
            }
            *d & LEGSUP_BIOS_OWNED == 0
        }
    }

    #[test]
    fn the_handoff_writes_the_os_byte_alone_then_turns_smis_off() {
        // EECP 0x68; USBLEGSUP there, owned by the BIOS.
        let mut sp = Space::new();
        sp.cap(0x68, EC_ID_LEGACY, 0, LEGSUP_BIOS_OWNED);
        let h = handoff(&mut sp, 0x68);
        assert_eq!(
            h,
            Handoff::Taken {
                at: 0x68,
                bios_before: true,
                released: true
            }
        );
        // The OS byte at +3 alone (never a dword echoing the BIOS byte),
        // then USBLEGCTLSTS.
        assert_eq!(sp.writes, vec![(0x6b, 1, 1), (0x6c, 4, LEGCTLSTS_SMI_OFF)]);
        assert_eq!(sp.get(0x68) & LEGSUP_BIOS_OWNED, 0);
        assert_ne!(sp.get(0x68) & LEGSUP_OS_OWNED, 0);
    }

    #[test]
    fn a_bios_that_releases_early_is_not_set_owned_again() {
        // The defect the byte write closes: the BIOS clears its bit between
        // our read and our write. The old whole-dword write (read value |
        // OS-owned) set it again; the byte write can't touch it.
        let mut sp = Space::new();
        sp.cap(0x68, EC_ID_LEGACY, 0, LEGSUP_BIOS_OWNED);
        let read = sp.get(0x68);
        sp.dw[0x68 >> 2] &= !LEGSUP_BIOS_OWNED; // the BIOS lets go now
        let old = read | LEGSUP_OS_OWNED;
        assert_ne!(old & LEGSUP_BIOS_OWNED, 0, "the old write sets it again");
        sp.write8(0x68 + LEGSUP_OS_BYTE, 1);
        assert_eq!(
            sp.get(0x68) & LEGSUP_BIOS_OWNED,
            0,
            "the byte write doesn't"
        );
        assert_eq!((LEGSUP_BIOS_BYTE, LEGSUP_OS_BYTE), (2, 3));
        assert_eq!(LEGSUP_BIOS_OWNED, 1 << (8 * 2));
        assert_eq!(LEGSUP_OS_OWNED, 1 << (8 * 3));
    }

    #[test]
    fn a_bios_that_never_lets_go_has_its_byte_cleared() {
        let mut sp = Space::new();
        sp.bios_lets_go = false;
        sp.cap(0x68, EC_ID_LEGACY, 0, LEGSUP_BIOS_OWNED);
        let h = handoff(&mut sp, 0x68);
        assert_eq!(
            h,
            Handoff::Taken {
                at: 0x68,
                bios_before: true,
                released: false
            }
        );
        assert_eq!(
            sp.writes,
            vec![(0x6b, 1, 1), (0x6a, 1, 0), (0x6c, 4, LEGCTLSTS_SMI_OFF)]
        );
    }

    #[test]
    fn a_legacy_capability_at_0xfc_is_refused_and_nothing_written() {
        // USBLEGCTLSTS would be at 0x100: offset + 4 overflows a u8.
        let mut sp = Space::new();
        sp.cap(0x40, 0x0a, 0xfc, 0);
        sp.cap(0xfc, EC_ID_LEGACY, 0, LEGSUP_BIOS_OWNED);
        assert_eq!(handoff(&mut sp, 0x40), Handoff::Malformed);
        assert!(sp.writes.is_empty());
        // EECP pointing straight at it, too.
        assert_eq!(handoff(&mut sp, 0xfc), Handoff::Malformed);
        assert!(sp.writes.is_empty());
    }

    #[test]
    fn the_last_offset_that_fits_is_0xf8() {
        let mut sp = Space::new();
        sp.cap(0xf8, EC_ID_LEGACY, 0, 0);
        assert_eq!(find_legacy_cap(0xf8, |o| sp.get(o)), LegacyCap::At(0xf8));
        let h = handoff(&mut sp, 0xf8);
        assert_eq!(
            h,
            Handoff::Taken {
                at: 0xf8,
                bios_before: false,
                released: true
            }
        );
        assert_eq!(sp.writes.last(), Some(&(0xfc, 4, LEGCTLSTS_SMI_OFF)));
    }

    #[test]
    fn an_unaligned_pointer_is_refused_and_nothing_written() {
        let mut sp = Space::new();
        // A next pointer of 0x62, and an EECP of 0x41.
        sp.cap(0x40, 0x0a, 0x62, 0);
        sp.cap(0x60, EC_ID_LEGACY, 0, LEGSUP_BIOS_OWNED);
        assert_eq!(handoff(&mut sp, 0x40), Handoff::Malformed);
        assert_eq!(handoff(&mut sp, 0x41), Handoff::Malformed);
        assert!(sp.writes.is_empty());
        assert!(sp.reads.iter().all(|o| o & 3 == 0));
    }

    #[test]
    fn a_looping_list_is_refused_and_nothing_written() {
        let mut sp = Space::new();
        // 0x40 -> 0x50 -> 0x40, and a self-loop at 0x60.
        sp.cap(0x40, 0x0a, 0x50, 0);
        sp.cap(0x50, 0x0b, 0x40, 0);
        sp.cap(0x60, 0x0c, 0x60, 0);
        assert_eq!(handoff(&mut sp, 0x40), Handoff::Malformed);
        assert_eq!(handoff(&mut sp, 0x60), Handoff::Malformed);
        assert!(sp.writes.is_empty());
        // Each loop is detected on its first revisit, not after the hop cap.
        assert!(sp.reads.len() <= 4, "reads: {:?}", sp.reads);
    }

    #[test]
    fn pointers_below_0x40_and_clean_ends() {
        let mut sp = Space::new();
        assert_eq!(handoff(&mut sp, 0), Handoff::Absent, "no EECP");
        sp.cap(0x40, 0x0a, 0, 0);
        assert_eq!(handoff(&mut sp, 0x40), Handoff::Absent, "chain ends");
        sp.cap(0x40, 0x0a, 0x20, 0);
        assert_eq!(
            handoff(&mut sp, 0x40),
            Handoff::Malformed,
            "into the header"
        );
        assert_eq!(handoff(&mut sp, 0x3c), Handoff::Malformed);
        assert!(sp.writes.is_empty());
    }

    #[test]
    fn the_walk_stops_after_48_hops() {
        // 48 distinct capabilities, 0x40..=0xfc, none legacy, each pointing
        // on; the last points back into the chain (a loop at hop 48).
        let mut sp = Space::new();
        for i in 0..48u8 {
            let off = 0x40 + i * 4;
            let next = if i == 47 { 0x40 } else { off + 4 };
            sp.cap(off, 0x0a, next, 0);
        }
        assert_eq!(find_legacy_cap(0x40, |o| sp.get(o)), LegacyCap::Malformed);
        assert_eq!(LEGACY_WALK_MAX_HOPS, 48);
    }
}

/// Trap E11/E13: the deferred path's config-space work, against a fake bus that
/// records every access in order.
#[cfg(test)]
mod defer_tests {
    use super::ehci_logic::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Op {
        R16(u8, u8),
        W16(u8, u8, u16),
        R32(u8, u8),
    }

    /// One PCI device (bus 0, device 0x1d) with up to 8 functions.
    struct Bus {
        present: [bool; 8],
        class_rev: [u32; 8],
        command: [u16; 8],
        /// Functions whose BME bit ignores writes (stuck at 1).
        stuck: [bool; 8],
        ops: Vec<Op>,
    }

    impl Bus {
        fn new() -> Self {
            Bus {
                present: [false; 8],
                class_rev: [0; 8],
                command: [0; 8],
                stuck: [false; 8],
                ops: Vec::new(),
            }
        }
        fn add(&mut self, f: u8, class_rev: u32, command: u16) {
            self.present[f as usize] = true;
            self.class_rev[f as usize] = class_rev;
            self.command[f as usize] = command;
        }
    }

    impl ConfigSpace for Bus {
        fn read16(&mut self, bus: u8, device: u8, function: u8, offset: u8) -> u16 {
            assert_eq!((bus, device), (0, 0x1d), "only the EHCI's own device");
            self.ops.push(Op::R16(function, offset));
            let f = function as usize;
            match offset {
                PCI_VENDOR if self.present[f] => 0x8086,
                PCI_VENDOR => 0xffff,
                PCI_COMMAND => self.command[f],
                _ => panic!("unexpected 16-bit read at {offset:#x}"),
            }
        }
        fn write16(&mut self, bus: u8, device: u8, function: u8, offset: u8, value: u16) {
            assert_eq!((bus, device), (0, 0x1d));
            assert_eq!(offset, PCI_COMMAND, "COMMAND is the only register written");
            self.ops.push(Op::W16(function, offset, value));
            let f = function as usize;
            self.command[f] = if self.stuck[f] {
                value | COMMAND_BUS_MASTER
            } else {
                value
            };
        }
        fn read32(&mut self, bus: u8, device: u8, function: u8, offset: u8) -> u32 {
            assert_eq!((bus, device), (0, 0x1d));
            assert_eq!(offset, PCI_CLASS_REV);
            self.ops.push(Op::R32(function, offset));
            self.class_rev[function as usize]
        }
    }

    const EHCI: (u8, u8, u8) = (0, 0x1d, 7);
    const EHCI_CLASS: u32 = 0x0c03_2000;
    const UHCI_CLASS: u32 = 0x0c03_0000;
    const OHCI_CLASS: u32 = 0x0c03_1000;
    // Memory decode + bus master, as firmware leaves a controller it uses.
    const FIRMWARE_COMMAND: u16 = 0x0006;

    #[test]
    fn bus_mastering_is_cleared_first_and_read_back() {
        // Jarvis's input (relay 642): BME=1 from firmware. (USBCMD.RS and
        // USBLEGSUP live in MMIO and the capability; the deferred path never
        // reaches them before the fence, which this fake would reject.)
        let mut bus = Bus::new();
        bus.add(7, EHCI_CLASS, FIRMWARE_COMMAND);
        let (_, n) = quiesce_for_defer(&mut bus, EHCI).unwrap();
        assert_eq!(n, 0);
        // The very first three accesses: read COMMAND, write it with BME
        // clear and memory decode kept, read it back.
        assert_eq!(
            &bus.ops[..3],
            &[
                Op::R16(7, PCI_COMMAND),
                Op::W16(7, PCI_COMMAND, 0x0002),
                Op::R16(7, PCI_COMMAND),
            ]
        );
        assert_eq!(bus.command[7] & COMMAND_BUS_MASTER, 0);
        // Nothing else is ever written.
        assert_eq!(
            bus.ops.iter().filter(|o| matches!(o, Op::W16(..))).count(),
            1
        );
    }

    #[test]
    fn a_stuck_bus_master_refuses_before_anything_else() {
        let mut bus = Bus::new();
        bus.add(7, EHCI_CLASS, FIRMWARE_COMMAND);
        bus.add(0, UHCI_CLASS, FIRMWARE_COMMAND);
        bus.stuck[7] = true;
        assert_eq!(
            quiesce_for_defer(&mut bus, EHCI),
            Err(QuiesceRefusal::EhciBmeStuck)
        );
        // It stopped at the EHCI: no companion was even looked at.
        assert_eq!(bus.ops.len(), 3);
    }

    #[test]
    fn companions_are_quiesced_and_unclaimed() {
        // The ich9 shape: UHCI at functions 0, 1 and 2, EHCI at 7.
        let mut bus = Bus::new();
        bus.add(7, EHCI_CLASS, FIRMWARE_COMMAND);
        for f in 0..3 {
            bus.add(f, UHCI_CLASS, FIRMWARE_COMMAND);
        }
        let (found, n) = quiesce_for_defer(&mut bus, EHCI).unwrap();
        assert_eq!(
            &found[..n],
            &[
                (0, Companion::Uhci),
                (1, Companion::Uhci),
                (2, Companion::Uhci)
            ]
        );
        for f in 0..3 {
            assert_eq!(bus.command[f] & COMMAND_BUS_MASTER, 0, "function {f}");
            // Memory decode kept: only BME changed.
            assert_eq!(bus.command[f], FIRMWARE_COMMAND & !COMMAND_BUS_MASTER);
        }
        // The EHCI was first.
        assert_eq!(bus.ops[0], Op::R16(7, PCI_COMMAND));
    }

    #[test]
    fn a_stuck_companion_refuses_the_ehci() {
        let mut bus = Bus::new();
        bus.add(7, EHCI_CLASS, FIRMWARE_COMMAND);
        bus.add(0, OHCI_CLASS, FIRMWARE_COMMAND);
        bus.add(1, OHCI_CLASS, FIRMWARE_COMMAND);
        bus.stuck[1] = true;
        assert_eq!(
            quiesce_for_defer(&mut bus, EHCI),
            Err(QuiesceRefusal::CompanionBmeStuck(1))
        );
    }

    #[test]
    fn defer_all_runs_only_config_accesses_and_clears_each_bus_master_first() {
        // Relay 654 coverage note: the orchestration loop itself, over the
        // recording bus. Two EHCIs on one device (functions 7 and 6, as some
        // chipsets have), one UHCI companion at function 0. Every access is a
        // config access (the fake has no other kind), and each controller's
        // first three accesses are its own COMMAND read, BME clear and
        // read-back.
        let mut bus = Bus::new();
        bus.add(7, EHCI_CLASS, FIRMWARE_COMMAND);
        bus.add(6, EHCI_CLASS, FIRMWARE_COMMAND);
        bus.add(0, UHCI_CLASS, FIRMWARE_COMMAND);
        let mut seen = Vec::new();
        defer_all(&mut bus, &[(0, 0x1d, 7), (0, 0x1d, 6)], |bdf, r| {
            seen.push((bdf, r.map(|(_, n)| n)))
        });
        assert_eq!(seen.len(), 2);
        assert!(seen.iter().all(|(_, r)| r.is_ok()));
        assert_eq!(
            &bus.ops[..3],
            &[
                Op::R16(7, PCI_COMMAND),
                Op::W16(7, PCI_COMMAND, 0x0002),
                Op::R16(7, PCI_COMMAND),
            ]
        );
        // The second controller's run starts with its own BME clear.
        let second = bus
            .ops
            .iter()
            .position(|o| *o == Op::W16(6, PCI_COMMAND, 0x0002))
            .unwrap();
        assert_eq!(bus.ops[second - 1], Op::R16(6, PCI_COMMAND));
        assert_eq!(bus.ops[second + 1], Op::R16(6, PCI_COMMAND));
        for f in [0usize, 6, 7] {
            assert_eq!(bus.command[f] & COMMAND_BUS_MASTER, 0);
        }
    }

    #[test]
    fn companion_matching() {
        // Same device, another function, UHCI or OHCI.
        assert_eq!(
            companion(EHCI, (0, 0x1d, 0), UHCI_CLASS),
            Some(Companion::Uhci)
        );
        assert_eq!(
            companion(EHCI, (0, 0x1d, 3), OHCI_CLASS | 0x05),
            Some(Companion::Ohci)
        );
        // The EHCI itself, another EHCI, an xHCI (prog-if 0x30): never.
        assert_eq!(companion(EHCI, EHCI, UHCI_CLASS), None);
        assert_eq!(companion(EHCI, (0, 0x1d, 0), EHCI_CLASS), None);
        assert_eq!(companion(EHCI, (0, 0x1d, 0), 0x0c03_3000), None);
        // Another device or bus, or not USB at all (an SMBus, 0x0c05): never.
        assert_eq!(companion(EHCI, (0, 0x1a, 0), UHCI_CLASS), None);
        assert_eq!(companion(EHCI, (1, 0x1d, 0), UHCI_CLASS), None);
        assert_eq!(companion(EHCI, (0, 0x1d, 3), 0x0c05_0000), None);
    }

    #[test]
    fn absent_and_unrelated_functions_are_left_alone() {
        // An SMBus at function 3 and nothing else: only the EHCI's COMMAND
        // is written; the SMBus's class is read and nothing more.
        let mut bus = Bus::new();
        bus.add(7, EHCI_CLASS, FIRMWARE_COMMAND);
        bus.add(3, 0x0c05_0000, FIRMWARE_COMMAND);
        let (_, n) = quiesce_for_defer(&mut bus, EHCI).unwrap();
        assert_eq!(n, 0);
        assert_eq!(bus.command[3], FIRMWARE_COMMAND);
        assert!(!bus.ops.contains(&Op::R16(3, PCI_COMMAND)));
    }
}
