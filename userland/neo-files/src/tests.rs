// SPDX-License-Identifier: MPL-2.0
//! Host KATs for the Files window: the key map in each mode, the pointer's
//! rows, scrolling, the broker's answers, and the paint.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use files_core::fs::{DirEntry, Fs, FsError, Kind, Rights, Stat};
use files_core::{Files, Input, Mode, OpenRequest};
use i18n_core::Lang;
use i18n_core::files::{Msg, text};

use crate::keys::{Action, map_key, row_at, usage};
use crate::paint::{self, HEIGHT, ROW_H, ROWS, ROWS_Y, WIDTH};
use crate::window::{self, FilesWindow, Outcome};

/// A volume in memory: each folder's path to its entries (name to kind and
/// bytes). A handle is the path it was opened at, as F0's bind a path.
type Folder = BTreeMap<String, (Kind, Vec<u8>)>;

#[derive(Default)]
struct Mem {
    dirs: BTreeMap<Vec<String>, Folder>,
}

impl Mem {
    fn with(entries: &[(&str, Kind, &[u8])]) -> Mem {
        let mut m = Mem::default();
        m.dirs.insert(Vec::new(), BTreeMap::new());
        for &(path, kind, bytes) in entries {
            let parts: Vec<String> = path.split('/').map(String::from).collect();
            let (name, parent) = parts.split_last().unwrap();
            m.dirs
                .get_mut(parent)
                .unwrap()
                .insert(name.clone(), (kind, bytes.to_vec()));
            if kind == Kind::Directory {
                m.dirs.insert(parts.clone(), BTreeMap::new());
            }
        }
        m
    }
}

impl Fs for Mem {
    type Dir = Vec<String>;
    type File = Vec<String>;

    fn open_dir(&mut self, path: &[String], _: Rights) -> Result<Self::Dir, FsError> {
        if self.dirs.contains_key(path) {
            Ok(path.to_vec())
        } else {
            Err(FsError::NotFound)
        }
    }

    fn readdir(
        &mut self,
        dir: &Self::Dir,
        cursor: &mut u64,
        out: &mut Vec<DirEntry>,
    ) -> Result<usize, FsError> {
        let entries = self.dirs.get(dir).ok_or(FsError::Stale)?;
        if *cursor != 0 {
            return Ok(0);
        }
        *cursor = 1;
        for (name, (kind, _)) in entries {
            out.push(DirEntry {
                name: name.clone(),
                kind: *kind,
            });
        }
        Ok(entries.len())
    }

    fn stat_at(&mut self, dir: &Self::Dir, name: &str) -> Result<Stat, FsError> {
        let (kind, bytes) = self
            .dirs
            .get(dir)
            .ok_or(FsError::Stale)?
            .get(name)
            .ok_or(FsError::NotFound)?
            .clone();
        let mut child = dir.clone();
        child.push(name.to_string());
        let children = self.dirs.get(&child).map_or(0, |d| d.len());
        Ok(Stat {
            kind,
            empty_directory: kind == Kind::Directory && children == 0,
            size: if kind == Kind::Directory {
                children as u64
            } else {
                bytes.len() as u64
            },
        })
    }

    fn mkdir_at(&mut self, dir: &Self::Dir, name: &str) -> Result<(), FsError> {
        let d = self.dirs.get_mut(dir).ok_or(FsError::Stale)?;
        if d.contains_key(name) {
            return Err(FsError::Exists);
        }
        d.insert(name.to_string(), (Kind::Directory, Vec::new()));
        let mut child = dir.clone();
        child.push(name.to_string());
        self.dirs.insert(child, BTreeMap::new());
        Ok(())
    }

    fn unlink_at(&mut self, dir: &Self::Dir, name: &str) -> Result<(), FsError> {
        self.dirs
            .get_mut(dir)
            .ok_or(FsError::Stale)?
            .remove(name)
            .map(|_| ())
            .ok_or(FsError::NotFound)
    }

