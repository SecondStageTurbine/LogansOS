// SPDX-License-Identifier: MPL-2.0
//! E2's host KATs (the dispatch's gate item 2): the key map, the status
//! line's text, the close prompt's state machine and the D6/D7 decisions,
//! then the window over a fixed-advance layer (exact geometry) and over T0.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use neo_edit_core::Measure;
use neo_edit_core::wrap::{FixedAdvance, wrap_line};
use neo_text::{Canvas, Rect};

use crate::editor_logic::{
    self, Access, Answer, Clicks, Close, Closer, Command, FindKey, Lang, Message, Move, Msg,
    PROMPT_BUTTONS, Refusal, SaveFailure, map_find_key, map_key, map_prompt_key, usage::*,
};
use crate::layer::{ROW_H, T0Layer, TextLayer};
use crate::view::{self, Editor, Effect};

const CTRL: u8 = editor_logic::MOD_LCTRL;
const SHIFT: u8 = editor_logic::MOD_LSHIFT;
const RCTRL: u8 = editor_logic::MOD_RCTRL;

// --- The key map (THINK §2) ----------------------------------------------

#[test]
fn the_key_map_row_by_row() {
    let mv = |to, extend| Command::Move { to, extend };
    let rows: &[(u8, u8, Command)] = &[
        (S, CTRL, Command::Save),
        (Z, CTRL, Command::Undo),
        (Y, CTRL, Command::Redo),
        (Z, CTRL | SHIFT, Command::Redo),
        (X, CTRL, Command::Cut),
        (C, CTRL, Command::Copy),
        (V, CTRL, Command::Paste),
        (A, CTRL, Command::SelectAll),
        (F, CTRL, Command::Find),
        (W, CTRL, Command::Close),
        (W, RCTRL, Command::Close),
        (LEFT, CTRL, mv(Move::WordLeft, false)),
        (RIGHT, CTRL | SHIFT, mv(Move::WordRight, true)),
        (HOME, 0, mv(Move::LineStart, false)),
        (END, SHIFT, mv(Move::LineEnd, true)),
        (HOME, CTRL, mv(Move::DocStart, false)),
        (END, CTRL, mv(Move::DocEnd, false)),
        (PAGE_UP, 0, mv(Move::PageUp, false)),
        (PAGE_DOWN, 0, mv(Move::PageDown, false)),
        (LEFT, 0, mv(Move::Left, false)),
        (RIGHT, SHIFT, mv(Move::Right, true)),
        (UP, 0, mv(Move::Up, false)),
        (DOWN, SHIFT, mv(Move::Down, true)),
        (ENTER, 0, Command::Newline),
        (KP_ENTER, 0, Command::Newline),
        (TAB, 0, Command::Tab),
        (BACKSPACE, 0, Command::Backspace),
        (DELETE, 0, Command::Delete),
        (A, 0, Command::Insert('a')),
        (A, SHIFT, Command::Insert('A')),
        (0x1e, SHIFT, Command::Insert('!')),
        (0x27, 0, Command::Insert('0')),
        (SPACE, 0, Command::Insert(' ')),
        (0x34, SHIFT, Command::Insert('"')),
        // Ctrl with an unused letter, a bare Alt chord, a key with no char.
        (0x0b, CTRL, Command::Nothing),
        (A, editor_logic::MOD_LALT, Command::Nothing),
        (0x3a, 0, Command::Nothing),
    ];
    for &(usage, mods, want) in rows {
        assert_eq!(
            map_key(usage, mods),
            want,
            "usage {usage:#x} mods {mods:#x}"
        );
    }
}

#[test]
fn the_find_and_prompt_keys() {
    assert_eq!(map_find_key(ENTER, 0), FindKey::Next);
    assert_eq!(map_find_key(ENTER, SHIFT), FindKey::Previous);
    assert_eq!(map_find_key(ESCAPE, 0), FindKey::Close);
    assert_eq!(map_find_key(F, CTRL), FindKey::Close);
    assert_eq!(map_find_key(BACKSPACE, 0), FindKey::Backspace);
    assert_eq!(map_find_key(A, SHIFT), FindKey::Char('A'));
    assert_eq!(map_find_key(S, CTRL), FindKey::Nothing);

    assert_eq!(map_prompt_key(S, 0), Some(Answer::Save));
    assert_eq!(map_prompt_key(ENTER, 0), Some(Answer::Save));
    assert_eq!(map_prompt_key(D, 0), Some(Answer::DontSave));
    assert_eq!(map_prompt_key(ESCAPE, 0), Some(Answer::Cancel));
    assert_eq!(map_prompt_key(C, 0), Some(Answer::Cancel));
    // Ctrl+S in the prompt is not an answer; nor is any other key.
    assert_eq!(map_prompt_key(S, CTRL), None);
    assert_eq!(map_prompt_key(A, 0), None);
}

// --- D6, the open, the save, the prompt ------------------------------------

#[test]
fn d6_rights_decide_the_access() {
    use editor_logic::{RIGHT_READ, RIGHT_WRITE, access};
    assert_eq!(access(RIGHT_READ | RIGHT_WRITE), Some(Access::ReadWrite));
    assert_eq!(access(RIGHT_READ), Some(Access::ReadOnly));
    assert_eq!(access(RIGHT_READ | 1 << 2), Some(Access::ReadOnly));
    assert_eq!(access(RIGHT_WRITE), None);
    assert_eq!(access(0), None);
    assert!(editor_logic::save_allowed(Access::ReadWrite));
    assert!(!editor_logic::save_allowed(Access::ReadOnly));
    assert_eq!(
        editor_logic::title(Lang::En, "notes.txt", Access::ReadOnly),
        "notes.txt \u{2014} read-only"
    );
    assert_eq!(
        editor_logic::title(Lang::En, "notes.txt", Access::ReadWrite),
        "notes.txt"
    );
}

#[test]
fn the_open_refusals_say_what_section_3_says() {
    use neo_edit_core::NotText;
    assert_eq!(editor_logic::open_refusal(NotText::Nul), Refusal::NotText);
    assert_eq!(
        editor_logic::open_refusal(NotText::InvalidUtf8),
        Refusal::NotText
    );
    assert_eq!(
        editor_logic::open_refusal(NotText::TooLarge),
        Refusal::TooLarge
    );
    assert_eq!(Refusal::NotText.text(Lang::En), "This isn't a text file.");
    assert_eq!(
        Refusal::TooLarge.text(Lang::En),
        "This file is too large to edit."
    );
}

