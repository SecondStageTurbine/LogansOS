// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/drivers/dma_isolation_logic.rs` (OT-123): the
//! device-isolation decision from the firmware tables, J.c.'s rule of
//! 2026-12-04 (`CLAUDE.md` I-14). The real module is mounted through `#[path]`.
//! Every row of the decision table is asserted, with and without `vtd`.

#[cfg(test)]
#[path = "../../../kernel/src/drivers/dma_isolation_logic.rs"]
mod dma_isolation_logic;

/// OT-132 §6 as one table (relays 706/707); VT-d builds only.
#[cfg(all(test, feature = "vtd"))]
#[path = "../../../kernel/src/drivers/vtd_policy_logic.rs"]
mod vtd_policy_logic;

/// The design's §6 table, cell by cell, against the one function every
/// VT-d driver path reads.
#[cfg(all(test, feature = "vtd"))]
mod policy {
    use super::dma_isolation_logic::Isolation;
    use super::vtd_policy_logic::{
        Action, Action::*, Class, Observed, Seen, action, census_policy, classify,
    };

    /// `docs/DESIGN-2026-12-05-ot132-vtd-in-images.md` §6, one row per
    /// class: `[Remapping, NotDriven/NoIommu, Unreadable/RemapFailed]`.
    /// The design lists the USB4 router as "identity" under Remapping: it
    /// sits in the identity domain with bus mastering as firmware left it,
    /// which is `AsFirmware` here (the census shows its domain). Audio is
    /// OT-126's rule (proven remapping, the arena alone, else refused).
    /// EHCI is "as xHCI", so the old `isolation_plan` rows are the `UsbBound`
    /// row (Remapping defers until fenced).
    const DESIGN: &[(Class, [Action; 3])] = &[
        (Class::UsbBound, [Fence, ArenaOnly, Refuse]),
        (Class::UsbUnbound, [Blocked, Halted, Halted]),
        // Relay 725 N3: §6's "any USB controller whose quiesce failed".
        (
            Class::UsbQuiesceFailed,
            [QuiesceFailed, QuiesceFailed, QuiesceFailed],
        ),
        // Relay 760 F6: EHCI/UHCI/OHCI on a boot where VT-d is enabled.
        (Class::UsbWithheld, [Blocked, BmeOff, BmeOff]),
        // Relay 788 F6: a withheld controller firmware may still own.
        (
            Class::UsbFirmwareKept,
            [FirmwareKept, FirmwareKept, FirmwareKept],
        ),
        (Class::Usb4, [AsFirmware, AsFirmware, AsFirmware]),
        (Class::Rtl8125 { opt_in: false }, [Fence, Refuse, Refuse]),
        (Class::Rtl8125 { opt_in: true }, [Fence, ArenaOnly, Refuse]),
        (Class::Wifi, [Fence, ArenaOnly, Refuse]),
        (Class::Paravirtual, [Identity, Physical, Refuse]),
        (Class::Storage, [Identity, Physical, Refuse]),
        (Class::Display, [Identity, Physical, AsFirmware]),
        // Relay 724 (a): new GPU work, only in the graphics domain.
        (Class::Gpu, [Fence, Refuse, Refuse]),
        (Class::Audio, [Fence, ArenaOnly, Refuse]),
        (Class::Unclaimed, [AsFirmware, AsFirmware, Refuse]),
    ];

    /// Each state and its column; `Unknown` (not decided) is the refusing
    /// column.
    const STATES: &[(Isolation, usize)] = &[
        (Isolation::Remapping, 0),
        (Isolation::NotDriven, 1),
        (Isolation::NoIommu, 1),
        (Isolation::Unreadable, 2),
        (Isolation::RemapFailed, 2),
        (Isolation::Unknown, 2),
    ];

    #[test]
    fn the_design_table_cell_by_cell() {
        for &(class, row) in DESIGN {
            for &(state, column) in STATES {
                let a = action(state, class);
                assert_eq!(a, row[column], "{state:?} x {class:?}");
                // Census-only observations never come from the table.
                assert!(
                    !matches!(a, Graphics | Uncontained),
                    "{state:?} x {class:?}"
                );
            }
        }
    }

