// SPDX-License-Identifier: MPL-2.0
//! The editor window: one document (`neo-edit-core`), its view, and its
//! pixels (THINK §2, §4, §5).
//!
//! [`Editor`] takes the window's input ([`Editor::key`], [`Editor::pointer`],
//! [`Editor::wheel`]) and answers with an [`Effect`]: nothing, a save for the
//! app to make through W1 (whose result comes back through
//! [`Editor::save_done`]), or the window's end. [`Editor::render`] draws only
//! the bands that changed since the last call (the title band, each visible
//! row, the status line, the prompt) and returns the damage as one
//! full-width band, which the app commits with `OP_COMMIT_DAMAGE`.
//!
//! Layout of the 640 x 400 client (the WM draws the frame around it):
//! - the title band, `y 0..28`: the name, and "read-only" (D6);
//! - [`ROWS`] text rows of [`ROW_H`] px from `y 36`, text from `x 16`,
//!   wrapped at 608 px (soft wrap, §2);
//! - the status line, `y 374..400` (§2);
//! - the close prompt, a box over the text (§5.4).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use neo_edit_core::cursor::{next_grapheme, word_left, word_right};
use neo_edit_core::{Document, LineChange, Motion, WrapCache};
use neo_text::{Canvas, Rect};

use crate::editor_logic::{
    self, Access, Answer, Blink, Clicks, Close, Closer, Command, FindKey, Lang, Message, Move, Msg,
    PROMPT_BUTTONS, Refusal, StatusLine,
};
use crate::layer::{ROW_H, T0Layer, TextLayer};

pub const WIDTH: usize = 640;
pub const HEIGHT: usize = 400;
pub const TITLE_H: i32 = 28;
pub const TEXT_X: i32 = 16;
pub const TEXT_W: i32 = 608;
pub const TEXT_Y: i32 = 36;
pub const ROWS: usize = 16;
pub const STATUS_Y: i32 = 374;
pub const STATUS_H: i32 = 26;
/// The close prompt's box.
pub const PROMPT: Rect = Rect::new(100, 130, 440, 104);

/// The palette (the WM's dark floor family, neo-atrium spec v1.4).
pub const BG: u32 = 0x0010_1426;
pub const TEXT: u32 = 0x00E8_EAED;
pub const BAND_BG: u32 = 0x0018_1D36;
pub const RULE: u32 = 0x002A_3152;
pub const TITLE_TEXT: u32 = 0x00FF_FFFF;
pub const STATUS_TEXT: u32 = 0x00C8_CDD2;
pub const MESSAGE_TEXT: u32 = 0x00FF_D27A;
pub const SELECTION: u32 = 0x0030_4A80;
pub const CARET: u32 = 0x00FF_FFFF;
pub const PROMPT_BG: u32 = 0x0024_2B4A;
pub const BUTTON_BG: u32 = 0x0034_3D66;

/// Phases of a forwarded pointer event (kind 3), as the kernel mints them.
pub const PHASE_DOWN: u16 = 1;
pub const PHASE_MOVE: u16 = 2;
pub const PHASE_UP: u16 = 3;
/// THINK §4.3: the wheel scrolls three rows per notch.
pub const WHEEL_ROWS: isize = 3;

/// What the app does after an input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    /// Write these bytes through W1, then call [`Editor::save_done`].
    Save(Vec<u8>),
    /// End the window.
    Exit,
    /// E3: copy (or cut) this text to the WM clipboard (C1's
    /// `OP_CLIP_SET`), then call [`Editor::clip_set_done`].
    ClipSet(String),
    /// E3: paste: ask the WM clipboard for its text (C1's `OP_CLIP_GET`),
    /// then call [`Editor::clip_get_done`].
    ClipGet,
}

/// A visual row on screen: its line, its row in that line, and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    line: usize,
    row: usize,
    /// Absolute byte range in the document.
    start: usize,
    end: usize,
    text: String,
}

pub struct Editor<L: TextLayer = T0Layer> {
    layer: L,
    name: String,
    access: Access,
    doc: Document,
    refusal: Option<Refusal>,
    wrap: WrapCache,
    /// The first visible (line, row).
    top: (usize, usize),
    goal_x: Option<f32>,
    find: Option<String>,
    message: Option<Message>,
    /// The language every string the window shows is in (English until the
    /// app sets the session's).
    lang: Lang,
    /// E3: the WM has a clipboard (C1's switch). Off: Ctrl+X/C/V say so.
    clipboard: bool,
    /// E3: a cut waiting for its copy to be stored: the selection it copied
    /// and the text. It is deleted only once the WM has the text, only if
    /// no key or pointer input came in between (any input cancels it), and
    /// only if the selection is still that text at that place (Janus, relay
    /// 648: offsets alone let a re-typed, re-selected span be cut).
    pending_cut: Option<(core::ops::Range<usize>, String)>,
    closer: Closer,
    clicks: Clicks,
    /// THINK §4.2: the caret's blink, and the clock it reads.
    blink: Blink,
    now_ms: u64,
    dragging: bool,
    trimmed_seen: bool,
    /// The signature each band was last drawn with (`None`: never drawn).
    drawn_title: Option<u64>,
    drawn_rows: [Option<u64>; ROWS],
    drawn_status: Option<u64>,
    drawn_prompt: bool,
    shown: Vec<Shown>,
    log: Vec<String>,
}

