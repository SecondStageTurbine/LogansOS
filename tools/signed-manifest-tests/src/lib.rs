// SPDX-License-Identifier: MPL-2.0
//! Host tests for `userland/signed-manifest-core` (OT-129 rung 2a), and the
//! hand-laid byte oracle they share with `examples/fixture-messages.rs`.

pub mod oracle;

#[cfg(test)]
mod admit;
#[cfg(test)]
mod fresh;
#[cfg(test)]
mod inventory;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod trust;
