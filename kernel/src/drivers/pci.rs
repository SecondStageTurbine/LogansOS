// SPDX-License-Identifier: MPL-2.0
//! Minimal x86 PCI configuration-space walker for Phase 3 storage bring-up.
//!
//! BUILD-1 deliberately supports the conventional CF8/CFC mechanism only.
//! That is enough for QEMU q35 virtio-blk smoke coverage and leaves clean
//! dispatch points for AHCI and NVMe in BUILD-5.

// aarch64/riscv64 tripwire: this module is x86-only by construction — PCI config
// goes through the CF8/CFC PIO mechanism and MSI/MSI-X targets the LAPIC doorbell
// (0xFEE00000). A weak-memory target needs an ECAM (MMIO) config path and a
// GIC-ITS doorbell instead. This is a deliberate, tracked deferral (post-Phase-5),
// not silent debt: see ADR-025 "aarch64 portability debt inventory". The guard
// turns a future non-x86 build into a clear message instead of an opaque
// x86_64-crate import failure.
#[cfg(not(target_arch = "x86_64"))]
compile_error!(
    "drivers::pci is x86-only (CF8/CFC PIO PCI config + LAPIC MSI 0xFEE00000); \
     aarch64/riscv64 need an ECAM + GIC-ITS path — see ADR-025 aarch64 portability debt inventory"
);

use core::ptr::write_volatile;

use alloc::vec::Vec;
use x86_64::instructions::port::Port;
use x86_64::{PhysAddr, VirtAddr};

use crate::serial_println;

const CONFIG_ADDRESS: u16 = 0x0cf8;
const CONFIG_DATA: u16 = 0x0cfc;

const VENDOR_ID_NONE: u16 = 0xffff;
const HEADER_TYPE_MULTI_FUNCTION: u8 = 0x80;
use super::pci_cap_logic::{self as cap_logic, Lookup, extent};

const PCI_CAP_ID_VENDOR_SPECIFIC: u8 = 0x09;
const PCI_CAP_ID_MSI: u8 = 0x05;
const PCI_CAP_ID_MSIX: u8 = 0x11;

const CLASS_MASS_STORAGE: u8 = 0x01;
const CLASS_NETWORK: u8 = 0x02;
#[cfg(feature = "accel-intel")]
const CLASS_DISPLAY: u8 = 0x03;
const SUBCLASS_ETHERNET: u8 = 0x00;
const SUBCLASS_SATA: u8 = 0x06;
const PROGIF_AHCI: u8 = 0x01;
const SUBCLASS_NVM: u8 = 0x08;
const PROGIF_NVME: u8 = 0x02;

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Device {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub vendor_id: u16,
    pub device_id: u16,
    pub revision_id: u8,
    pub prog_if: u8,
    pub subclass: u8,
    pub class_code: u8,
    pub header_type: u8,
}

impl Device {
    pub fn bdf(self) -> (u8, u8, u8) {
        (self.bus, self.device, self.function)
    }

    pub fn class_triplet(self) -> u32 {
        ((self.class_code as u32) << 16) | ((self.subclass as u32) << 8) | self.prog_if as u32
    }
}

/// VT-d domain class for a device (Phase 7.5 BUILD-V). The substrate
/// (GPU/NVMe/AHCI/virtio/host bridges) goes into an identity domain (GPA==HPA,
/// no regression); connectivity devices (USB host controllers + network) go
/// into a fence domain bounded to the DMA arena.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum IommuClass {
    Substrate,
    Connectivity,
    /// OT-63 Slice 5: display/graphics controllers (the iGPU). Placed in the
    /// identity domain at boot (no regression) like the rest of the substrate,
    /// then narrowed to the graphics domain (`narrow_graphics`) when Slice-5
    /// narrowing is enabled — its own translated domain over the graphics arena.
    Display,
}

/// Classify a PCI device for VT-d domain assignment. Connectivity = USB host
/// controllers (class 0x0C subclass 0x03 — xHCI/EHCI/UHCI) and network devices
/// (class 0x02, incl. virtio-net). Display = graphics controllers (class 0x03 —
/// the iGPU). Everything else is substrate.
pub fn iommu_class(dev: Device) -> IommuClass {
    const CLASS_SERIAL_BUS: u8 = 0x0c;
    const SUBCLASS_USB: u8 = 0x03;
    const CLASS_DISPLAY: u8 = 0x03;
    if dev.class_code == CLASS_SERIAL_BUS && dev.subclass == SUBCLASS_USB {
        return IommuClass::Connectivity;
    }
    if dev.class_code == CLASS_NETWORK {
        return IommuClass::Connectivity;
    }
    if dev.class_code == CLASS_DISPLAY {
        return IommuClass::Display;
    }
    IommuClass::Substrate
}

/// Enumerate every PCI function present (full bus/device/function scan over the
/// CF8/CFC mechanism), so the VT-d driver can place each into a translation
/// domain keyed by its source-id. Mirrors `find_by_class`'s walk but collects
/// all devices. (BUILD-V's only caller; the scan is otherwise driver-specific.)
pub fn enumerate_all() -> Vec<Device> {
    let mut devices = Vec::new();
    for bus in 0..=u8::MAX {
        for device in 0..32u8 {
            if config_read_u16(bus, device, 0, 0x00) == VENDOR_ID_NONE {
                continue;
            }
            let header_type = config_read_u8(bus, device, 0, 0x0e);
            let functions = if header_type & HEADER_TYPE_MULTI_FUNCTION != 0 {
                8
            } else {
                1
            };
            for function in 0..functions {
                if let Some(dev) = read_device(bus, device, function) {
                    devices.push(dev);
                }
            }
        }
    }
    devices
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum PciBar {
    Memory32 { base: u64, prefetchable: bool },
    Memory64 { base: u64, prefetchable: bool },
    Io { base: u32 },
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct VirtioPciCap {
    pub cfg_type: u8,
    pub bar: u8,
    pub offset: u32,
    pub length: u32,
    pub notify_off_multiplier: u32,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug, Default)]
pub struct StorageScanSummary {
    pub functions_seen: u32,
    pub virtio_blk_seen: u32,
    pub virtio_blk_probe_ok: u32,
    pub ahci_seen: u32,
    pub ahci_probe_ok: u32,
    pub nvme_seen: u32,
    pub nvme_probe_ok: u32,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug, Default)]
pub struct NetworkScanSummary {
    pub functions_seen: u32,
    pub virtio_net_seen: u32,
    pub virtio_net_probe_ok: u32,
}

#[cfg(feature = "virtio-accel")]
#[derive(Copy, Clone, Eq, PartialEq, Debug, Default)]
pub struct AccelScanSummary {
    pub functions_seen: u32,
    pub virtio_accel_seen: u32,
    pub virtio_accel_probe_ok: u32,
}

#[cfg(feature = "accel-intel")]
#[derive(Copy, Clone, Eq, PartialEq, Debug, Default)]
pub struct IntelGpuScanSummary {
    pub functions_seen: u32,
    pub intel_gpu_seen: u32,
    pub intel_gpu_probe_ok: u32,
}

