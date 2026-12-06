// SPDX-License-Identifier: MPL-2.0
//! Host tests for trap R14 (`docs/NOTE-2026-12-05-be211-groundwork.md`): the
//! COMMAND and PCIe Link Control writes must not replay their neighbour half.
//!
//! - The KATs check `kernel/src/drivers/pci_write_logic.rs` against dwords
//!   laid out by hand from the PCI Local Bus and PCIe register layouts
//!   (COMMAND 0x04 / STATUS 0x06; Link Control cap+0x10 / Link Status
//!   cap+0x12), and against a model of a write-one-to-clear register.
//! - The source scan is a regression guard over `kernel/src` for the R14
//!   patterns: raw config writes of any width, non-literal offsets, and the
//!   CF8/CFC ports. It reads normalised source text, not types, so it is not
//!   exhaustive; the limits it can't close are listed at the scan, below.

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
    // A regression guard for R14, over every `.rs` file in `kernel/src`
    // (relays 583 and 592, Janus item 3).
    //
    // **Normalisation first.** Every file is rewritten before any rule looks at
    // it ([`normalise`]):
    // - comments (`//`, nested `/* */`) and string, raw-string and char
    //   literals are removed, so a commented-out call is not a call and a
    //   comment can't split a name from its `(`;
    // - whitespace between tokens is dropped (one space is kept between two
    //   identifier characters), so a call or a port spread over lines reads as
    //   one run of text;
    // - every integer literal is rewritten as its decimal value, so `0x04`,
    //   `4u8`, `0x0004` and `0x0CF8` all compare as numbers.
    //
    // **The rules**, on the normalised text:
    // 1. Every call to a function whose name starts with `config_write` (any
    //    width, any path prefix) is a raw config write. Its offset is the 4th of
    //    five arguments (`bus, device, function, offset, value`) or the 2nd of
    //    three (`dev, offset, value`); a call of any other shape fails.
    // 2. A literal offset in the COMMAND/STATUS dword (4 to 7) fails anywhere.
    // 3. A non-literal offset passes only at an `ALLOWED_WRITES` entry (file,
    //    enclosing function, exact normalised offset), so a wrapper that
    //    forwards a variable offset fails at its own body.
    // 4. The CF8/CFC port numbers (0xCF8, and 0xCFC to 0xCFF, as literals; 0xCF9
    //    is the reset control register) and the names
    //    `CONFIG_ADDRESS`/`CONFIG_DATA` appear only in the items listed in
    //    `PORT_USERS`.
    // 5. Every `ALLOWED_WRITES` and `PORT_USERS` entry must match a real use in
    //    the normalised code, so a stale entry can't let a later call through.
    //
    // **What it still can't see.** It is a text scan, so these pass:
    // - a writer reached indirectly: a function pointer, a closure, a trait
    //   object, or a macro that builds the name or the call;
    // - an allowed call whose runtime offset is COMMAND or Link Control (the
    //   allowlist is reviewed, the values aren't evaluated);
    // - a port number that is computed rather than written as a literal
    //   (`0xCF0 + 8`), or held in a constant under another name or from
    //   another crate;
    // - a new raw writer whose name doesn't start with `config_write` and that
    //   doesn't use the CF8/CFC literals or names (rule 4 covers the ports, not
    //   every way to reach a device);
    // - inline assembly, an ECAM (MMIO) config path, which the kernel doesn't
    //   have today, and code outside `kernel/src` (userland, vendored crates,
    //   build scripts, `include!`d files).
    // Code behind a `cfg` is scanned whether or not it is built, which only
    // makes the scan stricter.

    /// Non-literal config-write offsets that are allowed: (file, enclosing
    /// function, offset as normalised, why).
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

    /// Items allowed to name the CF8/CFC ports: (file, enclosing fn or const,
    /// why).
    const PORT_USERS: &[(&str, &str, &str)] = &[
        (
            "drivers/pci.rs",
            "CONFIG_ADDRESS",
            "the address-port constant",
        ),
        ("drivers/pci.rs", "CONFIG_DATA", "the data-port constant"),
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
        /// Rule 4: the CF8/CFC ports named outside `PORT_USERS`.
        RawPort,
    }

    #[derive(Debug)]
    struct Hit {
        file: String,
        item: String,
        what: String,
        problem: Problem,
    }

    /// What one file's scan found: problems, and which allowlist entries
    /// (by index) it actually used (rule 5).
    #[derive(Default)]
    struct Scan {
        hits: Vec<Hit>,
        writes_used: Vec<usize>,
        ports_used: Vec<usize>,
    }

    fn is_ident_char(c: char) -> bool {
        c.is_alphanumeric() || c == '_'
    }

    /// Remove comments and string/char literals (each literal becomes `""`
    /// or `' '`), keeping everything else.
    fn strip_comments_and_literals(src: &str) -> String {
        let c: Vec<char> = src.chars().collect();
        let mut out = String::with_capacity(src.len());
        let mut i = 0;
        while i < c.len() {
            let next = c.get(i + 1).copied();
            // Line comment.
            if c[i] == '/' && next == Some('/') {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            // Block comment, nested.
            if c[i] == '/' && next == Some('*') {
                let mut depth = 0;
                while i < c.len() {
                    if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                        depth += 1;
                        i += 2;
                    } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                out.push(' ');
                continue;
            }
            // Raw string: r"..", r#".."#, br#".."#.
            let prev_ident = i > 0 && is_ident_char(c[i - 1]) && c[i - 1] != 'b';
            if c[i] == 'r' && !prev_ident {
                let mut j = i + 1;
                let mut hashes = 0;
                while c.get(j) == Some(&'#') {
                    hashes += 1;
                    j += 1;
                }
                if c.get(j) == Some(&'"') {
                    j += 1;
                    'raw: while j < c.len() {
                        if c[j] == '"' && (0..hashes).all(|k| c.get(j + 1 + k) == Some(&'#')) {
                            j += 1 + hashes;
                            break 'raw;
                        }
                        j += 1;
                    }
                    out.push_str("\"\"");
                    i = j;
                    continue;
                }
            }
            // String.
            if c[i] == '"' {
                i += 1;
                while i < c.len() && c[i] != '"' {
                    if c[i] == '\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i += 1;
                out.push_str("\"\"");
                continue;
            }
            // Char literal (a lifetime is a `'` not closed two or more chars on).
            if c[i] == '\'' {
                if next == Some('\\') {
                    let mut j = i + 2;
                    while j < c.len() && c[j] != '\'' {
                        j += 1;
                    }
                    out.push_str("'_'");
                    i = j + 1;
                    continue;
                }
                if c.get(i + 2) == Some(&'\'') {
                    out.push_str("'_'");
                    i += 3;
                    continue;
                }
            }
            out.push(c[i]);
            i += 1;
        }
        out
    }

    /// An integer literal token's value (`0x04`, `4`, `4u8`, `0x0CF8`,
    /// `0b100`, `0o4`, `1_000`), or `None` if the token isn't one.
    fn integer_value(token: &str) -> Option<u64> {
        let t = token.replace('_', "");
        let (digits, radix) = if let Some(h) = t.strip_prefix("0x") {
            (h, 16)
        } else if let Some(b) = t.strip_prefix("0b") {
            (b, 2)
        } else if let Some(o) = t.strip_prefix("0o") {
            (o, 8)
        } else {
            (t.as_str(), 10)
        };
        let end = digits
            .find(|ch: char| !ch.is_digit(radix))
            .unwrap_or(digits.len());
        let (num, suffix) = digits.split_at(end);
        let suffix_ok = matches!(
            suffix,
            "" | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "usize"
                | "i8"
                | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "isize"
        );
        if num.is_empty() || !suffix_ok {
            return None;
        }
        u64::from_str_radix(num, radix).ok()
    }

    /// The scan's view of a source file: comments and literals removed,
    /// whitespace between tokens dropped (one space between identifier
    /// characters), and integer literals rewritten in decimal.
    fn normalise(src: &str) -> String {
        let stripped = strip_comments_and_literals(src);
        let mut out = String::with_capacity(stripped.len());
        let mut pending_space = false;
        let c: Vec<char> = stripped.chars().collect();
        let mut i = 0;
        while i < c.len() {
            if c[i].is_whitespace() {
                pending_space = true;
                i += 1;
                continue;
            }
            let starts_token = !out.chars().next_back().is_some_and(is_ident_char);
            if c[i].is_ascii_digit() && starts_token {
                let start = i;
                while i < c.len() && is_ident_char(c[i]) {
                    i += 1;
                }
                let token: String = c[start..i].iter().collect();
                if pending_space && out.chars().next_back().is_some_and(is_ident_char) {
                    out.push(' ');
                }
                pending_space = false;
                match integer_value(&token) {
                    Some(v) => out.push_str(&v.to_string()),
                    None => out.push_str(&token),
                }
                continue;
            }
            if pending_space
                && out.chars().next_back().is_some_and(is_ident_char)
                && is_ident_char(c[i])
            {
                out.push(' ');
            }
            pending_space = false;
            out.push(c[i]);
            i += 1;
        }
        out
    }

    /// The top-level arguments of the call whose `(` is at `src[open]`.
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
            cur.push(c);
        }
        args.retain(|a| !a.is_empty());
        args
    }

    /// The item a position in normalised text belongs to: the constant, if
    /// the statement is a `const` declaration (`const CONFIG_DATA: u16 =
    /// 0x0cfc;`), otherwise the innermost `fn` declared before it. A local
    /// `const` inside a function doesn't change the function it belongs to.
    fn enclosing_item(src: &str, at: usize) -> String {
        let head = &src[..at];
        let stmt_start = head.rfind([';', '{', '}']).map_or(0, |i| i + 1);
        let stmt = &src[stmt_start..];
        let stmt = stmt
            .strip_prefix("pub(crate) ")
            .or_else(|| stmt.strip_prefix("pub "))
            .unwrap_or(stmt);
        let ident = |rest: &str| {
            let end = rest.find(|c: char| !is_ident_char(c)).unwrap_or(rest.len());
            rest[..end].to_string()
        };
        if let Some(rest) = stmt.strip_prefix("const ") {
            return ident(rest);
        }
        match head.rfind("fn ") {
            Some(i) => ident(&head[i + 3..]),
            None => String::new(),
        }
    }

    fn scan(file: &str, src: &str) -> Scan {
        let code = normalise(src);
        let mut out = Scan::default();
        // Rules 1-3: calls to `config_write*`.
        for (at, _) in code.match_indices("config_write") {
            if code[..at].chars().next_back().is_some_and(is_ident_char) {
                continue;
            }
            let rest = &code[at..];
            let name_len = rest.find(|c: char| !is_ident_char(c)).unwrap_or(rest.len());
            let name = &rest[..name_len];
            if !rest[name_len..].starts_with('(') {
                continue; // a mention (a `use`, a path in a doc), not a call
            }
            if code[..at].ends_with("fn ") {
                continue; // the definition
            }
            let item = enclosing_item(&code, at);
            let args = call_args(&code, at + name_len);
            let offset = match args.len() {
                5 => &args[3],
                3 => &args[1],
                _ => {
                    out.hits.push(Hit {
                        file: file.into(),
                        item,
                        what: format!("{name}(.. {} args ..)", args.len()),
                        problem: Problem::UnknownShape,
                    });
                    continue;
                }
            };
            match offset.parse::<u64>() {
                Ok(v) if (4..=7).contains(&v) => out.hits.push(Hit {
                    file: file.into(),
                    item,
                    what: format!("{name} at {offset}"),
                    problem: Problem::CommandLiteral,
                }),
                Ok(_) => {}
                Err(_) => {
                    match ALLOWED_WRITES
                        .iter()
                        .position(|(f, func, off, _)| *f == file && *func == item && *off == offset)
                    {
                        Some(n) => out.writes_used.push(n),
                        None => out.hits.push(Hit {
                            file: file.into(),
                            item,
                            what: format!("{name} at {offset}"),
                            problem: Problem::UnlistedOffset,
                        }),
                    }
                }
            }
        }
        // Rule 4: the CF8/CFC ports, as numbers or by name.
        let mut i = 0;
        while i < code.len() {
            let rest = &code[i..];
            let first = rest.chars().next().unwrap();
            if !is_ident_char(first) || code[..i].chars().next_back().is_some_and(is_ident_char) {
                i += first.len_utf8();
                continue;
            }
            let len = rest.find(|c: char| !is_ident_char(c)).unwrap_or(rest.len());
            let token = &rest[..len];
            let is_port = match token.parse::<u64>() {
                // The address dword at 0xCF8 and the data bytes 0xCFC-0xCFF.
                // 0xCF9 is the reset control register, not config space.
                Ok(v) => v == 0xcf8 || (0xcfc..=0xcff).contains(&v),
                Err(_) => token == "CONFIG_ADDRESS" || token == "CONFIG_DATA",
            };
            if is_port {
                let item = enclosing_item(&code, i);
                match PORT_USERS
                    .iter()
                    .position(|(f, it, _)| *f == file && *it == item)
                {
                    Some(n) => out.ports_used.push(n),
                    None => out.hits.push(Hit {
                        file: file.into(),
                        item,
                        what: token.into(),
                        problem: Problem::RawPort,
                    }),
                }
            }
            i += len;
        }
        out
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

    fn scan_kernel() -> Scan {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../kernel/src");
        let mut files = Vec::new();
        rust_files(&root, &mut files);
        let mut all = Scan::default();
        for f in files {
            let name = f.strip_prefix(&root).unwrap().display().to_string();
            let one = scan(&name, &std::fs::read_to_string(&f).unwrap());
            all.hits.extend(one.hits);
            all.writes_used.extend(one.writes_used);
            all.ports_used.extend(one.ports_used);
        }
        all
    }

    #[test]
    fn no_command_or_link_control_write_outside_the_helpers() {
        let report: Vec<String> = scan_kernel()
            .hits
            .iter()
            .map(|h| format!("{}: `{}` {} ({:?})", h.file, h.item, h.what, h.problem))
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
        // Rule 5, counted from the normalised code: a commented-out call or an
        // emptied body no longer counts as a use.
        let all = scan_kernel();
        for (n, (file, function, offset, _)) in ALLOWED_WRITES.iter().enumerate() {
            assert!(
                all.writes_used.contains(&n),
                "ALLOWED_WRITES entry `{function}` / `{offset}` in {file} matches no call"
            );
        }
        for (n, (file, item, _)) in PORT_USERS.iter().enumerate() {
            assert!(
                all.ports_used.contains(&n),
                "PORT_USERS entry `{item}` in {file} names no CF8/CFC port"
            );
        }
    }

    #[test]
    fn normalise_strips_comments_literals_and_spacing_and_writes_numbers_in_decimal() {
        let src = "fn a() { pci::config_write32 /* note */ (dev,\n 0x04, // x\n 7u8); \
                   let s = \"config_write16(d, 4, 0)\"; let r = r#\"0xCF8\"#; \
                   let c = '('; let l: &'static str; Port::<u32>::new(\n 0x0CF8\n); }";
        assert_eq!(
            normalise(src),
            "fn a(){pci::config_write32(dev,4,7);let s=\"\";let r=\"\";\
             let c='_';let l:&'static str;Port::<u32>::new(3320);}"
        );
    }

    #[test]
    fn the_scan_catches_the_old_and_the_evasive_patterns() {
        // The controls: R14's original shapes, relay 583's evasions and relay
        // 592's three.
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
            fn commented_name(dev: Device) {
                pci::config_write32 /* note */ (dev, 0x04, 7);
            }
            fn multiline() {
                unsafe { Port::<u32>::new(
                    0xCF8
                ).write(0x8000_0004); }
            }
            fn padded() {
                unsafe { Port::<u32>::new(0x0CF8).write(0x8000_0004); }
            }
            fn fine(dev: Device) {
                pci::config_write32(dev, 0x10, bar0);
                config_write_u16(dev.bus, dev.device, dev.function, 0x3c, 0);
                // config_write_u16(dev.bus, dev.device, dev.function, 0x04, 0);
                let note = "config_write16(dev, 4, 0) at 0xCFC";
            }
        "#;
        let found = scan("drivers/sample.rs", src);
        let got: Vec<(&str, &Problem)> = found
            .hits
            .iter()
            .map(|h| (h.item.as_str(), &h.problem))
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
                ("commented_name", &Problem::CommandLiteral),
                ("raw_port", &Problem::RawPort),
                ("multiline", &Problem::RawPort),
                ("padded", &Problem::RawPort),
            ]
        );
    }

    #[test]
    fn a_commented_out_or_emptied_use_does_not_count() {
        // Relay 592: the allowlist entry for `config_write16`, and the port
        // entry for `config_read_u32`, with their only use commented out or
        // the body emptied. Neither may count as used.
        let src = r#"
            pub fn config_write16(dev: Device, offset: u8, value: u16) {
                // config_write_u16(dev.bus, dev.device, dev.function, offset, value)
                ()
            }
            fn config_read_u32(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
                0
            }
        "#;
        let found = scan("drivers/pci.rs", src);
        assert!(found.hits.is_empty());
        assert!(found.writes_used.is_empty());
        assert!(found.ports_used.is_empty());
    }
}
