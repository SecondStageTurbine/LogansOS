// SPDX-License-Identifier: MPL-2.0
//! Host tests for secret pages (OT-131): the kernel's pure accounting core,
//! path-modded, and a frame-level model of the kernel's release order with a
//! cutoff check at every boundary (`docs/DESIGN-2026-12-13-secret-pages.md`
//! §4, "Host tests").

#[path = "../../../kernel/src/mm/secret_logic.rs"]
pub mod kernel;

#[cfg(test)]
mod model;
#[cfg(test)]
mod tests;