pub fn scan_storage_devices() -> StorageScanSummary {
    let mut summary = StorageScanSummary::default();
    for bus in 0..=u8::MAX {
        for device in 0..32u8 {
            let vendor = config_read_u16(bus, device, 0, 0x00);
            if vendor == VENDOR_ID_NONE {
                continue;
            }

            let header_type = config_read_u8(bus, device, 0, 0x0e);
            let functions = if header_type & HEADER_TYPE_MULTI_FUNCTION != 0 {
                8
            } else {
                1
            };

            for function in 0..functions {
                if let Some(dev) = read_device(bus, device, function) {
                    summary.functions_seen += 1;
                    match classify_storage(dev) {
                        StorageKind::VirtioBlkModern => {
                            summary.virtio_blk_seen += 1;
                            serial_println!(
                                "[ kernel ] pci: virtio-blk modern {:02x}:{:02x}.{} vendor=0x{:04x} device=0x{:04x}",
                                dev.bus,
                                dev.device,
                                dev.function,
                                dev.vendor_id,
                                dev.device_id
                            );
                            if crate::drivers::block::virtio_blk::probe_pci(dev).is_ok() {
                                summary.virtio_blk_probe_ok += 1;
                            }
                        }
                        StorageKind::VirtioBlkLegacy => {
                            serial_println!(
                                "[ kernel ] pci: refusing legacy virtio-blk {:02x}:{:02x}.{} device=0x{:04x}",
                                dev.bus,
                                dev.device,
                                dev.function,
                                dev.device_id
                            );
                        }
                        StorageKind::AhciForward => {
                            summary.ahci_seen += 1;
                            serial_println!(
                                "[ kernel ] pci: AHCI controller {:02x}:{:02x}.{} vendor=0x{:04x} device=0x{:04x} class=0x{:06x}",
                                dev.bus,
                                dev.device,
                                dev.function,
                                dev.vendor_id,
                                dev.device_id,
                                dev.class_triplet()
                            );
                            if crate::drivers::block::ahci::probe_pci(dev).is_ok() {
                                summary.ahci_probe_ok += 1;
                            }
                        }
                        StorageKind::NvmeForward => {
                            summary.nvme_seen += 1;
                            serial_println!(
                                "[ kernel ] pci: NVMe controller {:02x}:{:02x}.{} vendor=0x{:04x} device=0x{:04x} class=0x{:06x}",
                                dev.bus,
                                dev.device,
                                dev.function,
                                dev.vendor_id,
                                dev.device_id,
                                dev.class_triplet()
                            );
                            if crate::drivers::block::nvme::probe_pci(dev).is_ok() {
                                summary.nvme_probe_ok += 1;
                            }
                        }
                        // Zenbook lane: Intel VMD / RST presents a RAID-class
                        // (0x0104) function and hides the NVMe behind its own
                        // PCI domain. We do not drive VMD, so no disk appears;
                        // say why instead of looking like a failed probe.
                        StorageKind::Other
                            if dev.vendor_id == 0x8086
                                && dev.class_code == CLASS_MASS_STORAGE
                                && dev.subclass == 0x04 =>
                        {
                            serial_println!(
                                "[ kernel ] pci: Intel RAID/VMD controller {:02x}:{:02x}.{} device=0x{:04x} - NVMe behind VMD is not visible (VMD unsupported); no internal disk will be probed",
                                dev.bus,
                                dev.device,
                                dev.function,
                                dev.device_id
                            );
                        }
                        // OT-123 (THINK §3.1 trap T9): any other storage
                        // controller is named, so a photo says why no disk
                        // appeared. About 1 in 10 Lenovo 80E3 units ship with
                        // the FCH SATA in IDE mode (1022:7800, class 01:01:8f),
                        // which we do not drive.
                        StorageKind::Other if dev.class_code == CLASS_MASS_STORAGE => {
                            let hint = match dev.subclass {
                                0x01 => {
                                    "IDE (legacy) mode - not driven; set SATA mode to AHCI in firmware setup"
                                }
                                0x04 => {
                                    "RAID mode - not driven; set SATA mode to AHCI in firmware setup"
                                }
                                0x06 => "SATA, not AHCI prog-if - not driven",
                                _ => "not driven",
                            };
                            serial_println!(
                                "[ kernel ] pci: storage controller {:02x}:{:02x}.{} vendor=0x{:04x} device=0x{:04x} class=0x{:06x}: {}",
                                dev.bus,
                                dev.device,
                                dev.function,
                                dev.vendor_id,
                                dev.device_id,
                                dev.class_triplet(),
                                hint
                            );
                        }
                        StorageKind::Other => {}
                    }
                }
            }
        }
    }
    summary
}

/// Find the first function matching a full class triplet (Phase 7.5: xHCI
/// discovery — class 0x0C, subclass 0x03, prog-if 0x30).
pub fn find_by_class(class_code: u8, subclass: u8, prog_if: u8) -> Option<Device> {
    for bus in 0..=u8::MAX {
        for device in 0..32u8 {
            if config_read_u16(bus, device, 0, 0x00) == VENDOR_ID_NONE {
                continue;
            }
            let header_type = config_read_u8(bus, device, 0, 0x0e);
            let functions = if header_type & HEADER_TYPE_MULTI_FUNCTION != 0 {
                8
            } else {
                1
            };
            for function in 0..functions {
                if let Some(dev) = read_device(bus, device, function)
                    && dev.class_code == class_code
                    && dev.subclass == subclass
                    && dev.prog_if == prog_if
                {
                    return Some(dev);
                }
            }
        }
    }
    None
}

pub fn scan_network_devices() -> NetworkScanSummary {
    let mut summary = NetworkScanSummary::default();
    for bus in 0..=u8::MAX {
        for device in 0..32u8 {
            let vendor = config_read_u16(bus, device, 0, 0x00);
            if vendor == VENDOR_ID_NONE {
                continue;
            }

            let header_type = config_read_u8(bus, device, 0, 0x0e);
            let functions = if header_type & HEADER_TYPE_MULTI_FUNCTION != 0 {
                8
            } else {
                1
            };

            for function in 0..functions {
                if let Some(dev) = read_device(bus, device, function) {
                    summary.functions_seen += 1;
                    match classify_network(dev) {
                        NetworkKind::VirtioNetModern => {
                            summary.virtio_net_seen += 1;
                            serial_println!(
                                "[ kernel ] pci: virtio-net {:02x}:{:02x}.{} vendor=0x{:04x} device=0x{:04x}",
                                dev.bus,
                                dev.device,
                                dev.function,
                                dev.vendor_id,
                                dev.device_id
                            );
                            if crate::drivers::net::virtio_net::probe_pci(dev).is_ok() {
                                summary.virtio_net_probe_ok += 1;
                            }
                        }
                        NetworkKind::VirtioNetLegacy => {
                            serial_println!(
                                "[ kernel ] pci: refusing legacy virtio-net {:02x}:{:02x}.{} device=0x{:04x}",
                                dev.bus,
                                dev.device,
                                dev.function,
                                dev.device_id
                            );
                        }
                        NetworkKind::Other => {}
                    }
                }
            }
        }
    }
    summary
}

#[cfg(feature = "virtio-accel")]
pub fn scan_accel_devices() -> AccelScanSummary {
    let mut summary = AccelScanSummary::default();
    for bus in 0..=u8::MAX {
        for device in 0..32u8 {
            let vendor = config_read_u16(bus, device, 0, 0x00);
            if vendor == VENDOR_ID_NONE {
                continue;
            }

            let header_type = config_read_u8(bus, device, 0, 0x0e);
            let functions = if header_type & HEADER_TYPE_MULTI_FUNCTION != 0 {
                8
            } else {
                1
            };

            for function in 0..functions {
                if let Some(dev) = read_device(bus, device, function) {
                    summary.functions_seen += 1;
                    match classify_accel(dev) {
                        AccelKind::VirtioAccelModern => {
                            summary.virtio_accel_seen += 1;
                            serial_println!(
                                "[ kernel ] pci: virtio-accel modern {:02x}:{:02x}.{} vendor=0x{:04x} device=0x{:04x}",
                                dev.bus,
                                dev.device,
                                dev.function,
                                dev.vendor_id,
                                dev.device_id
                            );
                            match crate::drivers::accel::virtio_accel::probe_pci(dev) {
                                Ok(()) => summary.virtio_accel_probe_ok += 1,
                                Err(err) => {
                                    serial_println!(
                                        "[ kernel ] pci: virtio-accel probe failed {:02x}:{:02x}.{} err={:?}",
                                        dev.bus,
                                        dev.device,
                                        dev.function,
                                        err
                                    );
                                }
                            }
                        }
                        AccelKind::Other => {}
                    }
                }
            }
        }
    }
    summary
}