    /// The rule both reviews state: off a proven `Remapping`, nothing gets
    /// bus mastering except under J.c.'s arena rule or physically where no
    /// unit translates; on the refusing states, nothing at all.
    #[test]
    fn nothing_is_granted_on_a_refusing_state() {
        for &(class, _) in DESIGN {
            for state in [
                Isolation::Unreadable,
                Isolation::RemapFailed,
                Isolation::Unknown,
            ] {
                assert!(
                    !action(state, class).grants_bus_mastering(),
                    "{state:?} x {class:?}"
                );
            }
            for state in [Isolation::NotDriven, Isolation::NoIommu] {
                assert!(
                    !matches!(action(state, class), Fence | Identity | Blocked),
                    "{state:?} x {class:?} claims a domain no unit walks"
                );
            }
        }
    }

    #[test]
    fn each_action_has_its_own_line() {
        let all = [
            Fence,
            Identity,
            Physical,
            ArenaOnly,
            Blocked,
            Halted,
            Refuse,
            AsFirmware,
            QuiesceFailed,
            Graphics,
            Uncontained,
            BmeOff,
        ];
        for (i, a) in all.iter().enumerate() {
            assert!(a.line().starts_with("dma="), "{a:?}");
            for b in &all[i + 1..] {
                assert_ne!(a.line(), b.line());
            }
        }
        assert!(ArenaOnly.line().contains("not hardware-contained"));
        assert!(Refuse.line().contains("bus mastering off"));
    }

    /// Relay 707 F2/F3 and relay 725 N1: the sweep clears every function
    /// whose action says bus mastering off, which on a refusing state is
    /// everything but display, USB4 and the non-DMA deny-list (bridges,
    /// memory controllers, SMBus, the IOMMU function). The classes the old
    /// allow-list skipped (NPU 0x12, ISH/HECI 0x07, Thunderbolt 0x0880,
    /// LPSS 0x0c80) are cleared.
    #[test]
    fn the_sweep_is_a_deny_list() {
        let swept = |c: u8, s: u8, p: u8, v: u16, d: u16| {
            classify(c, s, p, v, d, false)
                .is_some_and(|k| action(Isolation::RemapFailed, k).sweeps())
        };
        assert!(swept(0x01, 0x06, 0x01, 0x8086, 0x2922)); // AHCI
        assert!(swept(0x01, 0x08, 0x02, 0x1b36, 0x0010)); // NVMe
        assert!(swept(0x01, 0x00, 0x00, 0x1af4, 0x1001)); // virtio-blk
        assert!(swept(0x01, 0x04, 0x00, 0x8086, 0x09ab)); // RAID (VMD)
        assert!(swept(0x02, 0x00, 0x00, 0x10ec, 0x8125)); // RTL8125
        assert!(swept(0x02, 0x80, 0x00, 0x8086, 0x272b)); // BE211
        assert!(swept(0x04, 0x03, 0x00, 0x8086, 0x2668)); // HD Audio
        assert!(swept(0x0c, 0x03, 0x30, 0x1b36, 0x000d)); // xHCI
        assert!(swept(0x0c, 0x03, 0x20, 0x8086, 0x24cd)); // EHCI
        assert!(swept(0x0d, 0x11, 0x00, 0x8087, 0x0aaa)); // wireless
        assert!(swept(0x12, 0x00, 0x00, 0x8086, 0x7d1d)); // NPU
        assert!(swept(0x07, 0x80, 0x00, 0x8086, 0x7e70)); // HECI
        assert!(swept(0x07, 0x00, 0x02, 0x1b36, 0x0002)); // pci-serial (the cell)
        assert!(swept(0x08, 0x80, 0x00, 0x8086, 0x7ec2)); // Thunderbolt NHI
        assert!(swept(0x0c, 0x80, 0x00, 0x8086, 0x7e78)); // LPSS
        assert!(swept(0x00, 0x00, 0x00, 0x1234, 0x0001)); // unclassified
        assert!(!swept(0x03, 0x00, 0x00, 0x8086, 0x7d51)); // display
        assert!(!swept(0x0c, 0x03, 0x40, 0x8086, 0x7ec4)); // USB4
        assert!(!swept(0x06, 0x04, 0x00, 0x8086, 0x7ecc)); // bridge
        assert!(!swept(0x06, 0x00, 0x00, 0x8086, 0x29c0)); // host bridge
        assert!(!swept(0x0c, 0x05, 0x00, 0x8086, 0x7e22)); // SMBus
        assert!(!swept(0x08, 0x06, 0x00, 0x1022, 0x1631)); // IOMMU function
        assert!(!swept(0x05, 0x00, 0x00, 0x1af4, 0x1110)); // memory controller
        assert_eq!(
            classify(0x12, 0x00, 0x00, 0x8086, 0x7d1d, false),
            Some(Class::Unclaimed)
        );
        assert_eq!(
            classify(0x07, 0x80, 0x00, 0x8086, 0x7e70, false),
            Some(Class::Unclaimed)
        );
        assert_eq!(
            classify(0x02, 0x00, 0x00, 0x10ec, 0x8125, true),
            Some(Class::Rtl8125 { opt_in: true })
        );
    }