    fn rename_at(&mut self, _: &Self::Dir, _: &str, _: &Self::Dir, _: &str) -> Result<(), FsError> {
        Err(FsError::Refused)
    }

    fn open_file(&mut self, path: &[String], _: bool, _: Rights) -> Result<Self::File, FsError> {
        Ok(path.to_vec())
    }

    fn read(&mut self, _: &Self::File, _: &mut [u8]) -> Result<usize, FsError> {
        Ok(0)
    }

    fn replace(&mut self, _: &Self::File, _: &[u8]) -> Result<(), FsError> {
        Ok(())
    }

    fn close_dir(&mut self, _: Self::Dir) {}
    fn close_file(&mut self, _: Self::File) {}
}

fn volume() -> Mem {
    Mem::with(&[
        ("docs", Kind::Directory, b""),
        ("docs/a.txt", Kind::Regular, b"aaa"),
        ("notes.txt", Kind::Regular, b"Hello\r\nworld\r\n"),
        ("blob.bin", Kind::Regular, &[0, 1, 2]),
        ("model.neom", Kind::Model, b"NEOM"),
    ])
}

fn window() -> FilesWindow<Mem> {
    FilesWindow::new(Files::new(volume(), Lang::En))
}

fn names(w: &FilesWindow<Mem>) -> Vec<String> {
    w.files().rows().iter().map(|r| r.name.clone()).collect()
}

#[test]
fn browsing_keys_are_the_hints_keys() {
    let browse = Mode::Browse;
    for (u, input) in [
        (usage::UP, Input::Up),
        (usage::DOWN, Input::Down),
        (usage::HOME, Input::First),
        (usage::END, Input::Last),
        (usage::ENTER, Input::Open),
        (usage::KP_ENTER, Input::Open),
        (usage::BACKSPACE, Input::Parent),
        (usage::N, Input::NewFolder),
        (usage::F2, Input::Rename),
        (usage::DELETE, Input::Delete),
        (usage::C, Input::Copy),
        (usage::V, Input::Paste),
        (usage::F5, Input::Refresh),
    ] {
        assert_eq!(map_key(&browse, u, 0), Action::Input(input), "usage {u:#x}");
    }
    // A letter that isn't a hint does nothing; Ctrl+W closes; Ctrl with
    // anything else does nothing (Ctrl+C is not a copy).
    assert_eq!(map_key(&browse, 0x04, 0), Action::Nothing);
    assert_eq!(map_key(&browse, usage::W, 0x01), Action::Close);
    assert_eq!(map_key(&browse, usage::W, 0x10), Action::Close);
    assert_eq!(map_key(&browse, usage::C, 0x01), Action::Nothing);
    assert_eq!(map_key(&browse, usage::ESCAPE, 0), Action::Nothing);
}

#[test]
fn the_rename_field_types_and_the_confirmation_takes_only_enter() {
    let naming = Mode::Naming {
        from: String::from("docs"),
        text: String::new(),
    };
    assert_eq!(map_key(&naming, 0x04, 0), Action::Input(Input::Char('a')));
    assert_eq!(
        map_key(&naming, 0x04, 0x02),
        Action::Input(Input::Char('A'))
    );
    assert_eq!(map_key(&naming, 0x2c, 0), Action::Input(Input::Char(' ')));
    // N types an n here; it doesn't make a folder.
    assert_eq!(
        map_key(&naming, usage::N, 0),
        Action::Input(Input::Char('n'))
    );
    assert_eq!(
        map_key(&naming, usage::BACKSPACE, 0),
        Action::Input(Input::Erase)
    );
    assert_eq!(
        map_key(&naming, usage::ENTER, 0),
        Action::Input(Input::Confirm)
    );
    assert_eq!(
        map_key(&naming, usage::ESCAPE, 0),
        Action::Input(Input::Cancel)
    );
    assert_eq!(map_key(&naming, usage::F2, 0), Action::Nothing);
    assert_eq!(map_key(&naming, usage::W, 0x01), Action::Close);

    let confirm = Mode::ConfirmDelete {
        name: String::from("docs"),
        kind: Kind::Directory,
    };
    assert_eq!(
        map_key(&confirm, usage::ENTER, 0),
        Action::Input(Input::Confirm)
    );
    for u in [usage::ESCAPE, usage::N, usage::DELETE, 0x04, usage::DOWN] {
        assert_eq!(map_key(&confirm, u, 0), Action::Input(Input::Cancel));
    }
}

