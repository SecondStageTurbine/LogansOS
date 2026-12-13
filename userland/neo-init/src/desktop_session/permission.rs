// SPDX-License-Identifier: MPL-2.0
//! L1.3a (`arthur-actions`; THINK-2026-10-30-l1.3): Arthur's actions behind
//! the WM's permission prompt. The WM is the grant authority on the desktop.
//!
//! - **The record** is `/neofs/.system/arthur-grants.json` (grants.json v1,
//!   `libneo::grant_store`), in the WM-only store: Arthur can't write the
//!   record that governs it (D2). A missing or malformed record grants
//!   nothing.
//! - **On demand.** Arthur holds no grant until it asks: `OP_PERMISSION`
//!   names the action and (in a following raw message) the path. A path the
//!   record already grants is lent without a prompt; otherwise the WM shows
//!   its own prompt (the lock screen's kind of view: WM focus, the client
//!   held) and lends the cap only on Allow once or Always (D4, D5).
//! - **The cap is the authority.** The WM derives it from its own open of the
//!   path and lends it over the client's channel for that one action, and
//!   revokes it at `OP_PERMISSION_DONE` through the cap graph, whatever the
//!   client does with its copy. "Always" is recorded, so the next request for
//!   it is lent without a prompt (a fresh cap each time: a file handle has
//!   no seek, so a cap kept between reads would read on from its end). A
//!   denial is remembered for the session, without another prompt.
//! - **Read-only by default** (D7): a write is refused before any prompt
//!   unless the session is built with `arthur-actions-write`.
//! - **A0a (THINK-2026-12-04-arthur-acts §A0.1, J.c.): the pick is the
//!   grant.** The prompt is a file picker (`picker-core`): Arthur's path is
//!   only a suggestion that pre-selects a row; what the owner picks is what
//!   is lent, recorded and logged, and its path is sent to Arthur after the
//!   reply. "This request" (the default) is the old Allow once; "Let Arthur
//!   use this whenever it needs to" is the old Always; Esc is the old Deny.

use super::{Line, Plane, Scene, home::HomeFocus, lock, login};
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;
use libneo::atrium_protocol::{
    PERMISSION_LIST, PERMISSION_PATH_MAX, PERMISSION_READ, PERMISSION_UNDO, PERMISSION_WRITE,
    Permission, STATUS_PERMISSION_DENIED, STATUS_PERMISSION_GRANTED,
    STATUS_PERMISSION_GRANTED_ALWAYS, STATUS_PERMISSION_NOTHING_TO_UNDO, STATUS_PERMISSION_PATH,
    STATUS_PERMISSION_READ_ONLY, STATUS_PERMISSION_UNDONE,
};
use libneo::grant_store::{self, GrantEntry, ScopeKind};
use libneo::{
    CapRights, EAGAIN, FileRights, Handle, INPUT_EVENT_V1_LEN, OPEN_ROOT_TEMPORARY, meta_rights,
    sys_close, sys_derive, sys_input_focus_activate, sys_input_focus_recv, sys_open, sys_revoke,
};
use neo_atrium::keys::{self, Key};
use picker_core::refusal::Refusal;

/// The grant record (D2).
pub const RECORD: &str = "/neofs/.system/arthur-grants.json";
/// The record's directory and name, for its crash-safe replace (A0b-2).
#[cfg(feature = "arthur-actions-standing")]
const RECORD_DIR: &str = "/neofs/.system";
#[cfg(feature = "arthur-actions-standing")]
const RECORD_NAME: &str = "arthur-grants.json";

/// The record, read with the checked read, after completing a revoke's
/// replace that a crash cut short (Depak 721 F1): every reader of the
/// record reads through here.
fn read_record_checked() -> Result<Option<Vec<u8>>, ()> {
    #[cfg(feature = "arthur-actions-standing")]
    if login::finish_replace(RECORD_DIR, RECORD_NAME) {
        Line::new()
            .s(b"PERMISSION record replace finished path=")
            .s(RECORD.as_bytes())
            .s(b"\n")
            .emit();
    }
    read_checked(RECORD, RECORD_MAX)
}
/// The largest record the WM reads or writes: one kernel file I/O (a record
/// that would outgrow it isn't written, and the grant lasts the session).
const RECORD_MAX: usize = 4096;
/// Denials remembered per session (more are refused unprompted anyway).
const DENIALS_MAX: usize = 32;

/// The picker's answers (a pick for this request, a pick "whenever",
/// cancel), and the lock's: a picker the lock took down is a deny the user
/// didn't give (not remembered for the session).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Once,
    Always,
    Deny,
    Locked,
}

/// L2.1: one action-log record. `false`: it couldn't be appended, and the
/// caller lends nothing on it (#253 bounce: no action runs unrecorded).
/// Without `arthur-action-log` there is no log and every note succeeds.
#[allow(unused_variables)]
fn note(kind: u8, action: u16, detail: u32, path: &str, intent: &str) -> bool {
    // Boot test: the append of an Always for this one path fails (as a log
    // over its read limit, or a full disk, would make it).
    #[cfg(feature = "arthur-actions-test")]
    if kind == ALLOWED_ALWAYS && path == NOLOG_PATH {
        Line::new().s(b"ACTIONLOG append=failed\n").emit();
        return false;
    }
    #[cfg(feature = "arthur-action-log")]
    if let Some(kind) = action_log_core::Kind::from_u8(kind) {
        return super::action_log::append(kind, action, detail, path, intent);
    }
    true
}

/// Boot test: the path whose Always can't be logged. It is no longer than
/// todo.txt, so it fits the seeded record's one free slot.
#[cfg(feature = "arthur-actions-test")]
const NOLOG_PATH: &str = "/neofs/nolg.txt";

/// The `NAL1` kinds and refusal reasons the prompt logs (action-log-core's).
const ASKED: u8 = 1;
const ALLOWED_ONCE: u8 = 2;
const ALLOWED_ALWAYS: u8 = 3;
const DENIED: u8 = 4;
const LENT_FROM_RECORD: u8 = 5;
const REFUSED: u8 = 6;
const DONE: u8 = 7;
const REASON_PATH: u32 = 1;
const REASON_READ_ONLY: u32 = 2;
const REASON_DENIED_THIS_SESSION: u32 = 3;
const REASON_LOCKED: u32 = 4;
const REASON_OPEN: u32 = 5;
const REASON_NO_UNDO: u32 = 6;
const REASON_NOTHING_TO_UNDO: u32 = 7;
const REASON_INCOMPLETE: u32 = 8;
const REASON_IDENTITY: u32 = 9;
/// A `Done` the WM made itself when the lock engaged with the cap still lent
/// (#138 review, Chad 5).
const DONE_LOCKED: u32 = 0xFFFF_FFFE;
const UNDONE: u8 = 9;
/// A `Done` the client never reported (its cap revoked at its next request
/// or the session's end).
const DONE_UNREPORTED: u32 = 0xFFFF_FFFF;
/// A0b-2: a `Done` the WM made itself when the owner revoked the cap's grant
/// by hand, and the record of the revoke (taken from action-log-core, which
/// owns them; Depak 721).
#[cfg(feature = "arthur-actions-standing")]
const DONE_REVOKED: u32 = action_log_core::DONE_REVOKED;
#[cfg(feature = "arthur-actions-standing")]
const GRANT_REVOKED: u8 = action_log_core::Kind::GrantRevoked as u8;

/// One Arthur session's permission state.
#[derive(Default)]
pub struct Session {
    /// Paths and actions denied this session.
    denied: Vec<(String, u16)>,
    /// The cap lent for the action in progress, revoked at
    /// `OP_PERMISSION_DONE` (or the next request, or the session's end).
    lent: Option<Handle>,
    /// That action, for the log's done record: the action, path and intent.
    lent_for: Option<(u16, String, String)>,
    /// The prompt's plane.
    plane: Option<Plane>,
}

impl Session {
    /// Lend `cap` for `action` on `path`: the session holds it, and the lock
    /// can reach it ([`on_lock`]).
    fn lend(&mut self, cap: Handle, action: u16, path: &str, intent: &str) {
        self.settle();
        lent_now::set(cap, action, path);
        self.lent = Some(cap);
        self.lent_for = Some((action, String::from(path), String::from(intent)));
    }

    /// The lock, or the owner's hand revoke, revoked the cap lent since: the
    /// session lets it go, and its action is logged as done by whichever did
    /// (`DONE_LOCKED` or `DONE_REVOKED`).
    fn settle(&mut self) {
        let detail = lent_now::REVOKED.swap(0, Ordering::AcqRel);
        if detail == 0 {
            return;
        }
        // Already revoked, through the cap graph, by `on_lock` or `revoke`.
        self.lent = None;
        if let Some((action, path, intent)) = self.lent_for.take() {
            note(DONE, action, detail, &path, &intent);
        }
    }

    /// A cap still lent is revoked, and its action logged as done without a
    /// report from the client.
    fn revoke_lent(&mut self) {
        self.settle();
        lent_now::clear();
        if let Some(cap) = self.lent.take() {
            let _ = revoke_lent_cap(cap, None);
        }
        if let Some((action, path, intent)) = self.lent_for.take() {
            note(DONE, action, DONE_UNREPORTED, &path, &intent);
        }
    }
}

/// The cap lent now, where the lock can reach it (#138 re-check, Chad 2): the
/// lock's own transition revokes it ([`on_lock`]), whichever of the WM's
/// loops engaged the lock. The session's [`Session::lend`] sets it, and every
/// end of the lend clears it. The WM is one thread; these are atomics only so
/// that a static can hold them without `unsafe`.
mod lent_now {
    use core::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
    use libneo::Handle;
    use libneo::atrium_protocol::PERMISSION_PATH_MAX;