    fn seen(class: Option<Class>, driver_built: bool, seen: Seen, bme: bool) -> Observed {
        Observed {
            class,
            driver_built,
            quiesce_failed: false,
            withheld: false,
            firmware_kept: false,
            seen,
            bme,
        }
    }

    /// Relay 725 N2: the census's `policy=` says what holds, not what the
    /// class alone would get.
    #[test]
    fn the_census_policy_says_what_holds() {
        let r = Isolation::Remapping;
        // A non-DMA function prints `-`.
        assert_eq!(
            census_policy(r, seen(None, true, Seen::Identity, false)),
            None
        );
        // The BE211 with no driver built: as firmware left it, not "fenced".
        let wifi = seen(Some(Class::Wifi), false, Seen::Identity, false);
        assert_eq!(census_policy(r, wifi), Some(AsFirmware));
        // A bound xHCI in the fence domain.
        let usb = seen(Some(Class::UsbBound), true, Seen::Fence, true);
        assert_eq!(census_policy(r, usb), Some(Fence));
        // An unbound xHCI in the blocked domain.
        let unbound = seen(Some(Class::UsbBound), true, Seen::Blocked, false);
        assert_eq!(census_policy(r, unbound), Some(Blocked));
        // A quiesce-failed xHCI: its own row, never "fenced".
        let failed = Observed {
            quiesce_failed: true,
            ..seen(Some(Class::UsbBound), true, Seen::Identity, false)
        };
        assert_eq!(census_policy(r, failed), Some(QuiesceFailed));
        // ...and with bus mastering stuck on: UNCONTAINED.
        let failed_on = Observed {
            bme: true,
            ..failed
        };
        assert_eq!(census_policy(r, failed_on), Some(Uncontained));
        // Relay 761: on boots with no identity domain the failed row makes
        // no domain claim (the census's domain= field says what holds).
        let failed_nd = Observed {
            seen: Seen::Untranslated,
            ..failed
        };
        assert_eq!(
            census_policy(Isolation::NotDriven, failed_nd),
            Some(QuiesceFailed)
        );
        assert!(!QuiesceFailed.line().contains("identity"));
        // A USB controller whose fence was refused (identity, bus mastering
        // off) is refused, not fenced.
        let refused = seen(Some(Class::UsbBound), true, Seen::Identity, false);
        assert_eq!(census_policy(r, refused), Some(Refuse));
        // The iGPU narrowed to the graphics domain.
        let gfx = seen(Some(Class::Display), true, Seen::Graphics, true);
        assert_eq!(census_policy(r, gfx), Some(Graphics));
        // A refusing state: storage with a stuck bit is UNCONTAINED; with it
        // off, refused; display keeps firmware's bit and says so.
        for state in [Isolation::Unreadable, Isolation::RemapFailed] {
            let stuck = seen(Some(Class::Storage), true, Seen::Untranslated, true);
            assert_eq!(census_policy(state, stuck), Some(Uncontained));
            let off = seen(Some(Class::Storage), true, Seen::Untranslated, false);
            assert_eq!(census_policy(state, off), Some(Refuse));
            let display = seen(Some(Class::Display), true, Seen::Untranslated, true);
            assert_eq!(census_policy(state, display), Some(AsFirmware));
        }
        // Relay 760 F6: a withheld EHCI blocked on Remapping; where the
        // re-point didn't hold, or no unit translates, only "bus mastering
        // off"; with it stuck on, UNCONTAINED.
        let ehci = Observed {
            withheld: true,
            ..seen(Some(Class::UsbBound), true, Seen::Blocked, false)
        };
        assert_eq!(census_policy(r, ehci), Some(Blocked));
        let ehci_identity = Observed {
            seen: Seen::Identity,
            ..ehci
        };
        assert_eq!(census_policy(r, ehci_identity), Some(BmeOff));
        let ehci_nd = Observed {
            seen: Seen::Untranslated,
            ..ehci
        };
        assert_eq!(census_policy(Isolation::NotDriven, ehci_nd), Some(BmeOff));
        let ehci_on = Observed {
            bme: true,
            ..ehci_nd
        };
        assert_eq!(
            census_policy(Isolation::NotDriven, ehci_on),
            Some(Uncontained)
        );
        // Relay 788 F6: a withheld controller whose take from firmware
        // didn't complete is never counted as contained, even blocked; with
        // its bit back on, UNCONTAINED.
        let kept = Observed {
            firmware_kept: true,
            ..ehci
        };
        assert_eq!(census_policy(r, kept), Some(FirmwareKept));
        assert!(FirmwareKept.sweeps() && !FirmwareKept.grants_bus_mastering());
        assert!(FirmwareKept.line().contains("not counted as contained"));
        let kept_on = Observed { bme: true, ..kept };
        assert_eq!(census_policy(r, kept_on), Some(Uncontained));
        // `firmware_kept` alone (not withheld) changes nothing.
        let not_withheld = Observed {
            withheld: false,
            ..kept
        };
        assert_eq!(census_policy(r, not_withheld), Some(Blocked));
        // No IOMMU we drive: storage physical, USB arena-only.
        let storage = seen(Some(Class::Storage), true, Seen::Untranslated, true);
        assert_eq!(census_policy(Isolation::NotDriven, storage), Some(Physical));
        let arena = seen(Some(Class::UsbBound), true, Seen::Untranslated, true);
        assert_eq!(census_policy(Isolation::NoIommu, arena), Some(ArenaOnly));
    }
}

