<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: the SYSCALL window, the machine check and the NMI (finding, no code)

**First line, as asked: this is not a write primitive ring 3 can trigger on `main`.** Ring 3 can prepare it (it
chooses the stack pointer the kernel is still holding for three instructions of every syscall), but the write
happens only if an uncorrected hardware error (a machine check) is delivered inside those three instructions,
and ring 3 has no way to cause one. When it does happen, the CPU that took it halts. What ring 3 gains from
the coincidence is described in section 3; it is real, and worth closing, but it needs a hardware fault to
fire.

Seat Q, 2026-12-25. Read from the code on `main` at `a3c84cb64`; nothing was run. Section 6 says what would
prove this wrong. Two premises are **not checked** and matter (section 5): the values of `CR4.MCE` and
`CR4.FSGSBASE` the firmware and bootloader hand over, neither of which the kernel sets or clears.

## 1. The window

`syscall_entry` (`kernel/src/arch/x86_64/syscall.rs:920` and `:1019`, the two FPU variants; the first three
instructions are the same):

| At the instruction | CPL | `rsp` | GS base | Interrupts |
|---|---|---|---|---|
| `swapgs` (`:922`, `:1021`), not yet run | 0 | **ring 3's** | **ring 3's** | off (SFMASK clears IF, `:766`) |
| `mov gs:[8], rsp` (`:923`, `:1022`) | 0 | **ring 3's** | kernel's | off |
| `mov rsp, gs:[0]` (`:924`, `:1023`) | 0 | **ring 3's** | kernel's | off |
| everything after | 0 | kernel stack | kernel's | off, then as the syscall sets |

And on the way out (`:1002` to `:1008`, `:1105` to `:1111`): after `cli`, the exit `swapgs`, then `iretq`.

| At the instruction | CPL | `rsp` | GS base |
|---|---|---|---|
| `iretq` (`syscall_exit_iretq`) | 0 | kernel stack (the return frame) | **ring 3's** |

SYSCALL does not load `rsp` and does not swap GS; that is the instruction's design, and it is why every
kernel has this window. A maskable interrupt cannot arrive in it: IF is clear on entry, and CP-50 closed the
exit side with the `cli`. Two things can: the non-maskable interrupt and the machine check. (So can any
exception raised by one of these instructions themselves; none of the entry three can fault with a sane
per-CPU block, and a faulting `iretq` is the neighbouring case in section 4.)

**What ring 3 controls.** `rsp`: any 64-bit value, set before the `syscall` instruction; no instruction in the
window checks it. The general registers other than `rcx` and `r11`: still ring 3's values in the entry
window. The GS base: **zero**, and not ring 3's to choose, as long as `CR4.FSGSBASE` is clear:
`IA32_KERNEL_GS_BASE` is written once, to 0, in `per_cpu.rs:229`; no syscall sets it; and `wrgsbase` raises
`#UD` in ring 3 when that bit is clear. The kernel never sets the bit (`arch/x86_64/mod.rs:170` to `:199`
sets and clears named CR4 bits and that is not one of them), and never clears it either.

## 2. What each handler does with `rsp` and GS today

### 2.1 The machine check (vector 18)

- **Stack: none of its own.** `idt.rs:291` installs it with no stack index (the double fault and the NMI get
  theirs at `:298` and `:300`). So at CPL 0 the CPU pushes its 40-byte frame at the current `rsp`, aligned
  down to 16, and the handler runs below that.
- **Handler:** the exception shim (flags mask, then a jump), then `machine_check` (`idt.rs:1167`), an
  `x86-interrupt` function, so its prologue saves the general registers and xmm0 to xmm15 on that stack; then
  `fatal_kernel_trap` (`:804`). In a product build that is `panic!` (`:822`): `on_panic` (`panic.rs:28`) takes
  the screen and the serial port without waiting, prints, calls `log::panic_flush` (one bounded attempt to
  write the panic to the log sink), draws the bar, and halts this CPU. Nothing stops the other CPUs.
- **GS: no swap anywhere on this path** (the exception shims do not swap; only `page_fault` does, for a
  ring-3 fault). The path reads per-CPU state through GS in at least one place: `current_cpu_id()`
  (`gs:[24]`, `per_cpu.rs:155`) in the log's block sink (`log/block_sink.rs:698`).
- **Whether it runs at all** depends on `CR4.MCE`. With the bit clear a machine check does not call the
  handler: the CPU shuts down. The kernel does not set it. See section 5.

### 2.2 The non-maskable interrupt (vector 2)

- **Stack: its own, always.** IST slot 1 (`idt.rs:300`, `gdt.rs:17`). The CPU loads that stack whatever
  `rsp` was, so ring 3's `rsp` is never written to. It is saved in the frame and only printed.
