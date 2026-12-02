// SPDX-License-Identifier: MPL-2.0
//! OT-67 E2: the file the editor is launched with
//! (`docs/THINK-2026-10-29-ot67-editor.md` §7's E2 row; the app model's §2.4,
//! §4.3, §6.1).
//!
//! The editor holds no directory: the one file it edits is lent to it right
//! after its handshake, and a read-only note with its name comes at spawn
//! (libneo `atrium_launch::EDITOR_NAME_HANDLE`). This module is where the
//! file comes from, and it is the seam E2b replaces:
//!
//! - **Files' "open with" (E2b, after #114):** Files opens the selected name
//!   from its own directory cap with the rights the editor's manifest names
//!   and sends `OP_OPEN_WITH {MODULE_EDITOR, rights}` plus the handle's grant;
//!   the broker checks `accepts_files` and the rights, then launches the
//!   editor with that handle in place of [`for_launch`]'s.
//! - **The Spine chip (E2b, after #111):** a launch with no file. [`for_launch`]
//!   answers `None` for it today, and the editor's window says "No file is
//!   open".
//!
//! Today only the scenarios' launches (Arthur's `open editor`, through
//! `apps::open`) carry a file: the boot tests' fixed table below, on the
//! NeoFS volume xtask lays out by hand. A product build with `atrium-editor`
//! and no test feature launches the editor with no file.

use libneo::{FileHandle, FileRights, Handle};

/// One launch's file: where it is, the name the window shows, and the rights
/// the handle carries (D6: without WRITE, a read-only view).
#[derive(Clone, Copy)]
pub struct LaunchFile {
    pub path: &'static str,
    pub name: &'static str,
    pub rights: FileRights,
}

const RW: FileRights = FileRights::READ.union(FileRights::WRITE);

/// `desktop_editor_boot`: open, type, save, the prompt; then reopen the same
/// file (the read-back), and once more (its last save read back by the WM).
#[cfg(feature = "editor-boot-test")]
const LAUNCHES: &[LaunchFile] = &[
    LaunchFile {
        path: "/neofs/notes.txt",
        name: "notes.txt",
        rights: RW,
    },
    LaunchFile {
        path: "/neofs/notes.txt",
        name: "notes.txt",
        rights: RW,
    },
    LaunchFile {
        path: "/neofs/notes.txt",
        name: "notes.txt",
        rights: RW,
    },
];

/// `desktop_editor_refusals_boot`: a file that isn't text (§3.4), the notes
/// through a handle without WRITE (D6), and a file at exactly the cap (D7).
#[cfg(feature = "editor-refusals-test")]
const LAUNCHES: &[LaunchFile] = &[
    LaunchFile {
        path: "/neofs/blob.bin",
        name: "blob.bin",
        rights: RW,
    },
    LaunchFile {
        path: "/neofs/notes.txt",
        name: "notes.txt",
        rights: FileRights::READ,
    },
    LaunchFile {
        path: "/neofs/big.txt",
        name: "big.txt",
        rights: RW,
    },
    LaunchFile {
        path: "/neofs/notes.txt",
        name: "notes.txt",
        rights: RW,
    },
];

#[cfg(not(any(feature = "editor-boot-test", feature = "editor-refusals-test")))]
const LAUNCHES: &[LaunchFile] = &[];

/// The file for the editor's `n`th launch this session (0-based), if any.
pub fn for_launch(n: usize) -> Option<LaunchFile> {
    LAUNCHES.get(n).copied()
}

/// The handles one launch hands the editor: the file, and the name note
/// (read-only, `MAP_READ` only, plus the GRANT a spawn needs to pass it).
/// The caller spawns with them and then [`close`]s its copies.
pub struct Opened {
    pub file: FileHandle,
    pub note: Option<Handle>,
    pub note_full: Option<Handle>,
}

/// Open `launch`'s file and make its name note. `Err` is the open's errno:
/// the editor is then launched with no file.
pub fn open(launch: &LaunchFile) -> Result<Opened, i64> {
    let file = libneo::sys_open(launch.path, libneo::OPEN_ROOT_TEMPORARY, launch.rights)?;
    let (note, note_full) = match name_note(launch.name) {
        Some((derived, full)) => (Some(derived), Some(full)),
        None => (None, None),
    };
    Ok(Opened {
        file,
        note,
        note_full,
    })
}

