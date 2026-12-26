// SPDX-License-Identifier: MPL-2.0
//! `cargo xtask stack-depth`: what a kernel stack is asked to hold, read from
//! a built kernel. Written for OT-129 rung 2b.3 (the inference stack's depth
//! bound for the signature checks: `docs/THINK-2026-12-13-ot129-2b3-install-admission.md`,
//! 3.1 and 5) and used by OT-134 for the interrupt entries and for named
//! chains (`--chain`). On a kernel without the signed installer, the
//! sections about it say "not in this kernel".
//!
//! The kernel has no stack probes, so nothing at run time says how deep a
//! call chain may go or whether one frame could step over the unmapped
//! extent below the stack. This check reads the final code generation: the
//! per-function frame sizes rustc records (`-Z emit-stack-sizes`, the
//! `.stack_sizes` section) and the call graph from the linked kernel's
//! disassembly. It bounds three things, and **fails on anything it cannot
//! bound**:
//!
//! 1. each signature check's call chain on the borrowed stack;
//! 2. what a maskable interrupt adds below the interrupted stack pointer:
//!    every entry stub that ends in `iretq`, with its register saves, its
//!    extended-state area and the whole call chain of its handler;
//! 3. the hashing on the caller's own stack, from the base of that stack:
//!    every chain of callers that reaches `check_inventory`, the hashing's
//!    own chain below it, and an interrupt on top.
//!
//! Not bounded means: a cycle, an indirect call, an indirect jump that is
//! not a jump table, a function with no recorded frame and no reviewed
//! account, a call into nowhere, a stack pointer moved by a run-time
//! amount, a function that never returns and is neither a known panic path
//! nor a halt of the one accepted shape (direct calls only, ending in a
//! `cli; hlt` loop), or
//! a caller chain that reaches the hashing through a pointer. None of these is given a stand-in
//! number (relay 1026, F1 to F3).
//!
//! The extended-state area an entry reserves is the kernel's own cap
//! ([`XSAVE_AREA`]). What the check takes on trust, and says so in its
//! report: the size of a kernel thread's stack ([`THREAD_STACK`]); that
//! the non-maskable interrupt and the double fault have their own stacks; and
//! that interrupts do not nest on one stack. An interrupt gate masks the
//! next interrupt, but a handler's code could unmask: the locks restore
//! the saved state with a conditional `sti`, which this check cannot tell
//! from an unconditional one.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

/// The stack's own numbers, from the kernel's source of truth.
#[allow(dead_code)]
#[path = "../../../kernel/src/mm/inference_stack_logic.rs"]
mod inference_stack_logic;

/// What `mm::inference_stack::call_on_stack` puts on the new stack before
/// the first frame: the saved `rsp`, the alignment word, the return
/// address. `prologue_is_as_accounted` holds the disassembly to it.
const ENTRY_PROLOGUE: u64 = 24;

/// The kernel's own rule for the extended-state area it publishes.
#[allow(dead_code)]
#[path = "../../../kernel/src/arch/x86_64/fpu_logic.rs"]
mod fpu_logic;

/// The extended-state save area an entry stub reserves: at most the
/// kernel's cap. The boot CPU publishes no larger area (`arch/x86_64/
/// fpu.rs`, `publish_policy`: a CPUID that asks for more gets FXSAVE's 512
/// bytes instead), and an application processor that needs more than the
/// published size stays offline. The figure is the kernel's constant, not
/// a copy of it. It does not hold for a kernel built with the cap's
/// kill-switch, `xsave-area-uncapped`, which is never in an image.
pub const XSAVE_AREA: u64 = fpu_logic::XSAVE_AREA_CAP as u64;

#[path = "../../../kernel/src/sched/stack_canary_logic.rs"]
#[allow(dead_code)]
mod stack_canary_logic;

/// The usable part of a kernel thread's stack: `sched/thread.rs`'s
/// `STACK_SIZE` (outside the one test configuration that enlarges it) less
/// the canary in its lowest bytes, which is the kernel's own constant
/// (`sched::stack_canary_logic::BYTES`). **Taken on trust:** this tool does
/// not read `STACK_SIZE`; and with the canary's kill-switch
/// (`kthread-stack-unchecked`, never in an image) the stack has those bytes
/// back.
pub const THREAD_STACK: u64 = 32 * 1024 - stack_canary_logic::BYTES as u64;

/// Functions that leave the stack they are on, for good, by a reviewed
/// shape: interrupts off, the stack pointer loaded from a register, one
/// direct call, and nothing after it. By whole name. The stack canary's
/// failure path (`sched/stack_canary.rs`) moves to the CPU's timer stack
/// this way before it panics: what follows the move is not on the stack
/// this check is measuring, and the function never returns to it.
const LEAVES_ITS_STACK: &[&str] = &["kernel::sched::stack_canary::overflowed"];

/// OT-134 P0b (note 21, B-42): the functions that end the running thread,
/// by whole name. `sched::exit` switches away through the release-one
/// wrapper and is never resumed: the stack it runs on is left, and the
/// thread with it. Its depth is its frames and its callees', down to that
/// switch (whose assembly is counted on this stack, which can only
/// overstate). A function that never returns because its last instruction
/// calls one of these, or a function that does (the return-address
/// refusal's chain to the process kill), is an exit with that depth too;
/// any other way of never returning is still refused.
const ENDS_THE_THREAD: &[&str] = &["kernel::sched::scheduler::exit"];

/// The signed installer's code, by what every symbol of it contains
/// (`kernel/src/signed_install.rs`, OT-129 2b.3: not on `main` yet). The
/// report's two sections about it say "not in this kernel" only when no
/// symbol in the image contains this.
const SIGNED_INSTALL_SYMBOLS: &str = "kernel::signed_install::";
/// The inference stack's switch, likewise, for the stack-switch line.
const STACK_SWITCH_SYMBOLS: &str = "kernel::mm::inference_stack::call_on_stack";
/// The manifest verifier's crate, likewise, for the hashing section.
const MANIFEST_VERIFIER_SYMBOLS: &str = "signed_manifest_core::";

/// Why assembly nobody has accounted for has no number.
const NO_ACCOUNT: &str = "has no recorded frame and no reviewed account";

/// The symbol an entry stub's extended-state reservation names.
const FPU_AREA_SYMBOL: &str = "<FPU_SAVE_AREA_SIZE>";

/// A reviewed account for hand-written assembly, which has no recorded
/// frame. The check holds each account to the code: the function may
/// lower the stack pointer by constants (pushes, subtractions, additions
/// of a negative, `lea` below `rsp`) by no more than `pushes` in total,
/// may align it down by no more than `align` in total, may not do either
/// inside a loop, may reserve an extended-state area exactly when `xsave`
/// says so, and may load the stack pointer only by the instructions in
/// `loads`. Assembly with no account fails the check.
struct Assembly {
    /// The symbol, or its ending when `suffix` is set.
    name: &'static str,
    suffix: bool,
    /// Every constant lowering of `rsp` in the body, added up: each
    /// `push`, `sub $n`, `add $-n` and `lea -n(%rsp)`.
    pushes: u64,
    /// Every constant alignment in the body, added up: `and $-n, %rsp`
    /// can lower `rsp` by up to `n - 1`.
    align: u64,
    /// What is on the stack that the body's own instructions do not show:
    /// the interrupt frame and the alignment the CPU applies before it.
    extra: u64,
    /// Reserves one extended-state area, after aligning down to 64 bytes.
    xsave: bool,
    /// The run-time loads of the stack pointer it performs, each reviewed.
    loads: &'static [&'static str],
}

/// `arch/x86_64/timer.rs`, `idt.rs`, `syscall.rs`, `context.rs`, `fpu.rs`.
const ASSEMBLY: &[Assembly] = &[
    // The timer enters on its own stack, copies its five-word frame to just
    // below the interrupted stack pointer and moves there (`movq %r10,
    // %rsp`): 40 bytes. Then fifteen registers, the flags word and the
    // frame anchor. OT-134 P0b: and the interrupt tail's 64-byte result
    // slot (`sched::irq_tail::TAIL_SLOT_RESERVE`).
    Assembly {
        name: "timer_isr_entry",
        suffix: false,
        pushes: 17 * 8 + 64,
        align: 63,
        extra: 40,
        xsave: true,
        loads: &["movq %r10, %rsp"],
    },
    // A device or IPI vector has no stack of its own: the CPU aligns the
    // interrupted stack pointer to 16 bytes (up to 8 here) and pushes its
    // five-word frame. The stub pushes the swapgs flag (two sites, one
    // taken), fifteen registers, the flags word and the frame anchor.
    // OT-134 P0b: the reschedule IPI's stub is the macro's with the
    // interrupt tail, whose result slot is 64 bytes more.
    Assembly {
        name: "reschedule_ipi_entry",
        suffix: false,
        pushes: 19 * 8 + 64,
        align: 63,
        extra: 48,
        xsave: true,
        loads: &[],
    },
    Assembly {
        name: "_interrupt_entry",
        suffix: true,
        pushes: 19 * 8,
        align: 63,
        extra: 48,
        xsave: true,
        loads: &[],
    },
    Assembly {
        name: "_ipi_entry",
        suffix: true,
        pushes: 19 * 8,
        align: 63,
        extra: 48,
        xsave: true,
        loads: &[],
    },
    // SYSCALL pushes nothing; the stub loads the thread's stack top from
    // per-CPU data, pushes seventeen words and the seventh argument's
    // slot, and returns to the saved frame through `rbx`.
    Assembly {
        name: "syscall_entry",
        suffix: false,
        pushes: 17 * 8 + 16,
        align: 63,
        extra: 0,
        xsave: true,
        loads: &["movq %gs:0x0, %rsp", "movq %rbx, %rsp"],
    },
    Assembly {
        name: "fpu_save_area_asm",
        suffix: false,
        pushes: 0,
        align: 0,
        extra: 0,
        xsave: false,
        loads: &[],
    },
    Assembly {
        name: "fpu_restore_area_asm",
        suffix: false,
        pushes: 0,
        align: 0,
        extra: 0,
        xsave: false,
        loads: &[],
    },
    // An exception's shim: the flags word. Those for a vector with an
    // error code also align the stack for the handler's ABI. Above it the
    // CPU's alignment, its five-word frame and the error code.
    Assembly {
        name: "kernel::arch::x86_64::idt::IDT::{closure#0}::shim",
        suffix: false,
        pushes: 8,
        align: 15,
        extra: 56,
        xsave: false,
        loads: &[],
    },
    // The page fault's: the flags word and `rax` for the user-copy test.
    Assembly {
        name: "kernel::arch::x86_64::idt::page_fault_shim",
        suffix: false,
        pushes: 16,
        align: 15,
        extra: 56,
        xsave: false,
        loads: &[],
    },
    // Six callee-saved registers and an alignment word, then the other
    // thread's stack pointer. What follows the load is on that stack; the
    // check counts it on this one, which can only overstate.
    Assembly {
        name: "context_switch",
        suffix: false,
        pushes: 7 * 8,
        align: 0,
        extra: 0,
        xsave: false,
        loads: &["movq %r8, %rsp"],
    },
    Assembly {
        name: "context_switch_with_release1",
        suffix: false,
        pushes: 7 * 8,
        align: 0,
        extra: 0,
        xsave: false,
        loads: &["movq %r10, %rsp"],
    },
    // `arch/x86_64/syscall.rs`: where a return to ring 3 with a
    // non-canonical address is refused (#270). The first drops one word
    // and runs into the second, which masks interrupts, aligns the stack
    // down to 16 bytes and calls the Rust that kills the process. Neither
    // pushes.
    Assembly {
        name: "user_return_rip_refused_skip8",
        suffix: false,
        pushes: 0,
        align: 0,
        extra: 0,
        xsave: false,
        loads: &[],
    },
    Assembly {
        name: "user_return_rip_refused",
        suffix: false,
        pushes: 0,
        align: 15,
        extra: 0,
        xsave: false,
        loads: &[],
    },
    Assembly {
        name: "context_switch_with_release2",
        suffix: false,
        pushes: 7 * 8,
        align: 0,
        extra: 0,
        xsave: false,
        loads: &["movq %r10, %rsp"],
    },
];

/// Where a kernel stack begins: a function with nothing above it. The
/// chain of callers above the hashing must end in one of these.
const STACK_BASES: &[&str] = &["syscall_entry"];

/// Functions that end in `iretq` and are not an interrupt's entry: they
/// leave for ring 3.
const RETURNS_TO_USER: &[&str] = &["enter_userspace_trampoline", "syscall_exit_iretq"];

/// Exception entries (vectors below 32) and their handlers. A synchronous
/// fault inside a signature check or the hashing is a fault in that code,
/// not an event that arrives from outside, and in ring 0 it stops the
/// machine: those are counted in the report and are not part of the
/// asynchronous reserve.
const EXCEPTION_ENTRIES: &str = "kernel::arch::x86_64::idt::";

/// The function that fills the interrupt table (`idt.rs`, the `IDT`
/// static's initialiser, however the compiler names its pieces). Every
/// code address it loads is an installed handler.
const IDT_BUILDER: &str = "kernel::arch::x86_64::idt::IDT::{closure#0}";

/// What an exception handler is to a stack it interrupts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Exception {
    /// Arrives on the interrupted stack and never returns: the machine
    /// check (no stack of its own, `idt.rs`) and the shutdown's stop IPI.
    /// It runs on that stack before it halts, so its depth is part of the
    /// reserve (design note, 3.1; relay 1030, h). As the check stands none
    /// can be bounded: a function that never returns is refused unless it
    /// is a panic path, and a panic path is not followed (relay 1035, h).
    ArrivesAndHalts,
    /// `idt.rs` gives it a stack of its own. **Taken on trust:** the stack
    /// index is set in the table at run time and is not read here.
    OwnStack,
    /// A synchronous fault: a fault in the code that raised it.
    Fault,
}

/// Every exception handler `idt.rs` installs, by its **whole** name. An
/// installed exception entry must be, or reach through its shim, exactly
/// one of these: a handler under any other name, however close, is not a
/// handler this check has read (relay 1044, F3).
const EXCEPTION_HANDLERS: &[(&str, Exception)] = &[
    (
        "kernel::arch::x86_64::idt::machine_check",
        Exception::ArrivesAndHalts,
    ),
    (
        "kernel::arch::x86_64::cpu_stop::stop_ipi",
        Exception::ArrivesAndHalts,
    ),
    (
        "kernel::arch::x86_64::idt::double_fault",
        Exception::OwnStack,
    ),
    ("kernel::arch::x86_64::idt::nmi", Exception::OwnStack),
    ("kernel::arch::x86_64::idt::divide_error", Exception::Fault),
    ("kernel::arch::x86_64::idt::debug", Exception::Fault),
    ("kernel::arch::x86_64::idt::breakpoint", Exception::Fault),
    ("kernel::arch::x86_64::idt::overflow", Exception::Fault),
    ("kernel::arch::x86_64::idt::bound_range", Exception::Fault),
    (
        "kernel::arch::x86_64::idt::invalid_opcode",
        Exception::Fault,
    ),
    (
        "kernel::arch::x86_64::idt::device_not_available",
        Exception::Fault,
    ),
    ("kernel::arch::x86_64::idt::invalid_tss", Exception::Fault),
    (
        "kernel::arch::x86_64::idt::segment_not_present",
        Exception::Fault,
    ),
    (
        "kernel::arch::x86_64::idt::stack_segment_fault",
        Exception::Fault,
    ),
    (
        "kernel::arch::x86_64::idt::general_protection_fault",
        Exception::Fault,
    ),
    ("kernel::arch::x86_64::idt::page_fault", Exception::Fault),
    (
        "kernel::arch::x86_64::idt::x87_floating_point",
        Exception::Fault,
    ),
    (
        "kernel::arch::x86_64::idt::alignment_check",
        Exception::Fault,
    ),
    (
        "kernel::arch::x86_64::idt::simd_floating_point",
        Exception::Fault,
    ),
];

/// The machine check's handler, as the recorded list names it.
pub const MACHINE_CHECK: &str = "kernel::arch::x86_64::idt::machine_check";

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

/// What control does after one instruction, as far as its own function is
/// concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// On to the next instruction (an indirect call included: it is taken
    /// to return; `hlt` and `int3` included: an interrupt, or the
    /// breakpoint handler, comes back to the next instruction).
    Fall,
    /// `int3`: the padding between functions. Reached by falling into
    /// it, control goes on (the breakpoint handler returns); but it is
    /// never where a jump table lands.
    Pad,
    /// `ret`, `iretq`, `sysretq`.
    Return,
    /// `ud2`: a fatal trap in ring 0. Nothing follows.
    Stop,
    /// A direct call.
    Call(u64),
    /// `jmp` to an address.
    Jump(u64),
    /// A conditional branch to an address: taken or not.
    Branch(u64),
    /// An indirect jump through a jump table: stays in the function,
    /// lands anywhere in it.
    Table,
    /// Any other indirect jump: leaves to somewhere unknown.
    Wild,
}

/// The ways control can leave one function, over every path from its
/// entry.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Exits {
    /// A return instruction is reachable.
    returns: bool,
    /// An indirect jump that is not a jump table is reachable.
    wild: bool,
    /// Control can run past the function's last instruction, into
    /// whatever symbol follows it.
    falls_off: bool,
    /// Direct jumps out of the function that are reachable, by target.
    leaves_to: BTreeSet<u64>,
}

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
    /// body.
    pushed: u64,
    /// Where those instructions are.
    grows_at: Vec<u64>,
    /// The largest single constant lowering of `rsp`: a subtraction, an
    /// addition of a negative, a `lea` below `rsp`, an alignment mask.
    largest_step: u64,
    /// What the constant alignments (`and $-n, %rsp`) can lower `rsp` by,
    /// added up.
    aligned: u64,
    /// `mov %rsp, %rbp` seen: `rbp` is this function's frame pointer.
    frame_pointer: bool,
    /// The furthest below the frame pointer `rsp` is set (`lea -n(%rbp),
    /// %rsp`).
    below_frame_pointer: u64,
    /// `pop %rsp`.
    pops_rsp: u32,
    /// Stack switches of the accounted shape.
    switches: u32,
    /// Code addresses this function loads or names outside a transfer.
    loads_code: BTreeSet<u64>,
    /// Jumps that stay inside the function: (from, to).
    jumps: Vec<(u64, u64)>,
    /// Ends in `iretq`.
    iret: bool,
    /// `sub <FPU_SAVE_AREA_SIZE>, %rsp`: an extended-state area.
    xsave_reserves: u32,
    /// Every instruction, in address order, with what control does after
    /// it.
    steps: Vec<(u64, Step)>,
    /// **Proven** over every path from the entry ([`Graph::settle`]): no
    /// return is reachable, no unknown jump, control cannot run off the
    /// end into a function that returns, and every jump out goes to a
    /// function with the same property. This, not "has no `ret`", is what
    /// every "never returns" in this check means (relay 1053).
    never_returns: bool,
    /// Control can run past the last instruction into the next symbol
    /// (assembly written as several labels does this on purpose). That
    /// symbol is then one of [`Function::callees`]: followed, not ignored.
    falls_into: Option<u64>,
    /// Control can run past the last instruction and no symbol follows.
    falls_into_nothing: bool,
    /// `mov %reg, %rsp` straight after a `cli`: the stack is left with
    /// interrupts off. Only moves that **every** path reaches through
    /// that `cli` stay here (`parse_disassembly`'s last pass; relay 1056).
    leaves_after_cli: Vec<String>,
    /// Where those moves are, in the same order.
    cli_moves_at: Vec<u64>,
    /// What this check cannot read in the function: an instruction that
    /// transfers control in a way it does not model, a mnemonic in no
    /// table, a line that is not an instruction. A function with any is
    /// refused: it proves nothing and has no bound.
    unread: Vec<String>,
    /// Jumps inside the function that are always taken (`jmp`), by where
    /// they are. A conditional branch can fall through.
    unconditional_jumps: BTreeSet<u64>,
    /// Where the `cli`s, the `hlt`s and the calls (of either kind) are.
    cli_at: Vec<u64>,
    hlt_at: Vec<u64>,
    /// Where the `sti`s and the `popf`s are (OT-134 P0b's body-window
    /// report, note 19.3).
    sti_at: Vec<u64>,
    popf_at: Vec<u64>,
    calls_at: Vec<u64>,
    /// The last instruction that is not padding (`int3`, `nop`, `ud2`),
    /// and, if that is a direct call, its target.
    last_instruction: u64,
    last_is_call_to: Option<u64>,
}

impl Function {
    /// Control that enters this function **ends in it**: it is proven
    /// never to return, and it does not hand control on by jumping to
    /// another function or running into the next one. Only such a function
    /// may be a place where the check stops following (a panic path, a
    /// halt, the one stack switch that is for good). A function that never
    /// returns only because of where it jumps to is followed there.
    fn ends_here(&self) -> bool {
        self.never_returns && !self.leaves_by_jump && self.falls_into.is_none()
    }

    /// Every way control can leave this function, starting at its first
    /// instruction. `start` is its address and `successor` the next
    /// symbol's; `never` is the set of functions already proven never to
    /// return, which is what makes a direct call to one of them an end of
    /// the path and not a step to the next instruction.
    fn exits(&self, start: u64, successor: Option<u64>, never: &BTreeSet<u64>) -> Exits {
        let mut exits = Exits::default();
        if !self.unread.is_empty() {
            // Control may leave an unread function in a way not seen.
            exits.wild = true;
        }
        if self.steps.is_empty() {
            // A label with no code of its own.
            exits.falls_off = true;
            return exits;
        }
        let index_of = |at: u64| self.steps.binary_search_by_key(&at, |(a, _)| *a).ok();
        let inside = |at: u64| at >= start && successor.is_none_or(|next| at < next);
        let mut seen = vec![false; self.steps.len()];
        let mut work = vec![0usize];
        // A jump table can land on any instruction of the function that
        // is not padding.
        if self.steps.iter().any(|(_, step)| *step == Step::Table) {
            work = (0..self.steps.len())
                .filter(|i| self.steps[*i].1 != Step::Pad)
                .collect();
        }
        while let Some(i) = work.pop() {
            if std::mem::replace(&mut seen[i], true) {
                continue;
            }
            let next = |exits: &mut Exits, work: &mut Vec<usize>| {
                if i + 1 < self.steps.len() {
                    work.push(i + 1);
                } else {
                    exits.falls_off = true;
                }
            };
            let go = |to: u64, exits: &mut Exits, work: &mut Vec<usize>| match index_of(to) {
                Some(j) => work.push(j),
                // Inside the function and not at an instruction: unknown.
                None if inside(to) => exits.wild = true,
                None => {
                    exits.leaves_to.insert(to);
                }
            };
            match self.steps[i].1 {
                Step::Fall | Step::Pad => next(&mut exits, &mut work),
                Step::Return => exits.returns = true,
                Step::Stop | Step::Table => {}
                Step::Wild => exits.wild = true,
                Step::Call(to) => {
                    if !never.contains(&to) {
                        next(&mut exits, &mut work);
                    }
                }
                Step::Jump(to) => go(to, &mut exits, &mut work),
                Step::Branch(to) => {
                    go(to, &mut exits, &mut work);
                    next(&mut exits, &mut work);
                }
            }
        }
        exits
    }

    /// The function ends in a halt: its last instruction is an
    /// **unconditional** jump back over a span that holds a `cli` and a
    /// `hlt` and nothing that calls or grows the stack, and no branch in
    /// the function lands beyond that jump. A CPU that reaches the loop
    /// stays in it: a conditional branch there could fall through into
    /// whatever follows the function once an NMI has woken the `hlt`
    /// (relay 1048).
    fn ends_in_a_halt_loop(&self) -> bool {
        self.jumps.iter().any(|(from, to)| {
            let inside = |at: &u64| (*to..=*from).contains(at);
            *from == self.last_instruction
                && to <= from
                && self.unconditional_jumps.contains(from)
                // Nothing can be reached past the closing jump: it is the
                // last instruction, and no other edge lands after it.
                && !self.jumps.iter().any(|(_, lands)| lands > from)
                && self.cli_at.iter().any(inside)
                && self.hlt_at.iter().any(inside)
                && !self.calls_at.iter().any(inside)
                && !self.grows_at.iter().any(inside)
        })
    }

    /// A backward jump with a push or a subtraction inside its span: the
    /// stack can grow once per turn of the loop, which no sum over the
    /// body bounds.
    fn grows_in_a_loop(&self) -> bool {
        self.jumps.iter().any(|(from, to)| {
            to <= from && self.grows_at.iter().any(|at| (*to..=*from).contains(at))
        })
    }
}

/// A run of instructions read as one thing ([`Graph::hold_shapes`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Accepted {
    /// [`SWITCH`], then `callq *%rdx`.
    StackSwitch,
    /// `cli`, then a move into `rsp`.
    LeavesAfterCli,
    /// `lea next(%rip), %r; push %r; lretq`, going on at `next`.
    FarReturn(u64),
}

#[derive(Debug, Clone)]
struct Shape {
    function: u64,
    what: Accepted,
    /// Its instructions, in order.
    at: Vec<u64>,
    revoked: bool,
}

/// The kernel's functions by address.
#[derive(Debug, Default)]
pub struct Graph {
    /// The accepted shapes found, held or revoked.
    shapes: Vec<Shape>,
    /// Everywhere a direct jump or call lands, from any function.
    landings: BTreeSet<u64>,
    functions: BTreeMap<u64, Function>,
    /// Address-like values the code loads or names outside a call or a
    /// jump. One that is a function's address means that function can be
    /// reached through a pointer.
    constants: BTreeSet<u64>,
    /// The functions proven never to return ([`Graph::settle`]).
    never: BTreeSet<u64>,
}

fn hex(text: &str) -> Option<u64> {
    u64::from_str_radix(text.trim_start_matches("0x"), 16).ok()
}

/// A signed hexadecimal number as the disassembler writes one: `0x40`,
/// `-0x40`.
fn signed(text: &str) -> Option<i64> {
    match text.strip_prefix('-') {
        Some(rest) => hex(rest).and_then(|n| i64::try_from(n).ok()).map(|n| -n),
        None => hex(text).and_then(|n| i64::try_from(n).ok()),
    }
}

fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What control does at an instruction, by its mnemonic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// On to the next instruction, always. (`hlt` is here: an interrupt
    /// comes back to the instruction after it.)
    Plain,
    /// A prefix the disassembler prints as a word of its own: before the
    /// instruction on the same line (`rep`, a double tab, `movsb`), or on
    /// a line by itself (`lock`).
    Prefix,
    /// Taken or not, to a direct target.
    Branch,
    /// `jmp`: direct, a jump table, or unknown.
    Jump,
    Call,
    /// A near return, an interrupt return, `sysret`.
    Return,
    /// `lret`. Read only in the one shape the kernel has: the reload of
    /// CS, which pushes the address of the instruction after the `lret`
    /// and so goes on there. Any other is refused.
    FarReturn,
    /// `ud2`.
    Stop,
    /// `int3`.
    Pad,
    /// A transfer of control this check does not model. A function that
    /// holds one is refused.
    Refused,
}

/// Prefixes, as `llvm-objdump` writes them.
const PREFIXES: &[&str] = &["addr32", "lock", "rep", "repne", "{vex}"];

/// The instructions that transfer control which this check knows by
/// name, modelled or refused, in the spellings of the pinned
/// `llvm-objdump`. **Not a complete census, and nothing relies on it
/// being one** (relay 1060 found six it lacked): what keeps an unlisted
/// transfer from being read as plain is that a mnemonic in no table is
/// refused. An entry here only makes the refusal's message say why.
/// Sorted.
const TRANSFERS: &[(&str, Kind)] = &[
    ("callq", Kind::Call),
    ("encls", Kind::Refused),
    ("enclu", Kind::Refused),
    ("enclv", Kind::Refused),
    ("erets", Kind::Refused),
    ("eretu", Kind::Refused),
    ("int", Kind::Refused),
    ("int3", Kind::Pad),
    ("iretl", Kind::Return),
    ("iretq", Kind::Return),
    ("iretw", Kind::Return),
    ("ja", Kind::Branch),
    ("jae", Kind::Branch),
    ("jb", Kind::Branch),
    ("jbe", Kind::Branch),
    ("je", Kind::Branch),
    ("jecxz", Kind::Branch),
    ("jg", Kind::Branch),
    ("jge", Kind::Branch),
    ("jl", Kind::Branch),
    ("jle", Kind::Branch),
    ("jmp", Kind::Jump),
    ("jmpq", Kind::Jump),
    ("jne", Kind::Branch),
    ("jno", Kind::Branch),
    ("jnp", Kind::Branch),
    ("jns", Kind::Branch),
    ("jo", Kind::Branch),
    ("jp", Kind::Branch),
    ("jrcxz", Kind::Branch),
    ("js", Kind::Branch),
    ("lcalll", Kind::Refused),
    ("lcallq", Kind::Refused),
    ("lcallw", Kind::Refused),
    ("ljmpl", Kind::Refused),
    ("ljmpq", Kind::Refused),
    ("ljmpw", Kind::Refused),
    ("loop", Kind::Branch),
    ("loope", Kind::Branch),
    ("loopne", Kind::Branch),
    ("lretl", Kind::Refused),
    ("lretq", Kind::FarReturn),
    ("lretw", Kind::Refused),
    ("retq", Kind::Return),
    ("retw", Kind::Refused),
    ("rsm", Kind::Refused),
    ("seamcall", Kind::Refused),
    ("seamops", Kind::Refused),
    ("seamret", Kind::Refused),
    ("syscall", Kind::Refused),
    ("sysenter", Kind::Refused),
    ("sysexitl", Kind::Refused),
    ("sysexitq", Kind::Refused),
    ("sysexitw", Kind::Refused),
    ("sysretl", Kind::Return),
    ("sysretq", Kind::Return),
    ("sysretw", Kind::Refused),
    ("tdcall", Kind::Refused),
    ("ud1l", Kind::Refused),
    ("ud1q", Kind::Refused),
    ("ud1w", Kind::Refused),
    ("ud2", Kind::Stop),
    ("uiret", Kind::Refused),
    ("vmcall", Kind::Refused),
    ("vmfunc", Kind::Refused),
    ("vmgexit", Kind::Refused),
    ("vmlaunch", Kind::Refused),
    ("vmmcall", Kind::Refused),
    ("vmresume", Kind::Refused),
    ("vmrun", Kind::Refused),
    ("xabort", Kind::Refused),
    ("xbegin", Kind::Refused),
];

/// Every other mnemonic in the two kernels this check reads (the gate's
/// and the product image's code generation, with prefixes taken off): 378 of them, none of which
/// transfers control. **A mnemonic in none of the three tables is not
/// guessed at**: the function that holds it is refused and the check
/// fails, so a new compiler, target feature or piece of assembly is a
/// loud failure until someone classifies what it introduced. Sorted.
const PLAIN: &[&str] = &[
    "adcb",
    "adcl",
    "adcq",
    "addb",
    "addl",
    "addps",
    "addq",
    "addss",
    "addw",
    "andb",
    "andl",
    "andnps",
    "andps",
    "andq",
    "andw",
    "blendvps",
    "bsrl",
    "bsrq",
    "bswapl",
    "bswapq",
    "btl",
    "btq",
    "btrl",
    "btsl",
    "btsq",
    "clac",
    "cld",
    "cli",
    "cltd",
    "cltq",
    "cmovael",
    "cmovaeq",
    "cmoval",
    "cmovaq",
    "cmovbel",
    "cmovbeq",
    "cmovbl",
    "cmovbq",
    "cmovel",
    "cmoveq",
    "cmovgel",
    "cmovgeq",
    "cmovgl",
    "cmovlel",
    "cmovll",
    "cmovlq",
    "cmovnel",
    "cmovneq",
    "cmovnol",
    "cmovnoq",
    "cmovnpl",
    "cmovnpq",
    "cmovnsl",
    "cmovnsq",
    "cmovol",
    "cmovoq",
    "cmovpl",
    "cmovsl",
    "cmovsq",
    "cmpb",
    "cmpl",
    "cmpltss",
    "cmpnleps",
    "cmpq",
    "cmpunordss",
    "cmpw",
    "cmpxchgb",
    "cmpxchgl",
    "cmpxchgq",
    "cpuid",
    "cqto",
    "cvtdq2ps",
    "cvtsi2ss",
    "cvttps2dq",
    "cvttss2si",
    "cwtl",
    "decb",
    "decl",
    "decq",
    "decw",
    "divl",
    "divq",
    "divss",
    "divw",
    "endbr64",
    "fninit",
    "fxrstor",
    "fxsave",
    "hlt",
    "idivl",
    "idivq",
    "imull",
    "imulq",
    "inb",
    "incb",
    "incl",
    "incq",
    "incw",
    "inl",
    "invlpg",
    "inw",
    "kmovw",
    "knotw",
    "ldmxcsr",
    "leal",
    "leaq",
    "lfence",
    "lgdtq",
    "lidtq",
    "lldtw",
    "ltrw",
    "maxss",
    "mfence",
    "movabsq",
    "movaps",
    "movb",
    "movd",
    "movdqa",
    "movdqu",
    "movl",
    "movlhps",
    "movlps",
    "movmskps",
    "movq",
    "movsb",
    "movsbl",
    "movsbq",
    "movsd",
    "movslq",
    "movsq",
    "movss",
    "movswl",
    "movupd",
    "movups",
    "movw",
    "movzbl",
    "movzbq",
    "movzwl",
    "mulb",
    "mull",
    "mulps",
    "mulq",
    "mulss",
    "negb",
    "negl",
    "negq",
    "nop",
    "nopl",
    "nopw",
    "notb",
    "notl",
    "notq",
    "orb",
    "orl",
    "orps",
    "orq",
    "orw",
    "outb",
    "outl",
    "outw",
    "packssdw",
    "packsswb",
    "packuswb",
    "paddb",
    "paddd",
    "paddq",
    "paddsw",
    "paddw",
    "pand",
    "pandn",
    "pause",
    "pblendw",
    "pcmpeqb",
    "pcmpeqd",
    "pcmpgtd",
    "pinsrd",
    "pinsrw",
    "pmaddwd",
    "pmaxub",
    "pminub",
    "pmovmskb",
    "pmuludq",
    "popfq",
    "popq",
    "por",
    "prefetcht0",
    "psadbw",
    "pshufb",
    "pshufd",
    "pshufhw",
    "pshuflw",
    "pslld",
    "pslldq",
    "psllq",
    "psllw",
    "psrad",
    "psraw",
    "psrld",
    "psrlq",
    "psrlw",
    "psubd",
    "punpckhbw",
    "punpckhdq",
    "punpckhqdq",
    "punpckhwd",
    "punpcklbw",
    "punpckldq",
    "punpcklqdq",
    "punpcklwd",
    "pushfq",
    "pushq",
    "pxor",
    "rdmsr",
    "rdrandq",
    "rdtsc",
    "rolb",
    "roll",
    "rolq",
    "rolw",
    "rorb",
    "rorq",
    "rorw",
    "sarl",
    "sarq",
    "sbbb",
    "sbbl",
    "sbbq",
    "seta",
    "setae",
    "setb",
    "setbe",
    "sete",
    "setg",
    "setge",
    "setl",
    "setle",
    "setne",
    "setno",
    "setns",
    "seto",
    "setp",
    "sets",
    "sfence",
    "shlb",
    "shldq",
    "shll",
    "shlq",
    "shlw",
    "shrb",
    "shrdq",
    "shrl",
    "shrq",
    "shrw",
    "shufps",
    "stac",
    "std",
    "sti",
    "stmxcsr",
    "stosb",
    "stosq",
    "subb",
    "subl",
    "subps",
    "subq",
    "subss",
    "subw",
    "swapgs",
    "testb",
    "testl",
    "testq",
    "testw",
    "tzcntl",
    "tzcntq",
    "ucomiss",
    "unpckhpd",
    "unpcklpd",
    "vaddps",
    "vaddss",
    "vandps",
    "vblendps",
    "vblendvps",
    "vbroadcasti128",
    "vbroadcasti32x4",
    "vbroadcastss",
    "vcmpltss",
    "vcvtdq2ps",
    "vcvtsi2ss",
    "vdivss",
    "vextracti128",
    "vextracti32x4",
    "vinsertf128",
    "vinserti128",
    "vinserti32x4",
    "vinserti64x4",
    "vmaxss",
    "vmovaps",
    "vmovd",
    "vmovdqa",
    "vmovdqa32",
    "vmovdqu",
    "vmovdqu32",
    "vmovq",
    "vmovss",
    "vmovups",
    "vmulps",
    "vmulss",
    "vpackusdw",
    "vpackuswb",
    "vpaddb",
    "vpaddd",
    "vpaddw",
    "vpand",
    "vpblendd",
    "vpblendmd",
    "vpbroadcastb",
    "vpbroadcastd",
    "vpbroadcastw",
    "vpcmpeqd",
    "vpcmpgtd",
    "vpcmpltud",
    "vpdpbusd",
    "vperm2f128",
    "vpermi2d",
    "vpermq",
    "vpermt2d",
    "vpextrb",
    "vpextrd",
    "vpextrw",
    "vphaddd",
    "vpinsrb",
    "vpinsrd",
    "vpmaddubsw",
    "vpmaddwd",
    "vpmaxud",
    "vpminud",
    "vpmovsxbw",
    "vpmullw",
    "vpor",
    "vprord",
    "vpshufb",
    "vpshufd",
    "vpslld",
    "vpsrld",
    "vpsrlvd",
    "vpsrlw",
    "vpsubd",
    "vpunpckhdq",
    "vpunpckhqdq",
    "vpunpckldq",
    "vpunpcklqdq",
    "vpxor",
    "vpxord",
    "vshufi32x4",
    "vshufps",
    "vsubss",
    "vucomiss",
    "vunpckhpd",
    "vunpckhps",
    "vunpcklpd",
    "vunpcklps",
    "vxorps",
    "vzeroupper",
    "wrmsr",
    "xaddl",
    "xaddq",
    "xaddw",
    "xchgb",
    "xchgl",
    "xchgq",
    "xgetbv",
    "xorb",
    "xorl",
    "xorps",
    "xorq",
    "xorw",
    "xrstor",
    "xsave",
    "xsetbv",
];

