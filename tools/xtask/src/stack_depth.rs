// SPDX-License-Identifier: MPL-2.0
//! OT-129 rung 2b.3: `cargo xtask stack-depth`, the static half of the
//! inference stack's depth bound for the signature checks
//! (`docs/THINK-2026-12-13-ot129-2b3-install-admission.md`, 3.1 and 5).
//!
//! The kernel has no stack probes, so nothing at run time says how deep a
//! call chain may go or whether one frame could step over the unmapped
//! extent below the stack. This check reads the final code generation: the
//! per-function frame sizes rustc records (`-Z emit-stack-sizes`, the
//! `.stack_sizes` section) and the call graph from the linked kernel's
//! disassembly. For each entry on the borrowed stack it computes the
//! greatest depth live at once along any call chain, and it **fails on
//! anything it cannot bound**: a cycle, an indirect call, an indirect jump
//! that is not a jump table, a function with no recorded frame, a call
//! into nowhere, a stack pointer moved by a run-time amount, or a function
//! that never returns and is not a known panic path.
//!
//! What it does not see: what an interrupt adds on the interrupted stack.
//! That is the asynchronous reserve, stated below as explicit accounts and
//! reported next to the measured high-water mark.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

/// The stack's own numbers, from the kernel's source of truth.
#[allow(dead_code)]
#[path = "../../../kernel/src/mm/inference_stack_logic.rs"]
mod inference_stack_logic;
/// The layout a `signed-install` kernel has (the included file asks its
/// includer for it).
const INFERENCE_STACK_GUARD_LOW: u64 = inference_stack_logic::GUARD_LOW_WIDE;

/// What `mm::inference_stack::call_on_stack` puts on the new stack before
/// the first frame: the saved `rsp`, the alignment word, the return
/// address. `prologue_is_as_accounted` holds the disassembly to it.
const ENTRY_PROLOGUE: u64 = 24;

/// The timer's entry on the interrupted stack before its Rust body
/// (`arch/x86_64/timer.rs`): the copied interrupt frame (40), fifteen
/// saved registers (120), the frame anchor (8), up to 63 bytes of
/// alignment for the extended-state area, and the call's return address.
const TIMER_ENTRY: u64 = 40 + 120 + 8 + 63 + 8;

/// A ceiling for the extended-state save area the timer's entry reserves.
/// Its real size is what CPUID reports for the enabled components at run
/// time (832 bytes for x87, SSE and AVX; 2,696 with AVX-512; about 11 KiB
/// with AMX tiles, which this kernel does not enable).
const XSAVE_CEILING: u64 = 16 * 1024;

/// The account for the timer's Rust body when its own call graph cannot be
/// bounded: the size of a kernel thread's stack. The same body already
/// runs on every 32 KiB thread stack, on top of whatever that thread was
/// doing, so it cannot need more than this without overflowing those
/// first. A declared account, not a derived bound; the report says which
/// of the two it used.
const THREAD_STACK: u64 = 32 * 1024;

/// Functions that never return and end in the panic handler, which halts
/// the machine (the kernel aborts on panic). A chain is not followed into
/// them: an overflow on a path that is already a halt is a halt.
const PANIC_PATHS: &[&str] = &[
    "core::panicking::",
    "core::option::expect_failed",
    "core::option::unwrap_failed",
    "core::result::unwrap_failed",
    "alloc::alloc::handle_alloc_error",
    "alloc::raw_vec::handle_error",
    "alloc::raw_vec::capacity_overflow",
    "core::slice::index::",
    "::len_mismatch_fail",
    "::precondition_check",
    "::assert_failed",
    "core::str::slice_error_fail",
    "core::cell::panic_",
    "rust_begin_unwind",
    "__rust_alloc_error_handler",
    "__rg_oom",
];

