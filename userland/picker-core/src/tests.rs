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
    picked("/neofs/b.txt", false)
        .encode(Mode::Open, &mut out)
        .unwrap();
    assert_eq!(out, PICKED_ONCE);
    picked("/neofs/docs/", true)
        .encode(Mode::Folder, &mut out)
        .unwrap();
    assert_eq!(out, PICKED_FOLDER_STANDING);
    Outcome::Cancelled.encode(Mode::Open, &mut out).unwrap();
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
        state: undo::State::Armed,
        path: String::from("/neofs/notes.txt"),
        data: b"buy milk".to_vec(),
    };
    assert_eq!(record.encode().as_deref(), Some(&UNDO_NOTES[..]));
    assert_eq!(undo::decode(&UNDO_NOTES), Ok(record.clone()));
    // Marked used, or pending: only byte 6 changes.
    for (state, byte) in [(undo::State::Used, 1u8), (undo::State::Pending, 2)] {
        let r = undo::Record {
            state,
            ..record.clone()
        };
        let mut expected = UNDO_NOTES;
        expected[6] = byte;
        assert_eq!(r.encode().as_deref(), Some(&expected[..]));
        assert_eq!(undo::decode(&expected), Ok(r));
    }
    // An empty file is a valid copy.
    let empty = undo::Record {
        state: undo::State::Armed,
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
    assert_eq!(bad(6, 3), Err(State));
    assert_eq!(bad(7, 1), Err(Reserved));
    assert_eq!(bad(11, 1), Err(Reserved));
    assert_eq!(bad(8, 0), Err(Length));
    assert_eq!(bad(12, 9), Err(Length));
    assert_eq!(undo::decode(&UNDO_NOTES[..39]), Err(Length));
    assert_eq!(bad(16, 0x0a), Err(Path));
    // Over the cap: refused both ways.
    let big = undo::Record {
        state: undo::State::Armed,
        path: String::from("/neofs/big"),
        data: vec![0; undo::DATA_MAX + 1],
    };
    assert_eq!(big.encode(), None);
}

/// #138 review (Dexter F2): APK1's decoder took a `..` path. Hand-laid by a
/// separate script: picked, open, path length 2, path `..`.
const PICKED_DOTDOT: [u8; 14] = [
    0x41, 0x50, 0x4b, 0x31, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x02, 0x00, 0x2e, 0x2e,
];
/// And a hidden folder (Dexter F1, Chad 3): `/neofs/.arthur/memory/fact.mem`.
const PICKED_HIDDEN: [u8; 42] = [
    0x41, 0x50, 0x4b, 0x31, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x1e, 0x00, 0x2f, 0x6e, 0x65, 0x6f,
    0x66, 0x73, 0x2f, 0x2e, 0x61, 0x72, 0x74, 0x68, 0x75, 0x72, 0x2f, 0x6d, 0x65, 0x6d, 0x6f, 0x72,
    0x79, 0x2f, 0x66, 0x61, 0x63, 0x74, 0x2e, 0x6d, 0x65, 0x6d,
];

#[test]
fn apk1_refuses_paths_the_wm_would_never_lend() {
    assert_eq!(decode(&PICKED_DOTDOT), Err(DecodeError::Path));
    assert_eq!(decode(&PICKED_HIDDEN), Err(DecodeError::Path));
    for path in [
        "..",
        "../x",
        "relative.txt",
        "/etc/passwd",
        "/neofs/../.system/x",
        "/neofs/a/../b",
        "/neofs/./a",
        "/neofs/.system/arthur-grants.json",
        "/neofs/docs/.secret",
        "/neofs/",
    ] {
        let mut out = Vec::new();
        assert_eq!(
            picked(path, false).encode(Mode::Open, &mut out),
            Err(DecodeError::Path),
            "{path}"
        );
        // And a record carrying it, built by hand, doesn't decode.
        let mut b = PICKED_ONCE[..10].to_vec();
        b.extend_from_slice(&(path.len() as u16).to_le_bytes());
        b.extend_from_slice(path.as_bytes());
        assert_eq!(decode(&b), Err(DecodeError::Path), "{path}");
    }
}

