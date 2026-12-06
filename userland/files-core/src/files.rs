// SPDX-License-Identifier: MPL-2.0
//! The Files app's state: where it is, what it lists, what is selected, and
//! the operations, as an explicit state machine ([`Mode`]) driven by
//! [`Input`]s.
//!
//! Three rules hold throughout (Muse on #106, observation 1, and the F1a
//! dispatch item 6):
//! - **No listing outlives an operation.** Every operation, successful or
//!   not, ends with a fresh `readdir` of the current folder ([`Files::relist`]),
//!   and so does every stale error.
//! - **A stale folder falls back to the nearest ancestor that still opens**,
//!   says so ([`Msg::FilesErrStale`]), and lists it.
//! - **Files' own renames reopen the folder by its path** afterwards, so a
//!   rename's post-commit reload error (Muse observation 2) can't leave a
//!   handle behind; a stale reply to a rename that did commit is read back
//!   from the fresh listing.
//!
//! **The handle model.** A folder handle is bound to the folder it opened,
//! not to its path: F0's `readdir` is `ESTALE` once that folder changed by
//! any way but the handle (a create by path, an editor's save, another
//! process). A stale listing is a real event, handled here, not in the
//! adapter ([`Files::read_listing`]): the listing reopens the folder by its
//! path once and reads it again.
//! - It is the same folder, silently, when Files' own creates by path since
//!   the last listing explain the stale listing and the new listing holds
//!   exactly the names the last one held plus those creates
//!   ([`crate::fs::same_after_own_creates`]); a paste is the case.
//! - Anything else says so ([`Msg::FilesFolderChanged`]): another app
//!   changed the folder, even only a file's bytes (an editor's save), or
//!   replaced it with a different one at the same path (no inode identity
//!   crosses F0, so the two can't be told apart).
//! - The reopen failing means the folder is gone from its path: the
//!   listing is stale, and Files falls back as above ("That folder moved").

use crate::fs::{COPY_MAX, DIR_RIGHTS, FOLDER_MAX, Fs, FsError, Kind, NAME_MAX, Rights};
use crate::name::{self, NameError};
use crate::open_with::{EDITOR_RIGHTS, MODULE_EDITOR, OpenRequest, OpenWith, open_with};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use i18n_core::Lang;
use i18n_core::files::{Msg, text};

/// The most `readdir` batches one listing reads before it gives up: a folder
/// holds at most 64 entries, so a well-behaved volume ends far sooner.
const READDIR_BATCHES: usize = 4 * FOLDER_MAX;

/// One row of the listing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    pub name: String,
    pub kind: Kind,
    /// A file's bytes; a folder's entry count (`stat_at`'s size).
    pub size: u64,
}

/// What the user asks for. F1b maps keys and clicks to these.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    /// Move the selection.
    Up,
    Down,
    First,
    Last,
    /// Open the selection: a folder in place, a file with its app. In a
    /// dialog, the same as [`Input::Confirm`].
    Open,
    /// Go to the parent folder (never above Files' root).
    Parent,
    NewFolder,
    Rename,
    Delete,
    Copy,
    Paste,
    /// List the folder again.
    Refresh,
    /// Typing in the rename field.
    Char(char),
    Erase,
    Confirm,
    Cancel,
}

/// Where the state machine is.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Mode {
    Browse,
    /// Renaming `from`; `text` is the field.
    Naming {
        from: String,
        text: String,
    },
    /// Asking once before deleting `name`.
    ConfirmDelete {
        name: String,
        kind: Kind,
    },
}

/// The message line: one catalog row and its argument.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Note {
    pub msg: Msg,
    pub arg: Option<String>,
}

impl Note {
    const fn of(msg: Msg) -> Note {
        Note { msg, arg: None }
    }

    fn with(msg: Msg, arg: impl ToString) -> Note {
        Note {
            msg,
            arg: Some(arg.to_string()),
        }
    }
}

/// What F1b must do after an input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Effect {
    None,
    /// Open the file and hand it to the app ([`crate::open_with`]).
    OpenWith(OpenRequest),
}

