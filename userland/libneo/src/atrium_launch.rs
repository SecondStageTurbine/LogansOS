// SPDX-License-Identifier: MPL-2.0
//! DS-1b: the session broker's LaunchCap table (pure; host-tested).
//!
//! **ADVISORY.** The kernel still lets any process `sys_spawn` any module by
//! name, so a LaunchCap governs only launches that go through the broker. The
//! kernel `SpawnCap` gate (OT-66) is a separate rung; the boot test pins
//! today's status by asserting that a direct `sys_spawn` still succeeds.
//!
//! A LaunchCap is a channel endpoint the broker mints for one client surface
//! with an allowlist of module ids. To launch, the client sends `OP_LAUNCH`
//! carrying a token on its surface channel, then sends the same token on its
//! LaunchCap endpoint; the broker receives it on its own end (IPC is
//! synchronous rendezvous, ADR-004). Possession is proven by the CHANNEL:
//! only a holder of the client end can send on it. The token only ties that
//! send to this request (the client chooses it), so a mismatch means the
//! holder's proof belongs to some other request and is refused.
//! The broker never receives on a handle a client gave it. Waiting on its own
//! end right after that client's request is the same exposure as waiting on
//! the client's surface channel (the recorded DS-1 focus-trap class).

use crate::atrium_protocol::{LaunchRequest, ProtocolError};

/// Module ids (an enumeration, never a free-form name: no name injection).
pub const MODULE_ARTHUR: u32 = 1;
/// A harmless probe (`neo-worker` with no handles exits at once).
pub const MODULE_PROBE: u32 = 2;
/// DS-1c: the Lens, a read-only directory instrument. The same `neo-worker`
/// binary (the repo's multi-role child). Which role a `neo-worker` build
/// runs is chosen at compile time, by cargo feature (`desktop-lens`; see
/// neo-worker's `_start`), not at spawn. What the broker hands it at spawn
/// is what the Lens may use: a session channel and one `LOOKUP | READDIR`
/// directory handle, nothing else.
pub const MODULE_LENS: u32 = 3;
/// OT-88 A1a: the probe app, a second focusable client for the app-model
/// scenarios (`neo-worker` built with `probe-app`). Ids 4-7 are the apps'
/// (`docs/THINK-2026-10-29-ot88-app-model.md` §2.3, item 5).
pub const MODULE_PROBE_APP: u32 = 8;
/// OT-61 L5: the browser, a real-std client (`/modules/neo-browser`, the
/// `neo-browser` bin of `userland/layout-smoke`), one of the apps' ids 4-7.
/// The kernel resolves its name like any module's (`/neo-<name>`).
pub const MODULE_BROWSER: u32 = 5;
/// The browser's surface namespace and buffer provenance ("BRWSAP" and
/// "BRWSBU", as the probe app's spell PROBAP and PROBBU).
pub const BROWSER_NAMESPACE: u64 = 0x4252_5753_4150_0001;
pub const BROWSER_BUFFER_PROVENANCE: u64 = 0x4252_5753_4255_0001;
/// L1a.3: the terminal window, `neo-worker` built with `terminal-app`
/// (`docs/THINK-2026-10-31-l1a-terminal-window.md` §2). Its spawn name is
/// `worker` only with libneo's `atrium-terminal`: off, the id names nothing,
/// so the broker refuses it (§7's kill-switch).
pub const MODULE_TERMINAL: u32 = 4;
/// The terminal's surface namespace and buffer provenance.
pub const TERMINAL_NAMESPACE: u64 = 0x5445_524D_0000_0001;
pub const TERMINAL_BUFFER_PROVENANCE: u64 = 0x5445_524D_4255_0001;
/// The probe app's surface namespace and buffer provenance (the WM's
/// registry for it, and the import it accepts, are keyed by these).
pub const PROBE_APP_NAMESPACE: u64 = 0x5052_4F42_4150_0001;
pub const PROBE_APP_BUFFER_PROVENANCE: u64 = 0x5052_4F42_4255_0001;
/// The Lens's surface namespace and client size (the WM lays it out at
/// this size; neo-atrium's `LENS_W`).
pub const LENS_NAMESPACE: u64 = 0x4C45_4E53_0000_0001;
pub const LENS_WIDTH: u32 = 360;
pub const LENS_HEIGHT: u32 = 400;

