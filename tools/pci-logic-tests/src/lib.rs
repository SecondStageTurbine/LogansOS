// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/drivers/pci_cap_logic.rs`: the capability walk and
//! the extent checks that keep every `cap + N` inside the 256-byte
//! configuration space (relay 745's finding), and the 16-bit configuration
//! write that must not echo a write-one-to-clear neighbour (relay 747 item 1a),
//! the PMCSR write that must not clear its own PME_Status, the alignment rule
//! for configuration writes, and the MSI/MSI-X setup whose every refusal
//! silences the source (relay 780), and MSI setup turning MSI-X off first.
//!
//! The real module is mounted through `#[path]`, so these tests exercise the
//! exact code the kernel runs, against an in-memory configuration space. The
//! oracle for "well-formed devices are unchanged" is the previous walk,
//! restated below exactly as it stood in `pci.rs` before the fix.

#![allow(dead_code)]

#[path = "../../../kernel/src/drivers/pci_cap_logic.rs"]
mod pci_cap_logic;

#[cfg(test)]
mod tests {
    use super::pci_cap_logic::*;

    const PM: u8 = 0x01;
    const MSI: u8 = 0x05;
    const VENDOR: u8 = 0x09;
    const PCIE: u8 = 0x10;
    const MSIX: u8 = 0x11;
    const STATUS: u16 = STATUS_CAPABILITIES_LIST;

    /// A function's 256-byte configuration space.
    struct Config([u8; 256]);

    impl Config {
        fn new() -> Self {
            Config([0; 256])
        }
        fn read8(&self, off: u8) -> u8 {
            self.0[off as usize]
        }
        /// Point the list at `first`, then chain `(offset, id)` in order.
        fn chain(caps: &[(u8, u8)]) -> Self {
            let mut c = Config::new();
            c.0[CAP_POINTER as usize] = caps.first().map_or(0, |&(o, _)| o);
            for (i, &(off, id)) in caps.iter().enumerate() {
                c.0[off as usize] = id;
                c.0[off as usize + 1] = caps.get(i + 1).map_or(0, |&(o, _)| o);
            }
            c
        }
        fn set16(&mut self, off: usize, v: u16) {
            self.0[off..off + 2].copy_from_slice(&v.to_le_bytes());
        }
    }

    fn find(c: &Config, id: u8, extent: u8) -> Lookup {
        find_capability(STATUS, |o| c.read8(o), id, extent)
    }

    /// The walk as it stood in `pci.rs` before the fix (the oracle).
    fn old_find(status: u16, read8: impl Fn(u8) -> u8, cap_id: u8) -> Option<u8> {
        if status & (1 << 4) == 0 {
            return None;
        }
        let mut ptr = read8(0x34) & !0x03;
        let mut guard = 0u8;
        while ptr >= 0x40 && guard < 48 {
            let current = read8(ptr);
            let next = read8(ptr + 1) & !0x03;
            if current == cap_id {
                return Some(ptr);
            }
            if next == 0 || next == ptr {
                break;
            }
            ptr = next;
            guard += 1;
        }
        None
    }

    #[test]
    fn fits_is_the_256_byte_boundary() {
        assert!(fits(0xfc, 4));
        assert!(!fits(0xfc, 5));
        assert!(fits(0xf8, 8));
        assert!(!fits(0xf9, 8));
        assert!(fits(0x40, 0xc0));
        assert!(!fits(0x40, 0xc1));
        assert!(fits(0xff, 1));
        assert!(!fits(0xff, 2));
    }

    #[test]
    fn extents_cover_every_byte_each_caller_touches() {
        // PM: PMCSR, 16 bits at +4 -> to +6.
        assert_eq!(extent::PM_PMCSR, 6);
        // MSI/MSI-X control, 16 bits at +2 -> to +4.
        assert_eq!(extent::HEADER_AND_CONTROL, 4);
        // MSI-X: the table dword at +4 -> to +8.
        assert_eq!(extent::MSIX_TABLE, 8);
        // PCIe Link Control, 16 bits at +0x10 -> to +0x12.
        assert_eq!(extent::PCIE_LINK_CONTROL, 0x12);
        // MSI (PCI 3.0 §6.8.1): 32-bit data at +8 (2 bytes), mask at +12 (4);
        // 64-bit data at +12 (2), mask at +16 (4).
        let ctl = |is64: bool, mask: bool| (u16::from(is64) << 7) | (u16::from(mask) << 8);
        assert_eq!(msi_extent(ctl(false, false)), 8 + 2);
        assert_eq!(msi_extent(ctl(false, true)), 12 + 4);
        assert_eq!(msi_extent(ctl(true, false)), 12 + 2);
        assert_eq!(msi_extent(ctl(true, true)), 16 + 4);
        // Other control bits (enable, multiple-message fields) don't matter.
        assert_eq!(msi_extent(0x0071), 10);
        // Virtio vendor capability: fields to +16, the multiplier to +20.
        assert_eq!(virtio_cap_extent(15), None);
        assert_eq!(virtio_cap_extent(16), Some(16));
        assert_eq!(virtio_cap_extent(19), Some(16));
        assert_eq!(virtio_cap_extent(20), Some(20));
        assert_eq!(virtio_cap_extent(0xff), Some(20));
    }

    #[test]
    fn a_pm_header_at_0xfc_is_refused() {
        // PMCSR would be 0xfc + 4 = 0x100: past the end (a panic in a checked
        // build, offset 0 -- the vendor ID -- in an unchecked one).
        let c = Config::chain(&[(0x40, MSI), (0xfc, PM)]);
        assert_eq!(
            find(&c, PM, extent::PM_PMCSR),
            Lookup::OutOfRange {
                ptr: 0xfc,
                extent: 6
            }
        );
        assert_eq!(find(&c, PM, extent::PM_PMCSR).ptr(), None);
        // The previous walk returned it.
        assert_eq!(old_find(STATUS, |o| c.read8(o), PM), Some(0xfc));
        // 0xf8 fits exactly (PMCSR is 0xfc..0xfe).
        let c = Config::chain(&[(0xf8, PM)]);
        assert_eq!(find(&c, PM, extent::PM_PMCSR), Lookup::Found(0xf8));
    }

