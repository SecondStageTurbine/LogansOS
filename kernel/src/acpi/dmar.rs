// SPDX-License-Identifier: MPL-2.0
//! Kernel-side DMAR table interpretation — Phase 7.5 BUILD-V (ISC-1). Wraps the
//! pure, host-oracle'd `dmar_logic` walk into a `DmarInfo` the VT-d driver
//! consumes: the remapping-unit register bases, the RMRR reserved-memory
//! regions to identity-map, and the host address width.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(feature = "vtd")]
use super::dmar_logic::rmrr_segment;
use super::dmar_logic::{
    DMAR_TYPE_DRHD, DMAR_TYPE_RMRR, DmarStructs, device_scopes, dmar_flags, dmar_host_addr_width,
    drhd_include_pci_all, drhd_register_base, rmrr_base_limit,
};
#[cfg(all(feature = "usb-ehci", feature = "vtd"))]
use super::dmar_logic::{DeviceScope, ScopeMatch, scope_match};

/// One device scope, owned: its entry type, start bus and raw path bytes.
#[derive(Clone, Debug)]
pub struct OwnedScope {
    pub entry_type: u8,
    pub start_bus: u8,
    pub path: Vec<u8>,
}

/// The parsed DMAR table: everything BUILD-V needs from firmware.
#[derive(Clone, Debug)]
pub struct DmarInfo {
    /// Host address width in bits (DMAR header field + 1).
    pub host_addr_width: u8,
    /// DMAR header flags (bit 0 = INTR_REMAP — logged, never acted on:
    /// BUILD-V is DMA-remapping-only).
    pub flags: u8,
    /// MMIO register base of each DRHD remapping unit (the `iommu` driver maps
    /// these uncacheable and reads CAP/ECAP from them).
    pub drhd_bases: Vec<u64>,
    /// Per-DRHD INCLUDE_PCI_ALL flag (does the unit cover every device in its
    /// segment). Index-parallel with `drhd_bases`.
    pub drhd_include_all: Vec<bool>,
    /// Reserved-memory regions `[base, limit]` (inclusive) that MUST stay
    /// identity-mapped or their scoped device breaks when translation enables
    /// (V2 — the GPU aperture / USB legacy region is the canary).
    pub rmrrs: Vec<(u64, u64)>,
    /// Each DRHD structure's bytes, header included, index-parallel with
    /// `drhd_bases`: the audio admission check reads its segment and device
    /// scopes.
    #[cfg(any(feature = "audio-hda", feature = "vtd"))]
    pub drhd_structs: Vec<Vec<u8>>,
    /// Each RMRR structure's bytes, header included, so the audio admission
    /// check can read its device scopes.
    #[cfg(feature = "audio-hda")]
    pub rmrr_structs: Vec<Vec<u8>>,
    /// Each RMRR's device scopes, index-parallel with `rmrrs`: the requesters
    /// the region is reserved for (trap E12: a fence domain never maps it).
    pub rmrr_scopes: Vec<Vec<OwnedScope>>,
    /// Per RMRR, index-parallel with `rmrrs`: whether its scope list was cut
    /// short by an entry the parser could not read
    /// ([`super::dmar_logic::DeviceScopes::malformed`]).
    pub rmrr_scopes_malformed: Vec<bool>,
    /// OT-132: each RMRR's PCI segment, index-parallel with `rmrrs` (the
    /// preflight refuses any but 0).
    #[cfg(feature = "vtd")]
    pub rmrr_segments: Vec<u16>,
}

impl DmarInfo {
    /// Parse a checksum-validated DMAR table. Returns `None` if the table
    /// declares no DRHD remapping unit (nothing for the driver to drive).
    pub fn parse(table: &[u8]) -> Option<Self> {
        let host_addr_width = dmar_host_addr_width(table)?;
        let flags = dmar_flags(table)?;

        let mut drhd_bases = Vec::new();
        let mut drhd_include_all = Vec::new();
        let mut rmrrs = Vec::new();
        #[cfg(any(feature = "audio-hda", feature = "vtd"))]
        let mut drhd_structs = Vec::new();
        #[cfg(feature = "audio-hda")]
        let mut rmrr_structs = Vec::new();
        let mut rmrr_scopes = Vec::new();
        let mut rmrr_scopes_malformed = Vec::new();
        #[cfg(feature = "vtd")]
        let mut rmrr_segments = Vec::new();

        for s in DmarStructs::new(table) {
            match s.kind {
                DMAR_TYPE_DRHD => {
                    if let Some(base) = drhd_register_base(&s) {
                        drhd_bases.push(base);
                        drhd_include_all.push(drhd_include_pci_all(&s).unwrap_or(false));
                        #[cfg(any(feature = "audio-hda", feature = "vtd"))]
                        drhd_structs.push(s.bytes.to_vec());
                    }
                }
                DMAR_TYPE_RMRR => {
                    #[cfg(feature = "audio-hda")]
                    rmrr_structs.push(s.bytes.to_vec());
                    if let Some(region) = rmrr_base_limit(&s) {
                        rmrrs.push(region);
                        let mut scopes = device_scopes(&s);
                        rmrr_scopes.push(
                            scopes
                                .by_ref()
                                .map(|d| OwnedScope {
                                    entry_type: d.entry_type,
                                    start_bus: d.start_bus,
                                    path: d.path.to_vec(),
                                })
                                .collect(),
                        );
                        rmrr_scopes_malformed.push(scopes.malformed());
                        #[cfg(feature = "vtd")]
                        rmrr_segments.push(rmrr_segment(&s).unwrap_or(u16::MAX));
                    }
                }
                _ => {}
            }
        }

        if drhd_bases.is_empty() {
            return None;
        }

        Some(DmarInfo {
            host_addr_width,
            flags,
            drhd_bases,
            drhd_include_all,
            rmrrs,
            #[cfg(any(feature = "audio-hda", feature = "vtd"))]
            drhd_structs,
            #[cfg(feature = "audio-hda")]
            rmrr_structs,
            rmrr_scopes,
            rmrr_scopes_malformed,
            #[cfg(feature = "vtd")]
            rmrr_segments,
        })
    }

    /// The RMRR regions whose device scope names requester `sid` (trap E12).
    /// `secondary_bus(bus, device, function)` reads the bus behind a bridge on
    /// a scope's path.
    ///
    /// `None` when any RMRR's scopes could not be resolved without naming
    /// `sid` ([`ScopeMatch::Unresolved`]: a list cut short, a bridge that
    /// can't be read, a bridge scope): such an RMRR might be reserved for
    /// `sid`, so the caller refuses the requester rather than guess.
    #[cfg(all(feature = "usb-ehci", feature = "vtd"))]
    pub fn rmrrs_for_source_id(
        &self,
        sid: u16,
        mut secondary_bus: impl FnMut(u8, u8, u8) -> Option<u8>,
    ) -> Option<Vec<(u64, u64)>> {
        let mut named = Vec::new();
        for ((region, scopes), &malformed) in self
            .rmrrs
            .iter()
            .zip(self.rmrr_scopes.iter())
            .zip(self.rmrr_scopes_malformed.iter())
        {
            let borrowed = scopes.iter().map(|o| DeviceScope {
                entry_type: o.entry_type,
                start_bus: o.start_bus,
                path: &o.path,
            });
            match scope_match(borrowed, sid, &mut secondary_bus).cut_short(malformed) {
                ScopeMatch::Names => named.push(*region),
                ScopeMatch::Absent => {}
                ScopeMatch::Unresolved => return None,
            }
        }
        Some(named)
    }
}