/// The `sys_spawn` name of a module id.
pub const fn module_name(module_id: u32) -> Option<&'static str> {
    match module_id {
        MODULE_ARTHUR => Some("arthur"),
        MODULE_PROBE | MODULE_LENS | MODULE_PROBE_APP => Some("worker"),
        MODULE_BROWSER => Some("browser"),
        #[cfg(feature = "atrium-terminal")]
        MODULE_TERMINAL => Some("worker"),
        #[cfg(feature = "atrium-editor")]
        MODULE_EDITOR => Some("worker"),
        #[cfg(feature = "atrium-files")]
        MODULE_FILES => Some("worker"),
        _ => None,
    }
}

/// The allowlist bit of a module id.
pub const fn allow(module_id: u32) -> u32 {
    if module_id == 0 || module_id > 31 {
        0
    } else {
        1 << module_id
    }
}

pub const MAX_LAUNCH_CAPS: usize = 4;

/// Chad DS-1c F1: how many Lens blooms one client session may attempt. A
/// bloom that fails spends its attempt like one that succeeds, so a client
/// cannot retry without bound (each attempt spawns a process).
pub const MAX_LENS_ATTEMPTS: u32 = 3;
/// `OP_LAUNCH` status when the session's Lens attempts are spent.
pub const STATUS_ATTEMPTS_SPENT: u32 = 12;

/// The per-session Lens attempt budget (the WM holds one per client).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LensAttempts {
    used: u32,
    shown: bool,
}

/// What a Lens request may do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LensAttempt {
    /// Try to bloom: attempt `n` (1-based) of [`MAX_LENS_ATTEMPTS`].
    Bloom(u32),
    /// A Lens is already shown this session (one per session).
    AlreadyShown,
    /// Every attempt is spent, successful or not.
    Spent,
}

impl LensAttempts {
    /// Spend an attempt (before blooming: a failure spends it too).
    pub fn begin(&mut self) -> LensAttempt {
        if self.shown {
            return LensAttempt::AlreadyShown;
        }
        if self.used >= MAX_LENS_ATTEMPTS {
            return LensAttempt::Spent;
        }
        self.used += 1;
        LensAttempt::Bloom(self.used)
    }

    /// The attempt in progress bloomed.
    pub fn shown(&mut self) {
        self.shown = true;
    }

    pub fn used(&self) -> u32 {
        self.used
    }
}

/// Reply statuses of `OP_LAUNCH` beyond the ADR-073 protocol errors (1..=9):
/// the module is not on the cap's allowlist, or the broker's spawn failed.
pub const STATUS_NOT_PERMITTED: u32 = 10;
pub const STATUS_SPAWN_FAILED: u32 = 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LaunchCap {
    surface_cap_provenance: u64,
    allowlist: u32,
}

/// Why a launch was refused (mapped onto the protocol status domain).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchRefusal {
    /// No LaunchCap is bound to this surface, the request named another
    /// surface, or the token on the LaunchCap did not match (no proof of
    /// possession).
    CapRequired,
    /// The module is not on this LaunchCap's allowlist (or does not exist).
    NotPermitted,
}

impl LaunchRefusal {
    pub const fn status(self) -> u32 {
        match self {
            Self::CapRequired => ProtocolError::CapRequired.status(),
            Self::NotPermitted => STATUS_NOT_PERMITTED,
        }
    }
}

/// The broker's table of minted LaunchCaps.
pub struct LaunchBroker {
    caps: [Option<LaunchCap>; MAX_LAUNCH_CAPS],
}