#[test]
fn valid_path_refuses_every_hidden_component() {
    for ok in [
        "/neofs/a.txt",
        "/neofs/docs/",
        "/neofs/docs/a.txt",
        "/neofs/a/b/c",
        "/neofs/zz-two.txt",
    ] {
        assert!(valid_path(ok), "{ok}");
    }
    for bad in [
        "/neofs/.arthur/memory/fact.mem",
        "/neofs/.arthur/",
        "/neofs/.system/actions.log",
        "/neofs/docs/.private/secret.txt",
        "/neofs/docs/.hidden",
        "/neofs/..",
        "/neofs/a/./b",
        "/neofs//a",
        "/neofs/",
        "/neofs",
        "/boot/x",
        "neofs/a",
        "/neofs/a\"b",
        "/neofs/a\\b",
        "/neofs/tab\there",
    ] {
        assert!(!valid_path(bad), "{bad}");
    }
    // Over the protocol's 255 bytes.
    let long = std::format!("/neofs/{}", "a".repeat(250));
    assert!(!valid_path(&long));
}

#[test]
fn a_hidden_suggestion_opens_no_picker_folder() {
    // Chad 3's inputs: neither a listing of .arthur/ nor of .private/.
    assert_eq!(split_suggestion("/neofs/.arthur/memory/"), None);
    assert_eq!(split_suggestion("/neofs/.arthur/memory/fact.mem"), None);
    assert_eq!(split_suggestion("/neofs/.private/secret.txt"), None);
    assert_eq!(split_suggestion("/neofs/docs/.x/y"), None);
    assert_eq!(
        split_suggestion("/neofs/docs/a.txt"),
        Some(("/neofs/docs/", "a.txt"))
    );
}

#[test]
fn the_undo_copy_is_refused_on_any_failed_read() {
    // Dexter F3: a read that fails is an error, never an end of file.
    let mut calls = 0;
    let first_fails = undo::read_all(undo::DATA_MAX, |_| -5);
    assert_eq!(first_fails, Err(undo::ReadError::Failed(-5)));
    let partial_then_fails = undo::read_all(undo::DATA_MAX, |buf| {
        calls += 1;
        if calls == 1 {
            buf[..3].copy_from_slice(b"abc");
            3
        } else {
            -5
        }
    });
    assert_eq!(partial_then_fails, Err(undo::ReadError::Failed(-5)));
    // A file read whole.
    let mut parts = vec![&b"buy "[..], b"milk"].into_iter();
    let whole = undo::read_all(undo::DATA_MAX, |buf| match parts.next() {
        Some(p) => {
            buf[..p.len()].copy_from_slice(p);
            p.len() as i64
        }
        None => 0,
    });
    assert_eq!(whole, Ok(b"buy milk".to_vec()));
    assert_eq!(undo::read_all(undo::DATA_MAX, |_| 0), Ok(Vec::new()));
    // Over the cap.
    let too_big = undo::read_all(undo::DATA_MAX, |buf| buf.len() as i64);
    assert_eq!(too_big, Err(undo::ReadError::TooLarge));
}

#[test]
fn the_largest_record_reads_back_whole() {
    // Dexter N1: a 16 KiB copy under a 255-byte path is a 16,655-byte
    // record; its read-back is bounded by the record, not the data.
    let path = alloc::format!("/neofs/{}", "n".repeat(PATH_MAX - 7));
    assert_eq!(path.len(), PATH_MAX);
    let record = undo::Record {
        state: undo::State::Armed,
        path,
        data: vec![0x5a; undo::DATA_MAX],
    };
    let bytes = record.encode().expect("the largest record encodes");
    assert_eq!(bytes.len(), undo::RECORD_MAX);
    assert_eq!(undo::RECORD_MAX, 16 + 255 + 16_384);
    // The header, laid out by hand: "AUN1", version 1, armed, reserved,
    // path length 255, reserved, data length 16384 (0x4000).
    let header: [u8; 16] = [
        0x41, 0x55, 0x4e, 0x31, 0x01, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0x00, 0x40, 0x00,
        0x00,
    ];
    assert_eq!(bytes[..16], header);
    // Read back in the WM's 4 KiB chunks, under the record's bound.
    let mut at = 0;
    let mut reader = |buf: &mut [u8]| {
        let n = buf.len().min(bytes.len() - at);
        buf[..n].copy_from_slice(&bytes[at..at + n]);
        at += n;
        n as i64
    };
    let read = undo::read_all(undo::RECORD_MAX, &mut reader).expect("reads whole");
    assert_eq!(undo::decode(&read), Ok(record));
    // The data's bound is too small for it: the bug N1 was.
    let mut at = 0;
    let too_small = undo::read_all(undo::DATA_MAX, |buf: &mut [u8]| {
        let n = buf.len().min(bytes.len() - at);
        buf[..n].copy_from_slice(&bytes[at..at + n]);
        at += n;
        n as i64
    });
    assert_eq!(too_small, Err(undo::ReadError::TooLarge));
}

