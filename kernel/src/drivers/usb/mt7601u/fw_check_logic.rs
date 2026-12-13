// SPDX-License-Identifier: MPL-2.0
//! The MT7601U firmware module check (OT-131, the dongle note §1.3): pure,
//! host-testable, and shared by three consumers that must agree:
//!
//! - the kernel, which checks the staged `/mt7601u-fw` module at boot, before
//!   any USB bring-up, and leaves the driver unregistered on any result but
//!   [`FwCheck::Ok`] (so a bad blob is never uploaded, and a warm dongle is
//!   not bound either);
//! - xtask, which refuses to build a `--wifi-dongle` image unless the blob on
//!   disk passes the same check against the same pin;
//! - the host tests in `tools/ai-ops-tests`.
//!
//! The check is presence, exact length, then SHA-256 against a pin. The digest
//! is passed in as a function, so this file has no crypto dependency of its
//! own.
//!
//! **The two pins.** [`PRODUCT_PIN`] is `mediatek/mt7601u.bin` from
//! `linux-firmware` at `7d1d3d659ed51dc821c846aefa2fff66e988dca2`. [`TEST_PIN`]
//! is a synthetic blob of the same length ([`test_blob_byte`]), used only by
//! the `neo-test-mt7601u-fw-check` QEMU cell. Until J.c. answers the firmware
//! question, no CI job and no published artifact carries the real blob, so the
//! real pin is exercised only by the fetch script and a local build.
//!
//! NO kernel deps.

#![allow(dead_code)] // the host tests and xtask use parts the kernel doesn't

/// What a firmware module must be: its exact length and its SHA-256.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct FwPin {
    pub len: usize,
    pub sha256: [u8; 32],
}

/// The vendor blob: `linux-firmware` `mediatek/mt7601u.bin` at
/// `7d1d3d659ed5` (2026-12-12), version 34 per `WHENCE`. 45,412 bytes,
/// SHA-256 `4511b1d8…7046`.
pub const PRODUCT_PIN: FwPin = FwPin {
    len: 45_412,
    sha256: [
        0x45, 0x11, 0xb1, 0xd8, 0x40, 0xe2, 0x2a, 0xea, 0x2b, 0xf5, 0xfd, 0xca, 0x41, 0x9c, 0x91,
        0xc0, 0xd9, 0x4c, 0xbf, 0xb2, 0x91, 0xb9, 0xac, 0x4f, 0x8b, 0xe6, 0xd9, 0x10, 0x0d, 0x1a,
        0x70, 0x46,
    ],
};

/// The licence that ships beside the blob, whole and verbatim:
/// `LICENSES/LICENCE.ralink-a-mediatek-company-firmware` at the same commit.
/// 2,100 bytes, SHA-256 `8568352b…f508`.
pub const LICENCE_PIN: FwPin = FwPin {
    len: 2_100,
    sha256: [
        0x85, 0x68, 0x35, 0x2b, 0x57, 0xf3, 0x57, 0x4f, 0x9d, 0x5b, 0x27, 0x53, 0xcd, 0xb7, 0xc6,
        0xe5, 0xeb, 0x2b, 0x79, 0xe8, 0x2f, 0xbb, 0x9c, 0x9b, 0xa6, 0x56, 0x69, 0x47, 0x46, 0x7e,
        0xf5, 0x08,
    ],
};

/// The synthetic test blob: [`PRODUCT_PIN`]'s length, bytes from
/// [`test_blob_byte`]. SHA-256 `17157733…944e` (computed independently with
/// Python's `hashlib` and asserted by the host tests against `sha2`).
pub const TEST_PIN: FwPin = FwPin {
    len: PRODUCT_PIN.len,
    sha256: [
        0x17, 0x15, 0x77, 0x33, 0x14, 0xe9, 0x07, 0xeb, 0x42, 0xc1, 0x03, 0x02, 0x9a, 0xb2, 0x3b,
        0x9c, 0x04, 0x4d, 0x43, 0xf9, 0xab, 0x3d, 0x4f, 0x3f, 0xd6, 0x68, 0xc9, 0xb6, 0x94, 0xcf,
        0x94, 0x4e,
    ],
};

/// Byte `i` of the synthetic test blob: a Knuth multiplicative hash, so the
/// blob has no long runs and any one-byte change moves the digest.
pub fn test_blob_byte(i: usize) -> u8 {
    ((i as u32).wrapping_mul(2_654_435_761) >> 13) as u8
}

/// The result of checking one module, in the order the checks run.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum FwCheck {
    /// No module was staged.
    Absent,
    /// Fewer bytes than the pin.
    Short,
    /// More bytes than the pin.
    Long,
    /// The right length, the wrong digest.
    HashMismatch,
    /// The right length and the pinned digest.
    Ok,
}

impl FwCheck {
    /// The word on the boot line `mt7601u: firmware module <word>`.
    pub fn word(self) -> &'static str {
        match self {
            FwCheck::Absent => "absent",
            FwCheck::Short => "short",
            FwCheck::Long => "long",
            FwCheck::HashMismatch => "hash-mismatch",
            FwCheck::Ok => "ok",
        }
    }

    /// Only [`FwCheck::Ok`] lets the driver register.
    pub fn driver_enabled(self) -> bool {
        self == FwCheck::Ok
    }
}

/// Check `module` against `pin`. The digest runs only when the length is
/// exact, so a short or long module costs no hashing.
pub fn check(
    module: Option<&[u8]>,
    pin: &FwPin,
    sha256: impl FnOnce(&[u8]) -> [u8; 32],
) -> FwCheck {
    let Some(bytes) = module else {
        return FwCheck::Absent;
    };
    if bytes.len() < pin.len {
        return FwCheck::Short;
    }
    if bytes.len() > pin.len {
        return FwCheck::Long;
    }
    if sha256(bytes) != pin.sha256 {
        return FwCheck::HashMismatch;
    }
    FwCheck::Ok
}
