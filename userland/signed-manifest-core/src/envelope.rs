// SPDX-License-Identifier: MPL-2.0
//! The envelope both signed objects share.
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 0 | 8 | magic `NEOSIG1\0` |
//! | 8 | 2 | envelope version, 1 |
//! | 10 | 1 | role: 1 root metadata, 2 release manifest |
//! | 11 | 1 | reserved, 0 |
//! | 12 | 4 | body length `n` |
//! | 16 | `n` | body |
//! | 16+n | 4 | suite tag, Ed25519 |
//! | 20+n | 32 | key identifier of the Ed25519 key |
//! | 52+n | 64 | Ed25519 signature |
//! | 116+n | 4 | suite tag, ML-DSA-87 |
//! | 120+n | 32 | key identifier of the ML-DSA-87 key |
//! | 152+n | 4627 | ML-DSA-87 signature |
//!
//! Both algorithms sign the same message, [`signed_message`]: a fixed prefix,
//! then bytes 8 to 16 of the envelope (so the version, the role and the body
//! length are signed), then the body.

use alloc::vec::Vec;

use pq_core::suite::{Algorithm, SuiteTag, TAG_LEN};

use crate::Error;
use crate::keys::{KEY_ID_LEN, KeyId};
use crate::wire::{Reader, put_u16, put_u32};

pub const MAGIC: [u8; 8] = *b"NEOSIG1\0";
pub const ENVELOPE_VERSION: u16 = 1;
pub const HEADER_LEN: usize = 16;
pub const ED25519_SIGNATURE_LEN: usize = 64;
pub const MLDSA87_SIGNATURE_LEN: usize = pq_core::mldsa87::SIGNATURE_LEN;
/// The whole signature section: two tagged, identified signatures.
pub const SIGNATURES_LEN: usize =
    2 * (TAG_LEN + KEY_ID_LEN) + ED25519_SIGNATURE_LEN + MLDSA87_SIGNATURE_LEN;
/// The largest body accepted. A release manifest with 256 artifacts of the
/// longest name is under 36 KiB; this bounds what a verifier will buffer.
pub const MAX_BODY_LEN: usize = 64 * 1024;

/// What every signature in this format starts with, so that these keys'
/// signatures can't be mistaken for, or reused as, anything else.
pub const SIGNING_PREFIX: &[u8; 26] = b"LogansOS signed object v1\0";

/// What an object is. The role is inside the signed bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Root = 1,
    Release = 2,
}

impl Role {
    /// The FIPS 204 context string ML-DSA-87 signs this role under.
    pub const fn mldsa_context(self) -> &'static [u8] {
        match self {
            Role::Root => b"LogansOS/root",
            Role::Release => b"LogansOS/release",
        }
    }

    fn from_byte(byte: u8) -> Result<Self, Error> {
        match byte {
            1 => Ok(Role::Root),
            2 => Ok(Role::Release),
            _ => Err(Error::Unsupported),
        }
    }
}

/// A decoded envelope. Decoding checks the layout only; nothing here says
/// the signatures are valid (see [`crate::verify`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Envelope<'a> {
    pub role: Role,
    pub body: &'a [u8],
    pub ed25519_key_id: KeyId,
    pub ed25519_signature: [u8; ED25519_SIGNATURE_LEN],
    pub mldsa87_key_id: KeyId,
    pub mldsa87_signature: &'a [u8],
}

impl<'a> Envelope<'a> {
    /// Decode an envelope that is the whole of `bytes`.
    pub fn decode(bytes: &'a [u8]) -> Result<Self, Error> {
        let mut reader = Reader::new(bytes);
        let envelope = Self::read(&mut reader)?;
        reader.finish()?;
        Ok(envelope)
    }

    /// Decode one envelope from the front of `bytes`; returns it and the
    /// rest. For the two-envelope root rotation object.
    pub fn decode_prefix(bytes: &'a [u8]) -> Result<(Self, &'a [u8]), Error> {
        let mut reader = Reader::new(bytes);
        let envelope = Self::read(&mut reader)?;
        let rest = &bytes[bytes.len() - reader.remaining()..];
        Ok((envelope, rest))
    }

    fn read(reader: &mut Reader<'a>) -> Result<Self, Error> {
        if reader.array::<8>()? != MAGIC {
            return Err(Error::Malformed);
        }
        if reader.u16()? != ENVELOPE_VERSION {
            return Err(Error::Unsupported);
        }
        let role = Role::from_byte(reader.u8()?)?;
        if reader.u8()? != 0 {
            return Err(Error::Malformed);
        }
        let body_len = reader.u32()? as usize;
        if body_len > MAX_BODY_LEN {
            return Err(Error::Malformed);
        }
        let body = reader.take(body_len)?;
        expect_tag(reader, Algorithm::Ed25519)?;
        let ed25519_key_id = reader.array()?;
        let ed25519_signature = reader.array()?;
        expect_tag(reader, Algorithm::MlDsa87)?;
        let mldsa87_key_id = reader.array()?;
        let mldsa87_signature = reader.take(MLDSA87_SIGNATURE_LEN)?;
        Ok(Self {
            role,
            body,
            ed25519_key_id,
            ed25519_signature,
            mldsa87_key_id,
            mldsa87_signature,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = header(self.role, self.body.len());
        out.reserve(self.body.len() + SIGNATURES_LEN);
        out.extend_from_slice(self.body);
        out.extend_from_slice(&SuiteTag::new(Algorithm::Ed25519).encode());
        out.extend_from_slice(&self.ed25519_key_id);
        out.extend_from_slice(&self.ed25519_signature);
        out.extend_from_slice(&SuiteTag::new(Algorithm::MlDsa87).encode());
        out.extend_from_slice(&self.mldsa87_key_id);
        out.extend_from_slice(self.mldsa87_signature);
        out
    }

    /// The bytes both signatures cover.
    pub fn signed_message(&self) -> Vec<u8> {
        signed_message(self.role, self.body)
    }
}

/// The 16-byte header for a body of `body_len` bytes.
fn header(role: Role, body_len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN);
    out.extend_from_slice(&MAGIC);
    put_u16(&mut out, ENVELOPE_VERSION);
    out.push(role as u8);
    out.push(0);
    put_u32(&mut out, body_len as u32);
    out
}

/// The message both algorithms sign for `body` under `role`:
/// [`SIGNING_PREFIX`] ‖ header bytes 8..16 ‖ body.
pub fn signed_message(role: Role, body: &[u8]) -> Vec<u8> {
    let header = header(role, body.len());
    let mut out = Vec::with_capacity(SIGNING_PREFIX.len() + 8 + body.len());
    out.extend_from_slice(SIGNING_PREFIX);
    out.extend_from_slice(&header[8..HEADER_LEN]);
    out.extend_from_slice(body);
    out
}

fn expect_tag(reader: &mut Reader<'_>, algorithm: Algorithm) -> Result<(), Error> {
    let tag = SuiteTag::decode(reader.take(TAG_LEN)?).map_err(|_| Error::Unsupported)?;
    if tag.algorithm == algorithm {
        Ok(())
    } else {
        // A known algorithm in the wrong slot: this envelope version has
        // exactly Ed25519 then ML-DSA-87.
        Err(Error::Unsupported)
    }
}