/// The class of a mnemonic; `None` when it is in no table.
fn kind(op: &str) -> Option<Kind> {
    if let Ok(i) = TRANSFERS.binary_search_by_key(&op, |(name, _)| name) {
        return Some(TRANSFERS[i].1);
    }
    if PREFIXES.binary_search(&op).is_ok() {
        return Some(Kind::Prefix);
    }
    PLAIN.binary_search(&op).ok().map(|_| Kind::Plain)
}

/// The four instructions before `callq *%rdx` in `call_on_stack`.
const SWITCH: [&str; 4] = [
    "movq %rsp, %rax",
    "movq %rsi, %rsp",
    "pushq %rax",
    "subq $0x8, %rsp",
];

/// `llvm-objdump -d --no-show-raw-insn --demangle` (AT&T syntax) as a call
/// graph. Functions are told apart by address; names are for the entries,
/// the accounts, the panic paths and the report.
///
/// With no image beside it, nothing is known of where a jump table
/// lands, so an accepted shape in a function that has one is not held
/// ([`Graph::hold_shapes`]). [`check_image`] reads the tables.
pub fn parse_disassembly(text: &str) -> Graph {
    let mut graph = parse_unheld(text);
    graph.hold_shapes(&BTreeSet::new(), false);
    graph
}

/// [`parse_disassembly`] before the accepted shapes are held and before
/// anything is settled.
fn parse_unheld(text: &str) -> Graph {
    struct Jump {
        function: u64,
        from: u64,
        to: u64,
        unconditional: bool,
    }
    /// How far into `lea next(%rip), %r; push %r; lretq` the last
    /// instructions are: the register and `next`, then where the `lea`
    /// and the `push` are.
    enum Far {
        None,
        Loaded(String, u64, u64),
        Pushed(u64, u64, u64),
    }
    let mut graph = Graph::default();
    let mut current: Option<u64> = None;
    let mut recent: Vec<String> = Vec::new();
    let mut jumps: Vec<Jump> = Vec::new();
    // Where the instructions of `recent` are.
    let mut recent_at: Vec<u64> = Vec::new();
    let mut far = Far::None;
    // The instruction above was a call or a jump: its comment names a
    // target, not something loaded.
    let mut after_transfer = false;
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
            recent_at.clear();
            far = Far::None;
            after_transfer = false;
            continue;
        }
        let Some(at) = current else { continue };
        let text = line.trim();
        if text.is_empty() {
            continue;
        }
        if text.starts_with("Disassembly of section ") {
            current = None;
            continue;
        }
        if let Some(more) = text.strip_prefix("# ") {
            // The second comment of the instruction above, on a line of
            // its own (`movl $imm, sym(%rip) # imm = ...` is followed by
            // `# 0x... <sym>`): what its memory operand refers to.
            // Exactly `0x<hex>` or `0x<hex> <symbol>`; anything else is a
            // line this check cannot read, like any other (relay 1060).
            let (address, symbol) = more.split_once(' ').unwrap_or((more, ""));
            // One `0x`, then hexadecimal digits and nothing else (`hex`
            // alone would take a second prefix or a sign: relay 1062).
            let value = address
                .strip_prefix("0x")
                .filter(|digits| {
                    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_hexdigit())
                })
                .and_then(hex);
            let named = symbol.is_empty() || (symbol.starts_with('<') && symbol.ends_with('>'));
            let function = graph.functions.get_mut(&at).expect("current function");
            match value {
                Some(value) if named && !function.steps.is_empty() => {
                    if !after_transfer {
                        graph.constants.insert(value);
                        function.loads_code.insert(value);
                    }
                }
                _ => function
                    .unread
                    .push(format!("a comment line of no known shape: `{text}`")),
            }
            continue;
        }
        // `ffffffff80001004:      \tcallq\t0xffffffff80002000 <name>`
        let instruction = text
            .split_once(':')
            .and_then(|(here, body)| Some((hex(here)?, body.trim())))
            .filter(|(_, body)| !body.is_empty());
        let Some((here, body)) = instruction else {
            // Never skipped: a line that cannot be read is not known to
            // be harmless.
            let function = graph.functions.get_mut(&at).expect("current function");
            function
                .unread
                .push(format!("a line that is not an instruction: `{text}`"));
            continue;
        };
        // A trailing `# 0x... <symbol>` names what an operand refers to.
        // (`{closure#0}` has no space after its `#`.)
        let (code, comment) = match body.find("# ") {
            Some(cut) => (body[..cut].trim(), body[cut + 2..].trim()),
            None => (body, ""),
        };
        fn split(code: &str) -> (&str, &str) {
            code.split_once(|c: char| c.is_whitespace())
                .map_or((code, ""), |(op, args)| (op, args.trim()))
        }
        let (mut op, mut args) = split(code);
        // `rep<tab><tab>movsb ...`: the instruction is what follows the
        // prefix. (A prefix alone on its line is an instruction of that
        // name, and falls through to the next line.)
        while kind(op) == Some(Kind::Prefix) && !args.is_empty() {
            (op, args) = split(args);
        }
        let class = kind(op);
        let function = graph.functions.get_mut(&at).expect("current function");
        let target = || args.split_whitespace().next().and_then(hex);
        let is_call = class == Some(Kind::Call);
        let is_jump = matches!(class, Some(Kind::Jump | Kind::Branch));
        let is_return = class == Some(Kind::Return);
        let step = match class {
            Some(Kind::Return) => Step::Return,
            Some(Kind::Stop) => Step::Stop,
            Some(Kind::Pad) => Step::Pad,
            Some(Kind::Call) => match (args.starts_with('*'), target()) {
                (false, Some(to)) => Step::Call(to),
                _ => Step::Fall,
            },
            Some(Kind::Jump | Kind::Branch) => match (args.starts_with('*'), target()) {
                // Settled below, where a jump table is recognised.
                (true, _) | (false, None) => Step::Wild,
                (false, Some(to)) if class == Some(Kind::Jump) => Step::Jump(to),
                (false, Some(to)) => Step::Branch(to),
            },
            Some(Kind::Plain | Kind::Prefix) => Step::Fall,
            Some(Kind::FarReturn) => match far {
                // `lea next(%rip), %r; push %r; lret`: goes on at `next`,
                // which the last pass holds to be the next instruction.
                Far::Pushed(next, lea, push) if args.is_empty() && op == "lretq" => {
                    graph.shapes.push(Shape {
                        function: at,
                        what: Accepted::FarReturn(next),
                        at: vec![lea, push, here],
                        revoked: false,
                    });
                    Step::Fall
                }
                _ => {
                    function.unread.push(format!(
                        "`{op}` at {here:#x}: a far return of no known shape"
                    ));
                    Step::Wild
                }
            },
            Some(Kind::Refused) => {
                function.unread.push(format!(
                    "`{op}` at {here:#x}: a transfer of control this check does not model"
                ));
                Step::Wild
            }
            None => {
                function
                    .unread
                    .push(format!("`{op}` at {here:#x}: a mnemonic in no table"));
                Step::Wild
            }
        };
        function.steps.push((here, step));
        // The far return's shape, one instruction at a time.
        far = match (far, op) {
            (_, "leaq") if args.contains("(%rip), %") => {
                match (
                    args.rsplit_once(", ").map(|(_, r)| r),
                    comment.split_whitespace().next().and_then(hex),
                ) {
                    (Some(register), Some(next)) => Far::Loaded(register.to_string(), next, here),
                    _ => Far::None,
                }
            }
            (Far::Loaded(register, next, lea), "pushq") if args == register => {
                Far::Pushed(next, lea, here)
            }
            _ => Far::None,
        };
        let transfer = is_call || is_jump;
        after_transfer = transfer;
        if !transfer {
            let mut seen = Vec::new();
            if let Some(value) = comment.split_whitespace().next().and_then(hex) {
                seen.push(value);
            }
            for operand in args.split(',') {
                let operand = operand.trim();
                if let Some(n) = operand.strip_prefix("$-").and_then(hex) {
                    seen.push((n as i64).wrapping_neg() as u64);
                } else if let Some(n) = operand.strip_prefix('$').and_then(hex) {
                    seen.push(n);
                }
            }
            graph.constants.extend(seen.iter().copied());
            function.loads_code.extend(seen);
        }
        if !(op.starts_with("int3") || op.starts_with("nop") || op == "ud2") {
            function.last_instruction = here;
            function.last_is_call_to = None;
        }
        if op.starts_with("mov")
            && args.ends_with(", %rsp")
            && args.starts_with('%')
            && !args.starts_with("%rbp")
            && recent.last().is_some_and(|before| before == "cli")
        {
            function.leaves_after_cli.push(squeeze(code));
            function.cli_moves_at.push(here);
            graph.shapes.push(Shape {
                function: at,
                what: Accepted::LeavesAfterCli,
                at: vec![*recent_at.last().expect("as long as `recent`"), here],
                revoked: false,
            });
        }
        if op == "cli" {
            function.cli_at.push(here);
        } else if op == "hlt" {
            function.hlt_at.push(here);
        } else if op == "sti" {
            function.sti_at.push(here);
        } else if op.starts_with("popf") {
            function.popf_at.push(here);
        }
        if is_return {
            function.returns = true;
            function.iret |= op.starts_with("iret");
        } else if is_call {
            let switch =
                squeeze(code) == "callq *%rdx" && recent.iter().map(String::as_str).eq(SWITCH);
            if switch {
                // The stack switch itself: `prologue_is_as_accounted`
                // holds its shape, and what it calls is an entry. The call
                // stays indirect, so no bound passes through it.
                function.dynamic_rsp.retain(|site| site != SWITCH[1]);
                function.switches += 1;
                let mut at_all = recent_at.clone();
                at_all.push(here);
                graph.shapes.push(Shape {
                    function: at,
                    what: Accepted::StackSwitch,
                    at: at_all,
                    revoked: false,
                });
            }
            function.calls_at.push(here);
            match (args.starts_with('*'), target()) {
                (false, Some(to)) => {
                    function.callees.insert(to);
                    function.last_is_call_to = Some(to);
                }
                _ => function.indirect.push(squeeze(code)),
            }
        } else if is_jump {
            if args.starts_with('*') {
                // A jump table: `movslq (%base,%index,4), %r`, `addq
                // %base, %r`, `jmpq *%r`. It stays inside the function.
                let table = recent
                    .iter()
                    .rev()
                    .take(3)
                    .any(|i| i.starts_with("movslq") && i.contains(",4)"))
                    && recent.iter().rev().take(3).any(|i| i.starts_with("addq"));
                if table {
                    function.steps.last_mut().expect("this instruction").1 = Step::Table;
                } else {
                    function.indirect.push(squeeze(code));
                    function.leaves_by_jump = true;
                }
            } else if let Some(to) = target() {
                jumps.push(Jump {
                    function: at,
                    from: here,
                    to,
                    unconditional: class == Some(Kind::Jump),
                });
            }
        } else if op.starts_with("push") {
            function.pushed += 8;
            function.grows_at.push(here);
        } else if squeeze(code) == "movq %rsp, %rbp" {
            function.frame_pointer = true;
        } else if op == "leave" || op == "leaveq" {
            // `mov %rbp, %rsp; pop %rbp` in one instruction, with no `rsp`
            // operand to see: the same rule as the explicit restore (relay
            // 1035).
            if !function.frame_pointer {
                function.dynamic_rsp.push(squeeze(code));
            }
        } else if op == "enter" || op == "enterq" {
            // `push %rbp; mov %rsp, %rbp; sub $n, %rsp`. A nesting level
            // other than zero copies frame pointers too: not read.
            let mut operands = args.split(',').map(str::trim);
            let size = operands
                .next()
                .and_then(|n| n.strip_prefix('$'))
                .and_then(hex);
            let level = operands
                .next()
                .and_then(|n| n.strip_prefix('$'))
                .and_then(hex);
            match (size, level) {
                (Some(size), Some(0)) => {
                    function.pushed += 8 + size;
                    function.largest_step = function.largest_step.max(size);
                    function.grows_at.push(here);
                    function.frame_pointer = true;
                }
                _ => function.dynamic_rsp.push(squeeze(code)),
            }
        } else if squeeze(code) == "popq %rsp" {
            function.pops_rsp += 1;
        } else if op.starts_with("xchg") && args.split(',').any(|operand| operand.trim() == "%rsp")
        {
            // `rsp` itself exchanged. (An exchange with stack **memory**,
            // `xchg %rcx, 0x8(%rsp)`, moves nothing: the product kernel
            // on `main` has four, in `spin::Once`.)
            function.dynamic_rsp.push(squeeze(code));
        } else if ["%esp", "%sp", "%spl"]
            .iter()
            .any(|part| args.split(',').any(|operand| operand.trim() == *part))
        {
            // Part of the stack pointer named as an operand: a write
            // through it sets `rsp` to something no rule here follows.
            // Neither kernel has one; none is waved through.
            function.dynamic_rsp.push(squeeze(code));
        } else if args.ends_with("%rsp")
            && !args.starts_with("%rsp")
            && !op.starts_with("cmp")
            && !op.starts_with("test")
        {
            // An instruction that writes `rsp`. Every constant lowering is
            // counted (relay 1030, F3): none is waved through for being an
            // addition, a mask or a `lea`.
            let source = args
                .rsplit_once(',')
                .map_or("", |(source, _)| source.trim());
            let immediate = source.strip_prefix('$').and_then(signed);
            // `lea n(%rsp)` or `lea n(%rbp)`, no index.
            let displaced = |base: &str| {
                source
                    .strip_suffix(base)
                    .and_then(|d| if d.is_empty() { Some(0) } else { signed(d) })
            };
            let lower = |function: &mut Function, by: i64| {
                if by > 0 {
                    let by = by as u64;
                    function.pushed += by;
                    function.largest_step = function.largest_step.max(by);
                    function.grows_at.push(here);
                }
            };
            match (op, immediate) {
                ("subq", Some(n)) => lower(function, n),
                ("addq", Some(n)) => lower(function, n.saturating_neg()),
                // Aligned down to a power of two: up to the mask's low
                // bits. Any other mask is not an alignment.
                ("andq", Some(mask)) if mask < 0 && (mask.unsigned_abs()).is_power_of_two() => {
                    let by = mask.unsigned_abs() - 1;
                    function.aligned += by;
                    function.largest_step = function.largest_step.max(by);
                    function.grows_at.push(here);
                }
                ("subq", None) if args.contains("(%rip)") && comment.contains(FPU_AREA_SYMBOL) => {
                    function.xsave_reserves += 1;
                }
                ("leaq", None) if displaced("(%rsp)").is_some() => {
                    let by = displaced("(%rsp)").expect("matched");
                    lower(function, by.saturating_neg());
                }
                // Back to the frame pointer, or to a fixed distance below
                // it (`frame` holds that distance to the frame).
                ("leaq", None) if function.frame_pointer && displaced("(%rbp)").is_some() => {
                    let by = displaced("(%rbp)").expect("matched");
                    if by > 0 {
                        function.dynamic_rsp.push(squeeze(code));
                    } else {
                        function.below_frame_pointer =
                            function.below_frame_pointer.max(by.unsigned_abs());
                    }
                }
                ("movq", None) if function.frame_pointer && source == "%rbp" => {}
                _ => function.dynamic_rsp.push(squeeze(code)),
            }
        }
        recent.push(squeeze(code));
        recent_at.push(here);
        if recent.len() > 4 {
            recent.remove(0);
            recent_at.remove(0);
        }
    }
    // Everywhere a direct jump or call lands, from any function.
    graph.landings = jumps.iter().map(|jump| jump.to).collect();
    for function in graph.functions.values() {
        graph.landings.extend(function.callees.iter().copied());
    }
    for jump in jumps {
        let owner = graph
            .functions
            .range(..=jump.to)
            .next_back()
            .map(|(addr, _)| *addr);
        let function = graph
            .functions
            .get_mut(&jump.function)
            .expect("jump source");
        if owner == Some(jump.function) {
            function.jumps.push((jump.from, jump.to));
            if jump.unconditional {
                function.unconditional_jumps.insert(jump.from);
            }
        } else {
            // A direct jump that lands in another function is a tail call.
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

/// One section of an ELF file.
pub struct Section<'a> {
    pub name: &'a [u8],
    pub kind: u32,
    pub flags: u64,
    pub addr: u64,
    pub data: &'a [u8],
}

const SHT_NOBITS: u32 = 8;
const SHT_RELA: u32 = 4;
const R_X86_64_RELATIVE: u64 = 8;
const SHF_ALLOC: u64 = 2;
const SHF_EXECINSTR: u64 = 4;

/// The sections of a 64-bit little-endian ELF file.
pub fn elf_sections(elf: &[u8]) -> Result<Vec<Section<'_>>, String> {
    let short = || "the ELF file is too short for its section table".to_string();
    let u16_at = |at: usize| {
        elf.get(at..at + 2)
            .map(|b| u16::from_le_bytes(b.try_into().expect("2 bytes")) as usize)
            .ok_or_else(short)
    };
    let u32_at = |at: usize| {
        elf.get(at..at + 4)
            .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")))
            .ok_or_else(short)
    };
    let u64_at = |at: usize| {
        elf.get(at..at + 8)
            .map(|b| u64::from_le_bytes(b.try_into().expect("8 bytes")))
            .ok_or_else(short)
    };
    if elf.get(..6) != Some(b"\x7fELF\x02\x01") {
        return Err("not a 64-bit little-endian ELF file".to_string());
    }
    let table = u64_at(0x28)? as usize;
    let entry = u16_at(0x3a)?;
    let count = u16_at(0x3c)?;
    let names = u16_at(0x3e)?;
    let header = |index: usize| table + index * entry;
    let names_at = u64_at(header(names) + 0x18)? as usize;
    let mut sections = Vec::new();
    for index in 0..count {
        let name_at = names_at + u32_at(header(index))? as usize;
        let name = elf.get(name_at..).ok_or_else(short)?;
        let name = &name[..name.iter().position(|b| *b == 0).ok_or_else(short)?];
        let kind = u32_at(header(index) + 4)?;
        let offset = u64_at(header(index) + 0x18)? as usize;
        let size = u64_at(header(index) + 0x20)? as usize;
        let data = if kind == SHT_NOBITS {
            &[][..]
        } else {
            elf.get(offset..offset + size).ok_or_else(short)?
        };
        sections.push(Section {
            name,
            kind,
            flags: u64_at(header(index) + 8)?,
            addr: u64_at(header(index) + 0x10)?,
            data,
        });
    }
    Ok(sections)
}

/// The named section of a 64-bit little-endian ELF file.
pub fn elf_section<'a>(elf: &'a [u8], wanted: &str) -> Result<&'a [u8], String> {
    elf_sections(elf)?
        .into_iter()
        .find(|s| s.name == wanted.as_bytes())
        .map(|s| s.data)
        .ok_or_else(|| {
            format!("the ELF file has no `{wanted}` section (build with -Z emit-stack-sizes)")
        })
}

/// Every 8-byte value in the loaded data (at any offset) that points into
/// the code, and every relative relocation that will write one, by the
/// address it is stored at: vtables, statics holding
/// function pointers, tables of handlers, the global offset table. A
/// function whose address is among the values can be reached through a
/// pointer.
pub fn code_pointers_in_data(elf: &[u8]) -> Result<BTreeMap<u64, u64>, String> {
    let sections = elf_sections(elf)?;
    let code: Vec<(u64, u64)> = sections
        .iter()
        .filter(|s| s.flags & SHF_EXECINSTR != 0)
        .map(|s| (s.addr, s.addr + s.data.len() as u64))
        .collect();
    let mut found = BTreeMap::new();
    for section in &sections {
        if section.flags & SHF_ALLOC == 0
            || section.flags & SHF_EXECINSTR != 0
            || section.kind == SHT_RELA
        {
            continue;
        }
        for (offset, window) in section.data.windows(8).enumerate() {
            let value = u64::from_le_bytes(window.try_into().expect("8 bytes"));
            if code.iter().any(|(from, to)| (*from..*to).contains(&value)) {
                found.insert(section.addr + offset as u64, value);
            }
        }
    }
    // The kernel is position-independent: a pointer in its data is
    // written when it is loaded, from a relative relocation whose addend
    // is the link-time address. The file's own bytes there may be zero.
    for section in sections.iter().filter(|s| s.kind == SHT_RELA) {
        for entry in section.data.chunks_exact(24) {
            let word = |at: usize| u64::from_le_bytes(entry[at..at + 8].try_into().expect("8"));
            let (offset, info, addend) = (word(0), word(8), word(16));
            if info & 0xffff_ffff == R_X86_64_RELATIVE
                && code.iter().any(|(from, to)| (*from..*to).contains(&addend))
            {
                found.insert(offset, addend);
            }
        }
    }
    Ok(found)
}

/// Everywhere a jump table can land **in a function that has an accepted
/// shape**, as a set that contains every real target. (Only those
/// functions are asked about: the landings are used to hold shapes.)
///
/// The recognised table is the position-independent one: 32-bit entries,
/// each the target's distance from the table's own address (`movslq
/// (%base,%index,4), %r; addq %base, %r; jmpq *%r`). Nothing here knows a
/// table's bounds, or which of its slots an index can select (relay 1062:
/// reading forward from the base until an entry misses is not a superset,
/// since an unselected slot can sit before a selected one). So no bound
/// is assumed: for every address the function names that lies in a data
/// section (the table's address is one of them), **every** 4-byte slot of
/// that section at a multiple of four bytes from that address, before it
/// and after it, is read as an entry relative to that address; each one
/// that lands on an instruction of the function is a landing. A real
/// entry is such a slot, whatever its index, so none is missed; every
/// other slot can only add landings.
pub fn jump_table_landings(graph: &Graph, elf: &[u8]) -> Result<BTreeSet<u64>, String> {
    let sections = elf_sections(elf)?;
    let data: Vec<&Section<'_>> = sections
        .iter()
        .filter(|s| {
            s.flags & SHF_ALLOC != 0
                && s.flags & SHF_EXECINSTR == 0
                && s.kind != SHT_RELA
                && s.kind != SHT_NOBITS
        })
        .collect();
    let with_shapes: BTreeSet<u64> = graph.shapes.iter().map(|shape| shape.function).collect();
    let mut landings = BTreeSet::new();
    for addr in with_shapes {
        let Some(function) = graph.functions.get(&addr) else {
            continue;
        };
        if !function.steps.iter().any(|(_, step)| *step == Step::Table) {
            continue;
        }
        for table in &function.loads_code {
            let Some(section) = data
                .iter()
                .find(|s| *table >= s.addr && *table < s.addr + s.data.len() as u64)
            else {
                continue;
            };
            // The first slot of the section on this table's 4-byte grid.
            let phase = ((*table - section.addr) % 4) as usize;
            for entry in section.data[phase..].chunks_exact(4) {
                let entry = i32::from_le_bytes(entry.try_into().expect("4 bytes"));
                let target = table.wrapping_add(entry as i64 as u64);
                if function
                    .steps
                    .binary_search_by_key(&target, |(a, _)| *a)
                    .is_ok()
                {
                    landings.insert(target);
                }
            }
        }
    }
    Ok(landings)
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

/// Everything an entry reaches, panic paths included (`Graph::whole_chain`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Whole {
    pub depth: u64,
    pub chain: Vec<(String, u64)>,
    pub reachable: usize,
    /// Transfers through a pointer: their targets are not in the sum.
    pub indirect: BTreeSet<String>,
    /// Functions a chain reaches again while still inside them.
    pub cycles: BTreeSet<String>,
    /// Functions with no frame the check can state, and why.
    pub no_frame: BTreeSet<String>,
}

/// Why an entry has no bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unbounded {
    pub reasons: Vec<String>,
    /// The reasons that are not "this chain has no bound" but "this code
    /// breaks its frame or its account": a stack pointer set at run time,
    /// more pushed or aligned than an account allows, growth in a loop.
    /// A subset of `reasons`.
    pub broken: Vec<String>,
    /// The largest frame seen on the way, for the gap check.
    pub largest_frame: u64,
}

/// The deepest chain of callers above a function, from the base of a
/// stack down to the call into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Above {
    /// Frames and return addresses of every caller, the return address
    /// into the function included.
    pub depth: u64,
    /// The callers that give it, base first.
    pub chain: Vec<(String, u64)>,
    pub callers: usize,
}

impl Graph {
    /// Work out, for every function, whether it is **proven never to
    /// return** and whether control can run off its end.
    ///
    /// Never-returning is one rule, taken at its greatest fixed point: a
    /// function qualifies when, over every path from its entry, no return
    /// and no unknown jump is reachable, and each way out (a direct jump to
    /// another function, running off the end into the next symbol) goes to
    /// a function that qualifies. A direct call to a qualifying function
    /// ends its path.
    /// Hold every accepted shape to **one way in**, then settle what never
    /// returns. A shape is a short run of instructions this check reads
    /// as one thing because of what the instructions before the last one
    /// set up: the stack switch, the stack left after `cli`, the far
    /// return that reloads CS. That reading is only true if the run is
    /// always executed from its first instruction (relays 1056, 1060).
    /// So, for each: its instructions are consecutive; nothing lands on
    /// any but the first (no direct jump or call from any function, no
    /// address named in code, no pointer in the image's data: `data`);
    /// its function has no jump to an unknown place and no jump table
    /// (either could land inside it) and nothing unread. A shape that
    /// fails is read as what its last instruction is without the setup:
    /// a run-time move of the stack pointer, or a far return to an
    /// unknown place.
    ///
    /// `tables_read`: `data` also holds everywhere the function's jump
    /// tables can land ([`jump_table_landings`]). Without that, a jump
    /// table could land inside the shape and the shape is not held.
    ///
    /// Called once per graph.
    fn hold_shapes(&mut self, data: &BTreeSet<u64>, tables_read: bool) {
        let mut shapes = std::mem::take(&mut self.shapes);
        // To a fixed point: revoking a far return makes its function
        // unread, which revokes every other shape in that function, in
        // whatever order they were found (relay 1062).
        loop {
            let mut revoked_one = false;
            for shape in shapes.iter_mut().filter(|shape| !shape.revoked) {
                let function = &self.functions[&shape.function];
                let first = function
                    .steps
                    .binary_search_by_key(&shape.at[0], |(a, _)| *a)
                    .ok();
                let consecutive =
                    first.is_some_and(|first| {
                        shape.at.iter().enumerate().all(|(i, at)| {
                            function.steps.get(first + i).map(|(a, _)| a) == Some(at)
                        })
                    });
                let goes_on_at_next = match shape.what {
                    Accepted::FarReturn(next) => first.is_some_and(|first| {
                        function.steps.get(first + shape.at.len()).map(|(a, _)| *a) == Some(next)
                    }),
                    _ => true,
                };
                let unknown_landing = !function.unread.is_empty()
                    || function.steps.iter().any(|(_, step)| match step {
                        Step::Wild => true,
                        Step::Table => !tables_read,
                        _ => false,
                    });
                let entered_inside = shape.at[1..].iter().any(|at| {
                    self.landings.contains(at) || self.constants.contains(at) || data.contains(at)
                });
                if consecutive && goes_on_at_next && !unknown_landing && !entered_inside {
                    continue;
                }
                shape.revoked = true;
                revoked_one = true;
                let last = *shape.at.last().expect("a shape has instructions");
                let function = self
                    .functions
                    .get_mut(&shape.function)
                    .expect("the shape's function");
                match shape.what {
                    Accepted::LeavesAfterCli => {
                        if let Some(i) = function.cli_moves_at.iter().position(|at| *at == last) {
                            function.cli_moves_at.remove(i);
                            function.leaves_after_cli.remove(i);
                        }
                    }
                    Accepted::StackSwitch => {
                        function.switches -= 1;
                        function.dynamic_rsp.push(SWITCH[1].to_string());
                    }
                    Accepted::FarReturn(_) => {
                        if let Ok(i) = function.steps.binary_search_by_key(&last, |(a, _)| *a) {
                            function.steps[i].1 = Step::Wild;
                        }
                        function.unread.push(format!(
                            "`lretq` at {last:#x}: not the reload of CS with one way in"
                        ));
                    }
                }
            }
            if !revoked_one {
                break;
            }
        }
        self.shapes = shapes;
        self.settle();
    }

    /// Whether any function's name contains `part`.
    fn has_symbol_containing(&self, part: &str) -> bool {
        self.functions.values().any(|f| f.name.contains(part))
    }

    /// The accepted shapes that held, for the report: (what, function).
    fn shapes_held(&self) -> Vec<(&'static str, String)> {
        self.shapes
            .iter()
            .filter(|shape| !shape.revoked)
            .map(|shape| {
                let what = match shape.what {
                    Accepted::StackSwitch => "stack switch",
                    Accepted::LeavesAfterCli => "stack left after cli",
                    Accepted::FarReturn(_) => "far return that reloads CS",
                };
                (what, self.name(shape.function))
            })
            .collect()
    }

    fn settle(&mut self) {
        let successor: BTreeMap<u64, Option<u64>> = self
            .functions
            .keys()
            .map(|addr| {
                (
                    *addr,
                    self.functions
                        .range(addr + 1..)
                        .next()
                        .map(|(next, _)| *next),
                )
            })
            .collect();
        // The **greatest** set consistent with the rule: start from every
        // function and strike out each one that, with calls to the
        // remaining ones taken as ends of the path, still has a way out.
        // Nothing qualifies by its name (a name on `PANIC_PATHS` also
        // matches functions that check and return).
        //
        // Why the greatest set is sound and the least is too small: the
        // panic handler contains overflow checks that call the panic entry
        // again, a cycle no bottom-up proof enters. And if any function of
        // the final set did return in some run, take the first of them to
        // do so: every call it made to a member of the set had not
        // returned (it is the first), so the path it took to its `ret`
        // passes only calls to functions outside the set, and that `ret`
        // is then reachable in the analysis above, which would have struck
        // it out.
        let mut never: BTreeSet<u64> = self.functions.keys().copied().collect();
        let qualifies = |exits: &Exits, next: Option<u64>, never: &BTreeSet<u64>| {
            !exits.returns
                && !exits.wild
                && (!exits.falls_off || next.is_some_and(|n| never.contains(&n)))
                && exits.leaves_to.iter().all(|to| never.contains(to))
        };
        loop {
            let struck: Vec<u64> = never
                .iter()
                .copied()
                .filter(|addr| {
                    let next = successor[addr];
                    !qualifies(
                        &self.functions[addr].exits(*addr, next, &never),
                        next,
                        &never,
                    )
                })
                .collect();
            if struck.is_empty() {
                break;
            }
            for addr in struck {
                never.remove(&addr);
            }
        }
        self.never = never.clone();
        for (addr, function) in &mut self.functions {
            let next = successor[addr];
            let exits = function.exits(*addr, next, &never);
            function.never_returns = never.contains(addr);
            if exits.falls_off {
                match next {
                    // Running into the next symbol is an edge like a jump
                    // to it: followed.
                    Some(next) => {
                        function.falls_into = Some(next);
                        function.callees.insert(next);
                    }
                    None => function.falls_into_nothing = true,
                }
            }
        }
    }