#[cfg(feature = "accel-intel")]
pub fn scan_intel_gpu_devices() -> IntelGpuScanSummary {
    let mut summary = IntelGpuScanSummary::default();
    for bus in 0..=u8::MAX {
        for device in 0..32u8 {
            let vendor = config_read_u16(bus, device, 0, 0x00);
            if vendor == VENDOR_ID_NONE {
                continue;
            }

            let header_type = config_read_u8(bus, device, 0, 0x0e);
            let functions = if header_type & HEADER_TYPE_MULTI_FUNCTION != 0 {
                8
            } else {
                1
            };

            for function in 0..functions {
                if let Some(dev) = read_device(bus, device, function) {
                    summary.functions_seen += 1;
                    if classify_intel_gpu(dev) == IntelGpuKind::Gen9IgpuCandidate {
                        summary.intel_gpu_seen += 1;
                        serial_println!(
                            // `rev` matters on Skylake specifically: i915 gates
                            // several Gen9 workarounds on the graphics stepping
                            // (e.g. WaInPlaceDecompressionHang on SKL A0..H0), so a
                            // stepping-attributable failure is undiagnosable without
                            // it. Cheap to log, impossible to recover after the fact.
                            "[ kernel ] pci: Intel Gen9 iGPU candidate {:02x}:{:02x}.{} vendor=0x{:04x} device=0x{:04x} rev=0x{:02x} class=0x{:06x}",
                            dev.bus,
                            dev.device,
                            dev.function,
                            dev.vendor_id,
                            dev.device_id,
                            dev.revision_id,
                            dev.class_triplet()
                        );
                        match crate::drivers::accel::accel_intel::probe_pci(dev) {
                            Ok(()) => summary.intel_gpu_probe_ok += 1,
                            Err(err) => {
                                serial_println!(
                                    "[ kernel ] pci: Intel Gen9 probe failed {:02x}:{:02x}.{} err={:?}",
                                    dev.bus,
                                    dev.device,
                                    dev.function,
                                    err
                                );
                            }
                        }
                    } else if dev.vendor_id == 0x8086 && dev.class_code == CLASS_DISPLAY {
                        // An Intel display device the allowlist REJECTED. Without
                        // this line a scan on unfamiliar silicon reports only
                        // `candidates=0` and the run is not self-diagnosing: the
                        // M710q's first Slice-4 attempt failed exactly this way and
                        // the device ID had to be recovered by hand afterwards.
                        // Naming the rejected ID makes the next unknown-SKU box a
                        // one-line diagnosis instead of another blind iteration.
                        serial_println!(
                            "[ kernel ] pci: Intel display device NOT in the Gen9 accel allowlist {:02x}:{:02x}.{} vendor=0x{:04x} device=0x{:04x} rev=0x{:02x} class=0x{:06x}",
                            dev.bus,
                            dev.device,
                            dev.function,
                            dev.vendor_id,
                            dev.device_id,
                            dev.revision_id,
                            dev.class_triplet()
                        );
                    }
                }
            }
        }
    }
    summary
}

pub fn for_each_virtio_vendor_cap<F>(dev: Device, mut f: F)
where
    F: FnMut(VirtioPciCap),
{
    let status = config_read_u16(dev.bus, dev.device, dev.function, 0x06);
    cap_logic::for_each_capability(
        status,
        |off| config_read_u8(dev.bus, dev.device, dev.function, off),
        PCI_CAP_ID_VENDOR_SPECIFIC,
        |ptr| {
            // `ptr <= 0xfc`, so the length byte at +2 is inside configuration
            // space; the fields it announces are checked before they are read.
            let cap_len = config_read_u8(dev.bus, dev.device, dev.function, ptr + 2);
            let Some(span) = cap_logic::virtio_cap_extent(cap_len) else {
                return;
            };
            if !cap_logic::fits(ptr, span) {
                log_out_of_range(dev, PCI_CAP_ID_VENDOR_SPECIFIC, ptr, span);
                return;
            }
            let cfg_type = config_read_u8(dev.bus, dev.device, dev.function, ptr + 3);
            let bar = config_read_u8(dev.bus, dev.device, dev.function, ptr + 4);
            let offset = config_read_u32(dev.bus, dev.device, dev.function, ptr + 8);
            let length = config_read_u32(dev.bus, dev.device, dev.function, ptr + 12);
            let notify_off_multiplier = if span >= 20 {
                config_read_u32(dev.bus, dev.device, dev.function, ptr + 16)
            } else {
                0
            };
            f(VirtioPciCap {
                cfg_type,
                bar,
                offset,
                length,
                notify_off_multiplier,
            });
        },
    );
}

pub fn bar(dev: Device, index: u8) -> Option<PciBar> {
    if index >= 6 {
        return None;
    }
    let offset = 0x10 + index * 4;
    let low = config_read_u32(dev.bus, dev.device, dev.function, offset);
    if low == 0 {
        return None;
    }
    if low & 0x1 != 0 {
        return Some(PciBar::Io { base: low & !0x3 });
    }

    let prefetchable = low & 0x8 != 0;
    let mem_type = (low >> 1) & 0x3;
    let base_low = (low & 0xffff_fff0) as u64;
    match mem_type {
        0x0 => Some(PciBar::Memory32 {
            base: base_low,
            prefetchable,
        }),
        0x2 if index < 5 => {
            let high = config_read_u32(dev.bus, dev.device, dev.function, offset + 4) as u64;
            Some(PciBar::Memory64 {
                base: (high << 32) | base_low,
                prefetchable,
            })
        }
        _ => None,
    }
}

