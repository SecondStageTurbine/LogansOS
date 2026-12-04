// SPDX-License-Identifier: MPL-2.0
//! The `APK1` byte oracle and the picker's meaning. The three records below
//! are hand-laid, independent of [`Outcome::encode`]: each field written from
//! the THINK's §A0.1 table by a separate script (Python `struct`, field by
//! field), not by this crate.

extern crate std;

use super::*;
use alloc::vec;

/// Picked `/neofs/b.txt` to read, this request only.
const PICKED_ONCE: [u8; 24] = [
    0x41, 0x50, 0x4b, 0x31, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x0c, 0x00, 0x2f, 0x6e, 0x65, 0x6f,
    0x66, 0x73, 0x2f, 0x62, 0x2e, 0x74, 0x78, 0x74,
];
/// Picked the folder `/neofs/docs/` to look in, whenever Arthur needs it.
const PICKED_FOLDER_STANDING: [u8; 24] = [
    0x41, 0x50, 0x4b, 0x31, 0x01, 0x00, 0x02, 0x00, 0x01, 0x00, 0x0c, 0x00, 0x2f, 0x6e, 0x65, 0x6f,
    0x66, 0x73, 0x2f, 0x64, 0x6f, 0x63, 0x73, 0x2f,
];
/// Cancelled, read.
const CANCELLED: [u8; 12] = [
    0x41, 0x50, 0x4b, 0x31, 0x01, 0x00, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00,
];

fn picked(path: &str, standing: bool) -> Outcome {
    Outcome::Picked {
        path: String::from(path),
        standing,
    }
}

#[test]
fn encode_matches_the_hand_laid_bytes() {
    let mut out = Vec::new();
    picked("/neofs/b.txt", false).encode(Mode::Open, &mut out);
    assert_eq!(out, PICKED_ONCE);
    picked("/neofs/docs/", true).encode(Mode::Folder, &mut out);
    assert_eq!(out, PICKED_FOLDER_STANDING);
    Outcome::Cancelled.encode(Mode::Open, &mut out);
    assert_eq!(out, CANCELLED);
}

#[test]
fn decode_reads_the_hand_laid_bytes() {
    assert_eq!(
        decode(&PICKED_ONCE),
        Ok((Mode::Open, picked("/neofs/b.txt", false)))
    );
    assert_eq!(
        decode(&PICKED_FOLDER_STANDING),
        Ok((Mode::Folder, picked("/neofs/docs/", true)))
    );
    assert_eq!(decode(&CANCELLED), Ok((Mode::Open, Outcome::Cancelled)));
}

#[test]
fn decode_rejects_malformed_records() {
    let bad = |at: usize, value: u8| {
        let mut b = PICKED_ONCE.to_vec();
        b[at] = value;
        decode(&b)
    };
    assert_eq!(decode(&PICKED_ONCE[..11]), Err(DecodeError::Short));
    assert_eq!(bad(0, b'X'), Err(DecodeError::Magic));
    assert_eq!(bad(4, 2), Err(DecodeError::Version));
    assert_eq!(bad(6, 9), Err(DecodeError::Mode));
    assert_eq!(bad(7, 2), Err(DecodeError::Outcome));
    assert_eq!(bad(8, 2), Err(DecodeError::Standing));
    assert_eq!(bad(9, 1), Err(DecodeError::Reserved));
    assert_eq!(bad(10, 13), Err(DecodeError::Length));
    assert_eq!(decode(&PICKED_ONCE[..23]), Err(DecodeError::Length));
    assert_eq!(bad(15, 0x0a), Err(DecodeError::Path));
    // A cancel carries no path and no standing.
    let mut c = CANCELLED.to_vec();
    c[8] = 1;
    assert_eq!(decode(&c), Err(DecodeError::Outcome));
}

fn listing() -> Vec<(&'static [u8], Kind)> {
    vec![
        (&b"notes.txt"[..], Kind::File),
        (b"a.txt", Kind::File),
        (b".system", Kind::Folder),
        (b".arthur", Kind::Folder),
        (b".hidden.txt", Kind::File),
        (b"docs", Kind::Folder),
        (b"model.neom", Kind::Other),
        (b"b.txt", Kind::File),
        (b"bad\"name", Kind::File),
    ]
}