impl Default for LaunchBroker {
    fn default() -> Self {
        Self::new()
    }
}

impl LaunchBroker {
    pub const fn new() -> Self {
        Self {
            caps: [None; MAX_LAUNCH_CAPS],
        }
    }

    /// Mint a LaunchCap bound to `surface_cap_provenance`; `false` when the
    /// table is full.
    pub fn mint(&mut self, surface_cap_provenance: u64, allowlist: u32) -> bool {
        match self.caps.iter_mut().find(|c| c.is_none()) {
            Some(slot) => {
                *slot = Some(LaunchCap {
                    surface_cap_provenance,
                    allowlist,
                });
                true
            }
            None => false,
        }
    }

    /// Drop the LaunchCap bound to a surface (its client ended).
    pub fn revoke(&mut self, surface_cap_provenance: u64) {
        for slot in &mut self.caps {
            if slot.is_some_and(|c| c.surface_cap_provenance == surface_cap_provenance) {
                *slot = None;
            }
        }
    }

    /// Judge a launch received on the channel whose provenance is
    /// `received_cap_provenance`, given the token the broker then received on
    /// its own end of that client's LaunchCap channel (`presented`; only the
    /// endpoint's holder can send it). Returns the module's spawn name.
    pub fn judge(
        &self,
        request: LaunchRequest,
        received_cap_provenance: u64,
        presented: Option<u64>,
    ) -> Result<&'static str, LaunchRefusal> {
        let cap = self
            .caps
            .iter()
            .flatten()
            .find(|c| c.surface_cap_provenance == received_cap_provenance)
            .ok_or(LaunchRefusal::CapRequired)?;
        // Token 0 is refused here too, not only by the decoder: the pure
        // API fails closed for a directly constructed request (Janus DS-1b).
        if request.identity.surface_cap_provenance != received_cap_provenance
            || request.launch_token == 0
            || presented != Some(request.launch_token)
        {
            return Err(LaunchRefusal::CapRequired);
        }
        if cap.allowlist & allow(request.module_id) == 0 {
            return Err(LaunchRefusal::NotPermitted);
        }
        module_name(request.module_id).ok_or(LaunchRefusal::NotPermitted)
    }
}

// OT-67 E2: the editor's module. Off (`atrium-editor`), none of it exists, and
// it sits last in the file so nothing before it moves.

/// OT-67 E2: the text editor, `neo-worker` built with `editor-app`
/// (`docs/THINK-2026-10-29-ot67-editor.md` §7, the app model's §6.1). Its
/// spawn name is `worker` only with libneo's `atrium-editor`: off, the id
/// names nothing, so the broker refuses it (the kill-switch).
#[cfg(feature = "atrium-editor")]
pub const MODULE_EDITOR: u32 = 7;
/// The editor's surface namespace and buffer provenance ("EDIT" and
/// "EDITBU").
#[cfg(feature = "atrium-editor")]
pub const EDITOR_NAMESPACE: u64 = 0x4544_4954_0000_0001;
#[cfg(feature = "atrium-editor")]
pub const EDITOR_BUFFER_PROVENANCE: u64 = 0x4544_4954_4255_0001;
/// The editor's launch: its session channel (handle 0) and, at spawn, a
/// read-only note holding its file's name (handle 1, [`encode_name_note`]).
/// The file itself never comes at spawn (the kernel lets a spawn inherit no
/// plain file handle): the WM lends it over the session channel right after
/// the handshake, as a cap lend (`atrium_lend`: `O`, `R`, the grant, `A`),
/// with the rights the launch names. Today the WM opens both for a test
/// launch; in E2b they come from Files' "open with" (app-model THINK §4.3),
/// and a launch from the Spine chip (A2) lends no file.
#[cfg(feature = "atrium-editor")]
pub const EDITOR_NAME_HANDLE: u32 = 1;
/// The name note's size: one length byte, then at most 63 bytes of UTF-8.
#[cfg(feature = "atrium-editor")]
pub const NAME_NOTE_BYTES: usize = 64;