/// OT-132 §4.1 (relay 788 F6): the config-space take from firmware.
#[cfg(all(test, feature = "vtd"))]
#[path = "../../../kernel/src/drivers/usb_firmware_logic.rs"]
mod usb_firmware_logic;

#[cfg(all(test, feature = "vtd"))]
mod firmware_take {
    use super::usb_firmware_logic::*;

    /// 256 bytes of config space, a log of every write, and firmware that
    /// releases the BIOS semaphore after `release_after` reads of it (never,
    /// if `None`) and SMI enables that stay set if `smi_stuck`.
    struct Fake {
        space: [u8; 256],
        writes: Vec<(u8, u8, u32)>,
        release_after: Option<u32>,
        reads_of_legsup: u32,
        legsup: u8,
        smi_stuck: bool,
    }

    impl Fake {
        fn new() -> Self {
            Fake {
                space: [0; 256],
                writes: Vec::new(),
                release_after: Some(2),
                reads_of_legsup: 0,
                legsup: 0,
                smi_stuck: false,
            }
        }
        fn put32(&mut self, o: u8, v: u32) {
            self.space[o as usize..o as usize + 4].copy_from_slice(&v.to_le_bytes());
        }
        fn get32(&self, o: u8) -> u32 {
            u32::from_le_bytes(self.space[o as usize..o as usize + 4].try_into().unwrap())
        }
    }

