// SPDX-License-Identifier: MPL-2.0
//! The editor's decisions, with no drawing and no syscalls (host KATs in
//! `tests.rs`):
//!
//! - [`map_key`], [`map_find_key`], [`map_prompt_key`]: a key press (a USB
//!   HID usage plus the HID modifier byte, as `InputEventV1` kind 1 carries
//!   them) to what it does, per mode (THINK §2's key map; nothing modal
//!   beyond the find field and the close prompt);
//! - [`access`]: D6, a handle without WRITE opens as a read-only view;
//! - [`open_refusal`]: what the window says when a file isn't opened
//!   (§3.3-§3.4: "this isn't a text file", "too large");
//! - [`Closer`]: the close prompt (Save, Don't save, Cancel, §5.4);
//! - [`save_message`]: a W1 save's outcome, as the status line says it;
//! - [`status_line`]: the status line's text (§2: the name, the unsaved mark,
//!   the line and column, and one message).
//!
//! Every string the window shows comes from the `editor` catalog
//! (`i18n_core::editor`), in the window's [`Lang`].
//!
//! D7 (an edit past the cap is refused whole) is `neo-edit-core`'s
//! `Document::check_cap`, the one check the core and the app share; the app
//! only says so ([`Message::TooLarge`]).

use alloc::format;
use alloc::string::{String, ToString};

pub use i18n_core::Lang;
pub use i18n_core::editor::Msg;
use i18n_core::editor::{format, text};

/// HID modifier byte bits (the boot-protocol byte the kernel passes on).
pub const MOD_LCTRL: u8 = 0x01;
pub const MOD_LSHIFT: u8 = 0x02;
pub const MOD_LALT: u8 = 0x04;
pub const MOD_RCTRL: u8 = 0x10;
pub const MOD_RSHIFT: u8 = 0x20;
pub const MOD_RALT: u8 = 0x40;

/// The HID usages the key map names (Keyboard/Keypad page).
pub mod usage {
    pub const A: u8 = 0x04;
    pub const C: u8 = 0x06;
    pub const D: u8 = 0x07;
    pub const F: u8 = 0x09;
    pub const S: u8 = 0x16;
    pub const V: u8 = 0x19;
    pub const W: u8 = 0x1a;
    pub const X: u8 = 0x1b;
    pub const Y: u8 = 0x1c;
    pub const Z: u8 = 0x1d;
    pub const ENTER: u8 = 0x28;
    pub const ESCAPE: u8 = 0x29;
    pub const BACKSPACE: u8 = 0x2a;
    pub const TAB: u8 = 0x2b;
    pub const SPACE: u8 = 0x2c;
    pub const HOME: u8 = 0x4a;
    pub const PAGE_UP: u8 = 0x4b;
    pub const DELETE: u8 = 0x4c;
    pub const END: u8 = 0x4d;
    pub const PAGE_DOWN: u8 = 0x4e;
    pub const RIGHT: u8 = 0x4f;
    pub const LEFT: u8 = 0x50;
    pub const DOWN: u8 = 0x51;
    pub const UP: u8 = 0x52;
    pub const KP_ENTER: u8 = 0x58;
}

/// libneo's errnos (`userland/libneo/src/lib.rs`), which a W1 save returns.
/// Mirrored so this crate stays host-only; `editor_app.rs` asserts they
/// match at compile time.
pub const EACCES: i64 = -13;
pub const EINVAL: i64 = -22;
pub const EIO: i64 = -5;
pub const ESTALE: i64 = -116;
pub const EISDIR: i64 = -21;

fn shift(mods: u8) -> bool {
    mods & (MOD_LSHIFT | MOD_RSHIFT) != 0
}
fn ctrl(mods: u8) -> bool {
    mods & (MOD_LCTRL | MOD_RCTRL) != 0
}
fn alt(mods: u8) -> bool {
    mods & (MOD_LALT | MOD_RALT) != 0
}

/// A cursor move. `Up`, `Down` and the page moves are visual (the wrap
/// cache's); the rest are `neo-edit-core`'s `Motion`s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    Up,
    Down,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    DocStart,
    DocEnd,
    PageUp,
    PageDown,
}

/// What a key press does while editing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// A printable character (the US layout, as the WM's own decoder).
    Insert(char),
    Newline,
    /// A tab character (drawn four spaces wide, THINK §2).
    Tab,
    Backspace,
    Delete,
    Move {
        to: Move,
        extend: bool,
    },
    SelectAll,
    Undo,
    Redo,
    Save,
    Close,
    Find,
    /// Ctrl+X, Ctrl+C, Ctrl+V: E3's, through the WM clipboard (C1). With the
    /// clipboard off (C1's switch), each shows [`Message::ClipboardLater`].
    Cut,
    Copy,
    Paste,
    /// A key the editor doesn't use.
    Nothing,
}