#[test]
fn a_save_result_is_a_status_message() {
    use editor_logic::{EACCES, EINVAL, EIO, ESTALE, save_message};
    assert_eq!(save_message(0), Message::Saved);
    assert_eq!(
        save_message(ESTALE),
        Message::NotSaved(SaveFailure::Changed)
    );
    assert_eq!(
        save_message(EACCES),
        Message::NotSaved(SaveFailure::NoPermission)
    );
    assert_eq!(
        save_message(EINVAL),
        Message::NotSaved(SaveFailure::NoSpace)
    );
    assert_eq!(save_message(EIO), Message::NotSaved(SaveFailure::Device));
    assert_eq!(save_message(-38), Message::NotSaved(SaveFailure::Other));
    assert_eq!(
        Message::TooLarge.text(Lang::En),
        "This file can't get any larger"
    );
    assert_eq!(
        Message::SaveUnavailable.text(Lang::En),
        "Save is unavailable: this file is read-only"
    );
}

#[test]
fn the_close_prompt_state_machine() {
    // A saved document closes at once.
    let mut c = Closer::default();
    assert_eq!(c.request(false), Close::Exit);
    assert!(!c.asking());
    // An answer with no prompt shown does nothing.
    assert_eq!(c.answer(Answer::DontSave), Close::Resume);

    // Unsaved: ask. Cancel goes back; ask again; Don't save closes.
    assert_eq!(c.request(true), Close::Ask);
    assert!(c.asking());
    assert_eq!(c.answer(Answer::Cancel), Close::Resume);
    assert!(!c.asking());
    assert_eq!(c.request(true), Close::Ask);
    assert_eq!(c.answer(Answer::DontSave), Close::Exit);

    // Save: the save, then close only if it worked.
    let mut c = Closer::default();
    c.request(true);
    assert_eq!(c.answer(Answer::Save), Close::Save);
    assert_eq!(c.saved(true), Close::Exit);
    let mut c = Closer::default();
    c.request(true);
    assert_eq!(c.answer(Answer::Save), Close::Save);
    assert_eq!(c.saved(false), Close::Resume);
    assert!(!c.asking());
    // A plain Ctrl+S (no prompt) never closes.
    assert_eq!(c.saved(true), Close::Resume);
}

#[test]
fn the_status_line_text() {
    let s = editor_logic::status_line(Lang::En, "notes.txt", false, 1, 1, None);
    assert_eq!(s.left, "notes.txt");
    assert_eq!(s.message, None);
    assert_eq!(s.right, "Ln 1, Col 1");
    let s = editor_logic::status_line(Lang::En, "notes.txt", true, 12, 40, Some(Message::TooLarge));
    assert_eq!(s.left, "notes.txt \u{2022}");
    assert_eq!(s.message, Some("This file can't get any larger"));
    assert_eq!(s.right, "Ln 12, Col 40");
    let s = editor_logic::find_status(Lang::En, "wor", Some(Message::NotFound));
    assert_eq!(s.left, "Find: wor");
    assert_eq!(s.message, Some("Not found"));
}

#[test]
fn double_and_triple_clicks() {
    let mut c = Clicks::default();
    assert_eq!(c.press(1000, 10, 10), 1);
    assert_eq!(c.press(1200, 12, 9), 2);
    assert_eq!(c.press(1400, 12, 9), 3);
    // A fourth starts over; so does one too late or too far.
    assert_eq!(c.press(1500, 12, 9), 1);
    assert_eq!(c.press(2100, 12, 9), 1);
    assert_eq!(c.press(2200, 30, 9), 1);
}

// --- The window, over a fixed-advance layer ------------------------------

/// 8 px per grapheme (a tab four), rows of ROW_H; "ink" is a 4x8 block per
/// non-space grapheme, so a test can see where text went without a font.
struct Fixed;

impl Measure for Fixed {
    fn boundaries(&self, line: &str, out: &mut Vec<(usize, f32)>) {
        FixedAdvance(8.0).boundaries(line, out);
    }
}

const INK: u32 = 0x00AB_CDEF;

impl TextLayer for Fixed {
    fn line_height(&self) -> i32 {
        ROW_H
    }
    fn baseline(&self) -> i32 {
        14
    }
    fn wrap(&self, para: &str, width: f32, out: &mut Vec<Range<usize>>) {
        *out = wrap_line(self, para, width);
    }
    fn draw(
        &mut self,
        canvas: &mut Canvas<'_>,
        line: &str,
        origin: (f32, i32),
        _: u32,
        clip: Rect,
    ) {
        let mut stops = Vec::new();
        self.boundaries(line, &mut stops);
        for w in stops.windows(2) {
            if !line[w[0].0..w[1].0].trim().is_empty() {
                let r = Rect::new(origin.0 as i32 + w[0].1 as i32 + 2, origin.1 - 8, 4, 8);
                canvas.fill(r.intersect(&clip), INK);
            }
        }
    }
}

fn editor(bytes: &[u8], access: Access) -> Editor<Fixed> {
    Editor::with_layer(Fixed, "notes.txt", Some(access), Ok(bytes))
}

fn typed(e: &mut Editor<Fixed>, text: &str) {
    for c in text.chars() {
        let (usage, mods) = match c {
            '\n' => (ENTER, 0),
            'a'..='z' => (A + (c as u8 - b'a'), 0),
            'A'..='Z' => (A + (c as u8 - b'A'), SHIFT),
            ' ' => (SPACE, 0),
            _ => panic!("typed: {c:?}"),
        };
        assert_eq!(e.key(usage, mods), Effect::None);
    }
}

#[test]
fn type_save_and_the_bytes_keep_crlf() {
    let mut e = editor(b"Hello\r\nworld\r\n", Access::ReadWrite);
    assert_eq!(e.line_col(), (1, 1));
    e.key(END, CTRL);
    assert_eq!(e.line_col(), (3, 1));
    typed(&mut e, "abc");
    assert!(e.document().is_dirty());
    assert_eq!(e.status().left, "notes.txt \u{2022}");
    assert_eq!(e.status().right, "Ln 3, Col 4");
    // The byte oracle: CRLF kept, the typed text after the last line end.
    let Effect::Save(bytes) = e.key(S, CTRL) else {
        panic!("Ctrl+S saves");
    };
    assert_eq!(bytes, b"Hello\r\nworld\r\nabc");
    assert_eq!(e.save_done(0), Effect::None);
    assert!(!e.document().is_dirty());
    assert_eq!(e.message(), Some(Message::Saved));
    // A failed save keeps the document unsaved and says why.
    typed(&mut e, "d");
    let Effect::Save(_) = e.key(S, CTRL) else {
        panic!()
    };
    assert_eq!(e.save_done(editor_logic::ESTALE), Effect::None);
    assert!(e.document().is_dirty());
    assert_eq!(e.message(), Some(Message::NotSaved(SaveFailure::Changed)));
}