    impl ConfigRegs for Fake {
        fn read16(&mut self, o: u8) -> u16 {
            u16::from_le_bytes([self.space[o as usize], self.space[o as usize + 1]])
        }
        fn write16(&mut self, o: u8, v: u16) {
            self.writes.push((o, 2, v as u32));
            // UHCI LEGSUP: the status bits clear on 1, the enables take the
            // value (unless stuck).
            let old = self.read16(o);
            let mut new = (old & !(v & UHCI_LEGSUP_RWC)) & UHCI_LEGSUP_RWC;
            new |= v & !UHCI_LEGSUP_RWC;
            if self.smi_stuck {
                new |= old & UHCI_LEGSUP_ENABLES;
            }
            self.space[o as usize..o as usize + 2].copy_from_slice(&new.to_le_bytes());
        }
        fn read32(&mut self, o: u8) -> u32 {
            if o == self.legsup && self.legsup != 0 {
                self.reads_of_legsup += 1;
                let os = self.space[o as usize + 3] & 1 != 0;
                if os && self.release_after.is_some_and(|n| self.reads_of_legsup > n) {
                    self.space[o as usize + 2] &= !1;
                }
            }
            self.get32(o)
        }
        fn write32(&mut self, o: u8, v: u32) {
            self.writes.push((o, 4, v));
            if o == self.legsup + LEGCTLSTS_OFFSET && self.smi_stuck {
                let keep = self.get32(o) & LEGCTLSTS_ENABLES;
                self.put32(o, (v & !LEGCTLSTS_CHANGE_RWC) | keep);
            } else {
                self.put32(o, v & !LEGCTLSTS_CHANGE_RWC);
            }
        }
        fn write8(&mut self, o: u8, v: u8) {
            self.writes.push((o, 1, v as u32));
            self.space[o as usize] = v;
        }
        fn wait_until(&mut self, _ms: u64, done: &mut dyn FnMut(&mut Self) -> bool) -> bool {
            for _ in 0..8 {
                if done(self) {
                    return true;
                }
            }
            false
        }
    }

    /// An EHCI with one capability before the legacy one: EECP 0x60 (id
    /// 0x0a, next 0x68), USBLEGSUP at 0x68 with the BIOS semaphore set and
    /// SMI enables 0x003f in USBLEGCTLSTS.
    fn ehci() -> Fake {
        let mut f = Fake::new();
        f.put32(0x60, 0x0000_680a);
        f.put32(0x68, 0x0001_0001);
        f.put32(0x6c, 0x0000_003f);
        f.legsup = 0x68;
        f
    }

    #[test]
    fn ehci_handoff_writes_only_the_os_byte_and_clears_the_smis() {
        let mut f = ehci();
        let t = take_ehci(&mut f, 0x60);
        assert_eq!(
            t,
            Take::Ehci {
                at: 0x68,
                bios_before: true,
                released: true,
                smi_off: true
            }
        );
        assert!(t.taken());
        // The semaphore request is one byte at USBLEGSUP + 3, nothing wider
        // touches USBLEGSUP itself; the only dword write is USBLEGCTLSTS.
        assert_eq!(f.writes[0], (0x6b, 1, 1));
        assert!(f.writes.iter().all(|&(o, w, _)| !(o == 0x68 && w != 1)));
        assert_eq!(f.writes[1], (0x6c, 4, 0xe000_0000));
        assert_eq!(f.writes.len(), 2);
        assert_eq!(f.get32(0x68), 0x0100_0001);
    }

    #[test]
    fn ehci_firmware_that_keeps_it_is_reported_not_overridden() {
        let mut f = ehci();
        f.release_after = None;
        let t = take_ehci(&mut f, 0x60);
        assert!(matches!(
            t,
            Take::Ehci {
                released: false,
                smi_off: true,
                ..
            }
        ));
        assert!(!t.taken());
        // The BIOS semaphore is never written: still set.
        assert_eq!(f.get32(0x68) & LEGSUP_BIOS_OWNED, LEGSUP_BIOS_OWNED);
        assert!(t.line().contains("KEPT"));
    }

    #[test]
    fn ehci_smi_enables_that_stay_on_are_not_taken() {
        let mut f = ehci();
        f.smi_stuck = true;
        let t = take_ehci(&mut f, 0x60);
        assert!(matches!(
            t,
            Take::Ehci {
                released: true,
                smi_off: false,
                ..
            }
        ));
        assert!(!t.taken());
        assert!(t.line().contains("STILL-ON"));
    }