    const NONE: u64 = u64::MAX;
    /// The cap's handle in the low 32 bits, its action above.
    static CAP: AtomicU64 = AtomicU64::new(NONE);
    static PATH: [AtomicU8; PERMISSION_PATH_MAX] =
        [const { AtomicU8::new(0) }; PERMISSION_PATH_MAX];
    static PATH_LEN: AtomicUsize = AtomicUsize::new(0);
    /// The `Done` detail of whatever revoked it (`DONE_LOCKED`, or
    /// `DONE_REVOKED` for a hand revoke), until the session settles; 0: none.
    pub static REVOKED: AtomicU32 = AtomicU32::new(0);

    pub fn set(cap: Handle, action: u16, path: &str) {
        let bytes = &path.as_bytes()[..path.len().min(PERMISSION_PATH_MAX)];
        for (slot, b) in PATH.iter().zip(bytes) {
            slot.store(*b, Ordering::Relaxed);
        }
        PATH_LEN.store(bytes.len(), Ordering::Relaxed);
        CAP.store(
            u64::from(cap.0) | (u64::from(action) << 32),
            Ordering::Release,
        );
    }

    pub fn clear() {
        CAP.store(NONE, Ordering::Release);
    }

    /// The cap lent now, taken: its handle, action and path.
    pub fn take() -> Option<(Handle, u16, alloc::string::String)> {
        let v = CAP.swap(NONE, Ordering::AcqRel);
        (v != NONE).then(|| (Handle(v as u32), (v >> 32) as u16, path()))
    }

    /// The cap lent now, left where it is: its handle, action and path.
    #[cfg(feature = "arthur-actions-standing")]
    pub fn peek() -> Option<(Handle, u16, alloc::string::String)> {
        let v = CAP.load(Ordering::Acquire);
        (v != NONE).then(|| (Handle(v as u32), (v >> 32) as u16, path()))
    }

    /// Take the cap lent now only if it is still `cap` (what [`peek`] saw).
    #[cfg(feature = "arthur-actions-standing")]
    pub fn take_if(cap: Handle, action: u16) -> bool {
        let v = u64::from(cap.0) | (u64::from(action) << 32);
        CAP.compare_exchange(v, NONE, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    fn path() -> alloc::string::String {
        let len = PATH_LEN.load(Ordering::Relaxed);
        PATH[..len]
            .iter()
            .map(|b| char::from(b.load(Ordering::Relaxed)))
            .collect()
    }

    /// Whether `cap` is still the cap lent now (the lock hasn't revoked it).
    pub fn holds(cap: Handle) -> bool {
        let v = CAP.load(Ordering::Acquire);
        v != NONE && v as u32 == cap.0
    }
}

/// Owed revokes (THINK-2026-12-04-arthur-acts-A0b2 §1c): at most one
/// obligation per standing grant (path, rights), of one of two kinds:
/// - [`Owed::Cap`]: the owner revoked the grant, and `cap`, lent from it and
///   still lent, must still go; `durable` says the record's removal already
///   held. Evidence about that exact handle only, while it is lent.
/// - [`Owed::Record`]: the owner revoked the grant, its cap (if any) is gone,
///   and its removal from the record isn't confirmed. Evidence about the
///   record only, never about any cap.
///
/// An obligation is created or replaced in place by a hand revoke that didn't
/// finish; a cap's going ends or converts each `Cap` on it
/// (`revoke_lent_cap`); a hand revoke that finishes, or the owner recording
/// the grant again, ends it. The WM is one thread; atomics only so a static
/// can hold them.
#[cfg(feature = "arthur-actions-standing")]
mod pending {
    use core::sync::atomic::{AtomicU8, AtomicU64, AtomicUsize, Ordering};
    use libneo::atrium_protocol::PERMISSION_PATH_MAX;

    pub const SLOTS: usize = 8;
    const NONE: u64 = u64::MAX;
    const DURABLE: u64 = 1 << 48;
    const CAP_OWED: u64 = 1 << 49;

    /// What one grant is owed.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Owed {
        Cap { cap: libneo::Handle, durable: bool },
        Record,
    }

    struct Slot {
        /// The grant's rights at bits 32..48; for `Cap`, `CAP_OWED`, the
        /// handle in the low 32 bits and `DURABLE`; `NONE` when free.
        key: AtomicU64,
        path: [AtomicU8; PERMISSION_PATH_MAX],
        len: AtomicUsize,
    }

    static SLOT: [Slot; SLOTS] = [const {
        Slot {
            key: AtomicU64::new(NONE),
            path: [const { AtomicU8::new(0) }; PERMISSION_PATH_MAX],
            len: AtomicUsize::new(0),
        }
    }; SLOTS];

    const fn rights_of(k: u64) -> u16 {
        (k >> 32) as u16
    }

    const fn encode(rights: u16, owed: Owed) -> u64 {
        let r = (rights as u64) << 32;
        match owed {
            Owed::Cap { cap, durable } => {
                r | CAP_OWED | cap.0 as u64 | if durable { DURABLE } else { 0 }
            }
            Owed::Record => r,
        }
    }

    const fn decode(k: u64) -> Owed {
        if k & CAP_OWED != 0 {
            Owed::Cap {
                cap: libneo::Handle(k as u32),
                durable: k & DURABLE != 0,
            }
        } else {
            Owed::Record
        }
    }

    fn path_is(slot: &Slot, path: &str) -> bool {
        let len = slot.len.load(Ordering::Relaxed);
        len == path.len()
            && slot.path[..len]
                .iter()
                .zip(path.bytes())
                .all(|(a, b)| a.load(Ordering::Relaxed) == b)
    }

    fn path_of(slot: &Slot) -> alloc::string::String {
        let len = slot.len.load(Ordering::Relaxed);
        slot.path[..len]
            .iter()
            .map(|b| char::from(b.load(Ordering::Relaxed)))
            .collect()
    }

    /// The grant's slot: keyed by the grant, never by a cap.
    fn slot_for(path: &str, rights: u16) -> Option<&'static Slot> {
        SLOT.iter().find(|s| {
            let k = s.key.load(Ordering::Acquire);
            k != NONE && rights_of(k) == rights && path_is(s, path)
        })
    }

    /// What the grant (`path`, `rights`) is owed, if anything.
    pub fn get(path: &str, rights: u16) -> Option<Owed> {
        slot_for(path, rights).map(|s| decode(s.key.load(Ordering::Acquire)))
    }

    /// Set the grant's obligation, replacing one it has in place; `false`
    /// only when it had none and every slot is taken (or the path is too
    /// long to hold). A hand revoke checks [`admits`] first, so its call
    /// always has room.
    pub fn set(path: &str, rights: u16, owed: Owed) -> bool {
        let v = encode(rights, owed);
        if let Some(s) = slot_for(path, rights) {
            s.key.store(v, Ordering::Release);
            return true;
        }
        if path.len() > PERMISSION_PATH_MAX {
            return false;
        }
        let Some(s) = SLOT.iter().find(|s| s.key.load(Ordering::Acquire) == NONE) else {
            return false;
        };
        for (slot, b) in s.path.iter().zip(path.bytes()) {
            slot.store(b, Ordering::Relaxed);
        }
        s.len.store(path.len(), Ordering::Relaxed);
        s.key.store(v, Ordering::Release);
        true
    }

    /// End the grant's obligation, if any; `true` if it had one.
    pub fn end(path: &str, rights: u16) -> bool {
        match slot_for(path, rights) {
            Some(s) => {
                s.key.store(NONE, Ordering::Release);
                true
            }
            None => false,
        }
    }

    /// Whether a revoke of the grant can be tracked if it fails: it already
    /// has an obligation (replaced in place), or a slot is free.
    pub fn admits(path: &str, rights: u16) -> bool {
        slot_for(path, rights).is_some()
            || SLOT.iter().any(|s| s.key.load(Ordering::Acquire) == NONE)
    }

    /// Each owed grant's path and rights.
    pub fn each(mut f: impl FnMut(&str, u16)) {
        for s in &SLOT {
            let k = s.key.load(Ordering::Acquire);
            if k != NONE {
                f(&path_of(s), rights_of(k));
            }
        }
    }

    /// `cap` went: each grant owed it is handed to `f` with its `durable`.
    /// `f` returns whether the obligation ended (then its slot is freed)
    /// or stays owed to the record (then it becomes [`Owed::Record`] in
    /// place). The obligation stops being `Cap` before `f` runs, so a log
    /// `f` writes is written once.
    pub fn cap_gone(cap: libneo::Handle, mut f: impl FnMut(&str, u16, bool) -> bool) {
        for s in &SLOT {
            let k = s.key.load(Ordering::Acquire);
            if k == NONE {
                continue;
            }
            if let Owed::Cap { cap: c, durable } = decode(k)
                && c == cap
            {
                let path = path_of(s);
                let rights = rights_of(k);
                // The obligation changes first: a log `f` writes is then
                // written once, whatever happens after.
                s.key.store(encode(rights, Owed::Record), Ordering::Release);
                if f(&path, rights, durable) {
                    s.key.store(NONE, Ordering::Release);
                }
            }
        }
    }
}