/// Probe a memory BAR's advertised size using the architectural
/// write-all-ones / read-back / restore sequence (PCI 3.0 §6.2.5.1). The size
/// is the two's complement of the masked read-back, so a BAR that decodes
/// `N` bytes reads back `!(N-1)` in its address bits.
///
/// Returns `None` for I/O BARs, absent BARs, or a read-back of 0 (BAR
/// unimplemented). 64-bit BARs are probed as their low dword only, which is
/// sufficient for every region this kernel maps (all < 4 GiB in extent).
fn bar_size(dev: Device, bar_index: u8) -> Option<u64> {
    if bar_index >= 6 {
        return None;
    }
    let offset: u8 = 0x10 + bar_index * 4;
    let original = config_read_u32(dev.bus, dev.device, dev.function, offset);
    if original & 0x1 != 0 {
        return None; // I/O BAR — not memory-mappable
    }
    // A 64-bit BAR (type bits [2:1] == 0b10) spans this dword and the next.
    let is_64bit = (original >> 1) & 0x3 == 0x2;
    if is_64bit && bar_index >= 5 {
        return None; // a 64-bit BAR cannot start at the last slot
    }
    let offset_high = offset + 4;
    let original_high = if is_64bit {
        config_read_u32(dev.bus, dev.device, dev.function, offset_high)
    } else {
        0
    };

    // Writing all-ones makes the device decode an enormous range for the
    // duration of the probe. Clear MEMORY/IO decode first so it cannot claim
    // addresses it does not own while the BAR is scratch — every caller here
    // has already enabled decode (and some, bus mastering) by this point.
    const COMMAND: u8 = 0x04;
    const DECODE_BITS: u16 = (1 << 0) | (1 << 1); // I/O | MEMORY
    let command = config_read_u16(dev.bus, dev.device, dev.function, COMMAND);
    config_write_u16(
        dev.bus,
        dev.device,
        dev.function,
        COMMAND,
        command & !DECODE_BITS,
    );

    config_write_u32(dev.bus, dev.device, dev.function, offset, u32::MAX);
    let probed_low = config_read_u32(dev.bus, dev.device, dev.function, offset);
    let probed_high = if is_64bit {
        config_write_u32(dev.bus, dev.device, dev.function, offset_high, u32::MAX);
        config_read_u32(dev.bus, dev.device, dev.function, offset_high)
    } else {
        u32::MAX
    };

    // Restore the BAR, then decode, in that order — the device must never be
    // decoding while its BAR still holds the scratch value.
    config_write_u32(dev.bus, dev.device, dev.function, offset, original);
    if is_64bit {
        config_write_u32(
            dev.bus,
            dev.device,
            dev.function,
            offset_high,
            original_high,
        );
    }
    config_write_u16(dev.bus, dev.device, dev.function, COMMAND, command);

    let mask = ((probed_high as u64) << 32) | ((probed_low & 0xffff_fff0) as u64);
    if mask == 0 {
        return None; // unimplemented BAR
    }
    Some((!mask).wrapping_add(1))
}

/// Map a sub-range of a memory BAR.
///
/// UNCHANGED behaviour, deliberately: six drivers (xhci, ahci, nvme,
/// virtio_blk, virtio_net, virtio_accel) depend on this exact mapping, and at
/// least two of them request more than QEMU's device advertises (`ahci` maps
/// 0x2000 from a 0x1000 ABAR). Adding validation here is a real change with a
/// real blast radius and belongs in its own build — see
/// [`map_bar_region_validated`] for the checked variant the Slice-4 AAG asked
/// for, and the RETURN for the over-mapping finding.
pub fn map_bar_region(dev: Device, bar_index: u8, offset: u32, length: u32) -> Option<VirtAddr> {
    let base = match bar(dev, bar_index)? {
        PciBar::Memory32 { base, .. } | PciBar::Memory64 { base, .. } => base,
        PciBar::Io { .. } => return None,
    };
    let region_phys = base.checked_add(offset as u64)?;
    let len = length.max(1) as u64;
    map_mmio_range(region_phys, len);
    Some(crate::mm::phys_to_virt(PhysAddr::new(region_phys)))
}

/// Map a sub-range of a memory BAR, **refusing** unless `offset + length` fits
/// inside the BAR's advertised size (Slice-4 AAG finding 2, 2026-08-01).
///
/// Without this, a driver mapping more than the device decodes gets MMIO the
/// device does not own, and any downstream in-range offset check proves only
/// "inside the requested mapping", not "inside a real BAR". A BAR whose size
/// cannot be determined is refused rather than assumed large enough.
///
/// Used by the Intel accel probe, where the gap was raised. Not wired into the
/// other six BAR mappings — that is a separate change with its own gate.
#[allow(dead_code)] // consumed by the accel probe
pub fn map_bar_region_validated(
    dev: Device,
    bar_index: u8,
    offset: u32,
    length: u32,
) -> Option<VirtAddr> {
    let size = bar_size(dev, bar_index)?;
    let len = length.max(1) as u64;
    let end = (offset as u64).checked_add(len)?;
    if end > size {
        crate::serial_println!(
            "pci: BAR{} region refused — offset={:#x} len={:#x} exceeds advertised size {:#x} ({:02x}:{:02x}.{})",
            bar_index,
            offset,
            len,
            size,
            dev.bus,
            dev.device,
            dev.function
        );
        return None;
    }
    map_bar_region(dev, bar_index, offset, length)
}

pub fn enable_memory_and_bus_mastering(dev: Device) {
    const PCI_COMMAND_IO: u16 = 1 << 0;
    const PCI_COMMAND_MEMORY: u16 = 1 << 1;
    const PCI_COMMAND_BUS_MASTER: u16 = 1 << 2;

    let command = config_read_u16(dev.bus, dev.device, dev.function, 0x04);
    config_write_u16(
        dev.bus,
        dev.device,
        dev.function,
        0x04,
        command | PCI_COMMAND_IO | PCI_COMMAND_MEMORY | PCI_COMMAND_BUS_MASTER,
    );
}

/// Enable I/O + memory decode **without** granting bus-master (DMA) rights.
///
/// The split half of [`enable_memory_and_bus_mastering`], for a driver that
/// must map and read registers before its DMA containment is proven. MMIO
/// access is host-initiated and cannot reach memory the device does not
/// already own, so it is safe ahead of containment; bus mastering is not.
/// (Slice-4 AAG finding 1: "bus mastering must not precede containment".)
#[allow(dead_code)] // consumed by the containment-gated accel probe
pub fn enable_memory_decode(dev: Device) {
    const PCI_COMMAND_IO: u16 = 1 << 0;
    const PCI_COMMAND_MEMORY: u16 = 1 << 1;

    let command = config_read_u16(dev.bus, dev.device, dev.function, 0x04);
    config_write_u16(
        dev.bus,
        dev.device,
        dev.function,
        0x04,
        command | PCI_COMMAND_IO | PCI_COMMAND_MEMORY,
    );
}

/// Read a device's PCI COMMAND register (offset 0x04).
///
/// Exposed so a scenario can assert **hardware state** rather than trust a
/// code path: the I-14(c) refusal discriminator checks that BUS MASTER
/// (bit 2) is genuinely clear on a device whose probe was refused, which is
/// evidence no amount of control-flow reasoning provides.
#[allow(dead_code)] // gate seam — consumed by the containment-refusal scenario
pub fn command_register_at(bus: u8, device: u8, function: u8) -> u16 {
    config_read_u16(bus, device, function, 0x04)
}

/// PCI COMMAND bit 2 — bus master (DMA) enable.
#[allow(dead_code)] // gate seam
pub const COMMAND_BUS_MASTER: u16 = 1 << 2;

/// Grant bus-master (DMA) rights. Separated from decode enabling so a caller
/// can prove DMA containment (I-14(c)) between the two steps.
#[allow(dead_code)] // consumed by the containment-gated accel probe
pub fn enable_bus_mastering(dev: Device) {
    const PCI_COMMAND_BUS_MASTER: u16 = 1 << 2;

    let command = config_read_u16(dev.bus, dev.device, dev.function, 0x04);
    config_write_u16(
        dev.bus,
        dev.device,
        dev.function,
        0x04,
        command | PCI_COMMAND_BUS_MASTER,
    );
}

pub fn configure_msi_fixed_vector(dev: Device, vector: u8) -> bool {
    let Some(cap) = find_capability(dev, PCI_CAP_ID_MSI, extent::HEADER_AND_CONTROL) else {
        return false;
    };
    // CP-68: the BSP's APIC ID, not a hard-coded 0; refused if it needs more
    // than the 8-bit MSI destination. Every refusal, this one included,
    // silences a source firmware may have left on (`cap_logic::setup_msi`).
    let address = crate::arch::x86_64::apic::msi_address_for_bsp();
    match cap_logic::setup_msi(&mut FnConfig::new(dev), cap, vector, address) {
        Ok(()) => true,
        Err(r) => {
            log_refused_setup(dev, PCI_CAP_ID_MSI, cap, r);
            false
        }
    }
}