    /// What `configure_msi_fixed_vector` does: the header and control first,
    /// then every field its control word says it will write.
    fn msi_setup_target(c: &Config) -> Option<u8> {
        let cap = find(c, MSI, extent::HEADER_AND_CONTROL).ptr()?;
        let control = u16::from_le_bytes([c.read8(cap + 2), c.read8(cap + 3)]);
        fits(cap, msi_extent(control)).then_some(cap)
    }

    #[test]
    fn an_msi_capability_near_the_top_is_refused_for_setup() {
        for (at, is64, mask, ok) in [
            // 32-bit: data at +8..+10.
            (0xfc, false, false, false),
            (0xf8, false, false, false),
            (0xf4, false, false, true),
            // 32-bit with mask bits: to +16.
            (0xf4, false, true, false),
            (0xf0, false, true, true),
            // 64-bit: data to +14.
            (0xfc, true, false, false),
            (0xf4, true, false, false),
            (0xf0, true, false, true),
            // 64-bit with mask bits: to +20 (0xfc + 8 is COMMAND if it wrapped).
            (0xf0, true, true, false),
            (0xec, true, true, true),
        ] {
            let mut c = Config::chain(&[(at, MSI)]);
            c.set16(
                at as usize + 2,
                (u16::from(is64) << 7) | (u16::from(mask) << 8),
            );
            assert_eq!(
                msi_setup_target(&c).is_some(),
                ok,
                "MSI at {at:#x} 64-bit={is64} mask={mask}"
            );
        }
    }

    #[test]
    fn the_msi_enable_bit_stays_reachable_at_0xfc() {
        // Disabling MSI only touches the control word (+2..+4), which fits at
        // 0xfc: a function there can still be silenced.
        let c = Config::chain(&[(0xfc, MSI)]);
        assert_eq!(
            find(&c, MSI, extent::HEADER_AND_CONTROL),
            Lookup::Found(0xfc)
        );
    }

    #[test]
    fn an_msix_capability_at_0xfc_is_refused() {
        let c = Config::chain(&[(0xfc, MSIX)]);
        assert_eq!(
            find(&c, MSIX, extent::MSIX_TABLE),
            Lookup::OutOfRange {
                ptr: 0xfc,
                extent: 8
            }
        );
        let c = Config::chain(&[(0xf8, MSIX)]);
        assert_eq!(find(&c, MSIX, extent::MSIX_TABLE), Lookup::Found(0xf8));
    }

    #[test]
    fn a_pcie_capability_whose_link_control_would_wrap_is_refused() {
        let c = Config::chain(&[(0xf0, PCIE)]);
        assert_eq!(
            find(&c, PCIE, extent::PCIE_LINK_CONTROL),
            Lookup::OutOfRange {
                ptr: 0xf0,
                extent: 0x12
            }
        );
        let c = Config::chain(&[(0xec, PCIE)]);
        assert_eq!(
            find(&c, PCIE, extent::PCIE_LINK_CONTROL),
            Lookup::Found(0xec)
        );
    }

    #[test]
    fn loops_and_self_pointers_end_the_walk() {
        // 0x40 -> 0x50 -> 0x40 -> ... : the guard ends it.
        let mut c = Config::chain(&[(0x40, PM), (0x50, MSI)]);
        c.0[0x51] = 0x40;
        let mut reads = 0;
        let r = find_capability(
            STATUS,
            |o| {
                reads += 1;
                c.read8(o)
            },
            MSIX,
            4,
        );
        assert_eq!(r, Lookup::Absent);
        assert!(reads <= 1 + 2 * MAX_CAPS as usize, "{reads} reads");
        // A capability that points at itself.
        let mut c = Config::chain(&[(0x60, PM)]);
        c.0[0x61] = 0x60;
        assert_eq!(find(&c, MSI, 4), Lookup::Absent);
        assert_eq!(find(&c, PM, 6), Lookup::Found(0x60));
    }

    #[test]
    fn pointers_below_0x40_and_a_missing_list_find_nothing() {
        // The list pointer itself below the header's end.
        let mut c = Config::new();
        c.0[CAP_POINTER as usize] = 0x30;
        c.0[0x30] = PM;
        assert_eq!(find(&c, PM, 6), Lookup::Absent);
        // A next pointer below 0x40 ends the walk.
        let mut c = Config::chain(&[(0x40, MSI)]);
        c.0[0x41] = 0x3c;
        c.0[0x3c] = PM;
        assert_eq!(find(&c, PM, 6), Lookup::Absent);
        // No capability list in Status.
        let c = Config::chain(&[(0x40, PM)]);
        assert_eq!(find_capability(0, |o| c.read8(o), PM, 6), Lookup::Absent);
        // The low two bits of every pointer are masked, as before.
        let mut c = Config::chain(&[(0x40, MSI), (0x50, PM)]);
        c.0[0x41] = 0x53;
        assert_eq!(find(&c, PM, 6), Lookup::Found(0x50));
    }

    #[test]
    fn the_vendor_walk_visits_every_match_and_skips_none() {
        let c = Config::chain(&[(0x40, VENDOR), (0x50, PM), (0x60, VENDOR), (0xfc, VENDOR)]);
        let mut seen = Vec::new();
        for_each_capability(STATUS, |o| c.read8(o), VENDOR, |p| seen.push(p));
        assert_eq!(seen, [0x40, 0x60, 0xfc]);
        // The caller then checks each one's announced length: 0xfc can't hold
        // even the 16-byte common fields.
        assert!(!fits(0xfc, virtio_cap_extent(16).unwrap()));
        assert!(fits(0x60, virtio_cap_extent(20).unwrap()));
    }