/// A one-page buffer holding `[len, name...]`, and a copy of its handle
/// narrowed to reading it.
fn name_note(name: &str) -> Option<(Handle, Handle)> {
    use libneo::atrium_launch::{NAME_NOTE_BYTES, encode_name_note};
    // 1024 x 1 XRGB8888 is 4 KiB, one page.
    let desc = libneo::encode_buffer_desc(1024, 1, 4096, libneo::FORMAT_XRGB8888_LE, 4096);
    let full = libneo::sys_buffer_create(&desc).ok()?;
    let note = encode_name_note(name);
    let Ok(ptr) = libneo::sys_buffer_map(full, 0) else {
        close_handle(full);
        return None;
    };
    // SAFETY: a fresh RW mapping of the 4 KiB buffer just created, which no
    // one else holds yet; NAME_NOTE_BYTES <= 4096.
    unsafe { core::ptr::copy_nonoverlapping(note.as_ptr(), ptr, NAME_NOTE_BYTES) };
    let _ = libneo::sys_buffer_unmap(ptr);
    let read_only = libneo::CapRights::new(
        libneo::meta_rights::USE | libneo::meta_rights::GRANT,
        libneo::ATRIUM_MAP_READ,
    );
    match libneo::sys_derive(full, read_only) {
        Ok(derived) => Some((derived, full)),
        Err(_) => {
            close_handle(full);
            None
        }
    }
}

/// Close the name note's copies once the spawn has its own (the file stays
/// open until it is lent).
pub fn close_notes(opened: &Opened) {
    for h in [opened.note, opened.note_full].into_iter().flatten() {
        close_handle(h);
    }
}

/// Close this process's copies (a launch that didn't spawn).
pub fn close(opened: Opened) {
    let _ = libneo::sys_close(opened.file);
    for h in [opened.note, opened.note_full].into_iter().flatten() {
        close_handle(h);
    }
}

fn close_handle(h: Handle) {
    let _ = libneo::sys_close(FileHandle(h.0));
}

/// The boot tests' read-back: the file as it is on the volume, before the
/// launch that opens it (so the previous launch's save is what's read). Up to
/// 64 bytes as hex; the scenario compares them with its own literal bytes.
#[cfg(any(feature = "editor-boot-test", feature = "editor-refusals-test"))]
const READ_BACK_MAX: u64 = 64 * 1024;

#[cfg(any(feature = "editor-boot-test", feature = "editor-refusals-test"))]
pub fn log_file(n: usize, launch: &LaunchFile) {
    let mut line = super::Line::new()
        .s(b"DESKTOP editor launch n=")
        .n(n as u64)
        .s(b" file=")
        .s(launch.name.as_bytes())
        .s(if launch.rights.bits() & FileRights::WRITE.bits() != 0 {
            b" rights=rw"
        } else {
            b" rights=r"
        });
    match libneo::sys_open(launch.path, libneo::OPEN_ROOT_TEMPORARY, FileRights::READ) {
        Ok(file) => {
            let mut head = [0u8; 64];
            let mut total = 0u64;
            let mut shown = 0usize;
            let mut chunk = [0u8; 4096];
            // At most 64 KiB: this runs inside the launch's handshake
            // deadline, and the editor's own `ready` line gives a big file's
            // size and hash.
            while total <= READ_BACK_MAX {
                let n = libneo::sys_read(file, &mut chunk);
                if n <= 0 {
                    break;
                }
                let n = n as usize;
                let take = n.min(head.len() - shown);
                head[shown..shown + take].copy_from_slice(&chunk[..take]);
                shown += take;
                total += n as u64;
            }
            let _ = libneo::sys_close(file);
            line = if total > READ_BACK_MAX {
                line.s(b" bytes>").n(READ_BACK_MAX)
            } else {
                line.s(b" bytes=").n(total)
            }
            .s(b" hex=");
            for &b in &head[..shown] {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                line = line.s(&[HEX[usize::from(b >> 4)], HEX[usize::from(b & 15)]]);
            }
        }
        Err(e) => line = line.s(b" open=").i(e),
    }
    line.s(b"\n").emit();
}