#[test]
fn the_window_lists_folders_first_and_opens_a_text_file_with_the_editor() {
    let mut w = window();
    assert_eq!(names(&w), ["docs", "blob.bin", "model.neom", "notes.txt"]);
    assert_eq!(w.files().selected(), Some(0));
    // Down to notes.txt, Enter: the request for the editor.
    for _ in 0..3 {
        assert_eq!(w.key(usage::DOWN, 0), Outcome::None);
    }
    match w.key(usage::ENTER, 0) {
        Outcome::Open(OpenRequest {
            path,
            module_id,
            rights,
        }) => {
            assert_eq!(path, ["notes.txt"]);
            assert_eq!(module_id, 7);
            assert_eq!(rights, Rights(0b11));
        }
        other => panic!("{other:?}"),
    }
    // A binary file opens with nothing, in files-core's words.
    w.key(usage::HOME, 0);
    w.key(usage::DOWN, 0);
    assert_eq!(w.key(usage::ENTER, 0), Outcome::None);
    assert_eq!(
        w.view().message.as_deref(),
        Some(text(Lang::En, Msg::FilesNoApp))
    );
    // Enter on the folder opens it in place; Backspace goes back up.
    w.key(usage::HOME, 0);
    w.key(usage::ENTER, 0);
    assert_eq!(w.files().path(), ["docs"]);
    assert_eq!(names(&w), ["a.txt"]);
    w.key(usage::BACKSPACE, 0);
    assert_eq!(w.files().path(), [] as [&str; 0]);
}

#[test]
fn a_click_selects_a_row_and_a_second_click_opens_it() {
    let mut w = window();
    let row_y = |i: usize| ROWS_Y + i as i32 * ROW_H + ROW_H / 2;
    // A press on the fourth row selects notes.txt.
    assert_eq!(w.pointer(1, 40, row_y(3), 1_000), Outcome::None);
    assert_eq!(w.files().selected(), Some(3));
    // A release, or a move, does nothing.
    assert_eq!(w.pointer(3, 40, row_y(0), 1_050), Outcome::None);
    assert_eq!(w.pointer(2, 40, row_y(0), 1_060), Outcome::None);
    assert_eq!(w.files().selected(), Some(3));
    // The second press on it, in time and in place: opened.
    assert!(matches!(
        w.pointer(1, 41, row_y(3), 1_200),
        Outcome::Open(_)
    ));
    // A press below the last row, or above the rows, selects nothing.
    w.key(usage::HOME, 0);
    assert_eq!(w.pointer(1, 40, row_y(5), 5_000), Outcome::None);
    assert_eq!(w.pointer(1, 40, ROWS_Y - 1, 6_000), Outcome::None);
    assert_eq!(w.files().selected(), Some(0));
    // Two presses on different rows are two selections, not an open.
    assert_eq!(w.pointer(1, 40, row_y(1), 7_000), Outcome::None);
    assert_eq!(w.pointer(1, 40, row_y(2), 7_100), Outcome::None);
    assert_eq!(w.files().selected(), Some(2));
}

#[test]
fn the_hit_test_is_the_painted_rows() {
    assert_eq!(row_at(ROWS_Y, 0, 64), Some(0));
    assert_eq!(row_at(ROWS_Y + ROW_H - 1, 0, 64), Some(0));
    assert_eq!(row_at(ROWS_Y + ROW_H, 0, 64), Some(1));
    assert_eq!(
        row_at(ROWS_Y + ROWS as i32 * ROW_H - 1, 0, 64),
        Some(ROWS - 1)
    );
    assert_eq!(row_at(ROWS_Y + ROWS as i32 * ROW_H, 0, 64), None);
    assert_eq!(row_at(ROWS_Y - 1, 0, 64), None);
    assert_eq!(row_at(ROWS_Y, 5, 64), Some(5));
    assert_eq!(row_at(ROWS_Y + ROW_H, 0, 1), None);
}