/// Drain the volume the record is on, so what the cache holds for the record
/// (its replacement, or its absence) is on the disk (Depak 755): NeoFS's
/// fsync of any regular file drains the whole mount. `true` when the fsync
/// returned 0, or when there is no record file of ours to fsync.
#[cfg(feature = "arthur-actions-standing")]
fn drain_record() -> bool {
    // Boot test (`login_grants_revoke_once`/`_regrant`, Atlas 898 F1a): the
    // first drain fails, as a device error would.
    #[cfg(feature = "grants-revoke-once-test")]
    {
        static FAILED_ONCE: core::sync::atomic::AtomicBool =
            core::sync::atomic::AtomicBool::new(false);
        if !FAILED_ONCE.swap(true, Ordering::AcqRel) {
            Line::new().s(b"PERMISSION record drain failed\n").emit();
            return false;
        }
    }
    let tmp = alloc::format!("{RECORD}.new");
    for path in [RECORD, tmp.as_str()] {
        match sys_open(path, OPEN_ROOT_TEMPORARY, FileRights::READ) {
            Ok(h) => {
                let r = libneo::sys_fsync(h);
                let _ = sys_close(h);
                return r == 0;
            }
            Err(libneo::ENOENT) => continue,
            Err(_) => return false,
        }
    }
    true
}

/// Revoke a lent `cap` through the cap graph: `true` once the kernel
/// confirms it. Every revoke of a lent cap goes through here: the lock's,
/// Arthur's DONE, the session's end, the lock's second line and the owner's
/// hand revoke (Janus 754 item 4). On success, each grant owed this cap
/// (THINK §1c, "`H` goes"): if the record, read again (drained first unless
/// its removal was durable), lacks the grant, its obligation ends and it is
/// logged `GrantRevoked`, once; otherwise it stays owed to the record
/// (`grant revoke incomplete`). `own` is the grant a hand revoke is
/// finishing: it ends here unlogged, and the hand revoke logs it.
#[cfg_attr(not(feature = "arthur-actions-standing"), allow(unused_variables))]
fn revoke_lent_cap(cap: Handle, own: Option<(&str, u16)>) -> bool {
    let ok = sys_revoke(cap) == 0;
    #[cfg(feature = "arthur-actions-standing")]
    if ok {
        pending::cap_gone(cap, |path, rights, durable| {
            if own == Some((path, rights)) {
                return true;
            }
            let action = arthur_view_core::revoke::grant_action(rights);
            if !hand::record_lacks(path, rights, durable) {
                log(b"grant revoke incomplete", action, path);
                return false;
            }
            log(b"grant revoked pending", action, path);
            if !note(GRANT_REVOKED, action, 0, path, "") {
                log(b"grant revoked unlogged", action, path);
            }
            true
        });
    }
    ok
}

/// The lock has just engaged (`lock::lock_input`, the one place it does):
/// the cap lent now is revoked through the cap graph at once, before the WM
/// does anything else, so nothing lent outlives the lock's start (#138
/// re-check, Chad 2). The session logs the action's end when it next settles.
pub fn on_lock() {
    let Some((cap, action, path)) = lent_now::take() else {
        return;
    };
    let _ = revoke_lent_cap(cap, None);
    lent_now::REVOKED.store(DONE_LOCKED, Ordering::Release);
    log(b"lent revoked reason=lock", action, &path);
}

/// Whether `cap` may still be granted to Arthur: it is the cap lent now and
/// the screen isn't locked (#138 re-check, Chad 3). Checked immediately
/// before the grant, with nothing that can engage the lock between the two.
pub fn may_grant(cap: Handle) -> bool {
    !lock::locked() && lent_now::holds(cap)
}

/// However the session ends (its normal end, or an early error return in
/// `arthur_session`), a cap still lent is revoked (#248 follow-up).
impl Drop for Session {
    fn drop(&mut self) {
        self.revoke_lent();
    }
}

/// What a request comes to: the reply's status, and the cap to lend after
/// it (with the rights the client may hold).
pub struct Answer {
    pub status: u32,
    lend: Option<(Handle, CapRights)>,
    /// A0a: the path lent (the owner's pick, or the recorded path), sent to
    /// the client after the reply and before the cap.
    picked: Option<String>,
}

impl Answer {
    /// The path the lent cap is for, if a cap is lent.
    pub fn picked(&self) -> Option<&str> {
        self.picked.as_deref()
    }
}

fn verb(action: u16) -> &'static str {
    match action {
        PERMISSION_READ => "read",
        PERMISSION_LIST => "list",
        PERMISSION_UNDO => "undo",
        _ => "change",
    }
}

/// A0a (J.c.: writes "with undo"): the WM's copy of the file Arthur last
/// wrote, as it was (`picker-core`'s `AUN1`), in the WM-only store: Arthur
/// can neither forge nor erase it.
pub const UNDO_RECORD: &str = "/neofs/.system/arthur-undo.bin";

/// Keep `path`'s bytes as they are now, before a write to it is lent, as a
/// **pending** copy (`AUN1`): it can't be undone until [`arm_undo`] arms it
/// once the lend is in the action log (#138 review, Chad 6). `false`: the
/// file couldn't be read whole (Dexter F3: a failed read is not an empty
/// copy), it is over 16 KiB, or the copy couldn't be saved; the write is then
/// refused (no write runs without its undo).
#[inline(never)]
fn keep_for_undo(path: &str) -> bool {
    use picker_core::undo::{DATA_MAX, Record, State};
    let Ok(Some(data)) = read_checked(path, DATA_MAX) else {
        return false;
    };
    let record = Record {
        state: State::Pending,
        path: String::from(path),
        data,
    };
    write_undo(&record)
}

fn write_undo(record: &picker_core::undo::Record) -> bool {
    record
        .encode()
        .is_some_and(|bytes| login::write_whole(UNDO_RECORD, &bytes))
}

#[inline(never)]
fn read_undo() -> Option<picker_core::undo::Record> {
    use picker_core::undo::{RECORD_MAX, decode};
    read_checked(UNDO_RECORD, RECORD_MAX)
        .ok()
        .flatten()
        .and_then(|bytes| decode(&bytes).ok())
}

/// Arm the pending copy of `path`, now that its lend is in the log. `false`:
/// it couldn't be armed, and the write is not lent.
#[inline(never)]
fn arm_undo(path: &str) -> bool {
    use picker_core::undo::{Record, State};
    match read_undo() {
        Some(r) if r.state == State::Pending && r.path == path => write_undo(&Record {
            state: State::Armed,
            ..r
        }),
        _ => false,
    }
}

/// Put back what Arthur's last write changed, from the WM's armed copy. The
/// order is fail-closed (#138 review, Chad 7 / Dexter O2): the copy is marked
/// used first (so it can't be replayed), then the undo is logged, and only
/// then is the file restored; a step that fails stops there and the copy is
/// re-armed if nothing was restored. The status for the reply.
#[inline(never)]
fn undo(intent: &str) -> u32 {
    use picker_core::undo::{Record, State};
    let Some(armed) = read_undo().filter(|r| r.state == State::Armed && valid_path(&r.path)) else {
        log(b"undo nothing", PERMISSION_UNDO, "-");
        note(REFUSED, PERMISSION_UNDO, REASON_NOTHING_TO_UNDO, "", intent);
        return STATUS_PERMISSION_NOTHING_TO_UNDO;
    };
    let used = Record {
        state: State::Used,
        ..armed.clone()
    };
    if !write_undo(&used) {
        log(b"undo refused reason=mark", PERMISSION_UNDO, &armed.path);
        note(
            REFUSED,
            PERMISSION_UNDO,
            REASON_NO_UNDO,
            &armed.path,
            intent,
        );
        return STATUS_PERMISSION_PATH;
    }
    if !note(UNDONE, PERMISSION_UNDO, 0, &armed.path, intent) {
        let _ = write_undo(&armed);
        log(b"undo refused reason=log", PERMISSION_UNDO, &armed.path);
        return STATUS_PERMISSION_DENIED;
    }
    if !login::write_whole(&armed.path, &armed.data) {
        let _ = write_undo(&armed);
        log(b"undo failed", PERMISSION_UNDO, &armed.path);
        note(REFUSED, PERMISSION_UNDO, REASON_OPEN, &armed.path, intent);
        return STATUS_PERMISSION_PATH;
    }
    log(b"undone", PERMISSION_UNDO, &armed.path);
    STATUS_PERMISSION_UNDONE
}

/// The record's scope and the file rights the action needs.
fn scope_rights(action: u16) -> (ScopeKind, FileRights) {
    match action {
        PERMISSION_READ => (ScopeKind::FileRead, FileRights::READ),
        PERMISSION_LIST => (
            ScopeKind::FileRead,
            FileRights::LOOKUP.union(FileRights::READDIR),
        ),
        _ => (
            ScopeKind::FileWrite,
            FileRights::READ.union(FileRights::WRITE),
        ),
    }
}

/// The path the WM will list or lend: `picker_core::valid_path` (absolute,
/// under `/neofs/`, no empty, `.`, `..` or hidden component anywhere, so
/// neither `.system/` nor `.arthur/` nor any other hidden folder; #138 review
/// F1 / Chad 3).
fn valid_path(path: &str) -> bool {
    picker_core::valid_path(path)
}

/// The whole of a small file the WM reads, telling a file that isn't there
/// (`Ok(None)`) from one that couldn't be read whole (`Err`: the open failed
/// otherwise, a read failed, or it is over `max`). #138 review F3 / O8: a
/// failed read is never taken as an end of file.
#[inline(never)]
fn read_checked(path: &str, max: usize) -> Result<Option<Vec<u8>>, ()> {
    let handle = match sys_open(path, OPEN_ROOT_TEMPORARY, FileRights::READ) {
        Ok(h) => h,
        Err(libneo::ENOENT) => return Ok(None),
        Err(_) => return Err(()),
    };
    let data = picker_core::undo::read_all(max, |buf| libneo::sys_read(handle, buf));
    let _ = sys_close(handle);
    data.map(Some).map_err(|_| ())
}