/// One function of the disassembly.
#[derive(Debug, Default, Clone)]
struct Function {
    name: String,
    /// Direct calls and direct jumps out of the function (tail calls), by
    /// target address.
    callees: BTreeSet<u64>,
    /// Indirect calls, and indirect jumps that are not a jump table.
    indirect: Vec<String>,
    /// `rsp` moved by a run-time amount, or loaded from elsewhere.
    dynamic_rsp: Vec<String>,
    returns: bool,
    leaves_by_jump: bool,
    /// Bytes pushed and subtracted from `rsp`, added up over the whole
    /// body: an upper bound for hand-written assembly with no recorded
    /// frame.
    pushed: u64,
}

/// The kernel's functions by address.
#[derive(Debug, Default)]
pub struct Graph {
    functions: BTreeMap<u64, Function>,
}

fn hex(text: &str) -> Option<u64> {
    u64::from_str_radix(text.trim_start_matches("0x"), 16).ok()
}

/// `llvm-objdump -d --no-show-raw-insn --demangle` (AT&T syntax) as a call
/// graph. Functions are told apart by address; names are for the entries,
/// the panic paths and the report.
pub fn parse_disassembly(text: &str) -> Graph {
    struct Jump {
        from: u64,
        to: u64,
    }
    let mut graph = Graph::default();
    let mut current: Option<u64> = None;
    let mut recent: Vec<String> = Vec::new();
    let mut jumps: Vec<Jump> = Vec::new();
    for line in text.lines() {
        // `ffffffff80001000 <name>:`
        if let Some(rest) = line.strip_suffix(">:")
            && let Some((addr, name)) = rest.split_once(" <")
            && addr.len() == 16
            && let Some(addr) = hex(addr)
        {
            graph.functions.insert(
                addr,
                Function {
                    name: name.to_string(),
                    ..Function::default()
                },
            );
            current = Some(addr);
            recent.clear();
            continue;
        }
        let Some(at) = current else { continue };
        // `ffffffff80001004:      \tcallq\t0xffffffff80002000 <name>`
        let Some((_, body)) = line.trim_start().split_once(':') else {
            continue;
        };
        let body = body.trim();
        if body.is_empty() {
            continue;
        }
        let (op, args) = body
            .split_once(|c: char| c.is_whitespace())
            .map_or((body, ""), |(op, args)| (op, args.trim()));
        let function = graph.functions.get_mut(&at).expect("current function");
        let target = || args.split_whitespace().next().and_then(hex);
        if op.starts_with("ret") || op.starts_with("iret") || op.starts_with("sysret") {
            function.returns = true;
        } else if op.starts_with("call") {
            match (args.starts_with('*'), target()) {
                (false, Some(to)) => {
                    function.callees.insert(to);
                }
                _ => function.indirect.push(body.to_string()),
            }
        } else if op.starts_with('j') {
            if args.starts_with('*') {
                // A jump table: `movslq (%base,%index,4), %r`, `addq
                // %base, %r`, `jmpq *%r`. It stays inside the function.
                let table = recent
                    .iter()
                    .any(|i| i.starts_with("movslq") && i.contains(",4)"))
                    && recent.iter().any(|i| i.starts_with("addq"));
                if !table {
                    function.indirect.push(body.to_string());
                    function.leaves_by_jump = true;
                }
            } else if let Some(to) = target() {
                jumps.push(Jump { from: at, to });
            }
        } else if op.starts_with("push") {
            function.pushed += 8;
        } else if args.ends_with("%rsp") && !args.starts_with("%rsp") {
            // An instruction that writes `rsp`.
            let amount = args
                .strip_prefix('$')
                .and_then(|a| a.split(',').next())
                .and_then(hex);
            match (op, amount) {
                ("subq", Some(n)) => function.pushed += n,
                ("addq", Some(_)) | ("andq", Some(_)) => {}
                ("leaq", _) if args.contains("(%rsp)") || args.contains("(%rbp)") => {}
                ("movq", _) if args.starts_with("%rbp") => {}
                _ => function.dynamic_rsp.push(body.to_string()),
            }
        }
        recent.push(body.to_string());
        if recent.len() > 3 {
            recent.remove(0);
        }
    }
    // A direct jump that lands in another function is a tail call.
    for jump in jumps {
        let owner = graph
            .functions
            .range(..=jump.to)
            .next_back()
            .map(|(addr, _)| *addr);
        if owner != Some(jump.from) {
            let function = graph.functions.get_mut(&jump.from).expect("jump source");
            function.callees.insert(jump.to);
            function.leaves_by_jump = true;
        }
    }
    graph
}