#[test]
fn the_window_scrolls_to_keep_the_selection_shown() {
    let names: Vec<String> = (0..30).map(|i| alloc::format!("f{i:02}.txt")).collect();
    let entries: Vec<(&str, Kind, &[u8])> = names
        .iter()
        .map(|n| (n.as_str(), Kind::Regular, &b"x"[..]))
        .collect();
    let mut w = FilesWindow::new(Files::new(Mem::with(&entries), Lang::En));
    assert_eq!(w.top(), 0);
    for _ in 0..ROWS {
        w.key(usage::DOWN, 0);
    }
    assert_eq!(w.files().selected(), Some(ROWS));
    assert_eq!(w.top(), 1);
    w.key(usage::END, 0);
    assert_eq!(w.top(), 30 - ROWS);
    w.key(usage::HOME, 0);
    assert_eq!(w.top(), 0);
    // The wheel moves the selection, one row a notch.
    w.wheel(-3);
    assert_eq!(w.files().selected(), Some(3));
    w.wheel(2);
    assert_eq!(w.files().selected(), Some(1));
}

#[test]
fn each_broker_answer_has_its_message_and_the_next_input_clears_it() {
    for (status, msg) in [
        (window::STATUS_MODULE, Some(Msg::FilesOpenNotAnApp)),
        (window::STATUS_CAP_REQUIRED, Some(Msg::FilesOpenNotAnApp)),
        (window::STATUS_RIGHTS, Some(Msg::FilesOpenRights)),
        (window::STATUS_HANDLE, Some(Msg::FilesOpenHandle)),
        (window::STATUS_RUNNING, Some(Msg::FilesOpenRunning)),
        (window::STATUS_LAUNCH, Some(Msg::FilesOpenLaunch)),
        (999, Some(Msg::FilesOpenHandle)),
        (window::STATUS_OPENED, None),
    ] {
        assert_eq!(window::answer_msg(status), msg, "status {status}");
        let mut w = window();
        w.answered(status);
        assert_eq!(
            w.view().message.as_deref(),
            msg.map(|m| text(Lang::En, m)),
            "status {status}"
        );
        w.key(usage::DOWN, 0);
        assert_eq!(w.view().message, None);
    }
    // Spanish, from the same catalog.
    let mut w = FilesWindow::new(Files::new(volume(), Lang::Es));
    w.answered(window::STATUS_RIGHTS);
    assert_eq!(
        w.view().message.as_deref(),
        Some(text(Lang::Es, Msg::FilesOpenRights))
    );
    // The open's own failure: files-core's message, and a fresh listing.
    let mut w = window();
    w.open_failed(FsError::NotFound);
    assert_eq!(
        w.view().message.as_deref(),
        Some(text(Lang::En, Msg::FilesErrNotFound))
    );
}