fn log(what: &[u8], action: u16, path: &str) {
    Line::new()
        .s(b"PERMISSION ")
        .s(what)
        .s(b" action=")
        .s(verb(action).as_bytes())
        .s(b" path=")
        .s(path.as_bytes())
        .s(b"\n")
        .emit();
}

/// Writes (and their undo) are allowed (D7's switch; J.c.: on in image A).
const WRITES: bool = cfg!(feature = "arthur-actions-write");

/// "Whenever" is offered, and the record is consulted (#138 review F4).
const STANDING: bool = cfg!(feature = "arthur-actions-standing");

/// The record's bytes (`None`: absent or unreadable).
fn read_record() -> Option<Vec<u8>> {
    read_record_checked().ok().flatten()
}

/// Whether the record grants `action` on `path`.
fn recorded(action: u16, path: &str) -> bool {
    // #138 review F4: without `arthur-actions-standing` (image A until A0b's
    // revoke) nothing is lent from a record, so nothing lasts past its action.
    if !STANDING {
        return false;
    }
    let Some(bytes) = read_record() else {
        return false;
    };
    let mut entries = [GrantEntry::EMPTY; grant_store::MAX_GRANTS];
    let Ok(n) = grant_store::parse_grants(&bytes, &mut entries) else {
        return false;
    };
    let (scope, rights) = scope_rights(action);
    entries[..n].iter().any(|e| {
        e.scope == scope && e.resource == path && e.rights.bits() & rights.bits() == rights.bits()
    })
}

/// Add `action` on `path` to the record (Always). `false`: it couldn't be
/// written (the grant still holds for this session).
fn record(action: u16, path: &str) -> bool {
    // #138 review O8: a record that couldn't be read is never overwritten
    // (that would drop its grants); this grant then lasts this action only.
    let Ok(existing) = read_record_checked() else {
        return false;
    };
    let existing = existing.unwrap_or_default();
    let mut entries = [GrantEntry::EMPTY; grant_store::MAX_GRANTS];
    // A malformed record is replaced (it granted nothing anyway).
    let n = grant_store::parse_grants(&existing, &mut entries).unwrap_or(0);
    let (scope, rights) = scope_rights(action);
    // Atlas 934 R1: recording is an upsert. The grant already in the record
    // (an entry a failed revoke left, picked again through the picker) is
    // recorded: nothing is appended, so the record holds each grant once.
    // Atlas 951 F1: the same grant means the same scope, path **and** rights;
    // an entry with other rights on the path is another grant, so `true`
    // here always means this exact grant is in the record.
    if grant_store::holds_grant(&entries[..n], scope, path, rights) {
        return true;
    }
    if n >= entries.len() {
        return false;
    }
    entries[n] = GrantEntry {
        scope,
        resource: path,
        rights,
        granted_by: "picker",
    };
    let mut out = alloc::vec![0u8; RECORD_MAX];
    let Some(len) = grant_store::serialize_grants(&entries[..=n], &mut out) else {
        return false;
    };
    login::write_whole(RECORD, &out[..len])
}

/// The WM's own cap on `path` for `action`, to lend.
fn derive(action: u16, path: &str) -> Option<(Handle, CapRights)> {
    let (_, rights) = scope_rights(action);
    let file = sys_open(path, OPEN_ROOT_TEMPORARY, rights).ok()?;
    let bits = (rights.bits() & 0x7f) as u8;
    let derived = sys_derive(
        Handle(file.0),
        CapRights::new(meta_rights::USE | meta_rights::GRANT, bits),
    );
    let _ = sys_close(file);
    derived
        .ok()
        .map(|cap| (cap, CapRights::new(meta_rights::USE, bits)))
}

/// How long the WM waits for a request's path after its header (the boot
/// test's stall legs need the lock, and the idle lock, to engage meanwhile).
const PART_NS: u64 = if cfg!(feature = "arthur-actions-test") {
    45_000_000_000
} else {
    2_000_000_000
};

fn now_ns() -> u64 {
    libneo::sys_clock_gettime(libneo::CLOCK_MONOTONIC).unwrap_or(0)
}

/// The next message on `surface`, exactly `buf.len()` bytes, polled (#248
/// bounce F1, CP-57/CP-97): a client that sends a header and withholds the
/// rest can't park the WM, so the lock keeps engaging and its screen keeps
/// being served meanwhile. `false`: it didn't come in [`PART_NS`], or came
/// with another length (the request is refused). The pointer and the SAK
/// chords are served as in the session loop, so a Super+Escape pressed
/// meanwhile takes the keyboard (and `escaped` says so; Dexter 213 item 2).
fn recv_part(
    scene: &mut Scene,
    client: &mut Client<'_>,
    focus: &HomeFocus,
    buf: &mut [u8],
) -> Result<bool, i32> {
    let deadline = now_ns().saturating_add(PART_NS);
    loop {
        match libneo::sys_try_recv(client.surface, buf) {
            n if n >= 0 => return Ok(n as usize == buf.len()),
            libneo::EAGAIN => {
                #[cfg(feature = "desktop-pointer")]
                scene.pointer_tick(client.activator, focus, client.escaped)?;
                #[cfg(not(feature = "desktop-pointer"))]
                {
                    let _ = focus;
                    lock::service(scene)?;
                }
                if now_ns() >= deadline {
                    return Ok(false);
                }
                libneo::sys_sched_yield();
            }
            _ => return Ok(false),
        }
    }
}

/// The client side of one request: its channel, its input activator (given
/// back after a prompt unless the keyboard is on the WM's own focus,
/// `escaped`, Super+Escape: the session loop's own flag, kept up to date
/// while the request is read), and whether the request named this channel's
/// own surface (`ours`).
pub struct Client<'a> {
    pub surface: Handle,
    pub activator: Handle,
    pub escaped: &'a mut bool,
    pub ours: bool,
}

/// Serve one `OP_PERMISSION` on `client.surface` (its path is the next
/// message there).
pub fn serve(
    scene: &mut Scene,
    session: &mut Session,
    request: Permission,
    focus: &HomeFocus,
    client: Client<'_>,
) -> Result<Answer, i32> {
    // #138 re-check (Chad 2): a request ends whatever was lent before, first,
    // before anything about it is read or decided (a refusal included).
    session.revoke_lent();
    let action = request.action;
    Ok(match decide(scene, session, request, focus, client)? {
        Decision::Lend(answer) => answer,
        Decision::Recorded(status) => Answer {
            status,
            lend: None,
            picked: None,
        },
        Decision::Refuse(why, path, intent) => refuse(why, action, &path, &intent),
    })
}

/// What a request comes to.
enum Decision {
    Lend(Answer),
    /// An answer whose record the WM already appended (an undo).
    Recorded(u32),
    /// A refusal, with the path and intent its record names.
    Refuse(Refusal, String, String),
}

/// The one exit for a refusal (#138 re-check, Chad 5): its line, then its
/// record, then the answer, so no refusal leaves without a record.
fn refuse(why: Refusal, action: u16, path: &str, intent: &str) -> Answer {
    log(why.line(), action, if path.is_empty() { "-" } else { path });
    let (record, reason) = why.record();
    note(record.kind() as u8, action, reason, path, intent);
    Answer {
        status: match why {
            Refusal::Incomplete
            | Refusal::Encoding
            | Refusal::Path
            | Refusal::Open
            | Refusal::NoUndo => STATUS_PERMISSION_PATH,
            Refusal::Identity => libneo::atrium_protocol::ProtocolError::CapRequired.status(),
            Refusal::ReadOnly => STATUS_PERMISSION_READ_ONLY,
            Refusal::DeniedThisSession
            | Refusal::Locked
            | Refusal::Cancelled
            | Refusal::Unlogged
            | Refusal::Undelivered => STATUS_PERMISSION_DENIED,
        },
        lend: None,
        picked: None,
    }
}

/// Printable ASCII, byte for byte, `?` for anything else: how a path or
/// intent that may not be UTF-8 is recorded.
fn printable(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if (0x20..0x7f).contains(&b) {
                b as char
            } else {
                '?'
            }
        })
        .collect()
}