impl Editor<T0Layer> {
    /// The window for a file: `access` from its handle's rights (`None`: it
    /// can't be read), `bytes` its content or why there is none.
    pub fn open(name: &str, access: Option<Access>, bytes: Result<&[u8], Refusal>) -> Option<Self> {
        Some(Self::with_layer(T0Layer::new()?, name, access, bytes))
    }
}

impl<L: TextLayer> Editor<L> {
    pub fn with_layer(
        layer: L,
        name: &str,
        access: Option<Access>,
        bytes: Result<&[u8], Refusal>,
    ) -> Self {
        let loaded = match (access, bytes) {
            (None, _) => Err(Refusal::Unreadable),
            (Some(_), Err(r)) => Err(r),
            (Some(_), Ok(bytes)) => Document::load(bytes).map_err(editor_logic::open_refusal),
        };
        let (doc, refusal) = match loaded {
            Ok(doc) => (doc, None),
            Err(r) => (Document::new(), Some(r)),
        };
        let message = (refusal.is_none() && doc.format().mixed).then_some(Message::MixedEndings);
        let lines = doc.lines().count();
        Self {
            layer,
            name: String::from(name),
            access: access.unwrap_or(Access::ReadOnly),
            doc,
            refusal,
            wrap: WrapCache::new(TEXT_W as f32, lines),
            top: (0, 0),
            goal_x: None,
            find: None,
            message,
            lang: Lang::En,
            clipboard: false,
            pending_cut: None,
            closer: Closer::default(),
            clicks: Clicks::default(),
            blink: Blink::new(0, false),
            now_ms: 0,
            dragging: false,
            trimmed_seen: false,
            drawn_title: None,
            drawn_rows: [None; ROWS],
            drawn_status: None,
            drawn_prompt: false,
            shown: Vec::new(),
            log: Vec::new(),
        }
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    pub fn access(&self) -> Access {
        self.access
    }

    pub fn refusal(&self) -> Option<Refusal> {
        self.refusal
    }

    pub fn message(&self) -> Option<Message> {
        self.message
    }

    pub fn prompt_shown(&self) -> bool {
        self.closer.asking()
    }

    /// The scenario's log lines since the last call (the app prefixes them).
    pub fn take_log(&mut self) -> Vec<String> {
        core::mem::take(&mut self.log)
    }

    /// The visible rows' text, top to bottom (the scenario's read-back).
    pub fn rows_text(&self) -> impl Iterator<Item = &str> {
        self.shown.iter().map(|s| s.text.as_str())
    }

    /// The cursor's 1-based line and column (graphemes; a tab is one).
    pub fn line_col(&self) -> (usize, usize) {
        let head = self.doc.selection().head;
        let line = self.doc.lines().line_of(head);
        let start = self.doc.lines().start(line);
        let text = self.doc.line_text(line);
        let mut col = 1;
        let mut at = 0;
        while at < head - start {
            match next_grapheme(&text, at) {
                Some(next) => at = next,
                None => break,
            }
            col += 1;
        }
        (line + 1, col)
    }

    pub fn status(&self) -> StatusLine {
        if let Some(query) = &self.find {
            return editor_logic::find_status(self.lang, query, self.message);
        }
        if self.refusal.is_some() {
            return StatusLine {
                left: self.name.clone(),
                message: None,
                right: String::from(i18n_core::editor::text(self.lang, Msg::EditorCloseHint)),
            };
        }
        let (line, col) = self.line_col();
        let dirty = self.doc.is_dirty();
        editor_logic::status_line(self.lang, &self.name, dirty, line, col, self.message)
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    /// The session's language: every band whose text changes redraws on the
    /// next [`Editor::render`] (their signatures hold the text), and so does
    /// an open close prompt.
    pub fn set_lang(&mut self, lang: Lang) {
        if lang != self.lang {
            self.lang = lang;
            self.drawn_prompt = false;
        }
    }

    // --- Input ----------------------------------------------------------

    /// The clock (ms, monotonic) for the caret's blink: the app sets it
    /// before each pass. The first call starts the blink's on-phase.
    pub fn set_time(&mut self, now_ms: u64) {
        if self.now_ms == 0 {
            self.blink.reset(now_ms);
        }
        self.now_ms = now_ms;
    }

    /// Reduce Motion (#191 §5): a steady caret.
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.blink = Blink::new(self.now_ms, on);
    }

    /// Whether the caret is drawn now (it blinks; input shows it).
    pub fn caret_visible(&self) -> bool {
        self.blink.visible(self.now_ms)
    }

    /// When the caret next changes (the app's wait), if it ever does.
    pub fn next_blink_ms(&self) -> Option<u64> {
        self.blink.next_change(self.now_ms)
    }

    /// A key press.
    pub fn key(&mut self, usage: u8, mods: u8) -> Effect {
        // E3: input before a cut's answer cancels the cut (the copy stands).
        self.pending_cut = None;
        self.message = None;
        self.blink.reset(self.now_ms);
        if self.refusal.is_some() {
            return match editor_logic::map_key(usage, mods) {
                Command::Close => {
                    self.log.push(String::from("close clean=1"));
                    Effect::Exit
                }
                _ => Effect::None,
            };
        }
        if self.closer.asking() {
            return match editor_logic::map_prompt_key(usage, mods) {
                Some(answer) => self.answer(answer),
                None => Effect::None,
            };
        }
        if self.find.is_some() {
            self.find_key(editor_logic::map_find_key(usage, mods));
            self.ensure_visible();
            return Effect::None;
        }
        let effect = self.command(editor_logic::map_key(usage, mods));
        self.ensure_visible();
        effect
    }

    fn answer(&mut self, answer: Answer) -> Effect {
        self.log.push(format!(
            "prompt answer={}",
            match answer {
                Answer::Save => "save",
                Answer::DontSave => "dont-save",
                Answer::Cancel => "cancel",
            }
        ));
        match self.closer.answer(answer) {
            Close::Exit => Effect::Exit,
            Close::Save => self.save_effect(),
            Close::Ask | Close::Resume => Effect::None,
        }
    }

    fn command(&mut self, command: Command) -> Effect {
        let vertical = matches!(
            command,
            Command::Move {
                to: Move::Up | Move::Down | Move::PageUp | Move::PageDown,
                ..
            }
        );
        if !vertical {
            self.goal_x = None;
        }
        match command {
            Command::Insert(c) => {
                let mut buf = [0u8; 4];
                self.type_text(c.encode_utf8(&mut buf));
            }
            Command::Newline => self.type_text("\n"),
            Command::Tab => self.type_text("\t"),
            Command::Backspace => {
                if self.editable() {
                    let change = self.doc.backspace();
                    self.changed(change);
                }
            }
            Command::Delete => {
                if self.editable() {
                    let change = self.doc.delete_forward();
                    self.changed(change);
                }
            }
            Command::Move { to, extend } => self.move_to(to, extend),
            Command::SelectAll => self.doc.select_all(),
            Command::Undo => {
                if self.editable() {
                    let change = self.doc.undo();
                    self.changed(change);
                }
            }
            Command::Redo => {
                if self.editable() {
                    let change = self.doc.redo();
                    self.changed(change);
                }
            }
            Command::Save => return self.save_effect(),
            Command::Close => match self.closer.request(self.doc.is_dirty()) {
                Close::Exit => {
                    self.log.push(String::from("close clean=1"));
                    return Effect::Exit;
                }
                _ => self.log.push(String::from("prompt shown")),
            },
            Command::Find => self.find = Some(String::new()),
            Command::Cut => return self.copy(true),
            Command::Copy => return self.copy(false),
            Command::Paste => return self.paste(),
            Command::Nothing => {}
        }
        Effect::None
    }

    /// E3: whether the WM has a clipboard (C1). Off, the default: Ctrl+X/C/V
    /// say "not available yet", as before E3.
    pub fn set_clipboard(&mut self, on: bool) {
        self.clipboard = on;
    }

    /// Ctrl+C (and Ctrl+X, `cut`): the selection to the clipboard. An empty
    /// selection does nothing; one over the cap is refused here. A cut is
    /// an edit, so a read-only view refuses it (a copy is not).
    fn copy(&mut self, cut: bool) -> Effect {
        if !self.clipboard {
            self.message = Some(Message::ClipboardLater);
            return Effect::None;
        }
        if cut && !self.editable() {
            return Effect::None;
        }
        let sel = self.doc.selection();
        if sel.start() == sel.end() {
            return Effect::None;
        }
        let text = self.doc.selected_text();
        if text.len() > editor_logic::CLIP_MAX {
            self.message = Some(Message::ClipTooMuch);
            self.log
                .push(format!("clip refused reason=size len={}", text.len()));
            return Effect::None;
        }
        self.pending_cut = cut.then(|| (sel.start()..sel.end(), text.clone()));
        Effect::ClipSet(text)
    }

    /// The set the last [`Effect::ClipSet`] asked for: `status` 0 if the WM
    /// stored it. A cut then removes its text, as one undo step, if the
    /// selection is still the one it copied; a refused set removes nothing.
    pub fn clip_set_done(&mut self, status: u32) {
        let cut = self.pending_cut.take();
        if status != 0 {
            self.message = Some(editor_logic::clip_message(status));
            self.log.push(format!("clip set refused status={status}"));
            return;
        }
        let sel = self.doc.selection();
        match cut {
            Some((range, text))
                if range == (sel.start()..sel.end()) && self.doc.selected_text() == text =>
            {
                let (_, change) = self.doc.cut();
                self.changed(Some(change));
                self.ensure_visible();
                self.log.push(format!("clip set cut={}", range.len()));
            }
            Some((range, _)) => self
                .log
                .push(format!("clip set cut-skipped moved={}", range.len())),
            None => self.log.push(String::from("clip set")),
        }
    }

    /// Ctrl+V: ask the WM for the clipboard's text.
    fn paste(&mut self) -> Effect {
        if !self.clipboard {
            self.message = Some(Message::ClipboardLater);
            return Effect::None;
        }
        if !self.editable() {
            return Effect::None;
        }
        Effect::ClipGet
    }

    /// The get the last [`Effect::ClipGet`] asked for: the text, or the
    /// WM's refusal. The text replaces the selection as one undo step,
    /// through the core's cap (D7): past it, nothing changes.
    pub fn clip_get_done(&mut self, got: Result<&[u8], u32>) {
        let text = match got.map(core::str::from_utf8) {
            Ok(Ok(text)) => text,
            Ok(Err(_)) => {
                self.message = Some(Message::ClipUnavailable);
                self.log
                    .push(String::from("clip get refused reason=not-text"));
                return;
            }
            Err(status) => {
                self.message = Some(editor_logic::clip_message(status));
                self.log.push(format!("clip get refused status={status}"));
                return;
            }
        };
        if !self.editable() {
            return;
        }
        match self.doc.try_paste(text) {
            Ok(change) => {
                self.changed(Some(change));
                self.ensure_visible();
                self.log.push(format!("clip pasted len={}", text.len()));
            }
            Err(too_large) => {
                self.message = Some(Message::TooLarge);
                self.log.push(format!(
                    "edit refused reason=cap would_be={} len={}",
                    too_large.would_be,
                    self.doc.serialized_len()
                ));
            }
        }
    }

    /// D6: a read-only view takes no edit.
    fn editable(&mut self) -> bool {
        if self.access == Access::ReadOnly {
            self.message = Some(Message::ReadOnly);
            self.log.push(String::from("edit refused reason=read-only"));
            false
        } else {
            true
        }
    }

    /// D7: typed text goes through the core's cap check; an edit past it
    /// is refused whole and the document is untouched.
    fn type_text(&mut self, text: &str) {
        if !self.editable() {
            return;
        }
        match self.doc.try_type_text(text) {
            Ok(change) => self.changed(Some(change)),
            Err(too_large) => {
                self.message = Some(Message::TooLarge);
                self.log.push(format!(
                    "edit refused reason=cap would_be={} len={}",
                    too_large.would_be,
                    self.doc.serialized_len()
                ));
            }
        }
    }

    fn changed(&mut self, change: Option<LineChange>) {
        if let Some(change) = change {
            self.wrap.edit(change);
        }
        if self.doc.history().trimmed() && !self.trimmed_seen {
            self.trimmed_seen = true;
            self.message = Some(Message::HistoryTrimmed);
        }
    }

    /// D6: Save on a read-only view never reaches W1.
    fn save_effect(&mut self) -> Effect {
        if !editor_logic::save_allowed(self.access) {
            self.message = Some(Message::SaveUnavailable);
            self.log
                .push(String::from("save unavailable reason=read-only"));
            self.closer.saved(false);
            return Effect::None;
        }
        Effect::Save(self.doc.save_bytes())
    }

    /// The W1 save the last [`Effect::Save`] asked for returned `ret`.
    pub fn save_done(&mut self, ret: i64) -> Effect {
        let ok = ret == 0;
        if ok {
            self.doc.mark_saved();
        }
        self.message = Some(editor_logic::save_message(ret));
        match self.closer.saved(ok) {
            Close::Exit => Effect::Exit,
            _ => Effect::None,
        }
    }

    fn move_to(&mut self, to: Move, extend: bool) {
        let motion = match to {
            Move::Left => Motion::Left,
            Move::Right => Motion::Right,
            Move::WordLeft => Motion::WordLeft,
            Move::WordRight => Motion::WordRight,
            Move::LineStart => Motion::LineStart,
            Move::LineEnd => Motion::LineEnd,
            Move::DocStart => Motion::DocStart,
            Move::DocEnd => Motion::DocEnd,
            Move::Up | Move::Down | Move::PageUp | Move::PageDown => {
                let rows = match to {
                    Move::Up => -1,
                    Move::Down => 1,
                    // A page is the visible rows less one (as Arthur's
                    // scrollback).
                    Move::PageUp => -(ROWS as isize - 1),
                    _ => ROWS as isize - 1,
                };
                let head = self.doc.selection().head;
                let goal = match self.goal_x {
                    Some(goal) => goal,
                    None => self.wrap.x_of(&self.doc, &self.layer, head),
                };
                let at = self.wrap.vertical(&self.doc, &self.layer, head, rows, goal);
                self.doc.set_head(at, extend);
                self.goal_x = Some(goal);
                return;
            }
        };
        self.doc.motion(motion, extend);
    }

    fn find_key(&mut self, key: FindKey) {
        let Some(mut query) = self.find.take() else {
            return;
        };
        let sel = self.doc.selection();
        let found = match key {
            FindKey::Close => return,
            FindKey::Nothing => {
                self.find = Some(query);
                return;
            }
            FindKey::Char(c) => {
                query.push(c);
                self.doc.find(&query, sel.start(), true, true)
            }
            FindKey::Backspace => {
                query.pop();
                if query.is_empty() {
                    self.find = Some(query);
                    return;
                }
                self.doc.find(&query, sel.start(), true, true)
            }
            FindKey::Next => self.doc.find(&query, sel.end(), true, true),
            FindKey::Previous => self.doc.find(&query, sel.start(), false, true),
        };
        match found {
            Some(range) => {
                self.doc.set_head(range.start, false);
                self.doc.set_head(range.end, true);
                self.log.push(format!("find at={}", range.start));
            }
            None if !query.is_empty() => self.message = Some(Message::NotFound),
            None => {}
        }
        self.find = Some(query);
    }

    /// A forwarded pointer event (kind 3): `buttons` bit 0 is the primary
    /// button, `(x, y)` client-local.
    pub fn pointer(&mut self, buttons: u8, phase: u16, x: i32, y: i32, now_ms: u64) -> Effect {
        self.pending_cut = None;
        self.now_ms = self.now_ms.max(now_ms);
        self.blink.reset(self.now_ms);
        if self.refusal.is_some() {
            return Effect::None;
        }
        let primary = buttons & 1 != 0;
        if self.closer.asking() {
            if phase == PHASE_DOWN && primary {
                for (i, (_, answer)) in PROMPT_BUTTONS.iter().enumerate() {
                    let r = button_rect(i);
                    if x >= r.x && x < r.right() && y >= r.y && y < r.bottom() {
                        return self.answer(*answer);
                    }
                }
            }
            return Effect::None;
        }
        match phase {
            PHASE_DOWN if primary && (TEXT_Y..STATUS_Y).contains(&y) => {
                self.goal_x = None;
                let at = self.hit(x, y);
                match self.clicks.press(now_ms, x, y) {
                    1 => {
                        self.doc.set_head(at, false);
                        self.dragging = true;
                    }
                    2 => self.select_word(at),
                    _ => self.select_line(at),
                }
                self.log.push(format!(
                    "pointer press line={} col={}",
                    self.line_col().0,
                    self.line_col().1
                ));
            }
            PHASE_MOVE if self.dragging && primary => {
                // Dragging past the top or bottom of the text scrolls.
                if y < TEXT_Y {
                    self.scroll(-1);
                } else if y >= TEXT_Y + ROWS as i32 * ROW_H {
                    self.scroll(1);
                }
                let at = self.hit(x, y);
                self.doc.set_head(at, true);
            }
            PHASE_UP | PHASE_MOVE => self.dragging = false,
            _ => {}
        }
        self.ensure_visible();
        Effect::None
    }

    /// A wheel notch (positive away from the user: up). Moves the view, not
    /// the cursor.
    pub fn wheel(&mut self, delta: i16) {
        self.blink.reset(self.now_ms);
        if self.refusal.is_none() {
            self.scroll(-isize::from(delta.signum()) * WHEEL_ROWS);
        }
    }

    fn select_word(&mut self, at: usize) {
        let line = self.doc.lines().line_of(at);
        let start = self.doc.lines().start(line);
        let text = self.doc.line_text(line);
        let local = at - start;
        let end = word_right(&text, local).unwrap_or(text.len());
        let begin = word_left(&text, end).unwrap_or(0);
        self.doc.set_head(start + begin, false);
        self.doc.set_head(start + end, true);
    }

    fn select_line(&mut self, at: usize) {
        let line = self.doc.lines().line_of(at);
        let range = self.doc.line_range(line);
        let end = if range.end < self.doc.len() {
            range.end + 1
        } else {
            range.end
        };
        self.doc.set_head(range.start, false);
        self.doc.set_head(end, true);
    }

    // --- The view -------------------------------------------------------

    /// `n` visual rows from `pos` (negative: up), clamped to the document.
    fn step(&mut self, pos: (usize, usize), n: isize) -> (usize, usize) {
        let (mut line, mut row) = pos;
        let mut left = n;
        while left < 0 {
            if row > 0 {
                row -= 1;
            } else if line > 0 {
                line -= 1;
                row = self.wrap.rows(&self.doc, &self.layer, line).len() - 1;
            } else {
                break;
            }
            left += 1;
        }
        while left > 0 {
            if row + 1 < self.wrap.rows(&self.doc, &self.layer, line).len() {
                row += 1;
            } else if line + 1 < self.doc.lines().count() {
                line += 1;
                row = 0;
            } else {
                break;
            }
            left -= 1;
        }
        (line, row)
    }

    fn scroll(&mut self, rows: isize) {
        self.top = self.step(self.top, rows);
    }

    /// Keep the cursor's row on screen.
    fn ensure_visible(&mut self) {
        let lines = self.doc.lines().count();
        if self.top.0 >= lines {
            self.top = (lines - 1, 0);
        }
        let rows = self.wrap.rows(&self.doc, &self.layer, self.top.0).len();
        if self.top.1 >= rows {
            self.top.1 = rows - 1;
        }
        let head = self.doc.selection().head;
        let caret = self.wrap.row_of(&self.doc, &self.layer, head);
        if caret < self.top {
            self.top = caret;
            return;
        }
        let bottom = self.step(self.top, ROWS as isize - 1);
        if caret > bottom {
            self.top = self.step(caret, -(ROWS as isize - 1));
        }
    }

    /// The document offset nearest client point `(x, y)`.
    fn hit(&mut self, x: i32, y: i32) -> usize {
        let r = ((y - TEXT_Y).max(0) / ROW_H) as isize;
        let (line, row) = self.step(self.top, r.min(ROWS as isize - 1));
        let rows = self.wrap.rows(&self.doc, &self.layer, line).to_vec();
        let range = rows[row].clone();
        let text = self.doc.line_text(line);
        let mut stops = Vec::new();
        self.layer.boundaries(&text[range.clone()], &mut stops);
        // A wrapped row's last stop is the next row's first.
        let usable = if row + 1 == rows.len() {
            stops.len()
        } else {
            stops.len().saturating_sub(1).max(1)
        };
        let px = (x - TEXT_X) as f32;
        let best = stops[..usable]
            .iter()
            .min_by(|a, b| (a.1 - px).abs().total_cmp(&(b.1 - px).abs()))
            .map_or(0, |s| s.0);
        self.doc.lines().start(line) + range.start + best
    }

    fn visible(&mut self) -> Vec<Shown> {
        let mut out = Vec::with_capacity(ROWS);
        if self.refusal.is_some() {
            return out;
        }
        let (mut line, mut row) = self.top;
        let lines = self.doc.lines().count();
        while out.len() < ROWS && line < lines {
            let rows = self.wrap.rows(&self.doc, &self.layer, line).to_vec();
            if row >= rows.len() {
                line += 1;
                row = 0;
                continue;
            }
            let base = self.doc.lines().start(line);
            let text = self.doc.line_text(line);
            let range = rows[row].clone();
            out.push(Shown {
                line,
                row,
                start: base + range.start,
                end: base + range.end,
                text: String::from(&text[range]),
            });
            row += 1;
        }
        out
    }

    // --- Drawing --------------------------------------------------------

    /// Draw what changed into `pixels` (`stride` pixels per row, the client
    /// at its top left). Returns the damaged band `(y, height)`, or `None`
    /// when nothing changed. `None` too if `pixels` is too small.
    pub fn render(&mut self, pixels: &mut [u32], stride: usize) -> Option<(u16, u16)> {
        let mut canvas = Canvas::new(pixels, WIDTH, HEIGHT, stride)?;
        let first = self.drawn_title.is_none();
        let mut band: Option<(i32, i32)> = None;
        let mut damage = |y0: i32, y1: i32| {
            band = Some(match band {
                Some((a, b)) => (a.min(y0), b.max(y1)),
                None => (y0, y1),
            });
        };
        if first {
            canvas.fill(Rect::new(0, 0, WIDTH as i32, HEIGHT as i32), BG);
            damage(0, HEIGHT as i32);
        }

        // The title band.
        let title = editor_logic::title(self.lang, &self.name, self.access);
        let sig = Sig::new().str(&title).0;
        if self.drawn_title != Some(sig) {
            self.drawn_title = Some(sig);
            canvas.fill(Rect::new(0, 0, WIDTH as i32, TITLE_H), BAND_BG);
            canvas.fill(Rect::new(0, TITLE_H - 1, WIDTH as i32, 1), RULE);
            let clip = Rect::new(0, 0, WIDTH as i32, TITLE_H - 1);
            self.draw_label(&mut canvas, &title, TEXT_X as f32, 4, TITLE_TEXT, clip);
            damage(0, TITLE_H);
        }

        // The text rows (or the refusal).
        let prompt = self.closer.asking();
        let shown = self.visible();
        let sel = self.doc.selection();
        let caret_on = self.refusal.is_none() && !prompt && self.blink.visible(self.now_ms);
        let mut redrawn_under_prompt = false;
        for r in 0..ROWS {
            let y = TEXT_Y + r as i32 * ROW_H;
            let (sig, row) = match shown.get(r) {
                Some(s) => {
                    let (hl, caret) = self.row_marks(s, sel.start(), sel.end(), sel.head, caret_on);
                    let mut sig = Sig::new().str(&s.text).n(1);
                    if let Some((a, b)) = hl {
                        sig = sig.n(a as u64).n(b as u64);
                    }
                    if let Some(c) = caret {
                        sig = sig.n(0xC0 + c as u64);
                    }
                    (sig.n(u64::from(prompt)).0, Some((s, hl, caret)))
                }
                None => {
                    let notice = match (r, self.refusal) {
                        (5, Some(refusal)) => refusal.text(self.lang),
                        _ => "",
                    };
                    (Sig::new().str(notice).n(u64::from(prompt)).0, None)
                }
            };
            if self.drawn_rows[r] == Some(sig) {
                continue;
            }
            self.drawn_rows[r] = Some(sig);
            let rect = Rect::new(0, y, WIDTH as i32, ROW_H);
            canvas.fill(rect, BG);
            if let Some((s, hl, caret)) = row {
                if let Some((a, b)) = hl {
                    canvas.fill(Rect::new(TEXT_X + a, y, (b - a).max(1), ROW_H), SELECTION);
                }
                let clip = Rect::new(TEXT_X - 4, y, TEXT_W + 8, ROW_H);
                let baseline = y + self.layer.baseline();
                self.layer
                    .draw(&mut canvas, &s.text, (TEXT_X as f32, baseline), TEXT, clip);
                if let Some(c) = caret {
                    canvas.fill(Rect::new(TEXT_X + c - 1, y + 2, 2, ROW_H - 4), CARET);
                }
            } else if r == 5
                && let Some(refusal) = self.refusal
            {
                let text = refusal.text(self.lang);
                let w = self.label_width(text);
                let x = (WIDTH as f32 - w) / 2.0;
                self.draw_label(&mut canvas, text, x, y, TEXT, rect);
            }
            if y + ROW_H > PROMPT.y && y < PROMPT.bottom() {
                redrawn_under_prompt = true;
            }
            damage(y, y + ROW_H);
        }
        self.shown = shown;

        // The close prompt, over the text.
        if prompt && (redrawn_under_prompt || !self.drawn_prompt) {
            self.draw_prompt(&mut canvas);
            damage(PROMPT.y, PROMPT.bottom());
        }
        self.drawn_prompt = prompt;

        // The status line.
        let status = self.status();
        let sig = Sig::new()
            .str(&status.left)
            .str(status.message.unwrap_or(""))
            .str(&status.right)
            .0;
        if self.drawn_status != Some(sig) {
            self.drawn_status = Some(sig);
            let rect = Rect::new(0, STATUS_Y, WIDTH as i32, STATUS_H);
            canvas.fill(rect, BAND_BG);
            canvas.fill(Rect::new(0, STATUS_Y, WIDTH as i32, 1), RULE);
            let y = STATUS_Y + 3;
            self.draw_label(
                &mut canvas,
                &status.left,
                TEXT_X as f32,
                y,
                STATUS_TEXT,
                rect,
            );
            let left_w = self.label_width(&status.left);
            if let Some(message) = status.message {
                let x = TEXT_X as f32 + left_w + 24.0;
                self.draw_label(&mut canvas, message, x, y, MESSAGE_TEXT, rect);
            }
            let right_w = self.label_width(&status.right);
            let x = (WIDTH as i32 - TEXT_X) as f32 - right_w;
            self.draw_label(&mut canvas, &status.right, x, y, STATUS_TEXT, rect);
            damage(STATUS_Y, STATUS_Y + STATUS_H);
        }

        band.map(|(a, b)| (a as u16, (b - a) as u16))
    }

    /// A row's selection span and caret x, in px from the text's left.
    fn row_marks(
        &self,
        s: &Shown,
        sel_start: usize,
        sel_end: usize,
        head: usize,
        caret_on: bool,
    ) -> (Option<(i32, i32)>, Option<i32>) {
        let mut stops = Vec::new();
        self.layer.boundaries(&s.text, &mut stops);
        let x_at = |at: usize| -> i32 {
            let local = at.clamp(s.start, s.end) - s.start;
            let x = stops.iter().find(|p| p.0 == local).map_or(0.0, |p| p.1);
            neo_text::raster::floor(x + 0.5) as i32
        };
        let line_end = self.doc.line_range(s.line).end;
        let row_last = s.end == line_end;
        let hl = if sel_start < sel_end && sel_start <= s.end && sel_end >= s.start {
            let a = x_at(sel_start.max(s.start));
            let mut b = x_at(sel_end.min(s.end));
            // The line end itself is selected: show it as a little more.
            if row_last && sel_end > s.end && s.end < self.doc.len() {
                b += 6;
            }
            (b > a || sel_end > s.end).then_some((a, b))
        } else {
            None
        };
        // The cursor at a wrapped row's end belongs to the next row (as the
        // wrap cache's `row_of` says).
        let caret = (caret_on && head >= s.start && (head < s.end || (head == s.end && row_last)))
            .then(|| x_at(head));
        (hl, caret)
    }

    fn label_width(&self, text: &str) -> f32 {
        let mut stops = Vec::new();
        self.layer.boundaries(text, &mut stops);
        stops.last().map_or(0.0, |s| s.1)
    }

    /// One label row: `y` is the row's top (a [`ROW_H`] row).
    fn draw_label(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        x: f32,
        y: i32,
        color: u32,
        clip: Rect,
    ) {
        let baseline = y + self.layer.baseline();
        self.layer.draw(canvas, text, (x, baseline), color, clip);
    }

    fn draw_prompt(&mut self, canvas: &mut Canvas<'_>) {
        canvas.fill(PROMPT, RULE);
        let inner = Rect::new(
            PROMPT.x + 1,
            PROMPT.y + 1,
            PROMPT.width - 2,
            PROMPT.height - 2,
        );
        canvas.fill(inner, PROMPT_BG);
        let question = editor_logic::prompt_question(self.lang, &self.name);
        let x = PROMPT.x as f32 + 20.0;
        self.draw_label(canvas, &question, x, PROMPT.y + 16, TITLE_TEXT, inner);
        for (i, &(label, _)) in PROMPT_BUTTONS.iter().enumerate() {
            let label = i18n_core::editor::text(self.lang, label);
            let r = button_rect(i);
            canvas.fill(r, BUTTON_BG);
            let w = self.label_width(label);
            let x = r.x as f32 + (r.width as f32 - w) / 2.0;
            self.draw_label(canvas, label, x, r.y + 4, TEXT, r);
        }
    }
}

/// The prompt's button `i` (left to right).
pub fn button_rect(i: usize) -> Rect {
    Rect::new(PROMPT.x + 20 + i as i32 * 136, PROMPT.y + 56, 128, 28)
}

/// FNV-1a over a band's inputs: the band is redrawn when this changes.
#[derive(Clone, Copy)]
struct Sig(u64);

impl Sig {
    fn new() -> Self {
        Sig(0xcbf2_9ce4_8422_2325)
    }
    fn bytes(mut self, bytes: &[u8]) -> Self {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self
    }
    fn str(self, s: &str) -> Self {
        self.bytes(s.as_bytes()).bytes(&[0xff])
    }
    fn n(self, v: u64) -> Self {
        self.bytes(&v.to_le_bytes())
    }
}

/// FNV-1a 64 over the client's pixels as RGB bytes, row by row (the
/// browser's frame hash): the scenario computes the same over the
/// screendump's client rect, independently of the drawing.
pub fn frame_fnv1a64(pixels: &[u32], stride: usize) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for y in 0..HEIGHT {
        for &p in &pixels[y * stride..y * stride + WIDTH] {
            for b in [(p >> 16) as u8, (p >> 8) as u8, p as u8] {
                hash ^= u64::from(b);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    hash
}

/// FNV-1a 64 over bytes (the file's content, in the scenario's log).
pub fn bytes_fnv1a64(bytes: &[u8]) -> u64 {
    Sig::new().bytes(bytes).0
}
