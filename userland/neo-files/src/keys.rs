// SPDX-License-Identifier: MPL-2.0
//! The key map and the pointer's hit-test.
//!
//! Keys are boot-protocol HID usages with the report's modifier byte, as the
//! WM forwards them. Browsing, they are the hints' keys (`FilesHintBrowse`,
//! `FilesHintBrowse2`): Enter opens, Backspace goes up, N makes a folder, F2
//! renames, Delete deletes, C copies, V pastes; arrows, Home and End move;
//! F5 lists again. In the rename field, a printable key types (the US
//! layout, as the editor's), Backspace erases, Enter saves, Esc cancels. In
//! the delete confirmation, Enter deletes and any other key goes back.
//! Ctrl+W closes the window in every mode.

use files_core::{Input, Mode};
use neo_editor::editor_logic::{MOD_LCTRL, MOD_LSHIFT, MOD_RCTRL, MOD_RSHIFT, printable};

use crate::paint::{ROW_H, ROWS, ROWS_Y};

/// What one key does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    /// An input for `files_core::Files`.
    Input(Input),
    /// Close the window (Ctrl+W).
    Close,
    /// A key Files doesn't use.
    Nothing,
}

/// HID usages Files reads.
pub mod usage {
    pub const C: u8 = 0x06;
    pub const N: u8 = 0x11;
    pub const V: u8 = 0x19;
    pub const W: u8 = 0x1a;
    pub const ENTER: u8 = 0x28;
    pub const ESCAPE: u8 = 0x29;
    pub const BACKSPACE: u8 = 0x2a;
    pub const F2: u8 = 0x3b;
    pub const F5: u8 = 0x3e;
    pub const HOME: u8 = 0x4a;
    pub const DELETE: u8 = 0x4c;
    pub const END: u8 = 0x4d;
    pub const DOWN: u8 = 0x51;
    pub const UP: u8 = 0x52;
    /// The keypad's Enter.
    pub const KP_ENTER: u8 = 0x58;
}

fn ctrl(mods: u8) -> bool {
    mods & (MOD_LCTRL | MOD_RCTRL) != 0
}

fn shift(mods: u8) -> bool {
    mods & (MOD_LSHIFT | MOD_RSHIFT) != 0
}

/// The action for a key press in `mode`.
pub fn map_key(mode: &Mode, usage: u8, mods: u8) -> Action {
    use usage::*;
    if ctrl(mods) {
        return if usage == W {
            Action::Close
        } else {
            Action::Nothing
        };
    }
    let input = match mode {
        Mode::Browse => match usage {
            UP => Input::Up,
            DOWN => Input::Down,
            HOME => Input::First,
            END => Input::Last,
            ENTER | KP_ENTER => Input::Open,
            BACKSPACE => Input::Parent,
            N => Input::NewFolder,
            F2 => Input::Rename,
            DELETE => Input::Delete,
            C => Input::Copy,
            V => Input::Paste,
            F5 => Input::Refresh,
            _ => return Action::Nothing,
        },
        Mode::Naming { .. } => match usage {
            ENTER | KP_ENTER => Input::Confirm,
            ESCAPE => Input::Cancel,
            BACKSPACE => Input::Erase,
            _ => match printable(usage, shift(mods)) {
                Some(c) => Input::Char(c),
                None => return Action::Nothing,
            },
        },
        // "Enter to delete; any other key goes back."
        Mode::ConfirmDelete { .. } => match usage {
            ENTER | KP_ENTER => Input::Confirm,
            _ => Input::Cancel,
        },
    };
    Action::Input(input)
}

/// The listing row under client `y`, given the first row shown (`top`) and
/// how many rows there are; `None` outside the rows.
pub fn row_at(y: i32, top: usize, rows: usize) -> Option<usize> {
    if y < ROWS_Y || y >= ROWS_Y + ROWS as i32 * ROW_H {
        return None;
    }
    let row = top + ((y - ROWS_Y) / ROW_H) as usize;
    (row < rows).then_some(row)
}
