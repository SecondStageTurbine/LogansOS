// SPDX-License-Identifier: MPL-2.0
//! The signed-manifest contract (OT-129 rung 2a).
//!
//! Two signed objects, in one envelope ([`envelope`]):
//! - **root metadata** ([`root`]): which key pair is the root, and which key
//!   pair may sign releases;
//! - **a release manifest** ([`release`]): exactly which bytes make up a
//!   release, for which product, and where it sits in the order of releases.
//!
//! Every object is signed by **Ed25519 and ML-DSA-87, both required**. There
//! is no mode with one signature, no unsigned mode, and the verifier does not
//! say which signature failed.
//!
//! The byte layouts are in `docs/THINK-2026-12-05-ot129-2a-signed-manifest.md`
//! and are pinned by hand-laid fixtures in `tools/signed-manifest-tests`.
//! Every valid object has exactly one encoding: integers are little-endian
//! and fixed-width, nothing is optional, and a decoder refuses padding,
//! trailing bytes, unknown identifiers and anything that would re-encode
//! differently.
//!
//! ML-DSA-87 verification needs more stack than a userland main thread has.
//! Every function here that checks a signature takes the calling thread's
//! [`StackBounds`] and returns [`Error::StackTooSmall`], before reading the
//! object, when less than [`pq_core::mldsa87::STACK_BYTES_VERIFY`] is left.
//!
//! No image links this crate yet. Admission at install and boot is rung 2b.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

// The serial-backend pin (plan section 5). `ed25519-dalek` takes its
// arithmetic from `curve25519-dalek`, which otherwise picks a SIMD backend by
// CPU, at build time and again at run time. Every image pins the serial one in
// its `.cargo/config.toml`; that flag reaches this crate too, so a build for an
// image target without it stops here. Host builds (the signer, the tests) are
// exempt: they don't run on the device.
#[cfg(all(
    any(target_os = "none", target_os = "neoplutarch"),
    not(curve25519_dalek_backend = "serial")
))]
compile_error!(
    "signed-manifest-core: this image is built without \
     `--cfg curve25519_dalek_backend=\"serial\"`. Add it to the image's \
     .cargo/config.toml rustflags (tools/xtask/src/serial_pin_tests.rs)."
);

pub mod admit;
pub mod envelope;
pub mod fresh;
pub mod keys;
pub mod release;
pub mod root;
#[cfg(feature = "sign")]
pub mod sign;
pub mod trust;
pub mod verify;
mod wire;

pub use pq_core::mldsa87::StackBounds;

/// Why an object was refused. One value per rule, so a caller can log the
/// rule; none says which of the two signatures failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// Not a well-formed object: a wrong length, magic, reserved byte,
    /// ordering, character, count, or bytes left over.
    Malformed,
    /// An envelope version, suite tag or artifact kind this code does not
    /// know. Never read as a default.
    Unsupported,
    /// The object's role is not the one asked for.
    WrongRole,
    /// A key identifier is not the expected key's, or a signature does not
    /// verify. Both signatures are always checked.
    BadSignature,
    /// A step of the root chain breaks a rule: a version gap, a field that
    /// went down, or a release key change without a new key version.
    RootChain,
    /// The manifest is not signed by the release pair the trusted root
    /// authorises, or names a release key version that root has retired.
    UntrustedReleaseKey,
    /// The sequence number is not above the installed one under the same
    /// release key version, or the release key version is below the
    /// installed one.
    Rollback,
    /// The installed release is older than this one may be applied over;
    /// or the release is the first under a new release key version and
    /// names a release it must be applied over, which it may not.
    TooOldToUpgrade,
    /// The manifest's policy epoch is not its root's, or the root's is
    /// below the one the device has reached.
    PolicyEpoch,
    /// The release's kernel was built against a root newer than the one the
    /// manifest is verified under.
    KernelRoot,
    /// The product or the platform is not this device's.
    WrongDevice,
    /// The manifest's expiry time has passed.
    Expired,
    /// Boot check: the manifest object in the slot is not the one the
    /// record holds the SHA-512 of. Checked before anything else.
    NotTheAdmittedManifest,
    /// Boot check: the release's kernel was built against another root
    /// version than the running kernel's compiled anchor.
    NotThisKernel,
    /// No artifact with that kind and name is in the manifest.
    UnknownArtifact,
    /// The artifact's length or digest is not the manifest's.
    ArtifactMismatch,
    /// The calling thread has too little stack left to verify an ML-DSA-87
    /// signature. Nothing was checked. This is never reported as a bad
    /// signature.
    StackTooSmall,
}
