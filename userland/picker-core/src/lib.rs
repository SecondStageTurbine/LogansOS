// SPDX-License-Identifier: MPL-2.0
//! A0a (`docs/THINK-2026-12-04-arthur-acts.md` §A0.1): the file picker that is
//! the grant. When Arthur needs a file, the owner picks it in a WM-owned
//! trusted view, and the pick, not Arthur's request, decides what is lent
//! (the powerbox). This crate is the picker's state and meaning, with no I/O
//! and no syscalls, so the WM drives it on the desktop and Seat M's scene
//! code draws it (and tests that drawing) on the host.
//!
//! - [`Picker::new`] takes the mode, Arthur's suggestion and the listing the
//!   WM read from its own root. Hidden names (a leading `.`: `.system/`,
//!   `.arthur/`) are never shown, nor are entries the mode can't use.
//! - [`Picker::input`] takes the owner's input (the WM decodes keys; Seat M
//!   may add pointer clicks that map to the same inputs) and, once the owner
//!   picks or cancels, gives the [`Outcome`].
//! - [`Picker::rows`] is the text view the WM's plain trusted view draws.
//!   Its words come from the mode, never from Arthur.
//! - [`Outcome::encode`] / [`decode`] are `APK1`, the outcome's canonical
//!   bytes (hand-laid example in the THINK and in `tests.rs`).
//!
//! What a pick confers is fixed by the mode ([`Mode`]); the WM derives the
//! cap. The suggestion only pre-selects a row: it is never the authority.

#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

/// What Arthur asks the owner to choose. The values are the atrium
/// `OP_PERMISSION` action ids (`PERMISSION_READ`, `_LIST`, `_WRITE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// A file to read: a pick grants `READ` on that one file.
    Open = 1,
    /// A folder to look in: a pick grants `LOOKUP`|`READDIR` on that folder.
    Folder = 2,
    /// A file to read and change: a pick grants `READ`|`WRITE` on that one
    /// file. Only offered when the session allows writes.
    Edit = 3,
}

impl Mode {
    pub const fn from_action(action: u16) -> Option<Self> {
        match action {
            1 => Some(Self::Open),
            2 => Some(Self::Folder),
            3 => Some(Self::Edit),
            _ => None,
        }
    }

    /// The picker's title: fixed words per mode.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Open => "Choose a file for Arthur to read",
            Self::Folder => "Choose a folder for Arthur to look in",
            Self::Edit => "Choose a file for Arthur to read and change",
        }
    }

    fn shows(self, kind: Kind) -> bool {
        match self {
            Self::Open | Self::Edit => kind == Kind::File,
            Self::Folder => kind == Kind::Folder,
        }
    }
}

/// An entry's kind, as the WM read it (`NEO_DIRENT_KIND_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    /// Anything else (a symlink, a model): never shown.
    Other,
}

impl Kind {
    /// From a NeoFS dirent kind byte.
    pub const fn from_dirent(kind: u8) -> Self {
        match kind {
            1 => Self::Folder,
            2 => Self::File,
            _ => Self::Other,
        }
    }
}

/// The owner's input to the picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Up,
    Down,
    /// Flip "Let Arthur use this whenever it needs to".
    ToggleStanding,
    Pick,
    Cancel,
}

/// How the picker ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The owner picked `path`; `standing`: they also chose "whenever it
    /// needs to" (recorded); otherwise it is for this request only.
    Picked {
        path: String,
        standing: bool,
    },
    Cancelled,
}

/// The longest path a pick can produce (the atrium `PERMISSION_PATH_MAX`).
pub const PATH_MAX: usize = 255;
/// The most entries a picker holds (more are not shown).
pub const ENTRIES_MAX: usize = 64;
/// The longest entry name NeoFS allows.
const NAME_MAX: usize = 47;

/// One shown entry.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    name: String,
}

/// The picker's state.
#[derive(Clone, Debug)]
pub struct Picker {
    mode: Mode,
    /// The folder shown, absolute, with a trailing `/`.
    dir: String,
    entries: Vec<Entry>,
    selected: usize,
    standing: bool,
    /// Whether "whenever" is offered at all (#138 review F4: not in image A
    /// until revoke and the grants view exist, A0b).
    standing_offered: bool,
}

