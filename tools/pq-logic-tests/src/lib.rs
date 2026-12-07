// SPDX-License-Identifier: MPL-2.0
//! Host tests for `userland/pq-core` (OT-129 rung 0b).
//!
//! - `kat_mlkem`, `kat_mldsa`: every ML-KEM-768 and ML-DSA-87 case in the
//!   pinned NIST ACVP files (`third_party/acvp-vectors`).
//! - `negatives`: altered ciphertexts, signatures, keys, contexts and lengths.
//! - `entropy`: a failing random source fails the operation.
//! - `layout_oracle`: the stored and sent encodings, decoded by code written
//!   here from FIPS 203 and FIPS 204, with hand-laid bytes.
//! - `differential`: pq-core against a second implementation.
//! - `secret`: `Secret`'s constructors, and that no library source builds a
//!   secret from an array by value.
//! - `stack`: the stack each operation uses, against pq-core's constants.
//! - `inventory`: pq-core's dependency closure against its checked-in list.

#[cfg(test)]
mod common;
#[cfg(test)]
mod differential;
#[cfg(test)]
mod entropy;
#[cfg(test)]
mod inventory;
#[cfg(test)]
mod kat_mldsa;
#[cfg(test)]
mod kat_mlkem;
#[cfg(test)]
mod layout_oracle;
#[cfg(test)]
mod negatives;
#[cfg(test)]
mod secret;
#[cfg(test)]
mod stack;