/// The decision for one request. Every refusal is returned as a
/// [`Decision::Refuse`]: nothing here answers a refusal itself.
fn decide(
    scene: &mut Scene,
    session: &mut Session,
    request: Permission,
    focus: &HomeFocus,
    mut client: Client<'_>,
) -> Result<Decision, i32> {
    let refuse = |why, path: &str, intent: &str| {
        Ok(Decision::Refuse(
            why,
            String::from(path),
            String::from(intent),
        ))
    };
    // On the heap, not this frame: the stall legs draw the lock screen from
    // inside `recv_part`, on the WM's 64 KiB stack (#138 fix round).
    let mut buf = alloc::vec![0u8; PERMISSION_PATH_MAX];
    let len = usize::from(request.path_len);
    if !recv_part(scene, &mut client, focus, &mut buf[..len])? {
        return refuse(Refusal::Incomplete, "", "");
    }
    // L2.1: the line the action came from follows the path, read the same
    // polled way (#248 bounce F1).
    let mut intent_buf = alloc::vec![0u8; PERMISSION_PATH_MAX];
    let intent_len = usize::from(request.intent_len);
    if intent_len != 0 && !recv_part(scene, &mut client, focus, &mut intent_buf[..intent_len])? {
        return refuse(Refusal::Incomplete, &printable(&buf[..len]), "");
    }
    // Kept byte for byte, `?` for anything that isn't printable ASCII (a
    // non-UTF-8 intent is still logged, #253 note).
    let intent = printable(&intent_buf[..intent_len]);
    let intent = intent.as_str();
    // The request must name this channel's own surface (Dexter 203 note);
    // its path is read first, so nothing of it is left on the channel.
    let (activator, escaped) = (client.activator, *client.escaped);
    if !client.ours {
        return refuse(Refusal::Identity, &printable(&buf[..len]), intent);
    }
    // Chad 5: a path that isn't UTF-8 is refused with its record too.
    let Ok(path) = core::str::from_utf8(&buf[..len]) else {
        return refuse(Refusal::Encoding, &printable(&buf[..len]), intent);
    };
    let action = request.action;
    // A0a: an undo names no path (the WM's own copy says which file); nothing
    // is lent, and nothing is undone behind the lock.
    if action == PERMISSION_UNDO {
        // #138 review O1: a cap still out was revoked first (`serve`).
        if picker_core::refused_before_picker(action, WRITES) {
            return refuse(Refusal::ReadOnly, "", intent);
        }
        if lock::locked() {
            return refuse(Refusal::Locked, "", intent);
        }
        return Ok(Decision::Recorded(undo(intent)));
    }
    if !valid_path(path) {
        return refuse(Refusal::Path, path, intent);
    }
    if picker_core::refused_before_picker(action, WRITES) {
        return refuse(Refusal::ReadOnly, path, intent);
    }
    if session
        .denied
        .iter()
        .any(|(p, a)| p == path && *a == action)
    {
        return refuse(Refusal::DeniedThisSession, path, intent);
    }
    // Nothing is lent behind the lock, a standing grant included (#248
    // follow-up).
    if lock::locked() {
        return refuse(Refusal::Locked, path, intent);
    }
    let from_record = recorded(action, path);
    // A0a: the path lent is the owner's pick (a standing grant for the
    // suggestion is lent as it is, without the picker).
    let mut picked = String::from(path);
    let choice = if from_record {
        log(b"recorded", action, path);
        Choice::Always
    } else {
        note(ASKED, action, 0, path, intent);
        let (choice, pick) = ask(scene, session, focus, activator, escaped, action, path)?;
        if let Some(pick) = pick {
            picked = pick;
        }
        choice
    };
    if matches!(choice, Choice::Deny | Choice::Locked) {
        if choice == Choice::Locked {
            return refuse(Refusal::Locked, path, intent);
        }
        if session.denied.len() < DENIALS_MAX {
            session.denied.push((String::from(path), action));
        }
        return refuse(Refusal::Cancelled, path, intent);
    }
    // #138 review, Chad 5 note: nothing is lent once the lock has engaged,
    // whatever the picker answered just before it.
    if lock::locked() {
        return refuse(Refusal::Locked, &picked, intent);
    }
    // From here on, `path` is what the owner picked. The picker builds it
    // from the suggestion's folder and a listed name; it is checked again
    // all the same.
    let path = picked.as_str();
    if !valid_path(path) {
        return refuse(Refusal::Path, path, intent);
    }
    // The cap first: an Always is saved, and an answer logged, only for a
    // path the WM could open (#253 bounce item 2).
    let Some((cap, rights)) = derive(action, path) else {
        return refuse(Refusal::Open, path, intent);
    };
    // A0a: a write is lent only with the WM's copy kept to undo it.
    if action == PERMISSION_WRITE && !keep_for_undo(path) {
        let _ = sys_revoke(cap);
        return refuse(Refusal::NoUndo, path, intent);
    }
    // The record as it was before an Always is saved (put back if the
    // Always can't be logged).
    let mut before = None;
    let (status, kind) = if from_record {
        log(b"lent from record", action, path);
        (STATUS_PERMISSION_GRANTED_ALWAYS, LENT_FROM_RECORD)
    } else if choice == Choice::Once {
        log(b"answer=once", action, path);
        (STATUS_PERMISSION_GRANTED, ALLOWED_ONCE)
    } else {
        log(b"answer=always", action, path);
        before = Some(read_record().unwrap_or_default());
        // An Always that couldn't be saved is answered, and logged, as what
        // it is: a grant for this action only (Dexter 203 note).
        if record(action, path) {
            (STATUS_PERMISSION_GRANTED_ALWAYS, ALLOWED_ALWAYS)
        } else {
            log(b"record=failed", action, path);
            (STATUS_PERMISSION_GRANTED, ALLOWED_ONCE)
        }
    };
    // No action runs unrecorded: a lend the log can't hold isn't made.
    let noted = note(kind, action, 0, path, intent);
    // §1c: the owner recorded the grant again, and the log holds it, so a
    // revoke it was owed is superseded: it ends, with nothing logged (the
    // grant was never logged revoked, and it is active again).
    #[cfg(feature = "arthur-actions-standing")]
    if noted && kind == ALLOWED_ALWAYS {
        let (_, rights) = scope_rights(action);
        let _ = pending::end(path, rights.bits() as u16);
    }
    if !noted {
        let _ = sys_revoke(cap);
        // Nor is a grant saved that the log doesn't hold (PM, #253 AAG).
        if kind == ALLOWED_ALWAYS
            && let Some(before) = before
        {
            if login::write_whole(RECORD, &before) {
                log(b"record undone", action, path);
            } else {
                log(b"record undo=failed", action, path);
            }
        }
        return refuse(Refusal::Unlogged, path, intent);
    }
    // A write's copy becomes undoable only now that its lend is logged
    // (#138 review, Chad 6); if it can't be armed, the write isn't lent.
    if action == PERMISSION_WRITE && !arm_undo(path) {
        let _ = sys_revoke(cap);
        return refuse(Refusal::NoUndo, path, intent);
    }
    session.lend(cap, action, path, intent);
    Ok(Decision::Lend(Answer {
        status,
        lend: Some((cap, rights)),
        picked: Some(String::from(path)),
    }))
}

/// After the reply: lend the answer's cap over `surface`. `false`: the
/// client didn't take it (its session is over).
/// The cap (and its rights) the answer lends, if any (the client table's
/// bounded lend, `apps::lend_arthur`).
pub(super) fn lent(answer: &Answer) -> Option<(Handle, CapRights)> {
    answer.lend
}

/// The answer's reply, path or cap didn't reach Arthur in its bound (he
/// stalled, or closed his channel): the cap is revoked (its action logged as
/// ended), and the request is a refusal with its record (#138 re-check 2).
pub fn undelivered(session: &mut Session) {
    let Some((action, path, intent)) = session.lent_for.clone() else {
        // A refusal's (or an undo's) reply: its record is already appended.
        Line::new().s(b"PERMISSION reply undelivered\n").emit();
        return;
    };
    session.revoke_lent();
    let why = Refusal::Undelivered;
    log(why.line(), action, &path);
    let (record, reason) = why.record();
    note(record.kind() as u8, action, reason, &path, &intent);
}

/// `OP_PERMISSION_DONE`: the lent cap is revoked, through the cap graph, so
/// the client's copy is gone whatever it does with it. The control
/// (`arthur-actions-revoke-control`) leaves it lent.
pub fn done(session: &mut Session, outcome: u32) {
    session.settle();
    lent_now::clear();
    let revoked = session
        .lent
        .take()
        .filter(|_| !cfg!(feature = "arthur-actions-revoke-control"))
        .map(|cap| revoke_lent_cap(cap, None));
    if let Some((action, path, intent)) = session.lent_for.take() {
        note(DONE, action, outcome, &path, &intent);
    }
    Line::new()
        .s(b"PERMISSION done outcome=")
        .n(u64::from(outcome))
        .s(match revoked {
            Some(true) => b" revoked=1\n",
            Some(false) => b" revoked=failed\n",
            None => b" revoked=none\n",
        })
        .emit();
}

/// #138 review (Chad 5, Dexter O3): once the lock has engaged, a cap still
/// lent is revoked through the cap graph, and its action logged as done by the
/// WM (`DONE_LOCKED`), so nothing Arthur was lent outlives a locked screen.
/// The session loop calls this every turn; it does nothing unlocked or with
/// nothing lent.
pub fn revoke_if_locked(session: &mut Session) {
    // The lock's own transition revoked it (`on_lock`); this logs its end.
    session.settle();
    // A cap lent while locked can't happen (`decide` and `may_grant` refuse
    // it); kept as a second line all the same.
    if !lock::locked() || session.lent.is_none() {
        return;
    }
    lent_now::clear();
    if let Some(cap) = session.lent.take() {
        let _ = revoke_lent_cap(cap, None);
    }
    if let Some((action, path, intent)) = session.lent_for.take() {
        log(b"lent revoked reason=lock", action, &path);
        note(DONE, action, DONE_LOCKED, &path, &intent);
    }
}

/// An `OP_PERMISSION_DONE` naming another surface is refused, and logged
/// (#138 review, Chad 7).
pub fn refuse_done_identity() {
    note(REFUSED, 0, REASON_IDENTITY, "", "");
}

/// The session is over: a cap still lent is revoked (the `Drop` does the
/// same on an early return).
pub fn end(session: &mut Session) {
    session.revoke_lent();
}

/// Boot test: the session's Arthur, ended when the test is (the product's
/// Arthur never exits by itself).
#[cfg(any(feature = "arthur-actions-test", feature = "grants-owed-test"))]
static CLIENT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(u32::MAX);