/// A path the WM will list or lend (the owner's files only): absolute, under
/// `/neofs/`, at least one component below it, printable ASCII without `"` or
/// `\`, no empty, `.` or `..` component, and **no component that starts with
/// a dot anywhere in it** (`.system/`, `.arthur/`, any hidden folder or file;
/// #138 review: Dexter F1, Chad 3). A trailing `/` (a folder) is allowed.
pub fn valid_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/neofs/") else {
        return false;
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    !rest.is_empty()
        && path.len() <= PATH_MAX
        && path
            .bytes()
            .all(|b| (0x20..0x7f).contains(&b) && b != b'"' && b != b'\\')
        && rest
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.'))
}

/// The WM's read-only switch (THINK-2026-10-30-l1.3 D7): with writes off, a
/// write or an undo is refused before any picker (#138 review O6: the rule as a
/// host-tested function).
pub const fn refused_before_picker(action: u16, writes_on: bool) -> bool {
    !writes_on && (action == Mode::Edit as u16 || action == 4)
}

/// Split a suggestion into the folder to show and the name to pre-select:
/// `/neofs/a/b.txt` → (`/neofs/a/`, `b.txt`); a folder suggestion's trailing
/// `/` is dropped first. `None` for anything not absolute under `/neofs/`.
pub fn split_suggestion(suggestion: &str) -> Option<(&str, &str)> {
    if !valid_path(suggestion) {
        return None;
    }
    let trimmed = suggestion.strip_suffix('/').unwrap_or(suggestion);
    let cut = trimmed.rfind('/')?;
    Some((&trimmed[..=cut], &trimmed[cut + 1..]))
}

fn shown_name(name: &[u8]) -> Option<&str> {
    let name = core::str::from_utf8(name).ok()?;
    let ok = !name.is_empty()
        && name.len() <= NAME_MAX
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| (0x20..0x7f).contains(&b) && b != b'/' && b != b'"' && b != b'\\');
    ok.then_some(name)
}

