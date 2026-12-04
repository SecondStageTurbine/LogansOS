// SPDX-License-Identifier: MPL-2.0
//! The window's state around `files_core::Files`: which rows are shown, the
//! pointer's clicks, and the broker's last answer to an "open with".
//!
//! `files-core` decides every operation and every message about the volume.
//! What it can't know is what happens after it asks to open a file: the app
//! opens the name, sends `OP_OPEN_WITH`, and the broker answers. That answer
//! (or the open's own error) is shown on the message line in place of
//! `files-core`'s note until the next input, and nothing in `files-core`
//! changes for it.

use alloc::string::String;

use files_core::files::error_note;
use files_core::{Effect, Files, Fs, FsError, Input, Mode, View, view};
use i18n_core::files::{Msg, text};
use neo_editor::editor_logic::Clicks;

use crate::keys::{self, Action};
use crate::paint::ROWS;

/// The broker's answers to `OP_OPEN_WITH` (libneo's `atrium_protocol`
/// statuses; `files_app.rs` asserts they agree).
pub const STATUS_OPENED: u32 = 0;
pub const STATUS_CAP_REQUIRED: u32 = 7;
pub const STATUS_MODULE: u32 = 40;
pub const STATUS_RIGHTS: u32 = 41;
pub const STATUS_HANDLE: u32 = 42;
pub const STATUS_RUNNING: u32 = 43;
pub const STATUS_LAUNCH: u32 = 44;

/// The message for a broker answer, or `None` when the app opened (the
/// editor is in front; there is nothing to say).
pub fn answer_msg(status: u32) -> Option<Msg> {
    match status {
        STATUS_OPENED => None,
        STATUS_MODULE | STATUS_CAP_REQUIRED => Some(Msg::FilesOpenNotAnApp),
        STATUS_RIGHTS => Some(Msg::FilesOpenRights),
        STATUS_RUNNING => Some(Msg::FilesOpenRunning),
        STATUS_LAUNCH => Some(Msg::FilesOpenLaunch),
        // STATUS_HANDLE, and anything a newer broker says.
        _ => Some(Msg::FilesOpenHandle),
    }
}

/// What the app does after an input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Outcome {
    None,
    /// Open this file and hand it to the app (`files_core::OpenRequest`).
    Open(files_core::OpenRequest),
    /// End the window.
    Close,
}

pub struct FilesWindow<F: Fs> {
    files: Files<F>,
    /// The first listing row shown.
    top: usize,
    clicks: Clicks,
    /// The last "open with"'s answer, shown until the next input.
    answer: Option<String>,
}

impl<F: Fs> FilesWindow<F> {
    pub fn new(files: Files<F>) -> Self {
        let mut window = Self {
            files,
            top: 0,
            clicks: Clicks::default(),
            answer: None,
        };
        window.follow();
        window
    }

    pub fn files(&self) -> &Files<F> {
        &self.files
    }

    pub fn files_mut(&mut self) -> &mut Files<F> {
        &mut self.files
    }

    pub fn top(&self) -> usize {
        self.top
    }

    /// Everything the window shows now.
    pub fn view(&self) -> View {
        let mut v = view(&self.files);
        if let Some(answer) = &self.answer {
            v.message = Some(answer.clone());
        }
        v
    }

    /// A key press.
    pub fn key(&mut self, usage: u8, mods: u8) -> Outcome {
        match keys::map_key(self.files.mode(), usage, mods) {
            Action::Input(input) => self.input(input),
            Action::Close => Outcome::Close,
            Action::Nothing => Outcome::None,
        }
    }

    /// A forwarded pointer event (kind 3): a press on a row selects it; a
    /// second press on it within the double-click time opens it. Only
    /// browsing: a dialog takes keys only.
    pub fn pointer(&mut self, phase: u16, x: i32, y: i32, now_ms: u64) -> Outcome {
        const PHASE_DOWN: u16 = 1;
        if phase != PHASE_DOWN || *self.files.mode() != Mode::Browse {
            return Outcome::None;
        }
        let Some(row) = keys::row_at(y, self.top, self.files.rows().len()) else {
            return Outcome::None;
        };
        let clicks = self.clicks.press(now_ms, x, y);
        if clicks >= 2 && self.files.selected() == Some(row) {
            return self.input(Input::Open);
        }
        self.select(row);
        Outcome::None
    }

    /// The wheel: one row per notch, as the arrows.
    pub fn wheel(&mut self, notches: i16) -> Outcome {
        let input = if notches < 0 { Input::Down } else { Input::Up };
        for _ in 0..notches.unsigned_abs().min(ROWS as u16) {
            self.input(input);
        }
        Outcome::None
    }

    /// The window's turn in front again: list the folder afresh (another
    /// app may have changed it, the editor's save included).
    pub fn refresh(&mut self) {
        self.input(Input::Refresh);
    }

    /// The broker answered an "open with".
    pub fn answered(&mut self, status: u32) {
        let lang = self.files.lang();
        self.answer = answer_msg(status).map(|m| String::from(text(lang, m)));
    }

    /// The folder Files had open changed while it was in the background,
    /// and was reopened by its path: say so (relay 462 P1). It may be a
    /// different folder now at that path; nothing can tell.
    pub fn folder_changed(&mut self) {
        let lang = self.files.lang();
        self.answer = Some(String::from(text(lang, Msg::FilesFolderChanged)));
    }

    /// The file couldn't be opened from Files' own folder (before any
    /// request): F0's error, in `files-core`'s words. The listing is read
    /// again, as after every failed operation.
    pub fn open_failed(&mut self, e: FsError) {
        let lang = self.files.lang();
        self.input(Input::Refresh);
        self.answer = Some(error_note(e).text(lang));
    }

    fn input(&mut self, input: Input) -> Outcome {
        self.answer = None;
        let effect = self.files.handle(input);
        self.follow();
        match effect {
            Effect::None => Outcome::None,
            Effect::OpenWith(request) => Outcome::Open(request),
        }
    }

    /// Select listing row `row` (the first, then down to it).
    fn select(&mut self, row: usize) {
        self.input(Input::First);
        for _ in 0..row {
            self.input(Input::Down);
        }
    }

    /// Keep the selection on screen.
    fn follow(&mut self) {
        let rows = self.files.rows().len();
        let last_top = rows.saturating_sub(ROWS);
        if let Some(s) = self.files.selected() {
            if s < self.top {
                self.top = s;
            } else if s >= self.top + ROWS {
                self.top = s + 1 - ROWS;
            }
        }
        self.top = self.top.min(last_top);
    }
}