#[test]
fn a_pick_is_the_picked_entry_not_the_suggestion() {
    // Arthur suggests a.txt; the owner moves down once and picks b.txt.
    let mut p = Picker::new(Mode::Open, "/neofs/", "a.txt", listing());
    assert_eq!(p.selected_path().as_deref(), Some("/neofs/a.txt"));
    assert_eq!(p.input(Input::Down), None);
    assert_eq!(p.input(Input::Pick), Some(picked("/neofs/b.txt", false)));
}

#[test]
fn hidden_and_unusable_entries_are_never_shown() {
    let p = Picker::new(Mode::Open, "/neofs/", "", listing());
    let rows = p.rows(10);
    let joined = rows.join("\n");
    for absent in [".system", ".arthur", ".hidden", "docs", "model.neom", "bad"] {
        assert!(!joined.contains(absent), "{absent} shown: {joined}");
    }
    assert_eq!(&rows[2..5], ["> a.txt", "  b.txt", "  notes.txt"]);
    // A folder picker shows folders only, with their trailing `/`.
    let mut f = Picker::new(Mode::Folder, "/neofs/", "docs", listing());
    assert_eq!(f.rows(10)[2], "> docs/");
    assert_eq!(f.input(Input::Pick), Some(picked("/neofs/docs/", false)));
}

#[test]
fn standing_is_off_unless_the_owner_turns_it_on() {
    let mut p = Picker::new(Mode::Open, "/neofs/", "notes.txt", listing());
    assert!(!p.standing());
    assert!(p.rows(5).iter().any(|r| r.starts_with("[ ] Let Arthur")));
    p.input(Input::ToggleStanding);
    assert!(p.rows(5).iter().any(|r| r.starts_with("[x] Let Arthur")));
    assert_eq!(p.input(Input::Pick), Some(picked("/neofs/notes.txt", true)));
    // Toggled twice: off again.
    let mut q = Picker::new(Mode::Open, "/neofs/", "notes.txt", listing());
    q.input(Input::ToggleStanding);
    q.input(Input::ToggleStanding);
    assert_eq!(
        q.input(Input::Pick),
        Some(picked("/neofs/notes.txt", false))
    );
}

#[test]
fn cancel_ends_it_and_an_empty_picker_only_cancels() {
    let mut p = Picker::new(Mode::Open, "/neofs/", "a.txt", listing());
    assert_eq!(p.input(Input::Cancel), Some(Outcome::Cancelled));
    let mut empty = Picker::new(Mode::Edit, "/neofs/docs/", "x.txt", Vec::new());
    assert_eq!(empty.input(Input::Pick), None);
    assert!(empty.rows(5).iter().any(|r| r.contains("nothing here")));
    assert_eq!(empty.input(Input::Cancel), Some(Outcome::Cancelled));
}

#[test]
fn selection_stays_in_bounds() {
    let mut p = Picker::new(Mode::Open, "/neofs/", "a.txt", listing());
    p.input(Input::Up);
    assert_eq!(p.selected_path().as_deref(), Some("/neofs/a.txt"));
    for _ in 0..10 {
        p.input(Input::Down);
    }
    assert_eq!(p.selected_path().as_deref(), Some("/neofs/notes.txt"));
    // A window of 2 keeps the selection visible.
    let rows = p.rows(2);
    assert!(rows.iter().any(|r| r == "> notes.txt"));
}

#[test]
fn the_words_come_from_the_mode() {
    for (mode, title) in [
        (Mode::Open, "Choose a file for Arthur to read"),
        (Mode::Folder, "Choose a folder for Arthur to look in"),
        (Mode::Edit, "Choose a file for Arthur to read and change"),
    ] {
        assert_eq!(
            Picker::new(mode, "/neofs/", "", listing()).rows(3)[0],
            title
        );
        assert_eq!(Mode::from_action(mode as u16), Some(mode));
    }
    assert_eq!(Mode::from_action(0), None);
    assert_eq!(Mode::from_action(4), None);
}

#[test]
fn suggestions_split_into_folder_and_name() {
    assert_eq!(
        split_suggestion("/neofs/a/b.txt"),
        Some(("/neofs/a/", "b.txt"))
    );
    assert_eq!(split_suggestion("/neofs/docs/"), Some(("/neofs/", "docs")));
    assert_eq!(split_suggestion("/neofs/x"), Some(("/neofs/", "x")));
    assert_eq!(split_suggestion("/etc/x"), None);
    assert_eq!(split_suggestion("relative"), None);
}