#[cfg(any(feature = "arthur-actions-test", feature = "grants-owed-test"))]
pub fn note_client(process: libneo::ProcessHandle) {
    CLIENT.store(process.0, core::sync::atomic::Ordering::Release);
}

#[cfg(any(feature = "arthur-actions-test", feature = "grants-owed-test"))]
pub fn end_client() {
    let handle = CLIENT.load(core::sync::atomic::Ordering::Acquire);
    if handle != u32::MAX {
        let process = libneo::ProcessHandle(handle);
        let _ = libneo::sys_kill(process);
        let _ = libneo::sys_wait(process, 0);
    }
}

/// Boot test (`arthur-actions-test`): the files Arthur is asked to act on.
#[cfg(feature = "arthur-actions-test")]
pub fn seed() {
    super::action_log::seed();
    seed_record();
    seed_pick();
    for (path, text) in [
        ("/neofs/notes.txt", &b"buy milk"[..]),
        ("/neofs/todo.txt", &b"call ada"[..]),
        ("/neofs/escape.txt", &b"esc"[..]),
        ("/neofs/full.txt", &b"full"[..]),
        (NOLOG_PATH, &b"nolog"[..]),
    ] {
        if login::read_small_up_to(path, 64).is_none() && !login::write_whole(path, text) {
            Line::new()
                .s(b"PERMISSION seed failed path=")
                .s(path.as_bytes())
                .s(b"\n")
                .emit();
        }
    }
}

/// Boot test (A0a): two files whose names nothing on the volume sorts
/// between (the root also holds the WM's own markers, e.g.
/// `atrium-introduced`, which sorts between `a.txt` and `b.txt`), so Arthur's
/// suggestion (`zz-one.txt`) and the row below it (`zz-two.txt`) are known.
#[cfg(feature = "arthur-actions-test")]
fn seed_pick() {
    for (path, text) in [
        ("/neofs/zz-one.txt", &b"aaaa"[..]),
        ("/neofs/zz-two.txt", &b"bb"[..]),
    ] {
        if login::read_small_up_to(path, 64).is_none() && !login::write_whole(path, text) {
            Line::new()
                .s(b"PERMISSION seed failed path=")
                .s(path.as_bytes())
                .s(b"\n")
                .emit();
        }
    }
}

/// Boot test (Dexter 213 item 4): a first boot's record holds all it can
/// but two more read entries (one for `/neofs/todo.txt`, Always in boot 1),
/// so the next Always (`/neofs/full.txt`) can't be saved, by `MAX_GRANTS`
/// or the 4 KiB record, whichever binds first.
#[cfg(feature = "arthur-actions-test")]
fn seed_record() {
    if read_record().is_some() {
        return;
    }
    const FILLER: [&str; 10] = [
        "/neofs/s0.txt",
        "/neofs/s1.txt",
        "/neofs/s2.txt",
        "/neofs/s3.txt",
        "/neofs/s4.txt",
        "/neofs/s5.txt",
        "/neofs/s6.txt",
        "/neofs/s7.txt",
        "/neofs/s8.txt",
        "/neofs/s9.txt",
    ];
    let (scope, rights) = scope_rights(PERMISSION_READ);
    let entry = |resource| GrantEntry {
        scope,
        resource,
        rights,
        granted_by: "picker",
    };
    let mut entries = [GrantEntry::EMPTY; grant_store::MAX_GRANTS];
    let mut out = alloc::vec![0u8; RECORD_MAX];
    let mut n = 0;
    // A filler is no longer than `/neofs/full.txt`, so once a filler and
    // todo.txt no longer fit after `n` fillers, todo.txt and full.txt don't.
    while n + 2 <= entries.len() {
        entries[n] = entry(FILLER[n % FILLER.len()]);
        entries[n + 1] = entry("/neofs/todo.txt");
        if grant_store::serialize_grants(&entries[..n + 2], &mut out).is_none() {
            break;
        }
        n += 1;
    }
    let Some(len) = grant_store::serialize_grants(&entries[..n], &mut out) else {
        return;
    };
    if !login::write_whole(RECORD, &out[..len]) {
        Line::new()
            .s(b"PERMISSION seed failed path=record\n")
            .emit();
    }
}

/// How many entries the picker shows at once (the card holds 8 rows: the
/// title, the folder, these, the standing choice and the keys).
const PICKER_VISIBLE: usize = 4;

/// The WM's own listing of `dir` (absolute, ending in `/`), as (name,
/// kind) pairs: empty if it can't be read.
fn listing(dir: &str) -> Vec<(Vec<u8>, picker_core::Kind)> {
    let mut out = Vec::new();
    let Ok(handle) = sys_open(
        dir,
        OPEN_ROOT_TEMPORARY,
        FileRights::LOOKUP.union(FileRights::READDIR),
    ) else {
        return out;
    };
    let mut buf = [0u8; 1024];
    let mut cursor = 0u64;
    'pages: while out.len() < picker_core::ENTRIES_MAX * 2 {
        let n = libneo::sys_readdir(handle, &mut buf, &mut cursor);
        if n <= 0 {
            break;
        }
        let mut at = 0usize;
        while at < n as usize {
            let Ok(entry) = libneo::parse_dirent_v1(&buf[at..n as usize]) else {
                break 'pages;
            };
            out.push((
                entry.name.to_vec(),
                picker_core::Kind::from_dirent(entry.kind),
            ));
            at += entry.record_len as usize;
        }
    }
    let _ = sys_close(handle);
    out
}

/// A0a: the picker (THINK-2026-12-04 §A0.1), in the prompt's trusted view
/// (D4): the WM's own view and focus, the client held. It lists the
/// suggestion's folder from the WM's own root, the suggestion pre-selected;
/// Up/Down move, Space flips "whenever", Enter picks, Esc cancels. The lock
/// outranks it: locked, or locking while it is up, is a Deny. The pick comes
/// back with the choice (`None` for a deny).
fn ask(
    scene: &mut Scene,
    session: &mut Session,
    focus: &HomeFocus,
    client: Handle,
    escaped: bool,
    action: u16,
    path: &str,
) -> Result<(Choice, Option<String>), i32> {
    use picker_core::{Input, Mode, Outcome, Picker};
    if lock::locked() {
        log(b"answer=deny reason=locked", action, path);
        return Ok((Choice::Locked, None));
    }
    let (Some(mode), Some((dir, name))) = (
        Mode::from_action(action),
        picker_core::split_suggestion(path),
    ) else {
        log(b"refused reason=path", action, path);
        return Ok((Choice::Deny, None));
    };
    let entries = listing(dir);
    let mut picker = Picker::new(
        mode,
        dir,
        name,
        entries.iter().map(|(n, k)| (n.as_slice(), *k)),
    );
    // #138 review F4: no "whenever" until it can be taken back (A0b).
    if !STANDING {
        picker = picker.without_standing();
    }
    if sys_input_focus_activate(focus.activator) != 0 {
        return Err(250);
    }
    super::home::discard_queued(focus, b"permission");
    let screen = scene.geo.screen;
    let (shown, _) = lock::paint_view(
        scene,
        &mut session.plane,
        picker.rows(PICKER_VISIBLE),
        Default::default(),
        false,
        screen,
    );
    shown?;
    // Keys typed while the picker was drawn are dropped: a pick is a key
    // pressed with the picker on screen (#248 follow-up).
    super::home::discard_queued(focus, b"permission-drawn");
    log(b"picker", action, path);
    let outcome = loop {
        if lock::service(scene)? {
            break None;
        }
        let mut event = [0u8; INPUT_EVENT_V1_LEN];
        match sys_input_focus_recv(focus.events, &mut event) {
            0 => {}
            EAGAIN => {
                #[cfg(feature = "desktop-pointer")]
                scene.pointer_idle();
                libneo::sys_sched_yield();
                continue;
            }
            _ => return Err(251),
        }
        let input = match keys::decode(event) {
            Some(Key::Up) => Input::Up,
            Some(Key::Down) => Input::Down,
            Some(Key::Char(b' ')) => Input::ToggleStanding,
            Some(Key::Enter) => Input::Pick,
            Some(Key::Escape) => Input::Cancel,
            _ => continue,
        };
        if let Some(outcome) = picker.input(input) {
            break Some(outcome);
        }
        // Moved or flipped: draw it again.
        let (shown, _) = lock::paint_view(
            scene,
            &mut session.plane,
            picker.rows(PICKER_VISIBLE),
            Default::default(),
            false,
            screen,
        );
        shown?;
        if input == Input::ToggleStanding {
            Line::new()
                .s(b"PERMISSION picker standing=")
                .n(u64::from(picker.standing()))
                .s(b"\n")
                .emit();
        }
    };
    let (choice, pick) = match outcome {
        None => (Choice::Locked, None),
        Some(Outcome::Cancelled) => (Choice::Deny, None),
        Some(Outcome::Picked {
            path: pick,
            standing,
        }) => {
            Line::new()
                .s(b"PERMISSION picked path=")
                .s(pick.as_bytes())
                .s(if standing {
                    b" standing=1\n"
                } else {
                    b" standing=0\n"
                })
                .emit();
            (
                if standing {
                    Choice::Always
                } else {
                    Choice::Once
                },
                Some(pick),
            )
        }
    };
    // Locked meanwhile: the lock owns the route and gives it back to the
    // client at unlock; the picker only withdraws.
    // The route goes back to its owner before the picker (#248 bounce F2):
    // the client, or, escaped, the WM's own focus. Through `swap_to`, so the
    // lock knows the owner to restore.
    if !lock::locked() {
        let owner = if escaped { focus.activator } else { client };
        super::home::swap_to(owner, 252)?;
        Line::new()
            .s(if escaped {
                b"PERMISSION route restored to=wm\n"
            } else {
                b"PERMISSION route restored to=client\n"
            })
            .emit();
        let whole = scene.home.is_none();
        scene.present(whole, screen).map_err(|c| 100 + c)?;
    } else {
        log(b"answer=deny reason=locked", action, path);
    }
    Ok((choice, pick))
}

