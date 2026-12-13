// SPDX-License-Identifier: MPL-2.0
//! K0, the holder rule (docs/THINK-2026-12-07-netdial-holder-rule.md §2):
//! which module may give a dial capability (`NetDial`) to which, and whether
//! the recipient's copy keeps `GRANT`.
//!
//! Pure, with no kernel types, so the host tests (`action-logic-tests`) pin
//! the table exactly. A module is the exact path of the boot-module entry the
//! kernel loaded the process from (`Process::module`); `None` is a process
//! not started from a resolved entry (`ModuleIdentity::Unknown`), which
//! matches no row.

/// How the capability moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    /// Spawn inheritance: the donor spawns the recipient with it.
    Spawn,
    /// `SYS_GRANT` / `SYS_TRY_GRANT`, completed by `complete_grant`.
    Grant,
}

/// The table's answer for one transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Allowed; the recipient's copy keeps `GRANT` only if `keep_grant`.
    Allow {
        keep_grant: bool,
    },
    Refuse,
}

/// One allowed transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: Path,
    pub donor: &'static str,
    pub recipient: &'static str,
    pub keep_grant: bool,
    /// Compiled only into `neo-test` kernels (the fixtures' row).
    pub test_only: bool,
}

pub const INIT: &str = "/modules/neo-init";
pub const SHELL: &str = "/modules/neo-shell";
pub const ARTHUR: &str = "/modules/neo-arthur";
pub const FETCH_BROKER: &str = "/modules/neo-fetch-broker";
pub const WORKER: &str = "/modules/neo-worker";

/// The whole table (THINK §2). Adding a holder is adding a row here, and the
/// host test that pins this list must change with it (THINK §4).
pub const ROWS: [Row; 4] = [
    // 1: the shell derives per-host scopes and grants them to Arthur.
    Row {
        path: Path::Spawn,
        donor: INIT,
        recipient: SHELL,
        keep_grant: true,
        test_only: false,
    },
    // 2: Arthur's approved network grants; Arthur passes nothing on.
    Row {
        path: Path::Grant,
        donor: SHELL,
        recipient: ARTHUR,
        keep_grant: false,
        test_only: false,
    },
    // 3: D2, the broker serves one content process and never holds a
    // delegable dial capability.
    Row {
        path: Path::Spawn,
        donor: INIT,
        recipient: FETCH_BROKER,
        keep_grant: false,
        test_only: false,
    },
    // 4: the HTTPS and TCP fixtures (test-only).
    Row {
        path: Path::Spawn,
        donor: INIT,
        recipient: WORKER,
        keep_grant: false,
        test_only: true,
    },
];

/// The rows a kernel compiles: the test-only row only with `test_rows`
/// (`cfg!(feature = "neo-test")`).
pub fn rows(test_rows: bool) -> impl Iterator<Item = &'static Row> {
    ROWS.iter().filter(move |r| test_rows || !r.test_only)
}

/// The full check, where both ends are known: spawn (the caller and the
/// resolved child entry) and `complete_grant` (both processes pinned).
/// `Unknown` (`None`) on either side matches no row.
pub fn decide(
    path: Path,
    donor: Option<&str>,
    recipient: Option<&str>,
    test_rows: bool,
) -> Decision {
    let (Some(donor), Some(recipient)) = (donor, recipient) else {
        return Decision::Refuse;
    };
    rows(test_rows)
        .find(|r| r.path == path && r.donor == donor && r.recipient == recipient)
        .map_or(Decision::Refuse, |r| Decision::Allow {
            keep_grant: r.keep_grant,
        })
}

/// The grant syscalls' half (THINK §2): they know the donor but not the
/// recipient (whoever calls `SYS_RECV_GRANT` later), so they ask only
/// whether the donor gives by `Grant` in any row. `complete_grant` then
/// checks the pair.
pub fn donor_may_grant(donor: Option<&str>, test_rows: bool) -> bool {
    let Some(donor) = donor else {
        return false;
    };
    rows(test_rows).any(|r| r.path == Path::Grant && r.donor == donor)
}