- **Handler:** `nmi` (`idt.rs:1421`): `cpu_stop::park_from_nmi()` (with `power-stop-cpus`), then `dump` (a
  serial print), then `halt_forever`. It never returns.
- **GS: no swap.** `park_from_nmi` (`cpu_stop.rs:151`) was written not to need GS: it reads two globals and
  finds its CPU from the local APIC's id (`apic.rs:240`), not from the per-CPU block. `dump` is
  `serial_println!`; I found no GS read in `drivers/console/serial.rs`, but did not trace every path the
  print can take in every build (the console mirror, the log tee).
- **Who sends one:** the kernel itself, to a CPU that did not take the stop IPI during a shutdown
  (`cpu_stop.rs:107`), and hardware. Ring 3 cannot send one.

## 3. What ring 3 can and cannot cause on `main`

"MC" below means: a machine check is delivered while that CPU is at one of the three entry instructions, and
`CR4.MCE` is set. Ring 3 cannot make that happen. It can only make its own share of the window as large as
possible (a tight loop of syscalls) and choose `rsp` each time.

| Ring 3 sets `rsp` to | With MC in the entry window | Result |
|---|---|---|
| a **kernel address** that is mapped and writable | The CPU writes the 40-byte frame there (SS, ring 3's `rsp`, flags, CS, a `syscall_entry` address). Then the handler's prologue saves the registers below it, **most of which still hold ring 3's values**, and the panic path's frames follow, some kilobytes in all | **A write to a chosen kernel address, partly of chosen values.** That CPU then halts. The other CPUs keep running on the damaged memory until something stops them; the panic path itself goes on to use that memory and to write the log sink |
| a **user address**, CPU has SMAP (every target we have named has) | The frame push is a supervisor write to a user page: it faults, the fault cannot be pushed either, and the double fault arrives on its own stack | Halt, named as a double fault. Nothing written |
| a **user address**, CPU has no SMAP | The frame and the whole handler run on user memory. Another thread of the same process, on another CPU, can rewrite that stack while the handler runs, return addresses included | **Kernel control flow from ring 3**, on such a CPU, for as long as the handler takes to halt |
| unmapped or non-canonical | The push faults; double fault on its own stack | Halt, named. Nothing written |

Without the coincidence: **nothing.** No instruction in the window dereferences `rsp`; `mov gs:[8], rsp`
stores it in the per-CPU scratch and the next instruction replaces it.

**The NMI in the same window: nothing through the stack** (2.2). Through GS, at the first instruction and at
the exit `iretq`: if any print path reads per-CPU state, it reads at address 24 (the GS base is 0), faults in
ring 0, and the fault handler takes the fatal path: a halt, which is what the NMI handler does anyway. Not a
write, and not a chosen address, **while the GS base stays 0**.

**If `CR4.FSGSBASE` is set on some machine** (not checked), ring 3 chooses the GS base, and the first entry
instruction and the exit `iretq` become worse for both handlers: per-CPU reads come from memory ring 3 named
(readable kernel memory included), and anything those paths **write** through GS (none found, not
exhaustively searched) would be a write there. That again needs the NMI or the machine check to arrive in
the window.

**Cannot, in any case:** trigger either event; survive it (both handlers halt the CPU); or reach this from a
maskable interrupt.

## 4. Next to it, not the same thing

Any exception raised **by** the exit `iretq` (a bad return frame) arrives at CPL 0 with ring 3's GS and takes
the same unswapped fatal path. That one would be triggerable by ring 3 if ring 3 could put a non-canonical
address or a bad selector into a return frame, and its result would be a halt of the machine: a denial of
service, not a write. I did not check every path that builds a return frame (thread and process entry
points, any future signal return). It deserves its own check: one scenario that asks for a thread whose entry
address is non-canonical and requires the request to be refused, not the machine to stop.

## 5. The two premises nobody has checked

1. **`CR4.MCE`.** If the firmware and Limine leave it clear, the handler never runs on `main`, section 3's
   table is moot, and a machine check simply stops the CPU (and with it, in practice, the machine). If they
   leave it set, the table applies. UEFI firmware commonly sets it. One line in the boot log settles it per
   machine.
2. **`CR4.FSGSBASE`.** If it is left set, ring 3 has `wrgsbase` and the "GS base is 0" statements above are
   false. The kernel should own both bits either way, as it already owns OSXSAVE, SMEP and SMAP ("not left
   to the firmware or the bootloader", `mod.rs:176`).

## 6. What would prove this wrong

- **"Ring 3 cannot trigger it"** is wrong if ring 3 can cause a machine check or an NMI. Known ways to look
  for: a syscall or a driver path that lets ring 3 make the kernel send the stop NMI to a CPU of its choosing
  at a time of its choosing (the shutdown path sends it only to CPUs that did not take the stop IPI); a
  device ring 3 can drive into raising SERR or a hardware watchdog NMI; on real silicon, a machine check
  provoked from ring 3 (undervolting interfaces, a fault-injection MSR left open: ring 3 has no MSR access
  here).
- **"The handler runs on ring 3's `rsp`"** is tested directly: under QEMU, stop a CPU at `syscall_entry`'s
  second instruction with `rsp` set to a marked kernel address, inject a machine check from the monitor
  (`mce`), and read the marked memory. If it is unchanged with `CR4.MCE` set, this note is wrong. The
  scenario form: a test hook that raises vector 18 by `int 18` at that instruction (as
  `syscall_exit_irq_window` places an interrupt in the exit window).
- **"The GS base is 0 in ring 3"** is wrong if `CR4.FSGSBASE` is set (read CR4 at boot) or if some path
  writes `IA32_KERNEL_GS_BASE` (I found one writer, `per_cpu.rs:229`).
- **"The NMI path writes nothing through GS"** is wrong if any print or log path under `dump` writes a
  per-CPU field. A test: NMI at the exit `iretq` with the user GS base pointing at a marked page (set by the
  harness), then compare the page.

## 7. What OT-134 closes, and what is left

**Closed by OT-134's machine-check stack (its rung R4):** the whole stack column of section 3. With an IST
slot the CPU loads the machine check's own stack on every delivery, as it does for the NMI, and ring 3's
`rsp` is only a number in the frame. R4 is independent of the rest of OT-134 and can go first.

**Not closed by a stack alone: GS, for both handlers.** OT-134's note says the machine-check handler takes
its CPU index from the top of its own stack. That is not enough by itself, because the panic path below it
reads GS. Both handlers never return, so the fix is the simple one: **first thing in each, set the GS base
to this CPU's per-CPU block, unconditionally** (the address stored at the top of that handler's IST stack
when the stack is set up; one `wrmsr`), before any print. No "was it kernel or user" decision is needed on a
path that never goes back. FreeBSD keeps the per-CPU pointer at the top of these stacks for this reason; a
handler that does return (Linux's) has to save and restore the base instead.

**Left for the NMI specifically:**

1. The GS rule above (it has the stack already).
2. If the NMI is ever made to return (a profiler, a watchdog pet), it needs the save-and-restore form, and
   the nested-NMI problem (an `iretq` inside the handler re-enables NMIs) comes with it. Not today's code.
3. The double fault handler is on its own stack and never returns; it has the same GS exposure (a double
   fault raised in the window) and should take the same first instruction.

**Left for both, small and separate:** the kernel sets `CR4.MCE` and clears or owns `CR4.FSGSBASE` itself,
and prints both at boot (section 5); the `iretq` check of section 4.

**Order suggested:** (1) the boot line that prints the two CR4 bits, on every machine we have: it decides how
much of section 3 is live today; (2) R4 with the GS rule, for the machine check, the NMI and the double
fault together; (3) the scenario of section 6.

## 8. Backlog rows, as asked (text for `docs/BACKLOG.md`; numbers the PM's)

| # | What the owner gets | Needs first | Asked | State |
|---|---|---|---|---|
| B-34 | **The timer keeps working correctly when more than one CPU takes timer interrupts.** Today the timer's entry code parks two registers in one slot shared by every CPU (`TIMER_SCRATCH`, `kernel/src/arch/x86_64/timer.rs:53`; its header says it is only safe with one ticking CPU). Only the boot CPU ticks today. The moment a second CPU does, two timer interrupts at once corrupt each other's registers. The fix is to push them on the timer's own entry stack, which is per CPU. | Nothing; it is rewritten anyway by OT-134's timer rung (R2). Must land before any change that starts a timer on a second CPU. | Seat Q's OT-134 note, 2026-12-25 | Not started |
| B-35 | **A stack overrun in a fatal-error handler stops the machine by name and damages nothing else.** The per-CPU stacks for the double fault, the NMI and the timer entry (and the machine check's, once OT-134 adds it) are fixed arrays placed side by side (`IST_STACKS`, `kernel/src/arch/x86_64/gdt.rs:93`), with nothing unmapped between them, so an overrun of one writes into its neighbour. Not seen to happen. They need an unmapped page under each. | OT-135 (guard pages under kernel stacks), which builds the allocator for guarded stacks; the stacks must exist before memory management is up, so the boot CPU's need a hand-over from the static ones. | Seat Q's OT-134 note, 2026-12-25 | Not started |
