// SPDX-License-Identifier: MPL-2.0
//! Which CPU this is, from CPUID alone: no local APIC register, no MSR, no
//! GS. It works from the first instruction after trap install, before the
//! boot CPU's APIC is set up (OT-134 note 22.3, relay 1070 item 3).

use core::sync::atomic::{AtomicU32, Ordering};

/// CPUs the registration table can hold (`per_cpu::MAX_CPUS`; the kernel
/// asserts the two are equal).
pub const MAX_CPUS: usize = 64;

/// The identity from CPUID's answers: leaf `0xB`'s x2APIC id when that leaf
/// exists and is populated (a non-zero logical-processor count in
/// `EBX[15:0]`), otherwise leaf 1's initial APIC id. The same rule as
/// `progress_logic::panic_cpu_id`, which the panic's claim uses; a host test
/// holds the two equal.
pub const fn id_from_cpuid(max_leaf: u32, leaf_b_ebx: u32, leaf_b_edx: u32, leaf1_ebx: u32) -> u32 {
    if max_leaf >= 0xb && leaf_b_ebx & 0xffff != 0 {
        leaf_b_edx
    } else {
        leaf1_ebx >> 24
    }
}

/// This CPU's identity.
#[cfg(target_arch = "x86_64")]
#[inline(never)]
pub fn apic_id() -> u32 {
    use core::arch::x86_64::{__cpuid, __cpuid_count};
    let max_leaf = __cpuid(0).eax;
    let (leaf_b_ebx, leaf_b_edx) = if max_leaf >= 0xb {
        let leaf_b = __cpuid_count(0xb, 0);
        (leaf_b.ebx, leaf_b.edx)
    } else {
        (0, 0)
    };
    id_from_cpuid(max_leaf, leaf_b_ebx, leaf_b_edx, __cpuid(1).ebx)
}

/// The slot of the CPU whose registered id is `id`: at most [`MAX_CPUS`]
/// loads, in order, no lock. `MAX_CPUS` when no entry matches (a CPU not
/// yet registered, or unknown).
#[inline(never)]
pub fn lookup(table: &[AtomicU32; MAX_CPUS], id: u32) -> usize {
    let mut slot = 0;
    while slot < MAX_CPUS {
        if table[slot & (MAX_CPUS - 1)].load(Ordering::Acquire) == id {
            return slot;
        }
        slot += 1;
    }
    MAX_CPUS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_prefers_a_populated_leaf_b() {
        assert_eq!(id_from_cpuid(0xb, 1, 0x1234, 0xab00_0000), 0x1234);
        assert_eq!(id_from_cpuid(0x1f, 0xffff_0002, 7, 0), 7);
    }

    #[test]
    fn identity_falls_back_to_leaf_one() {
        // Leaf 0xB absent, or present and empty.
        assert_eq!(id_from_cpuid(0xa, 1, 0x1234, 0xab00_0000), 0xab);
        assert_eq!(id_from_cpuid(0xb, 0xffff_0000, 0x1234, 0xab00_0000), 0xab);
    }

    #[test]
    fn lookup_finds_the_first_match_or_reports_none() {
        let table = [const { AtomicU32::new(u32::MAX) }; MAX_CPUS];
        assert_eq!(lookup(&table, 3), MAX_CPUS);
        table[5].store(3, Ordering::Release);
        table[9].store(3, Ordering::Release);
        assert_eq!(lookup(&table, 3), 5);
        table[63].store(8, Ordering::Release);
        assert_eq!(lookup(&table, 8), 63);
    }
}