/// The `.stack_sizes` section's bytes: for each function, its address
/// (8 bytes, little-endian) and its frame size (ULEB128).
pub fn parse_stack_sizes(section: &[u8]) -> Result<BTreeMap<u64, u64>, String> {
    let mut sizes = BTreeMap::new();
    let mut at = 0;
    while at < section.len() {
        let addr = section
            .get(at..at + 8)
            .ok_or("`.stack_sizes` ends inside an address")?;
        let addr = u64::from_le_bytes(addr.try_into().expect("8 bytes"));
        at += 8;
        let mut size = 0u64;
        let mut shift = 0;
        loop {
            let byte = *section.get(at).ok_or("`.stack_sizes` ends inside a size")?;
            at += 1;
            if shift >= 64 {
                return Err("`.stack_sizes` holds a size over 64 bits".to_string());
            }
            size |= u64::from(byte & 0x7f) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                break;
            }
        }
        sizes.insert(addr, size);
    }
    Ok(sizes)
}

/// The named section of a 64-bit little-endian ELF file.
pub fn elf_section<'a>(elf: &'a [u8], wanted: &str) -> Result<&'a [u8], String> {
    let short = || format!("the ELF file is too short for its `{wanted}` section");
    let u16_at = |at: usize| {
        elf.get(at..at + 2)
            .map(|b| u16::from_le_bytes(b.try_into().expect("2 bytes")) as usize)
            .ok_or_else(short)
    };
    let u32_at = |at: usize| {
        elf.get(at..at + 4)
            .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")) as usize)
            .ok_or_else(short)
    };
    let u64_at = |at: usize| {
        elf.get(at..at + 8)
            .map(|b| u64::from_le_bytes(b.try_into().expect("8 bytes")) as usize)
            .ok_or_else(short)
    };
    if elf.get(..6) != Some(b"\x7fELF\x02\x01") {
        return Err("not a 64-bit little-endian ELF file".to_string());
    }
    let table = u64_at(0x28)?;
    let entry = u16_at(0x3a)?;
    let count = u16_at(0x3c)?;
    let names = u16_at(0x3e)?;
    let header = |index: usize| table + index * entry;
    let names_at = u64_at(header(names) + 0x18)?;
    for index in 0..count {
        let name_at = names_at + u32_at(header(index))?;
        let name = elf.get(name_at..).ok_or_else(short)?;
        let name = &name[..name.iter().position(|b| *b == 0).ok_or_else(short)?];
        if name == wanted.as_bytes() {
            let offset = u64_at(header(index) + 0x18)?;
            let size = u64_at(header(index) + 0x20)?;
            return elf.get(offset..offset + size).ok_or_else(short);
        }
    }
    Err(format!(
        "the ELF file has no `{wanted}` section (build with -Z emit-stack-sizes)"
    ))
}

/// The deepest chain from one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    pub entry: String,
    /// Frames and return addresses, entry first.
    pub depth: u64,
    /// The chain that gives it, by function name with its frame.
    pub chain: Vec<(String, u64)>,
    /// The largest single frame any chain from the entry can reach.
    pub largest_frame: u64,
    pub reachable: usize,
}

impl Graph {
    /// A known panic entry point, or a function that never returns and
    /// calls nothing but panic paths (the closure of an `unwrap_or_else(||
    /// panic!(..))`, an `expect` wrapper).
    fn is_panic_path(&self, addr: u64, seen: &mut BTreeSet<u64>) -> bool {
        let Some(function) = self.functions.get(&addr) else {
            return false;
        };
        if PANIC_PATHS.iter().any(|p| function.name.contains(p)) {
            return true;
        }
        if !Self::diverges(function) || function.callees.is_empty() || !seen.insert(addr) {
            return false;
        }
        function
            .callees
            .iter()
            .all(|callee| self.is_panic_path(*callee, seen))
    }