#[test]
fn the_prompt_through_the_window() {
    let mut e = editor(b"one\n", Access::ReadWrite);
    // Clean: Ctrl+W closes at once.
    assert_eq!(e.key(W, CTRL), Effect::Exit);

    let mut e = editor(b"one\n", Access::ReadWrite);
    typed(&mut e, "x");
    assert_eq!(e.key(W, CTRL), Effect::None);
    assert!(e.prompt_shown());
    // Typing while asked does nothing to the document.
    assert_eq!(e.key(A, 0), Effect::None);
    assert_eq!(e.document().text(), "xone\n");
    // Cancel: back to editing.
    assert_eq!(e.key(ESCAPE, 0), Effect::None);
    assert!(!e.prompt_shown());
    typed(&mut e, "y");
    assert_eq!(e.document().text(), "xyone\n");
    // Don't save: closes, nothing written.
    e.key(W, CTRL);
    assert_eq!(e.key(D, 0), Effect::Exit);

    // Save: the bytes, then the close once the save worked.
    let mut e = editor(b"one\n", Access::ReadWrite);
    typed(&mut e, "z");
    e.key(W, CTRL);
    assert_eq!(e.key(S, 0), Effect::Save(b"zone\n".to_vec()));
    assert_eq!(e.save_done(0), Effect::Exit);

    // A failed prompt save stays open, unsaved.
    let mut e = editor(b"one\n", Access::ReadWrite);
    typed(&mut e, "z");
    e.key(W, CTRL);
    assert!(matches!(e.key(ENTER, 0), Effect::Save(_)));
    assert_eq!(e.save_done(editor_logic::EIO), Effect::None);
    assert!(!e.prompt_shown());
    assert!(e.document().is_dirty());
    let log = e.take_log();
    assert_eq!(log, ["prompt shown", "prompt answer=save"]);
}

#[test]
fn d6_a_read_only_view() {
    let mut e = editor(b"keep me\n", Access::ReadOnly);
    for (usage, mods) in [
        (A, 0),
        (ENTER, 0),
        (BACKSPACE, 0),
        (DELETE, 0),
        (Z, CTRL),
        (TAB, 0),
    ] {
        assert_eq!(e.key(usage, mods), Effect::None);
        assert_eq!(e.message(), Some(Message::ReadOnly));
    }
    assert_eq!(e.document().text(), "keep me\n");
    assert!(!e.document().is_dirty());
    // Save is unavailable: no bytes for W1 at all.
    assert_eq!(e.key(S, CTRL), Effect::None);
    assert_eq!(e.message(), Some(Message::SaveUnavailable));
    // Moving and selecting still work.
    e.key(END, 0);
    assert_eq!(e.line_col(), (1, 8));
    // Never dirty, so Ctrl+W closes without asking.
    assert_eq!(e.key(W, CTRL), Effect::Exit);
    let log = e.take_log();
    assert!(log.iter().any(|l| l == "save unavailable reason=read-only"));
    assert!(log.iter().any(|l| l == "edit refused reason=read-only"));
}

#[test]
fn d7_an_edit_past_the_cap_is_refused_whole() {
    let cap = neo_edit_core::MAX_FILE_BYTES;
    let mut bytes = Vec::with_capacity(cap);
    while bytes.len() + 64 <= cap {
        bytes.extend_from_slice(&[b'a'; 63]);
        bytes.push(b'\n');
    }
    assert_eq!(bytes.len(), cap);
    let mut e = editor(&bytes, Access::ReadWrite);
    assert_eq!(e.refusal(), None);
    for (usage, mods) in [(X, 0), (ENTER, 0), (TAB, 0)] {
        assert_eq!(e.key(usage, mods), Effect::None);
        assert_eq!(e.message(), Some(Message::TooLarge));
    }
    assert_eq!(e.document().serialized_len(), cap);
    assert!(!e.document().is_dirty());
    assert_eq!(e.document().history().undo_depth(), 0);
    assert_eq!(
        e.take_log()[0],
        alloc::format!("edit refused reason=cap would_be={} len={cap}", cap + 1)
    );
    // A shrink is fine, and then one byte fits again.
    e.key(BACKSPACE, 0);
    e.key(DELETE, 0);
    assert_eq!(e.document().serialized_len(), cap - 1);
    typed(&mut e, "q");
    assert_eq!(e.document().serialized_len(), cap);
    // Over the cap at open: refused, never a partial load.
    bytes.push(b'z');
    let e = editor(&bytes, Access::ReadWrite);
    assert_eq!(e.refusal(), Some(Refusal::TooLarge));
}

#[test]
fn a_non_text_file_is_refused() {
    for bytes in [&b"bin\x00ary"[..], b"\xff\xfe\x00", b"ok\xc3("] {
        let mut e = editor(bytes, Access::ReadWrite);
        assert_eq!(e.refusal(), Some(Refusal::NotText));
        assert_eq!(e.key(A, 0), Effect::None);
        assert_eq!(e.key(S, CTRL), Effect::None);
        assert_eq!(e.key(W, CTRL), Effect::Exit);
    }
    let e = Editor::with_layer(Fixed, "x", None, Ok(b"text"));
    assert_eq!(e.refusal(), Some(Refusal::Unreadable));
    let e = Editor::with_layer(Fixed, "", Some(Access::ReadWrite), Err(Refusal::NoFile));
    assert_eq!(e.refusal(), Some(Refusal::NoFile));
}

#[test]
fn moves_up_down_and_the_goal_column() {
    let mut e = editor(b"abcdefgh\nab\nabcdefgh\n", Access::ReadWrite);
    e.key(END, 0);
    assert_eq!(e.line_col(), (1, 9));
    e.key(DOWN, 0);
    assert_eq!(e.line_col(), (2, 3));
    // The goal column survives the short line.
    e.key(DOWN, 0);
    assert_eq!(e.line_col(), (3, 9));
    e.key(UP, SHIFT);
    assert_eq!(e.line_col(), (2, 3));
    assert_eq!(e.document().selection().anchor, 9 + 3 + 8);
    e.key(HOME, CTRL);
    assert_eq!(e.line_col(), (1, 1));
    e.key(RIGHT, CTRL);
    assert_eq!(e.line_col(), (1, 9));
}

