// SPDX-License-Identifier: MPL-2.0
//! DNS name encoding and decoding (RFC 1035 §3.1, §4.1.4), with no kernel
//! dependencies so the host KATs in `tools/net-rx-logic-tests` can mount it.
//!
//! Bounds on `read_name`, each enforced separately:
//! - at most `MAX_POINTER_HOPS` compression pointers are followed, and no
//!   pointer target is visited twice (a loop is refused, not walked);
//! - labels are not counted against the pointer budget, so a legal name of up
//!   to 127 labels decodes;
//! - the decoded name may not exceed `MAX_NAME_LEN` bytes, checked as labels
//!   are appended, so a hostile packet can't build a long string first.

use alloc::string::String;
use alloc::vec::Vec;

/// RFC 1035 §2.3.4: 255 octets on the wire, 253 in dotted text.
pub const MAX_NAME_LEN: usize = 253;
/// RFC 1035 §2.3.4: 63 octets per label.
pub const MAX_LABEL_LEN: usize = 63;
/// Compression pointers followed in one name. A legal name needs at most a
/// handful; 16 matches the bound the resolver has always had.
pub const MAX_POINTER_HOPS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    Invalid,
    BufferTooSmall,
}

pub fn validate_name(name: &str) -> Result<(), NameError> {
    if name.is_empty() || name.len() > MAX_NAME_LEN || name.as_bytes().contains(&0) {
        return Err(NameError::Invalid);
    }
    for label in name.split('.') {
        if label.is_empty() || label.len() > MAX_LABEL_LEN {
            return Err(NameError::Invalid);
        }
    }
    Ok(())
}

/// Writes `name` as wire labels at `out[off..]`; returns the offset after the
/// terminating zero.
pub fn encode_name(name: &str, out: &mut [u8], mut off: usize) -> Result<usize, NameError> {
    validate_name(name)?;
    for label in name.split('.') {
        if off + 1 + label.len() > out.len() {
            return Err(NameError::BufferTooSmall);
        }
        out[off] = label.len() as u8;
        off += 1;
        out[off..off + label.len()].copy_from_slice(label.as_bytes());
        off += label.len();
    }
    if off >= out.len() {
        return Err(NameError::BufferTooSmall);
    }
    out[off] = 0;
    Ok(off + 1)
}

/// Reads a possibly compressed name at `packet[off..]`. Returns the dotted name
/// and the offset just past the name in the original position (past the first
/// pointer, if the name was compressed).
pub fn read_name(packet: &[u8], mut off: usize) -> Result<(String, usize), NameError> {
    let mut labels: Vec<String> = Vec::new();
    let mut text_len = 0usize;
    let mut end = None;
    let mut targets = [usize::MAX; MAX_POINTER_HOPS];
    let mut hops = 0usize;
    loop {
        if off >= packet.len() {
            return Err(NameError::Invalid);
        }
        let len = packet[off];
        if len & 0xc0 == 0xc0 {
            if off + 1 >= packet.len() || hops >= MAX_POINTER_HOPS {
                return Err(NameError::Invalid);
            }
            let ptr = (((len & 0x3f) as usize) << 8) | packet[off + 1] as usize;
            if ptr >= packet.len() || targets[..hops].contains(&ptr) {
                return Err(NameError::Invalid);
            }
            targets[hops] = ptr;
            hops += 1;
            if end.is_none() {
                end = Some(off + 2);
            }
            off = ptr;
            continue;
        }
        if len & 0xc0 != 0 {
            return Err(NameError::Invalid);
        }
        off += 1;
        if len == 0 {
            let name = labels.join(".");
            validate_name(&name)?;
            return Ok((name, end.unwrap_or(off)));
        }
        let len = len as usize;
        if len > MAX_LABEL_LEN || off + len > packet.len() {
            return Err(NameError::Invalid);
        }
        // The dot before every label but the first, then the label.
        text_len += usize::from(!labels.is_empty()) + len;
        if text_len > MAX_NAME_LEN {
            return Err(NameError::Invalid);
        }
        let label =
            core::str::from_utf8(&packet[off..off + len]).map_err(|_| NameError::Invalid)?;
        labels.push(String::from(label));
        off += len;
    }
}