/// Turn a function's MSI off (clear MSI Enable in its capability), so it can
/// signal no more messages. Returns whether the bit reads back clear (`true`
/// too when the function has no MSI capability). OT-126: the HD Audio
/// driver's stop and quarantine.
#[cfg(feature = "audio-hda")]
pub fn disable_msi(dev: Device) -> bool {
    let Some(cap) = find_capability(dev, PCI_CAP_ID_MSI, extent::HEADER_AND_CONTROL) else {
        return true;
    };
    let control = config_read_u16(dev.bus, dev.device, dev.function, cap + 2);
    config_write_u16(dev.bus, dev.device, dev.function, cap + 2, control & !1);
    config_read_u16(dev.bus, dev.device, dev.function, cap + 2) & 1 == 0
}

/// Whether a function's MSI Enable bit is set (gate-read).
#[cfg(feature = "audio-hda")]
#[allow(dead_code)] // gate-consumed
pub fn msi_enabled(dev: Device) -> bool {
    find_capability(dev, PCI_CAP_ID_MSI, extent::HEADER_AND_CONTROL)
        .is_some_and(|cap| config_read_u16(dev.bus, dev.device, dev.function, cap + 2) & 1 != 0)
}

pub fn configure_msix_fixed_vector(dev: Device, vector: u8, table_entry: u16) -> bool {
    let Some(cap) = find_capability(dev, PCI_CAP_ID_MSIX, extent::HEADER_AND_CONTROL) else {
        return false;
    };
    // CP-68: as in `configure_msi_fixed_vector`. Every refusal masks the
    // function on its way out (`cap_logic::setup_msix`).
    let address = crate::arch::x86_64::apic::msi_address_for_bsp();
    let mut f = FnConfig::new(dev);
    match cap_logic::setup_msix(&mut f, cap, vector, table_entry, address) {
        Ok(()) => true,
        Err(r) => {
            log_refused_setup(dev, PCI_CAP_ID_MSIX, cap, r);
            false
        }
    }
}

/// One function's configuration registers and its mapped MSI-X table, as
/// the pure setup (`cap_logic::setup_msi` / `setup_msix`) drives them.
struct FnConfig {
    dev: Device,
    table: Option<VirtAddr>,
    table_len: u32,
}

impl FnConfig {
    fn new(dev: Device) -> Self {
        FnConfig {
            dev,
            table: None,
            table_len: 0,
        }
    }
}

impl cap_logic::MsiConfig for FnConfig {
    fn read16(&self, offset: u8) -> u16 {
        config_read_u16(self.dev.bus, self.dev.device, self.dev.function, offset)
    }
    fn write16(&mut self, offset: u8, value: u16) {
        config_write_u16(
            self.dev.bus,
            self.dev.device,
            self.dev.function,
            offset,
            value,
        );
    }
    fn read32(&self, offset: u8) -> u32 {
        config_read_u32(self.dev.bus, self.dev.device, self.dev.function, offset)
    }
    fn write32(&mut self, offset: u8, value: u32) {
        config_write_u32(
            self.dev.bus,
            self.dev.device,
            self.dev.function,
            offset,
            value,
        );
    }
}

impl cap_logic::MsixTable for FnConfig {
    fn map_table(&mut self, bir: u8, offset: u32, len: u32) -> bool {
        self.table = map_bar_region(self.dev, bir, offset, len);
        self.table_len = len;
        self.table.is_some()
    }
    fn table_write32(&mut self, at: usize, value: u32) {
        let Some(base) = self.table else {
            return;
        };
        if at + 4 > self.table_len as usize {
            return;
        }
        // SAFETY: the MSI-X table BAR region was mapped by `map_table`, and
        // `at` is inside the `len` bytes it mapped (checked above; the setup
        // only writes the entry its table size admits).
        unsafe { mmio_write32(base, at, value) };
    }
}

fn map_mmio_range(phys: u64, len: u64) {
    let start = phys & !0xfff;
    let end = (phys + len + 0xfff) & !0xfff;
    let mut cursor = start;
    while cursor < end {
        crate::mm::map_kernel_mmio_page(PhysAddr::new(cursor));
        cursor += 0x1000;
    }
}

unsafe fn mmio_write32(base: VirtAddr, offset: usize, value: u32) {
    unsafe {
        write_volatile((base.as_u64() as usize + offset) as *mut u32, value.to_le());
    }
}

/// PCI Power Management capability ID (PCI PM 1.2 §3.2).
#[cfg(any(
    feature = "xhci-silicon",
    feature = "i2c-hid-touchpad",
    feature = "iwl-be211-probe",
    feature = "rtl8125"
))]
const PCI_CAP_ID_PM: u8 = 0x01;

/// The function's PMCSR (Power Management Control/Status, PM capability +
/// 4), or `None` when it has no PM capability. Zenbook USB input lane.
#[cfg(any(
    feature = "xhci-silicon",
    feature = "i2c-hid-touchpad",
    feature = "iwl-be211-probe"
))]
pub fn power_management_csr(dev: Device) -> Option<u16> {
    let cap = find_capability(dev, PCI_CAP_ID_PM, extent::PM_PMCSR)?;
    Some(config_read_u16(dev.bus, dev.device, dev.function, cap + 4))
}

/// Whether the function lists capability `cap_id` (the USB summary's MSI /
/// MSI-X columns). Zenbook USB input lane.
#[cfg(feature = "xhci-silicon")]
pub fn has_capability(dev: Device, cap_id: u8) -> bool {
    find_capability(dev, cap_id, extent::HEADER_AND_CONTROL).is_some()
}

/// Write the function's PMCSR (no-op without a PM capability). PME_Status
/// is always written 0 ([`cap_logic::pmcsr_write_value`]), so a caller
/// writing back what it read can't clear a pending wake.
#[cfg(any(
    feature = "xhci-silicon",
    feature = "i2c-hid-touchpad",
    feature = "rtl8125"
))]
pub fn write_power_management_csr(dev: Device, value: u16) {
    if let Some(cap) = find_capability(dev, PCI_CAP_ID_PM, extent::PM_PMCSR) {
        config_write_u16(
            dev.bus,
            dev.device,
            dev.function,
            cap + 4,
            cap_logic::pmcsr_write_value(value),
        );
    }
}

/// Read a 16-bit config register of `dev` (the RTL8125 bind: COMMAND, PMCSR,
/// PCIe Link Control; the HD Audio controller; the BE211 identity probe:
/// COMMAND, subsystem). Feature-gated so builds without any are unchanged.
#[cfg(any(
    feature = "rtl8125",
    feature = "audio-hda",
    feature = "iwl-be211-probe"
))]
pub fn config_read16(dev: Device, offset: u8) -> u16 {
    config_read_u16(dev.bus, dev.device, dev.function, offset)
}

/// Write a 16-bit config register of `dev`. See [`config_read16`]. Also the
/// I2C-HID touchpad's command register around its BAR restore, and the
/// BE211 identity probe's memory-decode bit around its CSR reads.
#[cfg(any(
    feature = "rtl8125",
    feature = "i2c-hid-touchpad",
    feature = "audio-hda",
    feature = "iwl-be211-probe"
))]
pub fn config_write16(dev: Device, offset: u8, value: u16) {
    config_write_u16(dev.bus, dev.device, dev.function, offset, value)
}