    #[test]
    fn ehci_chain_without_legacy_or_malformed() {
        let mut f = Fake::new();
        f.put32(0x60, 0x0000_000a);
        assert_eq!(take_ehci(&mut f, 0x60), Take::EhciNoLegacy);
        assert!(Take::EhciNoLegacy.taken());
        assert_eq!(take_ehci(&mut f, 0), Take::EhciNoLegacy);
        // A pointer back to itself, and one below 0x40: nothing written.
        let mut g = Fake::new();
        g.put32(0x60, 0x0000_600a);
        assert_eq!(take_ehci(&mut g, 0x60), Take::EhciUnknown);
        assert_eq!(take_ehci(&mut g, 0x20), Take::EhciUnknown);
        // A legacy capability at 0xfc: USBLEGCTLSTS would be past config
        // space (#209's extent rule), so nothing is written.
        g.put32(0xfc, 0x0000_0001);
        assert_eq!(take_ehci(&mut g, 0xfc), Take::EhciUnknown);
        // At 0xf8 the eight bytes fit.
        assert_eq!(find_legacy_cap(0xf8, |_| 0x0000_0001), LegacyCap::At(0xf8));
        assert!(g.writes.is_empty());
        assert!(!Take::EhciUnknown.taken());
    }

    #[test]
    fn uhci_legsup_enables_cleared_and_read_back() {
        let mut f = Fake::new();
        // PIRQ enable, the USB SMI enable and all four trap enables, and a
        // trap status bit pending.
        f.space[0xc0..0xc2].copy_from_slice(&(0x201fu16 | 0x0100).to_le_bytes());
        let t = take_uhci(&mut f);
        assert_eq!(t, Take::Uhci { smi_off: true });
        assert_eq!(f.writes, vec![(0xc0, 2, 0x8f00)]);
        assert_eq!(f.read16(0xc0) & (UHCI_LEGSUP_ENABLES | UHCI_LEGSUP_RWC), 0);
        let mut g = Fake::new();
        g.smi_stuck = true;
        g.space[0xc0..0xc2].copy_from_slice(&0x0010u16.to_le_bytes());
        assert_eq!(take_uhci(&mut g), Take::Uhci { smi_off: false });
    }

    #[test]
    fn ohci_is_never_taken_in_config_space() {
        assert!(!Take::Ohci.taken());
        assert!(Take::Ohci.line().contains("not in config space"));
        assert_eq!(Kind::from_prog_if(0x10), Some(Kind::Ohci));
        assert_eq!(Kind::from_prog_if(0x30), None);
        assert_eq!(Kind::from_prog_if(0x40), None);
    }

    #[test]
    fn the_verdict_counts_only_what_holds() {
        let w = Withheld {
            bdf: (0, 0x1d, 7),
            kind: Kind::Ehci,
            take: Take::EhciNoLegacy,
            off_early: true,
            before_vtd: true,
        };
        let in_force = Blocking {
            translating: true,
            entry_blocked: true,
            covered: true,
            confirmed: true,
        };
        assert!(in_force.in_force());
        assert_eq!(verdict(w, false, in_force), Verdict::Contained);
        // Relay 843 R4-1: each condition missing alone, with the take done
        // and both samples 0, is never "contained".
        for missing in [
            Blocking {
                translating: false,
                ..in_force
            },
            Blocking {
                entry_blocked: false,
                ..in_force
            },
            // A stored blocked entry for a requester no unit covers.
            Blocking {
                covered: false,
                ..in_force
            },
            // An update for it left unconfirmed.
            Blocking {
                confirmed: false,
                ..in_force
            },
            Blocking::NONE,
        ] {
            assert!(!missing.in_force(), "{missing:?}");
            assert_eq!(
                verdict(w, false, missing),
                Verdict::NotDriven,
                "{missing:?}"
            );
        }
        // The take not completed, with the blocked domain in force or not.
        let ohci = Withheld {
            kind: Kind::Ohci,
            take: Take::Ohci,
            ..w
        };
        assert_eq!(verdict(ohci, false, in_force), Verdict::FirmwareKept);
        assert_eq!(verdict(ohci, false, Blocking::NONE), Verdict::FirmwareKept);
        let kept = Withheld {
            take: Take::Ehci {
                at: 0x68,
                bios_before: true,
                released: false,
                smi_off: true,
            },
            ..w
        };
        assert_eq!(verdict(kept, false, in_force), Verdict::FirmwareKept);
        // Bus mastering on at the second sample, or the first clear didn't
        // hold: UNCONTAINED, whatever else holds.
        assert_eq!(verdict(w, true, in_force), Verdict::Uncontained);
        let stuck = Withheld {
            off_early: false,
            ..w
        };
        assert_eq!(verdict(stuck, false, in_force), Verdict::Uncontained);
        assert_eq!(verdict(ohci, true, Blocking::NONE), Verdict::Uncontained);
        assert!(
            Verdict::NotDriven
                .name()
                .starts_with("not driven by this kernel")
        );
        assert_eq!(Verdict::Uncontained.name(), "UNCONTAINED");
        assert!(
            Verdict::FirmwareKept
                .name()
                .contains("not counted as contained")
        );
        assert!(
            Verdict::Contained
                .name()
                .contains("blocked domain in force")
        );
        assert_eq!(
            [Kind::Uhci.name(), Kind::Ohci.name(), Kind::Ehci.name()],
            ["uhci", "ohci", "ehci"]
        );
    }
}