    /// For each function whose name contains `part`: whether it is proven
    /// never to return, and if not, each way control can leave it. What
    /// `cargo xtask stack-depth --why <part>` prints.
    pub fn why(&self, part: &str) -> Vec<String> {
        let mut lines = Vec::new();
        for (addr, function) in &self.functions {
            if !function.name.contains(part) {
                continue;
            }
            let next = self.functions.range(addr + 1..).next().map(|(n, _)| *n);
            let exits = function.exits(*addr, next, &self.never);
            let mut ways = Vec::new();
            if exits.returns {
                ways.push("a return is reachable".to_string());
            }
            if exits.wild {
                ways.push("an unknown jump is reachable".to_string());
            }
            if exits.falls_off {
                ways.push(match next {
                    Some(n) => format!(
                        "it can run off its end into {} ({})",
                        short(&self.name(n)),
                        if self.never.contains(&n) {
                            "never returns"
                        } else {
                            "returns"
                        }
                    ),
                    None => "it can run off its end into nothing".to_string(),
                });
            }
            for to in &exits.leaves_to {
                ways.push(format!(
                    "it jumps to {} ({})",
                    short(&self.name(*to)),
                    if self.never.contains(to) {
                        "never returns"
                    } else {
                        "returns"
                    }
                ));
            }
            // The calls after which control goes on, because the callee
            // is not proven never to return.
            let mut last_calls: Vec<String> = function
                .steps
                .iter()
                .rev()
                .filter_map(|(_, step)| match step {
                    Step::Call(to) if !self.never.contains(to) => Some(short(&self.name(*to))),
                    _ => None,
                })
                .take(3)
                .collect();
            last_calls.reverse();
            // What the test this property replaced said ("no return
            // instruction and no jump out"), where it differs.
            let before = !function.returns && !function.leaves_by_jump;
            if before != function.ends_here() {
                ways.push(format!(
                    "DIFFERS from the old test, which said {}",
                    if before { "never returns" } else { "returns" }
                ));
            }
            lines.push(format!(
                "{:#x} {}: {}; its last calls to functions that return: {}",
                addr,
                short(&function.name),
                if function.never_returns {
                    std::iter::once("never returns".to_string())
                        .chain(ways.iter().cloned())
                        .collect::<Vec<_>>()
                        .join("; ")
                } else {
                    ways.join("; ")
                },
                last_calls.join(", ")
            ));
        }
        lines
    }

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
        if !function.ends_here() || function.callees.is_empty() || !seen.insert(addr) {
            return false;
        }
        function
            .callees
            .iter()
            .all(|callee| self.is_panic_path(*callee, seen))
    }

    /// The panic paths a chain from `entry` reaches and [`Self::bound`]
    /// does not follow, by name.
    pub fn stops_at_a_panic(&self, entry: u64) -> Vec<String> {
        let mut seen = BTreeSet::from([entry]);
        let mut queue = vec![entry];
        let mut stops = BTreeSet::new();
        while let Some(addr) = queue.pop() {
            let Some(function) = self.functions.get(&addr) else {
                continue;
            };
            if function.ends_here() {
                if self.is_panic_path(addr, &mut BTreeSet::new()) {
                    stops.insert(function.name.clone());
                }
                continue;
            }
            for callee in &function.callees {
                if seen.insert(*callee) {
                    queue.push(*callee);
                }
            }
        }
        stops.into_iter().collect()
    }

    /// The one reviewed way to leave a stack for good ([`LEAVES_ITS_STACK`]):
    /// the function is on the list by its whole name, never returns, makes
    /// direct calls only, moves the stack pointer exactly once, that move
    /// comes straight after a `cli`, and the function's last instruction
    /// is a direct call. Anything else that sets the stack pointer at run
    /// time is still a failure.
    fn leaves_its_stack_for_good(&self, function: &Function) -> bool {
        LEAVES_ITS_STACK.contains(&function.name.as_str())
            && function.ends_here()
            && function.indirect.is_empty()
            && function.dynamic_rsp.len() == 1
            && function.leaves_after_cli == function.dynamic_rsp
            && function.last_is_call_to.is_some()
    }

    /// An exit with a depth ([`ENDS_THE_THREAD`]): the function is on the
    /// list, or it is proven never to return, is not a panic path, and
    /// every function it calls, jumps or runs into that never returns is a
    /// panic path or such an exit, at least one an exit. Bounded by the
    /// same walk as any call.
    fn ends_the_thread(&self, addr: u64, seen: &mut BTreeSet<u64>) -> bool {
        let Some(function) = self.functions.get(&addr) else {
            return false;
        };
        if ENDS_THE_THREAD.contains(&function.name.as_str()) {
            return true;
        }
        if !function.never_returns || !seen.insert(addr) {
            return false;
        }
        if self.is_panic_path(addr, &mut BTreeSet::new()) {
            return false;
        }
        // Every callee it can end in (one proven never to return) is a
        // panic path or an exit, and one is an exit.
        let mut exits = 0;
        for callee in &function.callees {
            if !self.never.contains(callee) {
                continue;
            }
            if self.ends_the_thread(*callee, seen) {
                exits += 1;
            } else if !self.is_panic_path(*callee, &mut BTreeSet::new()) {
                return false;
            }
        }
        exits > 0
    }

    /// A function that never returns because it **halts**, with a depth:
    /// it makes direct calls only, and it either ends in a `cli; hlt` loop
    /// itself or its last instruction is a direct call to a function that
    /// does (the stop IPI's handler: an EOI, then `park`). Nothing wider:
    /// a function that never returns in any other way is still refused.
    fn halts_for_good(&self, addr: u64) -> bool {
        let direct_only_and_diverges = |f: &Function| f.ends_here() && f.indirect.is_empty();
        let Some(function) = self.functions.get(&addr) else {
            return false;
        };
        if !direct_only_and_diverges(function) {
            return false;
        }
        if function.ends_in_a_halt_loop() {
            return true;
        }
        function
            .last_is_call_to
            .and_then(|to| self.functions.get(&to))
            .is_some_and(|callee| direct_only_and_diverges(callee) && callee.ends_in_a_halt_loop())
    }

    pub fn entries(&self, is_entry: impl Fn(&str) -> bool) -> Vec<u64> {
        self.functions
            .iter()
            .filter(|(_, f)| is_entry(&f.name))
            .map(|(addr, _)| *addr)
            .collect()
    }

    fn name(&self, addr: u64) -> String {
        self.functions
            .get(&addr)
            .map_or_else(|| format!("{addr:#x}"), |f| f.name.clone())
    }

    fn account(function: &Function) -> Option<&'static Assembly> {
        ASSEMBLY.iter().find(|a| {
            if a.suffix {
                function.name.ends_with(a.name)
            } else {
                function.name == a.name
            }
        })
    }

    /// What one function puts on the stack: the frame the compiler
    /// recorded, or a reviewed account the body is held to. Anything else
    /// has no number.
    fn frame(&self, addr: u64, sizes: &BTreeMap<u64, u64>) -> Result<u64, String> {
        let function = &self.functions[&addr];
        if let Some(size) = sizes.get(&addr) {
            // A recorded frame does not include what an alignment of the
            // stack pointer can add to it.
            let size = *size + function.aligned;
            if function.below_frame_pointer > size + function.pushed {
                return Err(format!(
                    "{} sets the stack pointer {} bytes below its frame pointer; its frame is {size}",
                    function.name, function.below_frame_pointer
                ));
            }
            return Ok(size);
        }
        let Some(account) = Self::account(function) else {
            return Err(format!("{} {NO_ACCOUNT}", function.name));
        };
        if function.grows_in_a_loop() {
            return Err(format!(
                "{} moves the stack pointer inside a loop",
                function.name
            ));
        }
        if function.pushed > account.pushes {
            return Err(format!(
                "{} pushes {} bytes; its account allows {}",
                function.name, function.pushed, account.pushes
            ));
        }
        if function.aligned > account.align {
            return Err(format!(
                "{} aligns the stack pointer down by up to {} bytes; its account allows {}",
                function.name, function.aligned, account.align
            ));
        }
        if function.below_frame_pointer > account.pushes + account.align {
            return Err(format!(
                "{} sets the stack pointer {} bytes below its frame pointer; its account \
                 allows {}",
                function.name,
                function.below_frame_pointer,
                account.pushes + account.align
            ));
        }
        let area = if account.xsave { XSAVE_AREA } else { 0 };
        Ok(account.pushes + account.align + account.extra + area)
    }

    /// Every way a function moves the stack pointer that its frame or its
    /// account does not cover.
    fn stack_pointer_problems(&self, addr: u64, sizes: &BTreeMap<u64, u64>) -> Vec<String> {
        let function = &self.functions[&addr];
        let account = if sizes.contains_key(&addr) {
            None
        } else {
            Self::account(function)
        };
        let mut problems = Vec::new();
        let leaves = self.leaves_its_stack_for_good(function);
        for site in &function.dynamic_rsp {
            if !leaves && !account.is_some_and(|a| a.loads.contains(&site.as_str())) {
                problems.push(format!(
                    "the stack pointer is set at run time in {}: {site}",
                    function.name
                ));
            }
        }
        if function.pops_rsp > function.switches {
            problems.push(format!(
                "{} pops the stack pointer {} time(s) outside a stack switch",
                function.name,
                function.pops_rsp - function.switches
            ));
        }
        let expected = u32::from(account.is_some_and(|a| a.xsave));
        if function.xsave_reserves != expected {
            problems.push(format!(
                "{} reserves {} extended-state area(s); {expected} accounted",
                function.name, function.xsave_reserves
            ));
        }
        problems
    }

    /// The bound for `entry`, or every reason there is none.
    pub fn bound(&self, entry: u64, sizes: &BTreeMap<u64, u64>) -> Result<Bound, Unbounded> {
        enum State {
            Open,
            Done(u64, Option<u64>),
        }
        let mut state: BTreeMap<u64, State> = BTreeMap::new();
        let mut frames: BTreeMap<u64, u64> = BTreeMap::new();
        let mut problems: BTreeSet<String> = BTreeSet::new();
        let mut largest = 0;
        // Depth-first, without recursion: (function, callees still to do).
        let mut work: Vec<(u64, Vec<u64>)> = Vec::new();
        let broken = std::cell::RefCell::new(BTreeSet::<String>::new());
        let open = |addr: u64,
                    work: &mut Vec<(u64, Vec<u64>)>,
                    state: &mut BTreeMap<u64, State>,
                    problems: &mut BTreeSet<String>,
                    frames: &mut BTreeMap<u64, u64>,
                    largest: &mut u64| {
            let Some(function) = self.functions.get(&addr) else {
                // The image names a callee it does not contain: what this
                // check was given is wrong, not a chain it cannot bound
                // (relay 1044, F2).
                let why = format!("a call to {addr:#x}, which is not a function");
                broken.borrow_mut().insert(why.clone());
                problems.insert(why);
                state.insert(addr, State::Done(0, None));
                return;
            };
            for site in &function.indirect {
                problems.insert(format!("indirect transfer in {}: {site}", function.name));
            }
            for what in &function.unread {
                // Not a chain without a bound: code this check cannot
                // read is a wrong input until someone classifies it.
                let why = format!("{} is not read: {what}", function.name);
                broken.borrow_mut().insert(why.clone());
                problems.insert(why);
            }
            if function.falls_into_nothing {
                // Not a chain without a bound: an image whose code runs
                // off the end of its last function is a wrong input.
                let why = format!(
                    "{} can run past its last instruction and no function follows it",
                    function.name
                );
                broken.borrow_mut().insert(why.clone());
                problems.insert(why);
            }
            let moves = self.stack_pointer_problems(addr, sizes);
            broken.borrow_mut().extend(moves.iter().cloned());
            problems.extend(moves);
            match self.frame(addr, sizes) {
                Ok(frame) => {
                    *largest = (*largest).max(frame);
                    frames.insert(addr, frame);
                }
                Err(why) => {
                    // A size the compiler recorded still counts for the
                    // gap, whatever else is wrong with the function.
                    *largest = (*largest).max(sizes.get(&addr).copied().unwrap_or(0));
                    // Assembly nobody has accounted for has no number;
                    // code that breaks the number it has is broken.
                    if !why.ends_with(NO_ACCOUNT) {
                        broken.borrow_mut().insert(why.clone());
                    }
                    problems.insert(why);
                }
            }
            state.insert(addr, State::Open);
            let follow =
                if self.halts_for_good(addr) || self.ends_the_thread(addr, &mut BTreeSet::new()) {
                    // A halt, or an exit, with a depth: its frames and its
                    // direct callees'.
                    function.callees.iter().copied().collect()
                } else if function.ends_here() {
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
        open(
            entry,
            &mut work,
            &mut state,
            &mut problems,
            &mut frames,
            &mut largest,
        );
        while let Some((addr, todo)) = work.last_mut() {
            let addr = *addr;
            if let Some(next) = todo.pop() {
                match state.get(&next) {
                    None => open(
                        next,
                        &mut work,
                        &mut state,
                        &mut problems,
                        &mut frames,
                        &mut largest,
                    ),
                    Some(State::Open) => {
                        problems.insert(format!("recursion through {}", self.name(next)));
                    }
                    Some(State::Done(..)) => {}
                }
                continue;
            }
            work.pop();
            let function = &self.functions[&addr];
            let own = frames.get(&addr).copied().unwrap_or(0);
            let mut best = (own, None);
            // A panic path is not followed; a halt of the accepted shape is,
            // and so is an exit.
            if !function.ends_here()
                || self.halts_for_good(addr)
                || self.ends_the_thread(addr, &mut BTreeSet::new())
            {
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
            return Err(Unbounded {
                reasons: problems.into_iter().collect(),
                broken: broken.into_inner().into_iter().collect(),
                largest_frame: largest,
            });
        }
        let mut chain = Vec::new();
        let mut at = Some(entry);
        while let Some(addr) = at {
            let Some(State::Done(_, next)) = state.get(&addr) else {
                break;
            };
            chain.push((self.name(addr), frames[&addr]));
            at = *next;
        }
        let Some(State::Done(depth, _)) = state.get(&entry) else {
            unreachable!("the entry was closed");
        };
        Ok(Bound {
            entry: self.name(entry),
            depth: *depth,
            chain,
            largest_frame: largest,
            reachable: state.len(),
        })
    }

    /// Everything `entry` can reach by a direct transfer, with nothing
    /// left out: a panic path and a function that never returns are
    /// followed like any other (`bound` stops at them, since a panic's
    /// depth is not a check's). For the account of a fatal report, whose
    /// whole chain is the panic.
    ///
    /// `depth` is an upper bound only when `indirect`, `cycles` and
    /// `no_frame` are all empty. Otherwise it is the deepest chain of the
    /// direct calls with a known frame, and no bound at all.
    pub fn whole_chain(&self, entry: u64, sizes: &BTreeMap<u64, u64>, without: &[String]) -> Whole {
        let mut done: BTreeMap<u64, (u64, Option<u64>)> = BTreeMap::new();
        let mut open: BTreeSet<u64> = BTreeSet::new();
        let mut frames: BTreeMap<u64, u64> = BTreeMap::new();
        let mut whole = Whole::default();
        let mut work: Vec<(u64, Vec<u64>)> = Vec::new();
        let enter = |addr: u64,
                     work: &mut Vec<(u64, Vec<u64>)>,
                     open: &mut BTreeSet<u64>,
                     frames: &mut BTreeMap<u64, u64>,
                     whole: &mut Whole| {
            let Some(function) = self.functions.get(&addr) else {
                whole
                    .no_frame
                    .insert(format!("a call to {addr:#x}, which is not a function"));
                return false;
            };
            for site in &function.indirect {
                whole.indirect.insert(format!("{}: {site}", function.name));
            }
            whole
                .no_frame
                .extend(self.stack_pointer_problems(addr, sizes));
            match self.frame(addr, sizes) {
                Ok(frame) => {
                    frames.insert(addr, frame);
                }
                Err(why) => {
                    whole.no_frame.insert(why);
                }
            }
            open.insert(addr);
            // `without`: callees left out by name, on the caller's word
            // that they are not executed. The report says which.
            let follow = function
                .callees
                .iter()
                .copied()
                .filter(|callee| !without.iter().any(|name| self.name(*callee) == *name))
                .collect();
            work.push((addr, follow));
            true
        };
        if !enter(entry, &mut work, &mut open, &mut frames, &mut whole) {
            return whole;
        }
        while let Some((addr, todo)) = work.last_mut() {
            let addr = *addr;
            if let Some(next) = todo.pop() {
                if open.contains(&next) {
                    whole.cycles.insert(self.name(next));
                } else if !done.contains_key(&next)
                    && !enter(next, &mut work, &mut open, &mut frames, &mut whole)
                {
                    done.insert(next, (0, None));
                }
                continue;
            }
            work.pop();
            open.remove(&addr);
            let own = frames.get(&addr).copied().unwrap_or(0);
            let mut best = (own, None);
            for callee in &self.functions[&addr].callees {
                if without.iter().any(|name| self.name(*callee) == *name) {
                    continue;
                }
                if let Some((depth, _)) = done.get(callee) {
                    let through = own + 8 + depth;
                    if through > best.0 {
                        best = (through, Some(*callee));
                    }
                }
            }
            done.insert(addr, best);
        }
        let mut at = Some(entry);
        while let Some(addr) = at {
            let Some((_, next)) = done.get(&addr) else {
                break;
            };
            whole
                .chain
                .push((self.name(addr), frames.get(&addr).copied().unwrap_or(0)));
            at = *next;
        }
        whole.depth = done.get(&entry).map_or(0, |d| d.0);
        whole.reachable = done.len();
        whole
    }

    /// The deepest chain of callers above `target`, from a stack's base.
    /// `pointed_at`: functions whose address the image stores or loads.
    ///
    /// A chain of callers is a path of direct calls, so it has a bound
    /// only if every way into each caller is a direct call the graph
    /// shows. It fails on a caller, or the target, whose address is taken
    /// (some chain reaches it through a pointer, from callers unknown); on
    /// a caller with no caller that is not a stack's base; on a cycle; and
    /// on a caller whose frame or stack pointer has no account.
    pub fn above(
        &self,
        target: u64,
        sizes: &BTreeMap<u64, u64>,
        pointed_at: &BTreeSet<u64>,
    ) -> Result<Above, Vec<String>> {
        let mut callers: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for (addr, function) in &self.functions {
            for callee in &function.callees {
                callers.entry(*callee).or_default().insert(*addr);
            }
        }
        let none = BTreeSet::new();
        let is_base = |addr: u64| {
            self.functions
                .get(&addr)
                .is_some_and(|f| STACK_BASES.contains(&f.name.as_str()))
        };
        let mut problems: BTreeSet<String> = BTreeSet::new();
        // Every function above the target, the target included.
        let mut seen: BTreeSet<u64> = BTreeSet::from([target]);
        let mut queue = vec![target];
        while let Some(addr) = queue.pop() {
            let into = callers.get(&addr).unwrap_or(&none);
            if is_base(addr) {
                if !into.is_empty() {
                    problems.insert(format!(
                        "{} is a stack's base and is also called",
                        self.name(addr)
                    ));
                }
                continue;
            }
            if pointed_at.contains(&addr) {
                problems.insert(format!(
                    "{} can be reached through a pointer (its address is stored or loaded), \
                     so its callers are not all known",
                    self.name(addr)
                ));
            }
            if into.is_empty() {
                problems.insert(format!(
                    "{} has no caller this check can see and is not a known base of a stack",
                    self.name(addr)
                ));
            }
            for caller in into {
                if seen.insert(*caller) {
                    queue.push(*caller);
                }
            }
        }
        let mut frames: BTreeMap<u64, u64> = BTreeMap::new();
        for addr in seen.iter().filter(|a| **a != target) {
            problems.extend(self.stack_pointer_problems(*addr, sizes));
            match self.frame(*addr, sizes) {
                Ok(frame) => {
                    frames.insert(*addr, frame);
                }
                Err(why) => {
                    problems.insert(why);
                }
            }
        }
        // The depth above each function: the deepest of its callers' own
        // depth above, plus that caller's frame and the return address.
        enum State {
            Open,
            Done(u64, Option<u64>),
        }
        let mut state: BTreeMap<u64, State> = BTreeMap::new();
        let mut work: Vec<(u64, Vec<u64>)> = Vec::new();
        let todo = |addr: u64| -> Vec<u64> {
            if is_base(addr) {
                Vec::new()
            } else {
                callers
                    .get(&addr)
                    .unwrap_or(&none)
                    .iter()
                    .copied()
                    .collect()
            }
        };
        state.insert(target, State::Open);
        work.push((target, todo(target)));
        while let Some((addr, rest)) = work.last_mut() {
            let addr = *addr;
            if let Some(next) = rest.pop() {
                match state.get(&next) {
                    None => {
                        state.insert(next, State::Open);
                        work.push((next, todo(next)));
                    }
                    Some(State::Open) => {
                        problems.insert(format!(
                            "recursion among the callers, through {}",
                            self.name(next)
                        ));
                    }
                    Some(State::Done(..)) => {}
                }
                continue;
            }
            work.pop();
            let mut best = (0, None);
            for caller in todo(addr) {
                if let Some(State::Done(above, _)) = state.get(&caller) {
                    let through = above + frames.get(&caller).copied().unwrap_or(0) + 8;
                    if through > best.0 {
                        best = (through, Some(caller));
                    }
                }
            }
            state.insert(addr, State::Done(best.0, best.1));
        }
        if !problems.is_empty() {
            return Err(problems.into_iter().collect());
        }
        let Some(State::Done(depth, first)) = state.get(&target) else {
            unreachable!("the target was closed");
        };
        let mut at = *first;
        let mut chain = Vec::new();
        while let Some(addr) = at {
            chain.push((self.name(addr), frames[&addr]));
            at = match state.get(&addr) {
                Some(State::Done(_, next)) => *next,
                _ => None,
            };
        }
        chain.reverse();
        Ok(Above {
            depth: *depth,
            chain,
            callers: seen.len() - 1,
        })
    }

    /// `call_on_stack`'s switch is the five instructions this module's
    /// `ENTRY_PROLOGUE` accounts for, in every instance.
    pub fn prologue_is_as_accounted(text: &str) -> Result<usize, String> {
        let lines: Vec<String> = text
            .lines()
            .filter_map(|l| {
                l.trim_start()
                    .split_once(':')
                    .map(|(_, body)| squeeze(body))
            })
            .collect();
        let mut found = 0;
        for (at, line) in lines.iter().enumerate() {
            if line != "callq *%rdx" {
                continue;
            }
            if lines[at.saturating_sub(4)..at]
                .iter()
                .map(String::as_str)
                .eq(SWITCH)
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
    /// Bounds the check made and that do not hold, and anything wrong with
    /// what it was given (a missing entry, an unknown installed handler, an
    /// account its assembly breaks).
    pub failures: Vec<String>,
    /// Arrivals on the interrupted stack that are installed and that the
    /// check cannot bound: (which, why). No total includes them.
    pub unbounded: Vec<(String, String)>,
}

/// The arrivals known to have no bound, recorded when OT-129 2b.3 landed
/// and closed by OT-134 (a per-CPU interrupt stack and a machine-check
/// stack of its own, after which these no longer run on the interrupted
/// stack). `cargo xtask stack-depth` reports them and does not fail on
/// them; an unbounded arrival that is not here is a new gap and does.
pub const RECORDED_UNBOUNDED: &[&str] = &[
    "timer_isr_entry",
    "reschedule_ipi_entry",
    "ahci_msi_interrupt_entry",
    "xhci_msi_interrupt_entry",
    "i2c_hid_interrupt_entry",
    MACHINE_CHECK,
    // Since PR #270 (`RECORDED_SINCE_270`).
    "tlb_shootdown_ipi_entry",
    "nvme_msi_interrupt_entry",
    "spurious_interrupt_entry",
    "i8042_interrupt_entry",
];

/// Recorded by the PM's ruling of 2026-12-25, not modelled: every
/// interrupt entry that can return to ring 3 reaches the refusal of a
/// non-canonical return address (`user_return_rip_refused`), which kills
/// the process and so never returns, without being a panic. The check
/// gives that no depth. The fix is the kernel's (OT-134 P0b; backlog
/// B-42), not an account here.
const RECORDED_SINCE_270: &[&str] = &[
    "tlb_shootdown_ipi_entry",
    "nvme_msi_interrupt_entry",
    "spurious_interrupt_entry",
    "i8042_interrupt_entry",
];

/// Why a recorded arrival is recorded, for the report.
pub fn recorded_reason(which: &str) -> &'static str {
    if RECORDED_SINCE_270.contains(&which) {
        "recorded: reaches the non-canonical-return refusal (PR #270), whose process kill is an \
         exit at irq_depth 0 since OT-134 P0b (witnesses `irq_tail_refuse` and the switch \
         wrappers' assertion); the exit's own chain (`sched::exit`) has no bound yet: R5's \
         accounts"
    } else {
        "recorded, closed by OT-134"
    }
}

impl Report {
    /// Unbounded arrivals that are not on the recorded list.
    pub fn unrecorded(&self) -> Vec<&str> {
        self.unbounded
            .iter()
            .map(|(which, _)| which.as_str())
            .filter(|which| !RECORDED_UNBOUNDED.contains(which))
            .collect()
    }
}

fn short(name: &str) -> String {
    match name.char_indices().nth(110) {
        Some((at, _)) => format!("{}…", &name[..at]),
        None => name.to_string(),
    }
}

/// The first few reasons, and how many there are.
fn reasons(why: &[String]) -> String {
    const SHOWN: usize = 8;
    let mut text = why
        .iter()
        .take(SHOWN)
        .map(|w| short(w))
        .collect::<Vec<_>>()
        .join("; ");
    if why.len() > SHOWN {
        text.push_str(&format!("; and {} more", why.len() - SHOWN));
    }
    format!("{} reason(s): {text}", why.len())
}

fn is_interrupt_entry(name: &str) -> bool {
    name == "timer_isr_entry" || name.ends_with("_interrupt_entry") || name.ends_with("_ipi_entry")
}

fn is_interrupt_handler(name: &str) -> bool {
    name == "timer_rust_handler" || name.ends_with("_ipi_body") || name.ends_with("_interrupt_body")
}

/// The whole check on one kernel's disassembly and frame sizes.
/// `pointers_in_data`: [`code_pointers_in_data`] for the same kernel.
#[cfg(test)]
pub fn check(
    disassembly: &str,
    sizes: &BTreeMap<u64, u64>,
    pointers_in_data: &BTreeMap<u64, u64>,
) -> Report {
    check_image(disassembly, sizes, pointers_in_data, None)
}

/// Where every jump table of a graph can land, read from the image.
pub type TableLandings<'a> = &'a dyn Fn(&Graph) -> BTreeSet<u64>;

/// [`check`], with the image's jump tables readable (`table_landings`:
/// [`jump_table_landings`] over the same kernel). Without them an
/// accepted shape in a function that has a jump table is refused.
pub fn check_image(
    disassembly: &str,
    sizes: &BTreeMap<u64, u64>,
    pointers_in_data: &BTreeMap<u64, u64>,
    table_landings: Option<TableLandings<'_>>,
) -> Report {
    use inference_stack_logic as stack;
    let mut graph = parse_unheld(disassembly);
    // The accepted shapes, held against every code address the image's
    // data holds and everywhere its jump tables land: a pointer or a
    // table entry into the middle of one is a way in.
    let mut ways_in: BTreeSet<u64> = pointers_in_data.values().copied().collect();
    if let Some(landings) = table_landings {
        ways_in.extend(landings(&graph));
    }
    graph.hold_shapes(&ways_in, table_landings.is_some());
    let graph = graph;
    let mut lines = Vec::new();
    let mut failures = Vec::new();
    let mut unbounded: Vec<(String, String)> = Vec::new();
    let capacity = stack::SIZE - stack::CANARY_LEN as u64;
    let gap_limit = stack::GUARD_LOW;
    // The largest single frame anywhere in what was looked at, bounded or
    // not, for the gap check.
    let mut largest_frame = 0;

    match Graph::prologue_is_as_accounted(disassembly) {
        Ok(n) => lines.push(format!(
            "stack switch: {n} instance(s), each {ENTRY_PROLOGUE} bytes before the first frame"
        )),
        // Absent only when no symbol of the stack switch is in the image
        // (a kernel built without the inference stack).
        Err(_) if !graph.has_symbol_containing(STACK_SWITCH_SYMBOLS) => lines.push(format!(
            "stack switch: not in this kernel (no symbol containing `{STACK_SWITCH_SYMBOLS}`)"
        )),
        Err(e) => failures.push(e),
    }
    // Loud, wherever it is: a function this check could not read, reached
    // by a bound or not.
    let unread: Vec<(&Function, &String)> = graph
        .functions
        .values()
        .flat_map(|f| f.unread.iter().map(move |what| (f, what)))
        .collect();
    if let Some((first, what)) = unread.first() {
        failures.push(format!(
            "{} instruction(s) or line(s) this check cannot read, in {} function(s); the first: {} in {}",
            unread.len(),
            graph.functions.values().filter(|f| !f.unread.is_empty()).count(),
            what,
            first.name
        ));
    }
    let held = graph.shapes_held();
    lines.push(format!(
        "accepted shapes, each with one way in (taken as what they set up, not followed): {}{}",
        held.len(),
        held.iter()
            .map(|(what, name)| format!("; {what} in {name}"))
            .collect::<String>()
    ));
    lines.push(format!(
        "instructions: every mnemonic is classified ({} that transfer control, {} prefixes, {} that do not); unread: {}",
        TRANSFERS.len(),
        PREFIXES.len(),
        PLAIN.len(),
        unread.len()
    ));

    // What can arrive on the interrupted stack, from the interrupt table
    // the kernel installs: every handler address its builder loads. (Not
    // from which functions end in `iretq`: a handler that never returns,
    // the machine check's, has none.)
    let mut reserve: Option<u64> = Some(0);
    // The deepest arrival that does have a bound. An arrival without one
    // takes the reserve away; it must not take this with it (relay 1044,
    // F1): what was bounded is still held to every capacity below.
    let mut bounded_arrival: u64 = 0;
    let mut entries_seen = 0;
    let mut faults = 0;
    let mut own_stack = 0;
    let mut handled: BTreeSet<u64> = BTreeSet::new();
    let builders: BTreeSet<u64> = graph
        .functions
        .iter()
        .filter(|(_, f)| f.name.contains(IDT_BUILDER) && !f.name.ends_with("::shim"))
        .map(|(addr, _)| *addr)
        .collect();
    // An address the builder names is a handler's, or a word of data
    // that holds one (an entry stub written in assembly is reached
    // through the global offset table).
    let installed: BTreeSet<u64> = builders
        .iter()
        .flat_map(|addr| graph.functions[addr].loads_code.iter().copied())
        .map(|named| pointers_in_data.get(&named).copied().unwrap_or(named))
        .filter(|addr| graph.functions.contains_key(addr) && !builders.contains(addr))
        .collect();
    if installed.is_empty() {
        reserve = None;
        failures.push(
            "no interrupt table was found: no function that builds it loads a handler's address"
                .into(),
        );
    }
    // A handler the builder names and an installed shim also reaches is
    // counted once, through the shim.
    let behind_a_shim: BTreeSet<u64> = installed
        .iter()
        .flat_map(|addr| graph.functions[addr].callees.iter().copied())
        .collect();
    for addr in &installed {
        let function = &graph.functions[addr];
        let name = function.name.as_str();
        handled.insert(*addr);
        handled.extend(function.callees.iter().copied());
        if behind_a_shim.contains(addr) {
            continue;
        }
        // An exception's handler: the entry itself, or what its shim
        // reaches, by its whole name.
        let handlers: Vec<(&str, Exception)> = std::iter::once(addr)
            .chain(function.callees.iter())
            .filter_map(|a| graph.functions.get(a))
            .filter_map(|f| {
                EXCEPTION_HANDLERS
                    .iter()
                    .find(|(known, _)| *known == f.name)
                    .copied()
            })
            .collect();
        let mut handler = "";
        let what = if is_interrupt_entry(name) {
            entries_seen += 1;
            "interrupt"
        } else if !name.starts_with(EXCEPTION_ENTRIES) {
            reserve = None;
            failures.push(format!(
                "the interrupt table's builder loads the address of {name}, which is not an \
                 entry this check knows"
            ));
            continue;
        } else {
            match handlers.as_slice() {
                [(known, Exception::ArrivesAndHalts)] => {
                    // Asynchronous, on the interrupted stack, and it runs
                    // there before it halts: part of the reserve.
                    // "Halts" is a claim about the code, and it is checked:
                    // a handler that can return is not the handler this
                    // list describes (relay 1053).
                    let returns = std::iter::once(addr)
                        .chain(function.callees.iter())
                        .filter_map(|a| graph.functions.get(a))
                        .any(|f| f.name == *known && !f.never_returns);
                    if returns {
                        reserve = None;
                        failures.push(format!(
                            "{known} is installed as an arrival that halts, and it is not proven \
                             never to return: some path from its entry reaches a return, an \
                             unknown jump, or the end of the function"
                        ));
                    }
                    handler = known;
                    entries_seen += 1;
                    "machine check or stop entry"
                }
                [(_, Exception::OwnStack)] => {
                    own_stack += 1;
                    continue;
                }
                [(_, Exception::Fault)] => {
                    faults += 1;
                    continue;
                }
                found => {
                    // Not a fault by default: a handler this check has not
                    // read could be anything (relay 1044, F3).
                    reserve = None;
                    failures.push(format!(
                        "the interrupt table installs {name}, which is, or reaches, {} of the \
                         exception handlers this check knows by name; it must be exactly one \
                         (it calls: {})",
                        found.len(),
                        function
                            .callees
                            .iter()
                            .map(|a| short(&graph.name(*a)))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                    continue;
                }
            }
        };
        // A handler that arrives and halts runs its halt on the
        // interrupted stack. Where the halt is a panic, the bound above
        // stops at the panic's entry (an overflow on a path that is
        // already a halt is a halt), and that prefix is not the depth the
        // reserve needs: the panic handler prints, draws and flushes on
        // this stack. Not followed, so not bounded (relay 1035, h).
        let halts = what != "interrupt";
        // What the recorded list calls it: an interrupt's entry by its own
        // name; a halting arrival by its handler's whole name (the shims
        // share a name).
        let which = if halts { handler } else { name }.to_string();
        let stops = if halts {
            graph.stops_at_a_panic(*addr)
        } else {
            Vec::new()
        };
        match graph.bound(*addr, sizes) {
            Ok(bound) if !stops.is_empty() => {
                largest_frame = largest_frame.max(bound.largest_frame);
                reserve = None;
                unbounded.push((
                    which,
                    format!(
                        "{what} {name} cannot be bounded: its halt is a panic ({}), which \
                         runs on the interrupted stack and whose depth this check does not \
                         follow; the {} bytes it can state end where the panic begins",
                        short(&stops[0]),
                        bound.depth
                    ),
                ));
                lines.push(format!(
                    "{what} {name}: NOT BOUNDED: {} bytes down to the panic's entry, and the \
                     panic handler's own depth below that is not followed",
                    bound.depth
                ));
            }
            Ok(bound) => {
                largest_frame = largest_frame.max(bound.largest_frame);
                reserve = reserve.map(|r| r.max(bound.depth));
                bounded_arrival = bounded_arrival.max(bound.depth);
                if bound.depth > THREAD_STACK {
                    failures.push(format!(
                        "{what} {name} needs {} bytes below the interrupted stack pointer; a \
                         thread stack has {THREAD_STACK}",
                        bound.depth
                    ));
                }
                lines.push(format!(
                    "{what} {name}: {} bytes below the interrupted stack pointer, over {} \
                     frames ({} functions reachable)",
                    bound.depth,
                    bound.chain.len(),
                    bound.reachable
                ));
            }
            Err(why) => {
                largest_frame = largest_frame.max(why.largest_frame);
                reserve = None;
                // Code on the way that breaks its own frame or account is
                // a failure, whichever arrival it is on: the recorded gap
                // is chains with no bound, not assembly that changed.
                for broke in &why.broken {
                    failures.push(format!("{what} {name}: {broke}"));
                }
                unbounded.push((
                    which,
                    format!("{what} {name} cannot be bounded: {}", reasons(&why.reasons)),
                ));
                lines.push(format!("{what} {name}: NOT BOUNDED, every reason:"));
                lines.extend(why.reasons.iter().map(|w| format!("    {}", short(w))));
            }
        }
    }
    // The other direction: a function that returns from an interrupt and
    // that the table does not reach. If nothing in the image holds its
    // address it cannot be entered (a stub for a vector this build does
    // not install); if something does, it is installed by a route this
    // check did not read.
    let mut not_installed = 0;
    for (addr, function) in &graph.functions {
        if !function.iret
            || RETURNS_TO_USER.contains(&function.name.as_str())
            || handled.contains(addr)
        {
            continue;
        }
        let referenced =
            graph.constants.contains(addr) || pointers_in_data.values().any(|v| v == addr);
        if referenced {
            reserve = None;
            failures.push(format!(
                "{} ends in `iretq`, its address is held somewhere in the image, and the \
                 interrupt table this check read does not reach it",
                function.name
            ));
        } else {
            not_installed += 1;
            handled.extend(function.callees.iter().copied());
        }
    }
    if not_installed > 0 {
        lines.push(format!(
            "{not_installed} interrupt stub(s) are in the image and not installed: nothing \
             holds their address"
        ));
    }
    // A handler that arrives and halts, by name, that no installed entry
    // reaches: its depth would be missing from the reserve.
    for (addr, function) in &graph.functions {
        let named = EXCEPTION_HANDLERS
            .iter()
            .any(|(known, kind)| *kind == Exception::ArrivesAndHalts && *known == function.name);
        if !named || handled.contains(addr) {
            continue;
        }
        reserve = None;
        let mut why = vec![format!(
            "{} is reached from no entry the interrupt table installs",
            function.name
        )];
        match graph.bound(*addr, sizes) {
            Ok(bound) => largest_frame = largest_frame.max(bound.largest_frame),
            Err(unbounded) => {
                largest_frame = largest_frame.max(unbounded.largest_frame);
                why.push(format!(
                    "it cannot be bounded: {}",
                    reasons(&unbounded.reasons)
                ));
            }
        }
        failures.push(why.join("; "));
    }
    // A handler by name with no entry stub above it: the stub is how its
    // saves and its extended-state area are counted.
    for (addr, function) in &graph.functions {
        if !is_interrupt_handler(&function.name) || handled.contains(addr) {
            continue;
        }
        reserve = None;
        let mut why = vec![format!(
            "interrupt handler {} has no entry stub this check knows",
            function.name
        )];
        match graph.bound(*addr, sizes) {
            Ok(bound) => largest_frame = largest_frame.max(bound.largest_frame),
            Err(unbounded) => {
                largest_frame = largest_frame.max(unbounded.largest_frame);
                why.push(format!(
                    "it cannot be bounded: {}",
                    reasons(&unbounded.reasons)
                ));
            }
        }
        failures.push(why.join("; "));
    }
    if entries_seen == 0 {
        reserve = None;
        failures.push("the kernel has no interrupt entries by the names this check knows".into());
    }
    lines.push(format!(
        "interrupt table: {} entries installed; {faults} are synchronous faults, not in the \
         reserve (a fault inside a check is a fault in that code, and in ring 0 it stops the \
         machine); {own_stack} are the non-maskable interrupt and the double fault, taken as \
         having stacks of their own (`idt.rs` sets them; the image is not read for it)",
        installed.difference(&behind_a_shim).count()
    ));
    match reserve {
        Some(reserve) => lines.push(format!(
            "asynchronous reserve: {reserve} bytes (the deepest of {entries_seen} entries \
             that arrive on the interrupted stack, one at a time)"
        )),
        None => lines.push(format!(
            "asynchronous reserve: NOT BOUNDED (see the unbounded arrivals); the totals below \
             are held to the deepest arrival that is bounded, {bounded_arrival} bytes, and to \
             nothing for the others"
        )),
    }

    // The two entries on the borrowed stack.
    let entries = graph.entries(|name| {
        name.starts_with("kernel::mm::inference_stack::call_on_stack::trampoline::<")
            && name.contains("kernel::signed_install::check_under::{closure")
    });
    // "Not in this kernel" only when the image has **no symbol at all** of
    // the signed installer: then there is nothing to bound and nothing is
    // hidden. If any is present, the two entries are required as before.
    let installer_present = graph.has_symbol_containing(SIGNED_INSTALL_SYMBOLS);
    if entries.is_empty() && !installer_present {
        lines.push(format!(
            "signature checks on the inference stack: not in this kernel (no symbol \
             containing `{SIGNED_INSTALL_SYMBOLS}`)"
        ));
    } else if entries.len() != 2 {
        failures.push(format!(
            "expected the two signature-check entries on the inference stack, found {}",
            entries.len()
        ));
    }
    let mut deepest_entry = 0;
    for entry in entries {
        match graph.bound(entry, sizes) {
            Ok(bound) => {
                largest_frame = largest_frame.max(bound.largest_frame);
                deepest_entry = deepest_entry.max(ENTRY_PROLOGUE + bound.depth);
                lines.push(format!(
                    "entry {}: call chain {} bytes over {} frames ({} functions reachable); \
                     with the switch {} of {capacity} bytes{}",
                    short(&bound.entry),
                    bound.depth,
                    bound.chain.len(),
                    bound.reachable,
                    ENTRY_PROLOGUE + bound.depth,
                    reserve.map_or(String::new(), |r| format!(
                        ", with the reserve {}",
                        ENTRY_PROLOGUE + bound.depth + r
                    )),
                ));
                for (name, frame) in &bound.chain {
                    lines.push(format!("    {frame:>6}  {}", short(name)));
                }
                let total = ENTRY_PROLOGUE + bound.depth + reserve.unwrap_or(bounded_arrival);
                if total > capacity {
                    failures.push(format!(
                        "entry {} needs {total} bytes; the stack has {capacity}",
                        bound.entry
                    ));
                }
            }
            Err(why) => {
                largest_frame = largest_frame.max(why.largest_frame);
                failures.push(format!(
                    "entry {} cannot be bounded: {}",
                    graph.name(entry),
                    reasons(&why.reasons)
                ));
            }
        }
    }
    if let Some(reserve) = reserve
        && deepest_entry > 0
        && deepest_entry + reserve <= capacity
    {
        lines.push(format!(
            "    holds while the extended-state area is at most {} bytes (the cap is {XSAVE_AREA})",
            XSAVE_AREA + (capacity - deepest_entry - reserve)
        ));
    }

    // No probes: one frame larger than the unmapped extent could step over
    // it. (Depth that accumulates over calls is caught at the first page.)
    // Every frame recorded anywhere in the image counts, reached by a
    // chain above or not, and so does every reviewed account and every
    // single subtraction in assembly without one.
    let mut recorded = sizes.values().copied().max().unwrap_or(0);
    let mut assembly = 0;
    for (addr, function) in &graph.functions {
        if let Some(size) = sizes.get(addr) {
            recorded = recorded.max(size + function.aligned);
            continue;
        }
        assembly = assembly.max(function.largest_step);
        if let Some(account) = Graph::account(function) {
            if account.xsave {
                assembly = assembly.max(account.align + XSAVE_AREA);
            }
            continue;
        }
        if !function.dynamic_rsp.is_empty()
            || function.xsave_reserves != 0
            || function.pops_rsp > function.switches
        {
            failures.push(format!(
                "{} sets the stack pointer at run time and has no reviewed account, so the \
                 largest gap in the image is not known",
                function.name
            ));
        }
    }
    largest_frame = largest_frame.max(recorded).max(assembly);
    let gap = largest_frame + 8;
    lines.push(format!(
        "largest untouched gap: {gap} bytes (the largest frame recorded in the image is \
         {recorded}; the largest step in assembly {assembly}); the unmapped extent below the \
         stack is {gap_limit}"
    ));
    if gap >= gap_limit {
        failures.push(format!(
            "a frame of {largest_frame} bytes could step over the {gap_limit}-byte unmapped extent"
        ));
    }

    // The inventory's hashing, on the caller's own stack: everything above
    // it from the stack's base, its own chain, and an interrupt.
    let mut pointed_at: BTreeSet<u64> = pointers_in_data.values().copied().collect();
    pointed_at.extend(graph.constants.iter().copied());
    pointed_at.retain(|addr| graph.functions.contains_key(addr));
    let hashing = graph.entries(|name| name == "signed_manifest_core::fresh::check_inventory");
    match hashing.as_slice() {
        [entry] => {
            let below = graph.bound(*entry, sizes);
            let above = graph.above(*entry, sizes, &pointed_at);
            match &below {
                Ok(bound) => {
                    lines.push(format!(
                        "hashing (check_inventory, on the caller's stack): its own chain {} \
                         bytes over {} frames",
                        bound.depth,
                        bound.chain.len()
                    ));
                    for (name, frame) in &bound.chain {
                        lines.push(format!("    {frame:>6}  {}", short(name)));
                    }
                }
                Err(why) => failures.push(format!(
                    "the hashing's chain cannot be bounded: {}",
                    reasons(&why.reasons)
                )),
            }
            match &above {
                Ok(above) => {
                    lines.push(format!(
                        "hashing: the callers above it, from the stack's base: {} bytes over \
                         {} frames ({} functions can be above it)",
                        above.depth,
                        above.chain.len(),
                        above.callers
                    ));
                    for (name, frame) in &above.chain {
                        lines.push(format!("    {frame:>6}  {}", short(name)));
                    }
                }
                Err(why) => failures.push(format!(
                    "the callers above the hashing cannot be bounded: {}",
                    reasons(why)
                )),
            }
            if let (Ok(bound), Ok(above)) = (&below, &above) {
                let synchronous = above.depth + bound.depth;
                let total = synchronous + reserve.unwrap_or(bounded_arrival);
                lines.push(format!(
                    "hashing: {synchronous} of {THREAD_STACK} bytes of a thread stack{}",
                    reserve.map_or(String::new(), |_| format!(", with the reserve {total}"))
                ));
                if total > THREAD_STACK {
                    failures.push(format!(
                        "the hashing needs {total} bytes of the caller's stack; a thread \
                         stack has {THREAD_STACK}"
                    ));
                } else if reserve.is_some() {
                    // Two areas: the syscall's entry and the interrupt's.
                    lines.push(format!(
                        "    holds while the extended-state area is at most {} bytes (the cap \
                         is {XSAVE_AREA})",
                        XSAVE_AREA + (THREAD_STACK - total) / 2
                    ));
                }
            }
        }
        // The same rule: absent only if no symbol of the manifest verifier
        // is in the image.
        [] if !graph.has_symbol_containing(MANIFEST_VERIFIER_SYMBOLS) => lines.push(format!(
            "hashing (check_inventory): not in this kernel (no symbol containing \
             `{MANIFEST_VERIFIER_SYMBOLS}`)"
        )),
        other => failures.push(format!(
            "expected one `check_inventory`, found {}",
            other.len()
        )),
    }
    lines.push(format!(
        "the extended-state area is at most {XSAVE_AREA} bytes: the kernel's cap \
         (`fpu_logic::XSAVE_AREA_CAP`; the boot CPU publishes no larger area), unless the \
         kernel was built with `xsave-area-uncapped`"
    ));
    lines.push(format!(
        "taken on trust: a thread stack is {THREAD_STACK} bytes; the non-maskable interrupt and the double fault have stacks \
         of their own; one interrupt at a time on a stack (an interrupt gate masks \
         the next, and this check does not prove that no handler turns interrupts back on); \
         an indirect jump is a jump table, staying in its function, when a `movslq (..,4)` and \
         an `addq` are among the three instructions before it (that run is not held to one \
         way in); where a jump table can land is read only from the data section that \
         holds the address the function names for it (a table whose selectable slots lie in \
         another section is not covered); what an instruction does to the stack pointer is read from its mnemonic and \
         operands (pushes, `enter`, `leave`, writes to `rsp`), not from the mnemonic tables"
    ));
    Report {
        lines,
        failures,
        unbounded,
    }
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

/// [`Graph::why`] on a built kernel.
pub fn why_elf(elf: &Path, part: &str) -> Result<Vec<String>, String> {
    Ok(parse_disassembly(&disassemble(elf)?).why(part))
}

/// The graph of a built kernel, with its accepted shapes held against the
/// image as [`check_image`] holds them.
fn graph_of_elf(elf: &Path) -> Result<(Graph, Vec<u8>), String> {
    let bytes = std::fs::read(elf).map_err(|e| format!("read {}: {e}", elf.display()))?;
    let mut graph = parse_unheld(&disassemble(elf)?);
    let mut ways_in: BTreeSet<u64> = code_pointers_in_data(&bytes)?.values().copied().collect();
    ways_in.extend(jump_table_landings(&graph, &bytes)?);
    graph.hold_shapes(&ways_in, true);
    Ok((graph, bytes))
}

/// [`Graph::whole_chain`] for every function whose whole name is `name`.
pub fn whole_chain_elf(
    elf: &Path,
    name: &str,
    without: &[String],
) -> Result<Vec<(u64, Whole)>, String> {
    let (graph, bytes) = graph_of_elf(elf)?;
    let sizes = parse_stack_sizes(elf_section(&bytes, ".stack_sizes")?)?;
    let found: Vec<(u64, Whole)> = graph
        .functions
        .iter()
        .filter(|(_, f)| f.name == name)
        .map(|(addr, _)| (*addr, graph.whole_chain(*addr, &sizes, without)))
        .collect();
    if found.is_empty() {
        return Err(format!("no function named `{name}`"));
    }
    Ok(found)
}

/// The check on a built kernel.
pub fn check_elf(elf: &Path) -> Result<Report, String> {
    let bytes = std::fs::read(elf).map_err(|e| format!("read {}: {e}", elf.display()))?;
    let sizes = parse_stack_sizes(elf_section(&bytes, ".stack_sizes")?)?;
    let pointers = code_pointers_in_data(&bytes)?;
    // Checked once here, so the closure below cannot fail.
    elf_sections(&bytes)?;
    let tables = |graph: &Graph| jump_table_landings(graph, &bytes).unwrap_or_default();
    Ok(check_image(
        &disassemble(elf)?,
        &sizes,
        &pointers,
        Some(&tables),
    ))
}

// ---------------------------------------------------------------------------
// OT-134 F0b: the fatal reporter's bound (`--bound-fatal`).
// ---------------------------------------------------------------------------

/// The reporter's roots: the functions a fatal entry calls into `neo-fatal`
/// with. From a root to the halt, everything must be closed.
pub const FATAL_ROOTS: &[&str] = &["neo_fatal::entry::trap", "neo_fatal::entry::stop"];
/// The reporter's halt.
pub const FATAL_HALT: &str = "neo_fatal::halt";
/// Every stack `gdt.rs` gives an entry of its own (double fault, NMI,
/// timer): 20 KiB each.
pub const FATAL_OWN_STACK_BYTES: u64 = 20 * 1024;

/// The stack a fatal entry reports on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FatalStack {
    /// A stack of its own (`gdt.rs`): the double fault's, or the timer's
    /// (where the canary's stop moves to). The composed sum must fit it.
    Own,
    /// Whatever stack was interrupted (a ring-0 exception with no stack of
    /// its own). The sum is reported as bytes needed below the fault's
    /// stack pointer; that they are there is not this gate's claim.
    Interrupted,
}

/// One fatal entry: the handler by its whole name, the stack it reports on,
/// and what the CPU pushes for it (0 for a software stop).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FatalEntry {
    pub handler: &'static str,
    pub stack: FatalStack,
    pub hardware: u64,
    /// Callees of the functions between the handler and the reporter that
    /// may reach a panic path, by whole name, each with its reason: they
    /// are the handler's non-fatal paths (a ring-3 kill, a fixup), not a
    /// step of the fatal report. A panic-reaching callee that is not named
    /// here fails the gate, and so does a name here that matches nothing.
    pub excluded: &'static [(&'static str, &'static str)],
}

/// What the CPU pushes: five words, an error code for some, and up to
/// eight bytes of alignment.
const TRAP: u64 = 40 + 8;
const TRAP_WITH_CODE: u64 = 48 + 8;

const fn interrupted(
    handler: &'static str,
    hardware: u64,
    excluded: &'static [(&'static str, &'static str)],
) -> FatalEntry {
    FatalEntry {
        handler,
        stack: FatalStack::Interrupted,
        hardware,
        excluded,
    }
}

/// The exceptions' ring-3 leg, the one exclusion most entries have.
const RING3_LEG: &[(&str, &str)] = &[(
    "kernel::arch::x86_64::idt::contain_user_fault",
    "the ring-3 leg: the faulting process is killed and the kernel goes on; for a trap in kernel mode it returns at once, before the report",
)];

/// A test kernel's hooks in a handler (`kernel::test_harness::...`): what a
/// scenario runs in place of, or ahead of, the report. They are in no
/// shipped kernel, so the table cannot name them per entry without every
/// such name being stale in the two kernels the gate holds; they are
/// excluded by this prefix, and the report lists each one it met.
const TEST_HOOKS: &str = "kernel::test_harness::";
const TEST_HOOK_REASON: &str = "a test kernel's hook; in no shipped kernel";

/// The fatal entries (OT-134 note 22.4). A handler in this table that the
/// kernel holds must reach a root; one the kernel does not hold (a build
/// without it) is skipped; a kernel in which none is held fails.
pub const FATAL_ENTRIES: &[FatalEntry] = &[
    FatalEntry {
        handler: "kernel::arch::x86_64::idt::double_fault",
        stack: FatalStack::Own,
        hardware: TRAP_WITH_CODE,
        excluded: &[],
    },
    FatalEntry {
        handler: "kernel::sched::stack_canary::report",
        stack: FatalStack::Own,
        hardware: 0,
        excluded: &[],
    },
    // The NMI runs on its own IST stack. Its terminal path reports without
    // claiming (note 22.3); the path to the root is the same call.
    FatalEntry {
        handler: "kernel::arch::x86_64::idt::nmi",
        stack: FatalStack::Own,
        hardware: TRAP,
        excluded: &[(
            "kernel::arch::x86_64::cpu_stop::park_from_nmi",
            "the shutdown park: during a shutdown this CPU halts there quietly; otherwise it returns at once, before the report (only in kernels with the shutdown path)",
        )],
    },
    interrupted("kernel::arch::x86_64::idt::machine_check", TRAP, &[]),
    // OT-134 P0b: the interrupt tail's halts, software stops on the stack
    // they were reached on (a switch wrapper's depth assertion; a bad
    // action tag), and the test kernels' interrupt-flag stop.
    interrupted("kernel::sched::irq_tail::switch_at_depth", 0, &[]),
    interrupted("kernel::sched::irq_tail::bad_action", 0, &[]),
    interrupted("irq_body_returned_with_if", 0, &[]),
    interrupted("kernel::arch::x86_64::idt::divide_error", TRAP, RING3_LEG),
    interrupted("kernel::arch::x86_64::idt::debug", TRAP, RING3_LEG),
    interrupted("kernel::arch::x86_64::idt::overflow", TRAP, RING3_LEG),
    interrupted("kernel::arch::x86_64::idt::bound_range", TRAP, RING3_LEG),
    interrupted("kernel::arch::x86_64::idt::invalid_opcode", TRAP, RING3_LEG),
    interrupted(
        "kernel::arch::x86_64::idt::device_not_available",
        TRAP,
        RING3_LEG,
    ),
    interrupted(
        "kernel::arch::x86_64::idt::invalid_tss",
        TRAP_WITH_CODE,
        &[],
    ),
    interrupted(
        "kernel::arch::x86_64::idt::segment_not_present",
        TRAP_WITH_CODE,
        RING3_LEG,
    ),
    interrupted(
        "kernel::arch::x86_64::idt::stack_segment_fault",
        TRAP_WITH_CODE,
        RING3_LEG,
    ),
    interrupted(
        "kernel::arch::x86_64::idt::general_protection_fault",
        TRAP_WITH_CODE,
        RING3_LEG,
    ),
    interrupted(
        "kernel::arch::x86_64::idt::page_fault",
        TRAP_WITH_CODE,
        &[(
            "kernel::sched::process::fault_kill_current_user",
            "the ring-3 leg: the faulting process is killed and the kernel goes on; never taken for a fault in kernel mode",
        )],
    ),
    interrupted(
        "kernel::arch::x86_64::idt::x87_floating_point",
        TRAP,
        RING3_LEG,
    ),
    interrupted(
        "kernel::arch::x86_64::idt::alignment_check",
        TRAP_WITH_CODE,
        RING3_LEG,
    ),
    interrupted(
        "kernel::arch::x86_64::idt::simd_floating_point",
        TRAP,
        RING3_LEG,
    ),
];

/// One entry's sum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FatalBound {
    pub handler: String,
    pub stack: FatalStack,
    /// What the CPU pushes, alignment included.
    pub hardware: u64,
    /// The entry's assembly, when the handler is reached through a shim.
    pub stub: u64,
    /// The deepest call path from the handler to a root: each function on
    /// it, the root excluded, and its frame.
    pub path: Vec<(String, u64)>,
    /// The path's frames and return addresses.
    pub path_bytes: u64,
    /// Everything the root reaches, to the halt.
    pub reporter: u64,
    /// The entry's exclusions that matched in this kernel: the function on
    /// the way, its callee, the panic path that callee reaches, the reason.
    pub excluded: Vec<(String, String, String, String)>,
    /// One re-entry **on this entry's stack** (relay 1073 item 3): the
    /// worst whole chain of anything that can arrive there while this
    /// entry's report is live. On the interrupted stack that is an entry
    /// that itself arrives on the interrupted stack. On a stack of the
    /// entry's own it is also this entry again, taken as if it stacked
    /// below the live frames. Each chain counts what the CPU pushes for it,
    /// alignment included, once.
    pub tail: u64,
}

impl FatalBound {
    /// `P(E)`: the owner's chain from this entry.
    pub fn total(&self) -> u64 {
        self.hardware + self.stub + self.path_bytes + self.reporter
    }

    /// The live chain and two re-entries on the same stack.
    pub fn composed(&self) -> u64 {
        self.total() + 2 * self.tail
    }
}

/// The gate's result. `failures` empty: every chain is closed and every
/// own-stack row fits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FatalReport {
    pub rows: Vec<FatalBound>,
    /// The worst whole chain of an entry that arrives on the interrupted
    /// stack: what one re-entry costs on any stack, at the least (each
    /// row's own figure is [`FatalBound::tail`]). The nested path and the
    /// minimal tail are each shorter than a whole chain, so taking a whole
    /// chain for both re-entries is only stricter.
    pub reentry: u64,
    pub failures: Vec<String>,
    /// Exclusions of the table that matched nothing in this kernel, as
    /// (handler, callee). The dev and the product kernel inline differently,
    /// so the gate fails on one that matched in **no** kernel it was given.
    pub unused_exclusions: Vec<(String, String)>,
}

/// What [`Graph::fatal_path`] carries down its recursion.
struct FatalWalk<'a> {
    sizes: &'a BTreeMap<u64, u64>,
    roots: &'a [u64],
    reporter: &'a BTreeMap<u64, u64>,
    can_reach: &'a BTreeSet<u64>,
    memo: BTreeMap<u64, Option<(u64, Vec<u64>)>>,
    open: BTreeSet<u64>,
    failures: Vec<String>,
}

impl Graph {
    fn named(&self, name: &str) -> Vec<u64> {
        self.functions
            .iter()
            .filter(|(_, f)| f.name == name)
            .map(|(addr, _)| *addr)
            .collect()
    }

    /// OT-134 F0b (note 22.5): hold every fatal entry's chain. See
    /// [`FatalReport`]. Nothing is pruned.
    pub fn bound_fatal(
        &self,
        sizes: &BTreeMap<u64, u64>,
        entries: &[FatalEntry],
        capacity: u64,
    ) -> FatalReport {
        let mut report = FatalReport::default();
        let roots: Vec<u64> = FATAL_ROOTS
            .iter()
            .flat_map(|name| self.named(name))
            .collect();
        if roots.is_empty() {
            report.failures.push(format!(
                "no reporter root in this kernel ({}): its fatal entries do not use the closed reporter",
                FATAL_ROOTS.join(", ")
            ));
            return report;
        }
        // The halt has the accepted shape.
        let halts = self.named(FATAL_HALT);
        if halts.is_empty() {
            report
                .failures
                .push(format!("no `{FATAL_HALT}` in this kernel"));
        }
        for halt in &halts {
            if !self.functions[halt].ends_in_a_halt_loop() {
                report.failures.push(format!(
                    "{FATAL_HALT} does not end in the accepted halt loop (an unconditional jump back over a `cli` and a `hlt`, with no call and no stack growth inside)"
                ));
            }
        }
        // Each root: closed, to the halt.
        let mut reporter: BTreeMap<u64, u64> = BTreeMap::new();
        for root in &roots {
            let whole = self.whole_chain(*root, sizes, &[]);
            let name = self.name(*root);
            for site in &whole.indirect {
                report
                    .failures
                    .push(format!("{name}: a transfer through a pointer: {site}"));
            }
            for cycle in &whole.cycles {
                report
                    .failures
                    .push(format!("{name}: a cycle through {cycle}"));
            }
            for why in &whole.no_frame {
                report.failures.push(format!("{name}: {why}"));
            }
            // What `whole_chain` does not collect: code the check could not
            // read, and panic paths, in every function the root reaches.
            let mut seen = BTreeSet::from([*root]);
            let mut queue = vec![*root];
            let mut reaches_halt = false;
            while let Some(addr) = queue.pop() {
                let Some(function) = self.functions.get(&addr) else {
                    continue;
                };
                if function.name == FATAL_HALT {
                    reaches_halt = true;
                }
                for what in &function.unread {
                    report.failures.push(format!(
                        "{name}: {} holds code the check cannot read: {what}",
                        function.name
                    ));
                }
                if PANIC_PATHS.iter().any(|p| function.name.contains(p)) {
                    report
                        .failures
                        .push(format!("{name}: reaches a panic path, {}", function.name));
                }
                for callee in &function.callees {
                    if seen.insert(*callee) {
                        queue.push(*callee);
                    }
                }
            }
            if !reaches_halt {
                report
                    .failures
                    .push(format!("{name} does not reach {FATAL_HALT}"));
            }
            reporter.insert(*root, whole.depth);
        }
        // Functions from which a root is reachable.
        let mut callers: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for (addr, function) in &self.functions {
            for callee in &function.callees {
                callers.entry(*callee).or_default().push(*addr);
            }
        }
        // A path to the reporter does not run through another fatal entry
        // or through a function that leaves its stack: the canary's stop
        // is reached from every context switch, by a transfer to the timer
        // stack, and is an entry of its own (its row starts there). Such a
        // function can be where a path starts, never a step on one.
        let barriers: BTreeSet<u64> = entries
            .iter()
            .map(|entry| entry.handler)
            .chain(LEAVES_ITS_STACK.iter().copied())
            .flat_map(|name| self.named(name))
            .collect();
        let mut can_reach: BTreeSet<u64> = roots.iter().copied().collect();
        let mut queue: Vec<u64> = roots.clone();
        while let Some(addr) = queue.pop() {
            for caller in callers.get(&addr).into_iter().flatten() {
                if can_reach.insert(*caller) && !barriers.contains(caller) {
                    queue.push(*caller);
                }
            }
        }
        // Each entry's path to a root.
        let mut held = 0;
        for entry in entries {
            // An exclusion is a named exception with its reason; one
            // without a reason is not accepted (relay 1075 item 1).
            for (name, reason) in entry.excluded {
                if reason.trim().is_empty() {
                    report.failures.push(format!(
                        "{}: the exclusion of {name} gives no reason",
                        entry.handler
                    ));
                }
            }
            for handler in self.named(entry.handler) {
                held += 1;
                if !can_reach.contains(&handler) {
                    report.failures.push(format!(
                        "{} does not reach the closed reporter",
                        entry.handler
                    ));
                    continue;
                }
                // From this handler: every function that can reach a root,
                // the barriers (other entries, stack transfers) left out.
                let on_the_way: BTreeSet<u64> = can_reach
                    .iter()
                    .copied()
                    .filter(|addr| *addr == handler || !barriers.contains(addr))
                    .collect();
                let mut walk = FatalWalk {
                    sizes,
                    roots: &roots,
                    reporter: &reporter,
                    can_reach: &on_the_way,
                    memo: BTreeMap::new(),
                    open: BTreeSet::new(),
                    failures: Vec::new(),
                };
                let found = self.fatal_path(handler, &mut walk);
                report.failures.append(&mut walk.failures);
                // Relay 1073 item 1: every function between the handler and
                // a root is part of the fatal path, whichever of its calls
                // the deepest path takes. None may transfer through a
                // pointer. None may call something that reaches a panic
                // path, unless the table names that callee as one of this
                // entry's non-fatal paths.
                let mut excluded = Vec::new();
                let mut matched: BTreeSet<&str> = BTreeSet::new();
                let mut prefix = vec![handler];
                let mut seen = BTreeSet::from([handler]);
                while let Some(addr) = prefix.pop() {
                    let function = &self.functions[&addr];
                    for site in &function.indirect {
                        report.failures.push(format!(
                            "{}: {} is on the way to the reporter and transfers through a pointer: {site}",
                            entry.handler, function.name
                        ));
                    }
                    for callee in &function.callees {
                        if roots.contains(callee) {
                            continue;
                        }
                        if on_the_way.contains(callee) {
                            if seen.insert(*callee) {
                                prefix.push(*callee);
                            }
                            continue;
                        }
                        let Some(panic) = self.reaches_panic(*callee) else {
                            continue;
                        };
                        let name = self.name(*callee);
                        if name.starts_with(TEST_HOOKS) {
                            excluded.push((
                                function.name.clone(),
                                name,
                                panic,
                                TEST_HOOK_REASON.to_string(),
                            ));
                            continue;
                        }
                        match entry.excluded.iter().find(|(n, _)| *n == name) {
                            Some((n, reason)) => {
                                matched.insert(n);
                                excluded.push((
                                    function.name.clone(),
                                    name,
                                    panic,
                                    reason.to_string(),
                                ));
                            }
                            None => report.failures.push(format!(
                                "{}: {} is on the way to the reporter and calls {name}, which reaches a panic path ({panic}); it is not one of the entry's excluded non-fatal paths",
                                entry.handler, function.name
                            )),
                        }
                    }
                }
                excluded.sort();
                excluded.dedup();
                for (name, _) in entry.excluded {
                    if !matched.contains(name) {
                        report
                            .unused_exclusions
                            .push((entry.handler.to_string(), name.to_string()));
                    }
                }
                let Some((bytes, path)) = found else {
                    continue;
                };
                // The root's own chain is at the end of the path's sum.
                let root = *path.last().unwrap_or(&handler);
                let reporter_bytes = reporter.get(&root).copied().unwrap_or(0);
                let mut stub = 0;
                for caller in callers.get(&handler).into_iter().flatten() {
                    if !self.name(*caller).ends_with("::shim") {
                        continue;
                    }
                    match self.frame(*caller, sizes) {
                        Ok(frame) => stub = stub.max(frame + 8),
                        Err(why) => report.failures.push(format!("{}: {why}", entry.handler)),
                    }
                }
                report.rows.push(FatalBound {
                    handler: entry.handler.to_string(),
                    stack: entry.stack,
                    hardware: entry.hardware,
                    stub,
                    path: path[..path.len().saturating_sub(1)]
                        .iter()
                        .map(|addr| (self.name(*addr), self.frame(*addr, sizes).unwrap_or(0)))
                        .collect(),
                    path_bytes: bytes - reporter_bytes,
                    reporter: reporter_bytes,
                    excluded,
                    tail: 0,
                });
            }
        }
        if held == 0 {
            report
                .failures
                .push("no fatal entry of the table is in this kernel".to_string());
        }
        report.failures.sort();
        report.failures.dedup();
        report.reentry = report
            .rows
            .iter()
            .filter(|row| row.stack == FatalStack::Interrupted)
            .map(FatalBound::total)
            .max()
            .unwrap_or(0);
        // Per entry and per stack. Each own-stack entry of the table has a
        // stack to itself (the double fault's, the NMI's, the timer stack
        // the canary's stop moves to), so what can arrive on it while its
        // report is live is that entry again, or an entry that takes the
        // interrupted stack.
        let interrupted = report.reentry;
        for row in &mut report.rows {
            row.tail = match row.stack {
                FatalStack::Own => interrupted.max(row.total()),
                FatalStack::Interrupted => interrupted,
            };
        }
        for row in &report.rows {
            let composed = row.composed();
            if row.stack == FatalStack::Own && composed > capacity {
                report.failures.push(format!(
                    "{}: {composed} bytes with two re-entries on its stack ({} + 2 x {}) do not fit its {capacity}-byte stack",
                    row.handler,
                    row.total(),
                    row.tail
                ));
            }
        }
        report
    }

    /// The first panic path `addr` is or reaches by direct calls, by name.
    fn reaches_panic(&self, addr: u64) -> Option<String> {
        let mut seen = BTreeSet::from([addr]);
        let mut queue = vec![addr];
        while let Some(at) = queue.pop() {
            let Some(function) = self.functions.get(&at) else {
                continue;
            };
            if PANIC_PATHS.iter().any(|p| function.name.contains(p)) {
                return Some(function.name.clone());
            }
            for callee in &function.callees {
                if seen.insert(*callee) {
                    queue.push(*callee);
                }
            }
        }
        None
    }

    /// The deepest path from `addr` to a root through functions that can
    /// reach one, as (bytes from `addr`'s frame down to the halt, the
    /// path's addresses ending at the root). A cycle among those functions,
    /// unread code on the way, or a frame the check cannot state, is a
    /// failure.
    fn fatal_path(&self, addr: u64, walk: &mut FatalWalk<'_>) -> Option<(u64, Vec<u64>)> {
        if walk.roots.contains(&addr) {
            return Some((walk.reporter.get(&addr).copied().unwrap_or(0), vec![addr]));
        }
        if let Some(known) = walk.memo.get(&addr) {
            return known.clone();
        }
        if !walk.open.insert(addr) {
            walk.failures.push(format!(
                "a cycle on the way to the reporter, through {}",
                self.name(addr)
            ));
            return None;
        }
        let own = match self.frame(addr, walk.sizes) {
            Ok(frame) => frame,
            Err(why) => {
                walk.failures.push(why);
                walk.open.remove(&addr);
                walk.memo.insert(addr, None);
                return None;
            }
        };
        for site in &self.functions[&addr].unread {
            walk.failures.push(format!(
                "{} is on the way to the reporter and holds code the check cannot read: {site}",
                self.name(addr)
            ));
        }
        let mut best: Option<(u64, Vec<u64>)> = None;
        let mut failed = false;
        let callees: Vec<u64> = self.functions[&addr]
            .callees
            .iter()
            .copied()
            .filter(|callee| walk.can_reach.contains(callee))
            .collect();
        for callee in callees {
            match self.fatal_path(callee, walk) {
                Some((below, mut path)) => {
                    let through = own + 8 + below;
                    if best.as_ref().is_none_or(|(most, _)| through > *most) {
                        path.insert(0, addr);
                        best = Some((through, path));
                    }
                }
                None => failed = true,
            }
        }
        walk.open.remove(&addr);
        let result = if failed { None } else { best };
        walk.memo.insert(addr, result.clone());
        result
    }
}

impl FatalReport {
    /// Test hooks this kernel's fatal entries call, as (handler, hook):
    /// what the [`TEST_HOOKS`] prefix excluded. A shipped kernel must have
    /// none: the gate fails on its own two kernels if this is not empty.
    pub fn test_hooks(&self) -> Vec<(String, String)> {
        let mut hooks: Vec<(String, String)> = self
            .rows
            .iter()
            .flat_map(|row| {
                row.excluded
                    .iter()
                    .filter(|(_, callee, _, _)| callee.starts_with(TEST_HOOKS))
                    .map(|(_, callee, _, _)| (row.handler.clone(), callee.clone()))
            })
            .collect();
        hooks.sort();
        hooks.dedup();
        hooks
    }

    /// The failures of a kernel that is **not** a test kernel (the gate's
    /// own dev and product kernels) for calling a test hook from a fatal
    /// entry: one line per hook. Empty for a kernel with none.
    pub fn shipped_kernel_failures(&self) -> Vec<String> {
        self.test_hooks()
            .into_iter()
            .map(|(handler, hook)| {
                format!(
                    "{handler}: calls the test hook {hook}, in a kernel that is not a test kernel"
                )
            })
            .collect()
    }
}

/// Exclusions that matched in none of `reports`: stale entries of the
/// table. The dev and the product kernel inline differently and hold
/// different features, so an exclusion need only match in one of the
/// kernels the gate holds; one that matches in none names nothing.
pub fn stale_exclusions(reports: &[&FatalReport]) -> Vec<(String, String)> {
    let Some((first, rest)) = reports.split_first() else {
        return Vec::new();
    };
    first
        .unused_exclusions
        .iter()
        .filter(|unused| rest.iter().all(|r| r.unused_exclusions.contains(unused)))
        .cloned()
        .collect()
}

/// [`Graph::bound_fatal`] on a built kernel, with the real table and the
/// real stack size.
pub fn bound_fatal_elf(elf: &Path) -> Result<FatalReport, String> {
    let (graph, bytes) = graph_of_elf(elf)?;
    let sizes = parse_stack_sizes(elf_section(&bytes, ".stack_sizes")?)?;
    Ok(graph.bound_fatal(&sizes, FATAL_ENTRIES, FATAL_OWN_STACK_BYTES))
}

// ------------------------------------------------------------------------
// OT-134 P0b: the body-window report (note 18.4, 19.3; PM, 2026-12-26).

/// The converted bodies: what a stub calls between raising `irq_depth` and
/// its tail. The window is the body's call; the tail (the decision, a
/// switch wrapper, an exit, `iretq`) is outside it and approved.
pub const BODY_WINDOW_ENTRIES: &[&str] = &["timer_rust_handler", "reschedule_ipi_body"];

/// What a body window may not reach (note 18.4, 19.3 item 1), by whole
/// name; a generic or a closure of one counts as the name.
pub const BODY_FORBIDDEN: &[&str] = &[
    "kernel::sched::scheduler::switch_context",
    "kernel::sched::scheduler::switch_context_with_release1",
    "kernel::sched::scheduler::switch_context_with_release2",
    "context_switch",
    "context_switch_with_release1",
    "context_switch_with_release2",
    "kernel::sched::scheduler::yield_now",
    "kernel::sched::scheduler::yield_now_recording",
    "kernel::sched::scheduler::block_current_with_token_and_guard",
    "kernel::sched::scheduler::try_block_current_with_token_and_guard",
    "kernel::sched::scheduler::block_current_into_with_guard",
    "kernel::sched::scheduler::exit",
    "kernel::sched::scheduler::rotate",
    "kernel::sched::scheduler::rotate_compute",
    "kernel::arch::x86_64::with_interrupts_enabled",
    "kernel::arch::x86_64::enable_interrupts",
    "kernel::arch::x86_64::enable_interrupts_and_halt",
];

/// Edges a plain walk follows that a body window never takes, each with
/// the invariant that says so and the scenario that shows it (note 18.4:
/// context-sensitive branches, recorded by name; nothing else is exempt).
pub const BODY_EXEMPT_EDGES: &[(&str, &str, &str)] = &[
    // Note 18.4's one log edge: `block_sink::write_fmt`'s non-staging
    // branch (the `SinkWriter`, which can flush). Staging is the
    // `StageOnly` writer, which cannot.
    (
        "kernel::log::block_sink::write_fmt",
        "<kernel::log::block_sink::SinkWriter as core::fmt::Write>::write_fmt",
        "`on_stage_only_cpu()` is true whenever `irq_depth` is non-zero (B-37), so a body's line stages; witness `irq_sink_flush` (note 17.9 item 4)",
    ),
    (
        "kernel::log::block_sink::write_fmt",
        "<&mut kernel::log::block_sink::SinkWriter as core::fmt::Write::write_fmt::SpecWriteFmt>::spec_write_fmt",
        "the same edge, the writer's `write_fmt` inlined: `on_stage_only_cpu()` is true whenever `irq_depth` is non-zero (B-37); witness `irq_sink_flush`",
    ),
    (
        "kernel::log::block_sink::panic_flush",
        "<kernel::log::block_sink::BlockDeviceLogSink>::flush_locked",
        "the panic drain returns first when `in_interrupt()` (OT-134 P0b, CP-132): a panic in a body never drains; witness `irq_tail_panic`",
    ),
    // The same edge where `panic_flush` is inlined into the panic handler
    // (the product kernel).
    (
        "__rustc::rust_begin_unwind",
        "<kernel::log::block_sink::BlockDeviceLogSink>::flush_locked",
        "`panic_flush` inlined: the panic drain returns first when `in_interrupt()` (OT-134 P0b, CP-132); witness `irq_tail_panic`",
    ),
];

/// The recorded pairs (note 19.3 item 2; the PM's list of 2026-12-26): a
/// function holding an `sti` or a `popf` whose flag restore is conditional
/// on a save made in the same activation, by whole-name prefix, with why.
/// Not a list of functions that may enable interrupts.
pub const RECORDED_PAIRS: &[(&str, &str)] = &[
    (
        "core::ptr::drop_in_place::<kernel::sync::irqsafe_mutex::IrqSafeGuard<",
        "IrqSafeMutex::lock records IF and disables; the guard's drop re-enables only if that was set",
    ),
    (
        "<kernel::sync::irqsafe_mutex::IrqSafeGuard<",
        "IrqSafeMutex::lock records IF and disables; the guard's drop re-enables only if that was set",
    ),
    (
        "x86_64::instructions::interrupts::without_interrupts::<",
        "without_interrupts: saves IF, disables, runs the closure, re-enables only if it was set",
    ),
    (
        "kernel::drivers::console::serial::_print",
        "without_interrupts inlined around the port write",
    ),
    (
        "kernel::drivers::console::serial::print_stopped",
        "without_interrupts inlined around the stopped-console print",
    ),
    (
        "kernel::drivers::block::virtio_blk::gate_state",
        "without_interrupts inlined around the gate read",
    ),
    (
        "timer_rust_handler",
        "inlined IrqSafeMutex guards of the tick's expiry scans (futex, wait_any, tick_sleep): taken and dropped in this activation",
    ),
    (
        "reschedule_ipi_body",
        "inlined IrqSafeMutex guard: taken and dropped in this activation",
    ),
];

/// The one out-of-line enable of a dev kernel (`x86_64` crate): its pair is
/// judged at each call, by the caller (PM, 2026-12-26).
const OUT_OF_LINE_ENABLE: &str = "x86_64::instructions::interrupts::enable";

/// How one flag site in a body window is classified (note 19.3 item 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlagSite {
    Forbidden,
    Recorded(&'static str),
    Unrecorded,
}

/// One body's window.
#[derive(Debug, Default)]
pub struct BodyWindow {
    pub entry: String,
    pub reachable: usize,
    /// A forbidden function reached, with the path to it.
    pub forbidden: Vec<(String, Vec<String>)>,
    /// Each function with an `sti` or `popf`, how many, and its class.
    pub flag_sites: Vec<(String, usize, FlagSite)>,
    /// The path to each unrecorded or forbidden flag site, by its name.
    pub flag_paths: Vec<(String, Vec<String>)>,
    /// Indirect transfers met: disclosure (R1 clears them, note 18.4).
    pub indirect: Vec<String>,
    /// Exempt edges that were met.
    pub exempt_met: Vec<String>,
}

impl BodyWindow {
    /// Clear: nothing forbidden, no unrecorded flag site.
    pub fn clear(&self) -> bool {
        self.forbidden.is_empty()
            && !self
                .flag_sites
                .iter()
                .any(|(_, _, class)| matches!(class, FlagSite::Forbidden | FlagSite::Unrecorded))
    }
}

fn names_match(name: &str, wanted: &str) -> bool {
    name == wanted
        || name.strip_prefix(wanted).is_some_and(|rest| {
            rest.starts_with('<') || rest.starts_with("::<") || rest.starts_with("::{closure")
        })
}

fn recorded_pair(name: &str) -> Option<&'static str> {
    RECORDED_PAIRS
        .iter()
        .find(|(prefix, _)| name == *prefix || name.starts_with(prefix))
        .map(|(_, why)| *why)
}