    /// Never returns: no return instruction and no jump out.
    fn diverges(function: &Function) -> bool {
        !function.returns && !function.leaves_by_jump
    }

    pub fn entries(&self, is_entry: impl Fn(&str) -> bool) -> Vec<u64> {
        self.functions
            .iter()
            .filter(|(_, f)| is_entry(&f.name))
            .map(|(addr, _)| *addr)
            .collect()
    }

    /// The bound for `entry`, or every reason there is none.
    pub fn bound(&self, entry: u64, sizes: &BTreeMap<u64, u64>) -> Result<Bound, Vec<String>> {
        enum State {
            Open,
            Done(u64, Option<u64>),
        }
        let mut state: BTreeMap<u64, State> = BTreeMap::new();
        let mut problems: BTreeSet<String> = BTreeSet::new();
        let mut largest = 0;
        // Depth-first, without recursion: (function, callees still to do).
        let mut work: Vec<(u64, Vec<u64>)> = Vec::new();
        let open = |addr: u64,
                    work: &mut Vec<(u64, Vec<u64>)>,
                    state: &mut BTreeMap<u64, State>,
                    problems: &mut BTreeSet<String>| {
            let Some(function) = self.functions.get(&addr) else {
                problems.insert(format!("a call to {addr:#x}, which is not a function"));
                state.insert(addr, State::Done(0, None));
                return;
            };
            for site in &function.indirect {
                problems.insert(format!("indirect transfer in {}: {site}", function.name));
            }
            for site in &function.dynamic_rsp {
                problems.insert(format!(
                    "the stack pointer is set at run time in {}: {site}",
                    function.name
                ));
            }
            state.insert(addr, State::Open);
            let follow = if Self::diverges(function) {
                if !self.is_panic_path(addr, &mut BTreeSet::new()) {
                    problems.insert(format!(
                        "{} never returns and is not a known panic path",
                        function.name
                    ));
                }
                Vec::new()
            } else {
                function.callees.iter().copied().collect()
            };
            work.push((addr, follow));
        };
        open(entry, &mut work, &mut state, &mut problems);
        while let Some((addr, todo)) = work.last_mut() {
            let addr = *addr;
            if let Some(next) = todo.pop() {
                match state.get(&next) {
                    None => open(next, &mut work, &mut state, &mut problems),
                    Some(State::Open) => {
                        let name = |a: u64| {
                            self.functions
                                .get(&a)
                                .map_or_else(|| format!("{a:#x}"), |f| f.name.clone())
                        };
                        problems.insert(format!("recursion through {}", name(next)));
                    }
                    Some(State::Done(..)) => {}
                }
                continue;
            }
            work.pop();
            let function = &self.functions[&addr];
            // A recorded frame, or for hand-written assembly everything
            // its body pushes.
            let own = sizes.get(&addr).copied().unwrap_or(function.pushed);
            largest = largest.max(own);
            let mut best = (own, None);
            if !Self::diverges(function) {
                for callee in &function.callees {
                    if let Some(State::Done(depth, _)) = state.get(callee) {
                        // The call's return address, then the callee.
                        let through = own + 8 + depth;
                        if through > best.0 {
                            best = (through, Some(*callee));
                        }
                    }
                }
            }
            state.insert(addr, State::Done(best.0, best.1));
        }
        if !problems.is_empty() {
            return Err(problems.into_iter().collect());
        }
        let mut chain = Vec::new();
        let mut at = Some(entry);
        while let Some(addr) = at {
            let Some(State::Done(_, next)) = state.get(&addr) else {
                break;
            };
            let function = &self.functions[&addr];
            chain.push((
                function.name.clone(),
                sizes.get(&addr).copied().unwrap_or(function.pushed),
            ));
            at = *next;
        }
        let Some(State::Done(depth, _)) = state.get(&entry) else {
            unreachable!("the entry was closed");
        };
        Ok(Bound {
            entry: self.functions[&entry].name.clone(),
            depth: *depth,
            chain,
            largest_frame: largest,
            reachable: state.len(),
        })
    }

