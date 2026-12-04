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
//! | 6 | 1 | used: 0 can be undone, 1 already undone |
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

/// One undo record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub used: bool,
    pub path: String,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    Short,
    Magic,
    Version,
    Used,
    Reserved,
    Length,
    Path,
}

impl Record {
    /// `AUN1` for this record. `None`: a path or data out of bounds.
    pub fn encode(&self) -> Option<Vec<u8>> {
        if self.path.is_empty()
            || self.path.len() > crate::PATH_MAX
            || !self.path.bytes().all(|b| (0x20..0x7f).contains(&b))
            || self.data.len() > DATA_MAX
        {
            return None;
        }
        let mut out = Vec::with_capacity(HEADER_LEN + self.path.len() + self.data.len());
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.push(u8::from(self.used));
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
    let used = match bytes[6] {
        0 => false,
        1 => true,
        _ => return Err(DecodeError::Used),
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
    let path = &bytes[HEADER_LEN..HEADER_LEN + path_len];
    if !path.iter().all(|b| (0x20..0x7f).contains(b)) {
        return Err(DecodeError::Path);
    }
    Ok(Record {
        used,
        path: String::from(core::str::from_utf8(path).map_err(|_| DecodeError::Path)?),
        data: bytes[HEADER_LEN + path_len..].to_vec(),
    })
}