#[test]
fn soft_wrap_at_the_window_width() {
    // 608 px at 8 px a grapheme: 76 per row. 100 x's wrap to 76 + 24.
    let line: String = core::iter::repeat_n('x', 100).collect();
    let mut e = editor(line.as_bytes(), Access::ReadWrite);
    let mut px = vec![0u32; view::WIDTH * view::HEIGHT];
    e.render(&mut px, view::WIDTH).unwrap();
    let rows: Vec<&str> = e.rows_text().collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].len(), 76);
    assert_eq!(rows[1].len(), 24);
    // Down from the first row's 10th column lands on the second's.
    for _ in 0..10 {
        e.key(RIGHT, 0);
    }
    e.key(DOWN, 0);
    assert_eq!(e.document().selection().head, 86);
}

#[test]
fn the_view_follows_the_cursor() {
    let text: String = (0..100).map(|i| alloc::format!("line {i}\n")).collect();
    let mut e = editor(text.as_bytes(), Access::ReadWrite);
    let mut px = vec![0u32; view::WIDTH * view::HEIGHT];
    e.key(END, CTRL);
    e.render(&mut px, view::WIDTH).unwrap();
    // The last line (empty, after the final `\n`) is the bottom row.
    let rows: Vec<&str> = e.rows_text().collect();
    assert_eq!(rows.len(), view::ROWS);
    assert_eq!(rows[view::ROWS - 1], "");
    assert_eq!(rows[view::ROWS - 2], "line 99");
    // A page up moves the cursor fifteen rows; the view keeps it in sight.
    e.key(PAGE_UP, 0);
    assert_eq!(e.line_col().0, 101 - 15);
    e.key(HOME, CTRL);
    e.render(&mut px, view::WIDTH).unwrap();
    assert_eq!(e.rows_text().next(), Some("line 0"));
    // The wheel moves the view, not the cursor.
    e.wheel(-1);
    e.render(&mut px, view::WIDTH).unwrap();
    assert_eq!(e.rows_text().next(), Some("line 3"));
    assert_eq!(e.line_col(), (1, 1));
    e.wheel(1);
    e.render(&mut px, view::WIDTH).unwrap();
    assert_eq!(e.rows_text().next(), Some("line 0"));
}

#[test]
fn the_pointer_places_drags_and_selects_words() {
    let mut e = editor(b"hello world\nsecond line\n", Access::ReadWrite);
    let mut px = vec![0u32; view::WIDTH * view::HEIGHT];
    e.render(&mut px, view::WIDTH).unwrap();
    let row_y = |r: i32| view::TEXT_Y + r * ROW_H + 5;
    // Nearest boundary: x 16 + 8*3 + 3 is nearer col 4 than col 5.
    e.pointer(1, view::PHASE_DOWN, view::TEXT_X + 27, row_y(1), 0);
    assert_eq!(e.line_col(), (2, 4));
    // A drag extends from there.
    e.pointer(1, view::PHASE_MOVE, view::TEXT_X + 8 * 6, row_y(1), 10);
    e.pointer(0, view::PHASE_UP, view::TEXT_X + 8 * 6, row_y(1), 20);
    assert_eq!(e.document().selected_text(), "ond");
    // Below the text: the last line.
    e.pointer(1, view::PHASE_DOWN, 600, 340, 2000);
    assert_eq!(e.line_col(), (3, 1));
    // A double click selects the word, a triple the line.
    e.pointer(1, view::PHASE_DOWN, view::TEXT_X + 8 * 8, row_y(0), 4000);
    e.pointer(0, view::PHASE_UP, view::TEXT_X + 8 * 8, row_y(0), 4010);
    e.pointer(1, view::PHASE_DOWN, view::TEXT_X + 8 * 8, row_y(0), 4100);
    assert_eq!(e.document().selected_text(), "world");
    e.pointer(1, view::PHASE_DOWN, view::TEXT_X + 8 * 8, row_y(0), 4200);
    assert_eq!(e.document().selected_text(), "hello world\n");
}

#[test]
fn the_prompt_buttons_take_clicks() {
    let mut e = editor(b"one\n", Access::ReadWrite);
    typed(&mut e, "x");
    e.key(W, CTRL);
    let r = view::button_rect(2);
    assert_eq!(
        e.pointer(1, view::PHASE_DOWN, r.x + 4, r.y + 4, 0),
        Effect::None
    );
    assert!(!e.prompt_shown());
    e.key(W, CTRL);
    let r = view::button_rect(1);
    assert_eq!(
        e.pointer(1, view::PHASE_DOWN, r.x + 4, r.y + 4, 0),
        Effect::Exit
    );
}

#[test]
fn find_selects_the_next_and_previous_match() {
    let mut e = editor(b"one two one two one\n", Access::ReadWrite);
    e.key(F, CTRL);
    typed(&mut e, "two");
    assert_eq!(e.document().selection().start(), 4);
    assert_eq!(e.status().left, "Find: two");
    e.key(ENTER, 0);
    assert_eq!(e.document().selection().start(), 12);
    // Wraps round.
    e.key(ENTER, 0);
    assert_eq!(e.document().selection().start(), 4);
    e.key(ENTER, SHIFT);
    assert_eq!(e.document().selection().start(), 12);
    typed(&mut e, "x");
    assert_eq!(e.message(), Some(Message::NotFound));
    e.key(ESCAPE, 0);
    assert_eq!(e.status().left, "notes.txt");
    // Back to editing: the key types over the match still selected.
    typed(&mut e, "z");
    assert_eq!(e.document().text(), "one two one z one\n");
}