    /// A deterministic generator (SplitMix64) for the equivalence sweep.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    /// A well-formed function: non-overlapping capabilities, each laid out
    /// whole inside configuration space at its real size, chained in a
    /// random order. Returns the space and the MSI control word used.
    fn well_formed(rng: &mut Rng) -> (Config, Vec<(u8, u8)>) {
        // (id, size in bytes): PM 8, PCIe 0x3c, MSI-X 12, vendor 20, MSI by
        // its control word (filled below).
        let mut kinds: Vec<(u8, u8)> = vec![(PM, 8), (PCIE, 0x3c), (MSIX, 12), (VENDOR, 20)];
        let msi_ctl = (rng.below(2) as u16) << 7 | (rng.below(2) as u16) << 8;
        kinds.push((MSI, msi_extent(msi_ctl).next_multiple_of(4)));
        kinds.retain(|_| rng.below(4) != 0);
        // Place them at random aligned offsets without overlap.
        let mut used = [false; 256];
        let mut placed = Vec::new();
        for (id, size) in kinds {
            for _ in 0..64 {
                let at = 0x40 + (rng.below((0x100 - 0x40) / 4) as usize) * 4;
                if at + size as usize > 0x100 || used[at..at + size as usize].iter().any(|&u| u) {
                    continue;
                }
                used[at..at + size as usize]
                    .iter_mut()
                    .for_each(|u| *u = true);
                placed.push((at as u8, id));
                break;
            }
        }
        // Random chain order.
        for i in (1..placed.len()).rev() {
            let j = rng.below(i as u64 + 1) as usize;
            placed.swap(i, j);
        }
        let mut c = Config::chain(&placed);
        if let Some(&(at, _)) = placed.iter().find(|&&(_, id)| id == MSI) {
            c.set16(at as usize + 2, msi_ctl);
        }
        if let Some(&(at, _)) = placed.iter().find(|&&(_, id)| id == VENDOR) {
            c.0[at as usize + 2] = 20;
        }
        (c, placed)
    }

    #[test]
    fn well_formed_functions_get_exactly_the_old_answers() {
        // 20,000 well-formed configuration spaces: for every capability and
        // every extent a caller uses, the new lookup equals the old walk, and
        // the MSI setup's own extent check never refuses.
        let mut rng = Rng(0x5eed_0745);
        let lookups = [
            (PM, extent::PM_PMCSR),
            (MSI, extent::HEADER_AND_CONTROL),
            (MSIX, extent::MSIX_TABLE),
            (MSIX, extent::HEADER_AND_CONTROL),
            (PCIE, extent::PCIE_LINK_CONTROL),
            (VENDOR, 4),
        ];
        let mut found = 0u32;
        for _ in 0..20_000 {
            let (c, _) = well_formed(&mut rng);
            for (id, ext) in lookups {
                let old = old_find(STATUS, |o| c.read8(o), id);
                let new = find(&c, id, ext).ptr();
                assert_eq!(new, old, "id {id:#x} extent {ext}");
                found += u32::from(new.is_some());
            }
            if let Some(at) = old_find(STATUS, |o| c.read8(o), MSI) {
                assert_eq!(msi_setup_target(&c), Some(at), "well-formed MSI refused");
            }
            let mut old_vendor = Vec::new();
            let mut new_vendor = Vec::new();
            // The old vendor walk visited every match in list order too.
            let mut ptr = c.read8(0x34) & !3;
            let mut guard = 0;
            while ptr >= 0x40 && guard < 48 {
                if c.read8(ptr) == VENDOR {
                    old_vendor.push(ptr);
                }
                let next = c.read8(ptr + 1) & !3;
                if next == 0 || next == ptr {
                    break;
                }
                ptr = next;
                guard += 1;
            }
            for_each_capability(STATUS, |o| c.read8(o), VENDOR, |p| new_vendor.push(p));
            assert_eq!(new_vendor, old_vendor);
            for p in new_vendor {
                assert!(fits(p, virtio_cap_extent(c.read8(p + 2)).unwrap()));
            }
        }
        assert!(
            found > 50_000,
            "the sweep found too few capabilities ({found})"
        );
    }

    #[test]
    fn arbitrary_spaces_differ_from_the_old_walk_only_by_refusals() {
        // Random bytes everywhere: the new lookup is the old walk's answer
        // when it fits, and a refusal (never a different offset) when not.
        let mut rng = Rng(0x0bad_cafe);
        for _ in 0..50_000 {
            let mut c = Config::new();
            for b in c.0.iter_mut() {
                *b = rng.next() as u8;
            }
            for (id, ext) in [(PM, 6u8), (MSI, 4), (MSIX, 8), (PCIE, 0x12)] {
                let old = old_find(STATUS, |o| c.read8(o), id);
                match find(&c, id, ext) {
                    Lookup::Found(p) => assert_eq!(Some(p), old),
                    Lookup::Absent => assert_eq!(old, None),
                    Lookup::OutOfRange { ptr, extent } => {
                        assert_eq!(Some(ptr), old);
                        assert!(!fits(ptr, extent));
                    }
                }
            }
        }
    }

    /// A function's COMMAND/STATUS dword and a PCIe Link Control/Status dword,
    /// with hardware write semantics: COMMAND and Link Control are plain
    /// read/write; STATUS bits 15..11 and 8, and Link Status bits 15..14, are
    /// write-one-to-clear (PCI 3.0 §6.2.3; PCIe Base 4.0 §7.5.3.8); the
    /// other STATUS/Link Status bits are read-only.
    struct W1cDevice {
        command: u16,
        status: u16,
        link_control: u16,
        link_status: u16,
        /// The dword the address port selected.
        selected: u8,
    }

