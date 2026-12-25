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

## 9. Measured, 2026-12-25 (local runs, scratch tree, nothing pushed as code)

**First line: ring 3 can get a non-canonical address into a syscall's return frame on `main`, and nothing
refuses it. Under QEMU the machine survives (the process is killed). On real Intel hardware the processor's
documented behaviour is a fault in ring 0 at the `iretq`, on the user GS, which this kernel treats as fatal:
a halt of the machine by a ring-3 program. That last step is not demonstrated: this environment has no
hardware virtualisation, and QEMU's emulation does not make the check.** Who can do it: whoever supplies a
program image the system runs (the route is the program loader, not a syscall argument).

Scratch: `main` at `12f34fa78` plus a print of CR4 in `per_cpu::init_cpu` and a hand-built program in the
`ring3_fault_gp` scenario's harness. 4 CPUs, OVMF and Limine as the gate uses them.

### 9.1 The two CR4 bits, as the kernel finds and leaves them

The kernel changes neither, so one read is both.

| QEMU CPU model | CR4 on every CPU (boot CPU and 3 APs) | MCE | FSGSBASE | CPU supports FSGSBASE |
|---|---|---|---|---|
| the gate's (`qemu64,+rdrand,+smep,+smap`) | `0x300620` | **0** | **0** | no |
| `-cpu max` | `0x340620` | **0** | **0** | yes |

So under OVMF and Limine in QEMU: **the machine-check handler never runs** (a machine check would shut the
CPU down), and **ring 3 has no `wrgsbase`**, so the user GS base is 0. Section 3's table is not live there.
This says nothing certain about real firmware (the Zenbook's, the Lenovo's): the kernel still takes what it
is handed.

**Userland use of `rdfsbase` / `wrfsbase` / `rdgsbase` / `wrgsbase`: none found.** No occurrence of those
names or their intrinsics in any source, assembly or target file in the tree, vendored code included; and
none in the disassembly of the 14 userland programs that were built in my trees. That is not every userland
program (the browser was not built here); the source scan covers them.

### 9.2 The return frame, route by route

| Route | Result | Where |
|---|---|---|
| Thread entry point (`SYS_THREAD_CREATE`, both forms) | Refused, `EFAULT`, when the entry is 0 or at or above 2^47 | `syscall.rs:8857`, `:8926` |
| A spawned program's entry (`e_entry`) | Refused unless inside a loaded segment, and every segment must end at or below 2^47 | `loader/elf.rs:172` to `:176`, `:255` to `:262` |
| A spawn with a chosen entry | No such route: `SYS_SPAWN` takes a program's name, not an address | `syscall.rs:2111` |
| A signal-style or upcall return | None in the tree. The `iretq` sites are the timer's and the device stubs' (frames the CPU pushed), the syscall exit, and the two first-entry trampolines (frames built from the validated entries above) | `timer.rs:198`, `:329`; `idt.rs:206`, `:610`; `syscall.rs:1009`, `:1112`; `context.rs:315`, `:470` |
| SYSRET | Not used: every return to ring 3 is `iretq`, so the classic SYSRET fault on the user stack does not exist here | |
| The FS base (`SYS_THREAD_SET_TLS`) | Refused at or above 2^47, so the MSR write cannot fault | `syscall.rs:9111` |
| **A `syscall` instruction in the last two bytes of the user half** | **Not refused.** SYSCALL saves the address of the next instruction, which is 2^47 itself: non-canonical. The entry pushes it as the return address and the exit `iretq`s to it | `syscall.rs:931` (the push), `:1009` |

**The last row, run:** a program with one segment, the page `0x7fff_ffff_f000` to 2^47, executable, its last
two bytes `syscall`. The loader accepted it (its check allows a segment that ends exactly at 2^47); the
process ran; the syscall returned; the log shows

`proc: ring-3 #PF pid=1 rip=0x0000800000000000 ... fault-killing process, exit 139`

on both CPU models. That is QEMU completing the `iretq` and then faulting in ring 3. The Intel SDM's
description of IRET in 64-bit mode is a general-protection fault when the return address is not canonical,
raised before the change of privilege: in ring 0, after the exit `swapgs`. Here that is `general_protection`
with a ring-0 frame: no swap, `fatal_kernel_trap`, a halt (section 4). AMD's behaviour for IRET I have not
confirmed from its manual. **To prove this wrong or right:** the same program under hardware virtualisation
(a KVM-backed runner) or on a real machine. I have neither here.

(A ring-3 thread that simply runs off the end of that page faults in ring 3 and is killed; no return frame is
involved.)

## 10. Two small PRs, proposed, not built

### 10.1 "The kernel owns CR4.MCE and CR4.FSGSBASE"