/// The US layout, as the WM's Home decoder has it (neo-atrium `keys.rs`,
/// and neo-term-core's encoder): letters, digits, space, punctuation.
pub fn printable(usage: u8, shifted: bool) -> Option<char> {
    const DIGITS_SHIFTED: &[u8; 10] = b"!@#$%^&*()";
    let byte = match usage {
        0x04..=0x1d => {
            let c = b'a' + (usage - 0x04);
            if shifted { c - 32 } else { c }
        }
        0x1e..=0x27 => {
            let i = (usage - 0x1e) as usize;
            if shifted {
                DIGITS_SHIFTED[i]
            } else {
                b"1234567890"[i]
            }
        }
        usage::SPACE => b' ',
        // 0x32 is the non-US `#` key; the US layout has none.
        0x2d..=0x38 if usage != 0x32 => {
            const PLAIN: &[u8; 12] = b"-=[]\\?;'`,./";
            const SHIFTED: &[u8; 12] = b"_+{}|?:\"~<>?";
            let i = (usage - 0x2d) as usize;
            if shifted { SHIFTED[i] } else { PLAIN[i] }
        }
        _ => return None,
    };
    Some(char::from(byte))
}

/// THINK §2's key map, while editing.
pub fn map_key(usage: u8, mods: u8) -> Command {
    use usage::*;
    let extend = shift(mods);
    let mv = |to| Command::Move { to, extend };
    if ctrl(mods) {
        return match usage {
            S => Command::Save,
            Z if extend => Command::Redo,
            Z => Command::Undo,
            Y => Command::Redo,
            A => Command::SelectAll,
            F => Command::Find,
            W => Command::Close,
            X => Command::Cut,
            C => Command::Copy,
            V => Command::Paste,
            LEFT => mv(Move::WordLeft),
            RIGHT => mv(Move::WordRight),
            HOME => mv(Move::DocStart),
            END => mv(Move::DocEnd),
            _ => Command::Nothing,
        };
    }
    match usage {
        LEFT => mv(Move::Left),
        RIGHT => mv(Move::Right),
        UP => mv(Move::Up),
        DOWN => mv(Move::Down),
        HOME => mv(Move::LineStart),
        END => mv(Move::LineEnd),
        PAGE_UP => mv(Move::PageUp),
        PAGE_DOWN => mv(Move::PageDown),
        ENTER | KP_ENTER => Command::Newline,
        TAB => Command::Tab,
        BACKSPACE => Command::Backspace,
        DELETE => Command::Delete,
        // Alt chords type nothing (no AltGr layout in the MVP).
        _ if alt(mods) => Command::Nothing,
        _ => printable(usage, extend).map_or(Command::Nothing, Command::Insert),
    }
}

/// What a key does while the find field is open (THINK §2: Ctrl+F, Enter /
/// Shift+Enter in find).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindKey {
    Char(char),
    Backspace,
    Next,
    Previous,
    /// Esc, or Ctrl+F again: back to the text, the match kept selected.
    Close,
    Nothing,
}

pub fn map_find_key(usage: u8, mods: u8) -> FindKey {
    use usage::*;
    match usage {
        ENTER | KP_ENTER if shift(mods) => FindKey::Previous,
        ENTER | KP_ENTER => FindKey::Next,
        ESCAPE => FindKey::Close,
        F if ctrl(mods) => FindKey::Close,
        BACKSPACE => FindKey::Backspace,
        _ if ctrl(mods) || alt(mods) => FindKey::Nothing,
        _ => printable(usage, shift(mods)).map_or(FindKey::Nothing, FindKey::Char),
    }
}

/// The close prompt's answers (THINK §5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Save,
    DontSave,
    Cancel,
}

/// The prompt's keys: S or Enter saves, D doesn't, Esc or C cancels.
pub fn map_prompt_key(usage: u8, mods: u8) -> Option<Answer> {
    use usage::*;
    if ctrl(mods) || alt(mods) {
        return None;
    }
    match usage {
        S | ENTER | KP_ENTER => Some(Answer::Save),
        D => Some(Answer::DontSave),
        ESCAPE | C => Some(Answer::Cancel),
        _ => None,
    }
}