#[test]
fn the_paint_draws_the_selection_and_is_deterministic() {
    let mut layer = neo_editor::layer::T0Layer::new().unwrap();
    let mut w = window();
    let mut a = vec![0u32; WIDTH * HEIGHT];
    paint::paint(&mut layer, &w.view(), w.top(), &mut a, WIDTH).unwrap();
    let mut b = vec![0u32; WIDTH * HEIGHT];
    paint::paint(&mut layer, &w.view(), w.top(), &mut b, WIDTH).unwrap();
    assert_eq!(a, b);
    // The first row is selected: its band's left edge is the selection
    // colour; the second's is the background.
    let at = |p: &[u32], x: i32, y: i32| p[y as usize * WIDTH + x as usize];
    assert_eq!(at(&a, 2, ROWS_Y + 2), neo_editor::view::SELECTION);
    assert_eq!(at(&a, 2, ROWS_Y + ROW_H + 2), neo_editor::view::BG);
    // Some text was drawn in the first row's name column.
    let inked = (ROWS_Y..ROWS_Y + ROW_H).any(|y| {
        (16..120).any(|x| {
            let p = at(&a, x, y);
            p != neo_editor::view::SELECTION
        })
    });
    assert!(inked);
    // Moving the selection changes the frame.
    w.key(usage::DOWN, 0);
    paint::paint(&mut layer, &w.view(), w.top(), &mut b, WIDTH).unwrap();
    assert_ne!(a, b);
    assert_eq!(at(&b, 2, ROWS_Y + ROW_H + 2), neo_editor::view::SELECTION);
    // A stride wider than the window (the resize WM's buffer) draws the
    // same window; a buffer too small is refused.
    let mut wide = vec![0u32; 1280 * HEIGHT];
    paint::paint(&mut layer, &w.view(), w.top(), &mut wide, 1280).unwrap();
    for y in 0..HEIGHT {
        assert_eq!(
            &wide[y * 1280..y * 1280 + WIDTH],
            &b[y * WIDTH..(y + 1) * WIDTH]
        );
    }
    let mut small = vec![0u32; WIDTH * (HEIGHT - 1)];
    assert!(paint::paint(&mut layer, &w.view(), 0, &mut small, WIDTH).is_none());
}

#[test]
fn the_rows_text_marks_the_selection() {
    let mut w = window();
    w.key(usage::DOWN, 0);
    let rows = paint::rows_text(&w.view(), w.top());
    assert_eq!(
        rows,
        [
            "|docs/|Folder|1 item|",
            ">|blob.bin|File|3 B|",
            "|model.neom|Model|4 B|",
            "|notes.txt|File|14 B|",
        ]
    );
}

/// Relay 462 item 3: two frames checked against a layout worked out by hand
/// (the numbers below are written out, not read from `paint`'s constants):
/// a 30-file folder scrolled to its end, and an empty folder. A painter that
/// ignored `top`, drew a thirteenth row, or left out the empty footer fails.
#[test]
fn the_paint_matches_a_hand_worked_layout() {
    use neo_editor::view::{BAND_BG, BG, RULE, SELECTION};
    let mut layer = neo_editor::layer::T0Layer::new().unwrap();
    let at = |p: &[u32], x: usize, y: usize| p[y * 640 + x];
    let inked =
        |p: &[u32], xs: core::ops::Range<usize>, ys: core::ops::Range<usize>, under: u32| {
            ys.clone().any(|y| xs.clone().any(|x| at(p, x, y) != under))
        };
    let blank = |p: &[u32], xs: core::ops::Range<usize>, ys: core::ops::Range<usize>, want: u32| {
        ys.clone().all(|y| xs.clone().all(|x| at(p, x, y) == want))
    };

    // 30 files, End: rows 18..=29 shown, the last (29) selected. Row k of
    // the window is y 36 + 20k .. 56 + 20k, so 29 is window row 11: y 256..276.
    let names: Vec<String> = (0..30).map(|i| alloc::format!("f{i:02}.txt")).collect();
    let entries: Vec<(&str, Kind, &[u8])> = names
        .iter()
        .map(|n| (n.as_str(), Kind::Regular, &b"x"[..]))
        .collect();
    let mut w = FilesWindow::new(Files::new(Mem::with(&entries), Lang::En));
    w.key(usage::END, 0);
    assert_eq!(w.top(), 18);
    let mut p = vec![0u32; 640 * 400];
    paint::paint(&mut layer, &w.view(), w.top(), &mut p, 640).unwrap();
    // The title band and its rule, the hints band and its rule.
    assert_eq!(at(&p, 636, 2), BAND_BG);
    assert!(blank(&p, 0..640, 27..28, RULE));
    assert!(blank(&p, 0..640, 350..351, RULE));
    assert_eq!(at(&p, 636, 399), BAND_BG);
    // The selection band: exactly y 256..276, the full width.
    for y in 256..276 {
        for x in [0, 2, 390, 397, 630, 639] {
            assert_eq!(at(&p, x, y), SELECTION, "({x}, {y})");
        }
    }
    for x in [0, 2, 390, 639] {
        assert_eq!(at(&p, x, 255), BG, "above the selection at x {x}");
        assert_eq!(at(&p, x, 276), BG, "below the selection at x {x}");
    }
    // No other row is selected: the gap between the name and kind columns
    // (x 386..398) is the background on every other row.
    assert!(blank(&p, 386..398, 36..256, BG));
    // The first shown row (f18.txt, y 36..56) and the last have a name
    // (x 16..120), a kind (x 400..440) and a size ending by x 624.
    for (y, under) in [(36usize, BG), (256, SELECTION)] {
        assert!(inked(&p, 16..120, y..y + 20, under), "name at y {y}");
        assert!(inked(&p, 400..440, y..y + 20, under), "kind at y {y}");
        assert!(inked(&p, 590..624, y..y + 20, under), "size at y {y}");
        assert!(
            blank(&p, 625..640, y..y + 20, under),
            "past the size at y {y}"
        );
    }
    // Twelve rows only, and no footer for a folder that isn't empty or full:
    // y 276..350 is the background (the message line is empty too).
    assert!(blank(&p, 0..640, 276..350, BG));

    // An empty folder: no selection anywhere, no rows, and the footer's
    // text at y 282..302 from x 16.
    let mut w = FilesWindow::new(Files::new(
        Mem::with(&[("e", Kind::Directory, &b""[..])]),
        Lang::En,
    ));
    w.key(usage::ENTER, 0);
    assert_eq!(w.view().rows.len(), 0);
    assert!(w.view().footer.is_some());
    paint::paint(&mut layer, &w.view(), w.top(), &mut p, 640).unwrap();
    assert!(p.iter().all(|&px| px != SELECTION));
    assert!(blank(&p, 0..640, 36..282, BG));
    assert!(inked(&p, 16..300, 282..302, BG));
    assert!(blank(&p, 0..640, 302..350, BG));
}