    /// `call_on_stack`'s switch is the five instructions this module's
    /// `ENTRY_PROLOGUE` accounts for, in every instance.
    pub fn prologue_is_as_accounted(text: &str) -> Result<usize, String> {
        let lines: Vec<&str> = text
            .lines()
            .filter_map(|l| l.trim_start().split_once(':').map(|(_, body)| body.trim()))
            .collect();
        let squeeze = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut found = 0;
        for (at, line) in lines.iter().enumerate() {
            if squeeze(line) != "callq *%rdx" {
                continue;
            }
            let before: Vec<String> = lines[at.saturating_sub(4)..at]
                .iter()
                .map(|l| squeeze(l))
                .collect();
            if before
                == [
                    "movq %rsp, %rax",
                    "movq %rsi, %rsp",
                    "pushq %rax",
                    "subq $0x8, %rsp",
                ]
            {
                found += 1;
            }
        }
        if found == 0 {
            return Err(
                "no stack switch of the accounted shape (save rsp, load the new one, push, \
                 align, call) was found in the kernel"
                    .to_string(),
            );
        }
        Ok(found)
    }
}

/// What the check concluded for one code generation.
pub struct Report {
    pub lines: Vec<String>,
    pub failures: Vec<String>,
}

fn short(name: &str) -> String {
    match name.char_indices().nth(110) {
        Some((at, _)) => format!("{}…", &name[..at]),
        None => name.to_string(),
    }
}