- **FSGSBASE: cleared, on every CPU**, where OSXSAVE is cleared today (`arch/x86_64/mod.rs:170` on). Why:
  nothing in userland uses it; with it clear the user GS base is always 0, which is what the unswapped fatal
  paths quietly rely on; setting it would first need every handler that can run on the user GS (the NMI, the
  machine check, the double fault) to load its own GS base.
- **MCE: cleared for now, on every CPU, and set by OT-134's rung R4.** With it clear a machine check shuts
  the CPU down without a word, which is poor; with it set and no stack of its own the handler is section
  3's table. So this PR pins the safe value on every firmware, and the PR that gives the handler its IST
  stack and its GS rule sets the bit in the same change, which is then the first time a machine check is
  reported by name.
- **Boot-log line**, once per CPU with the rest of the CPU line: what the firmware handed over and what the
  kernel set (`cpu: CR4 as found MCE=1 FSGSBASE=0; set MCE=0 FSGSBASE=0`).
- **Kill-switch:** a feature that leaves both bits as found; product kernel text equal to `main`'s with it
  on, shown as #262 and #268 show theirs.
- **Scenario,** under `-cpu max` (the model that has FSGSBASE): a test hook sets both bits before the
  kernel's CPU init on the boot CPU and on each AP, standing in for a firmware that left them set; then a
  census of every CPU requires both clear (as `xsave_area_over_cap` does for OSXSAVE); and a ring-3 program
  that executes `wrgsbase` is killed with an invalid-opcode fault. With the kill-switch the census fails.
- **Tier:** it touches the CPU's bring-up, so full-alone.

### 10.2 "No executable byte at the top of the user half"

- **The root:** the user half ends one page short for anything ring 3 can execute. The loader refuses a
  segment that ends above `0x7fff_ffff_f000` (`loader/elf.rs:172`; a new error name, not
  `SegmentInKernelHalf`). Then no instruction can end at 2^47, and SYSCALL can never save 2^47. Linux draws
  the same line for the same reason (its user address limit stops a page below the canonical boundary).
  The thread-entry checks (`syscall.rs:8857`, `:8926`) take the same limit for consistency; they are not a
  route by themselves. `SYS_VM_MAP` places its mappings below `0x7000_0000_0000` (`mm/pmap.rs:101`), and the
  stack tops out at `0x7fff_ffff_f000` (`process.rs:4622`), so nothing else reaches that page today.
- **The belt:** in the syscall path, a return address at or above 2^47 never reaches `iretq`: the process
  is killed as for a ring-3 fault. One compare on the saved frame in `syscall_dispatch`'s caller. It costs
  two instructions a syscall and it is what holds if a later mapping route forgets the limit.
- **Scenario:** this note's program: the spawn is refused by name; a second leg, with a test hook that maps
  the page past the loader, makes the syscall and requires the process killed by the belt (the kernel's own
  line, not QEMU's ring-3 fault), with the machine alive and a second process then running. Kill-switch for
  each half; with both off the log shows today's line.
- **What the gate cannot show:** the real fault at `iretq`. Under emulation both the old and the new kernel
  survive; the scenario proves the refusal and the belt, not the hardware behaviour they prevent.
- **Tier:** the loader and the syscall path: full tier; the belt touches `syscall.rs`, which the plan may
  class as core.

## 11. Since section 10 (2026-12-25)

- **10.2 is built:** PR #270, `claude/user-top-page-guard`. The loader refuses a segment in the last page below
  2^47, the thread-entry checks use the same limit, and every path back to ring 3 refuses a return address at
  or above 2^47. The vendor manuals' statements for IRET are not quoted there: both hosts are refused by this
  session's network policy.
- **10.1 waits**, at the PM's word, until the OT-134 note's amendment is reviewed, because the machine-check
  bit interlocks with OT-134's rung R4. Its backlog row, as text for `docs/BACKLOG.md` (the number is the
  PM's):

| # | What the owner gets | Needs first | Asked | State |
|---|---|---|---|---|
| B-36 | **The kernel decides two processor settings itself instead of inheriting them from the firmware.** `CR4.FSGSBASE` (whether programs may set their own GS base) is cleared on every CPU: nothing we ship uses it, and the kernel's fatal-error paths rely on a program's GS base being zero. `CR4.MCE` (whether a hardware machine check calls our handler or just stops the CPU) is cleared for now, and set by the change that gives that handler its own stack (OT-134 R4), which is the first time a machine check would be reported by name. Under QEMU both are already clear as handed over (measured 2026-12-25 on the boot CPU and three others, two CPU models); real firmware is not measured, and today the kernel takes whatever it is given. With a boot-log line per CPU (as found, as set), a kill-switch, and a scenario that sets both bits before CPU init and requires them cleared. | OT-134's amended note reviewed (R4 sets `CR4.MCE`); nothing else. | Seat Q's SYSCALL-window note, sections 9 and 10.1, 2026-12-25 | Not started |