#[test]
fn damage_is_the_bands_that_changed() {
    let mut e = editor(b"one\ntwo\n", Access::ReadWrite);
    let mut px = vec![0u32; view::WIDTH * view::HEIGHT];
    assert_eq!(
        e.render(&mut px, view::WIDTH),
        Some((0, view::HEIGHT as u16))
    );
    assert_eq!(e.render(&mut px, view::WIDTH), None);
    // A key on row 1 damages that row down to the status line (which shows
    // the new column and the unsaved mark).
    e.key(DOWN, 0);
    typed(&mut e, "x");
    let (y, h) = e.render(&mut px, view::WIDTH).unwrap();
    assert_eq!(y as i32, view::TEXT_Y);
    assert_eq!((y + h) as i32, view::STATUS_Y + view::STATUS_H);
    // The caret is drawn where the second column starts, on row 1.
    let caret_x = (view::TEXT_X + 8) as usize;
    let mid = (view::TEXT_Y + ROW_H + ROW_H / 2) as usize;
    assert_eq!(px[mid * view::WIDTH + caret_x], view::CARET);
    // Row 0 lost its caret; nothing else on it changed.
    let row0 = (view::TEXT_Y + ROW_H / 2) as usize;
    assert_eq!(px[row0 * view::WIDTH + view::TEXT_X as usize], view::BG);
    // Showing the prompt redraws the rows under it, and the prompt.
    e.key(W, CTRL);
    let (y, h) = e.render(&mut px, view::WIDTH).unwrap();
    assert!(y as i32 <= view::PROMPT.y && (y + h) as i32 >= view::PROMPT.bottom());
    let (bx, by) = (view::PROMPT.x as usize + 2, view::PROMPT.y as usize + 2);
    assert_eq!(px[by * view::WIDTH + bx], view::PROMPT_BG);
}

#[test]
fn render_honours_the_stride() {
    // The product WM imports a 1280 x 800 buffer; the client is its top left.
    const STRIDE: usize = 1280;
    let mut e = editor(b"abc\n", Access::ReadWrite);
    let mut px = vec![0x0012_3456u32; STRIDE * 800];
    e.render(&mut px, STRIDE).unwrap();
    assert_eq!(px[view::WIDTH], 0x0012_3456, "nothing right of the client");
    assert_eq!(px[view::HEIGHT * STRIDE], 0x0012_3456, "nothing below it");
    assert_eq!(px[(view::TEXT_Y as usize + 1) * STRIDE + 630], view::BG);
    assert!(e.render(&mut [0u32; 10], STRIDE).is_none());
}