/// Raw config access by bus, device and function, for EHCI's deferred path
/// (trap E11): it clears bus mastering on companion functions it never claims
/// (E13) and walks a DMAR scope's bridges (E12).
#[cfg(all(feature = "usb-ehci", feature = "vtd"))]
pub fn config_read16_bdf(bus: u8, device: u8, function: u8, offset: u8) -> u16 {
    config_read_u16(bus, device, function, offset)
}

/// See [`config_read16_bdf`].
#[cfg(all(feature = "usb-ehci", feature = "vtd"))]
pub fn config_write16_bdf(bus: u8, device: u8, function: u8, offset: u8, value: u16) {
    config_write_u16(bus, device, function, offset, value)
}

/// See [`config_read16_bdf`]. Also OT-132's RMRR preflight (bridge buses
/// and class codes on a scope's path).
#[cfg(feature = "vtd")]
pub fn config_read32_bdf(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    config_read_u32(bus, device, function, offset)
}

/// The config-space offset of `dev`'s capability `cap_id`, if listed and the
/// `extent` bytes from it the caller will touch lie inside configuration
/// space (`pci_cap_logic::extent`); otherwise absent, with one log line.
#[cfg(any(feature = "rtl8125", feature = "neo-test-audio-hda-off"))]
pub fn capability(dev: Device, cap_id: u8, extent: u8) -> Option<u8> {
    find_capability(dev, cap_id, extent)
}

/// Read a 32-bit config register of `dev` (the I2C-HID touchpad's raw BAR
/// dwords across its D3hot -> D0 transition; EHCI's USBLEGSUP handoff; the
/// BE211 probe's BAR0).
#[cfg(any(
    feature = "i2c-hid-touchpad",
    feature = "neo-test-audio-hda-off",
    feature = "usb-ehci",
    feature = "iwl-be211-probe"
))]
pub fn config_read32(dev: Device, offset: u8) -> u32 {
    config_read_u32(dev.bus, dev.device, dev.function, offset)
}

/// Write a 32-bit config register of `dev`. See [`config_read32`]. Also the
/// BE211 probe's COMMAND write (a dword with a zero STATUS half).
#[cfg(any(
    feature = "i2c-hid-touchpad",
    feature = "usb-ehci",
    feature = "iwl-be211-probe"
))]
pub fn config_write32(dev: Device, offset: u8, value: u32) {
    config_write_u32(dev.bus, dev.device, dev.function, offset, value)
}

/// Write one configuration byte of `dev` with a true 8-bit access (the EHCI
/// handoff's USBLEGSUP semaphore bytes). The caller proves the offset lies
/// inside configuration space.
#[cfg(feature = "usb-ehci")]
pub fn config_write8(dev: Device, offset: u8, value: u8) {
    config_write_u8(dev.bus, dev.device, dev.function, offset, value)
}

/// Map `len` bytes of physical MMIO at `phys` (uncached) and return its
/// virtual address: the I2C-HID touchpad reads a candidate BAR slot before
/// claiming it.
#[cfg(feature = "i2c-hid-bar-assign")]
pub fn map_mmio_for_probe(phys: u64, len: u64) -> VirtAddr {
    map_mmio_range(phys, len);
    crate::mm::phys_to_virt(PhysAddr::new(phys))
}

/// OT-90 P3b-2 (K6): every function with Bus Master Enable set, read before
/// K4 (the scan allocates).
#[cfg(feature = "power-quiesce")]
pub fn bus_masters() -> Vec<Device> {
    const PCI_COMMAND_BUS_MASTER: u16 = 1 << 2;
    enumerate_all()
        .into_iter()
        .filter(|d| {
            config_read_u16(d.bus, d.device, d.function, 0x04) & PCI_COMMAND_BUS_MASTER != 0
        })
        .collect()
}

/// OT-90 P3b-2 (K6): clear Bus Master Enable, so the function can start no
/// more DMA. Config space through CF8/CFC, no lock: K6 runs alone. Returns
/// whether the bit read back clear (Janus's #7 review, item 1): a function
/// that keeps it set, or no longer answers (all ones), isn't confirmed
/// stopped, and K6 then leaves the IOMMU on.
#[cfg(feature = "power-quiesce")]
pub fn clear_bus_master(dev: Device) -> bool {
    const PCI_COMMAND_BUS_MASTER: u16 = 1 << 2;
    let command = config_read_u16(dev.bus, dev.device, dev.function, 0x04);
    config_write_u16(
        dev.bus,
        dev.device,
        dev.function,
        0x04,
        command & !PCI_COMMAND_BUS_MASTER,
    );
    #[cfg(feature = "neo-test-ot90-quiesce-heap-held")]
    if crate::test_harness::ot90_bme_stuck(dev) {
        return false;
    }
    config_read_u16(dev.bus, dev.device, dev.function, 0x04) & PCI_COMMAND_BUS_MASTER == 0
}

/// Clear bus-master (DMA) rights (the I2C-HID touchpad is PIO only).
#[cfg(feature = "i2c-hid-touchpad")]
pub fn disable_bus_mastering(dev: Device) {
    const PCI_COMMAND_BUS_MASTER: u16 = 1 << 2;

    let command = config_read_u16(dev.bus, dev.device, dev.function, 0x04);
    config_write_u16(
        dev.bus,
        dev.device,
        dev.function,
        0x04,
        command & !PCI_COMMAND_BUS_MASTER,
    );
}

/// The function at one address, if anything answers there (the I2C-HID
/// touchpad lane reads only the function its quirk entry names).
#[cfg(feature = "i2c-hid-touchpad")]
pub fn device_at(bus: u8, device: u8, function: u8) -> Option<Device> {
    read_device(bus, device, function)
}

/// The offset of `dev`'s capability `cap_id`, when `extent` bytes from it
/// (all the caller touches) lie inside configuration space. A capability that
/// doesn't fit is treated as absent, with one log line naming the function
/// and the offset.
fn find_capability(dev: Device, cap_id: u8, extent: u8) -> Option<u8> {
    match lookup_capability(dev, cap_id, extent) {
        Lookup::Found(ptr) => Some(ptr),
        Lookup::Absent => None,
        Lookup::OutOfRange { ptr, extent } => {
            log_out_of_range(dev, cap_id, ptr, extent);
            None
        }
    }
}

/// The lookup, without logging (the power-off path, which takes no lock).
fn lookup_capability(dev: Device, cap_id: u8, extent: u8) -> Lookup {
    let status = config_read_u16(dev.bus, dev.device, dev.function, 0x06);
    cap_logic::find_capability(
        status,
        |off| config_read_u8(dev.bus, dev.device, dev.function, off),
        cap_id,
        extent,
    )
}

/// Clear MSI Enable through the control word (`cap_logic::quiet_msi`): the
/// one procedure for the power-off path and (inside `cap_logic::setup_msi`)
/// a refused setup. Takes no lock.
fn quiet_msi_at(bus: u8, device: u8, function: u8, cap: u8) -> cap_logic::Quiet {
    cap_logic::quiet_msi(
        |o| config_read_u16(bus, device, function, o),
        |o, v| config_write_u16(bus, device, function, o, v),
        cap,
    )
}

/// Set the MSI-X Function Mask (`cap_logic::quiet_msix`): the one procedure
/// for the power-off path and (inside `cap_logic::setup_msix`) a refused
/// setup. Takes no lock.
fn quiet_msix_at(bus: u8, device: u8, function: u8, cap: u8) -> cap_logic::Quiet {
    cap_logic::quiet_msix(
        |o| config_read_u16(bus, device, function, o),
        |o, v| config_write_u16(bus, device, function, o, v),
        cap,
    )
}