/// Relay 495: a name with U+2028 (or U+2029, or any byte past printable
/// ASCII) is escaped in every view log line that can hold it: a listed row,
/// the rename field and the delete dialog. Each line is one line of
/// printable ASCII, so a name can't forge another.
#[test]
fn the_view_log_escapes_every_name() {
    use crate::log::view_lines;
    let forged = "a\u{2028}FILES message=|x|";
    let entries = [
        (forged, Kind::Regular, &b"x"[..]),
        ("b\u{2029}.txt", Kind::Regular, b"y"),
    ];
    let mut w = FilesWindow::new(Files::new(Mem::with(&entries), Lang::En));
    let check = |lines: &[Vec<u8>]| {
        for l in lines {
            assert!(
                l.iter().all(|b| (0x20..0x7f).contains(b)),
                "{:?}",
                String::from_utf8_lossy(l)
            );
        }
    };
    let lines = view_lines(&w.view(), w.top());
    check(&lines);
    let text: Vec<String> = lines
        .iter()
        .map(|l| String::from_utf8(l.clone()).unwrap())
        .collect();
    // U+2028 is E2 80 A8; U+2029 is E2 80 A9.
    assert!(
        text.iter()
            .any(|l| l.contains("a\\xe2\\x80\\xa8FILES message=|x|")),
        "{text:?}"
    );
    assert!(
        text.iter().any(|l| l.contains("b\\xe2\\x80\\xa9.txt")),
        "{text:?}"
    );
    // No line is the forged message line.
    assert!(!text.iter().any(|l| l.starts_with("FILES message=|x|")));
    // The rename field holds the name.
    let _ = w.key(usage::F2, 0);
    check(&view_lines(&w.view(), w.top()));
    let _ = w.key(usage::ESCAPE, 0);
    // The delete dialog names it.
    let _ = w.key(usage::DELETE, 0);
    let lines = view_lines(&w.view(), w.top());
    check(&lines);
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with(b"FILES dialog=delete name=|"))
    );
}