    const STATUS_W1C: u16 = 0xf900;
    const LINK_STATUS_W1C: u16 = 0xc000;
    const LINK_DWORD: u8 = 0x60; // a PCIe capability at 0x50: +0x10.

    impl W1cDevice {
        fn new() -> Self {
            W1cDevice {
                command: 0x0006,
                status: 0x8010, // Detected Parity Error recorded, caps list
                link_control: 0x0040,
                link_status: 0x8011, // Link Autonomous Bandwidth Status recorded
                selected: 0,
            }
        }
        fn read32(&self, dword: u8) -> u32 {
            match dword {
                0x04 => u32::from(self.command) | u32::from(self.status) << 16,
                LINK_DWORD => u32::from(self.link_control) | u32::from(self.link_status) << 16,
                _ => 0,
            }
        }
        /// A 32-bit write: both halves are written.
        fn write32(&mut self, dword: u8, v: u32) {
            self.write_half(dword, 0, v as u16);
            self.write_half(dword, 2, (v >> 16) as u16);
        }
        fn write_half(&mut self, dword: u8, byte: u8, v: u16) {
            match (dword, byte) {
                (0x04, 0) => self.command = v,
                (0x04, 2) => self.status &= !(v & STATUS_W1C),
                (LINK_DWORD, 0) => self.link_control = v,
                (LINK_DWORD, 2) => self.link_status &= !(v & LINK_STATUS_W1C),
                _ => {}
            }
        }
    }

    impl ConfigPorts for W1cDevice {
        fn select(&mut self, dword_offset: u8) {
            assert_eq!(dword_offset & 3, 0, "the address port takes a dword");
            self.selected = dword_offset;
        }
        fn write16(&mut self, byte: u8, value: u16) {
            assert!(byte == 0 || byte == 2);
            self.write_half(self.selected, byte, value);
        }
        fn write8(&mut self, _byte: u8, _value: u8) {
            unreachable!("the 16-bit tests write no bytes");
        }
    }

    /// The previous `config_write_u16`: read the dword, replace one half,
    /// write the whole dword back (the oracle for the defect).
    fn old_write_u16(dev: &mut W1cDevice, offset: u8, value: u16) {
        let shift = u32::from(offset & 0x2) * 8;
        let mask = !(0xffffu32 << shift);
        let old = dev.read32(offset & 0xfc);
        dev.write32(offset & 0xfc, (old & mask) | (u32::from(value) << shift));
    }

    #[test]
    fn a_command_write_keeps_status_w1c_bits() {
        // The defect, reproduced: the old read-modify-write echoes STATUS
        // 0x8000 back as a one and clears Detected Parity Error.
        let mut dev = W1cDevice::new();
        old_write_u16(&mut dev, 0x04, 0x0004);
        assert_eq!(dev.command, 0x0004);
        assert_eq!(
            dev.status & 0x8000,
            0,
            "the old write cleared it (the defect)"
        );
        // The fix: a halfword write to COMMAND never touches STATUS.
        let mut dev = W1cDevice::new();
        write_u16(&mut dev, 0x04, 0x0004).unwrap();
        assert_eq!(dev.command, 0x0004);
        assert_eq!(dev.status, 0x8010, "STATUS kept what it recorded");
        // BAR sizing's pair (decode off, then restore) keeps it too.
        write_u16(&mut dev, 0x04, 0x0006).unwrap();
        assert_eq!((dev.command, dev.status), (0x0006, 0x8010));
    }

    #[test]
    fn a_link_control_write_keeps_link_status_w1c_bits() {
        // rtl8125's ASPM-off write: Link Control at the PCIe capability +0x10.
        let mut dev = W1cDevice::new();
        old_write_u16(&mut dev, LINK_DWORD, 0x0040 & !0x3);
        assert_eq!(
            dev.link_status & 0x8000,
            0,
            "the old write cleared it (the defect)"
        );
        let mut dev = W1cDevice::new();
        write_u16(&mut dev, LINK_DWORD, 0x0040 & !0x3).unwrap();
        assert_eq!((dev.link_control, dev.link_status), (0x0040, 0x8011));
    }

    #[test]
    fn the_upper_half_is_written_at_cfc_plus_2_only() {
        // A STATUS-clearing write (an explicit W1C, as a driver would issue)
        // reaches STATUS alone, and COMMAND is untouched.
        let mut dev = W1cDevice::new();
        write_u16(&mut dev, 0x06, 0x8000).unwrap();
        assert_eq!((dev.command, dev.status), (0x0006, 0x0010));
        // The address port always gets the dword, the data port the half.
        let mut dev = W1cDevice::new();
        write_u16(&mut dev, 0x62, 0x4000).unwrap();
        assert_eq!(dev.selected, 0x60);
        assert_eq!(dev.link_control, 0x0040);
    }

    impl Config {
        fn read16(&self, off: u8) -> u16 {
            u16::from_le_bytes([self.0[off as usize], self.0[off as usize + 1]])
        }
    }

    /// Silence through the shared procedure, with the space as the device.
    fn quiet(c: &mut Config, id: u8, cap: u8) -> Quiet {
        let cell = core::cell::RefCell::new(c);
        let read = |o: u8| cell.borrow().read16(o);
        let write = |o: u8, v: u16| cell.borrow_mut().set16(o as usize, v);
        if id == MSI {
            quiet_msi(read, write, cap)
        } else {
            quiet_msix(read, write, cap)
        }
    }

