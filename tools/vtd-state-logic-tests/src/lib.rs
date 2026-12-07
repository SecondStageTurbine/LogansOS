// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/drivers/iommu/vtd_state_logic.rs` (OT-132): every
//! row of the design's §3 table, the §3.1 capability intersection, "proven
//! off", both §4.4 completion contracts (an `IAIG = 0` result and each `FSTS`
//! error bit included) and the §4.3 rollback decision on each unit position.
//! Register values are built by hand from the specification's bit positions,
//! independent of the module's own field readers.

#[cfg(test)]
#[path = "../../../kernel/src/drivers/iommu/vtd_state_logic.rs"]
mod vtd_state_logic;

#[cfg(test)]
#[path = "../../../kernel/src/acpi/dmar_logic.rs"]
#[allow(dead_code)]
mod dmar_logic;

#[cfg(test)]
#[path = "../../../kernel/src/acpi/dmar_scope_logic.rs"]
mod dmar_scope_logic;

#[cfg(test)]
mod scopes;

#[cfg(test)]
#[path = "../../../kernel/src/drivers/usb/quiesce_logic.rs"]
#[allow(dead_code)]
mod quiesce_logic;

#[cfg(test)]
mod quiesce;

#[cfg(test)]
mod tests {
    use super::vtd_state_logic::*;

    /// A `CAP` value: `SAGAW` at 12:8, `MGAW - 1` at 21:16, 1 GiB pages at 35.
    fn cap(sagaw: u64, mgaw: u64, pages_1g: bool) -> u64 {
        (sagaw << 8) | ((mgaw - 1) << 16) | ((pages_1g as u64) << 35)
    }

    /// A unit with 39- and 48-bit walks, 48-bit MGAW, 1 GiB pages, coherent.
    fn good(ver_major: u32) -> UnitCaps {
        UnitCaps {
            ver: ver_major << 4,
            cap: cap(0b0_0110, 48, true),
            ecap: 0b11,
        }
    }

    #[test]
    fn field_readers_match_hand_laid_values() {
        let c = cap(0b0_0110, 48, true) | (1 << 55) | (1 << 54);
        assert_eq!(c, 0x00c0_0008_002f_0600);
        assert_eq!(cap_sagaw(c), 0b0_0110);
        assert_eq!(cap_mgaw_bits(c), 48);
        assert!(cap_1g_pages(c));
        assert_eq!(cap_drain(c), (true, true));
        assert_eq!(ver_major(0x0000_0010), 1);
        assert_eq!(ver_major(0x0000_0060), 6);
        assert!(ecap_coherent(0b01) && !ecap_qi(0b01));
        assert!(ecap_qi(0b10) && !ecap_coherent(0b10));
        // CAIG 01b at 60:59, IAIG 01b at 58:57.
        assert_eq!(ccmd_caig(0x0800_0000_0000_0000), GRANULARITY_GLOBAL);
        assert_eq!(iotlb_iaig(0x0200_0000_0000_0000), GRANULARITY_GLOBAL);
        assert_eq!(FSTS_INVALIDATION_ERRORS, 0x70);
    }

    #[test]
    fn interface_by_version() {
        assert_eq!(interface(good(1)), Some(Interface::Register));
        assert_eq!(interface(good(5)), Some(Interface::Register));
        assert_eq!(interface(good(6)), Some(Interface::Queued));
        let no_qi = UnitCaps {
            ecap: 0b01,
            ..good(6)
        };
        assert_eq!(interface(no_qi), None);
        // Below 6, registers are used even when QI is offered.
        assert_eq!(
            interface(UnitCaps {
                ecap: 0b11,
                ..good(5)
            }),
            Some(Interface::Register)
        );
    }

