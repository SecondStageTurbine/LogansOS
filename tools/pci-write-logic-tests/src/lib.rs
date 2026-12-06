// SPDX-License-Identifier: MPL-2.0
//! Host tests for trap R14 (`docs/NOTE-2026-12-05-be211-groundwork.md`): the
//! COMMAND and PCIe Link Control writes must not replay their neighbour half.
//!
//! - The KATs check `kernel/src/drivers/pci_write_logic.rs` against dwords
//!   laid out by hand from the PCI Local Bus and PCIe register layouts
//!   (COMMAND 0x04 / STATUS 0x06; Link Control cap+0x10 / Link Status
//!   cap+0x12), and against a model of a write-one-to-clear register.
//! - The source scan checks that no COMMAND or Link Control write exists in
//!   `kernel/src` outside the two helpers in `pci.rs`. It is the R14 guard: a
//!   new driver that writes COMMAND with a 16-bit read-modify-write fails here.

#[path = "../../../kernel/src/drivers/pci_write_logic.rs"]
pub mod pci_write_logic;

#[cfg(test)]
mod tests {
    use super::pci_write_logic::*;
    use std::path::{Path, PathBuf};

    // --- a model of the hardware ---------------------------------------------

    /// A config dword whose upper half has write-one-to-clear bits `w1c`
    /// (every other upper bit read-only) and whose lower half is read/write.
    struct Reg {
        value: u32,
        w1c: u16,
    }

    impl Reg {
        fn write(&mut self, v: u32) {
            let upper = (self.value >> 16) as u16;
            let cleared = upper & !((v >> 16) as u16 & self.w1c);
            self.value = ((cleared as u32) << 16) | (v & 0xffff);
        }
        /// What `pci::config_write_u16` does: read the dword, merge the half,
        /// write the dword back.
        fn write_u16_rmw(&mut self, offset_in_dword: u8, value: u16) {
            let shift = (offset_in_dword & 0x2) as u32 * 8;
            let new = (self.value & !(0xffffu32 << shift)) | ((value as u32) << shift);
            self.write(new);
        }
    }

    /// STATUS write-one-to-clear bits: Master Data Parity Error (8), Signaled
    /// Target Abort (11), Received Target Abort (12), Received Master Abort
    /// (13), Signaled System Error (14), Detected Parity Error (15).
    const STATUS_W1C: u16 = 0xf900;
    /// Link Status write-one-to-clear bits: Link Bandwidth Management Status
    /// (14) and Link Autonomous Bandwidth Status (15).
    const LINK_STATUS_W1C: u16 = 0xc000;

    // --- KATs ----------------------------------------------------------------

    #[test]
    fn command_dword_byte_oracle() {
        // COMMAND = 0x0503 (INTx disable, SERR#, memory decode, I/O decode).
        // Little-endian dword at 0x04: COMMAND low, COMMAND high, STATUS low,
        // STATUS high. STATUS is written as zero.
        assert_eq!(
            command_dword(0x0503).to_le_bytes(),
            [0x03, 0x05, 0x00, 0x00]
        );
        assert_eq!(
            command_dword(0xffff).to_le_bytes(),
            [0xff, 0xff, 0x00, 0x00]
        );
        assert_eq!(COMMAND, 0x04);
    }

    #[test]
    fn command_write_keeps_status_errors() {
        // STATUS 0xf910: every error bit set, plus the capabilities-list bit.
        let before = 0xf910_0507;

        // The old 16-bit read-modify-write clears every error bit.
        let mut old = Reg {
            value: before,
            w1c: STATUS_W1C,
        };
        old.write_u16_rmw(0, 0x0503);
        assert_eq!(old.value, 0x0010_0503, "the replay clears STATUS");

        // The helper's dword leaves them for whoever reads them next.
        let mut new = Reg {
            value: before,
            w1c: STATUS_W1C,
        };
        new.write(command_dword(0x0503));
        assert_eq!(new.value, 0xf910_0503);
    }

    #[test]
    fn link_control_dword_byte_oracle() {
        // Link Control = 0x0040 (Common Clock Configuration, ASPM off).
        assert_eq!(
            link_control_dword(0x0040).to_le_bytes(),
            [0x40, 0x00, 0x00, 0x00]
        );
        assert_eq!(PCIE_LINK_CONTROL, 0x10);
    }

    #[test]
    fn link_control_write_keeps_link_status() {
        // Link Status 0xd011: both write-one-to-clear bits, x1, 2.5 GT/s,
        // Slot Clock Configuration. Link Control 0x0043: ASPM L0s and L1.
        let before = 0xd011_0043;

        let mut old = Reg {
            value: before,
            w1c: LINK_STATUS_W1C,
        };
        old.write_u16_rmw(0, 0x0040);
        assert_eq!(old.value, 0x1011_0040, "the replay clears Link Status");

        let mut new = Reg {
            value: before,
            w1c: LINK_STATUS_W1C,
        };
        new.write(link_control_dword(0x0040));
        assert_eq!(new.value, 0xd011_0040);
    }

    #[test]
    fn link_control_offset_checks_the_pointer() {
        assert_eq!(link_control_offset(0x40), Some(0x50));
        assert_eq!(link_control_offset(0xec), Some(0xfc));
        // Low two bits are reserved in a capability pointer.
        assert_eq!(link_control_offset(0x41), None);
        assert_eq!(link_control_offset(0x42), None);
        // Past the 256-byte config space.
        assert_eq!(link_control_offset(0xf0), None);
        assert_eq!(link_control_offset(0xfc), None);
    }

