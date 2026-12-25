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
//! | `0x0401` | SHA-512 digest (FIPS 180-4) |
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
    Hash,
}

/// An algorithm this registry names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Algorithm {
    Ed25519,
    MlDsa87,
    MlKem768,
    X25519,
    X25519MlKem768,
    Sha512,
}

impl Algorithm {
    /// Every algorithm in the registry.
    pub const ALL: [Algorithm; 6] = [
        Algorithm::Ed25519,
        Algorithm::MlDsa87,
        Algorithm::MlKem768,
        Algorithm::X25519,
        Algorithm::X25519MlKem768,
        Algorithm::Sha512,
    ];

    /// The identifier that goes on the wire and on disk.
    pub const fn id(self) -> u16 {
        match self {
            Algorithm::Ed25519 => 0x0101,
            Algorithm::MlDsa87 => 0x0102,
            Algorithm::MlKem768 => 0x0201,
            Algorithm::X25519 => 0x0301,
            Algorithm::X25519MlKem768 => 0x0302,
            Algorithm::Sha512 => 0x0401,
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
            0x0401 => Some(Algorithm::Sha512),
            _ => None,
        }
    }

    pub const fn class(self) -> Class {
        match self {
            Algorithm::Ed25519 | Algorithm::MlDsa87 => Class::Signature,
            Algorithm::MlKem768 => Class::Kem,
            Algorithm::X25519 | Algorithm::X25519MlKem768 => Class::KeyExchange,
            Algorithm::Sha512 => Class::Hash,
        }
    }

    /// Whether the algorithm is believed to hold against a quantum computer.
    /// A hybrid counts: it holds if either half does. SHA-512 counts: its
    /// 512-bit output keeps collision search out of reach either way.
    pub const fn post_quantum(self) -> bool {
        matches!(
            self,
            Algorithm::MlDsa87
                | Algorithm::MlKem768
                | Algorithm::X25519MlKem768
                | Algorithm::Sha512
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

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;

    /// The byte oracle: every tag, laid out by hand from the table in this
    /// module's documentation, against the encoder and the decoder
    /// separately.
    const HAND_LAID: [(Algorithm, [u8; 4]); 6] = [
        (Algorithm::Ed25519, [0x01, 0x00, 0x01, 0x01]),
        (Algorithm::MlDsa87, [0x01, 0x00, 0x02, 0x01]),
        (Algorithm::MlKem768, [0x01, 0x00, 0x01, 0x02]),
        (Algorithm::X25519, [0x01, 0x00, 0x01, 0x03]),
        (Algorithm::X25519MlKem768, [0x01, 0x00, 0x02, 0x03]),
        (Algorithm::Sha512, [0x01, 0x00, 0x01, 0x04]),
    ];

    #[test]
    fn hand_laid_tags() {
        assert_eq!(HAND_LAID.len(), Algorithm::ALL.len());
        for (algorithm, bytes) in HAND_LAID {
            assert_eq!(
                SuiteTag::new(algorithm).encode(),
                bytes,
                "{algorithm:?} encodes"
            );
            assert_eq!(
                SuiteTag::decode(&bytes),
                Ok(SuiteTag::new(algorithm)),
                "{algorithm:?}"
            );
        }
        for algorithm in Algorithm::ALL {
            assert!(
                HAND_LAID.iter().any(|(a, _)| *a == algorithm),
                "{algorithm:?} has no fixture"
            );
        }
    }

    #[test]
    fn identifiers_are_fixed_unique_and_classed() {
        let ids: std::vec::Vec<u16> = Algorithm::ALL.iter().map(|a| a.id()).collect();
        assert_eq!(ids, [0x0101, 0x0102, 0x0201, 0x0301, 0x0302, 0x0401]);
        for algorithm in Algorithm::ALL {
            assert_eq!(Algorithm::from_id(algorithm.id()), Some(algorithm));
            let class = match algorithm.id() >> 8 {
                1 => Class::Signature,
                2 => Class::Kem,
                3 => Class::KeyExchange,
                4 => Class::Hash,
                other => panic!("class byte {other}"),
            };
            assert_eq!(algorithm.class(), class);
        }
        let post_quantum: std::vec::Vec<Algorithm> = Algorithm::ALL
            .into_iter()
            .filter(|a| a.post_quantum())
            .collect();
        assert_eq!(
            post_quantum,
            [
                Algorithm::MlDsa87,
                Algorithm::MlKem768,
                Algorithm::X25519MlKem768,
                Algorithm::Sha512
            ]
        );
    }

    /// Every identifier but the six named ones is refused, and so is every
    /// other version and every non-zero reserved byte. Nothing is read as a
    /// default.
    #[test]
    fn everything_else_is_refused() {
        let mut known = 0;
        for id in 0..=u16::MAX {
            let [lo, hi] = id.to_le_bytes();
            match SuiteTag::decode(&[1, 0, lo, hi]) {
                Ok(tag) => {
                    assert_eq!(tag.algorithm.id(), id);
                    known += 1;
                }
                Err(e) => assert_eq!(e, TagError::UnknownAlgorithm(id)),
            }
        }
        assert_eq!(known, 6);
        assert_eq!(
            SuiteTag::decode(&[1, 0, 0, 0]),
            Err(TagError::UnknownAlgorithm(0))
        );

        for version in (0..=u8::MAX).filter(|v| *v != REGISTRY_VERSION) {
            assert_eq!(
                SuiteTag::decode(&[version, 0, 0x02, 0x01]),
                Err(TagError::Version(version))
            );
        }
        for reserved in 1..=u8::MAX {
            assert_eq!(
                SuiteTag::decode(&[1, reserved, 0x02, 0x01]),
                Err(TagError::Reserved(reserved))
            );
        }
        // The identifier is little-endian: the swapped bytes are not ML-DSA-87.
        assert_eq!(
            SuiteTag::decode(&[1, 0, 0x01, 0x02]).unwrap().algorithm,
            Algorithm::MlKem768
        );

        for bytes in [
            &[][..],
            &[1],
            &[1, 0, 2],
            &[1, 0, 2, 1, 0],
            &[1, 0, 2, 1, 1, 0, 2, 1],
        ] {
            assert_eq!(SuiteTag::decode(bytes), Err(TagError::Length));
        }
    }
}