impl Graph {
    /// The body window of the function named `entry` (None if absent).
    pub fn body_window(&self, entry: &str) -> Option<BodyWindow> {
        let start = *self.named(entry).first()?;
        let mut window = BodyWindow {
            entry: entry.to_string(),
            ..BodyWindow::default()
        };
        let mut parent: BTreeMap<u64, u64> = BTreeMap::new();
        let mut seen = BTreeSet::from([start]);
        let mut queue = std::collections::VecDeque::from([start]);
        let path = |to: u64, parent: &BTreeMap<u64, u64>| {
            let mut chain = vec![self.name(to)];
            let mut at = to;
            while let Some(from) = parent.get(&at) {
                chain.push(self.name(*from));
                at = *from;
            }
            chain.reverse();
            chain
        };
        while let Some(addr) = queue.pop_front() {
            let Some(function) = self.functions.get(&addr) else {
                continue;
            };
            if BODY_FORBIDDEN
                .iter()
                .any(|f| names_match(&function.name, f))
            {
                window
                    .forbidden
                    .push((function.name.clone(), path(addr, &parent)));
                continue;
            }
            for site in &function.indirect {
                window.indirect.push(format!("{}: {site}", function.name));
            }
            let sites = function.sti_at.len() + function.popf_at.len();
            if sites > 0 {
                let class = if function.name == OUT_OF_LINE_ENABLE {
                    // Judged at each call: every caller in the window must
                    // be a recorded pair.
                    let callers: Vec<&Function> = seen
                        .iter()
                        .filter_map(|a| self.functions.get(a))
                        .filter(|f| f.callees.contains(&addr))
                        .collect();
                    match callers.iter().find(|f| recorded_pair(&f.name).is_none()) {
                        Some(_) => FlagSite::Unrecorded,
                        None => FlagSite::Recorded(
                            "judged at each call: every caller is a recorded pair",
                        ),
                    }
                } else {
                    recorded_pair(&function.name).map_or(FlagSite::Unrecorded, FlagSite::Recorded)
                };
                if class != FlagSite::Recorded("") && !matches!(class, FlagSite::Recorded(_)) {
                    window
                        .flag_paths
                        .push((function.name.clone(), path(addr, &parent)));
                }
                window
                    .flag_sites
                    .push((function.name.clone(), sites, class));
            }
            for callee in &function.callees {
                let callee_name = self.name(*callee);
                if let Some((_, _, why)) = BODY_EXEMPT_EDGES.iter().find(|(from, to, _)| {
                    names_match(&function.name, from) && names_match(&callee_name, to)
                }) {
                    window
                        .exempt_met
                        .push(format!("{} -> {}: {why}", function.name, callee_name));
                    continue;
                }
                if seen.insert(*callee) {
                    parent.insert(*callee, addr);
                    queue.push_back(*callee);
                }
            }
        }
        // A caller of the out-of-line enable met after it was classified.
        for (name, _, class) in window.flag_sites.iter_mut() {
            if name == OUT_OF_LINE_ENABLE {
                let addr = self.named(OUT_OF_LINE_ENABLE)[0];
                let bad: Vec<String> = seen
                    .iter()
                    .filter_map(|a| self.functions.get(a))
                    .filter(|f| f.callees.contains(&addr) && recorded_pair(&f.name).is_none())
                    .map(|f| f.name.clone())
                    .collect();
                if !bad.is_empty() {
                    *class = FlagSite::Unrecorded;
                    *name = format!("{OUT_OF_LINE_ENABLE} (called by {})", bad.join(", "));
                }
            }
        }
        window.reachable = seen.len();
        window.indirect.sort();
        window.indirect.dedup();
        Some(window)
    }
}

