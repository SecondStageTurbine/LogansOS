// SPDX-License-Identifier: MPL-2.0
//! A0a (THINK-2026-12-04-arthur-acts §4b, J.c.: writes "with undo"): the
//! WM's copy of a file, taken before it lends Arthur a write to it, so the
//! write can be undone. The WM alone writes and reads it (it lives in
//! `.system/`), so Arthur can neither forge nor erase its own undo.
//!
//! `AUN1`, little-endian; a 16-byte header, then the path, then the file's
//! bytes as they were:
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 0 | 4 | magic `AUN1` |
//! | 4 | 2 | version 1 |
//! | 6 | 1 | state: 0 armed (can be undone), 1 used, 2 pending (saved before its lend was logged; never undone) |
//! | 7 | 1 | reserved, zero |
//! | 8 | 2 | path length (1..=255) |
//! | 10 | 2 | reserved, zero |
//! | 12 | 4 | data length (at most [`DATA_MAX`]) |
//! | 16 | n | the path, printable ASCII |
//! | 16+n | m | the file's bytes |

use alloc::string::String;
use alloc::vec::Vec;

pub const MAGIC: [u8; 4] = *b"AUN1";
pub const VERSION: u16 = 1;
pub const HEADER_LEN: usize = 16;
/// The largest file whose write the WM will lend: it must keep a copy to
/// undo it, and a larger one is refused before the picker.
pub const DATA_MAX: usize = 16 * 1024;
/// The largest valid record: the header, the longest path, the largest copy
/// (#138 re-check, Dexter N1: the read-back bound is the record's, not the
/// data's).
pub const RECORD_MAX: usize = HEADER_LEN + crate::PATH_MAX + DATA_MAX;

/// Where an undo record is in its life (#138 review, Chad 6). The WM saves
/// the copy **pending** before it lends the write, **arms** it only once the
/// lend is in the action log, and marks it **used** before it restores. Only
/// an armed record is undone, so a write whose lend was refused (or never
/// logged) can't be undone, and an undo can't be replayed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Armed = 0,
    Used = 1,
    Pending = 2,
}

/// One undo record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub state: State,
    pub path: String,
    pub data: Vec<u8>,
}

/// Why [`read_all`] gave no copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// A read returned an error (its errno, negative): the copy would be
    /// partial, so there is none (#138 review F3).
    Failed(i64),
    /// The file is over the caller's bound.
    TooLarge,
}

/// The whole of a file, through `read` (the WM's `sys_read` on its own
/// handle): chunks of at most 4 KiB until a read returns 0. Any negative read
/// is an error, never an end of file, and a file over `max` bytes is refused
/// ([`DATA_MAX`] for a file to copy, [`RECORD_MAX`] for a record).
pub fn read_all(max: usize, mut read: impl FnMut(&mut [u8]) -> i64) -> Result<Vec<u8>, ReadError> {
    // The chunk is the Vec's own tail (heap), never a stack buffer: the WM
    // calls this from deep in its request path (#138 local run: a 4 KiB stack
    // chunk inlined there overflowed the WM's stack under the lock screen).
    const CHUNK: usize = 4096;
    let mut data = Vec::new();
    loop {
        let at = data.len();
        data.resize(at + CHUNK, 0);
        let n = read(&mut data[at..]);
        if n < 0 {
            return Err(ReadError::Failed(n));
        }
        let n = (n as usize).min(CHUNK);
        data.truncate(at + n);
        if n == 0 {
            return Ok(data);
        }
        if data.len() > max {
            return Err(ReadError::TooLarge);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    Short,
    Magic,
    Version,
    State,
    Reserved,
    Length,
    Path,
}

impl Record {
    /// `AUN1` for this record. `None`: a path or data out of bounds.
    pub fn encode(&self) -> Option<Vec<u8>> {
        if !crate::valid_path(&self.path) || self.data.len() > DATA_MAX {
            return None;
        }
        let mut out = Vec::with_capacity(HEADER_LEN + self.path.len() + self.data.len());
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.push(self.state as u8);
        out.push(0);
        out.extend_from_slice(&(self.path.len() as u16).to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&(self.data.len() as u32).to_le_bytes());
        out.extend_from_slice(self.path.as_bytes());
        out.extend_from_slice(&self.data);
        Some(out)
    }
}

/// Decode one whole `AUN1` record.
pub fn decode(bytes: &[u8]) -> Result<Record, DecodeError> {
    if bytes.len() < HEADER_LEN {
        return Err(DecodeError::Short);
    }
    if bytes[0..4] != MAGIC {
        return Err(DecodeError::Magic);
    }
    if u16::from_le_bytes([bytes[4], bytes[5]]) != VERSION {
        return Err(DecodeError::Version);
    }
    let state = match bytes[6] {
        0 => State::Armed,
        1 => State::Used,
        2 => State::Pending,
        _ => return Err(DecodeError::State),
    };
    if bytes[7] != 0 || bytes[10] != 0 || bytes[11] != 0 {
        return Err(DecodeError::Reserved);
    }
    let path_len = usize::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    let data_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    if path_len == 0
        || path_len > crate::PATH_MAX
        || data_len > DATA_MAX
        || bytes.len() != HEADER_LEN + path_len + data_len
    {
        return Err(DecodeError::Length);
    }
    let path = core::str::from_utf8(&bytes[HEADER_LEN..HEADER_LEN + path_len])
        .map_err(|_| DecodeError::Path)?;
    if !crate::valid_path(path) {
        return Err(DecodeError::Path);
    }
    Ok(Record {
        state,
        path: String::from(path),
        data: bytes[HEADER_LEN + path_len..].to_vec(),
    })
}