/// The whole check on one kernel's disassembly and frame sizes.
pub fn check(disassembly: &str, sizes: &BTreeMap<u64, u64>) -> Report {
    use inference_stack_logic as stack;
    let graph = parse_disassembly(disassembly);
    let mut lines = Vec::new();
    let mut failures = Vec::new();
    let capacity = stack::SIZE - stack::CANARY_LEN as u64;
    let gap_limit = stack::GUARD_LOW;

    match Graph::prologue_is_as_accounted(disassembly) {
        Ok(n) => lines.push(format!(
            "stack switch: {n} instance(s), each {ENTRY_PROLOGUE} bytes before the first frame"
        )),
        Err(e) => failures.push(e),
    }

    // The interrupt bodies that can run on the interrupted stack.
    let mut deepest_body = 0;
    let mut bodies = 0;
    for (addr, function) in &graph.functions {
        let name = function.name.as_str();
        if !(name == "timer_rust_handler"
            || name.ends_with("_ipi_body")
            || name.ends_with("_interrupt_body"))
        {
            continue;
        }
        bodies += 1;
        match graph.bound(*addr, sizes) {
            Ok(bound) => {
                deepest_body = deepest_body.max(bound.depth);
                lines.push(format!(
                    "interrupt body {name}: {} bytes (derived)",
                    bound.depth
                ));
            }
            Err(why) => {
                deepest_body = deepest_body.max(THREAD_STACK);
                lines.push(format!(
                    "interrupt body {name}: NOT bounded by this check ({} reason(s); the \
                     first: {}). Accounted at a thread stack's size, {THREAD_STACK} bytes: \
                     a declared account, not a derived bound",
                    why.len(),
                    short(why.first().map_or("", String::as_str))
                ));
            }
        }
    }
    if bodies == 0 {
        failures.push("the kernel has no interrupt bodies by the names this check knows".into());
    }
    // The device and IPI entries push no more than the timer's entry does.
    let reserve = TIMER_ENTRY + XSAVE_CEILING + deepest_body;
    lines.push(format!(
        "asynchronous reserve: {reserve} bytes (entry {TIMER_ENTRY}, extended state up to \
         {XSAVE_CEILING}, deepest body {deepest_body})"
    ));

    // The two entries on the borrowed stack.
    let entries = graph.entries(|name| {
        name.starts_with("kernel::mm::inference_stack::call_on_stack::trampoline::<")
            && name.contains("kernel::signed_install::check_under::{closure")
    });
    if entries.len() != 2 {
        failures.push(format!(
            "expected the two signature-check entries on the inference stack, found {}",
            entries.len()
        ));
    }
    let mut largest_frame = 0;
    for entry in entries {
        match graph.bound(entry, sizes) {
            Ok(bound) => {
                let total = ENTRY_PROLOGUE + bound.depth + reserve;
                largest_frame = largest_frame.max(bound.largest_frame);
                lines.push(format!(
                    "entry {}: call chain {} bytes over {} frames ({} functions reachable); \
                     with the switch and the reserve {} of {} bytes",
                    short(&bound.entry),
                    bound.depth,
                    bound.chain.len(),
                    bound.reachable,
                    total,
                    capacity
                ));
                for (name, frame) in &bound.chain {
                    lines.push(format!("    {frame:>6}  {}", short(name)));
                }
                if total > capacity {
                    failures.push(format!(
                        "entry {} needs {total} bytes; the stack has {capacity}",
                        bound.entry
                    ));
                }
            }
            Err(why) => failures.push(format!(
                "entry {} cannot be bounded: {}",
                graph.functions[&entry].name,
                why.join("; ")
            )),
        }
    }
    // No probes: one frame larger than the unmapped extent could step over
    // it. (Depth that accumulates over calls is caught at the first page.)
    let gap = largest_frame.max(XSAVE_CEILING + 63) + 8;
    lines.push(format!(
        "largest untouched gap: {gap} bytes (largest frame {largest_frame}); the unmapped \
         extent below the stack is {gap_limit}"
    ));
    if gap >= gap_limit {
        failures.push(format!(
            "a frame of {largest_frame} bytes could step over the {gap_limit}-byte unmapped extent"
        ));
    }

    // The inventory's hashing, on the caller's own stack.
    let hashing = graph.entries(|name| name == "signed_manifest_core::fresh::check_inventory");
    match hashing.as_slice() {
        [entry] => match graph.bound(*entry, sizes) {
            Ok(bound) => {
                lines.push(format!(
                    "hashing (check_inventory, on the caller's stack): call chain {} bytes \
                     over {} frames; a {THREAD_STACK}-byte thread stack leaves {} for the \
                     syscall's chain above it and an interrupt",
                    bound.depth,
                    bound.chain.len(),
                    THREAD_STACK.saturating_sub(bound.depth)
                ));
                for (name, frame) in &bound.chain {
                    lines.push(format!("    {frame:>6}  {}", short(name)));
                }
                if bound.depth >= THREAD_STACK / 2 {
                    failures.push(format!(
                        "the hashing's own chain is {} bytes, half a thread stack or more",
                        bound.depth
                    ));
                }
            }
            Err(why) => failures.push(format!(
                "the hashing's chain cannot be bounded: {}",
                why.join("; ")
            )),
        },
        other => failures.push(format!(
            "expected one `check_inventory`, found {}",
            other.len()
        )),
    }
    Report { lines, failures }
}

/// `llvm-objdump` from the pinned toolchain's `llvm-tools-preview`.
pub fn disassemble(elf: &Path) -> Result<String, String> {
    let sysroot = Command::new("rustc")
        .args(["--print", "sysroot"])
        .output()
        .map_err(|e| format!("rustc --print sysroot: {e}"))?;
    let objdump = Path::new(String::from_utf8_lossy(&sysroot.stdout).trim())
        .join("lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-objdump");
    let out = Command::new(&objdump)
        .args(["-d", "--no-show-raw-insn", "--demangle"])
        .arg(elf)
        .output()
        .map_err(|e| format!("run {} (llvm-tools-preview): {e}", objdump.display()))?;
    if !out.status.success() {
        return Err(format!("llvm-objdump failed on {}", elf.display()));
    }
    String::from_utf8(out.stdout).map_err(|_| "llvm-objdump wrote non-UTF-8 output".to_string())
}