    #[test]
    fn a_refused_msi_at_0xfc_ends_with_enable_clear() {
        // Relay 759 item 6's input: MSI at 0xfc, control 0x0081 (Enable,
        // 64-bit). Setup refuses it (14 bytes don't fit), and the control
        // word (0xfe) is still in range, so it is silenced first.
        let mut c = Config::chain(&[(0xfc, MSI)]);
        c.set16(0xfe, 0x0081);
        let cap = find(&c, MSI, extent::HEADER_AND_CONTROL).ptr().unwrap();
        assert!(
            !fits(cap, msi_extent(c.read16(cap + 2))),
            "setup refuses it"
        );
        let q = quiet(&mut c, MSI, cap);
        assert_eq!(
            q,
            Quiet {
                was_on: true,
                quiet: true
            }
        );
        assert_eq!(c.read16(0xfe), 0x0080, "only MSI Enable changed");
        // The header beside it is untouched.
        assert_eq!((c.read8(0xfc), c.read8(0xfd)), (MSI, 0));
    }

    #[test]
    fn a_refused_msix_at_0xfc_ends_masked() {
        // MSI-X at 0xfc, Enable set, Function Mask clear: the table dword at
        // +4 doesn't fit, so setup refuses it and masks the function.
        let mut c = Config::chain(&[(0xfc, MSIX)]);
        c.set16(0xfe, MSIX_ENABLE | 0x0007);
        let cap = find(&c, MSIX, extent::HEADER_AND_CONTROL).ptr().unwrap();
        assert!(!fits(cap, extent::MSIX_TABLE), "setup refuses it");
        let q = quiet(&mut c, MSIX, cap);
        assert_eq!(
            q,
            Quiet {
                was_on: true,
                quiet: true
            }
        );
        assert_eq!(
            c.read16(0xfe),
            MSIX_ENABLE | MSIX_FUNCTION_MASK | 0x0007,
            "masked; Enable and the table size kept"
        );
    }

    #[test]
    fn a_source_that_was_off_is_left_alone() {
        let mut c = Config::chain(&[(0xfc, MSI)]);
        c.set16(0xfe, 0x0080);
        assert_eq!(
            quiet(&mut c, MSI, 0xfc),
            Quiet {
                was_on: false,
                quiet: true
            }
        );
        assert_eq!(c.read16(0xfe), 0x0080);
        let mut c = Config::chain(&[(0xfc, MSIX)]);
        c.set16(0xfe, 0x0003);
        assert_eq!(
            quiet(&mut c, MSIX, 0xfc),
            Quiet {
                was_on: false,
                quiet: true
            }
        );
        assert_eq!(c.read16(0xfe), 0x0003);
    }

    #[test]
    fn a_source_that_wont_go_quiet_is_reported() {
        // A function whose Enable bit doesn't clear: the read-back says so,
        // and the log line prints silenced=NO.
        let mut c = Config::chain(&[(0xfc, MSI)]);
        c.set16(0xfe, 0x0001);
        let q = quiet_msi(|o| c.read16(o), |_, _| {}, 0xfc);
        assert_eq!(
            q,
            Quiet {
                was_on: true,
                quiet: false
            }
        );
        let q = quiet_msix(|_| MSIX_ENABLE, |_, _| {}, 0xfc);
        assert_eq!(
            q,
            Quiet {
                was_on: true,
                quiet: false
            }
        );
    }

    #[test]
    fn the_control_bits_are_the_specifications() {
        // PCI 3.0 §6.8.1.3 (MSI Enable, bit 0); §6.8.2.3 (MSI-X Enable, bit
        // 15; Function Mask, bit 14).
        assert_eq!(MSI_ENABLE, 0x0001);
        assert_eq!(MSIX_ENABLE, 0x8000);
        assert_eq!(MSIX_FUNCTION_MASK, 0x4000);
    }

    #[test]
    fn a_pmcsr_write_back_keeps_pme_status() {
        // A function in D3hot with a wake pending: PME_En (bit 8) and
        // PME_Status (bit 15, W1C) set. Every caller writes back what it read
        // with the power state cleared (rtl8125, the touchpad, xHCI).
        let read: u16 = 0x8103;
        let mut pmcsr = read;
        let w1c = |reg: &mut u16, v: u16| {
            *reg = (*reg & PMCSR_PME_STATUS & !v) | (v & !PMCSR_PME_STATUS);
        };
        // The defect: writing back the read value clears the pending wake.
        w1c(&mut pmcsr, read & !0x3);
        assert_eq!(pmcsr, 0x0100, "the plain write-back cleared it");
        // The fix: the helper sends PME_Status as 0.
        let mut pmcsr = read;
        w1c(&mut pmcsr, pmcsr_write_value(read & !0x3));
        assert_eq!(pmcsr, 0x8100, "D0, PME_En kept, the wake still pending");
        // Every other bit passes through unchanged.
        for v in [0x0000u16, 0x0003, 0x0108, 0x7fff, 0xffff] {
            assert_eq!(pmcsr_write_value(v), v & 0x7fff);
        }
        assert_eq!(PMCSR_PME_STATUS, 0x8000); // PCI PM 1.2 §3.2.4
    }

    // --- Alignment (relay 780 item 1) ------------------------------------

    /// Ports that record every access.
    #[derive(Default)]
    struct Recorder(Vec<(char, u8, u16)>);

    impl ConfigPorts for Recorder {
        fn select(&mut self, dword_offset: u8) {
            self.0.push(('s', dword_offset, 0));
        }
        fn write16(&mut self, byte: u8, value: u16) {
            self.0.push(('w', byte, value));
        }
        fn write8(&mut self, byte: u8, value: u8) {
            self.0.push(('b', byte, u16::from(value)));
        }
    }