/// How the file was opened (D6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    ReadWrite,
    /// D6 (J.c., 2026-12-02): a handle without WRITE is a read-only view:
    /// "read-only" in the title band, Save unavailable, no edits.
    ReadOnly,
}

/// `FileRights` bits (libneo `FileRights::READ` and `WRITE`).
pub const RIGHT_READ: u32 = 1 << 0;
pub const RIGHT_WRITE: u32 = 1 << 1;

/// D6: a file handle's rights decide how it opens; without READ it can't.
pub fn access(file_rights: u32) -> Option<Access> {
    if file_rights & RIGHT_READ == 0 {
        None
    } else if file_rights & RIGHT_WRITE == 0 {
        Some(Access::ReadOnly)
    } else {
        Some(Access::ReadWrite)
    }
}

/// Why the window shows no document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// §3.4: not UTF-8, or a NUL byte.
    NotText,
    /// §3.3: over 4 MiB.
    TooLarge,
    /// The handle can't be read (no READ right, or the read failed).
    Unreadable,
    /// Launched with no file (the Spine chip, before Files hands one, E2b).
    NoFile,
}

impl Refusal {
    /// The catalog row the refusal shows.
    pub fn msg(self) -> Msg {
        match self {
            Refusal::NotText => Msg::EditorRefuseNotText,
            Refusal::TooLarge => Msg::EditorRefuseTooLarge,
            Refusal::Unreadable => Msg::EditorRefuseUnreadable,
            Refusal::NoFile => Msg::EditorRefuseNoFile,
        }
    }

    pub fn text(self, lang: Lang) -> &'static str {
        text(lang, self.msg())
    }

    /// The word the scenario log uses.
    pub fn reason(self) -> &'static str {
        match self {
            Refusal::NotText => "not-text",
            Refusal::TooLarge => "too-large",
            Refusal::Unreadable => "unreadable",
            Refusal::NoFile => "no-file",
        }
    }
}

/// §3.3-§3.4 for an open: neo-edit-core's text test decides.
pub fn open_refusal(not_text: neo_edit_core::NotText) -> Refusal {
    match not_text {
        neo_edit_core::NotText::TooLarge => Refusal::TooLarge,
        neo_edit_core::NotText::InvalidUtf8 | neo_edit_core::NotText::Nul => Refusal::NotText,
    }
}

/// The status line's one message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Saved,
    /// D6: Ctrl+S on a read-only view.
    SaveUnavailable,
    /// D6: a key that would edit a read-only view.
    ReadOnly,
    /// D7: the edit would pass the cap; the document is unchanged.
    TooLarge,
    /// A W1 save failed; the document is kept, still unsaved.
    NotSaved(SaveFailure),
    NotFound,
    /// §3.4: a file with both CRLF and LF line ends is saved as LF.
    MixedEndings,
    /// §3.2: the undo history passed 1 MiB and its oldest edits went.
    HistoryTrimmed,
    /// E3: cut, copy and paste need the WM clipboard.
    ClipboardLater,
    /// E3: a paste with nothing copied.
    ClipEmpty,
    /// E3: a selection over [`CLIP_MAX`].
    ClipTooMuch,
    /// E3: the WM refused the copy or the paste.
    ClipUnavailable,
}

/// Why a W1 save failed (the errno `SYS_FILE_REPLACE` returned).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveFailure {
    /// `ESTALE`: another handle replaced the file first; nothing changed.
    Changed,
    /// `EACCES`: the handle has no WRITE right.
    NoPermission,
    /// `EINVAL`: past the cap, or the volume is full.
    NoSpace,
    /// `EIO`: the device failed.
    Device,
    Other,
}

impl Message {
    /// Every message, for the KATs that measure them.
    pub const ALL: [Message; 16] = [
        Message::Saved,
        Message::SaveUnavailable,
        Message::ReadOnly,
        Message::TooLarge,
        Message::NotSaved(SaveFailure::Changed),
        Message::NotSaved(SaveFailure::NoPermission),
        Message::NotSaved(SaveFailure::NoSpace),
        Message::NotSaved(SaveFailure::Device),
        Message::NotSaved(SaveFailure::Other),
        Message::NotFound,
        Message::MixedEndings,
        Message::HistoryTrimmed,
        Message::ClipboardLater,
        Message::ClipEmpty,
        Message::ClipTooMuch,
        Message::ClipUnavailable,
    ];

