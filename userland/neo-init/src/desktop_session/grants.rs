// SPDX-License-Identifier: MPL-2.0
//! A0b-2: the seam Seat M's grants view calls
//! (THINK-2026-12-04-arthur-acts-A0b2 §2a). The view draws; the WM's
//! permission code fills the rows and does the revoke.

use arthur_view_core::{Entry, GrantId, RevokeResult};

/// Every grant Arthur holds: one `Grant` row per standing entry in the
/// record (scope `Standing`), then the cap lent now, if any (scope
/// `ThisRequest`). Called once when the view opens; logs
/// `GRANTS fill rows=N standing=S lent=L`.
pub fn grants_list() -> alloc::vec::Vec<Entry> {
    super::permission::hand::rows()
}

/// Revoke the grant `id` names (`GrantId::of` a row), synchronously, from
/// the WM's loop: the lent cap from it first, then its record entry.
pub fn revoke(id: &GrantId) -> RevokeResult {
    super::permission::hand::revoke(id)
}
