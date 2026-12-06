// SPDX-License-Identifier: MPL-2.0
//! Host tests for trap R14 (`docs/NOTE-2026-12-05-be211-groundwork.md`): the
//! COMMAND and PCIe Link Control writes must not replay their neighbour half.
//!
//! - The KATs check `kernel/src/drivers/pci_write_logic.rs` against dwords
//!   laid out by hand from the PCI Local Bus and PCIe register layouts
//!   (COMMAND 0x04 / STATUS 0x06; Link Control cap+0x10 / Link Status
//!   cap+0x12), and against a model of a write-one-to-clear register.
//! - The source scan is the R14 guard over `kernel/src`: every raw config
//!   write of any width, every non-literal offset, and every use of the CF8/CFC
//!   ports must be one the scan knows (see the rules and their limits at the
//!   scan, below). A new driver that writes COMMAND some other way fails here.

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
    //
    // The guard (relay 583, Janus item 3: widen it). Four rules over every
    // `.rs` file in `kernel/src`:
    //
    // 1. **Every raw config writer counts**, whatever its width or spelling:
    //    any call to a function whose name starts with `config_write`
    //    (`config_write_u8/u16/u32`, `pci::config_write16/32`, and any future
    //    one). Its offset argument is the 4th of five (`bus, device, function,
    //    offset, value`) or the 2nd of three (`dev, offset, value`); a call of
    //    any other shape fails, so a new writer has to be taught to the scan.
    // 2. **A literal offset** may not land in the COMMAND/STATUS dword
    //    (0x04 to 0x07, any width) anywhere. Link Control is never at a fixed
    //    offset, so rule 3 covers it.
    // 3. **A non-literal offset** (a name, a constant, an expression) is
    //    allowed only at a call listed in `ALLOWED_WRITES`, by enclosing
    //    function and exact offset spelling. A wrapper that forwards a
    //    variable offset (`fn write_config(dev, offset, ..) { config_write_u32(..,
    //    offset, ..) }`) fails at its own body, whatever its callers pass.
    // 4. **The CF8/CFC ports** are touched only by the functions listed in
    //    `PORT_USERS`, so a write that skips the `config_write*` functions
    //    entirely is caught too.
    //
    // **What a source scan still can't see.** It reads text, not types:
    // - a writer reached through a function pointer, a closure, a trait
    //   object or a macro that builds the name (`concat_idents!`, a
    //   `paste`-style macro) is not a `config_write` call in the text;
    // - an allowlisted call whose runtime offset happens to equal COMMAND or
    //   Link Control (for example `bar_size`'s `offset` if a caller passed a
    //   bad BAR index) passes, because the scan can't evaluate it; the
    //   allowlist is reviewed, the values are not;
    // - port I/O through a name that isn't `0xCF8`/`0xCFC`/`CONFIG_ADDRESS`/
    //   `CONFIG_DATA` (a constant defined elsewhere with the same value), inline
    //   assembly, and an ECAM (MMIO) config path, which the kernel doesn't
    //   have today;
    // - code outside `kernel/src` (userland, vendored crates, build scripts).
    // Those are review items; this test pins the patterns that are checkable.

    /// Non-literal config-write offsets that are allowed: (file, enclosing
    /// function, offset as written, without spaces, why).
    const ALLOWED_WRITES: &[(&str, &str, &str, &str)] = &[
        (
            "drivers/pci.rs",
            "write_command_bdf",
            "write_logic::COMMAND",
            "the COMMAND helper",
        ),
        (
            "drivers/pci.rs",
            "write_link_control",
            "link_control",
            "the Link Control helper",
        ),
        (
            "drivers/pci.rs",
            "config_write_u16",
            "offset",
            "the raw 16-bit writer's own dword write",
        ),
        (
            "drivers/pci.rs",
            "config_write16",
            "offset",
            "the public 16-bit writer (rtl8125 PMCSR only)",
        ),
        (
            "drivers/pci.rs",
            "config_write32",
            "offset",
            "the public 32-bit writer (touchpad BARs)",
        ),
        (
            "drivers/pci.rs",
            "bar_size",
            "offset",
            "a BAR register, 0x10 + 4 * index",
        ),
        (
            "drivers/pci.rs",
            "bar_size",
            "offset_high",
            "the upper BAR register",
        ),
        (
            "drivers/pci.rs",
            "configure_msi_fixed_vector",
            "cap+2",
            "MSI control (neighbour is RO)",
        ),
        (
            "drivers/pci.rs",
            "configure_msi_fixed_vector",
            "cap+4",
            "MSI address",
        ),
        (
            "drivers/pci.rs",
            "configure_msi_fixed_vector",
            "cap+8",
            "MSI upper address or data",
        ),
        (
            "drivers/pci.rs",
            "configure_msi_fixed_vector",
            "cap+12",
            "MSI data or mask",
        ),
        (
            "drivers/pci.rs",
            "configure_msi_fixed_vector",
            "cap+16",
            "MSI mask",
        ),
        (
            "drivers/pci.rs",
            "configure_msix_fixed_vector",
            "cap+2",
            "MSI-X control (neighbour is RO)",
        ),
        (
            "drivers/pci.rs",
            "mask_interrupts_for_stop",
            "cap+2",
            "MSI and MSI-X control",
        ),
        (
            "drivers/pci.rs",
            "write_power_management_csr",
            "cap+4",
            "PMCSR (neighbour is RO)",
        ),
        (
            "drivers/net/rtl8125.rs",
            "pci_prepare",
            "pm+4",
            "PMCSR (neighbour is RO)",
        ),
    ];

    /// Functions allowed to touch the CF8/CFC ports directly: (file, function,
    /// why).
    const PORT_USERS: &[(&str, &str, &str)] = &[
        ("drivers/pci.rs", "config_read_u32", "the raw reader"),
        ("drivers/pci.rs", "config_write_u32", "the raw writer"),
        (
            "acpi/power.rs",
            "gas_write8",
            "the FADT's own power/reset register: one byte, so no neighbour replay",
        ),
    ];

    #[derive(Debug, PartialEq)]
    enum Problem {
        /// Rule 1: a writer call whose shape isn't (bus, device, function,
        /// offset, value) or (dev, offset, value).
        UnknownShape,
        /// Rule 2: a literal offset in the COMMAND/STATUS dword.
        CommandLiteral,
        /// Rule 3: a non-literal offset not on the allowlist.
        UnlistedOffset,
        /// Rule 4: CF8/CFC touched outside `PORT_USERS`.
        RawPort,
    }

    #[derive(Debug)]
    struct Hit {
        file: String,
        function: String,
        what: String,
        problem: Problem,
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

    /// An integer literal's value (`0x04`, `4`, `4u8`, `0x0004_u16`).
    fn literal(text: &str) -> Option<u64> {
        let t = text.replace('_', "");
        let t = t
            .trim_end_matches("u8")
            .trim_end_matches("u16")
            .trim_end_matches("u32")
            .trim_end_matches("usize");
        if let Some(hex) = t.strip_prefix("0x") {
            u64::from_str_radix(hex, 16).ok()
        } else {
            t.parse().ok()
        }
    }

    fn is_ident_char(c: char) -> bool {
        c.is_alphanumeric() || c == '_'
    }

    fn scan(file: &str, src: &str) -> Vec<Hit> {
        let mut hits = Vec::new();
        // Rules 1-3: calls to `config_write*`.
        for (at, _) in src.match_indices("config_write") {
            if src[..at].chars().next_back().is_some_and(is_ident_char) {
                continue;
            }
            let rest = &src[at..];
            let name_len = rest.find(|c: char| !is_ident_char(c)).unwrap_or(rest.len());
            let name = &rest[..name_len];
            let after = &rest[name_len..];
            let Some(open_rel) = after.find(|c: char| !c.is_whitespace()) else {
                continue;
            };
            if !after[open_rel..].starts_with('(') {
                continue; // a mention, not a call
            }
            if src[..at].trim_end().ends_with("fn") {
                continue; // the definition
            }
            let function = enclosing_fn(src, at);
            let args = call_args(src, at + name_len + open_rel);
            let offset = match args.len() {
                5 => &args[3],
                3 => &args[1],
                _ => {
                    hits.push(Hit {
                        file: file.into(),
                        function,
                        what: format!("{name}(.. {} args ..)", args.len()),
                        problem: Problem::UnknownShape,
                    });
                    continue;
                }
            };
            match literal(offset) {
                Some(v) if (0x04..=0x07).contains(&v) => hits.push(Hit {
                    file: file.into(),
                    function,
                    what: format!("{name} at {offset}"),
                    problem: Problem::CommandLiteral,
                }),
                Some(_) => {}
                None => {
                    let listed = ALLOWED_WRITES
                        .iter()
                        .any(|(f, func, off, _)| *f == file && *func == function && *off == offset);
                    if !listed {
                        hits.push(Hit {
                            file: file.into(),
                            function,
                            what: format!("{name} at {offset}"),
                            problem: Problem::UnlistedOffset,
                        });
                    }
                }
            }
        }
        // Rule 4: the CF8/CFC ports.
        let lower = src.to_ascii_lowercase();
        for needle in ["0xcf8", "0xcfc", "config_address", "config_data"] {
            for (at, _) in lower.match_indices(needle) {
                if lower[..at].chars().next_back().is_some_and(is_ident_char)
                    || lower[at + needle.len()..]
                        .chars()
                        .next()
                        .is_some_and(is_ident_char)
                {
                    continue;
                }
                // Only code that builds a port: `Port::...::new(<needle>`.
                let line_start = lower[..at].rfind('\n').map_or(0, |i| i + 1);
                let line = &lower[line_start..];
                let line = &line[..line.find('\n').unwrap_or(line.len())];
                if !line.contains("port") || line.trim_start().starts_with("//") {
                    continue;
                }
                let function = enclosing_fn(src, at);
                if !PORT_USERS
                    .iter()
                    .any(|(f, func, _)| *f == file && *func == function)
                {
                    hits.push(Hit {
                        file: file.into(),
                        function,
                        what: needle.into(),
                        problem: Problem::RawPort,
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

    fn kernel_sources() -> Vec<(String, String)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../kernel/src");
        let mut files = Vec::new();
        rust_files(&root, &mut files);
        files
            .into_iter()
            .map(|f| {
                let name = f.strip_prefix(&root).unwrap().display().to_string();
                (name, std::fs::read_to_string(&f).unwrap())
            })
            .collect()
    }

    #[test]
    fn no_command_or_link_control_write_outside_the_helpers() {
        let mut problems = Vec::new();
        for (name, src) in kernel_sources() {
            problems.extend(scan(&name, &src));
        }
        let report: Vec<String> = problems
            .iter()
            .map(|h| format!("{}: `{}` {} ({:?})", h.file, h.function, h.what, h.problem))
            .collect();
        assert!(
            report.is_empty(),
            "config writes outside the R14 rules (use pci::write_command / \
             pci::write_link_control, or add a reviewed ALLOWED_WRITES entry):\n{}",
            report.join("\n")
        );
    }

    #[test]
    fn every_allowlist_entry_is_still_used() {
        // A stale entry would let a later call with the same spelling through
        // unreviewed, so the list must match the code exactly.
        let sources = kernel_sources();
        for (file, function, offset, _) in ALLOWED_WRITES {
            let src = &sources
                .iter()
                .find(|(n, _)| n == file)
                .expect("file exists")
                .1;
            let used = src.match_indices("config_write").any(|(at, _)| {
                let rest = &src[at..];
                let Some(open) = rest.find('(') else {
                    return false;
                };
                let args = call_args(src, at + open);
                let off = match args.len() {
                    5 => &args[3],
                    3 => &args[1],
                    _ => return false,
                };
                off == offset && enclosing_fn(src, at) == *function
            });
            assert!(
                used,
                "ALLOWED_WRITES entry `{function}` / `{offset}` in {file} is unused"
            );
        }
        for (file, function, _) in PORT_USERS {
            let src = &sources
                .iter()
                .find(|(n, _)| n == file)
                .expect("file exists")
                .1;
            assert!(
                src.contains(&format!("fn {function}(")),
                "PORT_USERS `{function}` is gone"
            );
        }
    }

    #[test]
    fn the_scan_catches_the_old_and_the_evasive_patterns() {
        // The controls: R14's original shapes, and relay 583's evasions.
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
            fn write_config(dev: Device, offset: u8, value: u32) {
                config_write_u32(dev.bus, dev.device, dev.function, offset, value);
            }
            fn bypass(dev: Device) {
                write_config(dev, 0x04, 0x0000_0007);
            }
            fn byte_write(dev: Device) {
                config_write_u8(dev.bus, dev.device, dev.function, 0x04, 0x07);
            }
            fn status_byte(dev: Device) {
                config_write_u8(dev.bus, dev.device, dev.function, 6, 0xff);
            }
            fn computed(dev: Device) {
                let off = 2 + 2;
                config_write_u16(dev.bus, dev.device, dev.function, off, 7);
            }
            fn raw_port() {
                unsafe { Port::<u32>::new(0xCF8).write(0x8000_0004) };
            }
            fn fine(dev: Device) {
                pci::config_write32(dev, 0x10, bar0);
                config_write_u16(dev.bus, dev.device, dev.function, 0x3c, 0);
            }
        "#;
        let hits = scan("drivers/sample.rs", src);
        let got: Vec<(&str, &Problem)> = hits
            .iter()
            .map(|h| (h.function.as_str(), &h.problem))
            .collect();
        assert_eq!(
            got,
            [
                ("bar_size", &Problem::UnlistedOffset),
                ("enable_memory_decode", &Problem::CommandLiteral),
                ("bind_containment", &Problem::UnlistedOffset),
                ("pci_prepare", &Problem::UnlistedOffset),
                ("restore", &Problem::CommandLiteral),
                ("write_config", &Problem::UnlistedOffset),
                ("byte_write", &Problem::CommandLiteral),
                ("status_byte", &Problem::CommandLiteral),
                ("computed", &Problem::UnlistedOffset),
                ("raw_port", &Problem::RawPort),
            ]
        );
        // The wrapper's call site is not itself a writer call; the wrapper's
        // body is what fails (rule 3), which covers every caller it has.
        assert!(hits.iter().all(|h| h.function != "bypass"));
    }
}