/// The body-window report of a built kernel.
pub fn body_window_elf(elf: &Path) -> Result<Vec<BodyWindow>, String> {
    let (graph, _) = graph_of_elf(elf)?;
    Ok(BODY_WINDOW_ENTRIES
        .iter()
        .filter_map(|entry| graph.body_window(entry))
        .collect())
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
    200b:\tje\t0x2011 <a+0x11>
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

    /// OT-134 F0b's gate, on a kernel by hand: `invalid_opcode` (on the
    /// interrupted stack) and `double_fault` (on its own) reach the
    /// reporter's root through `fatal_kernel_trap`; `invalid_opcode` also
    /// calls a function that panics, which is not on the way to the
    /// reporter.
    const FATAL: &str = "\
0000000000001000 <kernel::arch::x86_64::idt::invalid_opcode>:
    1000:\tcallq\t0x9000 <kernel::arch::x86_64::idt::contain_user_fault>
    1005:\tcallq\t0x2000 <kernel::arch::x86_64::idt::fatal_kernel_trap>
    100a:\tretq

0000000000002000 <kernel::arch::x86_64::idt::fatal_kernel_trap>:
    2000:\tcallq\t0x3000 <neo_fatal::entry::trap>
    2005:\tud2

0000000000003000 <neo_fatal::entry::trap>:
    3000:\tcallq\t0x4000 <neo_fatal::report::report>
    3005:\tud2

0000000000004000 <neo_fatal::report::report>:
    4000:\tcallq\t0x6000 <neo_fatal::uart::put_byte>
    4005:\tcallq\t0x5000 <neo_fatal::halt>
    400a:\tud2

0000000000005000 <neo_fatal::halt>:
    5000:\tcli
    5001:\thlt
    5002:\tjmp\t0x5000 <neo_fatal::halt>

0000000000006000 <neo_fatal::uart::put_byte>:
    6000:\tnop
    6001:\tretq

0000000000008000 <kernel::arch::x86_64::idt::double_fault>:
    8000:\tcallq\t0x2000 <kernel::arch::x86_64::idt::fatal_kernel_trap>
    8005:\tud2

0000000000009000 <kernel::arch::x86_64::idt::contain_user_fault>:
    9000:\tcallq\t0xa000 <core::panicking::panic_fmt>
    9005:\tretq

000000000000a000 <core::panicking::panic_fmt>:
    a000:\tud2
";

    fn fatal_sizes() -> BTreeMap<u64, u64> {
        sizes(&[
            (0x1000, 0x100),
            (0x2000, 0x40),
            (0x3000, 0x80),
            (0x4000, 0x200),
            (0x5000, 0),
            (0x6000, 0x10),
            (0x8000, 0x300),
            (0x9000, 0x20),
            (0xa000, 0x28),
        ])
    }

    fn fatal_gate(text: &str, sizes: &BTreeMap<u64, u64>, capacity: u64) -> FatalReport {
        parse_disassembly(text).bound_fatal(sizes, FATAL_ENTRIES, capacity)
    }

    fn fails_with(report: &FatalReport, needle: &str) -> bool {
        report.failures.iter().any(|f| f.contains(needle))
    }

    #[test]
    fn the_fatal_gate_sums_each_entry_to_the_halt() {
        let report = fatal_gate(FATAL, &fatal_sizes(), FATAL_OWN_STACK_BYTES);
        assert_eq!(report.failures, Vec::<String>::new());
        // The reporter: report (0x200) + its deepest callee's return
        // address and frame (put_byte, 8 + 0x10), under trap (0x80 + 8).
        let reporter = 0x80 + 8 + 0x200 + 8 + 0x10;
        // The path: the handler's frame, its call, the helper's, its call.
        let ud = report
            .rows
            .iter()
            .find(|r| r.handler.ends_with("::invalid_opcode"))
            .unwrap();
        assert_eq!(ud.stack, FatalStack::Interrupted);
        assert_eq!((ud.hardware, ud.stub, ud.reporter), (48, 0, reporter));
        assert_eq!(ud.path_bytes, 0x100 + 8 + 0x40 + 8);
        assert_eq!(
            ud.path,
            vec![
                (
                    "kernel::arch::x86_64::idt::invalid_opcode".to_string(),
                    0x100
                ),
                (
                    "kernel::arch::x86_64::idt::fatal_kernel_trap".to_string(),
                    0x40
                ),
            ]
        );
        let df = report
            .rows
            .iter()
            .find(|r| r.handler.ends_with("::double_fault"))
            .unwrap();
        assert_eq!(df.stack, FatalStack::Own);
        assert_eq!(df.total(), 56 + 0x300 + 8 + 0x40 + 8 + reporter);
        // One re-entry: the worst entry on the interrupted stack.
        assert_eq!(report.reentry, ud.total());
        // The ring-3 leg's panic is not on the way to the reporter, and
        // the table names that callee for this entry: no failure, its frame
        // is in no sum, and the row says which exclusion it used.
        assert_eq!(report.rows.len(), 2);
        assert_eq!(ud.excluded.len(), 1);
        assert_eq!(
            (ud.excluded[0].0.as_str(), ud.excluded[0].1.as_str()),
            (
                "kernel::arch::x86_64::idt::invalid_opcode",
                "kernel::arch::x86_64::idt::contain_user_fault"
            )
        );
        assert_eq!(ud.excluded[0].2, "core::panicking::panic_fmt");
        assert!(df.excluded.is_empty());
        // Per stack: on the interrupted stack a re-entry is the worst
        // interrupted entry; on the double fault's own stack it is the
        // double fault again, which is larger here.
        assert_eq!(ud.tail, ud.total());
        assert_eq!(df.tail, df.total());
        assert_eq!(df.composed(), 3 * df.total());
    }

    /// The canary's stop is reached from every context switch by a stack
    /// transfer. A handler that also reaches the scheduler (the ring-3
    /// kill) must not have that counted as its way to the reporter.
    #[test]
    fn the_fatal_gate_does_not_walk_through_another_entry_or_a_stack_transfer() {
        let text = FATAL.replace(
            "    9000:\tcallq\t0xa000 <core::panicking::panic_fmt>\n",
            "    9000:\tcallq\t0xa000 <core::panicking::panic_fmt>\n    9003:\tcallq\t0xb000 <kernel::sched::stack_canary::overflowed>\n    9004:\tcallq\t0x9000 <kernel::arch::x86_64::idt::contain_user_fault>\n",
        ) + "
000000000000b000 <kernel::sched::stack_canary::overflowed>:
    b000:\tcallq\t0xc000 <kernel::sched::stack_canary::report>
    b005:\tud2

000000000000c000 <kernel::sched::stack_canary::report>:
    c000:\tcallq\t0x3000 <neo_fatal::entry::trap>
    c005:\tud2
";
        let mut sizes = fatal_sizes();
        sizes.insert(0xb000, 0x18);
        sizes.insert(0xc000, 0x400);
        let report = fatal_gate(&text, &sizes, FATAL_OWN_STACK_BYTES);
        assert_eq!(report.failures, Vec::<String>::new());
        // The ring-3 leg recurses and reaches the canary's stop; neither is on
        // `invalid_opcode`'s way to the reporter.
        let ud = report
            .rows
            .iter()
            .find(|r| r.handler.ends_with("::invalid_opcode"))
            .unwrap();
        assert_eq!(ud.path_bytes, 0x100 + 8 + 0x40 + 8);
        // The canary's stop is a row of its own, from its own frame.
        let canary = report
            .rows
            .iter()
            .find(|r| r.handler.ends_with("stack_canary::report"))
            .unwrap();
        assert_eq!((canary.hardware, canary.path_bytes), (0, 0x400 + 8));
        assert_eq!(report.rows.len(), 3);
    }

    #[test]
    fn the_fatal_gate_holds_the_composed_sum_to_the_stack() {
        let all = fatal_gate(FATAL, &fatal_sizes(), FATAL_OWN_STACK_BYTES);
        let df = all
            .rows
            .iter()
            .find(|r| r.handler.ends_with("::double_fault"))
            .unwrap();
        let composed = df.composed();
        assert_eq!(composed, df.total() + 2 * df.tail);
        // Each chain fits a stack of this size by itself; together with two
        // re-entries they need `composed`.
        assert!(df.total() < composed - 1 && all.reentry < composed - 1);
        assert_eq!(
            fatal_gate(FATAL, &fatal_sizes(), composed).failures,
            Vec::<String>::new()
        );
        let over = fatal_gate(FATAL, &fatal_sizes(), composed - 1);
        assert!(fails_with(&over, "do not fit"), "{:?}", over.failures);
        // The entry on the interrupted stack is reported, not held.
        assert_eq!(over.failures.len(), 1);
    }

    #[test]
    fn the_fatal_gate_refuses_a_chain_that_is_not_closed() {
        let sizes = fatal_sizes();
        let gate = |text: &str| fatal_gate(text, &sizes, FATAL_OWN_STACK_BYTES);
        // A transfer through a pointer under the root.
        let pointer = FATAL.replace(
            "    4000:\tcallq\t0x6000 <neo_fatal::uart::put_byte>\n",
            "    4000:\tcallq\t*%rax\n",
        );
        assert!(fails_with(&gate(&pointer), "through a pointer"));
        // A cycle under the root.
        let cycle = FATAL.replace(
            "    6000:\tnop\n",
            "    6000:\tcallq\t0x4000 <neo_fatal::report::report>\n",
        );
        assert!(fails_with(&gate(&cycle), "a cycle through"));
        // A panic path reached from the root.
        let panic = FATAL.replace(
            "    6000:\tnop\n",
            "    6000:\tcallq\t0xa000 <core::panicking::panic_fmt>\n",
        );
        assert!(fails_with(&gate(&panic), "reaches a panic path"));
        // A function under the root with no frame recorded.
        let mut no_frame = sizes.clone();
        no_frame.remove(&0x6000);
        assert!(fails_with(
            &fatal_gate(FATAL, &no_frame, FATAL_OWN_STACK_BYTES),
            NO_ACCOUNT
        ));
        // A leaf with a known frame and an instruction the check cannot
        // read: no pointer, no cycle, no missing frame, and still refused.
        let unread = FATAL.replace("    6000:\tnop\n", "    6000:\tfrobnicate\t%rax\n");
        let report = gate(&unread);
        assert!(fails_with(&report, "holds code the check cannot read"));
        assert!(!fails_with(&report, "through a pointer"));
        assert!(!fails_with(&report, "a cycle"));
        assert!(!fails_with(&report, NO_ACCOUNT));
    }

    #[test]
    fn the_fatal_gate_refuses_a_malformed_halt() {
        let sizes = fatal_sizes();
        let gate = |text: &str| fatal_gate(text, &sizes, FATAL_OWN_STACK_BYTES);
        // A call inside the loop.
        let calls = FATAL
            .replace(
                "    5001:\thlt\n",
                "    5001:\thlt\n    5002:\tcallq\t0x6000 <neo_fatal::uart::put_byte>\n",
            )
            .replace(
                "    5002:\tjmp\t0x5000 <neo_fatal::halt>",
                "    5007:\tjmp\t0x5000 <neo_fatal::halt>",
            );
        assert!(fails_with(&gate(&calls), "accepted halt loop"));
        // No `cli` inside the jump's span.
        let no_cli = FATAL.replace("    5000:\tcli\n", "    5000:\tnop\n");
        assert!(fails_with(&gate(&no_cli), "accepted halt loop"));
        // A jump back to the `hlt`, past the `cli`.
        let past_cli = FATAL.replace(
            "    5002:\tjmp\t0x5000 <neo_fatal::halt>",
            "    5002:\tjmp\t0x5001 <neo_fatal::halt+0x1>",
        );
        assert!(fails_with(&gate(&past_cli), "accepted halt loop"));
        // The reporter not reaching the halt at all.
        let no_halt = FATAL.replace(
            "    4005:\tcallq\t0x5000 <neo_fatal::halt>\n",
            "    4005:\tnop\n",
        );
        assert!(fails_with(
            &gate(&no_halt),
            "does not reach neo_fatal::halt"
        ));
    }

    #[test]
    fn the_fatal_gate_refuses_an_entry_that_misses_the_reporter() {
        let sizes = fatal_sizes();
        let gate = |text: &str| fatal_gate(text, &sizes, FATAL_OWN_STACK_BYTES);
        // F0a's kernel: no reporter at all.
        let via_panic = FATAL
            .replace("neo_fatal::entry::trap", "kernel::panic_path")
            .replace("neo_fatal::halt", "kernel::arch::halt_forever");
        assert!(fails_with(&gate(&via_panic), "no reporter root"));
        // One entry that goes elsewhere.
        let misses = FATAL.replace(
            "    8000:\tcallq\t0x2000 <kernel::arch::x86_64::idt::fatal_kernel_trap>\n",
            "    8000:\tcallq\t0x9000 <kernel::arch::x86_64::idt::contain_user_fault>\n",
        );
        let report = gate(&misses);
        assert!(fails_with(
            &report,
            "kernel::arch::x86_64::idt::double_fault does not reach the closed reporter"
        ));
        // A cycle on the way to the reporter.
        let cycle = FATAL.replace(
            "    2000:\tcallq\t0x3000 <neo_fatal::entry::trap>\n",
            "    2000:\tcallq\t0x3000 <neo_fatal::entry::trap>\n    2005:\tcallq\t0x1000 <kernel::arch::x86_64::idt::invalid_opcode>\n",
        ).replace("    2005:\tud2", "    200a:\tud2");
        assert!(fails_with(
            &gate(&cycle),
            "a cycle on the way to the reporter"
        ));
        // Code the check cannot read on the way.
        let unread = FATAL
            .replace(
                "    2000:\tcallq\t0x3000 <neo_fatal::entry::trap>\n",
                "    2000:\tcallq\t0x3000 <neo_fatal::entry::trap>\n    2005:\tfrobnicate\t%rax\n",
            )
            .replace("    2005:\tud2", "    2006:\tud2");
        assert!(fails_with(
            &gate(&unread),
            "is on the way to the reporter and holds code the check cannot read"
        ));
    }

    /// Relay 1073 item 3: a re-entry is taken per entry and per stack. An
    /// entry on a stack of its own can arrive there again, so its row is
    /// held to its own chain three times over, however small the entries
    /// on the interrupted stack are.
    #[test]
    fn the_fatal_gate_takes_re_entry_per_stack() {
        // The NMI on its own stack with a large frame; `#UD` is small.
        let text = FATAL.replace(
            "0000000000008000 <kernel::arch::x86_64::idt::double_fault>:",
            "0000000000008000 <kernel::arch::x86_64::idt::nmi>:",
        );
        let all = fatal_gate(&text, &fatal_sizes(), FATAL_OWN_STACK_BYTES);
        assert_eq!(all.failures, Vec::<String>::new());
        let nmi = all
            .rows
            .iter()
            .find(|r| r.handler.ends_with("::nmi"))
            .unwrap();
        let ud = all
            .rows
            .iter()
            .find(|r| r.handler.ends_with("::invalid_opcode"))
            .unwrap();
        assert!(nmi.total() > ud.total());
        // The old rule's sum (the live chain and two interrupted entries)
        // is not enough: the same input must fail at that capacity.
        let old_rule = nmi.total() + 2 * ud.total();
        assert!(old_rule < 3 * nmi.total());
        let report = fatal_gate(&text, &fatal_sizes(), old_rule);
        assert!(fails_with(&report, "do not fit"), "{:?}", report.failures);
        // The rule: the live chain and two more of the same.
        assert_eq!(
            fatal_gate(&text, &fatal_sizes(), 3 * nmi.total()).failures,
            Vec::<String>::new()
        );
        assert!(fails_with(
            &fatal_gate(&text, &fatal_sizes(), 3 * nmi.total() - 1),
            "do not fit"
        ));
        // When the interrupted entries are the larger, they are the tail.
        let mut sizes = fatal_sizes();
        sizes.insert(0x8000, 0x10);
        let small = fatal_gate(&text, &sizes, FATAL_OWN_STACK_BYTES);
        let nmi = small
            .rows
            .iter()
            .find(|r| r.handler.ends_with("::nmi"))
            .unwrap();
        assert!(nmi.total() < small.reentry);
        assert_eq!(nmi.composed(), nmi.total() + 2 * small.reentry);
    }

    /// Relay 1073 item 1: every function between a handler and the reporter
    /// is held, not only the deepest path through it.
    #[test]
    fn the_fatal_gate_refuses_a_pointer_or_a_panic_on_the_way_to_the_reporter() {
        let sizes = fatal_sizes();
        let gate = |text: &str| fatal_gate(text, &sizes, FATAL_OWN_STACK_BYTES);
        // A pointer call in the handler, beside its direct call.
        let pointer = FATAL.replace(
            "    1005:\tcallq\t0x2000 <kernel::arch::x86_64::idt::fatal_kernel_trap>\n",
            "    1002:\tcallq\t*%rax\n    1005:\tcallq\t0x2000 <kernel::arch::x86_64::idt::fatal_kernel_trap>\n",
        );
        let report = gate(&pointer);
        assert!(
            fails_with(
                &report,
                "kernel::arch::x86_64::idt::invalid_opcode is on the way to the reporter and transfers through a pointer"
            ),
            "{:?}",
            report.failures
        );
        // The shared helper calls a panic path, then the root.
        let panics = FATAL.replace(
            "    2000:\tcallq\t0x3000 <neo_fatal::entry::trap>\n",
            "    1ffb:\tcallq\t0xa000 <core::panicking::panic_fmt>\n    2000:\tcallq\t0x3000 <neo_fatal::entry::trap>\n",
        );
        let report = gate(&panics);
        assert!(
            fails_with(
                &report,
                "kernel::arch::x86_64::idt::fatal_kernel_trap is on the way to the reporter and calls core::panicking::panic_fmt, which reaches a panic path"
            ),
            "{:?}",
            report.failures
        );
        // Both entries that use the helper fail.
        assert_eq!(report.failures.len(), 2);
        // A callee that only reaches a panic further down, not named for
        // the entry.
        let deeper = FATAL.replace(
            "    1005:\tcallq\t0x2000 <kernel::arch::x86_64::idt::fatal_kernel_trap>\n",
            "    1003:\tcallq\t0xd000 <helper>\n    1005:\tcallq\t0x2000 <kernel::arch::x86_64::idt::fatal_kernel_trap>\n",
        ) + "
000000000000d000 <helper>:
    d000:\tcallq\t0xe000 <deeper>
    d005:\tretq

000000000000e000 <deeper>:
    e000:\tcallq\t0xa000 <core::panicking::panic_fmt>
    e005:\tretq
";
        let report = gate(&deeper);
        assert!(
            fails_with(&report, "calls helper, which reaches a panic path"),
            "{:?}",
            report.failures
        );
        // The same callee excluded for another entry does not excuse this
        // one: `double_fault` has no exclusion for the ring-3 leg.
        let wrong_entry = FATAL.replace(
            "    8000:\tcallq\t0x2000 <kernel::arch::x86_64::idt::fatal_kernel_trap>\n",
            "    7ffb:\tcallq\t0x9000 <kernel::arch::x86_64::idt::contain_user_fault>\n    8000:\tcallq\t0x2000 <kernel::arch::x86_64::idt::fatal_kernel_trap>\n",
        );
        let report = gate(&wrong_entry);
        assert!(
            fails_with(
                &report,
                "kernel::arch::x86_64::idt::double_fault: kernel::arch::x86_64::idt::double_fault is on the way to the reporter and calls kernel::arch::x86_64::idt::contain_user_fault"
            ),
            "{:?}",
            report.failures
        );
        // A test kernel's hook is excluded by its prefix, and listed.
        let hook = FATAL.replace(
            "    8000:\tcallq\t0x2000 <kernel::arch::x86_64::idt::fatal_kernel_trap>\n",
            "    7ffb:\tcallq\t0xd000 <kernel::test_harness::some_trap>\n    8000:\tcallq\t0x2000 <kernel::arch::x86_64::idt::fatal_kernel_trap>\n",
        ) + "
000000000000d000 <kernel::test_harness::some_trap>:
    d000:\tcallq\t0xa000 <core::panicking::panic_fmt>
    d005:\tretq
";
        let report = gate(&hook);
        assert_eq!(report.failures, Vec::<String>::new());
        let df = report
            .rows
            .iter()
            .find(|r| r.handler.ends_with("::double_fault"))
            .unwrap();
        assert_eq!(df.excluded[0].1, "kernel::test_harness::some_trap");
        // The gate fails on a shipped kernel that holds one (PM's
        // condition): the report says which.
        assert_eq!(
            report.test_hooks(),
            vec![(
                "kernel::arch::x86_64::idt::double_fault".to_string(),
                "kernel::test_harness::some_trap".to_string()
            )]
        );
        assert!(gate(FATAL).test_hooks().is_empty());
        // As a test kernel the report has no failure; held as the dev or
        // the product kernel, the same report fails (relay 1075 item 3).
        assert_eq!(
            report.shipped_kernel_failures(),
            vec![
                "kernel::arch::x86_64::idt::double_fault: calls the test hook kernel::test_harness::some_trap, in a kernel that is not a test kernel"
                    .to_string()
            ]
        );
        assert!(gate(FATAL).shipped_kernel_failures().is_empty());
    }

    /// An exclusion must say why: one with an empty reason fails, though
    /// it matches.
    #[test]
    fn the_fatal_gate_refuses_an_exclusion_without_a_reason() {
        let table = |reason: &'static str| -> Vec<FatalEntry> {
            let excluded: &'static [(&'static str, &'static str)] = Box::leak(Box::new([(
                "kernel::arch::x86_64::idt::contain_user_fault",
                reason,
            )]));
            vec![interrupted(
                "kernel::arch::x86_64::idt::invalid_opcode",
                TRAP,
                excluded,
            )]
        };
        let gate = |entries: &[FatalEntry]| {
            parse_disassembly(FATAL).bound_fatal(&fatal_sizes(), entries, FATAL_OWN_STACK_BYTES)
        };
        assert_eq!(
            gate(&table("the ring-3 leg")).failures,
            Vec::<String>::new()
        );
        for empty in ["", "   ", "\t\n"] {
            let report = gate(&table(empty));
            assert!(
                fails_with(
                    &report,
                    "the exclusion of kernel::arch::x86_64::idt::contain_user_fault gives no reason"
                ),
                "{empty:?}: {:?}",
                report.failures
            );
        }
        // The real table has a reason for every exclusion.
        for entry in FATAL_ENTRIES {
            for (name, reason) in entry.excluded {
                assert!(!reason.trim().is_empty(), "{}: {name}", entry.handler);
            }
        }
        assert!(!TEST_HOOK_REASON.trim().is_empty());
    }

    /// An exclusion of the table that matches nothing is stale: it must
    /// match in at least one of the kernels the gate holds.
    #[test]
    fn the_fatal_gate_finds_a_stale_exclusion() {
        let used = fatal_gate(FATAL, &fatal_sizes(), FATAL_OWN_STACK_BYTES);
        let ring3 = (
            "kernel::arch::x86_64::idt::invalid_opcode".to_string(),
            "kernel::arch::x86_64::idt::contain_user_fault".to_string(),
        );
        assert!(!used.unused_exclusions.contains(&ring3));
        // The same kernel without the handler's call to the ring-3 leg.
        let text = FATAL.replace(
            "    1000:\tcallq\t0x9000 <kernel::arch::x86_64::idt::contain_user_fault>\n",
            "    1000:\tnop\n",
        );
        let unused = fatal_gate(&text, &fatal_sizes(), FATAL_OWN_STACK_BYTES);
        assert_eq!(unused.failures, Vec::<String>::new());
        assert_eq!(unused.unused_exclusions, vec![ring3.clone()]);
        // Matched in one kernel of the pair: not stale. In neither: stale.
        assert_eq!(stale_exclusions(&[&used, &unused]), Vec::new());
        assert_eq!(stale_exclusions(&[&unused, &used]), Vec::new());
        assert_eq!(stale_exclusions(&[&unused, &unused]), vec![ring3]);
        assert_eq!(stale_exclusions(&[]), Vec::new());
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
        // Recursion as it occurs: behind a branch.
        let text = SMALL.replace(
            "    4000:\tretq",
            "    4000:\tje\t0x4007 <leaf+0x7>\n    4002:\tcallq\t0x2000 <a>\n    4007:\tretq",
        );
        let why = parse_disassembly(&text)
            .bound(0x1000, &small_sizes())
            .unwrap_err()
            .reasons;
        assert!(
            why.iter().any(|w| w.starts_with("recursion through ")),
            "{why:?}"
        );
        // Recursion on every path never returns at all, and is refused as
        // that.
        let text = SMALL.replace(
            "    4000:\tretq",
            "    4000:\tcallq\t0x2000 <a>\n    4005:\tretq",
        );
        let why = parse_disassembly(&text)
            .bound(0x1000, &small_sizes())
            .unwrap_err()
            .reasons;
        assert!(
            why.iter()
                .any(|w| w.ends_with("never returns and is not a known panic path")),
            "{why:?}"
        );
    }

    #[test]
    fn an_indirect_call_is_refused() {
        let text = SMALL.replace("callq\t0x4000 <leaf>", "callq\t*0x18(%rax)");
        let why = parse_disassembly(&text)
            .bound(0x1000, &small_sizes())
            .unwrap_err()
            .reasons;
        assert!(
            why.iter()
                .any(|w| w == "indirect transfer in a: callq *0x18(%rax)"),
            "{why:?}"
        );
    }

    #[test]
    fn an_indirect_jump_that_is_not_a_table_is_refused() {
        let text = SMALL.replace("    3000:\tmovslq\t(%rcx,%rax,4), %rax\n", "");
        let why = parse_disassembly(&text)
            .bound(0x1000, &small_sizes())
            .unwrap_err()
            .reasons;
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
            .unwrap_err()
            .reasons;
        assert!(
            why.iter()
                .any(|w| w.starts_with("the stack pointer is set at run time in a")),
            "{why:?}"
        );
    }

    /// The stack canary's failure path: interrupts off, the timer stack
    /// loaded, the report called, nothing after.
    fn leaves(name: &str) -> String {
        format!(
            "\
0000000000001000 <caller>:
    1000:\tcallq\t0x2000 <{name}>
    1005:\tretq

0000000000002000 <{name}>:
    2000:\tpushq\t%rax
    2001:\tcli
    2002:\tmovq\t%rax, %rsp
    2005:\tcallq\t0x3000 <core::panicking::panic_fmt>
    200a:\tud2

0000000000003000 <core::panicking::panic_fmt>:
    3000:\tud2
"
        )
    }

    #[test]
    fn the_one_reviewed_way_to_leave_a_stack_is_held_to_its_shape() {
        const OVERFLOWED: &str = "kernel::sched::stack_canary::overflowed";
        let sizes = sizes(&[(0x1000, 8), (0x2000, 8), (0x3000, 8)]);
        let problems = |text: &str| {
            let graph = parse_disassembly(text);
            graph.stack_pointer_problems(0x2000, &sizes)
        };
        // The shape, under its own name: no problem, and the caller has a
        // bound.
        assert_eq!(problems(&leaves(OVERFLOWED)), Vec::<String>::new());
        assert!(
            parse_disassembly(&leaves(OVERFLOWED))
                .bound(0x1000, &sizes)
                .is_ok()
        );
        let refused = |text: &str| {
            let found = problems(text);
            assert!(
                found
                    .iter()
                    .any(|p| p.starts_with("the stack pointer is set at run time in")),
                "{found:?}"
            );
        };
        // The same shape under any other name.
        refused(&leaves("kernel::sched::stack_canary::overflowed_v2"));
        refused(&leaves("some::other::function"));
        // Interrupts not turned off first.
        refused(&leaves(OVERFLOWED).replace("    2001:\tcli\n", "    2001:\tnop\n"));
        // Something between the `cli` and the move.
        refused(&leaves(OVERFLOWED).replace(
            "    2002:\tmovq\t%rax, %rsp\n",
            "    2002:\tnop\n    2002:\tmovq\t%rax, %rsp\n",
        ));
        // It returns.
        refused(&leaves(OVERFLOWED).replace("    200a:\tud2\n", "    200a:\tretq\n"));
        // A second move of the stack pointer.
        refused(&leaves(OVERFLOWED).replace(
            "    2005:\tcallq",
            "    2004:\tmovq\t%rcx, %rsp\n    2005:\tcallq",
        ));
        // The call after the move is indirect.
        refused(&leaves(OVERFLOWED).replace(
            "    2005:\tcallq\t0x3000 <core::panicking::panic_fmt>\n",
            "    2005:\tcallq\t*%rdx\n",
        ));
        // Code after the call.
        refused(&leaves(OVERFLOWED).replace(
            "    200a:\tud2\n",
            "    200a:\tpushq\t%rax\n    200b:\tud2\n",
        ));
        // A branch round the call (relay 1053's shape): it then runs off
        // its end, so it is not a function that ends here.
        refused(&leaves(OVERFLOWED).replace(
            "    2005:\tcallq\t0x3000 <core::panicking::panic_fmt>\n    200a:\tud2\n",
            "    2004:\tje\t0x200a <f+0xa>\n    2005:\tcallq\t0x3000 \
             <core::panicking::panic_fmt>\n    200a:\tnop\n",
        ));
    }

    /// Relay 1053, F1, the reviewer's input: a wrapper whose last
    /// instruction is a call to a real halt loop, with a branch that skips
    /// the call, lands on padding and runs into the next symbol's `ret`.
    #[test]
    fn reviewer_1053_f1_a_branch_past_the_halting_call_is_not_a_halt() {
        let stop = "kernel::arch::x86_64::cpu_stop::stop_ipi";
        let body = format!(
            "
0000000000019000 <{stop}>:
   19000:\ttestl\t%eax, %eax
   19002:\tje\t0x19009 <{stop}+0x9>
   19004:\tcallq\t0x1a000 <park>
   19009:\tnop

000000000001900a <fallthrough_return>:
   1900a:\tretq

000000000001a000 <park>:
   1a000:\tcli
   1a001:\thlt
   1a002:\tjmp\t0x1a000 <park>
"
        );
        let graph = parse_disassembly(&body);
        assert!(graph.halts_for_good(0x1a000));
        assert!(!graph.halts_for_good(0x19000));
        assert!(!graph.functions[&0x19000].never_returns);
        assert_eq!(graph.functions[&0x19000].falls_into, Some(0x1900a));
        // The whole report: installed through its shim.
        let text = installing(&[(0x18000, SHIM)])
            + &format!(
                "\n0000000000018000 <{SHIM}>:\n   18000:\tcallq\t0x19000 <{stop}>\n   18005:\tiretq\n"
            )
            + &body;
        let mut sizes = whole_sizes();
        for (addr, frame) in [(0x18000, 8), (0x19000, 0), (0x1900a, 0), (0x1a000, 0)] {
            sizes.insert(addr, frame);
        }
        let report = check(&text, &sizes, &none());
        assert!(
            failed_with(
                &report,
                &format!("{stop} is installed as an arrival that halts, and it is not proven")
            ),
            "{:#?}",
            report.failures
        );
    }

    /// Relay 1053, F2, the reviewer's input: a wrapper that calls a panic
    /// entry on one path and, on the other, runs off its end into a
    /// function with a 256-byte frame that returns. It is not a panic
    /// path, and the 256 bytes are in the entry's bound.
    #[test]
    fn reviewer_1053_f2_a_wrapper_that_can_skip_its_panic_is_followed() {
        let text = whole().replace(
            "   13000:\tretq",
            "   13000:\tcallq\t0x18000 <wrapper>\n   13005:\tretq",
        ) + "
0000000000018000 <wrapper>:
   18000:\ttestl\t%eax, %eax
   18002:\tje\t0x18009 <wrapper+0x9>
   18004:\tcallq\t0x19000 <core::panicking::panic_fmt>
   18009:\tnop

000000000001800a <fallthrough_return>:
   1800a:\tsubq\t$0x100, %rsp
   18011:\taddq\t$0x100, %rsp
   18018:\tretq

0000000000019000 <core::panicking::panic_fmt>:
   19000:\tud2
";
        let mut sizes = whole_sizes();
        for (addr, frame) in [(0x18000, 0), (0x1800a, 256), (0x19000, 0)] {
            sizes.insert(addr, frame);
        }
        let graph = parse_disassembly(&text);
        assert!(!graph.is_panic_path(0x18000, &mut BTreeSet::new()));
        let bound = graph.bound(0x13000, &sizes).unwrap();
        // The closure's 8, the return address, the wrapper's 0, the edge
        // into the next symbol (counted as a call's 8), its 256.
        assert_eq!(bound.depth, 8 + 8 + 8 + 256);
        assert_eq!(bound.reachable, 4);
        let report = check(&text, &sizes, &none());
        assert!(
            report
                .lines
                .iter()
                .any(|l| l.contains("call chain 280 bytes over 3 frames")),
            "{:#?}",
            report.lines
        );
        // The same wrapper with no way round its panic is a panic path.
        let always = text.replace("   18002:\tje\t0x18009 <wrapper+0x9>\n", "");
        assert!(parse_disassembly(&always).is_panic_path(0x18000, &mut BTreeSet::new()));
    }

    /// The property itself, one clause at a time: how control can leave a
    /// function, and when it is proven never to.
    #[test]
    fn never_returns_is_proven_over_every_path() {
        let exits = |body: &str| {
            let text = format!(
                "0000000000001000 <f>:\n{body}\n0000000000002000 <next>:\n    2000:\tretq\n\n\
                 0000000000003000 <stops>:\n    3000:\tud2\n"
            );
            let graph = parse_disassembly(&text);
            let f = &graph.functions[&0x1000];
            (f.never_returns, f.falls_into, f.ends_here())
        };
        // Ends in a return: returns.
        assert_eq!(exits("    1000:\tretq\n"), (false, None, false));
        // Ends in `ud2`: never returns, ends here.
        assert_eq!(exits("    1000:\tud2\n"), (true, None, true));
        // Ends in a jump to itself: never returns.
        assert_eq!(exits("    1000:\tjmp\t0x1000 <f>\n"), (true, None, true));
        // Ends in a call to a function proven never to return.
        assert_eq!(
            exits("    1000:\tcallq\t0x3000 <stops>\n    1005:\tint3\n"),
            (true, None, true)
        );
        // Ends in a call to a function that returns: runs off its end,
        // into the next symbol, which returns.
        assert_eq!(
            exits("    1000:\tcallq\t0x2000 <next>\n    1005:\tint3\n"),
            (false, Some(0x2000), false)
        );
        // An ordinary instruction last: the same.
        assert_eq!(exits("    1000:\tnop\n"), (false, Some(0x2000), false));
        // `hlt` is not an end: an interrupt comes back to what follows.
        assert_eq!(
            exits("    1000:\tcli\n    1001:\thlt\n"),
            (false, Some(0x2000), false)
        );
        // A branch that lands on padding past the last real instruction.
        assert_eq!(
            exits(
                "    1000:\tje\t0x1007 <f+0x7>\n    1002:\tcallq\t0x3000 <stops>\n    1007:\tint3\n"
            ),
            (false, Some(0x2000), false)
        );
        // A return on one path only is still a return.
        assert_eq!(
            exits("    1000:\tje\t0x1004 <f+0x4>\n    1002:\tud2\n    1004:\tretq\n"),
            (false, None, false)
        );
        // A return that no path reaches does not count.
        assert_eq!(
            exits("    1000:\tud2\n    1002:\tretq\n"),
            (true, None, true)
        );
        // A jump out to a function that returns: returns.
        assert_eq!(
            exits("    1000:\tjmp\t0x2000 <next>\n"),
            (false, None, false)
        );
        // A jump out to a function proven never to return: never returns,
        // but it does not end here: it is followed there.
        assert_eq!(
            exits("    1000:\tjmp\t0x3000 <stops>\n"),
            (true, None, false)
        );
        // An indirect jump that is not a table: unknown, so not proven.
        assert_eq!(exits("    1000:\tjmpq\t*%rax\n"), (false, None, false));
        // An indirect call is taken to return.
        assert_eq!(
            exits("    1000:\tcallq\t*%rax\n    1002:\tint3\n"),
            (false, Some(0x2000), false)
        );
    }

    /// Running off the end is an edge like a jump: the next symbol's depth
    /// is in the bound. With nothing after the function, it is refused.
    #[test]
    fn running_off_the_end_is_followed_or_refused() {
        let text = "\
0000000000001000 <first>:
    1000:\tpushq\t%rax

0000000000002000 <second>:
    2000:\tsubq\t$0x100, %rsp
    2007:\tretq
";
        let sizes = sizes(&[(0x1000, 8), (0x2000, 256)]);
        let bound = parse_disassembly(text).bound(0x1000, &sizes).unwrap();
        assert_eq!(bound.depth, 8 + 8 + 256);
        let alone = "0000000000001000 <first>:\n    1000:\tpushq\t%rax\n";
        let why = parse_disassembly(alone).bound(0x1000, &sizes).unwrap_err();
        assert_eq!(
            why.broken,
            ["first can run past its last instruction and no function follows it"]
        );
    }

    /// Two functions that only ever call each other never return, and are
    /// proven so together: the panic handler's own overflow checks call
    /// the panic entry again.
    #[test]
    fn a_cycle_with_no_way_out_never_returns() {
        let text = "\
0000000000001000 <handler>:
    1000:\tje\t0x1007 <handler+0x7>
    1002:\tcallq\t0x2000 <core::panicking::panic_fmt>
    1007:\tjmp\t0x1007 <handler+0x7>

0000000000002000 <core::panicking::panic_fmt>:
    2000:\tcallq\t0x1000 <handler>
    2005:\tint3
";
        let graph = parse_disassembly(text);
        assert!(graph.functions[&0x1000].never_returns);
        assert!(graph.functions[&0x2000].never_returns);
        // One way out anywhere in the cycle, and neither is proven.
        let out = text.replace("    1007:\tjmp\t0x1007 <handler+0x7>", "    1007:\tretq");
        let graph = parse_disassembly(&out);
        assert!(!graph.functions[&0x1000].never_returns);
        assert!(!graph.functions[&0x2000].never_returns);
    }

    /// The stop IPI's shape: a handler that sends its EOI and calls a
    /// function that stores a byte and loops on `cli; hlt`.
    const HALT: &str = "\
0000000000001000 <stop>:
    1000:\tsubq\t$0x100, %rsp
    1007:\tcallq\t0x2000 <eoi>
    100c:\tcallq\t0x3000 <park>
    1011:\tint3
    1012:\tint3