    /// The catalog row the message shows.
    pub fn msg(self) -> Msg {
        match self {
            Message::Saved => Msg::EditorSaved,
            Message::SaveUnavailable => Msg::EditorSaveUnavailable,
            Message::ReadOnly => Msg::EditorReadOnly,
            Message::TooLarge => Msg::EditorTooLarge,
            Message::NotSaved(SaveFailure::Changed) => Msg::EditorNotSavedChanged,
            Message::NotSaved(SaveFailure::NoPermission) => Msg::EditorNotSavedPermission,
            Message::NotSaved(SaveFailure::NoSpace) => Msg::EditorNotSavedSpace,
            Message::NotSaved(SaveFailure::Device) => Msg::EditorNotSavedDevice,
            Message::NotSaved(SaveFailure::Other) => Msg::EditorNotSaved,
            Message::NotFound => Msg::EditorNotFound,
            Message::MixedEndings => Msg::EditorMixedEndings,
            Message::HistoryTrimmed => Msg::EditorHistoryTrimmed,
            Message::ClipboardLater => Msg::EditorClipboardLater,
            Message::ClipEmpty => Msg::EditorClipEmpty,
            Message::ClipTooMuch => Msg::EditorClipTooMuch,
            Message::ClipUnavailable => Msg::EditorClipUnavailable,
        }
    }

    pub fn text(self, lang: Lang) -> &'static str {
        text(lang, self.msg())
    }
}

/// C1's cap (`atrium_protocol::CLIP_MAX`): the most a copy may hold.
pub const CLIP_MAX: usize = 65_536;
/// C1's statuses the editor tells apart (`atrium_protocol`): the copy was
/// over the cap; nothing was copied yet. Any other refusal is
/// [`Message::ClipUnavailable`].
pub const STATUS_CLIP_SIZE: u32 = 51;
pub const STATUS_CLIP_EMPTY: u32 = 54;

/// A refused C1 set or get as the status line's message.
pub fn clip_message(status: u32) -> Message {
    match status {
        STATUS_CLIP_SIZE => Message::ClipTooMuch,
        STATUS_CLIP_EMPTY => Message::ClipEmpty,
        _ => Message::ClipUnavailable,
    }
}

/// A W1 save's return value as the status line's message.
pub fn save_message(ret: i64) -> Message {
    match ret {
        0 => Message::Saved,
        ESTALE => Message::NotSaved(SaveFailure::Changed),
        EACCES => Message::NotSaved(SaveFailure::NoPermission),
        EINVAL => Message::NotSaved(SaveFailure::NoSpace),
        EIO => Message::NotSaved(SaveFailure::Device),
        _ => Message::NotSaved(SaveFailure::Other),
    }
}

/// D6: whether Save reaches W1 at all.
pub fn save_allowed(access: Access) -> bool {
    access == Access::ReadWrite
}

/// The close prompt (THINK §5.4): Ctrl+W on an unsaved document asks Save,
/// Don't save or Cancel; a saved one closes at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Closer {
    asking: bool,
    /// Save was answered; the window closes when the save succeeds.
    saving: bool,
}

/// What the app does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Close {
    /// End the window (exit).
    Exit,
    /// Show the prompt (or keep it shown).
    Ask,
    /// Save, then report the result to [`Closer::saved`].
    Save,
    /// Back to editing.
    Resume,
}

impl Closer {
    pub fn asking(&self) -> bool {
        self.asking
    }

    /// Ctrl+W (or the window's close).
    pub fn request(&mut self, dirty: bool) -> Close {
        if dirty {
            self.asking = true;
            Close::Ask
        } else {
            self.asking = false;
            Close::Exit
        }
    }

    /// An answer while the prompt is shown. Outside it, nothing happens.
    pub fn answer(&mut self, answer: Answer) -> Close {
        if !self.asking {
            return Close::Resume;
        }
        match answer {
            Answer::Save => {
                self.saving = true;
                Close::Save
            }
            Answer::DontSave => {
                self.asking = false;
                Close::Exit
            }
            Answer::Cancel => {
                self.asking = false;
                Close::Resume
            }
        }
    }

    /// The save the prompt asked for finished: closed on success; on a
    /// failure the prompt goes and the document stays, unsaved, with the
    /// failure on the status line (never closed with its changes lost).
    pub fn saved(&mut self, ok: bool) -> Close {
        let was_saving = self.saving;
        self.saving = false;
        self.asking = false;
        match (was_saving, ok) {
            (true, true) => Close::Exit,
            _ => Close::Resume,
        }
    }
}

/// The status line, left to right: the name and the unsaved mark, the
/// message (if any), and the line and column (1-based; the column counts
/// graphemes, a tab as one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusLine {
    pub left: String,
    pub message: Option<&'static str>,
    pub right: String,
}

