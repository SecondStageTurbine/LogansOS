// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/drivers/dma_isolation_logic.rs` (OT-123): the
//! device-isolation decision from the firmware tables, J.c.'s rule of
//! 2026-12-04 (`CLAUDE.md` I-14). The real module is mounted through `#[path]`.
//! Every row of the decision table is asserted, with and without `vtd`.

#[cfg(test)]
#[path = "../../../kernel/src/drivers/dma_isolation_logic.rs"]
mod dma_isolation_logic;

#[cfg(test)]
mod tests {
    use super::dma_isolation_logic::{Isolation, NOTICE, Tables, decide};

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
            // Unreadable tables never mean "no IOMMU".
            assert_eq!(decide(None, vtd), Isolation::Unreadable);
            // An IVRS is an IOMMU we do not drive, DMAR or not.
            assert_eq!(decide(Some(IVRS), vtd), Isolation::NotDriven);
            assert_eq!(decide(Some(BOTH), vtd), Isolation::NotDriven);
            // Only the absence of both tables is "no IOMMU", whatever the build.
            assert_eq!(decide(Some(NONE), vtd), Isolation::NoIommu);
        }
        // A DMAR is ours only when the VT-d driver is built.
        assert_eq!(decide(Some(DMAR), true), Isolation::Remapping);
        assert_eq!(decide(Some(DMAR), false), Isolation::NotDriven);
    }

    #[test]
    fn only_no_iommu_allows_the_arena_alone_and_raises_the_notice() {
        let all = [
            Isolation::Unknown,
            Isolation::Remapping,
            Isolation::NoIommu,
            Isolation::NotDriven,
            Isolation::Unreadable,
        ];
        for s in all {
            let no = s == Isolation::NoIommu;
            assert_eq!(s.arena_only_allowed(), no, "{s:?}");
            assert_eq!(s.needs_notice(), no, "{s:?}");
        }
    }

    #[test]
    fn codes_round_trip_and_unknown_bytes_are_unknown() {
        for s in [
            Isolation::Unknown,
            Isolation::Remapping,
            Isolation::NoIommu,
            Isolation::NotDriven,
            Isolation::Unreadable,
        ] {
            assert_eq!(Isolation::from_code(s.code()), s);
        }
        assert_eq!(Isolation::from_code(0), Isolation::Unknown);
        assert_eq!(Isolation::from_code(5), Isolation::Unknown);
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