/// The check on a built kernel.
pub fn check_elf(elf: &Path) -> Result<Report, String> {
    let bytes = std::fs::read(elf).map_err(|e| format!("read {}: {e}", elf.display()))?;
    let sizes = parse_stack_sizes(elf_section(&bytes, ".stack_sizes")?)?;
    Ok(check(&disassemble(elf)?, &sizes))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disassembly by hand: `entry` calls `a` and `b`; `a` calls `leaf`;
    /// `b` tail-jumps to `leaf` and has a jump table; a panic path hangs
    /// off `a`.
    const SMALL: &str = "\
0000000000001000 <entry>:
    1000:\tpushq\t%rbp
    1001:\tcallq\t0x2000 <a>
    1006:\tcallq\t0x3000 <b>
    100b:\tretq

0000000000002000 <a>:
    2000:\tsubq\t$0x100, %rsp
    2007:\tcallq\t0x4000 <leaf>
    200c:\tcallq\t0x5000 <core::panicking::panic_fmt>
    2011:\tretq

0000000000003000 <b>:
    3000:\tmovslq\t(%rcx,%rax,4), %rax
    3004:\taddq\t%rcx, %rax
    3007:\tjmpq\t*%rax
    3009:\tjmp\t0x4000 <leaf>

0000000000004000 <leaf>:
    4000:\tretq

0000000000005000 <core::panicking::panic_fmt>:
    5000:\tcallq\t0x6000 <huge>
    5005:\tud2

0000000000006000 <huge>:
    6000:\tretq
";

    fn sizes(pairs: &[(u64, u64)]) -> BTreeMap<u64, u64> {
        pairs.iter().copied().collect()
    }

    fn small_sizes() -> BTreeMap<u64, u64> {
        sizes(&[
            (0x1000, 16),
            (0x2000, 264),
            (0x3000, 40),
            (0x4000, 8),
            (0x5000, 24),
            (0x6000, 1_000_000),
        ])
    }

    #[test]
    fn the_deepest_chain_is_frames_plus_return_addresses() {
        let graph = parse_disassembly(SMALL);
        let bound = graph.bound(0x1000, &small_sizes()).expect("bounded");
        // entry 16, the call 8, a 264, the call 8, then the deeper of leaf
        // (8) and the panic path's own frame (24, not followed into `huge`).
        assert_eq!(bound.depth, 16 + 8 + 264 + 8 + 24);
        assert_eq!(
            bound.chain.iter().map(|(_, f)| *f).collect::<Vec<_>>(),
            [16, 264, 24]
        );
        // `huge` is behind the panic path and is not reached.
        assert_eq!(bound.largest_frame, 264);
        assert_eq!(bound.reachable, 5);
    }

    #[test]
    fn a_tail_jump_is_an_edge_and_a_jump_table_is_not() {
        let graph = parse_disassembly(SMALL);
        let b = &graph.functions[&0x3000];
        assert_eq!(b.callees.iter().copied().collect::<Vec<_>>(), [0x4000]);
        assert!(b.indirect.is_empty());
        assert_eq!(
            graph.bound(0x3000, &small_sizes()).unwrap().depth,
            40 + 8 + 8
        );
    }

    #[test]
    fn recursion_is_refused() {
        let text = SMALL.replace(
            "    4000:\tretq",
            "    4000:\tcallq\t0x2000 <a>\n    4005:\tretq",
        );
        let why = parse_disassembly(&text)
            .bound(0x1000, &small_sizes())
            .unwrap_err();
        assert!(
            why.iter().any(|w| w.starts_with("recursion through ")),
            "{why:?}"
        );
    }

    #[test]
    fn an_indirect_call_is_refused() {
        let text = SMALL.replace("callq\t0x4000 <leaf>", "callq\t*0x18(%rax)");
        let why = parse_disassembly(&text)
            .bound(0x1000, &small_sizes())
            .unwrap_err();
        assert!(
            why.iter()
                .any(|w| w == "indirect transfer in a: callq\t*0x18(%rax)"),
            "{why:?}"
        );
    }

    #[test]
    fn an_indirect_jump_that_is_not_a_table_is_refused() {
        let text = SMALL.replace("    3000:\tmovslq\t(%rcx,%rax,4), %rax\n", "");
        let why = parse_disassembly(&text)
            .bound(0x1000, &small_sizes())
            .unwrap_err();
        assert!(
            why.iter().any(|w| w.contains("indirect transfer in b")),
            "{why:?}"
        );
    }

    #[test]
    fn a_run_time_stack_adjustment_is_refused() {
        let text = SMALL.replace("subq\t$0x100, %rsp", "subq\t%rax, %rsp");
        let why = parse_disassembly(&text)
            .bound(0x1000, &small_sizes())
            .unwrap_err();
        assert!(
            why.iter()
                .any(|w| w.starts_with("the stack pointer is set at run time in a")),
            "{why:?}"
        );
    }

    #[test]
    fn a_diverging_function_must_be_a_known_panic_path() {
        let text = SMALL.replace("core::panicking::panic_fmt", "spin_forever");
        let why = parse_disassembly(&text)
            .bound(0x1000, &small_sizes())
            .unwrap_err();
        assert_eq!(
            why,
            ["spin_forever never returns and is not a known panic path"]
        );
    }

    #[test]
    fn a_call_into_nowhere_is_refused() {
        let text = SMALL.replace("callq\t0x3000 <b>", "callq\t0x9000 <gone>");
        let why = parse_disassembly(&text)
            .bound(0x1000, &small_sizes())
            .unwrap_err();
        assert_eq!(why, ["a call to 0x9000, which is not a function"]);
    }

    #[test]
    fn assembly_without_a_recorded_frame_counts_what_it_pushes() {
        let mut sizes = small_sizes();
        sizes.remove(&0x1000);
        sizes.remove(&0x2000);
        let bound = parse_disassembly(SMALL).bound(0x1000, &sizes).unwrap();
        // entry pushes 8; a subtracts 0x100.
        assert_eq!(bound.depth, 8 + 8 + 256 + 8 + 24);
    }

    /// `.stack_sizes` by hand: two entries, the second with a two-byte
    /// ULEB128 size (0xaa78 = 43,640, the ML-DSA verifier's frame).
    #[test]
    fn stack_sizes_bytes() {
        let bytes = [
            0x00, 0x10, 0x00, 0x80, 0xff, 0xff, 0xff, 0xff, 0x18, // 0xffffffff80001000: 24
            0x00, 0x20, 0x00, 0x80, 0xff, 0xff, 0xff, 0xff, 0xf8, 0xd4,
            0x02, // …2000: 43,640
        ];
        assert_eq!(
            parse_stack_sizes(&bytes).unwrap(),
            sizes(&[(0xffff_ffff_8000_1000, 24), (0xffff_ffff_8000_2000, 43_640)])
        );
        assert!(parse_stack_sizes(&bytes[..12]).is_err());
        assert!(parse_stack_sizes(&bytes[..18]).is_err());
    }

    #[test]
    fn the_stack_switch_shape() {
        let good = "\
 10:\tmovq\t%rsp, %rax
 13:\tmovq\t%rsi, %rsp
 16:\tpushq\t%rax
 17:\tsubq\t$0x8, %rsp
 1b:\tcallq\t*%rdx
";
        assert_eq!(Graph::prologue_is_as_accounted(good), Ok(1));
        let more = good.replace("subq\t$0x8, %rsp", "subq\t$0x18, %rsp");
        assert!(Graph::prologue_is_as_accounted(&more).is_err());
    }

    #[test]
    fn a_diverging_closure_that_only_panics_is_a_panic_path() {
        // `wrapper` never returns and calls only the panic entry.
        let text = SMALL.replace(
            "    200c:\tcallq\t0x5000 <core::panicking::panic_fmt>",
            "    200c:\tcallq\t0x7000 <kernel::thing::{closure#0}>",
        ) + "\n0000000000007000 <kernel::thing::{closure#0}>:\n    7000:\tcallq\t0x5000 <core::panicking::panic_fmt>\n    7005:\tud2\n";
        let mut sizes = small_sizes();
        sizes.insert(0x7000, 48);
        let bound = parse_disassembly(&text).bound(0x1000, &sizes).unwrap();
        assert_eq!(bound.depth, 16 + 8 + 264 + 8 + 48);
    }
}
