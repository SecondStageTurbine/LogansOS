// SPDX-License-Identifier: MPL-2.0
//! Whether a log line must be staged (OT-83 F1, CP-71; relay 1021 R3.1).
//!
//! Pure and dependency-free so the host tests in
//! `tools/irq-window-logic-tests` mount it unchanged.

/// Decide whether this line goes to the stage-only path.
///
/// - `mask` is `STAGE_ONLY_CPUS`: one bit per CPU inside a stage-only section.
/// - `gs_ready` is whether this CPU's id may be read from GS.
/// - `own_bit` reads this CPU's bit. It is called only when `mask != 0` and
///   `gs_ready`, so it never touches GS while GS is unknown or before boot
///   wired it.
///
/// With no CPU in a section, nothing is staged. With a section open and GS
/// readable, the line is staged only on a CPU in the section. With a section
/// open and GS **not** readable, the line is staged: this CPU may be the one in
/// the section, and the stage path never waits and never does block I/O, so
/// staging is safe on any CPU, while the normal path would block and flush on
/// a CPU the section forbids it on.
pub fn must_stage(mask: u64, gs_ready: bool, own_bit: impl FnOnce() -> u64) -> bool {
    if mask == 0 {
        return false;
    }
    if !gs_ready {
        return true;
    }
    mask & own_bit() != 0
}