#[cfg(test)]
mod tests {
    use super::dma_isolation_logic::{
        Child, Isolation, NOTICE, PCI_CLASS_SYSTEM, PCI_SUBCLASS_IOMMU, Tables, decide,
        in_phys_range, tables_from,
    };

    const NONE: Tables = Tables {
        dmar: false,
        ivrs: false,
    };
    const DMAR: Tables = Tables {
        dmar: true,
        ivrs: false,
    };
    const IVRS: Tables = Tables {
        dmar: false,
        ivrs: true,
    };
    const BOTH: Tables = Tables {
        dmar: true,
        ivrs: true,
    };

    #[test]
    fn the_decision_table() {
        for vtd in [false, true] {
            for pci in [false, true] {
                // Unreadable tables never mean "no IOMMU".
                assert_eq!(decide(None, pci, vtd), Isolation::Unreadable);
                // An IVRS is an IOMMU we do not drive, DMAR or not.
                assert_eq!(decide(Some(IVRS), pci, vtd), Isolation::NotDriven);
                assert_eq!(decide(Some(BOTH), pci, vtd), Isolation::NotDriven);
            }
            // Only the absence of both tables and of an IOMMU PCI function is
            // "no IOMMU", whatever the build.
            assert_eq!(decide(Some(NONE), false, vtd), Isolation::NoIommu);
            // Review 489: an IOMMU PCI function (08h/06h) alone is an IOMMU
            // we don't drive, never "no IOMMU".
            assert_eq!(decide(Some(NONE), true, vtd), Isolation::NotDriven);
            assert_eq!(decide(Some(DMAR), true, vtd), Isolation::NotDriven);
        }
        // A DMAR is ours only when the VT-d driver is built (a compile-time
        // fact, review 488).
        assert_eq!(decide(Some(DMAR), false, true), Isolation::Remapping);
        assert_eq!(decide(Some(DMAR), false, false), Isolation::NotDriven);
        // PCI class 08h (base system peripheral) subclass 06h (IOMMU).
        assert_eq!((PCI_CLASS_SYSTEM, PCI_SUBCLASS_IOMMU), (0x08, 0x06));
    }

    fn child(sig: &[u8; 4], intact: bool) -> Child {
        Child {
            signature: *sig,
            intact,
        }
    }

    #[test]
    fn a_damaged_or_unreadable_child_makes_the_tables_unreadable() {
        // Review 489: a DMAR whose signature was damaged to "DMAX" fails its
        // checksum (the checksum covers the signature), so it is a damaged
        // child, not an unknown table: the machine is never "no IOMMU".
        let damaged_dmar = [
            child(b"FACP", true),
            child(b"DMAX", false),
            child(b"APIC", true),
        ];
        assert_eq!(tables_from(damaged_dmar), None);
        assert_eq!(
            decide(tables_from(damaged_dmar), false, true),
            Isolation::Unreadable
        );
        // An entry that can't be read at all (outside the physical width, a
        // header length out of range) is damaged the same way.
        assert_eq!(tables_from([child(&[0; 4], false)]), None);
        // A body-corrupt table that kept its "DMAR" signature: damaged too, not
        // counted as present.
        assert_eq!(
            tables_from([child(b"FACP", true), child(b"DMAR", false)]),
            None
        );
    }