/// A0b-2: the grants view's rows, behind [`super::grants::grants_list`].
#[cfg(feature = "arthur-actions-standing")]
pub(super) mod hand {
    use super::*;
    use arthur_view_core::revoke::{self, Lent, Record};
    use arthur_view_core::{Entry, GrantId, Kind, RevokeResult, Scope, outcome};

    /// The action a record entry grants: a write entry is a write, and a
    /// `file_read` entry with `READDIR` is a list (a folder), else a read.
    fn entry_action(scope: ScopeKind, rights: FileRights) -> u16 {
        match scope {
            ScopeKind::FileWrite => PERMISSION_WRITE,
            _ if rights.bits() & FileRights::READDIR.bits() != 0 => PERMISSION_LIST,
            _ => PERMISSION_READ,
        }
    }

    fn row(action: u16, rights: u16, scope: Scope, path: &str) -> Entry {
        Entry {
            kind: Kind::Grant,
            outcome: outcome::GRANT_ACTIVE,
            turn: 0,
            log_seq: 0,
            time_s: 0,
            action,
            rights,
            scope,
            path: String::from(path),
            intent: String::new(),
        }
    }

    /// One row per standing entry in the record (none if it is absent,
    /// unreadable or malformed: the WM lends nothing from such a record),
    /// then the cap lent now, if any, as a this-request row.
    pub fn rows() -> Vec<Entry> {
        let mut rows = Vec::new();
        if let Some(bytes) = read_record() {
            let mut entries = [GrantEntry::EMPTY; grant_store::MAX_GRANTS];
            if let Ok(n) = grant_store::parse_grants(&bytes, &mut entries) {
                for e in &entries[..n] {
                    // One row per grant (§1c): a record written before
                    // recording was an upsert may hold a grant twice.
                    let rights = e.rights.bits() as u16;
                    if rows
                        .iter()
                        .any(|r: &Entry| r.path == e.resource && r.rights == rights)
                    {
                        continue;
                    }
                    rows.push(row(
                        entry_action(e.scope, e.rights),
                        e.rights.bits() as u16,
                        Scope::Standing,
                        e.resource,
                    ));
                }
            }
        }
        // Seat M: a grant whose record entry is gone but whose cap is still
        // owed a revoke (a mark) is still Arthur's: it stays a row, so the
        // owner can retry it, until the cap goes.
        pending::each(|path, rights| {
            let action = entry_action(scope_of(rights), FileRights(u32::from(rights)));
            let listed = rows.iter().any(|r: &Entry| {
                r.scope == Scope::Standing && r.path == path && r.rights == rights
            });
            if !listed {
                rows.push(row(action, rights, Scope::Standing, path));
            }
        });
        let standing = rows.len();
        if let Some((_, action, path)) = lent_now::peek() {
            let (_, rights) = scope_rights(action);
            rows.push(row(action, rights.bits() as u16, Scope::ThisRequest, &path));
        }
        Line::new()
            .s(b"GRANTS fill rows=")
            .n(rows.len() as u64)
            .s(b" standing=")
            .n(standing as u64)
            .s(b" lent=")
            .n((rows.len() - standing) as u64)
            .s(b"\n")
            .emit();
        rows
    }

    /// Whether the record, read again, durably lacks the grant (`path`,
    /// `rights`): drained first unless `durable` says an earlier step 1
    /// already made the removal durable (Atlas 893 F1). A drain alone proves
    /// only that whatever the record holds is on disk, so it is always
    /// followed by the read.
    pub(in super::super) fn record_lacks(path: &str, rights: u16, durable: bool) -> bool {
        if !durable && !drain_record() {
            return false;
        }
        matches!(
            read_record_checked().map(|after| find(&after, scope_of(rights), path, rights)),
            Ok(Record::Absent | Record::NoMatch)
        )
    }

    /// The record's scope for a grant with `rights`: a grant that can write
    /// is a `file_write` entry, any other a `file_read` one.
    fn scope_of(rights: u16) -> ScopeKind {
        if u32::from(rights) & FileRights::WRITE.bits() != 0 {
            ScopeKind::FileWrite
        } else {
            ScopeKind::FileRead
        }
    }

    /// What the record holds for `id`, matched the way `revoke_grant_exact`
    /// matches: by scope, path and rights.
    fn find(bytes: &Option<Vec<u8>>, scope: ScopeKind, path: &str, rights: u16) -> Record {
        let Some(bytes) = bytes else {
            return Record::Absent;
        };
        let mut entries = [GrantEntry::EMPTY; grant_store::MAX_GRANTS];
        match grant_store::parse_grants(bytes, &mut entries) {
            Err(_) => Record::Absent,
            // Atlas 951 F1: the exact grant, rights included.
            Ok(n)
                if grant_store::holds_grant(
                    &entries[..n],
                    scope,
                    path,
                    FileRights(u32::from(rights)),
                ) =>
            {
                Record::Match
            }
            Ok(_) => Record::NoMatch,
        }
    }

