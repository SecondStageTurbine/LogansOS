// SPDX-License-Identifier: MPL-2.0
//! Algorithm identifiers and the version field (OT-129, the policy seam,
//! first version).
//!
//! Every format we store or send that depends on an algorithm carries a
//! [`SuiteTag`]: which algorithm, in which version of this registry. A reader
//! rejects a tag it does not know. It never treats an unknown identifier as
//! a default, and it never accepts a tag only because its length is right.
//!
//! # Layout (4 bytes)
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 0 | 1 | registry version, [`REGISTRY_VERSION`] (1) |
//! | 1 | 1 | reserved, must be 0 |
//! | 2 | 2 | algorithm identifier, little-endian |
//!
//! # Identifiers
//!
//! The high byte is the class, the low byte the member. 0 is never valid.
//!
//! | Identifier | Algorithm |
//! |---|---|
//! | `0x0101` | Ed25519 signature |
//! | `0x0102` | ML-DSA-87 signature (FIPS 204), pure, with context |
//! | `0x0201` | ML-KEM-768 key encapsulation (FIPS 203) |
//! | `0x0301` | X25519 key exchange |
//! | `0x0302` | X25519MLKEM768 hybrid key exchange |
//!
//! An identifier is never reused or renumbered. A change in what one means
//! is a new identifier. This module only names algorithms; whether one is
//! allowed for a purpose is policy, decided elsewhere.

/// The version of this registry and of the tag layout.
pub const REGISTRY_VERSION: u8 = 1;
/// The encoded size of a [`SuiteTag`].
pub const TAG_LEN: usize = 4;

/// What an algorithm is for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Class {
    Signature,
    Kem,
    KeyExchange,
}

/// An algorithm this registry names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Algorithm {
    Ed25519,
    MlDsa87,
    MlKem768,
    X25519,
    X25519MlKem768,
}

impl Algorithm {
    /// Every algorithm in the registry.
    pub const ALL: [Algorithm; 5] = [
        Algorithm::Ed25519,
        Algorithm::MlDsa87,
        Algorithm::MlKem768,
        Algorithm::X25519,
        Algorithm::X25519MlKem768,
    ];

    /// The identifier that goes on the wire and on disk.
    pub const fn id(self) -> u16 {
        match self {
            Algorithm::Ed25519 => 0x0101,
            Algorithm::MlDsa87 => 0x0102,
            Algorithm::MlKem768 => 0x0201,
            Algorithm::X25519 => 0x0301,
            Algorithm::X25519MlKem768 => 0x0302,
        }
    }

    /// The algorithm an identifier names, or `None` for one this registry
    /// version does not know.
    pub const fn from_id(id: u16) -> Option<Self> {
        match id {
            0x0101 => Some(Algorithm::Ed25519),
            0x0102 => Some(Algorithm::MlDsa87),
            0x0201 => Some(Algorithm::MlKem768),
            0x0301 => Some(Algorithm::X25519),
            0x0302 => Some(Algorithm::X25519MlKem768),
            _ => None,
        }
    }

    pub const fn class(self) -> Class {
        match self {
            Algorithm::Ed25519 | Algorithm::MlDsa87 => Class::Signature,
            Algorithm::MlKem768 => Class::Kem,
            Algorithm::X25519 | Algorithm::X25519MlKem768 => Class::KeyExchange,
        }
    }

    /// Whether the algorithm is believed to hold against a quantum computer.
    /// A hybrid counts: it holds if either half does.
    pub const fn post_quantum(self) -> bool {
        matches!(
            self,
            Algorithm::MlDsa87 | Algorithm::MlKem768 | Algorithm::X25519MlKem768
        )
    }
}

/// Why a tag was refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TagError {
    /// Not exactly [`TAG_LEN`] bytes.
    Length,
    /// A registry version this code does not know.
    Version(u8),
    /// The reserved byte is not 0.
    Reserved(u8),
    /// An identifier this registry version does not name.
    UnknownAlgorithm(u16),
}

/// The tag a format carries to say which algorithm it uses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SuiteTag {
    pub algorithm: Algorithm,
}

impl SuiteTag {
    pub const fn new(algorithm: Algorithm) -> Self {
        Self { algorithm }
    }

    pub const fn encode(self) -> [u8; TAG_LEN] {
        let id = self.algorithm.id().to_le_bytes();
        [REGISTRY_VERSION, 0, id[0], id[1]]
    }

    /// Decode a tag. `bytes` must be exactly the tag: a caller reading a
    /// longer record passes the 4-byte field, not the rest.
    pub const fn decode(bytes: &[u8]) -> Result<Self, TagError> {
        if bytes.len() != TAG_LEN {
            return Err(TagError::Length);
        }
        if bytes[0] != REGISTRY_VERSION {
            return Err(TagError::Version(bytes[0]));
        }
        if bytes[1] != 0 {
            return Err(TagError::Reserved(bytes[1]));
        }
        let id = u16::from_le_bytes([bytes[2], bytes[3]]);
        match Algorithm::from_id(id) {
            Some(algorithm) => Ok(Self { algorithm }),
            None => Err(TagError::UnknownAlgorithm(id)),
        }
    }
}