    #[test]
    fn intersection_of_several_units() {
        let a = good(1);
        let b = UnitCaps {
            cap: cap(0b0_0010, 39, true),
            ecap: 0b10,
            ..good(1)
        };
        assert_eq!(
            intersect(&[a, b]),
            Ok(Common {
                sagaw: 0b0_0010,
                flush_tables: true
            })
        );
        assert_eq!(
            intersect(&[a, a]),
            Ok(Common {
                sagaw: 0b0_0110,
                flush_tables: false
            })
        );
        assert_eq!(intersect(&[]), Err((Unsupported::NoUnits, 0)));
        // Unit 1 offers only 48-bit walks: the intersection loses 39.
        let only48 = UnitCaps {
            cap: cap(0b0_0100, 48, true),
            ..good(1)
        };
        assert_eq!(intersect(&[a, only48]), Err((Unsupported::Sagaw, 1)));
        let no1g = UnitCaps {
            cap: cap(0b0_0110, 48, false),
            ..good(1)
        };
        assert_eq!(intersect(&[a, a, no1g]), Err((Unsupported::Pages1G, 2)));
        let narrow = UnitCaps {
            cap: cap(0b0_0110, 38, true),
            ..good(1)
        };
        assert_eq!(intersect(&[narrow, a]), Err((Unsupported::Mgaw, 0)));
        let v6_no_qi = UnitCaps {
            ecap: 0b01,
            ..good(6)
        };
        assert_eq!(
            intersect(&[a, v6_no_qi]),
            Err((Unsupported::Invalidation, 1))
        );
        assert_eq!(Unsupported::Invalidation.name(), "invalidation");
        assert_eq!(Unsupported::RmrrRange.name(), "rmrr-range");
        assert_eq!(Unsupported::RmrrAboveIdentity.name(), "rmrr-above-identity");
        assert_eq!(Unsupported::Segment.name(), "segment");
        assert_eq!(Unsupported::FbAboveIdentity.name(), "fb-above-identity");
        assert_eq!(Unsupported::TooManyUnits.name(), "too-many-units");
        assert_eq!(Unsupported::FbUnknown.name(), "fb-unknown");
    }

    const OFF: UnitReadback = UnitReadback {
        gsts: [GSTS_RTPS, GSTS_RTPS],
        gcmd_shadow: 0,
        pmen: 0,
    };

    #[test]
    fn proven_off_needs_every_condition() {
        assert!(proven_off(OFF));
        assert!(proven_off(UnitReadback {
            gsts: [0, 0],
            ..OFF
        }));
        // QI left enabled on purpose, matching the shadow: still off.
        let qi = UnitReadback {
            gsts: [GSTS_QIES, GSTS_QIES],
            gcmd_shadow: GSTS_QIES,
            pmen: 0,
        };
        assert!(proven_off(qi));
        // TES on either read.
        assert_eq!(
            left_on(UnitReadback {
                gsts: [GSTS_TES, 0],
                ..OFF
            }),
            Some(LeftOn::Translation)
        );
        assert_eq!(
            left_on(UnitReadback {
                gsts: [0, GSTS_TES],
                ..OFF
            }),
            Some(LeftOn::Translation)
        );
        // The shadow still asks for TE (a disable that was never written).
        assert_eq!(
            left_on(UnitReadback {
                gcmd_shadow: GSTS_TES,
                ..OFF
            }),
            Some(LeftOn::Command)
        );
        // QIES doesn't match the shadow, or flips between reads.
        assert_eq!(
            left_on(UnitReadback {
                gsts: [GSTS_QIES, GSTS_QIES],
                ..OFF
            }),
            Some(LeftOn::Command)
        );
        assert_eq!(
            left_on(UnitReadback {
                gsts: [GSTS_RTPS, 0],
                ..OFF
            }),
            Some(LeftOn::Command)
        );
        // A protected region still on, or its enable still set.
        assert_eq!(
            left_on(UnitReadback {
                pmen: PMEN_PRS,
                ..OFF
            }),
            Some(LeftOn::Pmr)
        );
        assert_eq!(
            left_on(UnitReadback {
                pmen: PMEN_EPM,
                ..OFF
            }),
            Some(LeftOn::Pmr)
        );
        assert_eq!(left_on(OFF), None);
    }