    #[test]
    fn a_child_outside_the_physical_width_is_never_read() {
        // Review 489 re-check (Chad): a child entry of 1 << 51 on a CPU with
        // 48 physical address bits is out of range before any byte is read,
        // so the walk marks it damaged and the tables are unreadable.
        assert!(!in_phys_range(1 << 51, 36, 48));
        assert!(!in_phys_range((1 << 48) - 35, 36, 48)); // its last byte past the width
        assert!(in_phys_range((1 << 48) - 36, 36, 48)); // ends exactly at the width
        assert!(in_phys_range(0x7FE1_4000, 0x100, 48)); // a usual table address
        assert!(!in_phys_range(0, 36, 48)); // zero is never a table
        assert!(!in_phys_range(u64::MAX - 10, 36, 52)); // no overflow
        // The walk's outcome for his XSDT: the out-of-width entry, then a valid FADT.
        let walk = [child(&[0; 4], false), child(b"FACP", true)];
        assert_eq!(tables_from(walk), None);
        assert_eq!(
            decide(tables_from(walk), false, true),
            Isolation::Unreadable
        );
    }

    #[test]
    fn no_intact_fadt_means_unreadable() {
        // The FADT is found in the same checked walk; a root without one (or
        // with a damaged one) is not an ACPI system we can judge.
        assert_eq!(tables_from([child(b"APIC", true)]), None);
        assert_eq!(
            tables_from([child(b"FACP", false), child(b"APIC", true)]),
            None
        );
    }

    #[test]
    fn intact_children_say_which_iommu_tables_exist() {
        let t = |c: &[Child]| tables_from(c.iter().copied());
        assert_eq!(t(&[child(b"FACP", true), child(b"APIC", true)]), Some(NONE));
        assert_eq!(t(&[child(b"FACP", true), child(b"DMAR", true)]), Some(DMAR));
        assert_eq!(t(&[child(b"IVRS", true), child(b"FACP", true)]), Some(IVRS));
        assert_eq!(
            t(&[
                child(b"DMAR", true),
                child(b"IVRS", true),
                child(b"FACP", true)
            ]),
            Some(BOTH)
        );
        // A DMAR the firmware cleanly left out of the root is absence: the
        // firmware is in the trusted base (stated in the module docs).
        assert_eq!(
            decide(t(&[child(b"FACP", true)]), false, true),
            Isolation::NoIommu
        );
    }

    #[test]
    fn no_iommu_and_not_driven_allow_the_arena_alone_and_raise_the_notice() {
        for &s in ALL {
            // J.c., 2026-12-05: an IOMMU this kernel does not drive runs
            // like no IOMMU. Remapping, unreadable and unknown never do.
            let arena = matches!(s, Isolation::NoIommu | Isolation::NotDriven);
            assert_eq!(s.arena_only_allowed(), arena, "{s:?}");
            assert_eq!(s.needs_notice(), arena, "{s:?}");
        }
    }

    /// Every state this build has (relay 706 F11: `RemapFailed` on a VT-d
    /// build).
    const ALL: &[Isolation] = &[
        Isolation::Unknown,
        Isolation::Remapping,
        Isolation::NoIommu,
        Isolation::NotDriven,
        Isolation::Unreadable,
        #[cfg(feature = "vtd")]
        Isolation::RemapFailed,
    ];

    #[test]
    fn codes_round_trip_and_unknown_bytes_are_unknown() {
        for &s in ALL {
            assert_eq!(Isolation::from_code(s.code()), s);
        }
        assert_eq!(Isolation::from_code(0), Isolation::Unknown);
        // Relay 706 F11: code 5 is `RemapFailed` on a VT-d build, unknown
        // otherwise.
        #[cfg(feature = "vtd")]
        assert_eq!(Isolation::from_code(5), Isolation::RemapFailed);
        #[cfg(not(feature = "vtd"))]
        assert_eq!(Isolation::from_code(5), Isolation::Unknown);
        assert_eq!(Isolation::from_code(6), Isolation::Unknown);
        assert_eq!(Isolation::from_code(0xff), Isolation::Unknown);
        assert_eq!(Isolation::NoIommu.name(), "no-iommu");
        assert_eq!(Isolation::NotDriven.name(), "iommu-not-driven");
    }

    #[test]
    fn the_notice_says_it_plainly() {
        assert!(NOTICE.starts_with("this machine can't isolate devices from memory"));
        assert!(NOTICE.contains("fenced arena"));
    }
}