    #[test]
    fn an_odd_16_bit_write_is_refused_before_any_port() {
        // Relay 780's input: 0x05 would select dword 0x04 and write COMMAND.
        for off in [0x01u8, 0x03, 0x05, 0x07, 0x41, 0xff] {
            let mut p = Recorder::default();
            assert_eq!(
                write_u16(&mut p, off, 0x0004),
                Err(Misaligned {
                    offset: off,
                    width: 2
                })
            );
            assert!(p.0.is_empty(), "nothing selected or written at {off:#04x}");
        }
        // Every even offset goes through, to its own half.
        for off in (0u8..=0xfe).step_by(2) {
            let mut p = Recorder::default();
            assert_eq!(write_u16(&mut p, off, 0xabcd), Ok(()));
            assert_eq!(p.0, vec![('s', off & 0xfc, 0), ('w', off & 2, 0xabcd)]);
        }
    }

    #[test]
    fn a_32_bit_write_needs_a_multiple_of_four_and_a_byte_any_offset() {
        for off in 0u8..=0xff {
            assert_eq!(check_aligned(off, 4).is_ok(), off % 4 == 0, "{off:#04x}");
            assert_eq!(check_aligned(off, 2).is_ok(), off % 2 == 0, "{off:#04x}");
            assert_eq!(check_aligned(off, 1), Ok(()), "{off:#04x}");
        }
        assert_eq!(
            check_aligned(0x06, 4),
            Err(Misaligned {
                offset: 0x06,
                width: 4
            })
        );
    }

    // --- Setup refusals (relay 780 item 2) --------------------------------

    /// One recorded configuration write: (offset, width in bytes, value).
    type Write = (u8, u8, u32);

    /// A function for the setup: its configuration space, whether its MSI-X
    /// table BAR maps, and what was mapped and written there.
    struct Fake {
        c: Config,
        maps: bool,
        mapped: Option<(u8, u32, u32)>,
        table: Vec<(usize, u32)>,
        writes: usize,
        /// Every configuration write, in order.
        trace: Vec<Write>,
        /// A control word at this offset whose bit 15 won't change.
        stuck: Option<u8>,
    }

    impl Fake {
        fn new(c: Config) -> Self {
            Fake {
                c,
                maps: true,
                mapped: None,
                table: Vec::new(),
                writes: 0,
                trace: Vec::new(),
                stuck: None,
            }
        }
    }

    impl MsiConfig for Fake {
        fn read16(&self, o: u8) -> u16 {
            self.c.read16(o)
        }
        fn write16(&mut self, o: u8, v: u16) {
            self.writes += 1;
            self.trace.push((o, 2, u32::from(v)));
            let v = if self.stuck == Some(o) {
                (v & 0x7fff) | (self.c.read16(o) & 0x8000)
            } else {
                v
            };
            self.c.set16(o as usize, v);
        }
        fn read32(&self, o: u8) -> u32 {
            u32::from(self.c.read16(o)) | u32::from(self.c.read16(o + 2)) << 16
        }
        fn write32(&mut self, o: u8, v: u32) {
            self.writes += 1;
            self.trace.push((o, 4, v));
            self.c.set16(o as usize, v as u16);
            self.c.set16(o as usize + 2, (v >> 16) as u16);
        }
    }

    impl MsixTable for Fake {
        fn map_table(&mut self, bir: u8, offset: u32, len: u32) -> bool {
            self.mapped = Some((bir, offset, len));
            self.maps
        }
        fn table_write32(&mut self, at: usize, v: u32) {
            self.table.push((at, v));
        }
    }

    const ADDR: Option<u32> = Some(0xfee0_0000);
    const SILENCED: Quiet = Quiet {
        was_on: true,
        quiet: true,
    };

    /// Each refusal writes only the control word (the silencing), once.
    fn assert_only_silenced(f: &Fake) {
        assert_eq!(f.writes, 1, "one write: the control word");
        assert_eq!(f.trace.len(), 1);
        assert_eq!(f.trace[0].1, 2, "a 16-bit write");
        assert!(f.table.is_empty(), "the table is untouched");
    }

    #[test]
    fn msi_refused_out_of_range_is_silenced() {
        // 64-bit with mask bits at 0xf0: 20 bytes, to 0x104.
        let mut f = Fake::new(Config::chain(&[(0xf0, MSI)]));
        f.c.set16(0xf2, 0x0181);
        let r = setup_msi(&mut f, 0xf0, None, 0x40, ADDR).result;
        assert_eq!(
            r,
            Err(Refused {
                why: Refusal::OutOfRange { extent: 20 },
                quiet: SILENCED
            })
        );
        assert_eq!(f.c.read16(0xf2), 0x0180);
        assert_only_silenced(&f);
    }

    #[test]
    fn msi_refused_for_no_address_is_silenced() {
        let mut f = Fake::new(Config::chain(&[(0x50, MSI)]));
        f.c.set16(0x52, 0x0081);
        let r = setup_msi(&mut f, 0x50, None, 0x40, None).result;
        assert_eq!(
            r,
            Err(Refused {
                why: Refusal::NoAddress,
                quiet: SILENCED
            })
        );
        assert_eq!(f.c.read16(0x52), 0x0080);
        assert_eq!(f.c.read16(0x54), 0, "no address written");
        assert_only_silenced(&f);
        // A source that was off: left alone, reported quiet, nothing written.
        let mut f = Fake::new(Config::chain(&[(0x50, MSI)]));
        let r = setup_msi(&mut f, 0x50, None, 0x40, None).result;
        assert_eq!(
            r.unwrap_err().quiet,
            Quiet {
                was_on: false,
                quiet: true
            }
        );
        assert_eq!(f.writes, 0);
    }