    #[test]
    fn every_row_of_the_state_table() {
        let on = UnitReadback {
            gsts: [GSTS_TES, GSTS_TES],
            ..OFF
        };
        let any = Init::Enabled;
        assert_eq!(
            outcome(TableClass::None, any, &[]),
            (State::NoIommu, Reason::NoIommuTable)
        );
        assert_eq!(
            outcome(TableClass::Unreadable, any, &[]),
            (State::Unreadable, Reason::TablesUnreadable)
        );
        assert_eq!(
            outcome(TableClass::Amd, any, &[]),
            (State::NotDriven, Reason::AmdViNotDriven)
        );
        // The table class wins over anything init reports: a damaged table is
        // never relabelled.
        assert_eq!(
            outcome(TableClass::Unreadable, Init::Alloc, &[on]),
            (State::Unreadable, Reason::TablesUnreadable)
        );
        // Incompatible units or an allocation failure, every unit off.
        let u = Init::Unsupported(Unsupported::Sagaw, 1);
        assert_eq!(
            outcome(TableClass::Dmar, u, &[OFF, OFF]),
            (State::NotDriven, Reason::Unsupported(Unsupported::Sagaw, 1))
        );
        // Relay 707 F12: no framebuffer response aborts before TE as well.
        let fb = Init::Unsupported(Unsupported::FbUnknown, 0);
        assert_eq!(
            outcome(TableClass::Dmar, fb, &[OFF]),
            (
                State::NotDriven,
                Reason::Unsupported(Unsupported::FbUnknown, 0)
            )
        );
        assert_eq!(
            outcome(TableClass::Dmar, Init::Alloc, &[OFF]),
            (State::NotDriven, Reason::Alloc)
        );
        assert_eq!(
            outcome(TableClass::Dmar, Init::RmrrConflict, &[OFF]),
            (State::Unreadable, Reason::RmrrConflict)
        );
        for step in [
            Step::RootPointer,
            Step::Qi,
            Step::Invalidate,
            Step::Enable,
            Step::Pmr,
        ] {
            assert_eq!(
                outcome(TableClass::Dmar, Init::StartupFailed(step), &[OFF, OFF]),
                (State::NotDriven, Reason::StartupFailed(step))
            );
            // The same failure with unit 1 not proven off.
            assert_eq!(
                outcome(TableClass::Dmar, Init::StartupFailed(step), &[OFF, on]),
                (
                    State::RemapFailed,
                    Reason::RemapFailed(1, LeftOn::Translation)
                )
            );
        }
        // A pre-TE failure that left a unit on is RemapFailed too.
        assert_eq!(
            outcome(
                TableClass::Dmar,
                Init::Alloc,
                &[UnitReadback {
                    pmen: PMEN_PRS,
                    ..OFF
                }]
            ),
            (State::RemapFailed, Reason::RemapFailed(0, LeftOn::Pmr))
        );
        // Firmware translation that wouldn't clear.
        assert_eq!(
            outcome(TableClass::Dmar, Init::FirmwareTranslation(0), &[on]),
            (
                State::RemapFailed,
                Reason::RemapFailed(0, LeftOn::Translation)
            )
        );
        assert_eq!(
            outcome(TableClass::Dmar, Init::FirmwareTranslation(2), &[OFF]),
            (
                State::RemapFailed,
                Reason::RemapFailed(2, LeftOn::Translation)
            )
        );
        assert_eq!(
            outcome(TableClass::Dmar, Init::Enabled, &[on, on]),
            (State::Remapping, Reason::None)
        );
        // The run image's comparison entries: NotDriven when every unit is
        // off, RemapFailed when one isn't (a skip never hides a live unit).
        for skip in [Skip::Preflight, Skip::Disabled] {
            assert_eq!(
                outcome(TableClass::Dmar, Init::Skipped(skip), &[OFF]),
                (State::NotDriven, Reason::Skipped(skip))
            );
            assert_eq!(
                outcome(TableClass::Dmar, Init::Skipped(skip), &[on]),
                (
                    State::RemapFailed,
                    Reason::RemapFailed(0, LeftOn::Translation)
                )
            );
        }
        assert_eq!(Skip::Preflight.name(), "preflight-only");
        assert_eq!(Skip::Disabled.name(), "disabled-at-boot");
        assert_eq!(Step::Pmr.name(), "pmr");
        assert_eq!(LeftOn::Command.name(), "command");
    }