    // --- the source scan -----------------------------------------------------

    /// The functions allowed to write COMMAND or Link Control.
    const HELPERS: &[&str] = &["write_command_bdf", "write_link_control"];

    /// Config-write calls: the function name, and which argument is the
    /// offset (0-based).
    const WRITERS: &[(&str, usize)] = &[
        ("config_write_u16(", 3),
        ("config_write_u32(", 3),
        ("config_write16(", 1),
        ("config_write32(", 1),
    ];

    #[derive(Debug, PartialEq)]
    struct Hit {
        file: String,
        function: String,
        offset: String,
    }

    /// The top-level arguments of the call whose `(` is at `src[open]`, with
    /// whitespace removed.
    fn call_args(src: &str, open: usize) -> Vec<String> {
        let mut depth = 0usize;
        let mut args = Vec::new();
        let mut cur = String::new();
        for c in src[open..].chars() {
            match c {
                '(' => {
                    depth += 1;
                    if depth == 1 {
                        continue;
                    }
                }
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        args.push(std::mem::take(&mut cur));
                        break;
                    }
                }
                ',' if depth == 1 => {
                    args.push(std::mem::take(&mut cur));
                    continue;
                }
                _ => {}
            }
            if !c.is_whitespace() {
                cur.push(c);
            }
        }
        args.retain(|a| !a.is_empty());
        args
    }

    /// The name of the innermost `fn` declared before `at`.
    fn enclosing_fn(src: &str, at: usize) -> String {
        let head = &src[..at];
        let Some(i) = head.rfind("fn ") else {
            return String::new();
        };
        let rest = &head[i + 3..];
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        rest[..end].to_string()
    }

    /// True if an offset expression names COMMAND or Link Control. Link
    /// Control is matched by name (`PCIE_LINK_CONTROL`, `link_control`), not
    /// by `+ 0x10`: other capabilities have registers at that offset (MSI's
    /// 64-bit message data, for one).
    fn is_guarded_offset(offset: &str) -> bool {
        matches!(
            offset,
            "0x04" | "0x4" | "4" | "COMMAND" | "PCI_COMMAND" | "write_logic::COMMAND"
        ) || offset.to_ascii_lowercase().contains("link_control")
    }

    /// Every config write in `src` whose offset names COMMAND or Link
    /// Control, wherever it is.
    fn guarded_writes(file: &str, src: &str) -> Vec<Hit> {
        let mut hits = Vec::new();
        for (name, offset_arg) in WRITERS {
            for (at, _) in src.match_indices(name) {
                // Skip definitions and longer names (`pci::config_write16(` is a
                // call; `fn config_write16(` is not).
                let before = &src[..at];
                if before.ends_with("fn ") {
                    continue;
                }
                let prev = before.chars().next_back();
                if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let open = at + name.len() - 1;
                let args = call_args(src, open);
                let Some(offset) = args.get(*offset_arg) else {
                    continue;
                };
                if is_guarded_offset(offset) {
                    hits.push(Hit {
                        file: file.to_string(),
                        function: enclosing_fn(src, at),
                        offset: offset.clone(),
                    });
                }
            }
        }
        hits
    }

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("kernel/src readable") {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn no_command_or_link_control_write_outside_the_helpers() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../kernel/src");
        let mut files = Vec::new();
        rust_files(&root, &mut files);
        let mut helper_writes = Vec::new();
        for file in files {
            let src = std::fs::read_to_string(&file).unwrap();
            let name = file.strip_prefix(&root).unwrap().display().to_string();
            for hit in guarded_writes(&name, &src) {
                assert!(
                    HELPERS.contains(&hit.function.as_str()),
                    "{}: `{}` writes config offset `{}` (COMMAND or Link Control) \
                     outside the R14 helpers; use pci::write_command / \
                     pci::write_link_control",
                    hit.file,
                    hit.function,
                    hit.offset
                );
                helper_writes.push(hit);
            }
        }
        // The scan is live: it sees the helpers' own writes.
        for helper in HELPERS {
            assert!(
                helper_writes.iter().any(|h| h.function == *helper),
                "the scan found no write in `{helper}`: it is no longer reading the code"
            );
        }
    }

    #[test]
    fn the_scan_catches_the_old_patterns() {
        // The control: each shape R14 listed, as it was written before.
        let src = r#"
            fn bar_size(dev: Device) {
                config_write_u16(dev.bus, dev.device, dev.function, COMMAND, command);
            }
            fn enable_memory_decode(dev: Device) {
                config_write_u16(
                    dev.bus,
                    dev.device,
                    dev.function,
                    0x04,
                    command | PCI_COMMAND_IO,
                );
            }
            fn bind_containment(dev: Device) {
                pci::config_write16(dev, PCI_COMMAND, logic::bind_command(command));
            }
            fn pci_prepare(dev: Device) {
                pci::config_write16(dev, exp + PCIE_LINK_CONTROL, lc);
            }
            fn restore(pci: Device) {
                pci::config_write16(pci, 0x04, command_before & !0x3);
            }
            fn pmcsr(dev: Device) {
                pci::config_write16(dev, pm + 4, pmcsr & !0x3);
                pci::config_write32(dev, 0x10, bar0);
            }
        "#;
        let hits = guarded_writes("sample.rs", src);
        let fns: Vec<&str> = hits.iter().map(|h| h.function.as_str()).collect();
        assert_eq!(
            fns,
            [
                "bar_size",
                "enable_memory_decode",
                "bind_containment",
                "pci_prepare",
                "restore"
            ]
        );
    }
}
