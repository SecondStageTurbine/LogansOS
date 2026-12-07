// SPDX-License-Identifier: MPL-2.0
//! A fixed-size secret that is wiped when dropped.

use zeroize::Zeroize;

/// `N` secret bytes, wiped on drop. It has no `Clone`, `Debug` shows no
/// content, and it has no `PartialEq`: compare secrets in constant time or
/// not at all.
pub struct Secret<const N: usize>([u8; N]);

impl<const N: usize> Secret<N> {
    /// Make a secret by writing it in place. `fill` is handed the secret's
    /// own storage, so the bytes are never held in a second array of the
    /// caller's that would be left behind when it is moved in. If `fill`
    /// fails, the partly written secret is dropped, which wipes it, and the
    /// error is returned.
    ///
    /// This removes the copy a caller would make. It cannot remove the
    /// compiler's: a `Secret` returned or passed by value may still be moved,
    /// and the place it was moved from is not wiped. Keep a long-lived secret
    /// in one place, behind a reference.
    pub fn fill_with<E>(fill: impl FnOnce(&mut [u8; N]) -> Result<(), E>) -> Result<Self, E> {
        let mut secret = Self::zeroed();
        fill(&mut secret.0)?;
        Ok(secret)
    }

    /// Make a secret by copying `bytes` in place. The caller's buffer stays
    /// the caller's to wipe.
    pub fn copy_from(bytes: &[u8; N]) -> Self {
        let mut secret = Self::zeroed();
        secret.0.copy_from_slice(bytes);
        secret
    }

    /// Take ownership of an array of secret bytes. **For known-answer tests
    /// only**, where the bytes are public test vectors: the array passed in
    /// is moved, and the place it came from is not wiped. Library and tool
    /// code uses [`Secret::fill_with`] or [`Secret::copy_from`]; a source
    /// guard in `pq-logic-tests` fails on any other use.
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