0000000000002000 <eoi>:
    2000:\tretq

0000000000003000 <park>:
    3000:\tpushq\t%rax
    3001:\tcallq\t0x2000 <eoi>
    3006:\tcli
    3007:\thlt
    3008:\tjmp\t0x3006 <park+0x6>
    300a:\tint3
";

    fn halt_sizes() -> BTreeMap<u64, u64> {
        sizes(&[(0x1000, 256), (0x2000, 40), (0x3000, 8)])
    }

    #[test]
    fn a_halt_of_the_accepted_shape_has_a_depth() {
        let bound = parse_disassembly(HALT)
            .bound(0x1000, &halt_sizes())
            .unwrap();
        // stop's frame, the return address into park, park's frame, the
        // return address into eoi, eoi's frame.
        assert_eq!(bound.depth, 256 + 8 + 8 + 8 + 40);
    }

    /// A function that never returns and is not of that shape is still
    /// refused, each way the shape can be missed.
    #[test]
    fn a_function_that_never_returns_any_other_way_is_still_refused() {
        let refused = |text: &str| {
            let why = parse_disassembly(text)
                .bound(0x1000, &halt_sizes())
                .unwrap_err()
                .reasons;
            assert!(
                why.iter()
                    .any(|w| w.ends_with("never returns and is not a known panic path")),
                "{why:?}"
            );
        };
        // A loop with no `hlt`.
        refused(&HALT.replace("    3007:\thlt\n", "    3007:\tpause\n"));
        // A `hlt` loop that leaves interrupts on.
        refused(&HALT.replace("    3006:\tcli\n", "    3006:\tnop\n"));
        // A call inside the loop.
        refused(&HALT.replace(
            "    3007:\thlt\n",
            "    3007:\thlt\n    3007:\tcallq\t0x2000 <eoi>\n",
        ));
        // The stack grows inside the loop.
        refused(&HALT.replace(
            "    3007:\thlt\n",
            "    3007:\thlt\n    3007:\tpushq\t%rax\n",
        ));
        // The loop is not where the function ends: code follows it.
        refused(&HALT.replace(
            "    300a:\tint3\n",
            "    300a:\tcallq\t0x2000 <eoi>\n    300f:\tud2\n",
        ));
        // The halting call is not the caller's last instruction.
        refused(&HALT.replace(
            "    1011:\tint3\n",
            "    1011:\tcallq\t0x2000 <eoi>\n    1016:\tud2\n",
        ));
        // Two levels down: only the function itself, or its last call.
        refused(
            &(HALT.replace("0x3000 <park>", "0x4000 <middle>")
                + "\n0000000000004000 <middle>:\n    4000:\tcallq\t0x3000 <park>\n    4005:\tint3\n"),
        );
    }

    /// Relay 1048, the reviewer's input: the loop is closed by a
    /// **conditional** branch. After an NMI wakes the `hlt`, `xor` sets the
    /// zero flag, `jne` is not taken, and execution falls through into the
    /// next symbol and returns. Not a halt.
    #[test]
    fn reviewer_1048_a_halt_loop_closed_by_a_conditional_branch_is_refused() {
        let text = "\
0000000000001000 <false_halt>:
    1000:\tcli
    1001:\thlt
    1002:\txorl\t%eax, %eax
    1004:\tjne\t0x1000 <false_halt>

0000000000001006 <fallthrough_return>:
    1006:\tretq
";
        let graph = parse_disassembly(text);
        assert!(!graph.halts_for_good(0x1000));
        // It is not a function that never returns at all: control runs off
        // its end into the next symbol, and the bound follows it there.
        assert!(!graph.functions[&0x1000].never_returns);
        assert_eq!(graph.functions[&0x1000].falls_into, Some(0x1006));
        let bound = graph
            .bound(0x1000, &sizes(&[(0x1000, 0), (0x1006, 0)]))
            .unwrap();
        assert_eq!(bound.reachable, 2);
        // The same body closed by `jmp` is the accepted shape.
        let halts = text.replace("jne\t0x1000", "jmp\t0x1000");
        assert!(parse_disassembly(&halts).halts_for_good(0x1000));
        // A branch that lands past the closing jump: something can be
        // reached after the loop.
        let past = "\
0000000000001000 <skips>:
    1000:\tje\t0x1007 <skips+0x7>
    1002:\tcli
    1003:\thlt
    1004:\tjmp\t0x1002 <skips+0x2>
    1006:\tnop
    1007:\tnop
";
        assert!(!parse_disassembly(past).halts_for_good(0x1000));
    }

    /// The same, in the whole report: installed as the stop IPI's handler
    /// under its real name. The check fails: a handler listed as halting
    /// can return.
    #[test]
    fn reviewer_1048_a_false_halt_as_the_stop_ipi_fails() {
        let stop = "kernel::arch::x86_64::cpu_stop::stop_ipi";
        let text = installing(&[(0x18000, SHIM)])
            + &format!(
                "
0000000000018000 <{SHIM}>:
   18000:\tcallq\t0x19000 <{stop}>
   18005:\tiretq

0000000000019000 <{stop}>:
   19000:\tcli
   19001:\thlt
   19002:\txorl\t%eax, %eax
   19004:\tjne\t0x19000 <{stop}>

0000000000019006 <fallthrough_return>:
   19006:\tretq
"
            );
        let mut sizes = whole_sizes();
        sizes.insert(0x18000, 8);
        sizes.insert(0x19000, 0);
        sizes.insert(0x19006, 0);
        let report = check(&text, &sizes, &none());
        // Not a halt, and not passed off as a bounded stop either: the
        // handler the list says halts can return.
        assert!(
            failed_with(
                &report,
                &format!("{stop} is installed as an arrival that halts, and it is not proven")
            ),
            "{:#?}",
            report.failures
        );
    }

    /// A `hlt` loop reached through an indirect call is refused: the call
    /// is not followed, so nothing says a halt is what it reaches.
    #[test]
    fn a_halt_loop_reached_through_an_indirect_call_is_refused() {
        let text = HALT.replace(
            "    100c:\tcallq\t0x3000 <park>\n",
            "    100c:\tcallq\t*%rax\n",
        );
        let why = parse_disassembly(&text)
            .bound(0x1000, &halt_sizes())
            .unwrap_err()
            .reasons;
        assert!(
            why.iter()
                .any(|w| w == "indirect transfer in stop: callq *%rax"),
            "{why:?}"
        );
        // (The caller is no longer "a function that never returns": after
        // an indirect call it runs on into whatever follows it. The
        // indirect call is the refusal.)
        // And an indirect call inside the halting function itself.
        let text = HALT.replace(
            "    3001:\tcallq\t0x2000 <eoi>\n",
            "    3001:\tcallq\t*%rax\n",
        );
        let why = parse_disassembly(&text)
            .bound(0x1000, &halt_sizes())
            .unwrap_err()
            .reasons;
        assert!(
            why.iter()
                .any(|w| w.ends_with("never returns and is not a known panic path")),
            "{why:?}"
        );
    }

    /// OT-134 P0b (B-42): the refusal's kill, by hand. `refuse` never
    /// returns: one branch panics, the other calls `sched::exit`, which
    /// ends the thread. An exit has a depth: its frames and its callees'.
    const EXIT: &str = "\
0000000000001000 <entry>:
    1000:\tsubq\t$0x10, %rsp
    1004:\tcallq\t0x2000 <refuse>
    1009:\tretq

0000000000002000 <refuse>:
    2000:\tsubq\t$0x20, %rsp
    2004:\tje\t0x2010 <refuse+0x10>
    2006:\tcallq\t0x5000 <core::panicking::panic_fmt>
    200b:\tud2
    2010:\tcallq\t0x4000 <kernel::sched::scheduler::exit>
    2015:\tud2

0000000000004000 <kernel::sched::scheduler::exit>:
    4000:\tsubq\t$0x40, %rsp
    4004:\tcallq\t0x6000 <deep>
    4009:\tcallq\t0x5000 <core::panicking::panic_fmt>
    400e:\tud2

0000000000005000 <core::panicking::panic_fmt>:
    5000:\tud2

0000000000006000 <deep>:
    6000:\tretq
";

    fn exit_sizes() -> BTreeMap<u64, u64> {
        sizes(&[
            (0x1000, 0x10),
            (0x2000, 0x20),
            (0x4000, 0x40),
            (0x5000, 0),
            (0x6000, 0),
        ])
    }

    #[test]
    fn an_exit_has_a_depth() {
        let bound = parse_disassembly(EXIT)
            .bound(0x1000, &exit_sizes())
            .expect("an exit is bounded");
        // entry 16 + 8 + refuse 32 + 8 + exit 64 + 8 + deep 0.
        assert_eq!(bound.depth, 136);
    }

    /// Control: the same chain ending in a function that is not on the
    /// list is refused, as before.
    #[test]
    fn a_function_that_never_returns_is_not_an_exit_by_shape() {
        let text = EXIT.replace("kernel::sched::scheduler::exit", "spin_forever");
        let why = parse_disassembly(&text)
            .bound(0x1000, &exit_sizes())
            .unwrap_err()
            .reasons;
        assert!(
            why.iter()
                .any(|w| w.ends_with("never returns and is not a known panic path")),
            "{why:?}"
        );
    }

    /// Control: a second way to never return, beside the exit, is refused.
    #[test]
    fn an_exit_beside_another_divergence_is_refused() {
        let text = EXIT.replace(
            "    2006:\tcallq\t0x5000 <core::panicking::panic_fmt>",
            "    2006:\tcallq\t0x7000 <spin_forever>",
        ) + "
0000000000007000 <spin_forever>:
    7000:\tjmp\t0x7000 <spin_forever>
";
        let mut sizes = exit_sizes();
        sizes.insert(0x7000, 0);
        let why = parse_disassembly(&text)
            .bound(0x1000, &sizes)
            .unwrap_err()
            .reasons;
        assert!(
            why.iter()
                .any(|w| w.ends_with("never returns and is not a known panic path")),
            "{why:?}"
        );
    }

    /// OT-134 P0b (note 18.4, 19.3): a body window, by hand. The body
    /// reaches a yield (forbidden), a function with an unrecorded `sti`, a
    /// recorded pair, and the log's exempt edge, behind which a yield is
    /// not reported.
    const BODY: &str = "\
0000000000001000 <timer_rust_handler>:
    1000:\tcallq\t0x2000 <a>
    1005:\tcallq\t0x3000 <b>
    100a:\tcallq\t0x4000 <x86_64::instructions::interrupts::without_interrupts::<c>>
    100f:\tcallq\t0x5000 <kernel::log::block_sink::write_fmt>
    1014:\tretq

0000000000002000 <a>:
    2000:\tcallq\t0x6000 <kernel::sched::scheduler::yield_now>
    2005:\tretq

0000000000003000 <b>:
    3000:\tsti
    3001:\tretq

0000000000004000 <x86_64::instructions::interrupts::without_interrupts::<c>>:
    4000:\tpushfq
    4001:\tpopfq
    4002:\tsti
    4003:\tretq

0000000000005000 <kernel::log::block_sink::write_fmt>:
    5000:\tcallq\t0x7000 <<kernel::log::block_sink::SinkWriter as core::fmt::Write>::write_fmt>
    5005:\tretq

0000000000006000 <kernel::sched::scheduler::yield_now>:
    6000:\tretq

0000000000007000 <<kernel::log::block_sink::SinkWriter as core::fmt::Write>::write_fmt>:
    7000:\tcallq\t0x6000 <kernel::sched::scheduler::yield_now>
    7005:\tretq