/// The message for an error from F0's calls.
pub fn error_note(e: FsError) -> Note {
    match e {
        FsError::Stale => Note::of(Msg::FilesErrStale),
        FsError::Exists => Note::of(Msg::FilesErrExists),
        FsError::NotEmpty => Note::of(Msg::FilesErrNotEmpty),
        FsError::NoSpace => Note::of(Msg::FilesErrNoSpace),
        FsError::Refused => Note::of(Msg::FilesErrRefused),
        FsError::NameTooLong => Note::with(Msg::FilesNameTooLong, NAME_MAX),
        FsError::FolderFull => Note::with(Msg::FilesErrFolderFull, FOLDER_MAX),
        FsError::NotFound => Note::of(Msg::FilesErrNotFound),
        FsError::Busy => Note::of(Msg::FilesErrBusy),
        FsError::Retry => Note::of(Msg::FilesErrRetry),
        FsError::Io => Note::of(Msg::FilesErrIo),
        FsError::Invalid => Note::of(Msg::FilesErrInvalid),
        FsError::Other(errno) => Note::with(Msg::FilesErrOther, errno),
    }
}

/// The message for a name the check refuses.
pub fn name_note(e: NameError) -> Note {
    match e {
        NameError::Empty => Note::of(Msg::FilesNameEmpty),
        NameError::TooLong => Note::with(Msg::FilesNameTooLong, NAME_MAX),
        NameError::Slash => Note::of(Msg::FilesNameSlash),
        NameError::Control => Note::of(Msg::FilesNameControl),
        NameError::Dot => Note::of(Msg::FilesNameDot),
        NameError::Reserved => Note::of(Msg::FilesNameReserved),
    }
}

/// The Files app over a volume `F`.
pub struct Files<F: Fs> {
    fs: F,
    lang: Lang,
    /// The current folder, below Files' root.
    path: Vec<String>,
    /// A handle on `path`; `None` when not even the root opens.
    dir: Option<F::Dir>,
    rows: Vec<Row>,
    selected: Option<usize>,
    mode: Mode,
    note: Option<Note>,
    /// The copied file's path, until it is pasted or replaced.
    clipboard: Option<Vec<String>>,
    /// The names the current folder's last complete listing held.
    listed: Vec<String>,
    /// The files Files created by path in the current folder since it was
    /// last listed (a paste's create), which a reopen expects to find.
    created: Vec<String>,
}

impl<F: Fs> Files<F> {
    /// Files at its root, listed.
    pub fn new(fs: F, lang: Lang) -> Files<F> {
        let mut files = Files {
            fs,
            lang,
            path: Vec::new(),
            dir: None,
            rows: Vec::new(),
            selected: None,
            mode: Mode::Browse,
            note: None,
            clipboard: None,
            listed: Vec::new(),
            created: Vec::new(),
        };
        files.open_root();
        files
    }

    pub fn fs(&self) -> &F {
        &self.fs
    }