/// A refused MSI or MSI-X setup, and whether the source was silenced.
fn log_refused_setup(dev: Device, cap_id: u8, ptr: u8, r: cap_logic::Refused) {
    struct Why(cap_logic::Refusal);
    impl core::fmt::Display for Why {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            match self.0 {
                cap_logic::Refusal::OutOfRange { extent } => write!(
                    f,
                    "needs {extent} bytes past the end of config space; treated as absent"
                ),
                cap_logic::Refusal::NoAddress => {
                    f.write_str("setup refused: no MSI address for the BSP")
                }
                cap_logic::Refusal::BadEntry { entry, size } => write!(
                    f,
                    "setup refused: table entry {entry} past a table of {size}"
                ),
                cap_logic::Refusal::TableUnmapped => {
                    f.write_str("setup refused: the table's BAR region could not be mapped")
                }
            }
        }
    }
    crate::serial_println!(
        "[ kernel ] pci: {:02x}:{:02x}.{} capability {:#04x} at {:#04x} {}; was_on={} silenced={}",
        dev.bus,
        dev.device,
        dev.function,
        cap_id,
        ptr,
        Why(r.why),
        u8::from(r.quiet.was_on),
        if r.quiet.quiet { "yes" } else { "NO" }
    );
}

fn log_out_of_range(dev: Device, cap_id: u8, ptr: u8, extent: u8) {
    crate::serial_println!(
        "[ kernel ] pci: {:02x}:{:02x}.{} capability {:#04x} at {:#04x} needs {} bytes past the end of config space; treated as absent",
        dev.bus,
        dev.device,
        dev.function,
        cap_id,
        ptr,
        extent
    );
}