#[test]
fn an_undo_record_must_name_a_lendable_path() {
    let hidden = undo::Record {
        state: undo::State::Armed,
        path: String::from("/neofs/.system/arthur-grants.json"),
        data: Vec::new(),
    };
    assert_eq!(hidden.encode(), None);
    let mut b = UNDO_NOTES;
    // "/neofs/notes.txt" -> "/neofs/.otes.txt"
    b[16 + 7] = b'.';
    assert_eq!(undo::decode(&b), Err(undo::DecodeError::Path));
}

#[test]
fn without_standing_every_pick_is_for_this_request() {
    // F4: image A offers no "whenever" until revoke exists (A0b).
    let mut p = Picker::new(Mode::Open, "/neofs/", "a.txt", listing()).without_standing();
    let rows = p.rows(4);
    assert!(!rows.iter().any(|r| r.contains("whenever")), "{rows:?}");
    assert_eq!(
        rows.last().unwrap(),
        "Up/Down choose   Enter pick   Esc cancel"
    );
    p.input(Input::ToggleStanding);
    assert!(!p.standing());
    assert_eq!(p.input(Input::Pick), Some(picked("/neofs/a.txt", false)));
}

#[test]
fn the_read_only_switch_refuses_writes_and_undo_before_any_picker() {
    // O6: the switch as a host-tested rule (1 read, 2 list, 3 write, 4 undo).
    assert!(refused_before_picker(3, false));
    assert!(refused_before_picker(4, false));
    assert!(!refused_before_picker(1, false));
    assert!(!refused_before_picker(2, false));
    for action in 1..=4 {
        assert!(!refused_before_picker(action, true));
    }
}

#[test]
fn every_refusal_leaves_a_record_and_a_line() {
    use action_log_core as nal1;
    use refusal::{Record, Refusal};
    // `ALL` names every variant: the match below has no wildcard, so a new
    // refusal doesn't compile until it is given a slot here and in `ALL`.
    fn slot(r: Refusal) -> usize {
        match r {
            Refusal::Incomplete => 0,
            Refusal::Identity => 1,
            Refusal::Encoding => 2,
            Refusal::Path => 3,
            Refusal::ReadOnly => 4,
            Refusal::DeniedThisSession => 5,
            Refusal::Locked => 6,
            Refusal::Cancelled => 7,
            Refusal::Open => 8,
            Refusal::NoUndo => 9,
            Refusal::Unlogged => 10,
            Refusal::Undelivered => 11,
        }
    }
    let mut seen = [false; Refusal::ALL.len()];
    for r in Refusal::ALL {
        assert!(!core::mem::replace(&mut seen[slot(r)], true), "{r:?} twice");
        let (record, reason) = r.record();
        // The record is a well-formed NAL1 record of its kind.
        let rec = nal1::Record {
            kind: record.kind(),
            action: 1,
            seq: 0,
            time_s: 0,
            detail: reason,
            path: "/neofs/a.txt",
            intent: "",
            prev: [0; nal1::PREV_LEN],
            flags: 0,
        };
        let bytes = nal1::encode(&rec).expect("encodes");
        assert_eq!(nal1::decode(&bytes).map(|(d, _)| d), Some(rec), "{r:?}");
        // Only the owner's answers are `Denied`; a cancel has no reason, every
        // other refusal names one.
        match r {
            Refusal::Locked | Refusal::Cancelled => assert_eq!(record, Record::Denied),
            _ => assert_eq!(record, Record::Refused, "{r:?}"),
        }
        assert_eq!(reason == 0, r == Refusal::Cancelled, "{r:?}");
        assert!(!r.line().is_empty());
    }
    assert!(seen.iter().all(|&s| s));
    // Lines are distinct, so the serial log names the refusal.
    for (i, a) in Refusal::ALL.iter().enumerate() {
        for b in &Refusal::ALL[i + 1..] {
            assert_ne!(a.line(), b.line(), "{a:?} {b:?}");
        }
    }
}
