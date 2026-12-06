// SPDX-License-Identifier: MPL-2.0
//! The editor catalog's KATs, the `files` catalog's rules (`files_tests.rs`),
//! built only with the `editor` feature (`neo-editor` turns it on):
//!
//! 1. every id has an entry in both tables, with the same argument count,
//!    and no lookup falls back;
//! 2. the English table equals the pinned snapshot (`fixtures/en-editor.txt`);
//! 3. every character is in Inter Regular, and the Spanish table uses no
//!    character beyond the main catalog's (`¿áéíñóú`).
//!
//! Widths are `neo-editor`'s KATs: each row is measured where the editor
//! draws it (the status line, the prompt box, a prompt button, the text).

extern crate std;

use alloc::string::String;
use alloc::vec::Vec;
use std::format;

use super::editor::{MSG_COUNT, Msg, lookup, text};
use super::{Lang, arg_count};

#[test]
fn every_editor_id_has_an_entry_in_both_tables_and_none_falls_back() {
    assert_eq!(Msg::ALL.len(), MSG_COUNT);
    for (i, &m) in Msg::ALL.iter().enumerate() {
        assert_eq!(m as usize, i, "{m:?} is out of table order");
        for lang in Lang::ALL {
            let (s, fell_back) = lookup(lang, m);
            assert!(!fell_back, "{m:?} falls back to English in {lang:?}");
            assert!(!s.is_empty(), "{m:?} is empty in {lang:?}");
        }
        assert_eq!(
            arg_count(text(Lang::En, m)),
            arg_count(text(Lang::Es, m)),
            "{m:?}: the two tables take different argument counts"
        );
    }
}

/// The editor rows' English: one `Id<TAB>text` line per id, in table order.
/// Any English wording change edits this file on purpose.
const EN_EDITOR_PINNED: &str = include_str!("../fixtures/en-editor.txt");

fn en_editor_table() -> String {
    let mut out = String::new();
    for &m in Msg::ALL {
        out.push_str(&format!("{m:?}\t{}\n", text(Lang::En, m)));
    }
    out
}

#[test]
fn the_editor_english_is_the_pinned_table() {
    assert_eq!(
        en_editor_table(),
        EN_EDITOR_PINNED,
        "the editor English table differs from fixtures/en-editor.txt"
    );
}

#[test]
#[ignore = "writes fixtures/en-editor.txt's contents to stdout, for a deliberate wording change"]
fn print_en_editor_table() {
    std::print!("{}", en_editor_table());
}

#[test]
fn every_editor_character_is_in_the_face() {
    let font = neo_text::Font::from_bytes(neo_text::fonts::INTER_REGULAR).expect("Inter parses");
    let mut missing = Vec::new();
    for lang in Lang::ALL {
        for &m in Msg::ALL {
            for c in text(lang, m).chars() {
                if font.glyph_id(c) == 0 {
                    missing.push(format!("U+{:04X} {c:?} in {lang:?} {m:?}", c as u32));
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "glyphs missing from Inter Regular:\n{}",
        missing.join("\n")
    );
    // No character beyond the main catalog's (TRANSLATION-NOTES.md).
    for &m in Msg::ALL {
        for c in text(Lang::Es, m).chars() {
            assert!(c.is_ascii() || "¿áéíñóú".contains(c), "{m:?}: {c:?}");
        }
    }
}
