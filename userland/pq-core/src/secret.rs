// SPDX-License-Identifier: MPL-2.0
//! A fixed-size secret that is wiped when dropped.

use zeroize::Zeroize;

/// `N` secret bytes, wiped on drop. It has no `Clone`, `Debug` shows no
/// content, and it has no `PartialEq`: compare secrets in constant time or
/// not at all.
pub struct Secret<const N: usize>([u8; N]);

impl<const N: usize> Secret<N> {
    /// Take ownership of secret bytes. The caller's own copy is the caller's
    /// to wipe.
    pub fn from_bytes(bytes: [u8; N]) -> Self {
        Self(bytes)
    }

    pub(crate) fn zeroed() -> Self {
        Self([0; N])
    }

    pub(crate) fn as_mut(&mut self) -> &mut [u8; N] {
        &mut self.0
    }

    /// The secret bytes. Treat every copy as key material.
    pub fn as_bytes(&self) -> &[u8; N] {
        &self.0
    }
}

impl<const N: usize> Drop for Secret<N> {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl<const N: usize> core::fmt::Debug for Secret<N> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Secret<{N}>(..)")
    }
}