    pub fn fs_mut(&mut self) -> &mut F {
        &mut self.fs
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    pub fn path(&self) -> &[String] {
        &self.path
    }

    /// Whether a folder is open (false only when not even the root opens).
    pub fn available(&self) -> bool {
        self.dir.is_some()
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected_name(&self) -> Option<&str> {
        self.selected.map(|i| self.rows[i].name.as_str())
    }

    pub fn mode(&self) -> &Mode {
        &self.mode
    }

    pub fn note(&self) -> Option<&Note> {
        self.note.as_ref()
    }

    pub fn clipboard(&self) -> Option<&[String]> {
        self.clipboard.as_deref()
    }

    /// Whether the folder is at its 64-entry limit (shown, not hidden).
    pub fn full(&self) -> bool {
        self.rows.len() >= FOLDER_MAX
    }

    /// One input. The message line is cleared first, so it shows only the
    /// last input's outcome.
    pub fn handle(&mut self, input: Input) -> Effect {
        self.note = None;
        match core::mem::replace(&mut self.mode, Mode::Browse) {
            Mode::Browse => self.browse(input),
            Mode::Naming { from, text } => {
                self.naming(from, text, input);
                Effect::None
            }
            Mode::ConfirmDelete { name, kind } => {
                if matches!(input, Input::Confirm | Input::Open) {
                    self.delete(&name, kind);
                }
                // Any other input goes back, as the power card does.
                Effect::None
            }
        }
    }

    fn browse(&mut self, input: Input) -> Effect {
        if self.dir.is_none() {
            // Nothing opens: only a refresh can help.
            if input == Input::Refresh {
                self.open_root();
            } else {
                self.note = Some(Note::of(Msg::FilesRootUnavailable));
            }
            return Effect::None;
        }
        let last = self.rows.len().checked_sub(1);
        match input {
            Input::Up => self.selected = self.selected.map(|i| i.saturating_sub(1)),
            Input::Down => self.selected = self.selected.map(|i| (i + 1).min(last.unwrap_or(0))),
            Input::First => self.selected = last.map(|_| 0),
            Input::Last => self.selected = last,
            Input::Open | Input::Confirm => return self.open_selected(),
            Input::Parent => self.parent(),
            Input::NewFolder => self.new_folder(),
            Input::Rename => {
                if let Some(name) = self.selected_name() {
                    let name = String::from(name);
                    self.mode = Mode::Naming {
                        text: name.clone(),
                        from: name,
                    };
                }
            }
            Input::Delete => self.ask_delete(),
            Input::Copy => self.copy(),
            Input::Paste => self.paste(),
            Input::Refresh => self.relist(None),
            Input::Char(_) | Input::Erase | Input::Cancel => {}
        }
        Effect::None
    }

    // ---- Listing and navigation ----

    /// Read the current folder: `readdir` to the end, then `stat_at` each
    /// entry for its size. An entry gone between the two is skipped, and so
    /// is one the kernel refuses to stat (relay 463 item 6: a `.system` the
    /// listing names but Files has no SystemStore cap for). Neither fails the
    /// whole listing.
    ///
    /// A stale `readdir` reopens the folder by its path once and reads it
    /// again (the handle model, above). The reopen failing is
    /// [`FsError::Stale`]: the folder is gone from its path.
    fn read_listing(&mut self) -> Result<Vec<Row>, FsError> {
        let entries = match self.read_entries() {
            Err(FsError::Stale) => {
                let fresh = self
                    .fs
                    .open_dir(&self.path, DIR_RIGHTS)
                    .map_err(|_| FsError::Stale)?;
                if let Some(old) = self.dir.replace(fresh) {
                    self.fs.close_dir(old);
                }
                let entries = self.read_entries()?;
                let names: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
                // Silent only when Files' own creates explain the stale
                // listing and the folder holds exactly what they predict.
                // Otherwise the change is said, over a success note (a paste
                // that landed while another app changed the folder is
                // listed, and the change is what the user can't otherwise
                // see: Janus, relay 591). An error note stays: it says what
                // the user's own operation did not do.
                let own = !self.created.is_empty()
                    && crate::fs::same_after_own_creates(&self.listed, &self.created, &names);
                if !own
                    && matches!(
                        self.note.as_ref().map(|n| n.msg),
                        None | Some(Msg::FilesPasted)
                    )
                {
                    self.note = Some(Note::of(Msg::FilesFolderChanged));
                }
                entries
            }
            other => other?,
        };
        self.listed = entries.iter().map(|e| e.name.clone()).collect();
        self.created.clear();
        let dir = self.dir.as_ref().ok_or(FsError::Stale)?;
        let mut rows = Vec::with_capacity(entries.len());
        for entry in entries {
            match self.fs.stat_at(dir, &entry.name) {
                Ok(stat) => rows.push(Row {
                    name: entry.name,
                    kind: stat.kind,
                    size: stat.size,
                }),
                Err(FsError::NotFound | FsError::Refused) => {}
                Err(e) => return Err(e),
            }
        }
        rows.sort_by(|a, b| {
            let folder = |r: &Row| r.kind != Kind::Directory;
            folder(a)
                .cmp(&folder(b))
                .then_with(|| name::order(&a.name, &b.name))
        });
        Ok(rows)
    }

    /// `readdir` the current folder to the end.
    fn read_entries(&mut self) -> Result<Vec<crate::fs::DirEntry>, FsError> {
        let dir = self.dir.as_ref().ok_or(FsError::Stale)?;
        let mut entries = Vec::new();
        let mut cursor = 0u64;
        for _ in 0..READDIR_BATCHES {
            if self.fs.readdir(dir, &mut cursor, &mut entries)? == 0 {
                return Ok(entries);
            }
        }
        Err(FsError::Io)
    }

    /// List the current folder again, keeping the selection by name: `keep`
    /// if given, else the selected row's name; when that name is gone, the
    /// row now at its place (or the last). A stale folder falls back.
    fn relist(&mut self, keep: Option<&str>) {
        let old_index = self.selected;
        let want: Option<String> = keep
            .map(String::from)
            .or_else(|| self.selected_name().map(String::from));
        match self.read_listing() {
            Ok(rows) => {
                self.rows = rows;
                self.selected = self.find(want.as_deref(), old_index);
            }
            Err(FsError::Stale) => self.recover(),
            Err(e) => {
                // No listing survives a failed read.
                self.rows.clear();
                self.selected = None;
                self.set_error(e);
            }
        }
    }

    /// The row named `want`, or the neighbour at `old_index`.
    fn find(&self, want: Option<&str>, old_index: Option<usize>) -> Option<usize> {
        let last = self.rows.len().checked_sub(1)?;
        want.and_then(|w| self.rows.iter().position(|r| r.name == w))
            .or_else(|| old_index.map(|i| i.min(last)))
            .or(Some(0))
    }

    fn set_error(&mut self, e: FsError) {
        // A stale note from a fallback is the more useful of the two.
        if self.note.is_none() {
            self.note = Some(error_note(e));
        }
    }

    /// Leave the current folder: its handle, and what a reopen of it would
    /// have compared against.
    fn close_dir(&mut self) {
        if let Some(dir) = self.dir.take() {
            self.fs.close_dir(dir);
        }
        self.listed.clear();
        self.created.clear();
    }

    fn open_root(&mut self) {
        self.close_dir();
        self.path.clear();
        self.go_to(None);
    }

    /// Open `self.path` and list it, selecting `select`. On a stale folder,
    /// fall back.
    fn go_to(&mut self, select: Option<&str>) {
        self.close_dir();
        match self.fs.open_dir(&self.path, DIR_RIGHTS) {
            Ok(dir) => {
                self.dir = Some(dir);
                self.selected = None;
                self.relist(select);
            }
            Err(_) if !self.path.is_empty() => self.recover(),
            Err(_) => self.unavailable(),
        }
    }

    fn unavailable(&mut self) {
        self.close_dir();
        self.rows.clear();
        self.selected = None;
        self.note = Some(Note::of(Msg::FilesRootUnavailable));
    }

    /// The current folder is stale: walk up to the nearest ancestor that
    /// opens and lists, say so, and select the child we came from if it is
    /// still there.
    fn recover(&mut self) {
        self.close_dir();
        loop {
            let Some(came_from) = self.path.pop() else {
                // The root itself is gone: nothing to fall back to.
                self.unavailable();
                return;
            };
            let Ok(dir) = self.fs.open_dir(&self.path, DIR_RIGHTS) else {
                continue;
            };
            self.dir = Some(dir);
            match self.read_listing() {
                Ok(rows) => {
                    self.rows = rows;
                    self.selected = self.find(Some(&came_from), None);
                    self.note = Some(Note::of(Msg::FilesErrStale));
                    return;
                }
                Err(_) => self.close_dir(),
            }
        }
    }

    fn open_selected(&mut self) -> Effect {
        let Some(i) = self.selected else {
            return Effect::None;
        };
        let row = self.rows[i].clone();
        if row.kind == Kind::Directory {
            self.enter(&row.name);
            return Effect::None;
        }
        match open_with(&row.name, row.kind) {
            OpenWith::Editor => {
                let mut path = self.path.clone();
                path.push(row.name);
                Effect::OpenWith(OpenRequest {
                    path,
                    module_id: MODULE_EDITOR,
                    rights: EDITOR_RIGHTS,
                })
            }
            OpenWith::Model => {
                self.note = Some(Note::of(Msg::FilesModelArthur));
                Effect::None
            }
            OpenWith::Nothing => {
                self.note = Some(Note::of(Msg::FilesNoApp));
                Effect::None
            }
        }
    }

    /// Open the child folder `name` in place.
    fn enter(&mut self, name: &str) {
        let mut child = self.path.clone();
        child.push(String::from(name));
        match self.fs.open_dir(&child, DIR_RIGHTS) {
            Ok(dir) => {
                self.close_dir();
                self.path = child;
                self.dir = Some(dir);
                self.selected = None;
                self.relist(None);
            }
            Err(e) => {
                // The folder went away (or turned into a file) since the
                // listing: say so and list again.
                self.note = Some(error_note(match e {
                    FsError::Stale => FsError::NotFound,
                    e => e,
                }));
                self.relist(None);
            }
        }
    }

    fn parent(&mut self) {
        let Some(name) = self.path.pop() else {
            return; // Never above the root cap.
        };
        self.go_to(Some(&name));
    }

    // ---- Operations ----

    fn new_folder(&mut self) {
        if self.full() {
            self.note = Some(error_note(FsError::FolderFull));
            return;
        }
        let base = text(self.lang, Msg::FilesNewFolderName);
        let Some(name) = name::numbered(base, false, |n| self.rows.iter().any(|r| r.name == n))
        else {
            self.note = Some(error_note(FsError::FolderFull));
            return;
        };
        let result = match self.dir.as_ref() {
            Some(dir) => self.fs.mkdir_at(dir, &name),
            None => Err(FsError::Stale),
        };
        let result = result.map_err(|e| self.full_or_invalid(e));
        self.finish(result, Some(&name));
    }

    fn naming(&mut self, from: String, mut field: String, input: Input) {
        match input {
            Input::Char(c) => field.push(c),
            Input::Erase => {
                field.pop();
            }
            Input::Cancel => return,
            Input::Confirm | Input::Open => {
                if let Err(e) = name::check(&field) {
                    self.note = Some(name_note(e));
                } else if field == from {
                    return;
                } else if self.rows.iter().any(|r| r.name == field) {
                    // F0 refuses a rename over a name; say so before asking.
                    self.note = Some(error_note(FsError::Exists));
                } else {
                    self.rename(&from, &field);
                    return;
                }
            }
            _ => {}
        }
        self.mode = Mode::Naming { from, text: field };
    }

    fn rename(&mut self, from: &str, to: &str) {
        let result = match self.dir.as_ref() {
            Some(dir) => self.fs.rename_at(dir, from, dir, to),
            None => Err(FsError::Stale),
        };
        // Reopen the folder by its path: no handle survives the rename.
        let path = self.path.clone();
        self.close_dir();
        match self.fs.open_dir(&path, DIR_RIGHTS) {
            Ok(dir) => self.dir = Some(dir),
            Err(_) => {
                self.recover();
                return;
            }
        }
        match result {
            Ok(()) => self.relist(Some(to)),
            Err(FsError::Stale) => {
                // The reply was stale, but the rename may have committed
                // before the reload: the fresh listing says which.
                self.relist(Some(from));
                let has = |n: &str| self.rows.iter().any(|r| r.name == n);
                if self.dir.is_some() && has(to) && !has(from) {
                    self.selected = self.find(Some(to), self.selected);
                } else if self.note.is_none() {
                    self.note = Some(error_note(FsError::Stale));
                }
            }
            Err(e) => {
                self.relist(Some(from));
                self.set_error(e);
            }
        }
    }

    fn ask_delete(&mut self) {
        let Some(i) = self.selected else {
            return;
        };
        let row = &self.rows[i];
        if row.kind == Kind::Directory && row.size > 0 {
            // Refused with its own message, without asking.
            self.note = Some(error_note(FsError::NotEmpty));
            return;
        }
        self.mode = Mode::ConfirmDelete {
            name: row.name.clone(),
            kind: row.kind,
        };
    }

    fn delete(&mut self, name: &str, _kind: Kind) {
        let result = match self.dir.as_ref() {
            Some(dir) => self.fs.unlink_at(dir, name),
            None => Err(FsError::Stale),
        };
        self.finish(result, None);
    }

    fn copy(&mut self) {
        let Some(i) = self.selected else {
            return;
        };
        let row = &self.rows[i];
        if row.kind != Kind::Regular {
            self.note = Some(Note::of(Msg::FilesCopyNotFile));
        } else if row.size > COPY_MAX as u64 {
            self.note = Some(Note::with(Msg::FilesCopyTooBig, COPY_MAX / 1024));
        } else {
            let mut path = self.path.clone();
            path.push(row.name.clone());
            self.clipboard = Some(path);
            self.note = Some(Note::of(Msg::FilesCopied));
        }
    }

    fn paste(&mut self) {
        let Some(src) = self.clipboard.clone() else {
            self.note = Some(Note::of(Msg::FilesNothingToPaste));
            return;
        };
        if self.full() {
            self.note = Some(error_note(FsError::FolderFull));
            return;
        }
        let src_name = src.last().cloned().unwrap_or_default();
        let Some(name) = name::numbered(&src_name, true, |n| self.rows.iter().any(|r| r.name == n))
        else {
            self.note = Some(error_note(FsError::FolderFull));
            return;
        };
        let result = self.copy_file(&src, &name);
        match result {
            Ok(Pasted::Done) => self.note = Some(Note::of(Msg::FilesPasted)),
            Ok(Pasted::LeftEmpty) => self.note = Some(Note::of(Msg::FilesErrPasteLeftEmpty)),
            Ok(Pasted::TooBig) | Err(_) => {}
        }
        self.finish(result.map(|_| ()), Some(&name));
    }

    /// F0 returns `EINVAL` for a full folder (and for other things). After
    /// one from `mkdir_at` or a paste's create, a fresh listing at 64 entries
    /// says the folder was full: another process added the last entry since
    /// Files listed it. Anything else stays `Invalid`.
    fn full_or_invalid(&mut self, e: FsError) -> FsError {
        if e != FsError::Invalid {
            return e;
        }
        match self.read_listing() {
            Ok(rows) if rows.len() >= FOLDER_MAX => FsError::FolderFull,
            _ => FsError::Invalid,
        }
    }

    /// Read `src` (at most 32 KiB, so up to 32 KiB + 1 to see growth) and
    /// write it as `name` here with one replace. An error means no
    /// destination is left; [`Pasted::LeftEmpty`] means the replace failed
    /// and the empty file the create made could not be removed.
    fn copy_file(&mut self, src: &[String], name: &str) -> Result<Pasted, FsError> {
        let file = self.fs.open_file(src, false, Rights::READ)?;
        let mut bytes = vec![0u8; COPY_MAX + 1];
        let mut len = 0;
        let read = loop {
            match self.fs.read(&file, &mut bytes[len..]) {
                Ok(0) => break Ok(()),
                Ok(n) => {
                    len += n;
                    if len > COPY_MAX {
                        break Ok(());
                    }
                }
                Err(e) => break Err(e),
            }
        };
        self.fs.close_file(file);
        read?;
        if len > COPY_MAX {
            // It grew since it was copied: say so, write nothing.
            self.note = Some(Note::with(Msg::FilesCopyTooBig, COPY_MAX / 1024));
            return Ok(Pasted::TooBig);
        }
        let mut dst = self.path.clone();
        dst.push(String::from(name));
        let file = match self.fs.open_file(&dst, true, Rights::WRITE) {
            Ok(file) => file,
            Err(e) => return Err(self.full_or_invalid(e)),
        };
        // Files' own create by path: the folder's next listing is stale, and
        // the reopen expects this name.
        self.created.push(String::from(name));
        let replaced = self.fs.replace(&file, &bytes[..len]);
        self.fs.close_file(file);
        if replaced.is_err() && !self.remove_empty(name) {
            // The create committed an empty file and it is still here: say
            // so, rather than the replace's error.
            return Ok(Pasted::LeftEmpty);
        }
        // At most COPY_MAX bytes, under the 4 MiB limit: EINVAL is no space.
        replaced
            .map_err(|e| match e {
                FsError::Invalid => FsError::NoSpace,
                e => e,
            })
            .map(|()| Pasted::Done)
    }

    /// Remove the empty file a failed paste created: `true` once it is gone.
    /// F0's unlink may return `EAGAIN`, so a [`FsError::Retry`] is tried
    /// again, [`UNLINK_TRIES`] times in all; any other error stops at once.
    fn remove_empty(&mut self, name: &str) -> bool {
        let Some(dir) = self.dir.as_ref() else {
            return false;
        };
        for _ in 0..UNLINK_TRIES {
            match self.fs.unlink_at(dir, name) {
                Ok(()) | Err(FsError::NotFound) => {
                    self.created.retain(|n| n != name);
                    return true;
                }
                Err(FsError::Retry) => {}
                Err(_) => return false,
            }
        }
        false
    }

    /// End an operation: say what failed, and list the folder again (always).
    fn finish(&mut self, result: Result<(), FsError>, select: Option<&str>) {
        match result {
            Ok(()) => self.relist(select),
            Err(FsError::Stale) => self.recover(),
            Err(e) => {
                self.note = Some(error_note(e));
                self.relist(None);
            }
        }
    }
}

/// How many times a failed paste's cleanup unlink is tried when the disk
/// answers busy (`EAGAIN`).
pub const UNLINK_TRIES: usize = 3;

/// How a paste ended without an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pasted {
    /// The whole file was written.
    Done,
    /// The source grew past [`COPY_MAX`]: nothing was written.
    TooBig,
    /// The replace failed and the empty destination could not be removed.
    LeftEmpty,
}

impl Note {
    /// The message in `lang`, its argument filled in.
    pub fn text(&self, lang: Lang) -> String {
        match &self.arg {
            Some(arg) => i18n_core::files::format(lang, self.msg, &[arg.as_str()]),
            None => String::from(text(lang, self.msg)),
        }
    }
}

/// The folder path as it reads in the title: `/`, `/docs`, `/docs/notes`.
pub fn location(path: &[String]) -> String {
    if path.is_empty() {
        String::from("/")
    } else {
        path.iter().fold(String::new(), |s, c| format!("{s}/{c}"))
    }
}
