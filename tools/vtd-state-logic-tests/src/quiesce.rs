// SPDX-License-Identifier: MPL-2.0
//! The early USB quiesce's decisions (OT-132 §4.1; relay 706 F7).

use crate::quiesce_logic::*;

#[test]
fn an_incomplete_capability_walk_is_no_evidence() {
    // The walk left the window before it found a legacy capability: Q2 and
    // Q3 can't be skipped as "absent".
    assert_eq!(legacy_evidence(false, None), Err(Step::Handoff));
    assert_eq!(legacy_evidence(false, Some(0x500)), Err(Step::Handoff));
    assert_eq!(legacy_evidence(true, None), Ok(None));
    assert_eq!(legacy_evidence(true, Some(0x500)), Ok(Some(0x500)));
}

#[test]
fn an_all_ones_status_proves_no_halt() {
    assert_eq!(halted(u32::MAX), None);
    assert_eq!(halted(0x1), Some(true));
    assert_eq!(halted(0x0), Some(false));
    assert!(unreadable(u32::MAX) && !unreadable(0xffff_fffe));
}

#[test]
fn outcomes() {
    // A failed step with bus mastering cleared is quiesce-failed, never
    // quiesced; bus mastering that won't clear, or an all-ones COMMAND, is
    // uncontained whatever else happened.
    let ok_cmd = CMD_MEMORY;
    assert_eq!(
        outcome(
            Some(Step::Handoff),
            Handoff::NoLegacyCap,
            ok_cmd,
            true,
            true
        ),
        Outcome::Failed(Step::Handoff)
    );
    assert_eq!(
        outcome(None, Handoff::Forced, ok_cmd, true, true),
        Outcome::Quiesced(Handoff::Forced)
    );
    assert_eq!(
        outcome(None, Handoff::OsOwned, ok_cmd | CMD_BUS_MASTER, true, true),
        Outcome::Uncontained
    );
    assert_eq!(
        outcome(Some(Step::Halt), Handoff::OsOwned, 0xffff, true, true),
        Outcome::Uncontained
    );
    assert_eq!(
        outcome(None, Handoff::OsOwned, ok_cmd, false, true),
        Outcome::Failed(Step::Bme)
    );
    assert_eq!(
        q5_command(CMD_MEMORY | CMD_BUS_MASTER),
        CMD_MEMORY | CMD_INTX_DISABLE
    );
}