#[test]
fn frame_hash_is_fnv1a_over_rgb_rows() {
    // One pixel 0x00010203 and the rest zero, hashed by hand for the first
    // three bytes (FNV-1a 64: xor, then multiply by the prime).
    let mut px = vec![0u32; view::WIDTH * view::HEIGHT];
    px[0] = 0x0001_0203;
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in [1u8, 2, 3] {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    for _ in 0..(view::WIDTH * view::HEIGHT - 1) * 3 {
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    assert_eq!(view::frame_fnv1a64(&px, view::WIDTH), h);
    // The top bytes of a pixel (X) never count.
    px[0] |= 0xFF00_0000;
    assert_eq!(view::frame_fnv1a64(&px, view::WIDTH), h);
}

// --- T0 --------------------------------------------------------------------

#[test]
fn t0_boundaries_are_graphemes_and_tabs_are_four_spaces() {
    let t0 = T0Layer::new().unwrap();
    let mut stops = Vec::new();
    // `a` + U+0301 is one grapheme: one stop after it, never inside.
    t0.boundaries("a\u{301}b", &mut stops);
    let at: Vec<usize> = stops.iter().map(|s| s.0).collect();
    assert_eq!(at, [0, 3, 4]);
    // A tab is four spaces wide.
    t0.boundaries(" ", &mut stops);
    let space = stops[1].1;
    t0.boundaries("\tx", &mut stops);
    assert_eq!(stops[1], (1, 4.0 * space));
    t0.boundaries("a\t", &mut stops);
    let a = {
        let mut s = Vec::new();
        t0.boundaries("a", &mut s);
        s[1].1
    };
    assert_eq!(stops.last().unwrap().1, a + 4.0 * space);
    // Monotonic, and the last stop is the line's end.
    t0.boundaries("Hello,\tworld\t\t!", &mut stops);
    assert!(
        stops
            .windows(2)
            .all(|w| w[0].0 < w[1].0 && w[0].1 <= w[1].1)
    );
    assert_eq!(stops.last().unwrap().0, "Hello,\tworld\t\t!".len());
}

#[test]
fn t0_draws_the_read_only_title_and_the_caret() {
    let mut e = Editor::open("notes.txt", Some(Access::ReadOnly), Ok(b"Hello\n")).unwrap();
    let mut px = vec![0u32; view::WIDTH * view::HEIGHT];
    e.render(&mut px, view::WIDTH).unwrap();
    let ink_in = |px: &[u32], x0: usize, x1: usize, y0: usize, y1: usize, bg: u32| {
        (y0..y1).any(|y| (x0..x1).any(|x| px[y * view::WIDTH + x] != bg))
    };
    // The title band has ink (the name, "read-only"); a long way right of
    // where "notes.txt" ends there is still ink: the "read-only".
    assert!(ink_in(&px, 16, 80, 2, 26, view::BAND_BG));
    assert!(ink_in(&px, 90, 220, 2, 26, view::BAND_BG));
    // The first row has ink; the second (empty) row none.
    let y = view::TEXT_Y as usize;
    assert!(ink_in(&px, 16, 100, y, y + 20, view::BG));
    assert!(!ink_in(&px, 0, view::WIDTH, y + 20, y + 40, view::BG));
    // The caret at the start: a 2 px bar at x 15..17.
    assert_eq!(px[(y + 10) * view::WIDTH + 15], view::CARET);
    assert_eq!(px[(y + 10) * view::WIDTH + 16], view::CARET);
    // Margins are exact background.
    assert_eq!(px[(y + 10) * view::WIDTH + 2], view::BG);
    assert_eq!(px[(y + 10) * view::WIDTH + 637], view::BG);
}

#[test]
fn t0_wraps_at_the_window_width_by_grapheme() {
    let t0 = T0Layer::new().unwrap();
    let para: String = core::iter::repeat_n("word ", 60).collect();
    let mut rows = Vec::new();
    t0.wrap(&para, view::TEXT_W as f32, &mut rows);
    assert!(rows.len() >= 2);
    let mut stops = Vec::new();
    for r in &rows {
        t0.boundaries(para[r.clone()].trim_end(), &mut stops);
        assert!(stops.last().unwrap().1 <= view::TEXT_W as f32);
    }
    // Contiguous and covering.
    assert_eq!(rows[0].start, 0);
    assert!(rows.windows(2).all(|w| w[0].end == w[1].start));
    assert_eq!(rows.last().unwrap().end, para.len());
}

// --- The caret's blink (THINK §4.2) ----------------------------------------

#[test]
fn blink_timing_by_hand() {
    use editor_logic::{BLINK_OFF_MS, BLINK_ON_MS, Blink};
    assert_eq!((BLINK_ON_MS, BLINK_OFF_MS), (530, 530));
    let b = Blink::new(1000, false);
    // (now, visible, next change)
    for (now, on, next) in [
        (1000, true, 1530),
        (1529, true, 1530),
        (1530, false, 2060),
        (2059, false, 2060),
        (2060, true, 2590),
        (1000 + 10 * 1060 + 600, false, 1000 + 11 * 1060),
        // A clock behind the reset shows the caret.
        (900, true, 1530),
    ] {
        assert_eq!(b.visible(now), on, "visible at {now}");
        assert_eq!(b.next_change(now), Some(next), "next at {now}");
    }
    // Input starts the on-phase over.
    let mut b = Blink::new(0, false);
    assert!(!b.visible(700));
    b.reset(700);
    assert!(b.visible(700) && b.visible(1229) && !b.visible(1230));
    // Reduce Motion: steady, and no wake needed.
    let b = Blink::new(0, true);
    assert!((0..5000).step_by(97).all(|t| b.visible(t)));
    assert_eq!(b.next_change(123), None);
}

#[test]
fn the_window_blinks_and_input_shows_the_caret() {
    let mut e = editor(b"one\ntwo\n", Access::ReadWrite);
    let mut px = vec![0u32; view::WIDTH * view::HEIGHT];
    let caret = |px: &[u32]| px[(view::TEXT_Y as usize + 10) * view::WIDTH + 16];
    e.set_time(10_000);
    e.render(&mut px, view::WIDTH).unwrap();
    assert_eq!(caret(&px), view::CARET);
    assert_eq!(e.next_blink_ms(), Some(10_530));
    // Off: only the caret's row is redrawn.
    e.set_time(10_530);
    assert!(!e.caret_visible());
    let band = e.render(&mut px, view::WIDTH).unwrap();
    assert_eq!(band, (view::TEXT_Y as u16, ROW_H as u16));
    assert_eq!(caret(&px), view::BG);
    // Nothing changes until the next phase.
    e.set_time(10_900);
    assert_eq!(e.render(&mut px, view::WIDTH), None);
    // A key shows it at once (and moves it).
    e.key(RIGHT, 0);
    assert!(e.caret_visible());
    e.render(&mut px, view::WIDTH).unwrap();
    assert_eq!(
        px[(view::TEXT_Y as usize + 10) * view::WIDTH + 24],
        view::CARET
    );
    // So does a press, and a wheel notch.
    e.set_time(11_500);
    assert!(!e.caret_visible());
    e.pointer(1, view::PHASE_DOWN, view::TEXT_X, view::TEXT_Y + 5, 11_500);
    assert!(e.caret_visible());
    e.set_time(12_100);
    assert!(!e.caret_visible());
    e.wheel(1);
    assert!(e.caret_visible());
    // Reduce Motion: steady.
    e.set_reduce_motion(true);
    for t in [12_100, 12_700, 13_300] {
        e.set_time(t);
        assert!(e.caret_visible());
    }
    assert_eq!(e.next_blink_ms(), None);
}

// --- The catalog: Spanish, and every row fits where it is drawn -------------

/// `text`'s width in T0, as the window measures its labels.
fn t0_width(t0: &T0Layer, text: &str) -> f32 {
    let mut stops = Vec::new();
    t0.boundaries(text, &mut stops);
    stops.last().map_or(0.0, |s| s.1)
}

#[test]
fn the_spanish_rows_in_place() {
    let es = Lang::Es;
    assert_eq!(
        editor_logic::title(es, "notas.txt", Access::ReadOnly),
        "notas.txt \u{2014} solo lectura"
    );
    let s = editor_logic::status_line(es, "notas.txt", true, 12, 40, Some(Message::Saved));
    assert_eq!(s.left, "notas.txt \u{2022}");
    assert_eq!(s.message, Some("Guardado"));
    assert_eq!(s.right, "Lín 12, Col 40");
    let s = editor_logic::find_status(es, "pal", Some(Message::NotFound));
    assert_eq!(s.left, "Buscar: pal");
    assert_eq!(s.message, Some("No se encontró"));
    assert_eq!(s.right, "Enter: siguiente  Mayús+Enter: anterior");
    assert_eq!(
        editor_logic::prompt_question(es, "notas.txt"),
        "¿Guardar los cambios en notas.txt?"
    );
    assert_eq!(
        Refusal::NoFile.text(es),
        "No hay ningún archivo abierto. Abre un archivo de texto desde Archivos."
    );
    // Every message and refusal has its own row (no two share one).
    let mut rows: Vec<Msg> = Message::ALL.iter().map(|m| m.msg()).collect();
    rows.extend(
        [
            Refusal::NotText,
            Refusal::TooLarge,
            Refusal::Unreadable,
            Refusal::NoFile,
        ]
        .map(Refusal::msg),
    );
    let n = rows.len();
    rows.sort_by_key(|m| *m as usize);
    rows.dedup();
    assert_eq!(rows.len(), n);
}

/// Every row, in both languages, fits where the window draws it: a refusal
/// and the title across the text width; the status line's message between a
/// short name and the widest line and column; the find bar's query field and
/// its hint; the prompt's question (for a short name) inside the box; each
/// button's label inside its button.
#[test]
fn every_row_fits_where_it_is_drawn_in_both_languages() {
    let t0 = T0Layer::new().unwrap();
    let room = view::TEXT_W as f32;
    let mut over = Vec::new();
    let mut check = |what: &str, lang: Lang, w: f32, limit: f32| {
        if w > limit {
            over.push(alloc::format!("{lang:?} {what}: {w:.1} > {limit}"));
        }
    };
    for lang in [Lang::En, Lang::Es] {
        let name = i18n_core::editor::text(lang, Msg::EditorUntitled);
        for r in [
            Refusal::NotText,
            Refusal::TooLarge,
            Refusal::Unreadable,
            Refusal::NoFile,
        ] {
            check(r.reason(), lang, t0_width(&t0, r.text(lang)), room);
        }
        let title = editor_logic::title(lang, name, Access::ReadOnly);
        check("title", lang, t0_width(&t0, &title), room);
        // The status line: the name and its mark, 24 px, the message, a
        // 16 px gap, then the line and column.
        for m in Message::ALL {
            let s = editor_logic::status_line(lang, name, true, 99_999, 9_999, Some(m));
            let w = t0_width(&t0, &s.left)
                + 24.0
                + t0_width(&t0, s.message.unwrap())
                + 16.0
                + t0_width(&t0, &s.right);
            check(&alloc::format!("{m:?}"), lang, w, room);
        }
        // The find bar: a 16-character query and the hint, 16 px apart.
        let s = editor_logic::find_status(lang, "mmmmmmmmmmmmmmmm", None);
        let w = t0_width(&t0, &s.left) + 16.0 + t0_width(&t0, &s.right);
        check("find", lang, w, room);
        let q = editor_logic::prompt_question(lang, name);
        check(
            "question",
            lang,
            t0_width(&t0, &q),
            (view::PROMPT.width - 40) as f32,
        );
        for (label, _) in PROMPT_BUTTONS {
            let text = i18n_core::editor::text(lang, label);
            let limit = (view::button_rect(0).width - 16) as f32;
            check(text, lang, t0_width(&t0, text), limit);
        }
    }
    assert!(
        over.is_empty(),
        "rows wider than their place:\n{}",
        over.join("\n")
    );
}

/// The session's language changes every band whose text it changes, on the
/// next render, and an open prompt redraws.
#[test]
fn a_language_change_redraws_the_text_it_changes() {
    let mut e = Editor::open("notes.txt", Some(Access::ReadOnly), Ok(b"Hello\n")).unwrap();
    let mut px = vec![0u32; view::WIDTH * view::HEIGHT];
    e.render(&mut px, view::WIDTH).unwrap();
    let english = view::frame_fnv1a64(&px, view::WIDTH);
    assert_eq!(e.render(&mut px, view::WIDTH), None, "nothing changed");
    e.set_lang(Lang::Es);
    assert_eq!(e.lang(), Lang::Es);
    assert_eq!(e.status().right, "Lín 1, Col 1");
    let (y, h) = e
        .render(&mut px, view::WIDTH)
        .expect("the title and status redraw");
    assert_eq!(y, 0, "the title band redraws");
    assert_eq!(y + h, view::HEIGHT as u16, "the status line redraws");
    assert_ne!(view::frame_fnv1a64(&px, view::WIDTH), english);
    // The same language again changes nothing.
    e.set_lang(Lang::Es);
    assert_eq!(e.render(&mut px, view::WIDTH), None);
    // Back to English: the same pixels as before.
    e.set_lang(Lang::En);
    e.render(&mut px, view::WIDTH).unwrap();
    assert_eq!(view::frame_fnv1a64(&px, view::WIDTH), english);
}

/// A language change while the close prompt is open redraws the prompt (its
/// rows' signatures don't hold its text).
#[test]
fn a_language_change_redraws_an_open_prompt() {
    let mut e = editor(b"one\n", Access::ReadWrite);
    typed(&mut e, "x");
    assert_eq!(e.key(W, CTRL), Effect::None);
    assert!(e.prompt_shown());
    let mut px = vec![0u32; view::WIDTH * view::HEIGHT];
    e.render(&mut px, view::WIDTH).unwrap();
    let p = view::PROMPT;
    let prompt_px = |px: &[u32]| -> Vec<u32> {
        (p.y..p.bottom())
            .flat_map(|y| (p.x..p.right()).map(move |x| (y, x)))
            .map(|(y, x)| px[y as usize * view::WIDTH + x as usize])
            .collect()
    };
    let english = prompt_px(&px);
    e.set_lang(Lang::Es);
    let (y, h) = e.render(&mut px, view::WIDTH).unwrap();
    assert!(
        y as i32 <= p.y && (y + h) as i32 >= p.bottom(),
        "the prompt is in the damage"
    );
    assert_ne!(prompt_px(&px), english, "the prompt is redrawn in Spanish");
}

// --- E3: cut, copy and paste through the WM clipboard (C1) ----------------
//
// Mutations (each made by hand in `view.rs`, one at a time, then `cargo test
// -p neo-editor`; each fails exactly the KAT named, as run at the commit that
// added this list):
// - E1: `copy` cuts at once instead of waiting for the WM:
//   `a_cut_removes_its_text_only_once_the_wm_has_it`.
// - E2: `clip_set_done` cuts whatever is selected (the `range == sel` guard
//   dropped): `a_cut_removes_its_text_only_once_the_wm_has_it`.
// - E3: a refused set still cuts (`status != 0 && cut.is_none()`): the same.
// - E4: `paste` skips the read-only check:
//   `a_read_only_view_copies_but_neither_cuts_nor_pastes`.
// - E5: `copy` skips the C1 cap check: `the_caps_hold_on_copy_and_on_paste`.
// - E6 (Janus, relay 648): offsets only, the pending cut neither cancelled
//   by input (`self.pending_cut = None;` dropped from `key` and `pointer`)
//   nor checked against its text (`&& self.doc.selected_text() == text`
//   dropped): `a_cut_never_removes_text_it_did_not_copy`.
// - E7: only the input's cancel dropped: the same KAT (the same text typed
//   back and selected again, which the text check can't tell apart).
// - The text check alone dropped fails nothing: once input cancels, no
//   public call changes the selection between Ctrl+X and its answer. It is
//   kept as a backstop for a future caller that does.

/// The clipboard on, "one two" with "two" selected (Shift+Ctrl+Right from
/// after the space).
fn with_two_selected() -> Editor<Fixed> {
    let mut e = editor(b"one two\n", Access::ReadWrite);
    e.set_clipboard(true);
    e.key(RIGHT, CTRL);
    e.key(RIGHT, 0);
    e.key(RIGHT, CTRL | SHIFT);
    assert_eq!(e.document().selected_text(), "two");
    e
}

#[test]
fn with_the_clipboard_off_the_keys_say_not_yet() {
    let mut e = editor(b"one\n", Access::ReadWrite);
    e.key(A, CTRL);
    for k in [X, C, V] {
        assert_eq!(e.key(k, CTRL), Effect::None);
        assert_eq!(e.message(), Some(Message::ClipboardLater));
        assert_eq!(e.document().text(), "one\n");
    }
}

#[test]
fn copy_hands_the_selection_over_and_changes_nothing() {
    let mut e = with_two_selected();
    assert_eq!(e.key(C, CTRL), Effect::ClipSet(String::from("two")));
    e.clip_set_done(0);
    assert_eq!(e.document().text(), "one two\n");
    assert!(!e.document().is_dirty());
    assert_eq!(e.message(), None);
    // Nothing selected: nothing copied.
    let mut e = editor(b"one\n", Access::ReadWrite);
    e.set_clipboard(true);
    assert_eq!(e.key(C, CTRL), Effect::None);
    assert_eq!(e.key(X, CTRL), Effect::None);
}

#[test]
fn a_cut_removes_its_text_only_once_the_wm_has_it() {
    let mut e = with_two_selected();
    assert_eq!(e.key(X, CTRL), Effect::ClipSet(String::from("two")));
    // Not yet removed.
    assert_eq!(e.document().text(), "one two\n");
    e.clip_set_done(0);
    assert_eq!(e.document().text(), "one \n");
    // One undo step brings it back.
    e.key(Z, CTRL);
    assert_eq!(e.document().text(), "one two\n");

    // The WM refuses the set: nothing is removed.
    let mut e = with_two_selected();
    e.key(X, CTRL);
    e.clip_set_done(50);
    assert_eq!(e.document().text(), "one two\n");
    assert_eq!(e.message(), Some(Message::ClipUnavailable));

    // The selection moved before the answer: nothing is removed, neither
    // the text copied nor the new selection ("one", which wasn't copied).
    let mut e = with_two_selected();
    e.key(X, CTRL);
    e.key(HOME, CTRL);
    e.clip_set_done(0);
    assert_eq!(e.document().text(), "one two\n");
    let mut e = with_two_selected();
    e.key(X, CTRL);
    e.key(HOME, CTRL);
    e.key(RIGHT, CTRL | SHIFT);
    assert_eq!(e.document().selected_text(), "one");
    e.clip_set_done(0);
    assert_eq!(e.document().text(), "one two\n");
}

/// Janus, relay 648: the copied text is re-typed over and the same span is
/// selected again before the WM answers. The cut must not remove text that
/// was never copied.
#[test]
fn a_cut_never_removes_text_it_did_not_copy() {
    let mut e = with_two_selected();
    assert_eq!(e.key(X, CTRL), Effect::ClipSet(String::from("two")));
    typed(&mut e, "xyz");
    e.key(LEFT, CTRL);
    e.key(RIGHT, CTRL | SHIFT);
    assert_eq!(e.document().selected_text(), "xyz");
    assert_eq!(e.document().selection().start(), 4);
    e.clip_set_done(0);
    assert_eq!(e.document().text(), "one xyz\n");
    // The same text typed back over it and selected again: the text and
    // the place match, so only the input's cancel stops this one.
    let mut e = with_two_selected();
    e.key(X, CTRL);
    typed(&mut e, "TWO");
    e.key(LEFT, CTRL);
    e.key(RIGHT, CTRL | SHIFT);
    assert_eq!(e.document().selected_text(), "TWO");
    e.clip_set_done(0);
    assert_eq!(e.document().text(), "one TWO\n");
    let mut e = with_two_selected();
    e.key(X, CTRL);
    typed(&mut e, "two");
    e.key(LEFT, CTRL);
    e.key(RIGHT, CTRL | SHIFT);
    assert_eq!(e.document().selected_text(), "two");
    e.clip_set_done(0);
    assert_eq!(e.document().text(), "one two\n");
    // A click between the cut and its answer cancels it too.
    let mut e = with_two_selected();
    e.key(X, CTRL);
    e.pointer(1, view::PHASE_DOWN, 30, 40, 1);
    e.clip_set_done(0);
    assert_eq!(e.document().text(), "one two\n");
}

#[test]
fn paste_replaces_the_selection_as_one_undo_step() {
    let mut e = with_two_selected();
    assert_eq!(e.key(V, CTRL), Effect::ClipGet);
    e.clip_get_done(Ok("caf\u{e9}".as_bytes()));
    assert_eq!(e.document().text(), "one caf\u{e9}\n");
    e.key(Z, CTRL);
    assert_eq!(e.document().text(), "one two\n");
    // CRLF in the clipboard is normalised like any paste.
    let mut e = with_two_selected();
    e.key(V, CTRL);
    e.clip_get_done(Ok(&b"a\r\nb"[..]));
    assert_eq!(e.document().text(), "one a\nb\n");
}

#[test]
fn a_refused_or_odd_paste_changes_nothing_and_says_why() {
    for (got, want) in [
        (Err(54), Message::ClipEmpty),
        (Err(51), Message::ClipTooMuch),
        (Err(50), Message::ClipUnavailable),
        (Err(55), Message::ClipUnavailable),
        (Ok(&b"\xff"[..]), Message::ClipUnavailable),
    ] {
        let mut e = with_two_selected();
        e.key(V, CTRL);
        e.clip_get_done(got);
        assert_eq!(e.document().text(), "one two\n", "{got:?}");
        assert_eq!(e.message(), Some(want), "{got:?}");
    }
}

#[test]
fn a_read_only_view_copies_but_neither_cuts_nor_pastes() {
    let mut e = editor(b"one two\n", Access::ReadOnly);
    e.set_clipboard(true);
    e.key(A, CTRL);
    assert_eq!(e.key(C, CTRL), Effect::ClipSet(String::from("one two\n")));
    e.clip_set_done(0);
    assert_eq!(e.key(X, CTRL), Effect::None);
    assert_eq!(e.message(), Some(Message::ReadOnly));
    assert_eq!(e.key(V, CTRL), Effect::None);
    assert_eq!(e.message(), Some(Message::ReadOnly));
    assert_eq!(e.document().text(), "one two\n");
}

#[test]
fn the_caps_hold_on_copy_and_on_paste() {
    // A selection one byte over C1's cap is refused here, before the WM.
    let big = alloc::vec![b'a'; editor_logic::CLIP_MAX + 1];
    let mut e = editor(&big, Access::ReadWrite);
    e.set_clipboard(true);
    e.key(A, CTRL);
    assert_eq!(e.key(C, CTRL), Effect::None);
    assert_eq!(e.message(), Some(Message::ClipTooMuch));
    // Exactly the cap goes.
    let cap = alloc::vec![b'a'; editor_logic::CLIP_MAX];
    let mut e = editor(&cap, Access::ReadWrite);
    e.set_clipboard(true);
    e.key(A, CTRL);
    assert!(matches!(e.key(C, CTRL), Effect::ClipSet(t) if t.len() == editor_logic::CLIP_MAX));
    // A paste that would take the file past the editor's 4 MiB cap (D7)
    // is refused whole.
    let near = alloc::vec![b'a'; 4 * 1024 * 1024 - 2];
    let mut e = editor(&near, Access::ReadWrite);
    e.set_clipboard(true);
    e.key(V, CTRL);
    e.clip_get_done(Ok(&b"abc"[..]));
    assert_eq!(e.message(), Some(Message::TooLarge));
    assert_eq!(e.document().len(), near.len());
}