";

    #[test]
    fn a_body_window_names_what_it_reaches() {
        let window = parse_disassembly(BODY)
            .body_window("timer_rust_handler")
            .expect("the body is there");
        assert!(!window.clear());
        // The yield through `a` only: the one behind the exempt edge is not
        // followed.
        assert_eq!(window.forbidden.len(), 1, "{:?}", window.forbidden);
        assert_eq!(
            window.forbidden[0].1,
            [
                "timer_rust_handler",
                "a",
                "kernel::sched::scheduler::yield_now"
            ]
        );
        assert_eq!(window.exempt_met.len(), 1);
        let class = |name: &str| {
            window
                .flag_sites
                .iter()
                .find(|(n, _, _)| n == name)
                .map(|(_, count, class)| (*count, class.clone()))
        };
        assert_eq!(class("b"), Some((1, FlagSite::Unrecorded)));
        assert!(matches!(
            class("x86_64::instructions::interrupts::without_interrupts::<c>"),
            Some((2, FlagSite::Recorded(_)))
        ));
    }

    /// Control: with the forbidden call and the bare `sti` gone, it is
    /// clear.
    #[test]
    fn a_body_window_without_them_is_clear() {
        let text = BODY
            .replace(
                "    2000:\tcallq\t0x6000 <kernel::sched::scheduler::yield_now>\n",
                "",
            )
            .replace("    3000:\tsti\n", "");
        let window = parse_disassembly(&text)
            .body_window("timer_rust_handler")
            .expect("the body is there");
        assert!(window.clear(), "{window:?}");
    }

    #[test]
    fn a_diverging_function_must_be_a_known_panic_path() {
        let text = SMALL.replace("core::panicking::panic_fmt", "spin_forever");
        let why = parse_disassembly(&text)
            .bound(0x1000, &small_sizes())
            .unwrap_err()
            .reasons;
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
            .unwrap_err()
            .reasons;
        assert_eq!(why, ["a call to 0x9000, which is not a function"]);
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

    // ---- Relay 1026: the reviewer's inputs, and the whole check ----

    const CLOSURE_0: &str = "kernel::mm::inference_stack::call_on_stack::trampoline::<kernel::signed_install::check_under::{closure#0}>";
    const CLOSURE_1: &str = "kernel::mm::inference_stack::call_on_stack::trampoline::<kernel::signed_install::check_under::{closure#1}>";
    const INVENTORY: &str = "signed_manifest_core::fresh::check_inventory";

    /// A whole kernel by hand, small enough to add up: a syscall entry
    /// above the hashing, the two signature-check entries, the stack
    /// switch, and a timer entry with its handler.
    fn whole() -> String {
        format!(
            "\
0000000000010000 <syscall_entry>:
   10000:\tmovq\t%gs:0x0, %rsp
   10009:\tpushq\t%rcx
   1000a:\tandq\t$-0x40, %rsp
   1000e:\tsubq\t0x7fff2(%rip), %rsp # 0x90000 <FPU_SAVE_AREA_SIZE>
   10015:\tcallq\t0x11000 <syscall_dispatch>
   1001a:\tmovq\t%rbx, %rsp
   1001d:\tsysretq

0000000000011000 <syscall_dispatch>:
   11000:\tcallq\t0x12000 <{INVENTORY}>
   11005:\tretq

0000000000012000 <{INVENTORY}>:
   12000:\tretq

0000000000013000 <{CLOSURE_0}>:
   13000:\tretq

0000000000014000 <{CLOSURE_1}>:
   14000:\tretq

0000000000015000 <timer_isr_entry>:
   15000:\tmovq\t%r10, %rsp
   15003:\tpushq\t%rax
   15004:\tandq\t$-0x40, %rsp
   15008:\tsubq\t0x7aff8(%rip), %rsp # 0x90000 <FPU_SAVE_AREA_SIZE>
   1500f:\tcallq\t0x16000 <timer_rust_handler>
   15014:\tiretq

0000000000016000 <timer_rust_handler>:
   16000:\tretq

0000000000017000 <kernel::mm::inference_stack::call_on_stack::<()>>:
   17000:\tmovq\t%rsp, %rax
   17003:\tmovq\t%rsi, %rsp
   17006:\tpushq\t%rax
   17007:\tsubq\t$0x8, %rsp
   1700b:\tcallq\t*%rdx
   1700d:\tretq

000000000001f000 <<{IDT_BUILDER} as core::ops::function::FnOnce<()>>::call_once>:
   1f000:\tleaq\t-0xa007(%rip), %rax # 0x15000 <timer_isr_entry>
   1f007:\tretq
"
        )
    }

    fn whole_sizes() -> BTreeMap<u64, u64> {
        sizes(&[
            (0x11000, 168),
            (0x12000, 136),
            (0x13000, 8),
            (0x14000, 8),
            (0x16000, 200),
            (0x17000, 32),
        ])
    }

    /// The gap check's failure, with the kernel's own guard width.
    fn stepped_over(frame: u64) -> String {
        format!(
            "a frame of {frame} bytes could step over the {}-byte unmapped extent",
            inference_stack_logic::GUARD_LOW
        )
    }

    fn none() -> BTreeMap<u64, u64> {
        BTreeMap::new()
    }

    fn failed_with(report: &Report, needle: &str) -> bool {
        report.failures.iter().any(|f| f.contains(needle))
    }

    /// An arrival reported as having no bound, by its reason.
    fn unbounded_with(report: &Report, needle: &str) -> bool {
        report.unbounded.iter().any(|(_, why)| why.contains(needle))
    }

    #[test]
    fn a_whole_kernel_that_is_bounded_passes_and_adds_up() {
        let report = check(&whole(), &whole_sizes(), &none());
        assert_eq!(report.failures, Vec::<String>::new(), "{:#?}", report.lines);
        let has = |needle: &str| report.lines.iter().any(|l| l.contains(needle));
        // The timer: its account (136 pushed and the tail's 64-byte slot,
        // the 40-byte frame, 63 of alignment, the 832-byte area), the call,
        // the handler's 200.
        let reserve = 136 + 64 + 40 + 63 + 832 + 8 + 200;
        assert!(has(&format!("asynchronous reserve: {reserve} bytes")));
        // An entry: the switch's 24 and its own 8.
        assert!(has(&format!(
            "with the switch 32 of 262080 bytes, with the reserve {}",
            32 + reserve
        )));
        // Above the hashing: the syscall entry's account (152 pushed, 63,
        // 832), the call, the dispatcher's 168, the call.
        let above = 152 + 63 + 832 + 8 + 168 + 8;
        assert!(has(&format!(
            "the callers above it, from the stack's base: {above} bytes over 2 frames"
        )));
        assert!(has(&format!(
            "hashing: {} of 32704 bytes of a thread stack, with the reserve {}",
            above + 136,
            above + 136 + reserve
        )));
    }

    /// Relay 1026, F1, the reviewer's first input: the two entries, the
    /// hashing, the stack switch, and a timer handler that makes an
    /// indirect call from a recorded frame of 2 MiB. It used to pass.
    #[test]
    fn reviewer_f1_an_unresolved_call_from_an_oversized_timer_frame_fails() {
        let text = format!(
            "\
0000000000013000 <{CLOSURE_0}>:
   13000:\tretq

0000000000014000 <{CLOSURE_1}>:
   14000:\tretq

0000000000012000 <{INVENTORY}>:
   12000:\tretq

0000000000016000 <timer_rust_handler>:
   16000:\tcallq\t*%rax
   16002:\tretq

0000000000017000 <switch>:
   17000:\tmovq\t%rsp, %rax
   17003:\tmovq\t%rsi, %rsp
   17006:\tpushq\t%rax
   17007:\tsubq\t$0x8, %rsp
   1700b:\tcallq\t*%rdx
"
        );
        let sizes = sizes(&[
            (0x13000, 8),
            (0x14000, 8),
            (0x12000, 8),
            (0x16000, 2_097_152),
        ]);
        let report = check(&text, &sizes, &none());
        assert!(
            failed_with(
                &report,
                "indirect transfer in timer_rust_handler: callq *%rax"
            ),
            "{:#?}",
            report.failures
        );
        assert!(
            failed_with(&report, &stepped_over(2097152)),
            "{:#?}",
            report.failures
        );
        // No number stands in for the handler.
        assert!(
            report
                .lines
                .iter()
                .any(|l| l.starts_with("asynchronous reserve: NOT BOUNDED"))
        );
    }

    /// F1, the reviewer's second input: a timer handler that calls itself.
    #[test]
    fn reviewer_f1_a_recursive_timer_handler_fails() {
        let text = whole().replace(
            "   16000:\tretq",
            "   16000:\tcallq\t0x16000 <timer_rust_handler>\n   16005:\tretq",
        );
        let mut sizes = whole_sizes();
        sizes.insert(0x16000, 4096);
        let report = check(&text, &sizes, &none());
        // The reviewer's input recurses on every path, so the handler never
        // returns at all, and neither does the stub that calls it: refused,
        // and since relay 1053 for that reason.
        assert!(
            unbounded_with(
                &report,
                "interrupt timer_isr_entry cannot be bounded: 1 reason(s): timer_isr_entry never \
                 returns and is not a known panic path"
            ),
            "{:#?}",
            report.unbounded
        );
        // The same recursion behind a branch is refused as recursion.
        let text = whole().replace(
            "   16000:\tretq",
            "   16000:\tje\t0x16007 <timer_rust_handler+0x7>\n   16002:\tcallq\t0x16000 \
             <timer_rust_handler>\n   16007:\tretq",
        );
        let report = check(&text, &sizes, &none());
        assert!(
            unbounded_with(
                &report,
                "interrupt timer_isr_entry cannot be bounded: 1 reason(s): recursion through \
                 timer_rust_handler"
            ),
            "{:#?}",
            report.unbounded
        );
    }

    #[test]
    fn an_interrupt_handler_too_deep_for_either_stack_fails() {
        // Bounded, and too much: on the inference stack, and on the
        // thread stack under the hashing.
        let mut sizes = whole_sizes();
        sizes.insert(0x16000, 300_000);
        let report = check(&whole(), &sizes, &none());
        assert!(failed_with(&report, "bytes; the stack has 262080"));
        assert!(failed_with(&report, "a thread stack has 32704"));
        // Too much for the thread stack only.
        sizes.insert(0x16000, 31_000);
        let report = check(&whole(), &sizes, &none());
        assert_eq!(report.failures.len(), 1, "{:#?}", report.failures);
        assert!(failed_with(&report, "a thread stack has 32704"));
    }

    /// The fixture's interrupt table also installing `more`, each given as
    /// (address, name) and loaded by the builder.
    fn installing(more: &[(u64, &str)]) -> String {
        let mut loads = String::new();
        for (at, (addr, name)) in more.iter().enumerate() {
            loads.push_str(&format!(
                "   1f0{:02x}:\tleaq\t0x0(%rip), %rax # {addr:#x} <{name}>\n",
                0x10 + at
            ));
        }
        whole().replace("   1f007:\tretq", &format!("{loads}   1f0f0:\tretq"))
    }

    const SHIM: &str = "kernel::arch::x86_64::idt::IDT::{closure#0}::shim";

    #[test]
    fn the_inventory_is_what_the_interrupt_table_installs() {
        // Returns from an interrupt, the table does not reach it, and
        // something holds its address.
        let stray = "\n0000000000018000 <mystery_vector>:\n   18000:\tiretq\n";
        let holder = "\n000000000001c000 <holder>:\n   1c000:\tleaq\t0x0(%rip), %rax # 0x18000 <mystery_vector>\n   1c007:\tretq\n";
        let report = check(&(whole() + stray + holder), &whole_sizes(), &none());
        assert!(
            failed_with(
                &report,
                "mystery_vector ends in `iretq`, its address is held somewhere in the image, \
                 and the interrupt table this check read does not reach it"
            ),
            "{:#?}",
            report.failures
        );
        // Held in data instead.
        let report = check(
            &(whole() + stray),
            &whole_sizes(),
            &BTreeMap::from([(0x9_0200, 0x18000)]),
        );
        assert!(failed_with(
            &report,
            "mystery_vector ends in `iretq`, its address is held"
        ));
        // Nothing holds its address: a stub this build does not install.
        let report = check(&(whole() + stray), &whole_sizes(), &none());
        assert_eq!(report.failures, Vec::<String>::new());
        assert!(
            report
                .lines
                .iter()
                .any(|l| l.starts_with("1 interrupt stub(s) are in the image and not installed"))
        );
        // Installed, and not an entry this check knows.
        let text = installing(&[(0x18000, "mystery_vector")])
            + "\n0000000000018000 <mystery_vector>:\n   18000:\tiretq\n";
        let report = check(&text, &whole_sizes(), &none());
        assert!(failed_with(
            &report,
            "the interrupt table's builder loads the address of mystery_vector"
        ));
        // A synchronous fault's shim and the double fault's are counted;
        // a return to ring 3 is not an entry.
        let text = installing(&[(0x18000, SHIM), (0x18100, SHIM)])
            + &format!(
                "\n0000000000018000 <{SHIM}>:\n   18000:\tpushfq\n   18001:\tjmp\t0x1a000 <kernel::arch::x86_64::idt::divide_error>\n\
                 \n0000000000018100 <{SHIM}>:\n   18100:\tpushfq\n   18101:\tjmp\t0x1a100 <kernel::arch::x86_64::idt::double_fault>\n\
                 \n0000000000019000 <syscall_exit_iretq>:\n   19000:\tiretq\n\
                 \n000000000001a000 <kernel::arch::x86_64::idt::divide_error>:\n   1a000:\tud2\n\
                 \n000000000001a100 <kernel::arch::x86_64::idt::double_fault>:\n   1a100:\tud2\n"
            );
        let report = check(&text, &whole_sizes(), &none());
        assert_eq!(report.failures, Vec::<String>::new());
        assert!(
            report.lines.iter().any(|l| l
                .starts_with("interrupt table: 3 entries installed; 1 are synchronous faults")
                && l.contains("; 1 are the non-maskable interrupt and the double fault")),
            "{:#?}",
            report.lines
        );
        // No table at all.
        let text = whole().replace(IDT_BUILDER, "somewhere::else");
        let report = check(&text, &whole_sizes(), &none());
        assert!(failed_with(&report, "no interrupt table was found"));
    }

    #[test]
    fn an_entry_installed_through_a_word_of_data_is_found() {
        // As the kernel's assembly stubs are: the builder loads the word
        // at 0x90100, which holds the timer entry's address.
        let text = whole().replace(
            "leaq\t-0xa007(%rip), %rax # 0x15000 <timer_isr_entry>",
            "movq\t0x710f9(%rip), %rax # 0x90100 <_GLOBAL_OFFSET_TABLE_+0x100>",
        );
        // Without the data, the builder installs nothing this check sees.
        let report = check(&text, &whole_sizes(), &none());
        assert!(failed_with(&report, "no interrupt table was found"));
        let report = check(
            &text,
            &whole_sizes(),
            &BTreeMap::from([(0x9_0100, 0x15000)]),
        );
        assert_eq!(report.failures, Vec::<String>::new());
    }

    /// Relay 1030, h, the reviewer's input: a machine-check handler with a
    /// 512 KiB frame that never returns, appended to the passing fixture.
    /// It has no `iretq`, so an inventory of returns never saw it.
    #[test]
    fn reviewer_h_a_machine_check_path_is_part_of_the_reserve() {
        const HANDLER: &str = "kernel::arch::x86_64::idt::machine_check";
        let handler = format!(
            "\n0000000000018000 <{HANDLER}>:\n   18000:\tsubq\t$0x80000, %rsp\n   18007:\tud2\n"
        );
        let mut sizes = whole_sizes();
        sizes.insert(0x18000, 524_288);
        // As given: nothing installs it.
        let report = check(&(whole() + &handler), &sizes, &none());
        assert!(
            failed_with(
                &report,
                &format!("{HANDLER} is reached from no entry the interrupt table installs")
            ),
            "{:#?}",
            report.failures
        );
        assert!(
            report
                .lines
                .iter()
                .any(|l| l.starts_with("asynchronous reserve: NOT BOUNDED"))
        );
        // Installed through its shim, halting in a panic: the check can
        // state the depth down to the panic's entry, and no further.
        let shim = format!(
            "\n0000000000018100 <{SHIM}>:\n   18100:\tpushfq\n   18101:\tpopfq\n   18102:\tjmp\t0x18000 <{HANDLER}>\n"
        );
        let panics = handler.replace(
            "   18007:\tud2",
            "   18007:\tcallq\t0x1b000 <core::panicking::panic_fmt>\n   1800c:\tud2",
        ) + "\n000000000001b000 <core::panicking::panic_fmt>:\n   1b000:\tud2\n";
        let text = installing(&[(0x18100, SHIM)]) + &shim + &panics;
        sizes.insert(0x1b000, 24);
        let report = check(&text, &sizes, &none());
        assert!(
            unbounded_with(
                &report,
                "the 524375 bytes it can state end where the panic begins"
            ),
            "{:#?}",
            report.failures
        );
        // With a frame that fits, it is still not bounded: the 2,087
        // bytes the check can state (the shim's account, the jump, the
        // handler's 2,000) end where the panic begins, and the panic
        // handler runs on this stack too.
        sizes.insert(0x18000, 2_000);
        let report = check(&text, &sizes, &none());
        assert_eq!(
            (report.failures.len(), report.unbounded.len()),
            (0, 1),
            "{:#?}",
            report.failures
        );
        assert!(
            unbounded_with(
                &report,
                "cannot be bounded: its halt is a panic (kernel::arch::x86_64::idt::machine_check), which \
                 runs on the interrupted stack and whose depth this check does not follow; \
                 the 2087 bytes it can state end where the panic begins"
            ),
            "{:#?}",
            report.failures
        );
        assert!(
            report
                .lines
                .iter()
                .any(|l| l.starts_with("asynchronous reserve: NOT BOUNDED"))
        );
        // Relay 1035's input: a 392-byte handler whose panic entry has a
        // 65,536-byte frame. It used to print 479 bytes and pass.
        sizes.insert(0x18000, 392);
        sizes.insert(0x1b000, 65_536);
        let deep = text.replace(
            "   1b000:\tud2",
            "   1b000:\tsubq\t$0x10000, %rsp\n   1b007:\tud2",
        );
        let report = check(&deep, &sizes, &none());
        assert!(
            unbounded_with(
                &report,
                "the 479 bytes it can state end where the panic begins"
            ),
            "{:#?}",
            report.failures
        );
        sizes.insert(0x18000, 2_000);
        sizes.insert(0x1b000, 24);
        // A handler that halts some other way has no bound.
        let spins = handler.replace("ud2", "jmp\t0x18007 <x>");
        let text = installing(&[(0x18100, SHIM)]) + &shim + &spins;
        let report = check(&text, &sizes, &none());
        assert!(
            unbounded_with(
                &report,
                &format!("{HANDLER} never returns and is not a known panic path")
            ),
            "{:#?}",
            report.failures
        );
    }

    /// Relay 1030, F3, the reviewer's first input: the timer entry's
    /// alignment mask widened from 64 bytes to 2 MiB. Any immediate `and`
    /// into `rsp` used to be waved through.
    #[test]
    fn reviewer_f3_an_alignment_wider_than_the_account_fails() {
        let text = whole().replace(
            "   15004:\tandq\t$-0x40, %rsp",
            "   15004:\tandq\t$-0x200000, %rsp",
        );
        let report = check(&text, &whole_sizes(), &none());
        assert!(
            failed_with(
                &report,
                "timer_isr_entry aligns the stack pointer down by up to 2097151 bytes; its \
                 account allows 63"
            ),
            "{:#?}",
            report.failures
        );
        assert!(failed_with(&report, &stepped_over(2097151)));
    }

    /// F3, the reviewer's second input: accounted assembly that lowers
    /// `rsp` by 2 MiB with `lea`, writes, and restores. `frame` used to
    /// answer 0.
    #[test]
    fn reviewer_f3_a_downward_lea_is_held_to_the_account() {
        let text = whole().replace(
            "   16000:\tretq",
            "   16000:\tcallq\t0x18000 <fpu_save_area_asm>\n   16005:\tretq",
        ) + "\n0000000000018000 <fpu_save_area_asm>:\n   18000:\tleaq\t-0x200000(%rsp), %rsp\n   18008:\tmovb\t$0x0, (%rsp)\n   1800c:\tleaq\t0x200000(%rsp), %rsp\n   18014:\tretq\n";
        let report = check(&text, &whole_sizes(), &none());
        assert!(
            failed_with(
                &report,
                "fpu_save_area_asm pushes 2097152 bytes; its account allows 0"
            ),
            "{:#?}",
            report.failures
        );
        assert!(failed_with(&report, &stepped_over(2097152)));
    }

    #[test]
    fn every_way_of_lowering_the_stack_pointer_is_read() {
        let f = |body: &str| {
            let text = format!("0000000000001000 <f>:\n{body}");
            parse_disassembly(&text).functions[&0x1000].clone()
        };
        // An addition of a negative is a subtraction.
        let add = f("    1000:\taddq\t$-0x1000, %rsp\n    1007:\taddq\t$0x1000, %rsp\n");
        assert_eq!((add.pushed, add.largest_step), (0x1000, 0x1000));
        assert!(add.dynamic_rsp.is_empty());
        // A subtraction of a negative is not.
        assert_eq!(f("    1000:\tsubq\t$-0x80, %rsp\n").pushed, 0);
        // `lea` below and above `rsp`.
        let lea = f("    1000:\tleaq\t-0x28(%rsp), %rsp\n    1005:\tleaq\t0x28(%rsp), %rsp\n");
        assert_eq!((lea.pushed, lea.grows_at.len()), (0x28, 1));
        // `lea` with an index is a run-time amount.
        assert_eq!(
            f("    1000:\tleaq\t(%rsp,%rax,8), %rsp\n").dynamic_rsp,
            ["leaq (%rsp,%rax,8), %rsp"]
        );
        // A mask that is not an alignment, and one that is.
        assert_eq!(
            f("    1000:\tandq\t$0xfff, %rsp\n").dynamic_rsp,
            ["andq $0xfff, %rsp"]
        );
        assert_eq!(
            f("    1000:\tandq\t$-0x30, %rsp\n").dynamic_rsp,
            ["andq $-0x30, %rsp"]
        );
        let and = f("    1000:\tandq\t$-0x10, %rsp\n    1004:\tandq\t$-0x40, %rsp\n");
        assert_eq!((and.aligned, and.largest_step), (15 + 63, 63));
        // The frame pointer: only once the function has set it.
        assert_eq!(
            f("    1000:\tmovq\t%rbp, %rsp\n").dynamic_rsp,
            ["movq %rbp, %rsp"]
        );
        assert_eq!(
            f("    1000:\tleaq\t-0x28(%rbp), %rsp\n").dynamic_rsp,
            ["leaq -0x28(%rbp), %rsp"]
        );
        let framed = f(
            "    1000:\tmovq\t%rsp, %rbp\n    1003:\tleaq\t-0x28(%rbp), %rsp\n    1007:\tmovq\t%rbp, %rsp\n",
        );
        assert!(framed.dynamic_rsp.is_empty());
        assert_eq!(framed.below_frame_pointer, 0x28);
        assert_eq!(
            f("    1000:\tmovq\t%rsp, %rbp\n    1003:\tleaq\t0x28(%rbp), %rsp\n").dynamic_rsp,
            ["leaq 0x28(%rbp), %rsp"]
        );
        // `leave` restores from the frame pointer with no operand to see.
        assert_eq!(f("    1000:\tleave\n").dynamic_rsp, ["leave"]);
        assert_eq!(f("    1000:\tleaveq\n").dynamic_rsp, ["leaveq"]);
        assert!(
            f("    1000:\tmovq\t%rsp, %rbp\n    1003:\tleave\n")
                .dynamic_rsp
                .is_empty()
        );
        // `enter` sets the frame pointer and lowers `rsp`.
        let enter = f("    1000:\tenter\t$0x100, $0x0\n    1004:\tleave\n");
        assert_eq!((enter.pushed, enter.frame_pointer), (8 + 0x100, true));
        assert!(enter.dynamic_rsp.is_empty());
        assert_eq!(
            f("    1000:\tenter\t$0x100, $0x1\n").dynamic_rsp,
            ["enter $0x100, $0x1"]
        );
        // An exchange, either way round; a pop; a comparison writes nothing.
        assert_eq!(
            f("    1000:\txchgq\t%rsp, %rax\n").dynamic_rsp,
            ["xchgq %rsp, %rax"]
        );
        assert_eq!(f("    1000:\tpopq\t%rsp\n").pops_rsp, 1);
        let cmp = f("    1000:\tcmpq\t%rax, %rsp\n    1003:\ttestq\t%rsp, %rsp\n");
        assert!(cmp.dynamic_rsp.is_empty());
    }

    #[test]
    fn a_compiled_function_is_held_to_its_frame_too() {
        // Its alignment is added to its recorded frame.
        let text = "\
0000000000001000 <f>:
    1000:\tmovq\t%rsp, %rbp
    1003:\tandq\t$-0x40, %rsp
    1007:\tsubq\t$0x100, %rsp
    100e:\tleaq\t-0x28(%rbp), %rsp
    1012:\tretq
";
        let graph = parse_disassembly(text);
        assert_eq!(
            graph.bound(0x1000, &sizes(&[(0x1000, 296)])).unwrap().depth,
            296 + 63
        );
        // `rsp` set further below the frame pointer than the frame goes.
        let far = text.replace("-0x28(%rbp)", "-0x100000(%rbp)");
        let why = parse_disassembly(&far)
            .bound(0x1000, &sizes(&[(0x1000, 296)]))
            .unwrap_err();
        assert_eq!(
            why.reasons,
            ["f sets the stack pointer 1048576 bytes below its frame pointer; its frame is 359"]
        );
        // A pop of `rsp` with no stack switch in the function.
        let pop = text.replace("leaq\t-0x28(%rbp), %rsp", "popq\t%rsp");
        let why = parse_disassembly(&pop)
            .bound(0x1000, &sizes(&[(0x1000, 296)]))
            .unwrap_err();
        assert_eq!(
            why.reasons,
            ["f pops the stack pointer 1 time(s) outside a stack switch"]
        );
    }

    /// Relay 1035, the reviewer's input: the timer's handler does `leave;
    /// ret` and never set a frame pointer, so `rsp` is loaded from
    /// whatever `rbp` its caller left.
    #[test]
    fn reviewer_f3_a_leave_without_a_frame_pointer_fails() {
        for leave in ["leave", "leaveq"] {
            let text = whole().replace(
                "   16000:\tretq",
                &format!("   16000:\t{leave}\n   16001:\tretq"),
            );
            let report = check(&text, &whole_sizes(), &none());
            assert!(
                failed_with(
                    &report,
                    &format!("the stack pointer is set at run time in timer_rust_handler: {leave}")
                ),
                "{:#?}",
                report.failures
            );
        }
    }

    #[test]
    fn an_unbounded_arrival_is_reported_apart_from_a_failed_bound() {
        // The timer's handler makes an indirect call: no bound, no failed
        // bound, and the timer is on the recorded list.
        let text = whole().replace(
            "   16000:\tretq",
            "   16000:\tcallq\t*%rax\n   16002:\tretq",
        );
        let report = check(&text, &whole_sizes(), &none());
        assert_eq!(report.failures, Vec::<String>::new());
        assert_eq!(report.unbounded.len(), 1);
        assert_eq!(report.unbounded[0].0, "timer_isr_entry");
        assert!(unbounded_with(
            &report,
            "indirect transfer in timer_rust_handler: callq *%rax"
        ));
        assert!(report.unrecorded().is_empty());
        // The synchronous totals are still checked without a reserve: a
        // hashing chain too deep by itself is a failed bound.
        let mut sizes = whole_sizes();
        sizes.insert(0x12000, 40_000);
        let report = check(&text, &sizes, &none());
        assert_eq!(report.unbounded.len(), 1);
        assert!(failed_with(&report, "a thread stack has 32704"));
        // The same on an entry nobody recorded: a new gap.
        let other = text
            .replace("timer_isr_entry", "mystery_interrupt_entry")
            .replace("   15000:\tmovq\t%r10, %rsp\n", "");
        let report = check(&other, &whole_sizes(), &none());
        assert_eq!(report.failures, Vec::<String>::new());
        assert_eq!(report.unrecorded(), ["mystery_interrupt_entry"]);
    }

    #[test]
    fn a_recorded_arrival_does_not_excuse_assembly_that_breaks_its_account() {
        // The timer's handler has no bound (recorded) and its stub also
        // pushes more than its account allows: that is a failure.
        let text = whole()
            .replace(
                "   16000:\tretq",
                "   16000:\tcallq\t*%rax\n   16002:\tretq",
            )
            .replace("   15003:\tpushq\t%rax", "   15003:\tsubq\t$0x1000, %rsp");
        let report = check(&text, &whole_sizes(), &none());
        assert!(report.unrecorded().is_empty());
        assert_eq!(
            report.failures,
            [
                "interrupt timer_isr_entry: timer_isr_entry pushes 4096 bytes; its account allows 200"
            ]
        );
    }

    #[test]
    fn the_machine_check_is_recorded_by_its_handler() {
        // By its whole name (relay 1044, F3), and the stop IPI is not.
        assert!(RECORDED_UNBOUNDED.contains(&"kernel::arch::x86_64::idt::machine_check"));
        assert!(!RECORDED_UNBOUNDED.iter().any(|r| r.ends_with("stop_ipi")));
        assert!(!RECORDED_UNBOUNDED.contains(&"machine_check"));
        // The four recorded since #270 say why, and only they do. The list
        // is exactly those four (PM, 2026-12-26): their kill runs at
        // irq_depth 0 since OT-134 P0b, and its chain's bound is R5's.
        assert_eq!(
            RECORDED_SINCE_270,
            [
                "tlb_shootdown_ipi_entry",
                "nvme_msi_interrupt_entry",
                "spurious_interrupt_entry",
                "i8042_interrupt_entry",
            ]
        );
        assert_eq!(RECORDED_UNBOUNDED.len(), 6 + RECORDED_SINCE_270.len());
        for which in RECORDED_SINCE_270 {
            assert!(RECORDED_UNBOUNDED.contains(which), "{which}");
            assert!(recorded_reason(which).contains("PR #270"), "{which}");
        }
        assert_eq!(
            recorded_reason("timer_isr_entry"),
            "recorded, closed by OT-134"
        );
    }

    /// Relay 1044, F1, the reviewer's input: the timer has no bound
    /// (recorded), and a second interrupt IS bounded, at 300,008 bytes.
    /// The missing bound must not take the bounded one out of the
    /// capacity checks.
    #[test]
    fn reviewer_1044_f1_a_bounded_arrival_too_deep_fails_beside_a_recorded_one() {
        let text = installing(&[(0x18000, "other_interrupt_entry")]).replace(
            "   16000:\tretq",
            "   16000:\tcallq\t*%rax\n   16002:\tretq",
        ) + "
0000000000018000 <other_interrupt_entry>:
   18000:\tcallq\t0x19000 <other_body>
   18005:\tiretq

0000000000019000 <other_body>:
   19000:\tretq
";
        let mut sizes = whole_sizes();
        sizes.insert(0x18000, 0);
        sizes.insert(0x19000, 300_000);
        let report = check(&text, &sizes, &none());
        assert!(
            report
                .lines
                .iter()
                .any(|l| l.contains("other_interrupt_entry: 300008 bytes below")),
            "{:#?}",
            report.lines
        );
        // The timer is still the one recorded arrival without a bound...
        assert_eq!(report.unbounded.len(), 1);
        assert!(report.unrecorded().is_empty());
        // ...and the bounded one fails every capacity it exceeds.
        assert!(failed_with(
            &report,
            "interrupt other_interrupt_entry needs 300008 bytes below the interrupted stack \
             pointer; a thread stack has 32704"
        ));
        assert!(failed_with(&report, "bytes; the stack has 262080"));
        assert!(failed_with(&report, "a thread stack has 32704"));
        // Within every capacity, the same shape passes.
        sizes.insert(0x19000, 200);
        let report = check(&text, &sizes, &none());
        assert_eq!(report.failures, Vec::<String>::new());
    }

    /// Relay 1044, F2, the reviewer's input: the timer's handler calls an
    /// address the image has no function at. That is a wrong input, not a
    /// chain without a bound, and the recorded list does not cover it.
    #[test]
    fn reviewer_1044_f2_a_call_to_a_missing_function_fails_on_a_recorded_arrival() {
        let text = whole().replace(
            "   16000:\tretq",
            "   16000:\tcallq\t0xdead0 <missing>\n   16005:\tretq",
        );
        let report = check(&text, &whole_sizes(), &none());
        assert!(
            failed_with(
                &report,
                "interrupt timer_isr_entry: a call to 0xdead0, which is not a function"
            ),
            "{:#?}",
            report.failures
        );
    }

    /// Relay 1044, F3, the reviewer's two inputs: an installed halting
    /// handler under a name this check has not read. Neither a synchronous
    /// fault by default, nor the recorded machine check by its ending.
    #[test]
    fn reviewer_1044_f3_a_handler_under_another_name_is_not_one_this_check_knows() {
        for name in [
            "kernel::arch::x86_64::idt::machine_check_v2",
            "kernel::arch::x86_64::idt::new_vector::machine_check",
        ] {
            let text = installing(&[(0x18000, name)])
                + &format!("\n0000000000018000 <{name}>:\n   18000:\tud2\n");
            let mut sizes = whole_sizes();
            sizes.insert(0x18000, 8);
            let report = check(&text, &sizes, &none());
            assert!(
                failed_with(
                    &report,
                    &format!(
                        "the interrupt table installs {name}, which is, or reaches, 0 of the \
                         exception handlers this check knows by name"
                    )
                ),
                "{name}: {:#?}",
                report.failures
            );
            // And it is not filed under the recorded machine check.
            assert!(
                report.unbounded.is_empty(),
                "{name}: {:#?}",
                report.unbounded
            );
        }
        // The handler under its own whole name is the recorded arrival.
        let name = "kernel::arch::x86_64::idt::machine_check";
        let text = installing(&[(0x18000, name)])
            + &format!("\n0000000000018000 <{name}>:\n   18000:\tud2\n");
        let mut sizes = whole_sizes();
        sizes.insert(0x18000, 8);
        let report = check(&text, &sizes, &none());
        assert_eq!(report.unbounded.len(), 1, "{:#?}", report.failures);
        assert_eq!(report.unbounded[0].0, name);
        assert!(report.unrecorded().is_empty());
    }

    /// Relay 1030, g, the reviewer's input: a timer handler that turns
    /// interrupts on before it returns. **This passes, and that is the
    /// limit this test records:** the check takes "one interrupt at a
    /// time on a stack" as a premise and prints it; it does not prove it.
    /// A second interrupt arriving after the `sti` would stack on the
    /// first, and the reserve below counts one.
    #[test]
    fn reviewer_g_nesting_is_a_premise_the_check_prints_and_does_not_prove() {
        let text = whole().replace(
            "   16000:\tretq",
            "   16000:\tsti\n   16001:\tnop\n   16002:\tretq",
        );
        let report = check(&text, &whole_sizes(), &none());
        assert_eq!(report.failures, Vec::<String>::new());
        let reserve = 136 + 64 + 40 + 63 + 832 + 8 + 200;
        assert!(
            report
                .lines
                .iter()
                .any(|l| l.starts_with(&format!("asynchronous reserve: {reserve} bytes")))
        );
        assert!(report.lines.iter().any(|l| {
            l.starts_with("taken on trust:")
                && l.contains("one interrupt at a time on a stack")
                && l.contains("does not prove that no handler turns interrupts back on")
                && l.contains("an indirect jump is a jump table")
                && l.contains(
                    "a table whose selectable slots lie in another section is not covered",
                )
                && l.contains("read from its mnemonic and operands")
        }));
    }

    /// F2, the reviewer's input: a 16,000-byte hashing frame under a
    /// 20,000-byte caller. The hashing's own chain is under half a thread
    /// stack, which is all the old check asked.
    #[test]
    fn reviewer_f2_the_callers_above_the_hashing_count() {
        let mut sizes = whole_sizes();
        sizes.insert(0x12000, 16_000);
        sizes.insert(0x11000, 20_000);
        let report = check(&whole(), &sizes, &none());
        let reserve = 136 + 64 + 40 + 63 + 832 + 8 + 200;
        let total = 152 + 63 + 832 + 8 + 20_000 + 8 + 16_000 + reserve;
        assert_eq!(
            report.failures,
            [format!(
                "the hashing needs {total} bytes of the caller's stack; a thread stack has 32704"
            )]
        );
    }

    #[test]
    fn a_caller_chain_that_does_not_start_at_a_stack_base_fails() {
        // The reviewer's graph as given: the caller has no caller at all.
        let text = whole().replace("<syscall_entry>", "<somewhere>");
        let report = check(&text, &whole_sizes(), &none());
        assert!(
            failed_with(
                &report,
                "somewhere has no caller this check can see and is not a known base of a stack"
            ),
            "{:#?}",
            report.failures
        );
    }

    #[test]
    fn a_caller_reached_through_a_pointer_fails() {
        // Its address is in the data: a vtable, a table of handlers.
        let report = check(
            &whole(),
            &whole_sizes(),
            &BTreeMap::from([(0x9_0100, 0x11000)]),
        );
        assert!(
            failed_with(&report, "syscall_dispatch can be reached through a pointer"),
            "{:#?}",
            report.failures
        );
        // Its address is loaded by the code.
        let text = whole()
            + "\n0000000000018000 <registers_it>:\n   18000:\tleaq\t-0x6007(%rip), %rax # 0x12000 <x>\n   18007:\tretq\n";
        let mut sizes = whole_sizes();
        sizes.insert(0x18000, 8);
        let report = check(&text, &sizes, &none());
        assert!(
            failed_with(
                &report,
                &format!("{INVENTORY} can be reached through a pointer")
            ),
            "{:#?}",
            report.failures
        );
        // An immediate, as the kernel's code model writes one.
        let text = whole()
            + "\n0000000000018000 <registers_it>:\n   18000:\tmovq\t$0x11000, %rax\n   18007:\tretq\n";
        let report = check(&text, &sizes, &none());
        assert!(failed_with(
            &report,
            "syscall_dispatch can be reached through a pointer"
        ));
    }

    #[test]
    fn recursion_among_the_callers_fails() {
        // `syscall_dispatch` and a helper call each other above the hashing.
        let text = whole().replace(
            "   11005:\tretq",
            "   11005:\tcallq\t0x18000 <helper>\n   1100a:\tretq",
        ) + "\n0000000000018000 <helper>:\n   18000:\tcallq\t0x11000 <syscall_dispatch>\n   18005:\tretq\n";
        let mut sizes = whole_sizes();
        sizes.insert(0x18000, 8);
        let report = check(&text, &sizes, &none());
        assert!(
            failed_with(&report, "recursion among the callers, through"),
            "{:#?}",
            report.failures
        );
    }

    #[test]
    fn the_deepest_of_several_caller_chains_is_taken() {
        // A second, deeper way down to the hashing.
        let text = whole().replace(
            "   11005:\tretq",
            "   11005:\tcallq\t0x18000 <deeper>\n   1100a:\tretq",
        ) + &format!(
            "\n0000000000018000 <deeper>:\n   18000:\tcallq\t0x12000 <{INVENTORY}>\n   18005:\tretq\n"
        );
        let mut sizes = whole_sizes();
        sizes.insert(0x18000, 1000);
        let graph = parse_disassembly(&text);
        let above = graph.above(0x12000, &sizes, &BTreeSet::new()).unwrap();
        assert_eq!(above.depth, 152 + 63 + 832 + 8 + 168 + 8 + 1000 + 8);
        assert_eq!(
            above
                .chain
                .iter()
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>(),
            ["syscall_entry", "syscall_dispatch", "deeper"]
        );
        assert_eq!(above.callers, 3);
    }

    /// F3, the reviewer's input: assembly with no recorded frame that
    /// pushes in a loop and restores `rsp` afterwards. Counting its
    /// instructions gave 8 bytes for 524,288.
    #[test]
    fn reviewer_f3_assembly_without_an_account_fails() {
        const LOOP: &str = "\
0000000000001000 <pusher>:
    1000:\tmovq\t$0x10000, %rcx
    1007:\tpushq\t%rax
    1008:\tdecq\t%rcx
    100b:\tjne\t0x1007 <pusher+0x7>
    100d:\taddq\t$0x80000, %rsp
    1014:\tretq
";
        let why = parse_disassembly(LOOP)
            .bound(0x1000, &none_sizes())
            .unwrap_err();
        assert_eq!(
            why.reasons,
            ["pusher has no recorded frame and no reviewed account"]
        );
        // Under a name that has an account, the loop is still refused.
        let named = LOOP.replace("pusher", "fpu_save_area_asm");
        let why = parse_disassembly(&named)
            .bound(0x1000, &none_sizes())
            .unwrap_err();
        assert_eq!(
            why.reasons,
            ["fpu_save_area_asm moves the stack pointer inside a loop"]
        );
    }

    fn none_sizes() -> BTreeMap<u64, u64> {
        BTreeMap::new()
    }

    #[test]
    fn an_account_holds_the_assembly_to_it() {
        // More pushed than the timer's account allows.
        let more = whole().replace("   15003:\tpushq\t%rax", "   15003:\tsubq\t$0x1000, %rsp");
        let report = check(&more, &whole_sizes(), &none());
        assert!(
            failed_with(
                &report,
                "timer_isr_entry pushes 4096 bytes; its account allows 200"
            ),
            "{:#?}",
            report.failures
        );
        // A load of the stack pointer the account does not list.
        let load = whole().replace("movq\t%r10, %rsp", "movq\t%r11, %rsp");
        let report = check(&load, &whole_sizes(), &none());
        assert!(failed_with(
            &report,
            "the stack pointer is set at run time in timer_isr_entry: movq %r11, %rsp"
        ));
        // A second extended-state area.
        let twice = whole().replace(
            "   1500f:\tcallq",
            "   1500e:\tsubq\t0x7aff8(%rip), %rsp # 0x90000 <FPU_SAVE_AREA_SIZE>\n   1500f:\tcallq",
        );
        let report = check(&twice, &whole_sizes(), &none());
        assert!(failed_with(
            &report,
            "timer_isr_entry reserves 2 extended-state area(s); 1 accounted"
        ));
        // A subtraction by some other run-time amount.
        let other = whole().replace("<FPU_SAVE_AREA_SIZE>", "<SOMETHING_ELSE>");
        let report = check(&other, &whole_sizes(), &none());
        assert!(failed_with(
            &report,
            "the stack pointer is set at run time in timer_isr_entry: subq 0x7aff8(%rip), %rsp"
        ));
    }

    #[test]
    fn a_recorded_function_gets_no_account_by_its_name() {
        // A compiled function that happens to end in `_interrupt_entry`
        // and loads `rsp`: the account's allowances are for assembly.
        let text = "\
0000000000001000 <odd_interrupt_entry>:
    1000:\tmovq\t%rdi, %rsp
    1003:\tretq
";
        let why = parse_disassembly(text)
            .bound(0x1000, &sizes(&[(0x1000, 16)]))
            .unwrap_err();
        assert_eq!(
            why.reasons,
            ["the stack pointer is set at run time in odd_interrupt_entry: movq %rdi, %rsp"]
        );
    }

    #[test]
    fn the_gap_counts_every_frame_in_the_image() {
        // A frame over the extent in a function no chain here reaches.
        let mut sizes = whole_sizes();
        sizes.insert(0xdead_0000, 2_000_000);
        let report = check(&whole(), &sizes, &none());
        assert_eq!(report.failures, [stepped_over(2000000)]);
        // Assembly with no account that sets `rsp` at run time, anywhere.
        let text =
            whole() + "\n0000000000018000 <stray>:\n   18000:\tsubq\t%rax, %rsp\n   18003:\tretq\n";
        let report = check(&text, &whole_sizes(), &none());
        assert!(failed_with(
            &report,
            "stray sets the stack pointer at run time and has no reviewed account"
        ));
    }

    #[test]
    fn what_the_parser_reads_of_the_stack_pointer() {
        let graph = parse_disassembly(&whole());
        let timer = &graph.functions[&0x15000];
        // The constant alignment is not a run-time move; the reservation
        // is counted as one; the load onto the interrupted stack is kept.
        assert_eq!(timer.dynamic_rsp, ["movq %r10, %rsp"]);
        assert_eq!(timer.xsave_reserves, 1);
        assert_eq!(timer.pushed, 8);
        assert!(timer.iret);
        // The stack switch's own load is the accounted shape; its call
        // stays indirect.
        let switch = &graph.functions[&0x17000];
        assert!(switch.dynamic_rsp.is_empty());
        assert_eq!(switch.indirect, ["callq *%rdx"]);
        // The same load anywhere else is a run-time move.
        let stray = parse_disassembly(
            "0000000000001000 <f>:\n    1000:\tmovq\t%rsi, %rsp\n    1003:\tcallq\t*%rdx\n",
        );
        assert_eq!(stray.functions[&0x1000].dynamic_rsp, ["movq %rsi, %rsp"]);
    }

    /// An ELF file by hand: a null section, eight bytes of code at
    /// 0x401000, sixteen bytes of data, a section that is not loaded, and
    /// the names.
    #[test]
    fn code_pointers_are_found_in_loaded_data_only() {
        let names = b"\0.text\0.data\0.note\0.shstrtab\0.rela.dyn\0";
        let text = [0x90u8; 8];
        // In the data: a pointer into the code at an odd offset, and a
        // value just past the code's end.
        let mut data = [0u8; 20];
        data[3..11].copy_from_slice(&0x40_1004u64.to_le_bytes());
        data[12..20].copy_from_slice(&0x40_1008u64.to_le_bytes());
        // Not loaded: the same pointer.
        let note = 0x40_1002u64.to_le_bytes();
        let mut elf = vec![0u8; 0x40];
        elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
        let mut place = |bytes: &[u8]| {
            let at = elf.len();
            elf.extend_from_slice(bytes);
            (at as u64, bytes.len() as u64)
        };
        let text_at = place(&text);
        let data_at = place(&data);
        let note_at = place(&note);
        // Two relocations: a relative one that writes a code pointer at
        // 0x402100 (where the file holds nothing), and one of another
        // type with the same addend.
        let mut rela = Vec::new();
        for (offset, kind) in [(0x40_2100u64, R_X86_64_RELATIVE), (0x40_2108, 1)] {
            rela.extend_from_slice(&offset.to_le_bytes());
            rela.extend_from_slice(&kind.to_le_bytes());
            rela.extend_from_slice(&0x40_1006u64.to_le_bytes());
        }
        let rela_at = place(&rela);
        let names_at = place(names);
        let table = elf.len() as u64;
        let mut header = |name: u32, kind: u32, flags: u64, addr: u64, at: (u64, u64)| {
            let mut h = [0u8; 0x40];
            h[..4].copy_from_slice(&name.to_le_bytes());
            h[4..8].copy_from_slice(&kind.to_le_bytes());
            h[8..16].copy_from_slice(&flags.to_le_bytes());
            h[0x10..0x18].copy_from_slice(&addr.to_le_bytes());
            h[0x18..0x20].copy_from_slice(&at.0.to_le_bytes());
            h[0x20..0x28].copy_from_slice(&at.1.to_le_bytes());
            elf.extend_from_slice(&h);
        };
        header(0, 0, 0, 0, (0, 0));
        header(1, 1, SHF_ALLOC | SHF_EXECINSTR, 0x40_1000, text_at);
        header(7, 1, SHF_ALLOC | 1, 0x40_2000, data_at);
        header(13, 7, 0, 0, note_at);
        header(19, 3, 0, 0, names_at);
        header(29, SHT_RELA, SHF_ALLOC, 0x40_3000, rela_at);
        elf[0x28..0x30].copy_from_slice(&table.to_le_bytes());
        elf[0x3a..0x3c].copy_from_slice(&0x40u16.to_le_bytes());
        elf[0x3c..0x3e].copy_from_slice(&6u16.to_le_bytes());
        elf[0x3e..0x40].copy_from_slice(&4u16.to_le_bytes());
        assert_eq!(elf_section(&elf, ".data").unwrap(), data);
        assert!(elf_section(&elf, ".stack_sizes").is_err());
        assert_eq!(
            code_pointers_in_data(&elf).unwrap(),
            BTreeMap::from([(0x40_2003, 0x40_1004), (0x40_2100, 0x40_1006)])
        );
    }
    /// Relay 1056, F1, the reviewer's input: the wrapper's way round its
    /// panic is a `loop` (then `loope`, `loopne`, `jrcxz`), not a `j..`
    /// branch. The taken edge is an edge.
    #[test]
    fn reviewer_1056_f1_a_loop_instruction_is_a_branch() {
        for branch in ["loop", "loope", "loopne", "jrcxz", "jecxz", "jne"] {
            let text = whole().replace(
                "   13000:\tretq",
                "   13000:\tcallq\t0x18000 <wrapper>\n   13005:\tretq",
            ) + &format!(
                "
0000000000018000 <wrapper>:
   18000:\t{branch}\t0x18007 <wrapper+0x7>
   18002:\tcallq\t0x19000 <core::panicking::panic_fmt>
   18007:\tnop

0000000000018008 <fallthrough_return>:
   18008:\tsubq\t$0x100, %rsp
   1800f:\taddq\t$0x100, %rsp
   18016:\tretq

0000000000019000 <core::panicking::panic_fmt>:
   19000:\tud2
"
            );
            let mut sizes = whole_sizes();
            for (addr, frame) in [(0x18000, 0), (0x18008, 256), (0x19000, 0)] {
                sizes.insert(addr, frame);
            }
            let graph = parse_disassembly(&text);
            assert!(!graph.functions[&0x18000].never_returns, "{branch}");
            assert!(
                !graph.is_panic_path(0x18000, &mut BTreeSet::new()),
                "{branch}"
            );
            assert_eq!(
                graph.bound(0x13000, &sizes).unwrap().depth,
                8 + 8 + 8 + 256,
                "{branch}"
            );
            let report = check(&text, &sizes, &none());
            assert!(
                report
                    .lines
                    .iter()
                    .any(|l| l.contains("call chain 280 bytes over 3 frames")),
                "{branch}: {:#?}",
                report.lines
            );
        }
    }

    /// Relay 1056, F2, the reviewer's input: a branch lands on the stack
    /// pointer's move, round the `cli`. The move is then not "after
    /// `cli`", and the function is refused like any other that sets the
    /// stack pointer at run time.
    #[test]
    fn reviewer_1056_f2_the_cli_must_be_the_moves_only_way_in() {
        const OVERFLOWED: &str = "kernel::sched::stack_canary::overflowed";
        let sizes = sizes(&[(0x1000, 8), (0x2000, 0), (0x3000, 8)]);
        let shape = |body: &str| {
            format!(
                "\
0000000000001000 <caller>:
    1000:\tcallq\t0x2000 <{OVERFLOWED}>
    1005:\tretq

0000000000002000 <{OVERFLOWED}>:
{body}
0000000000003000 <core::panicking::panic_fmt>:
    3000:\tud2
"
            )
        };
        let rest = "    2003:\tmovq\t%rax, %rsp
    2006:\tcallq\t0x3000 <core::panicking::panic_fmt>
    200b:\tud2
";
        let refused = |text: &str| {
            let graph = parse_disassembly(text);
            let function = &graph.functions[&0x2000];
            assert!(!graph.leaves_its_stack_for_good(function), "{text}");
            assert!(
                graph
                    .stack_pointer_problems(0x2000, &sizes)
                    .iter()
                    .any(|p| p.starts_with("the stack pointer is set at run time in")),
                "{text}"
            );
            assert!(graph.bound(0x2000, &sizes).is_err(), "{text}");
        };
        // The reviewer's input, exactly.
        refused(&shape(&format!(
            "    2000:\tje\t0x2003 <{OVERFLOWED}+0x3>\n    2002:\tcli\n{rest}"
        )));
        // The same with every other conditional transfer.
        for branch in ["loop", "jrcxz", "jmp"] {
            refused(&shape(&format!(
                "    2000:\t{branch}\t0x2003 <{OVERFLOWED}+0x3>\n    2002:\tcli\n{rest}"
            )));
        }
        // A jump from another function lands on the move.
        refused(
            &(shape(&format!("    2000:\tnop\n    2002:\tcli\n{rest}"))
                + "
0000000000004000 <elsewhere>:
    4000:\tjmp\t0x2003 <kernel::sched::stack_canary::overflowed+0x3>
"),
        );
        // A call into the middle of it.
        refused(
            &(shape(&format!("    2000:\tnop\n    2002:\tcli\n{rest}"))
                + "
0000000000004000 <elsewhere>:
    4000:\tcallq\t0x2003 <kernel::sched::stack_canary::overflowed+0x3>
    4005:\tretq
"),
        );
        // The move's address is taken (something can jump to it through a
        // pointer).
        refused(
            &(shape(&format!("    2000:\tnop\n    2002:\tcli\n{rest}"))
                + "
0000000000004000 <elsewhere>:
    4000:\tleaq\t-0x2004(%rip), %rax # 0x2003 <kernel::sched::stack_canary::overflowed+0x3>
    4007:\tretq
"),
        );
        // A jump table in the function can land anywhere in it.
        refused(&shape(&format!(
            "    1ff0:\tmovslq\t(%rcx,%rax,4), %rax\n    1ff4:\taddq\t%rcx, %rax\n    \
             1ff7:\tjmpq\t*%rax\n    2002:\tcli\n{rest}"
        )));
        // With the `cli` as the one way in, it is the accounted shape.
        let good = shape(&format!("    2000:\tnop\n    2002:\tcli\n{rest}"));
        let graph = parse_disassembly(&good);
        assert!(graph.leaves_its_stack_for_good(&graph.functions[&0x2000]));
        assert!(graph.bound(0x1000, &sizes).is_ok());
    }

    #[test]
    fn the_mnemonic_tables_are_sorted_disjoint_and_complete_for_transfers() {
        let transfers: Vec<&str> = TRANSFERS.iter().map(|(name, _)| *name).collect();
        for table in [&transfers[..], PREFIXES, PLAIN] {
            assert!(table.windows(2).all(|pair| pair[0] < pair[1]), "{table:?}");
        }
        for name in &transfers {
            assert!(!PLAIN.contains(name) && !PREFIXES.contains(name), "{name}");
        }
        for name in PREFIXES {
            assert!(!PLAIN.contains(name), "{name}");
        }
        // No plain mnemonic has a transfer's spelling. (`jmp`, every
        // `j..`, `call`, `loop`, a return, an interrupt or a system call.)
        for name in PLAIN {
            let transfer_like = name.starts_with('j')
                || name.starts_with("call")
                || name.starts_with("lcall")
                || name.starts_with("ljmp")
                || name.starts_with("loop")
                || name.contains("ret")
                || name.starts_with("int")
                || name.starts_with("sys")
                || name.starts_with("ud")
                || ["vmcall", "vmmcall", "vmlaunch", "vmresume", "vmfunc", "rsm"].contains(name)
                || name.starts_with("xbegin")
                || name.starts_with("xabort")
                || name.starts_with('<');
            assert!(!transfer_like, "{name} is in the table of plain mnemonics");
        }
    }

    /// The pinned `llvm-objdump`'s own output for a file assembled (GNU
    /// as 2.42) with one of each control transfer: every spelling it
    /// prints has a class, and none is plain. `int1`, `ud0` and a stray
    /// byte it prints as `<unknown>`.
    #[test]
    fn every_transfer_spelling_the_disassembler_prints_has_a_class() {
        const PRINTED: &str = "jo jno jb jae je jne jbe ja js jns jp jnp jl jge jle jg jrcxz \
            jecxz loop loope loopne jmp jmpq ljmpl ljmpq callq lcalll lcallq retq lretl lretq \
            iretl iretq iretw sysretl sysretq syscall sysenter sysexitl sysexitq int int3 ud2 \
            ud1l xbegin xabort vmcall vmmcall vmlaunch vmresume vmfunc rsm uiret erets eretu";
        for name in PRINTED.split_whitespace() {
            let class = kind(name);
            assert!(
                !matches!(class, None | Some(Kind::Plain | Kind::Prefix)),
                "{name}: {class:?}"
            );
        }
        for name in ["loop", "loope", "loopne", "jrcxz", "jecxz", "jne"] {
            assert_eq!(kind(name), Some(Kind::Branch), "{name}");
        }
        assert_eq!(kind("<unknown>"), None);
        assert_eq!(
            kind("xend"),
            None,
            "not seen in a kernel: unclassified, so refused"
        );
    }

    /// A function with an instruction the check does not model, or does
    /// not know, proves nothing, has no bound, and fails the whole check
    /// even when nothing that is bounded reaches it.
    #[test]
    fn an_unmodelled_or_unknown_instruction_refuses_its_function() {
        for odd in [
            "int\t$0x80",
            "syscall",
            "xbegin\t0x19000 <core::panicking::panic_fmt>",
            "ljmpq\t*(%rax)",
            "lcallq\t*(%rax)",
            "<unknown>",
            "frobnicate\t%rax, %rbx",
            "lretq",
        ] {
            let stray = format!(
                "
0000000000018000 <odd>:
   18000:\t{odd}
   18002:\tcallq\t0x19000 <core::panicking::panic_fmt>
   18007:\tud2

0000000000019000 <core::panicking::panic_fmt>:
   19000:\tud2
"
            );
            let text = whole() + &stray;
            let graph = parse_disassembly(&text);
            let function = &graph.functions[&0x18000];
            assert_eq!(function.unread.len(), 1, "{odd}");
            assert!(!function.never_returns, "{odd}");
            assert!(!graph.is_panic_path(0x18000, &mut BTreeSet::new()), "{odd}");
            let mut sizes = whole_sizes();
            sizes.insert(0x18000, 8);
            sizes.insert(0x19000, 0);
            let no_bound = graph.bound(0x18000, &sizes).unwrap_err();
            assert!(
                no_bound.broken.iter().any(|b| b.contains("is not read")),
                "{odd}: {no_bound:?}"
            );
            // Nothing bounded reaches `odd`; the report fails all the same.
            let report = check(&text, &sizes, &none());
            assert!(failed_with(&report, "this check cannot read"), "{odd}");
        }
        // The same function without the odd instruction is a panic path.
        let plain = whole()
            + "
0000000000018000 <odd>:
   18000:\tnop
   18002:\tcallq\t0x19000 <core::panicking::panic_fmt>
   18007:\tud2

0000000000019000 <core::panicking::panic_fmt>:
   19000:\tud2
";
        let graph = parse_disassembly(&plain);
        assert!(graph.functions[&0x18000].unread.is_empty());
        assert!(graph.is_panic_path(0x18000, &mut BTreeSet::new()));
    }

    /// Prefixes as the disassembler writes them: on the same line before
    /// the instruction (a double tab), or alone on a line.
    #[test]
    fn an_instruction_behind_a_prefix_is_read_as_itself() {
        let body = |lines: &str| {
            format!("0000000000001000 <f>:\n{lines}\n0000000000002000 <g>:\n    2000:\tretq\n")
        };
        // `rep ret` is a return, not a plain instruction.
        let graph = parse_disassembly(&body("    1000:\trep\t\tretq\n"));
        assert!(graph.functions[&0x1000].returns);
        assert!(!graph.functions[&0x1000].never_returns);
        assert_eq!(graph.functions[&0x1000].falls_into, None);
        // A prefixed jump is a jump.
        let graph = parse_disassembly(&body("    1000:\trepne\t\tjmp\t0x2000 <g>\n"));
        assert!(graph.functions[&0x1000].callees.contains(&0x2000));
        assert!(graph.functions[&0x1000].leaves_by_jump);
        // A prefixed `loop` is a branch.
        let graph = parse_disassembly(&body(
            "    1000:\taddr32\t\tloop\t0x1000 <f>\n    1003:\tretq\n",
        ));
        assert_eq!(graph.functions[&0x1000].jumps, vec![(0x1000, 0x1000)]);
        // A string instruction behind `rep`, and `lock` on its own line.
        let graph = parse_disassembly(&body(
            "    1000:\trep\t\tmovsb\t(%rsi), %es:(%rdi)\n    1002:\tlock\n    \
             1003:\tcmpxchgq\t%rcx, (%rdx)\n    1007:\tretq\n",
        ));
        assert!(graph.functions[&0x1000].unread.is_empty());
        // What is behind a prefix is held to the tables too.
        let graph = parse_disassembly(&body("    1000:\trep\t\tfrobnicate\n    1002:\tretq\n"));
        assert_eq!(graph.functions[&0x1000].unread.len(), 1);
    }

    /// A line inside a function that is not an instruction is never
    /// skipped: the second comment of the instruction above is read, and
    /// anything else refuses the function.
    #[test]
    fn a_line_that_is_not_an_instruction_is_read_or_refuses() {
        let text = "\
0000000000001000 <f>:
    1000:\tmovl\t$0x77686804, 0x1f0f94(%rip) # imm = 0x77686804
                                                # 0x2000 <g>
    100a:\tretq

0000000000002000 <g>:
    2000:\tretq
";
        let graph = parse_disassembly(text);
        assert!(graph.functions[&0x1000].unread.is_empty());
        // What the memory operand refers to is a named address.
        assert!(graph.functions[&0x1000].loads_code.contains(&0x2000));
        for odd in [
            "\t\t...",
            "    1004:",
            "    not an address:\tnop",
            "garbage",
        ] {
            let text = format!("0000000000001000 <f>:\n    1000:\tnop\n{odd}\n    100a:\tretq\n");
            let graph = parse_disassembly(&text);
            assert_eq!(graph.functions[&0x1000].unread.len(), 1, "{odd:?}");
        }
        // A new section's heading ends the function before it.
        let text = "0000000000001000 <f>:\n    1000:\tretq\n\nDisassembly of section .text.x:\n\n0000000000002000 <g>:\n    2000:\tretq\n";
        let graph = parse_disassembly(text);
        assert!(graph.functions.values().all(|f| f.unread.is_empty()));
    }

    /// The far return, in the one shape the kernel has (the reload of
    /// CS): it goes on at the next instruction. Any other is refused.
    #[test]
    fn a_far_return_is_read_only_as_the_reload_of_cs() {
        let body = |lines: &str| format!("0000000000001000 <f>:\n{lines}    1020:\tretq\n");
        let reload = "    1000:\tpushq\t%rax\n    1001:\tleaq\t0x3(%rip), %rax # 0x100b <f+0xb>\n    \
                      1008:\tpushq\t%rax\n    1009:\tlretq\n    100b:\tmovq\t%rbx, %rcx\n";
        let graph = parse_disassembly(&body(reload));
        let function = &graph.functions[&0x1000];
        assert!(function.unread.is_empty(), "{:?}", function.unread);
        assert!(function.returns && !function.never_returns);
        // The address pushed is not the next instruction.
        let elsewhere = reload.replace("# 0x100b <f+0xb>", "# 0x1020 <f+0x20>");
        assert_eq!(
            parse_disassembly(&body(&elsewhere)).functions[&0x1000]
                .unread
                .len(),
            1
        );
        // Another register pushed.
        let other = reload.replace("    1008:\tpushq\t%rax", "    1008:\tpushq\t%rcx");
        assert_eq!(
            parse_disassembly(&body(&other)).functions[&0x1000]
                .unread
                .len(),
            1
        );
        // Something between the push and the return.
        let between = reload.replace("    1009:\tlretq", "    1009:\tnop\n    100a:\tlretq");
        assert_eq!(
            parse_disassembly(&body(&between)).functions[&0x1000]
                .unread
                .len(),
            1
        );
        // A far return that drops stack too.
        let drops = reload.replace("lretq\n", "lretq\t$0x8\n");
        assert_eq!(
            parse_disassembly(&body(&drops)).functions[&0x1000]
                .unread
                .len(),
            1
        );
        // Nothing follows it.
        let last = "0000000000001000 <f>:\n    1001:\tleaq\t0x3(%rip), %rax # 0x100b <f+0xb>\n    \
                    1008:\tpushq\t%rax\n    1009:\tlretq\n";
        assert_eq!(parse_disassembly(last).functions[&0x1000].unread.len(), 1);
    }
    /// The stack pointer written through one of its parts.
    #[test]
    fn a_write_through_part_of_the_stack_pointer_is_a_run_time_move() {
        for odd in [
            "movl\t%eax, %esp",
            "movw\t%ax, %sp",
            "xorl\t%esp, %esp",
            "movb\t%al, %spl",
        ] {
            let text = format!("0000000000001000 <f>:\n    1000:\t{odd}\n    1002:\tretq\n");
            let graph = parse_disassembly(&text);
            assert_eq!(graph.functions[&0x1000].dynamic_rsp.len(), 1, "{odd}");
            assert!(
                graph.bound(0x1000, &sizes(&[(0x1000, 8)])).is_err(),
                "{odd}"
            );
        }
    }
    /// Relay 1060, item 2: six transfers the table lacked. Each is in it
    /// now, refused; and the table is not what the refusal rests on.
    #[test]
    fn reviewer_1060_the_transfers_the_table_lacked_are_refused_by_name() {
        for name in [
            "vmrun", "retw", "lretw", "lcallw", "ljmpw", "enclu", "lretl",
        ] {
            assert_eq!(kind(name), Some(Kind::Refused), "{name}");
        }
        // A transfer nobody has listed is refused all the same.
        assert_eq!(kind("some_future_transfer"), None);
    }

    /// Relay 1060, item 3, the reviewer's two inputs: a branch lands on
    /// the far return's `push`, past the `lea`; and a 32-bit far return.
    #[test]
    fn reviewer_1060_the_far_return_has_one_way_in_and_one_width() {
        let entered = "\
0000000000001000 <f>:
    1000:\tpushq\t$0x8
    1002:\tjne\t0x100b <f+0xb>
    1004:\tleaq\t0x3(%rip), %rax # 0x100e <f+0xe>
    100b:\tpushq\t%rax
    100c:\tlretq
    100e:\tcallq\t0x2000 <core::panicking::panic_fmt>
    1013:\tud2

0000000000002000 <core::panicking::panic_fmt>:
    2000:\tud2
";
        let sizes = sizes(&[(0x1000, 16), (0x2000, 0)]);
        let graph = parse_disassembly(entered);
        let function = &graph.functions[&0x1000];
        assert_eq!(function.unread.len(), 1, "{:?}", function.unread);
        assert!(!function.never_returns);
        assert!(!graph.is_panic_path(0x1000, &mut BTreeSet::new()));
        assert!(graph.bound(0x1000, &sizes).is_err());
        // Without the branch it is the reload, and the function a panic
        // path.
        let straight = entered.replace("    1002:\tjne\t0x100b <f+0xb>\n", "");
        let graph = parse_disassembly(&straight);
        assert!(graph.functions[&0x1000].unread.is_empty());
        assert!(graph.is_panic_path(0x1000, &mut BTreeSet::new()));
        // The `lret` itself landed on.
        let on_the_return = entered.replace("jne\t0x100b <f+0xb>", "jne\t0x100c <f+0xc>");
        assert_eq!(
            parse_disassembly(&on_the_return).functions[&0x1000]
                .unread
                .len(),
            1
        );
        // A pointer in the image's data to the `push`.
        let report = check(
            &(whole() + &straight.replace("0000000000001000 <f>", "0000000000001000 <far>")),
            &whole_sizes(),
            &BTreeMap::from([(0x50000, 0x100b)]),
        );
        assert!(failed_with(&report, "not the reload of CS with one way in"));
        // The 32-bit far return is not this shape at any address.
        let narrow = "\
0000000800001000 <f>:
   800001000:\tleaq\t0x2(%rip), %rax # 0x800001009 <f+0x9>
   800001007:\tpushq\t%rax
   800001008:\tlretl
   800001009:\tcallq\t0x800002000 <core::panicking::panic_fmt>
   80000100e:\tud2

0000000800002000 <core::panicking::panic_fmt>:
   800002000:\tud2
";
        let graph = parse_disassembly(narrow);
        assert_eq!(graph.functions[&0x8_0000_1000].unread.len(), 1);
        assert!(!graph.is_panic_path(0x8_0000_1000, &mut BTreeSet::new()));
    }

    /// Relay 1060, item 4, the reviewer's inputs: a comment line is read
    /// only in its one shape.
    #[test]
    fn reviewer_1060_a_comment_line_of_another_shape_refuses() {
        let with = |comment: &str| {
            format!("0000000000001000 <f>:\n    1000:\tnop\n{comment}\n    1001:\tretq\n")
        };
        for odd in [
            // Relay 1062, item 3: one prefix, then digits only.
            "# 0x0x2003 <g>",
            "# 0x+2003 <g>",
            "# 0x-2003 <g>",
            "# 0x20g3 <g>",
            "# garbage",
            "# 0x2003 this is not the documented symbol comment",
            "# 2003 <g>",
            "# 0x <g>",
            "# 0x2003 <g",
            "#",
        ] {
            let graph = parse_disassembly(&with(odd));
            assert_eq!(graph.functions[&0x1000].unread.len(), 1, "{odd:?}");
            assert!(
                graph.bound(0x1000, &sizes(&[(0x1000, 0)])).is_err(),
                "{odd:?}"
            );
        }
        for good in [
            "# 0x2003 <g>",
            "    # 0x2003 <g+0x3>",
            "# 0x2003",
            "# 0x2003 <a::b<c d>>",
        ] {
            let graph = parse_disassembly(&with(good));
            assert!(graph.functions[&0x1000].unread.is_empty(), "{good:?}");
        }
        // Before any instruction of the function it is a comment on
        // nothing.
        let first = "0000000000001000 <f>:\n# 0x2003 <g>\n    1000:\tretq\n";
        assert_eq!(parse_disassembly(first).functions[&0x1000].unread.len(), 1);
    }

    /// Relay 1060, item 5, the reviewer's input: a pointer in the image's
    /// data to the canary's move is a way in round its `cli`.
    #[test]
    fn reviewer_1060_a_data_pointer_into_an_accepted_shape_revokes_it() {
        let text = whole().replace(
            "   13000:\tretq",
            // On one path only: a caller that always reaches it would be
            // a panic path itself, which no bound follows.
            "   13000:\tje\t0x13007 <c+0x7>\n   13002:\tcallq\t0x20000 \
             <kernel::sched::stack_canary::overflowed>\n   13007:\tretq",
        ) + "
0000000000020000 <kernel::sched::stack_canary::overflowed>:
   20000:\tnop
   20001:\tcli
   20002:\tmovq\t%rax, %rsp
   20005:\tcallq\t0x21000 <core::panicking::panic_fmt>
   2000a:\tud2

0000000000021000 <core::panicking::panic_fmt>:
   21000:\tud2

0000000000022000 <elsewhere>:
   22000:\tjmpq\t*0x2dffa(%rip) # 0x50000 <slot>
";
        let mut sizes = whole_sizes();
        for addr in [0x20000, 0x21000, 0x22000] {
            sizes.insert(addr, 0);
        }
        // With no such pointer the account holds and nothing fails.
        let clean = check(&text, &sizes, &none());
        assert!(clean.failures.is_empty(), "{:#?}", clean.failures);
        assert!(
            clean
                .lines
                .iter()
                .any(|l| l
                    .contains("stack left after cli in kernel::sched::stack_canary::overflowed")),
            "{:#?}",
            clean.lines
        );
        // With it, the move is a run-time move and the chain through it
        // fails.
        let report = check(&text, &sizes, &BTreeMap::from([(0x50000, 0x20002)]));
        assert!(
            failed_with(&report, "the stack pointer is set at run time in"),
            "{:#?}",
            report.failures
        );
        assert!(
            !report
                .lines
                .iter()
                .any(|l| l.contains("stack left after cli in")),
            "{:#?}",
            report.lines
        );
        // A pointer to the `cli` itself, the shape's first instruction, is
        // an entry at its start: still one way in.
        let at_start = check(&text, &sizes, &BTreeMap::from([(0x50000, 0x20001)]));
        assert!(at_start.failures.is_empty(), "{:#?}", at_start.failures);
    }

    /// The stack switch is held the same way: entered after its first
    /// instruction it is a run-time move.
    #[test]
    fn the_stack_switch_is_held_to_one_way_in() {
        let entered = whole()
            + "
0000000000018000 <elsewhere>:
   18000:\tjmp\t0x17006 <kernel::mm::inference_stack::call_on_stack::<()>+0x6>
";
        let graph = parse_disassembly(&entered);
        let switch = &graph.functions[&0x17000];
        assert_eq!(switch.switches, 0);
        assert_eq!(switch.dynamic_rsp, [SWITCH[1]]);
        let held = parse_disassembly(&whole());
        assert_eq!(held.functions[&0x17000].switches, 1);
        assert!(held.functions[&0x17000].dynamic_rsp.is_empty());
    }

    /// A jump table in a shape's function: not held with no image; held
    /// with the image's tables read and none landing inside; revoked
    /// when one does.
    #[test]
    fn a_jump_table_is_read_from_the_image_before_a_shape_beside_it_is_held() {
        const OVERFLOWED: &str = "kernel::sched::stack_canary::overflowed";
        let text = format!(
            "\
0000000000001000 <caller>:
    1000:\tcallq\t0x401000 <{OVERFLOWED}>
    1005:\tretq

0000000000401000 <{OVERFLOWED}>:
  401000:\tleaq\t0xff9(%rip), %rcx # 0x402000 <table>
  401007:\tmovslq\t(%rcx,%rax,4), %rax
  40100b:\taddq\t%rcx, %rax
  40100e:\tjmpq\t*%rax
  401010:\tnop
  401011:\tcli
  401012:\tmovq\t%rdx, %rsp
  401015:\tcallq\t0x403000 <core::panicking::panic_fmt>
  40101a:\tud2

0000000000403000 <core::panicking::panic_fmt>:
  403000:\tud2
"
        );
        let sizes = sizes(&[(0x1000, 8), (0x40_1000, 0), (0x40_3000, 0)]);
        // No image: where the table lands is unknown.
        assert!(
            parse_disassembly(&text).functions[&0x40_1000]
                .leaves_after_cli
                .is_empty()
        );
        let held = |entries: &[i32]| {
            let elf = tiny_elf(0x40_2000, entries);
            let tables =
                |graph: &Graph| jump_table_landings(graph, &elf).expect("a readable image");
            let report = check_image(&text, &sizes, &none(), Some(&tables));
            report
                .lines
                .iter()
                .any(|l| l.contains("stack left after cli in"))
        };
        // The table lands on the `nop` and the `cli`: before the move.
        assert!(held(&[-0xff0, -0xfef]));
        // It lands on the move, round the `cli`.
        assert!(!held(&[-0xff0, -0xfee]));
        // Relay 1062, item 6: a slot nothing selects, which lands
        // nowhere, sits before the one that lands on the move. Every slot
        // is read, so the move's landing is seen.
        assert!(!held(&[-0xff0, 0x7000, -0xfee]));
        let elf = tiny_elf(0x40_2000, &[-0xff0, -0xfef, 0x7000, -0xfee]);
        assert_eq!(
            jump_table_landings(&parse_disassembly(&text), &elf).unwrap(),
            BTreeSet::from([0x40_1010, 0x40_1011, 0x40_1012])
        );
        // A slot before the address the function names (an index below
        // zero) is read too: the same words, with the named address two
        // slots into them.
        let later = text.replace(
            "leaq\t0xff9(%rip), %rcx # 0x402000 <table>",
            "leaq\t0x1001(%rip), %rcx # 0x402008 <table+0x8>",
        );
        let elf = tiny_elf(0x40_2000, &[-0xff6, 0x7000, 0x7000]);
        assert_eq!(
            jump_table_landings(&parse_disassembly(&later), &elf).unwrap(),
            BTreeSet::from([0x40_1012])
        );
        // A function with no accepted shape is not asked about.
        let no_shape = text.replace("  401011:\tcli\n", "  401011:\tnop\n");
        assert!(
            jump_table_landings(&parse_disassembly(&no_shape), &elf)
                .unwrap()
                .is_empty()
        );
    }

    /// Relay 1062, item 6, the reviewer's whole-check input: the table's
    /// only selected slot is its third, and lands on the canary's move;
    /// its second lands nowhere.
    #[test]
    fn reviewer_1062_an_unselected_slot_does_not_hide_a_landing() {
        const OVERFLOWED: &str = "kernel::sched::stack_canary::overflowed";
        let text = whole().replace(
            "   13000:\tretq",
            &format!(
                "   13000:\tje\t0x13007 <c+0x7>\n   13002:\tcallq\t0x401000 <{OVERFLOWED}>\n   \
                 13007:\tretq"
            ),
        ) + &format!(
            "
0000000000401000 <{OVERFLOWED}>:
  401000:\tmovl\t$0x2, %eax
  401005:\tleaq\t0xff4(%rip), %rcx # 0x402000 <table>
  40100c:\tmovslq\t(%rcx,%rax,4), %rax
  401010:\taddq\t%rcx, %rax
  401013:\tjmpq\t*%rax
  401015:\tnop
  401016:\tcli
  401017:\tmovq\t%rdx, %rsp
  40101a:\tcallq\t0x403000 <core::panicking::panic_fmt>
  40101f:\tud2

0000000000403000 <core::panicking::panic_fmt>:
  403000:\tud2
"
        );
        let mut sizes = whole_sizes();
        sizes.insert(0x40_1000, 0);
        sizes.insert(0x40_3000, 0);
        let run = |entries: &[i32]| {
            let elf = tiny_elf(0x40_2000, entries);
            let tables =
                |graph: &Graph| jump_table_landings(graph, &elf).expect("a readable image");
            check_image(&text, &sizes, &none(), Some(&tables))
        };
        let report = run(&[-0xfeb, 0x7000, -0xfe9]);
        assert!(
            failed_with(&report, "the stack pointer is set at run time in"),
            "{:#?}",
            report.failures
        );
        // With no slot on the move, the shape holds and nothing fails.
        let clean = run(&[-0xfeb, 0x7000, -0xfea]);
        assert!(clean.failures.is_empty(), "{:#?}", clean.failures);
        // **A known limit, recorded as it behaves today** (relay 1064,
        // backlog B-41): the same three words with the selected one in a
        // second, adjacent data section. Only the section that holds the
        // named address is read, so the landing on the move is missed and
        // the shape is held. The report prints this limit. When the
        // reader covers it, or refuses, this assertion changes with it.
        let split = tiny_elf_of(&[(0x40_2000, &[-0xfeb, 0x7000]), (0x40_2008, &[-0xfe9])]);
        let tables = |graph: &Graph| jump_table_landings(graph, &split).expect("a readable image");
        let missed = check_image(&text, &sizes, &none(), Some(&tables));
        assert!(missed.failures.is_empty(), "{:#?}", missed.failures);
        assert!(
            missed.lines.iter().any(|l| l
                .contains("a table whose selectable slots lie in another section is not covered")),
            "{:#?}",
            missed.lines
        );
    }

    /// Relay 1062, item 5B, the reviewer's input: the far return found
    /// second is not the reload of CS, which makes the function unread;
    /// the stack leave found first in the same function is then not held
    /// either.
    #[test]
    fn reviewer_1062_a_later_revocation_reaches_an_earlier_shape() {
        let text = "\
0000000000001000 <f>:
    1000:\tcli
    1001:\tmovq\t%rax, %rsp
    1004:\tleaq\t0x4(%rip), %rax # 0x100f <f+0xf>
    100b:\tpushq\t%rax
    100c:\tlretq
    100e:\tnop
    100f:\tretq
";
        let graph = parse_disassembly(text);
        let function = &graph.functions[&0x1000];
        assert_eq!(function.unread.len(), 1);
        assert!(function.leaves_after_cli.is_empty());
        assert!(graph.shapes_held().is_empty());
        // And in the other order of discovery.
        let other = "\
0000000000001000 <f>:
    1004:\tleaq\t0x4(%rip), %rax # 0x100f <f+0xf>
    100b:\tpushq\t%rax
    100c:\tlretq
    100e:\tcli
    100f:\tmovq\t%rax, %rsp
    1012:\tretq
";
        let graph = parse_disassembly(other);
        assert_eq!(graph.functions[&0x1000].unread.len(), 1);
        assert!(graph.shapes_held().is_empty());
    }

    /// An ELF file with one loaded data section at `addr` holding
    /// `entries` as 32-bit words.
    fn tiny_elf(addr: u64, entries: &[i32]) -> Vec<u8> {
        tiny_elf_of(&[(addr, entries)])
    }

    /// An ELF file with one loaded data section for each (address, 32-bit
    /// words).
    fn tiny_elf_of(sections: &[(u64, &[i32])]) -> Vec<u8> {
        let names = b"\0.data\0.shstrtab\0";
        let mut elf = vec![0u8; 0x40];
        elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
        let mut placed = Vec::new();
        for (addr, entries) in sections {
            let data: Vec<u8> = entries.iter().flat_map(|e| e.to_le_bytes()).collect();
            placed.push((*addr, (elf.len() as u64, data.len() as u64)));
            elf.extend_from_slice(&data);
        }
        let names_at = (elf.len() as u64, names.len() as u64);
        elf.extend_from_slice(names);
        let table = elf.len() as u64;
        let mut header = |name: u32, kind: u32, flags: u64, addr: u64, at: (u64, u64)| {
            let mut h = [0u8; 0x40];
            h[..4].copy_from_slice(&name.to_le_bytes());
            h[4..8].copy_from_slice(&kind.to_le_bytes());
            h[8..16].copy_from_slice(&flags.to_le_bytes());
            h[0x10..0x18].copy_from_slice(&addr.to_le_bytes());
            h[0x18..0x20].copy_from_slice(&at.0.to_le_bytes());
            h[0x20..0x28].copy_from_slice(&at.1.to_le_bytes());
            elf.extend_from_slice(&h);
        };
        header(0, 0, 0, 0, (0, 0));
        for (addr, at) in &placed {
            header(1, 1, SHF_ALLOC | 1, *addr, *at);
        }
        header(7, 3, 0, 0, names_at);
        let count = placed.len() as u16 + 2;
        elf[0x28..0x30].copy_from_slice(&table.to_le_bytes());
        elf[0x3a..0x3c].copy_from_slice(&0x40u16.to_le_bytes());
        elf[0x3c..0x3e].copy_from_slice(&count.to_le_bytes());
        elf[0x3e..0x40].copy_from_slice(&(count - 1).to_le_bytes());
        elf
    }
    /// A kernel without the signed installer: the report's two sections
    /// about it say so and nothing fails. **Only** when no symbol of it is
    /// in the image: with any present, a missing entry is a failure as
    /// before, so an entry cannot go missing quietly.
    #[test]
    fn a_section_is_absent_only_when_its_symbols_are_absent_from_the_image() {
        // The whole kernel with the installer's three functions under
        // other names, and nothing else of it.
        let without = whole()
            .replace(CLOSURE_0, "kernel::other::a")
            .replace(CLOSURE_1, "kernel::other::b")
            .replace(INVENTORY, "kernel::other::c");
        let report = check(&without, &whole_sizes(), &none());
        assert!(report.failures.is_empty(), "{:#?}", report.failures);
        let said = |needle: &str| report.lines.iter().any(|l| l.contains(needle));
        assert!(said(
            "signature checks on the inference stack: not in this kernel"
        ));
        assert!(said("hashing (check_inventory): not in this kernel"));
        // The interrupt entries are bounded as ever.
        assert!(said("interrupt timer_isr_entry:"));

        // One symbol of the installer present, its entries missing.
        let stray = without.clone()
            + "
0000000000030000 <kernel::signed_install::something_else>:
   30000:\tretq
";
        let report = check(&stray, &whole_sizes(), &none());
        assert!(failed_with(
            &report,
            "expected the two signature-check entries on the inference stack, found 0"
        ));
        // One entry of the two.
        let one = whole().replace(CLOSURE_1, "kernel::other::b");
        let report = check(&one, &whole_sizes(), &none());
        assert!(failed_with(
            &report,
            "expected the two signature-check entries on the inference stack, found 1"
        ));
        // The verifier's crate present, `check_inventory` missing.
        let verifier = without
            + "
0000000000030000 <signed_manifest_core::verify::something>:
   30000:\tretq
";
        let report = check(&verifier, &whole_sizes(), &none());
        assert!(failed_with(
            &report,
            "expected one `check_inventory`, found 0"
        ));
        // Present and without a bound is a failure, never "absent".
        let unbounded = whole().replace(
            "   13000:\tretq",
            "   13000:\tcallq\t*%rax\n   13002:\tretq",
        );
        let report = check(&unbounded, &whole_sizes(), &none());
        assert!(failed_with(&report, "cannot be bounded"));
        assert!(
            !report
                .lines
                .iter()
                .any(|l| l.contains("not in this kernel"))
        );
    }

    /// `--chain`: everything a function reaches, panic paths included,
    /// with every reason the figure is not a bound.
    #[test]
    fn the_whole_chain_follows_panic_paths_and_says_why_it_is_no_bound() {
        let text = "\
0000000000001000 <entry>:
    1000:\tcallq\t0x2000 <core::panicking::panic_fmt>
    1005:\tud2

0000000000002000 <core::panicking::panic_fmt>:
    2000:\tcallq\t0x3000 <printer>
    2005:\tud2

0000000000003000 <printer>:
    3000:\tcallq\t0x4000 <leaf>
    3005:\tretq

0000000000004000 <leaf>:
    4000:\tretq
";
        let sizes = sizes(&[(0x1000, 16), (0x2000, 32), (0x3000, 64), (0x4000, 128)]);
        let graph = parse_disassembly(text);
        // The bound stops at the panic path; the whole chain does not.
        assert_eq!(graph.bound(0x1000, &sizes).unwrap().depth, 16);
        let whole = graph.whole_chain(0x1000, &sizes, &[]);
        assert_eq!(whole.depth, 16 + 8 + 32 + 8 + 64 + 8 + 128);
        assert_eq!(whole.chain.len(), 4);
        assert!(whole.indirect.is_empty() && whole.cycles.is_empty() && whole.no_frame.is_empty());
        // A callee left out by name.
        let pruned = graph.whole_chain(0x1000, &sizes, &["leaf".to_string()]);
        assert_eq!(pruned.depth, 16 + 8 + 32 + 8 + 64);
        // A pointer call, a cycle and a function with no frame are each
        // listed, and the figure is then not a bound.
        let open = text
            .replace("    3000:\tcallq\t0x4000 <leaf>", "    3000:\tcallq\t*%rax")
            .replace(
                "    4000:\tretq",
                "    4000:\tcallq\t0x1000 <entry>\n    4005:\tretq",
            )
            + "
0000000000005000 <asm>:
    5000:\tretq
";
        let open = open.replace("    2000:\tcallq\t0x3000 <printer>", "    2000:\tcallq\t0x3000 <printer>\n    2003:\tcallq\t0x4000 <leaf>\n    2004:\tcallq\t0x5000 <asm>");
        let graph = parse_disassembly(&open);
        let whole = graph.whole_chain(0x1000, &sizes, &[]);
        assert_eq!(whole.indirect.len(), 1, "{whole:?}");
        assert!(whole.cycles.contains("entry"), "{whole:?}");
        assert!(
            whole.no_frame.iter().any(|w| w.starts_with("asm ")),
            "{whole:?}"
        );
    }
    /// An exchange with `rsp` itself is a run-time move; an exchange with
    /// memory at an offset from `rsp` is not.
    #[test]
    fn an_exchange_with_stack_memory_moves_nothing() {
        let with =
            |line: &str| format!("0000000000001000 <f>:\n    1000:\t{line}\n    1004:\tretq\n");
        for moves in ["xchgq\t%rax, %rsp", "xchgq\t%rsp, %rax"] {
            let graph = parse_disassembly(&with(moves));
            assert_eq!(graph.functions[&0x1000].dynamic_rsp.len(), 1, "{moves}");
        }
        for stays in [
            "xchgq\t%rcx, 0x8(%rsp)",
            "xchgq\t%rcx, (%rsp)",
            "xchgq\t%rcx, (%rsp,%rax,8)",
        ] {
            let graph = parse_disassembly(&with(stays));
            assert!(graph.functions[&0x1000].dynamic_rsp.is_empty(), "{stays}");
        }
    }

    /// A kernel with no stack switch at all says so; one that has the
    /// switch's symbol and not its shape still fails.
    #[test]
    fn the_stack_switch_is_absent_only_when_its_symbol_is() {
        let switch = "kernel::mm::inference_stack::call_on_stack::<()>";
        // (The two installer entries are named after the switch too: a
        // kernel without the one has neither.)
        let gone = whole()
            .replace(CLOSURE_0, "kernel::other::a")
            .replace(CLOSURE_1, "kernel::other::b")
            .replace(INVENTORY, "kernel::other::c")
            .replace(switch, "kernel::other::plain")
            .replace(
            "   17000:\tmovq\t%rsp, %rax\n   17003:\tmovq\t%rsi, %rsp\n   17006:\tpushq\t%rax\n   17007:\tsubq\t$0x8, %rsp\n   1700b:\tcallq\t*%rdx\n",
            "",
        );
        let report = check(&gone, &whole_sizes(), &none());
        assert!(
            report
                .lines
                .iter()
                .any(|l| l.starts_with("stack switch: not in this kernel")),
            "{:#?}",
            report.lines
        );
        assert!(!failed_with(
            &report,
            "no stack switch of the accounted shape"
        ));
        // The symbol is there and the shape is not.
        let broken = whole().replace("   17006:\tpushq\t%rax\n", "   17006:\tnop\n");
        let report = check(&broken, &whole_sizes(), &none());
        assert!(failed_with(
            &report,
            "no stack switch of the accounted shape"
        ));
    }
}