/// The name note's bytes: `[len, name...]`, a name cut to 63 bytes at a
/// char boundary.
#[cfg(feature = "atrium-editor")]
pub fn encode_name_note(name: &str) -> [u8; NAME_NOTE_BYTES] {
    let mut end = name.len().min(NAME_NOTE_BYTES - 1);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = [0u8; NAME_NOTE_BYTES];
    out[0] = end as u8;
    out[1..1 + end].copy_from_slice(&name.as_bytes()[..end]);
    out
}

/// The name a note holds, if it is well formed.
#[cfg(feature = "atrium-editor")]
pub fn decode_name_note(note: &[u8]) -> Option<&str> {
    let len = usize::from(*note.first()?);
    if len >= NAME_NOTE_BYTES || note.len() < 1 + len {
        return None;
    }
    core::str::from_utf8(&note[1..1 + len]).ok()
}

/// Whether a module takes a file at launch (Files' "open with", E2b: the
/// broker refuses any other target, app-model THINK §4.3).
#[cfg(feature = "atrium-editor")]
pub const fn accepts_files(module_id: u32) -> bool {
    module_id == MODULE_EDITOR
}

/// OT-67 E2 (THINK §4.2, #191 §5): Reduce Motion's state, as the WM tells the
/// editor on its session channel. One byte: [`MOTION_REDUCED`] when the
/// setting is Reduced or Off (a steady caret), [`MOTION_FULL`] when it is
/// Full (the caret blinks). The WM sends it, try-only, once right after the
/// file lend and again whenever the setting changes while the editor runs
/// ([`motion_note_due`]). Only the editor gets it today: a settings note to
/// every A1a client is the seam this is the first message of.
#[cfg(feature = "atrium-editor")]
pub const MOTION_REDUCED: u8 = b'M';
/// Reduce Motion off (Full): the caret blinks.
#[cfg(feature = "atrium-editor")]
pub const MOTION_FULL: u8 = b'm';

/// The note's byte for Reduce Motion on (`true`) or off.
#[cfg(feature = "atrium-editor")]
pub const fn motion_note(reduce: bool) -> u8 {
    if reduce { MOTION_REDUCED } else { MOTION_FULL }
}

/// The state a note byte carries, or `None` for a byte that is no note.
#[cfg(feature = "atrium-editor")]
pub const fn read_motion_note(byte: u8) -> Option<bool> {
    match byte {
        MOTION_REDUCED => Some(true),
        MOTION_FULL => Some(false),
        _ => None,
    }
}

/// The note the WM owes the editor, if any: `sent` is the state the editor
/// last got (`None` before the first), `now` the setting in force.
#[cfg(feature = "atrium-editor")]
pub const fn motion_note_due(sent: Option<bool>, now: bool) -> Option<u8> {
    match sent {
        Some(s) if s == now => None,
        _ => Some(motion_note(now)),
    }
}

/// The session language, as the WM tells an app on its session channel (the
/// OT-88 note owed after F1b; the seam #121 opened for Reduce Motion). One
/// byte: [`LANG_NOTE_BASE`] plus `i18n_core::Lang`'s index, at most 15. The
/// high nibble `0xA` keeps it apart from every other byte the channel
/// carries (the ASCII handshake and handoff bytes, the motion note's `M`
/// and `m`). The WM sends it, try-only, at launch and whenever the setting
/// changes while the app runs ([`lang_note_due`]): Files and the editor get
/// it.
#[cfg(any(feature = "atrium-editor", feature = "atrium-files"))]
pub const LANG_NOTE_BASE: u8 = 0xA0;

/// The note's byte for language `index` (`i18n_core::Lang::index`), or
/// `None` past the 16 a nibble holds.
#[cfg(any(feature = "atrium-editor", feature = "atrium-files"))]
pub const fn lang_note(index: u8) -> Option<u8> {
    if index < 16 {
        Some(LANG_NOTE_BASE | index)
    } else {
        None
    }
}