    #[test]
    fn register_completion() {
        let ccmd_global = 0b01u64 << 59;
        assert_eq!(register_context_done(ccmd_global, true), Completion::Done);
        assert_eq!(
            register_context_done(ccmd_global, false),
            Completion::Timeout
        );
        assert_eq!(
            register_context_done(ccmd_global | 1 << 63, true),
            Completion::Timeout
        );
        assert_eq!(register_context_done(0b10 << 59, true), Completion::Error);
        assert_eq!(register_context_done(0, true), Completion::Error);
        let iotlb_global = 0b01u64 << 57;
        assert_eq!(register_iotlb_done(iotlb_global, true), Completion::Done);
        assert_eq!(
            register_iotlb_done(0, true),
            Completion::Error,
            "IAIG = 0: not performed"
        );
        assert_eq!(register_iotlb_done(0b10 << 57, true), Completion::Error);
        assert_eq!(
            register_iotlb_done(iotlb_global | 1 << 63, true),
            Completion::Timeout
        );
        assert_eq!(
            register_iotlb_done(iotlb_global, false),
            Completion::Timeout
        );
    }

    #[test]
    fn queued_completion() {
        assert_eq!(queued_done(true, 0), Completion::Done);
        assert_eq!(queued_done(false, 0), Completion::Timeout);
        for bit in [FSTS_IQE, FSTS_ICE, FSTS_ITE] {
            assert_eq!(queued_done(true, bit), Completion::Error);
            assert_eq!(queued_done(false, bit), Completion::Error);
        }
        // Fault bits outside the invalidation errors don't fail a round.
        assert_eq!(queued_done(true, 0b11), Completion::Done);
    }

    #[test]
    fn worse_of_two() {
        use Completion::*;
        assert_eq!(worse(Done, Done), Done);
        assert_eq!(worse(Done, Timeout), Timeout);
        assert_eq!(worse(Error, Done), Error);
        assert_eq!(worse(Timeout, Error), Error);
        assert_eq!(worse(Timeout, Timeout), Timeout);
    }

    #[test]
    fn repoint_rollback_on_every_unit_position() {
        use Completion::*;
        let ok3 = [Done, Done, Done];
        assert_eq!(repoint_result(&ok3, &ok3, &[]), Repoint::Ok);
        for k in 0..3 {
            for kind in [Timeout, Error] {
                let mut bad = ok3;
                bad[k] = kind;
                // Round 1 fails on unit k: round 2 never runs.
                assert_eq!(
                    repoint_result(&bad, &[], &ok3),
                    Repoint::Refused(Round::One)
                );
                // Round 2 fails on unit k.
                assert_eq!(
                    repoint_result(&ok3, &bad, &ok3),
                    Repoint::Refused(Round::Two)
                );
                // The cleanup round fails on unit k, after either round.
                assert_eq!(
                    repoint_result(&bad, &[], &bad),
                    Repoint::Unconfirmed(Round::One, k)
                );
                assert_eq!(
                    repoint_result(&ok3, &bad, &bad),
                    Repoint::Unconfirmed(Round::Two, k)
                );
            }
        }
        // A failure with no cleanup round reported is never a clean refusal.
        assert_eq!(
            repoint_result(&[Timeout], &[], &[]),
            Repoint::Unconfirmed(Round::One, 0)
        );
        // An empty round is not a completed round.
        assert_eq!(repoint_result(&[], &[], &ok3), Repoint::Refused(Round::One));
    }

    /// Relay 707 F6: a unit on any segment but 0 (or one whose segment
    /// couldn't be read) aborts before TE; the old init enabled it.
    #[test]
    fn every_unit_must_be_on_segment_zero() {
        use super::vtd_state_logic::segments_supported;
        assert_eq!(segments_supported(&[Some(0)]), Ok(()));
        assert_eq!(segments_supported(&[Some(0), Some(0)]), Ok(()));
        assert_eq!(segments_supported(&[Some(0), Some(1)]), Err(1));
        assert_eq!(segments_supported(&[None, Some(0)]), Err(0));
        assert_eq!(segments_supported(&[]), Ok(()));
    }

    /// Relay 707 F9: PRS clear with EPM still set is not "PMRs off" (the old
    /// `clear_pmr` returned true on it).
    #[test]
    fn pmrs_off_needs_both_bits_clear() {
        use super::vtd_state_logic::{PMEN_EPM, PMEN_PRS, pmr_off};
        assert!(pmr_off(0));
        assert!(!pmr_off(PMEN_EPM));
        assert!(!pmr_off(PMEN_PRS));
        assert!(!pmr_off(PMEN_EPM | PMEN_PRS));
    }
}