    #[test]
    fn msi_setup_programs_and_enables() {
        // 64-bit, no mask bits, Multiple Message Enable left at 0b010 by
        // firmware: cleared to one message.
        let mut f = Fake::new(Config::chain(&[(0x50, MSI)]));
        f.c.set16(0x52, 0x00a0);
        assert_eq!(
            setup_msi(&mut f, 0x50, None, 0x41, ADDR),
            MsiSetup {
                msix: MsixBefore::None,
                result: Ok(())
            }
        );
        assert_eq!(f.read32(0x54), 0xfee0_0000);
        assert_eq!(f.read32(0x58), 0);
        assert_eq!(f.c.read16(0x5c), 0x0041);
        assert_eq!(f.c.read16(0x52), 0x0081);
        // The exact writes, in the previous code's order (address, upper
        // address, data, then control), so the move into pci_cap_logic is
        // pinned, not only read.
        assert_eq!(
            f.trace,
            vec![
                (0x54, 4, 0xfee0_0000),
                (0x58, 4, 0),
                (0x5c, 2, 0x41),
                (0x52, 2, 0x0081),
            ]
        );
    }

    #[test]
    fn msi_setup_writes_the_previous_trace_in_every_form() {
        // The four MSI forms, each against the previous code's sequence:
        // address at +4; then for 64-bit the upper address at +8 and data at
        // +12 (mask at +16), else data at +8 (mask at +12); control last.
        let cases: [(u16, &[Write]); 4] = [
            (
                0x0000,
                &[(0x54, 4, 0xfee0_0000), (0x58, 2, 0x41), (0x52, 2, 0x0001)],
            ),
            (
                0x0100,
                &[
                    (0x54, 4, 0xfee0_0000),
                    (0x58, 2, 0x41),
                    (0x5c, 4, 0),
                    (0x52, 2, 0x0101),
                ],
            ),
            (
                0x0080,
                &[
                    (0x54, 4, 0xfee0_0000),
                    (0x58, 4, 0),
                    (0x5c, 2, 0x41),
                    (0x52, 2, 0x0081),
                ],
            ),
            (
                0x0180,
                &[
                    (0x54, 4, 0xfee0_0000),
                    (0x58, 4, 0),
                    (0x5c, 2, 0x41),
                    (0x60, 4, 0),
                    (0x52, 2, 0x0181),
                ],
            ),
        ];
        for (control, want) in cases {
            let mut f = Fake::new(Config::chain(&[(0x50, MSI)]));
            f.c.set16(0x52, control | 0x0030); // MME left at 0b011: cleared
            assert_eq!(
                setup_msi(&mut f, 0x50, None, 0x41, ADDR),
                MsiSetup {
                    msix: MsixBefore::None,
                    result: Ok(())
                }
            );
            assert_eq!(f.trace, want, "control {control:#06x}");
            assert!(f.table.is_empty());
        }
    }

    /// An MSI-X function at `cap`, enabled and unmasked by firmware, with a
    /// two-entry table in BAR 2 at 0x2000.
    fn msix_fn(cap: u8) -> Fake {
        let mut f = Fake::new(Config::chain(&[(cap, MSIX)]));
        f.c.set16(cap as usize + 2, 0x8001);
        if cap <= 0xf8 {
            f.c.set16(cap as usize + 4, 0x2002);
        }
        f
    }

    fn assert_msix_refused(f: &Fake, cap: u8, r: Result<(), Refused>, why: Refusal) {
        assert_eq!(
            r,
            Err(Refused {
                why,
                quiet: SILENCED
            })
        );
        assert_eq!(f.c.read16(cap + 2), 0xc001, "masked; Enable and size kept");
        assert_only_silenced(f);
    }

    #[test]
    fn msix_refused_out_of_range_is_masked() {
        let mut f = msix_fn(0xfc);
        let r = setup_msix(&mut f, 0xfc, 0x40, 0, ADDR);
        assert_msix_refused(&f, 0xfc, r, Refusal::OutOfRange { extent: 8 });
        assert_eq!(f.mapped, None);
    }

    #[test]
    fn msix_refused_for_a_bad_entry_is_masked() {
        let mut f = msix_fn(0x50);
        let r = setup_msix(&mut f, 0x50, 0x40, 2, ADDR);
        assert_msix_refused(&f, 0x50, r, Refusal::BadEntry { entry: 2, size: 2 });
        assert_eq!(f.mapped, None);
    }

    #[test]
    fn msix_refused_for_no_address_is_masked() {
        let mut f = msix_fn(0x50);
        let r = setup_msix(&mut f, 0x50, 0x40, 1, None);
        assert_msix_refused(&f, 0x50, r, Refusal::NoAddress);
        assert_eq!(f.mapped, None, "refused before mapping anything");
    }

    #[test]
    fn msix_refused_when_the_table_does_not_map_is_masked() {
        let mut f = msix_fn(0x50);
        f.maps = false;
        let r = setup_msix(&mut f, 0x50, 0x40, 1, ADDR);
        assert_msix_refused(&f, 0x50, r, Refusal::TableUnmapped);
        assert_eq!(f.mapped, Some((2, 0x2000, 32)));
    }

    #[test]
    fn msix_setup_programs_the_entry_and_enables_unmasked() {
        let mut f = msix_fn(0x50);
        f.c.set16(0x52, 0x4001); // masked, not enabled: as after a reset
        assert_eq!(setup_msix(&mut f, 0x50, 0x41, 1, ADDR), Ok(()));
        assert_eq!(f.mapped, Some((2, 0x2000, 32)));
        assert_eq!(
            f.table,
            vec![(28, 1), (16, 0xfee0_0000), (20, 0), (24, 0x41), (28, 0)]
        );
        assert_eq!(f.c.read16(0x52), 0x8001);
        // Configuration space: the control word alone, written once, last.
        assert_eq!(f.trace, vec![(0x52, 2, 0x8001)]);
    }

    #[test]
    fn a_byte_write_reaches_its_own_byte_only() {
        // Every offset: the address port gets the dword, the data port the
        // byte within it (0xCFC + offset & 3), and nothing else is written.
        for off in 0u8..=0xff {
            let mut p = Recorder::default();
            write_u8(&mut p, off, 0x5a);
            assert_eq!(p.0, vec![('s', off & 0xfc, 0), ('b', off & 3, 0x5a)]);
        }
    }