    /// The cap graph's revoke of `cap`: `true` once the kernel confirms it.
    /// Boot test (`login_grants_revoke`): the first two cap revokes are
    /// reported refused, as a kernel refusal would be, without calling the
    /// kernel; the cap stays live, and a retry goes through.
    fn revoke_cap(cap: Handle, own: Option<(&str, u16)>) -> bool {
        #[cfg(all(
            feature = "grants-revoke-test",
            not(feature = "grants-revoke-crash-test"),
            not(feature = "grants-revoke-once-test")
        ))]
        {
            // The first two: one per grant in Janus 735's sequence.
            static REFUSED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
            if REFUSED.fetch_add(1, Ordering::AcqRel) < 2 {
                return false;
            }
        }
        super::revoke_lent_cap(cap, own)
    }

    /// Step 1: the record durably without the grant's entry (Depak 721 F1,
    /// 755). `present`: the record read now has it. If so it is rewritten
    /// without it through `login::replace_whole`, which must itself succeed
    /// (its rename drained by its fsync); if not (a retry after a failure
    /// that already touched the cache), the volume is drained. Either way the
    /// record is then read back, as a second check, never a substitute.
    fn durable_absent(
        bytes: Option<&[u8]>,
        present: bool,
        scope: ScopeKind,
        path: &str,
        rights: u16,
    ) -> bool {
        // Control: the record is left as it was, and reported removed (the
        // next request is then lent from it). Its first try fails, as the
        // scenario's injected fsync failure makes the real one fail, so the
        // control's tries line up with the script's.
        if cfg!(feature = "arthur-actions-revoke-record-control") {
            static TRIED: core::sync::atomic::AtomicBool =
                core::sync::atomic::AtomicBool::new(false);
            return TRIED.swap(true, Ordering::AcqRel);
        }
        let done = if present {
            let Some(bytes) = bytes else {
                return false;
            };
            let mut out = alloc::vec![0u8; RECORD_MAX];
            // Atlas 951 F1: only this exact grant; another grant on the path
            // with other rights stays.
            let Ok(o) = grant_store::revoke_grant_exact(
                bytes,
                scope,
                path,
                FileRights(u32::from(rights)),
                &mut out,
            ) else {
                return false;
            };
            login::replace_whole(RECORD_DIR, RECORD_NAME, &out[..o.bytes_written])
        } else {
            super::drain_record()
        };
        done && matches!(
            read_record_checked().map(|after| find(&after, scope, path, rights)),
            Ok(Record::Absent | Record::NoMatch)
        )
    }

    /// Boot test (`login_grants_revoke_crash_*`): the step this build stops
    /// after, as a crash or power cut would stop the WM there.
    #[cfg(feature = "grants-revoke-crash-test")]
    const CRASH_AT: &[u8] = if cfg!(feature = "grants-revoke-crash-new") {
        b"new"
    } else if cfg!(feature = "grants-revoke-crash-unlinked") {
        b"unlinked"
    } else if cfg!(feature = "grants-revoke-crash-renamed") {
        b"renamed"
    } else if cfg!(feature = "grants-revoke-crash-undrained") {
        b"undrained"
    } else {
        b"revoked"
    };

    /// Boot test: the WM stops here if `step` is this build's, after its
    /// line (the last it prints). Steps: `new` (the replacement written and
    /// fsynced), `unlinked` (the old record unlinked, and drained),
    /// `undrained` (the replacement renamed in, not yet drained), `renamed`
    /// (renamed in and drained), `revoked` (the cap revoked, the log not yet
    /// written).
    #[cfg(feature = "grants-revoke-crash-test")]
    pub fn crash_seam(step: &[u8]) {
        if step != CRASH_AT {
            return;
        }
        Line::new()
            .s(b"PERMISSION revoke crash seam after=")
            .s(step)
            .s(b"\n")
            .emit();
        libneo::sys_exit(0);
    }

    fn failed(why: &[u8], action: u16, path: &str) -> RevokeResult {
        Line::new()
            .s(b"PERMISSION grant revoke failed reason=")
            .s(why)
            .s(b" action=")
            .s(verb(action).as_bytes())
            .s(b" path=")
            .s(path.as_bytes())
            .s(b"\n")
            .emit();
        let _ = note(
            REFUSED,
            action,
            action_log_core::REFUSED_REVOKE_FAILED,
            path,
            "",
        );
        RevokeResult::Failed
    }

    /// A hand revoke (THINK-2026-12-04-arthur-acts-A0b2 §1, amended
    /// 2026-12-07 after Depak 721): in this order,
    /// 1. the record without the grant's entry, made durable;
    /// 2. the lent cap from the grant, through the cap graph, its result
    ///    checked;
    /// 3. `GrantRevoked`, naming the revoked grant's own action.
    ///
    /// A crash after step 1 leaves a cap that dies with the WM and no grant;
    /// before it, nothing changed. Step 1 failing changes nothing: `Failed`.
    /// Step 2 failing after step 1: `Failed`, the cap kept lent and marked
    /// pending, so the retry revokes it; the record no longer re-arms it.
    /// Fails closed: an unreadable record still has its lent cap revoked,
    /// and is `Failed`, never `NotFound`.
    pub fn revoke(id: &GrantId) -> RevokeResult {
        let scope = scope_of(id.rights);
        let lent = lent_now::peek();
        // Depak 721 F2: the log names the grant revoked, by its own action;
        // a this-request grant is the cap lent now, so its action is that.
        let action = match (&lent, id.standing) {
            (Some((_, lent_action, _)), false) => *lent_action,
            _ => revoke::grant_action(id.rights),
        };
        // The grant's obligation, if an earlier try didn't finish (§1c).
        let owed = if id.standing {
            pending::get(&id.path, id.rights)
        } else {
            None
        };
        // Only a `Cap` obligation on the cap lent now is evidence about that
        // cap: it came from this grant. A `Record` one never is (Atlas 898
        // F1a): a cap lent since came from another grant.
        let owes_lent = matches!(
            (owed, lent.as_ref()),
            (Some(pending::Owed::Cap { cap, .. }), Some((lent_cap, _, _))) if cap == *lent_cap
        );
        // A refused cap revoke must find a slot to remember it in; with none
        // free, nothing is changed (Janus 735 item 4).
        // Seat M: that is `Busy`, not `Failed`: nothing was tried, and the
        // marks clear as their caps go (Arthur's done, the lock, his
        // session's end), after which the same revoke goes through.
        if id.standing && !pending::admits(&id.path, id.rights) {
            log(b"grant revoke busy reason=pending-full", action, &id.path);
            return RevokeResult::Busy;
        }
        // A this-request grant is never in the record, so it isn't read.
        let (bytes, actual) = if !id.standing {
            (None, Record::Absent)
        } else {
            match read_record_checked() {
                Err(()) => (None, Record::Unreadable),
                Ok(bytes) => {
                    let record = find(&bytes, scope, &id.path, id.rights);
                    (bytes, record)
                }
            }
        };
        // A grant owed the cap lent now is planned as still in the record,
        // so that cap is revoked; any other obligation plans on the record
        // as read.
        let record = match actual {
            Record::Absent | Record::NoMatch if owes_lent => Record::Match,
            _ => actual,
        };
        let lent_view = lent.as_ref().map(|(_, action, path)| Lent {
            path,
            rights: scope_rights(*action).1.bits() as u16,
        });
        let plan = revoke::plan(id, record, lent_view);
        // 1. The record, durably without the entry. It always runs for a
        // standing grant whose record could be read: a mark never skips it
        // (PM, after Depak 755). `NotFound` is said only once the absence is
        // durable too.
        if id.standing && actual != Record::Unreadable {
            let present = actual == Record::Match;
            if !durable_absent(bytes.as_deref(), present, scope, &id.path, id.rights) {
                // The cache may already lack the entry: the revoke stays
                // owed, to the cap lent from the grant if one is, else to
                // the record (its row must survive either way).
                let owed = match lent.as_ref() {
                    Some((cap, _, _)) if plan.revoke_lent => pending::Owed::Cap {
                        cap: *cap,
                        durable: false,
                    },
                    _ => pending::Owed::Record,
                };
                // `admits` was checked above.
                let _ = pending::set(&id.path, id.rights, owed);
                return failed(b"record", action, &id.path);
            }
            if present {
                log(b"grant removed from record", action, &id.path);
                #[cfg(feature = "grants-revoke-crash-test")]
                crash_seam(b"renamed");
            } else {
                // An earlier try's rename left the cache without the entry;
                // this try made that absence durable.
                log(b"grant absence drained", action, &id.path);
            }
        }
        // 2. The lent cap, confirmed by the kernel.
        if plan.revoke_lent
            && let Some((cap, lent_action, path)) = lent
            // Still the same cap (the WM is one thread; this is belt and
            // braces): it goes now, and the session logs its `Done`.
            && lent_now::take_if(cap, lent_action)
        {
            // A standing grant logs its own `GrantRevoked` below; a
            // this-request revoke logs none, so every grant marked on the cap
            // is logged by `revoke_lent_cap`.
            let own = (id.standing && actual != Record::Unreadable)
                .then_some((id.path.as_str(), id.rights));
            if !revoke_cap(cap, own) {
                // Janus 720: the kernel refused, so Arthur can still use the
                // cap. Nothing is reported gone: the cap goes back where the
                // lock and the session find it, and the view says "try again".
                // Step 1 held (the record durably lacks the entry), and the
                // cap is marked owed for the retry.
                lent_now::set(cap, lent_action, &path);
                if plan.rewrite {
                    // `admits` was checked above.
                    let _ = pending::set(
                        &id.path,
                        id.rights,
                        pending::Owed::Cap { cap, durable: true },
                    );
                }
                log(b"lent revoke failed reason=hand", lent_action, &path);
                return failed(b"cap", action, &id.path);
            }
            // `revoke_lent_cap` has logged every other grant marked on this
            // cap (their marks are cleared); this grant's is below.
            lent_now::REVOKED.store(DONE_REVOKED, Ordering::Release);
            log(b"lent revoked reason=hand", lent_action, &path);
            #[cfg(feature = "grants-revoke-crash-test")]
            crash_seam(b"revoked");
        }
        // 3. The log.
        let mut result = plan.result.unwrap_or(RevokeResult::Revoked);
        // The record durably lacks the grant now (step 1 held), and any cap
        // from it went: its obligation ends here, before the log, so the
        // revoke is logged once. A grant that was owed is reported
        // `Revoked`: this try finished it.
        if id.standing
            && actual != Record::Unreadable
            && matches!(result, RevokeResult::Revoked | RevokeResult::NotFound)
            && pending::end(&id.path, id.rights)
        {
            result = RevokeResult::Revoked;
        }
        match result {
            RevokeResult::Revoked => {
                log(b"grant revoked", action, &id.path);
                // Depak 721: a revoke can't be refused once its cap is gone,
                // so an append that fails is said, not hidden.
                if !note(GRANT_REVOKED, action, 0, &id.path, "") {
                    log(b"grant revoked unlogged", action, &id.path);
                }
            }
            RevokeResult::Failed => {
                let _ = failed(b"record", action, &id.path);
            }
            RevokeResult::NotFound => log(b"grant revoke not-found", action, &id.path),
            // The plan never says busy; that is decided above.
            RevokeResult::Busy => {}
        }
        result
    }
}

/// Boot test (`login_grants_revoke`): todo.txt, and a record with a
/// standing read of it and a standing write (Depak 721 F2: a revoke of one
/// must name that one), as "whenever" picks write them (those picks are
/// `login_arthur_permission`'s). The crash leg seeds the read only.
#[cfg(feature = "grants-revoke-test")]
pub fn seed_revoke() {
    let path = "/neofs/todo.txt";
    let mut ok =
        login::read_small_up_to(path, 64).is_some() || login::write_whole(path, b"call ada");
    if read_record().is_none() {
        let entry = |action| {
            let (scope, rights) = scope_rights(action);
            GrantEntry {
                scope,
                resource: path,
                rights,
                granted_by: "picker",
            }
        };
        // The crash legs: todo.txt's read, and a sibling grant (a read of
        // notes.txt) that every cut must leave standing (Janus 735 item 2).
        // The once and regrant legs (Atlas 898 F1a) seed the same: todo.txt's
        // read alone, so a new read of it opens the picker once it's gone.
        let crash = cfg!(any(
            feature = "grants-revoke-crash-test",
            feature = "grants-revoke-once-test"
        ));
        let (scope, rights) = scope_rights(PERMISSION_READ);
        let sibling = GrantEntry {
            scope,
            resource: "/neofs/notes.txt",
            rights,
            granted_by: "picker",
        };
        let entries = if crash {
            [entry(PERMISSION_READ), sibling]
        } else {
            [entry(PERMISSION_READ), entry(PERMISSION_WRITE)]
        };
        let mut out = alloc::vec![0u8; RECORD_MAX];
        ok &= grant_store::serialize_grants(&entries, &mut out)
            .is_some_and(|len| login::write_whole(RECORD, &out[..len]));
        if crash {
            ok &= login::read_small_up_to("/neofs/notes.txt", 64).is_some()
                || login::write_whole("/neofs/notes.txt", b"buy milk");
        }
    }
    // Atlas 934 R1 (`login_grants_revoke_upsert`): a file that sorts just
    // before todo.txt, so the picker suggesting it reaches todo.txt in one
    // Down.
    #[cfg(feature = "grants-revoke-upsert-test")]
    {
        ok &= login::read_small_up_to("/neofs/tobe.txt", 64).is_some()
            || login::write_whole("/neofs/tobe.txt", b"to be read");
    }
    if !ok {
        Line::new()
            .s(b"PERMISSION seed failed path=/neofs/todo.txt\n")
            .emit();
    }
}