/// The language index a note byte carries, or `None` for a byte that is no
/// language note.
#[cfg(any(feature = "atrium-editor", feature = "atrium-files"))]
pub const fn read_lang_note(byte: u8) -> Option<u8> {
    if byte & 0xF0 == LANG_NOTE_BASE {
        Some(byte & 0x0F)
    } else {
        None
    }
}

/// The language note the WM owes an app, if any: `sent` is the index it last
/// got (`None` before the first), `now` the session's.
#[cfg(any(feature = "atrium-editor", feature = "atrium-files"))]
pub const fn lang_note_due(sent: Option<u8>, now: u8) -> Option<u8> {
    match sent {
        Some(s) if s == now => None,
        _ => lang_note(now),
    }
}

// OT-88 F1b: Files and "open with". Off (`atrium-files`, `atrium-open-with`),
// none of it exists, and it sits last in the file so nothing before it moves.

/// OT-88 F1b: Files, `neo-worker` built with `files-app` (app-model THINK
/// §4.3). The THINK's list gave it 5, which the browser took (OT-61 L5); 6
/// stays Settings', so Files is the next free id. Its spawn name is `worker`
/// only with libneo's `atrium-files`: off, the id names nothing, so the
/// broker refuses it (the kill-switch).
#[cfg(feature = "atrium-files")]
pub const MODULE_FILES: u32 = 9;
/// Files' surface namespace and buffer provenance ("FILE" and "FILEBU").
#[cfg(feature = "atrium-files")]
pub const FILES_NAMESPACE: u64 = 0x4649_4C45_0000_0001;
#[cfg(feature = "atrium-files")]
pub const FILES_BUFFER_PROVENANCE: u64 = 0x4649_4C45_4255_0001;
/// Files' manifest: the one directory cap it is spawned with, its root, as a
/// K1b scope at
/// handle [`FILES_ROOT_HANDLE`] (index 2, behind a placeholder: file I/O
/// reserves index 1 for stdout, as the Lens's spawn does), with these file rights (`FileRights` bits:
/// READ, WRITE, LOOKUP, READDIR; never EXECUTE or MOUNT). Every open Files
/// makes is by a path at or beneath it, and the kernel refuses any other.
///
/// **Interim (PM ruling on relay 463 item 6):** the root is
/// `/neofs/Documents`, which the WM makes if it is missing, not the whole
/// volume. A scope on `/neofs` would contain Arthur's private tree
/// (`.arthur`), which no kernel rule closes yet, and `.system`. So files at
/// the top level of `/neofs` don't show in Files until the kernel gates
/// `.arthur` as it gates `.system`; then the root goes back to the owner's
/// whole space.
#[cfg(feature = "atrium-files")]
pub const FILES_ROOT: &str = "/neofs/Documents";
/// Its name in the volume's root, which the WM makes when it is missing.
#[cfg(feature = "atrium-files")]
pub const FILES_ROOT_NAME: &[u8] = b"Documents";
#[cfg(feature = "atrium-files")]
pub const FILES_ROOT_RIGHTS: u8 = 0b1111;
#[cfg(feature = "atrium-files")]
pub const FILES_ROOT_HANDLE: u32 = 2;

/// The file rights a module's manifest names for the one file it is handed
/// ("open with"), or `None` for a module that takes no file. The editor's:
/// READ and WRITE (`FileRights` bits 0 and 1; D6: a handle without WRITE is
/// a read-only view, which is within it).
#[cfg(feature = "atrium-open-with")]
pub const fn manifest_file_rights(module_id: u32) -> Option<u8> {
    if accepts_files(module_id) {
        Some(0b11)
    } else {
        None
    }
}