    // --- MSI setup turns MSI-X off first ------------------------------------

    /// A function with MSI at 0x50 (64-bit) and MSI-X at 0x70 (two entries,
    /// table in BAR 2 at 0x2000), MSI-X control as given.
    fn both(msix_control: u16) -> Fake {
        let mut f = Fake::new(Config::chain(&[(0x50, MSI), (0x70, MSIX)]));
        f.c.set16(0x52, 0x0080);
        f.c.set16(0x72, msix_control);
        f.c.set16(0x74, 0x2002);
        f
    }

    #[test]
    fn an_msi_only_driver_turns_off_msix_firmware_left_on() {
        // AHCI, xHCI, HD Audio: MSI only. Firmware left MSI-X enabled and
        // unmasked; MSI setup disables it before enabling MSI.
        let mut f = both(0x8001);
        let done = setup_msi(&mut f, 0x50, Some(0x70), 0x41, ADDR);
        assert_eq!(
            done,
            MsiSetup {
                msix: MsixBefore::TurnedOff,
                result: Ok(())
            }
        );
        assert_eq!(f.c.read16(0x72), 0x0001, "MSI-X off; size kept");
        assert_eq!(f.c.read16(0x52), 0x0081, "MSI on");
        // MSI-X goes off before any MSI field is written.
        assert_eq!(
            f.trace,
            vec![
                (0x72, 2, 0x0001),
                (0x54, 4, 0xfee0_0000),
                (0x58, 4, 0),
                (0x5c, 2, 0x41),
                (0x52, 2, 0x0081),
            ]
        );
    }

    #[test]
    fn the_msi_fallback_after_a_refused_msix_turns_it_off() {
        // NVMe, virtio-blk, virtio-accel: MSI-X first, MSI on refusal. The
        // refusal leaves MSI-X enabled and masked; the fallback disables it,
        // so the two are never on together.
        let mut f = both(0x8001);
        f.maps = false;
        let r = setup_msix(&mut f, 0x70, 0x40, 0, ADDR);
        assert_eq!(r.unwrap_err().why, Refusal::TableUnmapped);
        assert_eq!(f.c.read16(0x72), 0xc001, "enabled, masked");
        let done = setup_msi(&mut f, 0x50, Some(0x70), 0x41, ADDR);
        assert_eq!(done.msix, MsixBefore::TurnedOff);
        assert_eq!(done.result, Ok(()));
        assert_eq!(f.c.read16(0x72), 0x4001, "disabled; the mask is left");
        assert_eq!(f.c.read16(0x52), 0x0081);
        // The refused MSI-X setup masked (one write); the fallback then
        // disabled MSI-X before touching MSI.
        assert_eq!(
            f.trace,
            vec![
                (0x72, 2, 0xc001),
                (0x72, 2, 0x4001),
                (0x54, 4, 0xfee0_0000),
                (0x58, 4, 0),
                (0x5c, 2, 0x41),
                (0x52, 2, 0x0081),
            ]
        );
    }

    #[test]
    fn a_refused_msi_still_turns_msix_off() {
        // With no address MSI is refused and the driver falls back to INTx,
        // which an enabled MSI-X would block: MSI-X is off all the same.
        let mut f = both(0x8001);
        let done = setup_msi(&mut f, 0x50, Some(0x70), 0x41, None);
        assert_eq!(done.msix, MsixBefore::TurnedOff);
        assert_eq!(done.result.unwrap_err().why, Refusal::NoAddress);
        assert_eq!(f.c.read16(0x72), 0x0001);
        assert_eq!(f.c.read16(0x52), 0x0080);
        // MSI-X off; MSI was never on, so silencing it writes nothing.
        assert_eq!(f.trace, vec![(0x72, 2, 0x0001)]);
    }

    #[test]
    fn msix_already_off_is_not_written() {
        let mut f = both(0x0001);
        let done = setup_msi(&mut f, 0x50, Some(0x70), 0x41, ADDR);
        assert_eq!(done.msix, MsixBefore::WasOff);
        assert_eq!(done.result, Ok(()));
        assert_eq!(f.c.read16(0x72), 0x0001);
        // The MSI address, upper dword, data and control: none to MSI-X.
        assert_eq!(f.writes, 4);
        assert_eq!(
            f.trace,
            vec![
                (0x54, 4, 0xfee0_0000),
                (0x58, 4, 0),
                (0x5c, 2, 0x41),
                (0x52, 2, 0x0081),
            ]
        );
    }

    #[test]
    fn msix_that_wont_turn_off_refuses_msi() {
        let mut f = both(0x8001);
        f.stuck = Some(0x72);
        let done = setup_msi(&mut f, 0x50, Some(0x70), 0x41, ADDR);
        assert_eq!(done.msix, MsixBefore::StuckOn);
        let r = done.result.unwrap_err();
        assert_eq!(r.why, Refusal::MsixStillOn);
        assert_eq!(f.c.read16(0x52), 0x0080, "MSI never enabled");
        assert_eq!(f.read32(0x54), 0, "nothing programmed");
        // The attempted MSI-X write, then MSI silenced (already off: none).
        assert_eq!(f.trace, vec![(0x72, 2, 0x0001)]);
    }

    #[test]
    fn msix_off_touches_only_the_enable_bit() {
        for control in [0x8000u16, 0xc7ff, 0x8001, 0xc000] {
            let mut f = both(control);
            let cell = core::cell::RefCell::new(&mut f);
            let before = msix_off(
                |o| cell.borrow().read16(o),
                |o, v| cell.borrow_mut().write16(o, v),
                0x70,
            );
            assert_eq!(before, MsixBefore::TurnedOff);
            assert_eq!(f.c.read16(0x72), control & 0x7fff);
        }
    }
}