pub fn status_line(
    lang: Lang,
    name: &str,
    dirty: bool,
    line: usize,
    col: usize,
    message: Option<Message>,
) -> StatusLine {
    StatusLine {
        left: if dirty {
            format!("{name} \u{2022}")
        } else {
            String::from(name)
        },
        message: message.map(|m| m.text(lang)),
        right: format(
            lang,
            Msg::EditorLineCol,
            &[&line.to_string(), &col.to_string()],
        ),
    }
}

/// The status line while the find field is open.
pub fn find_status(lang: Lang, query: &str, message: Option<Message>) -> StatusLine {
    StatusLine {
        left: format(lang, Msg::EditorFind, &[query]),
        message: message.map(|m| m.text(lang)),
        right: String::from(text(lang, Msg::EditorFindHint)),
    }
}

/// The title band (D6: "read-only" when the handle has no WRITE).
pub fn title(lang: Lang, name: &str, access: Access) -> String {
    match access {
        Access::ReadWrite => String::from(name),
        Access::ReadOnly => format!("{name} \u{2014} {}", text(lang, Msg::EditorReadOnlyMark)),
    }
}

/// The prompt's question.
pub fn prompt_question(lang: Lang, name: &str) -> String {
    format(lang, Msg::EditorPromptQuestion, &[name])
}

/// The prompt's buttons, in order, with the key each one names (the same
/// keys in every language).
pub const PROMPT_BUTTONS: [(Msg, Answer); 3] = [
    (Msg::EditorPromptSave, Answer::Save),
    (Msg::EditorPromptDontSave, Answer::DontSave),
    (Msg::EditorPromptCancel, Answer::Cancel),
];

/// A press counter for double and triple clicks (THINK §4.3): a press within
/// [`CLICK_MS`] of the last and within [`CLICK_SLOP`] px of it counts up, to
/// three; anything else starts at one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clicks {
    last: Option<(u64, i32, i32)>,
    count: u8,
}

pub const CLICK_MS: u64 = 500;
pub const CLICK_SLOP: i32 = 4;

impl Clicks {
    pub fn press(&mut self, now_ms: u64, x: i32, y: i32) -> u8 {
        let near = self.last.is_some_and(|(t, lx, ly)| {
            now_ms.saturating_sub(t) <= CLICK_MS
                && (x - lx).abs() <= CLICK_SLOP
                && (y - ly).abs() <= CLICK_SLOP
        });
        self.count = if near { self.count % 3 + 1 } else { 1 };
        self.last = Some((now_ms, x, y));
        self.count
    }
}

/// THINK §4.2: the caret blinks on the WM's clock (the monotonic clock the
/// WM animates with: there is no other clock a client shares with it), on
/// for [`BLINK_ON_MS`], off for [`BLINK_OFF_MS`], and is shown steady again
/// from any input (a key, a press, a scroll) so it never vanishes while the
/// user works. Under Reduce Motion (#191 §5) it doesn't blink at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blink {
    reduce_motion: bool,
    /// When the current on-phase started (the last input, or the open).
    since_ms: u64,
}

pub const BLINK_ON_MS: u64 = 530;
pub const BLINK_OFF_MS: u64 = 530;

impl Blink {
    pub const fn new(now_ms: u64, reduce_motion: bool) -> Self {
        Self {
            reduce_motion,
            since_ms: now_ms,
        }
    }

    /// Input: the caret is shown, and its on-phase starts over.
    pub fn reset(&mut self, now_ms: u64) {
        self.since_ms = now_ms;
    }

    /// Whether the caret is drawn at `now_ms`. A clock that reads earlier
    /// than the last reset (it never should) shows it.
    pub fn visible(&self, now_ms: u64) -> bool {
        if self.reduce_motion {
            return true;
        }
        let into = now_ms.saturating_sub(self.since_ms) % (BLINK_ON_MS + BLINK_OFF_MS);
        into < BLINK_ON_MS
    }

    /// When the caret next changes, for the app's wait; `None` when it never
    /// does (Reduce Motion).
    pub fn next_change(&self, now_ms: u64) -> Option<u64> {
        if self.reduce_motion {
            return None;
        }
        let period = BLINK_ON_MS + BLINK_OFF_MS;
        let elapsed = now_ms.saturating_sub(self.since_ms);
        let into = elapsed % period;
        let to = if into < BLINK_ON_MS {
            BLINK_ON_MS - into
        } else {
            period - into
        };
        Some(now_ms.max(self.since_ms) + to)
    }
}
