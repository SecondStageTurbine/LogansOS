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
    use super::vtd_policy_logic::{Action, Action::*, Class, action, classify};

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
        (Class::Usb4, [AsFirmware, AsFirmware, AsFirmware]),
        (Class::Rtl8125 { opt_in: false }, [Fence, Refuse, Refuse]),
        (Class::Rtl8125 { opt_in: true }, [Fence, ArenaOnly, Refuse]),
        (Class::Wifi, [Fence, ArenaOnly, Refuse]),
        (Class::Paravirtual, [Identity, Physical, Refuse]),
        (Class::Storage, [Identity, Physical, Refuse]),
        (Class::Display, [Identity, Physical, AsFirmware]),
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
                assert_eq!(action(state, class), row[column], "{state:?} x {class:?}");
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
            Fence, Identity, Physical, ArenaOnly, Blocked, Halted, Refuse, AsFirmware,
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

    /// Relay 707 F2/F3: the sweep's classes (it clears what the refusing
    /// column says `Refuse`): storage, network, audio, USB host and
    /// unclaimed DMA classes; never a bridge, display or USB4 router.
    #[test]
    fn classify_feeds_the_sweep() {
        let refused = |c: u8, s: u8, p: u8, v: u16, d: u16| {
            classify(c, s, p, v, d, false)
                .is_some_and(|k| action(Isolation::RemapFailed, k) == Refuse)
        };
        assert!(refused(0x01, 0x06, 0x01, 0x8086, 0x2922)); // AHCI
        assert!(refused(0x01, 0x08, 0x02, 0x1b36, 0x0010)); // NVMe
        assert!(refused(0x01, 0x00, 0x00, 0x1af4, 0x1001)); // virtio-blk
        assert!(refused(0x02, 0x00, 0x00, 0x10ec, 0x8125)); // RTL8125
        assert!(refused(0x02, 0x80, 0x00, 0x8086, 0x272b)); // BE211
        assert!(refused(0x04, 0x03, 0x00, 0x8086, 0x2668)); // HD Audio
        assert!(refused(0x0c, 0x03, 0x30, 0x1b36, 0x000d)); // xHCI
        assert!(refused(0x0c, 0x03, 0x20, 0x8086, 0x24cd)); // EHCI
        assert!(refused(0x0d, 0x11, 0x00, 0x8087, 0x0aaa)); // wireless
        assert!(!refused(0x03, 0x00, 0x00, 0x8086, 0x7d51)); // display
        assert!(!refused(0x0c, 0x03, 0x40, 0x8086, 0x7ec4)); // USB4
        assert!(!refused(0x06, 0x04, 0x00, 0x8086, 0x7ecc)); // bridge
        assert!(!refused(0x06, 0x00, 0x00, 0x8086, 0x29c0)); // host bridge
        assert!(!refused(0x0c, 0x05, 0x00, 0x8086, 0x7e22)); // SMBus
        assert_eq!(
            classify(0x02, 0x00, 0x00, 0x10ec, 0x8125, true),
            Some(Class::Rtl8125 { opt_in: true })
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