/// `AUN1`, hand-laid by a separate script (Python `struct`): the WM's copy
/// of `/neofs/notes.txt` holding "buy milk", not yet undone.
const UNDO_NOTES: [u8; 40] = [
    0x41, 0x55, 0x4e, 0x31, 0x01, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00,
    0x2f, 0x6e, 0x65, 0x6f, 0x66, 0x73, 0x2f, 0x6e, 0x6f, 0x74, 0x65, 0x73, 0x2e, 0x74, 0x78, 0x74,
    0x62, 0x75, 0x79, 0x20, 0x6d, 0x69, 0x6c, 0x6b,
];

#[test]
fn undo_record_matches_the_hand_laid_bytes() {
    let record = undo::Record {
        used: false,
        path: String::from("/neofs/notes.txt"),
        data: b"buy milk".to_vec(),
    };
    assert_eq!(record.encode().as_deref(), Some(&UNDO_NOTES[..]));
    assert_eq!(undo::decode(&UNDO_NOTES), Ok(record.clone()));
    // Marked used: only byte 6 changes.
    let used = undo::Record {
        used: true,
        ..record
    };
    let mut expected = UNDO_NOTES;
    expected[6] = 1;
    assert_eq!(used.encode().as_deref(), Some(&expected[..]));
    // An empty file is a valid copy.
    let empty = undo::Record {
        used: false,
        path: String::from("/neofs/a"),
        data: Vec::new(),
    };
    assert_eq!(undo::decode(&empty.encode().unwrap()), Ok(empty));
}

#[test]
fn undo_record_rejects_malformed_bytes() {
    use undo::DecodeError::*;
    let bad = |at: usize, value: u8| {
        let mut b = UNDO_NOTES;
        b[at] = value;
        undo::decode(&b)
    };
    assert_eq!(undo::decode(&UNDO_NOTES[..15]), Err(Short));
    assert_eq!(bad(0, b'X'), Err(Magic));
    assert_eq!(bad(4, 2), Err(Version));
    assert_eq!(bad(6, 2), Err(Used));
    assert_eq!(bad(7, 1), Err(Reserved));
    assert_eq!(bad(11, 1), Err(Reserved));
    assert_eq!(bad(8, 0), Err(Length));
    assert_eq!(bad(12, 9), Err(Length));
    assert_eq!(undo::decode(&UNDO_NOTES[..39]), Err(Length));
    assert_eq!(bad(16, 0x0a), Err(Path));
    // Over the cap: refused both ways.
    let big = undo::Record {
        used: false,
        path: String::from("/neofs/big"),
        data: vec![0; undo::DATA_MAX + 1],
    };
    assert_eq!(big.encode(), None);
}

#[test]
fn view_is_the_picker_as_the_owner_sees_it() {
    let mut p = Picker::new(Mode::Open, "/neofs/", "b.txt", listing());
    let v = p.view();
    assert_eq!(v.title, "Choose a file for Arthur to read");
    assert_eq!(v.dir, "/neofs/");
    let names: Vec<&str> = v.entries.iter().map(|e| e.name).collect();
    // Hidden, unusable and malformed names are absent here too.
    assert_eq!(names, ["a.txt", "b.txt", "notes.txt"]);
    assert!(v.entries.iter().all(|e| !e.folder));
    assert_eq!((v.selected, v.suggested, v.standing), (1, Some(1), false));
    // Moving and flipping show in the view; the suggestion stays where it was.
    p.input(Input::Down);
    p.input(Input::ToggleStanding);
    let v = p.view();
    assert_eq!((v.selected, v.suggested, v.standing), (2, Some(1), true));
    // Reading the view changes nothing: the pick is still the selected row.
    assert_eq!(p.input(Input::Pick), Some(picked("/neofs/notes.txt", true)));
}

#[test]
fn view_without_a_listed_suggestion() {
    // A suggestion that isn't listed (hidden, or absent) pre-selects nothing.
    for preselect in ["missing.txt", ".hidden.txt", ""] {
        let p = Picker::new(Mode::Open, "/neofs/", preselect, listing());
        let v = p.view();
        assert_eq!((v.selected, v.suggested), (0, None), "{preselect:?}");
    }
    let f = Picker::new(Mode::Folder, "/neofs/", "docs", listing());
    let v = f.view();
    assert_eq!(v.title, "Choose a folder for Arthur to look in");
    assert_eq!(
        v.entries,
        [EntryView {
            name: "docs",
            folder: true
        }]
    );
    assert_eq!(v.suggested, Some(0));
    let empty = Picker::new(Mode::Edit, "/neofs/x/", "y", Vec::new());
    assert!(empty.view().entries.is_empty());
}