/// The broker's check of an `OP_OPEN_WITH` before it takes the grant: the
/// module takes files, and `rights` are no more than its manifest names.
/// `Ok` is the rights the broker then accepts the grant with; `Err` the
/// reply's status (the handle is never taken).
#[cfg(feature = "atrium-open-with")]
pub const fn judge_open_with(module_id: u32, rights: u32) -> Result<u8, u32> {
    use crate::atrium_protocol::{STATUS_OPEN_WITH_MODULE, STATUS_OPEN_WITH_RIGHTS};
    match manifest_file_rights(module_id) {
        None => Err(STATUS_OPEN_WITH_MODULE),
        Some(named) if rights == 0 || rights & !(named as u32) != 0 => Err(STATUS_OPEN_WITH_RIGHTS),
        Some(_) => Ok(rights as u8),
    }
}

/// The bits of a handle's `file_rights` that mirror its cap meta-rights and
/// that the kernel's file-cap mapping actually sets: `GRANT_RESERVED` (24)
/// and `DERIVE_RESERVED` (25), `kernel/src/sched/file_cap_logic.rs`.
/// `RETYPE_RESERVED` (26) has no mapping yet, so a handle reporting it is
/// refused rather than masked (relay 463's note: a mask on an unmapped bit
/// would let a future meaning of it through unchecked).
#[cfg(feature = "atrium-open-with")]
pub const FILE_RIGHTS_META_MIRROR: u32 = 0b11 << 24;

/// Whether the handle the broker received is the one Files promised: a
/// file-kind handle (`kind_is_file`), on a regular file, with exactly the
/// file rights the request named (the meta mirror bits aside; the broker
/// checks GRANT in the cap's meta).
///
/// `dir_probe` is the broker's `sys_readdir` on the handle. The kernel checks
/// the inode's kind before the handle's rights (`readdir_one`, type first),
/// so only a non-directory answers `ENOTDIR`; a directory or a K1b scope
/// answers a listing or `EACCES`, whatever rights its handle was narrowed to,
/// and a stale handle `ESTALE` (relay 463 items 3 and 5: `HandleKind::File`
/// alone can't tell a file from a directory scope). Anything else is refused
/// and dropped.
#[cfg(feature = "atrium-open-with")]
pub const fn granted_matches(
    kind_is_file: bool,
    dir_probe: i64,
    file_rights: u32,
    asked: u8,
) -> bool {
    kind_is_file
        && dir_probe == crate::ENOTDIR
        && file_rights & !FILE_RIGHTS_META_MIRROR == asked as u32
}

/// Whether an "open with" name may be shown and logged as it is: no control
/// characters (C0, DEL, C1), no line or paragraph separator (U+2028, U+2029;
/// relay 490 item 3: neither is `char::is_control`), and no bidirectional
/// formatting characters, which would break the WM's log lines or reorder
/// the editor's title (relay 463 item 4). A name with any is refused
/// (`STATUS_OPEN_WITH_HANDLE`); NeoFS allows them in names, but an app's
/// title is no place for them.
#[cfg(feature = "atrium-open-with")]
pub fn open_with_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|c| {
            !c.is_control()
                && !matches!(c, '\u{2028}' | '\u{2029}' | '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
}

/// Relay 490 item 3: the log-name escaper, in its own pure module
/// (`crate::log_escape`) so the Files window crate can mount it too.
pub use crate::log_escape::log_escape;

/// Files' reply once the broker has launched the editor: success only when
/// the launch connected (`opened`), the file was lent to the editor (`lent`),
/// and the editor is in front (`in_front`; a failed handoff ends it and falls
/// back). Anything less is `STATUS_OPEN_WITH_LAUNCH` (relay 462 P2: a lend
/// that timed out had still answered success).
#[cfg(feature = "atrium-open-with")]
pub const fn open_with_outcome(opened: bool, lent: bool, in_front: bool) -> u32 {
    if opened && lent && in_front {
        0
    } else {
        crate::atrium_protocol::STATUS_OPEN_WITH_LAUNCH
    }
}