fn read_device(bus: u8, device: u8, function: u8) -> Option<Device> {
    let vendor_id = config_read_u16(bus, device, function, 0x00);
    if vendor_id == VENDOR_ID_NONE {
        return None;
    }
    let device_id = config_read_u16(bus, device, function, 0x02);
    let revision_id = config_read_u8(bus, device, function, 0x08);
    let prog_if = config_read_u8(bus, device, function, 0x09);
    let subclass = config_read_u8(bus, device, function, 0x0a);
    let class_code = config_read_u8(bus, device, function, 0x0b);
    let header_type = config_read_u8(bus, device, function, 0x0e);
    Some(Device {
        bus,
        device,
        function,
        vendor_id,
        device_id,
        revision_id,
        prog_if,
        subclass,
        class_code,
        header_type,
    })
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
enum StorageKind {
    VirtioBlkModern,
    VirtioBlkLegacy,
    AhciForward,
    NvmeForward,
    Other,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
enum NetworkKind {
    VirtioNetModern,
    VirtioNetLegacy,
    Other,
}

#[cfg(feature = "virtio-accel")]
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
enum AccelKind {
    VirtioAccelModern,
    Other,
}

#[cfg(feature = "accel-intel")]
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
enum IntelGpuKind {
    /// A Gen9/Gen9.5 GT2 integrated GPU this build's accel driver binds
    /// (HD 530 Skylake, or UHD 630 Coffee/Comet Lake).
    Gen9IgpuCandidate,
    Other,
}

fn classify_storage(dev: Device) -> StorageKind {
    if dev.vendor_id == crate::drivers::block::virtio_blk::VIRTIO_VENDOR_ID
        && dev.device_id == crate::drivers::block::virtio_blk::VIRTIO_BLK_MODERN_DEVICE_ID
    {
        return StorageKind::VirtioBlkModern;
    }
    if dev.vendor_id == crate::drivers::block::virtio_blk::VIRTIO_VENDOR_ID
        && dev.device_id == crate::drivers::block::virtio_blk::VIRTIO_BLK_LEGACY_DEVICE_ID
    {
        return StorageKind::VirtioBlkLegacy;
    }
    if dev.class_code == CLASS_MASS_STORAGE
        && dev.subclass == SUBCLASS_SATA
        && dev.prog_if == PROGIF_AHCI
    {
        return StorageKind::AhciForward;
    }
    if dev.class_code == CLASS_MASS_STORAGE
        && dev.subclass == SUBCLASS_NVM
        && dev.prog_if == PROGIF_NVME
    {
        return StorageKind::NvmeForward;
    }
    StorageKind::Other
}

#[cfg(feature = "virtio-accel")]
fn classify_accel(dev: Device) -> AccelKind {
    if dev.vendor_id == crate::drivers::accel::virtio_accel::VIRTIO_VENDOR_ID
        && dev.device_id == crate::drivers::accel::virtio_accel::VIRTIO_ACCEL_MODERN_DEVICE_ID
    {
        return AccelKind::VirtioAccelModern;
    }
    AccelKind::Other
}

#[cfg(feature = "accel-intel")]
fn classify_intel_gpu(dev: Device) -> IntelGpuKind {
    if dev.vendor_id == 0x8086
        && dev.class_code == CLASS_DISPLAY
        && crate::drivers::accel::accel_intel::is_supported_gen9_igpu_id(dev.device_id)
    {
        return IntelGpuKind::Gen9IgpuCandidate;
    }
    IntelGpuKind::Other
}

fn classify_network(dev: Device) -> NetworkKind {
    if dev.vendor_id == crate::drivers::net::virtio_net::VIRTIO_VENDOR_ID
        && dev.device_id == crate::drivers::net::virtio_net::VIRTIO_NET_MODERN_DEVICE_ID
    {
        return NetworkKind::VirtioNetModern;
    }
    if dev.vendor_id == crate::drivers::net::virtio_net::VIRTIO_VENDOR_ID
        && dev.device_id == crate::drivers::net::virtio_net::VIRTIO_NET_LEGACY_DEVICE_ID
    {
        return NetworkKind::VirtioNetLegacy;
    }
    if dev.class_code == CLASS_NETWORK && dev.subclass == SUBCLASS_ETHERNET {
        return NetworkKind::Other;
    }
    NetworkKind::Other
}

/// OT-90 P3b, K5's PCI result (review #6 item 3).
#[cfg(feature = "power-stop-cpus")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StopMask {
    /// PCI functions found.
    pub functions: u32,
    /// Functions whose MSI was enabled (now disabled).
    pub msi_disabled: u32,
    /// Functions whose MSI-X was enabled (now function-masked).
    pub msix_masked: u32,
    /// Functions still with MSI enabled or MSI-X unmasked when re-read
    /// (should be 0).
    pub left_on: u32,
}

/// OT-90 P3b, K5: silence every PCI function's interrupts at the source.
/// MSI and MSI-X bypass the I/O APIC, so masking it isn't enough: for each
/// function, MSI Enable is cleared, MSI-X's Function Mask is set (config
/// space only, no table MMIO), and INTx is disabled in the command register.
/// Then each is re-read. Called after K4 with the other CPUs parked (so the
/// CF8/CFC pair has one user) and interrupts off; allocates nothing, maps
/// nothing, takes no lock.
#[cfg(feature = "power-stop-cpus")]
pub fn mask_interrupts_for_stop() -> StopMask {
    const COMMAND_INTX_DISABLE: u16 = 1 << 10;
    let mut out = StopMask::default();
    for bus in 0..=u8::MAX {
        for device in 0..32u8 {
            if config_read_u16(bus, device, 0, 0x00) == VENDOR_ID_NONE {
                continue;
            }
            let functions =
                if config_read_u8(bus, device, 0, 0x0e) & HEADER_TYPE_MULTI_FUNCTION != 0 {
                    8
                } else {
                    1
                };
            for function in 0..functions {
                let Some(dev) = read_device(bus, device, function) else {
                    continue;
                };
                out.functions += 1;
                let command = config_read_u16(bus, device, function, 0x04);
                config_write_u16(bus, device, function, 0x04, command | COMMAND_INTX_DISABLE);
                // No logging here (no lock may be taken); a capability that
                // doesn't fit is left alone, as if absent.
                let msi = lookup_capability(dev, PCI_CAP_ID_MSI, extent::HEADER_AND_CONTROL).ptr();
                let msi_on = msi.is_some_and(|cap| {
                    let q = quiet_msi_at(bus, device, function, cap);
                    out.msi_disabled += u32::from(q.was_on);
                    !q.quiet
                });
                let msix =
                    lookup_capability(dev, PCI_CAP_ID_MSIX, extent::HEADER_AND_CONTROL).ptr();
                let msix_open = msix.is_some_and(|cap| {
                    let q = quiet_msix_at(bus, device, function, cap);
                    out.msix_masked += u32::from(q.was_on);
                    !q.quiet
                });
                if msi_on || msix_open {
                    out.left_on += 1;
                }
            }
        }
    }
    out
}

fn config_read_u8(bus: u8, device: u8, function: u8, offset: u8) -> u8 {
    let value = config_read_u32(bus, device, function, offset);
    ((value >> ((offset & 0x3) * 8)) & 0xff) as u8
}

fn config_read_u16(bus: u8, device: u8, function: u8, offset: u8) -> u16 {
    let value = config_read_u32(bus, device, function, offset);
    ((value >> ((offset & 0x2) * 8)) & 0xffff) as u16
}

fn config_read_u32(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    let address = 0x8000_0000u32
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | ((offset as u32) & 0xfc);
    // SAFETY: CF8/CFC config-space access is serialized by running the scan
    // during boot before concurrent PCI users exist.
    unsafe {
        let mut address_port = Port::<u32>::new(CONFIG_ADDRESS);
        let mut data_port = Port::<u32>::new(CONFIG_DATA);
        address_port.write(address);
        data_port.read()
    }
}

/// Configuration mechanism #1's ports for one function (the true 8- and
/// 16-bit writes, `cap_logic::write_u8` / `write_u16`).
struct Mech1 {
    bus: u8,
    device: u8,
    function: u8,
}
impl cap_logic::ConfigPorts for Mech1 {
    fn select(&mut self, dword_offset: u8) {
        let address = 0x8000_0000u32
            | ((self.bus as u32) << 16)
            | ((self.device as u32) << 11)
            | ((self.function as u32) << 8)
            | (dword_offset as u32);
        // SAFETY: configuration mechanism #1's address port; the same
        // early, single-user discipline as `config_write_u32`.
        unsafe { Port::<u32>::new(CONFIG_ADDRESS).write(address) };
    }
    fn write16(&mut self, byte: u8, value: u16) {
        // SAFETY: a 16-bit access to CONFIG_DATA + 0 or + 2, which
        // mechanism #1 defines for the halfword at that byte of the
        // selected dword.
        unsafe { Port::<u16>::new(CONFIG_DATA + byte as u16).write(value) };
    }
    fn write8(&mut self, byte: u8, value: u8) {
        // SAFETY: an 8-bit access to CONFIG_DATA + 0..=3, which
        // mechanism #1 defines for that byte of the selected dword.
        unsafe { Port::<u8>::new(CONFIG_DATA + byte as u16).write(value) };
    }
}

/// A true 16-bit configuration write (`cap_logic::write_u16`): the other half
/// of the dword is not written, so a write-one-to-clear neighbour (STATUS
/// beside COMMAND) keeps what it recorded. The previous read-modify-write of
/// the whole dword echoed it back and cleared it (relay 747 item 1a).
fn config_write_u16(bus: u8, device: u8, function: u8, offset: u8, value: u16) {
    if let Err(m) = cap_logic::write_u16(
        &mut Mech1 {
            bus,
            device,
            function,
        },
        offset,
        value,
    ) {
        log_misaligned(bus, device, function, m);
    }
}

/// A refused misaligned configuration write (relay 780 item 1). Builds with
/// the power-off path (which writes configuration space with other CPUs
/// stopped) log through the lock-free serial path; the others have no such
/// caller and use the ordinary one.
fn log_misaligned(bus: u8, device: u8, function: u8, m: cap_logic::Misaligned) {
    macro_rules! line {
        ($mac:ident) => {
            crate::$mac!(
                "[ kernel ] pci: {:02x}:{:02x}.{} {}-byte config write at {:#04x} refused: offset not a multiple of its width",
                bus,
                device,
                function,
                m.width,
                m.offset
            )
        };
    }
    #[cfg(any(feature = "neo-test", feature = "power-control"))]
    line!(serial_println_isr);
    #[cfg(not(any(feature = "neo-test", feature = "power-control")))]
    line!(serial_println);
}

/// A true 8-bit configuration write (`cap_logic::write_u8`): the rest of the
/// dword is not written. Feature-gated to its one user, the EHCI handoff.
#[cfg(feature = "usb-ehci")]
fn config_write_u8(bus: u8, device: u8, function: u8, offset: u8, value: u8) {
    cap_logic::write_u8(
        &mut Mech1 {
            bus,
            device,
            function,
        },
        offset,
        value,
    );
}

fn config_write_u32(bus: u8, device: u8, function: u8, offset: u8, value: u32) {
    if let Err(m) = cap_logic::check_aligned(offset, 4) {
        log_misaligned(bus, device, function, m);
        return;
    }
    let address = 0x8000_0000u32
        | ((bus as u32) << 16)
        | ((device as u32) << 11)
        | ((function as u32) << 8)
        | ((offset as u32) & 0xfc);
    // SAFETY: BUILD-1 PCI configuration writes are limited to early device
    // enablement before concurrent PCI users exist.
    unsafe {
        let mut address_port = Port::<u32>::new(CONFIG_ADDRESS);
        let mut data_port = Port::<u32>::new(CONFIG_DATA);
        address_port.write(address);
        data_port.write(value);
    }
}

// ── OT-132: COMMAND and MSI control for the early USB quiesce and the bind ───────

/// COMMAND, read (OT-132).
#[cfg(feature = "vtd")]
pub fn command(dev: Device) -> u16 {
    config_read_u16(dev.bus, dev.device, dev.function, 0x04)
}

/// Write COMMAND as a whole dword with the STATUS half zero (trap R14: a
/// 16-bit read-modify-write would write the write-one-to-clear STATUS bits
/// back and clear them).
#[cfg(feature = "vtd")]
pub fn write_command_dword(dev: Device, command: u16) {
    config_write_u32(dev.bus, dev.device, dev.function, 0x04, command as u32);
}

/// Clear MSI Enable and MSI-X Enable and read both back (OT-132 Q5).
/// Returns `(msi_off, msix_off)`; an absent capability counts as off. The
/// 16-bit write at `cap + 2` replays only the capability's read-only ID and
/// next-pointer half.
#[cfg(feature = "vtd")]
pub fn msi_and_msix_off(dev: Device) -> (bool, bool) {
    let mut out = [true, true];
    for (i, (id, bit)) in [(PCI_CAP_ID_MSI, 1u16), (PCI_CAP_ID_MSIX, 1u16 << 15)]
        .into_iter()
        .enumerate()
    {
        if let Some(cap) = find_capability(dev, id, extent::HEADER_AND_CONTROL) {
            let control = config_read_u16(dev.bus, dev.device, dev.function, cap + 2);
            if control & bit != 0 {
                config_write_u16(dev.bus, dev.device, dev.function, cap + 2, control & !bit);
            }
            out[i] = config_read_u16(dev.bus, dev.device, dev.function, cap + 2) & bit == 0;
        }
    }
    (out[0], out[1])
}