impl Picker {
    /// A picker for `mode` over `dir` (absolute, ending in `/`), the entries
    /// `listing` gives as (name, kind), with `preselect`'s row selected if it
    /// is shown. Entries are sorted by name; hidden, unusable and malformed
    /// names are dropped.
    pub fn new<'a>(
        mode: Mode,
        dir: &str,
        preselect: &str,
        listing: impl IntoIterator<Item = (&'a [u8], Kind)>,
    ) -> Self {
        let mut entries: Vec<Entry> = listing
            .into_iter()
            .filter(|(_, kind)| mode.shows(*kind))
            .filter_map(|(name, _)| shown_name(name))
            .take(ENTRIES_MAX)
            .map(|name| Entry {
                name: String::from(name),
            })
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries.dedup();
        let selected = entries
            .iter()
            .position(|e| e.name == preselect)
            .unwrap_or(0);
        Self {
            mode,
            dir: String::from(dir),
            entries,
            selected,
            standing: false,
            standing_offered: true,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn standing(&self) -> bool {
        self.standing
    }

    /// The same picker without "Let Arthur use this whenever it needs to":
    /// its row and key are not shown and Space does nothing, so every pick is
    /// for this request only.
    pub fn without_standing(mut self) -> Self {
        self.standing_offered = false;
        self.standing = false;
        self
    }

    /// The selected entry's full path (`None`: nothing to pick).
    pub fn selected_path(&self) -> Option<String> {
        let entry = self.entries.get(self.selected)?;
        let mut path = self.dir.clone();
        path.push_str(&entry.name);
        if self.mode == Mode::Folder {
            path.push('/');
        }
        (path.len() <= PATH_MAX).then_some(path)
    }

    /// The owner's input; `Some` once the picker is over.
    pub fn input(&mut self, input: Input) -> Option<Outcome> {
        match input {
            Input::Up => {
                self.selected = self.selected.saturating_sub(1);
                None
            }
            Input::Down => {
                if self.selected + 1 < self.entries.len() {
                    self.selected += 1;
                }
                None
            }
            Input::ToggleStanding => {
                if self.standing_offered {
                    self.standing = !self.standing;
                }
                None
            }
            // Nothing to pick: Pick does nothing (only Cancel ends it).
            Input::Pick => self.selected_path().map(|path| Outcome::Picked {
                path,
                standing: self.standing,
            }),
            Input::Cancel => Some(Outcome::Cancelled),
        }
    }

    /// The plain view: the title, the folder, up to `visible` entries around
    /// the selection (`>` marks it), the standing choice and the keys.
    pub fn rows(&self, visible: usize) -> Vec<String> {
        let mut rows = Vec::new();
        rows.push(String::from(self.mode.title()));
        rows.push(self.dir.clone());
        if self.entries.is_empty() {
            rows.push(String::from("  (nothing here to choose)"));
        } else {
            let visible = visible.max(1);
            let first = self
                .selected
                .saturating_sub(visible / 2)
                .min(self.entries.len().saturating_sub(visible));
            for (i, entry) in self.entries.iter().enumerate().skip(first).take(visible) {
                let mut row = String::from(if i == self.selected { "> " } else { "  " });
                row.push_str(&entry.name);
                if self.mode == Mode::Folder {
                    row.push('/');
                }
                rows.push(row);
            }
        }
        if self.standing_offered {
            rows.push(String::from(if self.standing {
                "[x] Let Arthur use this whenever it needs to"
            } else {
                "[ ] Let Arthur use this whenever it needs to"
            }));
            rows.push(String::from(
                "Up/Down choose   Space whenever   Enter pick   Esc cancel",
            ));
        } else {
            rows.push(String::from("Up/Down choose   Enter pick   Esc cancel"));
        }
        rows
    }
}

/// `APK1`: the outcome's canonical bytes. Little-endian; a 12-byte header,
/// then the picked path:
///
/// | Offset | Size | Field |
/// |---|---|---|
/// | 0 | 4 | magic `APK1` |
/// | 4 | 2 | version 1 |
/// | 6 | 1 | mode ([`Mode`] as its action id) |
/// | 7 | 1 | outcome: 0 picked, 1 cancelled |
/// | 8 | 1 | standing: 0 this request only, 1 whenever (0 when cancelled) |
/// | 9 | 1 | reserved, zero |
/// | 10 | 2 | path length (0 when cancelled) |
/// | 12 | n | the path, ASCII |
pub const MAGIC: [u8; 4] = *b"APK1";
pub const VERSION: u16 = 1;
pub const HEADER_LEN: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    Short,
    Magic,
    Version,
    Mode,
    Outcome,
    Standing,
    Reserved,
    Length,
    Path,
}

impl Outcome {
    /// `APK1` for this outcome of a picker in `mode`. `Err`: a picked path
    /// that [`valid_path`] refuses (#138 review O5: encode is bounded like
    /// decode).
    pub fn encode(&self, mode: Mode, out: &mut Vec<u8>) -> Result<(), DecodeError> {
        if let Outcome::Picked { path, .. } = self
            && !valid_path(path)
        {
            return Err(DecodeError::Path);
        }
        out.clear();
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.push(mode as u8);
        let (outcome, standing, path): (u8, u8, &str) = match self {
            Outcome::Picked { path, standing } => (0, u8::from(*standing), path),
            Outcome::Cancelled => (1, 0, ""),
        };
        out.push(outcome);
        out.push(standing);
        out.push(0);
        out.extend_from_slice(&(path.len() as u16).to_le_bytes());
        out.extend_from_slice(path.as_bytes());
        Ok(())
    }
}

/// Decode one whole `APK1` record.
pub fn decode(bytes: &[u8]) -> Result<(Mode, Outcome), DecodeError> {
    if bytes.len() < HEADER_LEN {
        return Err(DecodeError::Short);
    }
    if bytes[0..4] != MAGIC {
        return Err(DecodeError::Magic);
    }
    if u16::from_le_bytes([bytes[4], bytes[5]]) != VERSION {
        return Err(DecodeError::Version);
    }
    let mode = Mode::from_action(u16::from(bytes[6])).ok_or(DecodeError::Mode)?;
    let standing = match bytes[8] {
        0 => false,
        1 => true,
        _ => return Err(DecodeError::Standing),
    };
    if bytes[9] != 0 {
        return Err(DecodeError::Reserved);
    }
    let len = usize::from(u16::from_le_bytes([bytes[10], bytes[11]]));
    if bytes.len() != HEADER_LEN + len || len > PATH_MAX {
        return Err(DecodeError::Length);
    }
    let path = &bytes[HEADER_LEN..];
    match bytes[7] {
        0 => {
            // #138 review F2: the path is checked component by component
            // (absolute, under /neofs/, no `.`, `..` or hidden component).
            let path = core::str::from_utf8(path).map_err(|_| DecodeError::Path)?;
            if len == 0 || !valid_path(path) {
                return Err(DecodeError::Path);
            }
            let path = String::from(path);
            Ok((mode, Outcome::Picked { path, standing }))
        }
        1 => {
            if standing || len != 0 {
                return Err(DecodeError::Outcome);
            }
            Ok((mode, Outcome::Cancelled))
        }
        _ => Err(DecodeError::Outcome),
    }
}

pub mod refusal;
pub mod undo;

#[cfg(test)]
mod tests;
