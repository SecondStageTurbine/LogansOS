<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: OT-134, a per-CPU interrupt stack and a machine-check stack (design, no code)

Seat Q, 2026-12-25. Ordered by the PM after J.c.'s decision: "yes, go with the interrupt stack and guard pages
as follow-on." OT-135 (guard pages under kernel thread stacks) follows this and is not designed here.
Every line number is on `main` at `a3c84cb64`.

**Amended after relay 1045** (the design review of this note at `a01992cb8`): the stack hop and the separation
of deciding from switching stand; **section 17 supersedes** what sections 3.2, 4, 5, 7, 8, 11, 13 and 14 say (and **section 18**, after relay 1049, supersedes section 17's rung
table, its prerequisite rung and its fatal-chain placement)
about nested arrivals, what handler bodies may do, the assertion, the entry census, the guard report, the
machine check's entry, bring-up, the residual bound and the rung order. Where an earlier section and section
17 disagree, section 17 is the design. Plain errors of fact are corrected in place and marked.

## 1. What is wrong today, in three facts

1. **A maskable interrupt runs its whole handler on whatever kernel stack it interrupted.** A device or IPI
   vector has no stack of its own: the CPU pushes its frame on the interrupted stack and the stub
   (`swapgs_irq_entry`, `kernel/src/arch/x86_64/idt.rs`) saves registers and the extended state there and calls
   the body there. The timer enters on its own stack (IST slot 2) and then deliberately moves to the interrupted
   stack before it saves anything (`timer.rs:208` to `:296`), so that a preemption inside the handler leaves
   the thread's saved state on the thread's own stack.
2. **Those handlers have no depth bound.** `cargo xtask stack-depth` lists them: the timer (its handler runs the
   scheduler, which reaps, frees and logs), the reschedule IPI, AHCI, and in the product image xHCI and
   I2C-HID. The interrupted stack is a 32 KiB heap box with nothing unmapped below it, or the inference stack.
3. **It has happened.** Seat L saw the usb-ports thread at 33,440 bytes: a timer frame landed in a scheduler
   lock and a CPU spun for ever (PR #265; PR #268 adds the after-the-fact canary).

The machine check has the same shape and a worse corner: its IDT entry has no stack of its own (`idt.rs:291`),
so it runs on the interrupted stack, **whatever that is**. Between `syscall_entry` (`syscall.rs:920` and `:1019`, its two variants) and the
instruction that loads the kernel stack (`mov rsp, gs:[0]`, `:924` and `:1023`) the CPU is in ring 0 on the
**user's** stack pointer with interrupts off. A maskable interrupt cannot arrive there; a machine check can,
and its handler would then run on a stack ring 3 chose. The non-maskable interrupt already has its own stack
for exactly this reason (`idt.rs:300`); the machine check does not.

## 2. The design in one paragraph

Each CPU gets an **interrupt stack**: a fresh mapping with unmapped space below it. Every maskable entry saves
the interrupted context **on the interrupted stack**, as today (a fixed, small frame), then moves to the
interrupt stack and runs its handler body there. **No context switch ever happens on the interrupt stack.** A
body that wants one (the timer's preemption, a forced exit) says so in its return value; the stub moves back
to the interrupted stack first, and the switch happens there, through code that is already small and bounded.
The machine check gets an IST slot and stack of its own. What an interrupt can add to the stack it interrupts
becomes a fixed number the checker can prove; the unbounded part of each handler moves to a stack that has a
guard.

## 3. Where the switch happens

### 3.1 The stub's shape (all maskable entries)

In order, with interrupts off throughout (every entry is an interrupt gate):

1. **Entry, on the interrupted stack.** As today: the swapgs decision by the saved CS, the registers, the
   flags mask (CP-39, CP-40), the frame anchor, the 64-byte alignment, the extended-state area, the kernel's
   MXCSR (CP-41). For the timer this is preceded, as today, by its entry on IST 2 and the copy of its five-word
   frame to the interrupted stack. **This is the interrupted context's resumable state and it stays on the
   stack it belongs to.** Size: the checker's existing accounts, 1,071 B for the timer and 1,095 B for the
   others (with the 832-byte area).
2. **Hop.** If this CPU's interrupt stack exists and is not in use: mark it in use, store the current stack
   pointer at the top of the interrupt stack, load the interrupt stack's top into `rsp`. Otherwise (3.2) stay.
3. **Body**, a SysV call as today, on whichever stack step 2 chose. It returns an **action**: none; preempt
   (with the switch already decided, 4); or exit the current thread.
4. **Hop back.** `pop rsp` from the top of the interrupt stack (the value step 2 stored), clear the in-use
   mark. The interrupt stack is empty again.
5. **Act**, on the interrupted stack, if the action is not "none" (section 4).
6. **Return**, as today: restore the extended state, the registers, swapgs by the saved CS, `iretq`.

Two per-CPU words are added, at fixed offsets because the stubs read them from assembly (as they do
`kernel_rsp` at offset 0): `irq_stack_top` and `irq_in_use`. The mark is set **before** the stack pointer is
loaded and cleared **after** it is restored, with interrupts off at both, so no instant exists at which the
stack is in use and unmarked.

### 3.2 A nested arrival, and before the stack exists

The stub does **not** hop, and runs its body directly below the frame it just saved, when either holds:

- **`irq_in_use` is set**: the arrival interrupted code that was already on the interrupt stack. Its saved
  state is then on the interrupt stack, below the outer handler's frames. It never requests a context switch:
  the action of a nested arrival is ignored except for "none" (asserted), and the outer exit decides.
- **`irq_stack_top` is zero**: this CPU has no interrupt stack yet. That is the boot CPU between
  `arch::enable_interrupts()` (`main.rs:776`) and the allocation after `mm::init` (`main.rs:824`), and nothing
  else. It is exactly today's behaviour.

No maskable interrupt nests today: every entry is an interrupt gate and the bodies restore the saved interrupt
state, they do not enable. The nested rule exists so that a body which one day does enable (or a bug that
does) lands on a stack with a guard and a defined rule, and not in a second hop that would reset `rsp` to the
top and overwrite the outer handler's frames. That overwrite is the reason the interrupt stack is switched to
by software and is **not** an IST slot (section 9, trap 1).

### 3.3 Entry from ring 3

The same shape. The interrupted stack is then the thread's kernel stack from its top, empty, so step 1 writes
at its top. Linux does not hop in this case, because an empty task stack is as good as any; this design hops
anyway, for two reasons: the handler body then always has the guard under it, whichever ring was interrupted,
and the stub has one path, not two.

## 4. The scheduler path

### 4.1 What exists already

The scheduler already separates deciding from switching. `rotate` (`scheduler.rs:999`) picks the next thread,
makes it current under the scheduler lock, and returns `Option<SwitchParams>`: plain values. `switch_context`
(`:1266`) then performs the switch. `yield_now_recording` (`:1445`) is those two calls inside
`without_interrupts`. Measured by the depth check on the current kernels: `switch_context` and its two
variants are **80 to 96 bytes**, bounded, in the dev build; the assembly `context_switch` under them is 56. The
unbounded part is the decision: in the dev build `rotate_compute` reaches the reaper, the allocator and the
log; in the product build `rotate` is bounded (312 B) and the tick's expiry handlers are what is not.

### 4.2 The change

- The timer's body runs on the interrupt stack: EOI, the tick's expiry handlers, `on_tick`. Where `on_tick`
  today calls `yield_now_recording(TimerPreemption)`, it calls `rotate` and **returns the `SwitchParams`** to
  the stub as the "preempt" action (in the per-CPU block, read back by the stub; the value does not live on
  the interrupt stack past the hop back).
- The stub hops back (3.1, step 4). The interrupt stack is empty.
- On the interrupted stack, the stub calls a small function that does what the tail of `yield_now_recording`
  does: the two counters and `switch_context(params)`.

**Which stack a preempted thread's saved state lives on: its own**, always. From the top of the interrupted
stack downward it is: the interrupt frame (40 B: the CPU pushes five words for a vector with no error code; corrected, relay 1045), fifteen registers and the anchor, the
extended-state area, the return address into the stub, `switch_context`'s frame, and the six callee-saved
registers `context_switch` pushes. `Thread::rsp` points at the last of those, inside the thread's own stack.
That is the same picture as today, less the handler's frames that used to sit between the stub and the
switch.

**Why a thread never resumes on a stack another CPU's interrupt is using:** because nothing of a suspended
thread is ever on an interrupt stack. The invariant is: **`irq_in_use` is clear at every context switch.** It
is true by construction (the only switch an interrupt causes is in step 5, after step 4 cleared the mark),
and it is asserted in `switch_context` itself, in every build, so a future body that switches on the interrupt
stack stops the machine by name on its first run. This is the one new cross-cutting invariant; its guard is
that assertion and the scenario in 11.5.

**Between `rotate` and `switch_context`.** `rotate` has already made the next thread current when it returns;
until `switch_context` runs, this CPU is executing the previous thread's context with the next thread's
identity published. That window exists today (the two calls are adjacent). This design widens it by the hop
back: a `pop rsp`, a store, a call. The rule that makes it safe is unchanged and must be kept: interrupts stay
off, and nothing in the window takes a lock, allocates, or reads "the current thread". The stub is assembly
and does none of those.

### 4.3 Migration of a thread preempted in an interrupt

A thread preempted on CPU A can be taken by CPU B. It resumes inside `context_switch`, returns through
`switch_context` into the stub's step 6, restores its extended state from its own stack, pops its registers,
decides swapgs from its own saved CS, and `iretq`s. Step 6 reads nothing per-CPU. CPU A's `irq_in_use` was
cleared on CPU A before the switch; CPU B never touches CPU A's interrupt stack. The existing migration
scenarios (`smp_cross_cpu_migration_reap`, `xsave_ymm_context_switch`) cover the resumption; 11.3 adds the
assertion that the saved stack pointer of a preempted thread lies in its own stack.

### 4.4 The exits

Two things in the timer's body, and one in the reschedule IPI's, **end the current thread** when ring 3 was
interrupted: `process::retire_current_if_dying`, `exit_current_if_force_killed` (`scheduler.rs:2000`) and
`reschedule_ipi_body` (`idt.rs:1182`). They switch away and never come back. They become the "exit" action:
the body returns it, the stub hops back, and the exit runs on the thread's kernel stack, which is empty
because ring 3 was interrupted. Their chain is unbounded (the reaper's side of an exit), but it starts from
the top of an empty stack and is charged to no interrupted kernel work. It is the same chain a `SYS_EXIT`
runs.

## 5. Every maskable entry

| Entry | Body today | On the interrupt stack | Action it can return |
|---|---|---|---|
| `timer_isr_entry` (vector 32, IST 2 then the interrupted stack) | EOI, tick expiry, forced exits from ring 3, `on_tick` | all of it | none, preempt, exit |
| `reschedule_ipi_entry` | EOI; from ring 3, exit if killed | EOI and the test | none, exit |
| `tlb_shootdown_ipi_entry` | invalidate, acknowledge | all of it | none |
| `ahci_`, `nvme_`, `virtio_blk_`, `virtio_accel_`, `xhci_msi_interrupt_entry` | the driver's handler | all of it | none |
| `i8042_interrupt_entry`, `i2c_hid_interrupt_entry` | the driver's handler | all of it | none |
| `spurious_interrupt_entry` | nothing | all of it | none |
| the test vector of `irq_xmm_preserve` | a register clobber | all of it | none |

`virtio_blk`, `virtio_accel` and (in the dev build) `xhci` stubs are in the image and not installed unless
their feature is on; they take the same macro. All of them are generated by `swapgs_irq_entry`, so the change
is one macro and the timer's own stub.

The reschedule IPI stays EOI-only for a ring-0 source (CP-21). With an action in the return value, making it
reschedule a busy CPU becomes a small change, but it is a scheduling-policy change and is **not** part of
OT-134.

## 6. What does not change

- **`syscall_entry`.** It loads the thread's kernel stack from the top and runs the syscall there. An
  interrupt during a syscall saves its fixed frame on that stack and hops, like any other.
- **Exceptions** (vectors below 32, other than the machine check). They run on the interrupted stack and in
  ring 0 they are fatal. A fault taken while on the interrupt stack is a fault in a handler and is fatal the
  same way. The double fault and the non-maskable interrupt keep their IST stacks.
- **The inference stack.** An interrupt while a thread is on it saves its fixed frame on the inference stack
  and hops. That frame is what OT-129 2b.3's reserve then is.
- **PR #268's canary.** Its failure path uses the timer's IST stack, which this design leaves as it is.
- **I-14(a).** No interrupt path takes a governance lock today and none is added. The stub takes no lock.

One thing in the timer's stub is repaired on the way, because the stub is rewritten anyway: it saves `r10` and
`r11` in a **global** scratch pair (`TIMER_SCRATCH`, `timer.rs:53`), which is only safe while one CPU takes
timer interrupts (its header says so, `:24`). On the IST stack it has just entered on, it can push them
instead. This is recorded as a latent trap whether or not OT-134 is built: the moment a second CPU ticks, that
scratch is a race.

## 7. The stack itself

### 7.1 Allocation and the guard

A dedicated virtual range, as the inference stack has (`mm/inference_stack.rs`): per CPU, an unmapped extent
below, the mapped stack, and an unmapped page above. Mapped once, globally, with 4 KiB pages; never unmapped,
so no shootdown ever concerns it. The pattern, the placement checks and the host tests for the layout are the
inference stack's.

- **Extent below: 1 MiB**, address space only. The rule is the inference stack's: the kernel has no stack
  probes, so the unmapped extent must exceed the largest gap between two stack accesses, and the largest frame
  in the image is 51,832 B.
- **The double-fault handler names it**, as it names the inference stack: `interrupt stack overflow cpu=N
  guard=low`.
- **A canary** in its lowest 64 bytes, checked when the stack is left (step 4), for the overflow that skips
  nothing but stops short of the guard.

### 7.2 Size, and what the checker can prove on it

**64 KiB per CPU** (16 pages), proposed; to be confirmed by measurement in the first rung, in both code
generations. The reasoning:

- Everything that runs on it today runs in whatever is left of a 32 KiB thread stack. 64 KiB is twice a whole
  thread stack with nothing else on it.
- The bodies the checker **can** bound are small: at most 584 B (the shootdown, dev build), 72 to 408 B for the
  device handlers it bounds.
- The bodies it cannot bound have no proven number on any stack. On this one an overflow is a named halt on
  the guard and not heap corruption. The first rung records the high-water mark per entry by a fill scan, as
  the inference stack does.

What the checker will prove **for each entry on the interrupt stack**: the same per-entry bound it computes
today for the body, against 64 KiB less the canary. For the entries on today's unbounded list it will say "no
bound, on the interrupt stack, guarded" (section 12).

Memory: 64 KiB for each CPU that comes online. 256 KiB on a four-CPU machine.

### 7.3 The machine check's stack

IST slot 3 (slots 0 to 2 are the double fault, the non-maskable interrupt and the timer; `gdt.rs:16` to
`:18`). 20 KiB, static, per CPU, beside the other three in `IST_STACKS` (`gdt.rs:93`): it has to exist when the
IDT is loaded, which is before `mm::init`, so it cannot be a fresh mapping in the first rung.

**What the handler may still touch.** It never returns, so it restores nothing. It may read the interrupt
frame the CPU pushed on its own stack; print through the panic path, which takes the console without
waiting; and halt. It must **not**:

- use the interrupted stack pointer for anything but printing it (it may be the user's, section 1);
- trust `gs`. A machine check can arrive in ring 0 with the user's GS base loaded (the same window in
  `syscall_entry`, and its mirror on the way out), so "which CPU am I" cannot come from a `gs`-relative read.
  The CPU's index is stored at the top of its machine-check stack when the stack is set up, and the handler
  reads it from there (section 9, trap 6). The non-maskable interrupt's handler has the same exposure today
  and should take the same fix; that is noted, not designed here.

**What is not fixed in this rung:** the IST stacks (three per CPU today; the machine check's makes four) are static arrays next to each other with nothing
unmapped between them. An overflow of one writes into its neighbour. They are short, fatal paths, and it has
not been seen; it is recorded here, and its natural home is OT-135, which builds the allocator for guarded
kernel stacks.

## 8. Bring-up order, and resume

**The rule: a CPU's interrupt stack exists before that CPU takes an interrupt whose handler needs it.** Where
that cannot hold, the stub's "no stack yet" path (3.2) is today's behaviour.

- **Boot CPU.** Interrupts are enabled at `main.rs:776`, before `mm::init` (`:824`). Between the two, the stub
  sees `irq_stack_top == 0` and does not hop. The stack is mapped right after `mm::init`, with interrupts off
  around the store of `irq_stack_top` (a single word, written once). The timer is started later still
  (`sched::init_bsp`, `:1023`, is after), so no timer interrupt runs without the stack.
- **Application processors.** An AP's stack is mapped **by the boot CPU, before that AP is launched**, and
  its top is written into that AP's per-CPU block before the launch. The AP itself allocates nothing
  (CP-29: concurrent per-CPU init contending the allocator, and a shootdown sent to a CPU with interrupts
  off). The mapping is in the kernel half that every address space shares and it is made before the AP runs,
  so no CPU can hold a stale translation for it. The AP asserts `irq_stack_top != 0` in `ap_entry`
  (`smp.rs:319`) after `per_cpu::init_ap` and before `sched::run_ap_bootstrap` (`:365`), where it first
  enables interrupts. An AP with no stack does not come online; it says so, as an AP that fails the FPU
  policy does.
- **The machine-check stack** is static and is in the TSS before the IDT is loaded on each CPU
  (`initialize_per_cpu_tss`, `gdt.rs`), like the other IST stacks.
- **Suspend and resume.** There is no S3 path in the tree (`acpi/power_logic.rs` only reads the FADT's
  low-power-idle flag; OT-90 is shutdown). The requirement for when there is one: the stacks stay in RAM and
  need no new mapping; a resuming CPU must reload its TSS and its GS base before it enables interrupts;
  `irq_in_use` must be clear when the CPU is suspended, which it is whenever interrupts are on.

## 9. Prior art, read for the principle; the traps

Nothing is copied. The Linux files are GPL-2.0 by their SPDX lines; FreeBSD's `machdep.c` is BSD-4-Clause by its SPDX line and `exception.S` carries a three-clause BSD notice (corrected, relay 1045: not BSD-2-Clause); both were read at raw source on 2026-12-25
(`curl` of the files below from `raw.githubusercontent.com`; repository heads `a79543c10b20` for
`torvalds/linux` and `0878c90ddbf8` for `freebsd/freebsd-src` by `git ls-remote`; the files' own last-commit
dates were not obtained, the API being unreachable from this session). The Intel SDM was **not** re-fetched;
what is cited from it is its description of stack switching and the IST in long mode (Volume 3A, the
interrupt and exception handling chapter), from memory of its content, and the build's first rung should
check the two IST statements below against the current edition.

| Source | What it does | What we take |
|---|---|---|
| Linux, `arch/x86/include/asm/irq_stack.h`, `arch/x86/kernel/irq_64.c`, `arch/x86/include/asm/idtentry.h` | The entry saves the full register frame on the task stack. The handler is called on a per-CPU interrupt stack only when the interrupt came from kernel mode and the stack is not already in use; a per-CPU flag is set before the switch and cleared after, interrupts off at both. The old stack pointer is written at the top of the new stack. Rescheduling happens on the way out, after the switch back. The interrupt stack is a separate mapping with guard pages | The design: sections 3 and 4 are this, with one deviation (we also hop from ring 3, 3.3) |
| Linux, `arch/x86/include/asm/cpu_entry_area.h` | The IST stacks sit in a per-CPU area with a guard between each | Recorded as what our four static IST stacks lack (7.3) |
| FreeBSD, `sys/amd64/amd64/machdep.c`, `exception.S` | Device interrupts run on the interrupted thread's kernel stack. The double fault, the non-maskable interrupt, the machine check and the debug exception each have an IST slot; the per-CPU pointer is stored at the top of those stacks because GS cannot be trusted there | The machine check's own slot, and trap 6 |
| Intel SDM | In long mode the CPU switches stacks only on a privilege change or through an IST slot; an IST entry always loads the slot's fixed top | Traps 1 and 2 |

**The traps, each with where this note meets it:**

1. **An IST slot does not nest.** Every entry through a slot loads the same top. A second event on that slot
   while the first handler is still on the stack overwrites it. So an IST slot is right only for an event
   that is fatal or cannot recur before its handler leaves the stack, and wrong for a general interrupt
   stack. (3.2; the timer's use of IST 2 is safe only because it leaves that stack within a few instructions,
   with interrupts off.)
2. **Without an IST slot or a privilege change the CPU does not switch stacks at all.** A ring-0 arrival is
   pushed on the current stack, whatever it is. The 40 bytes the CPU pushes (48 on an error-code vector, and up to 15 more lost to alignment; corrected, relay 1045) cannot be moved elsewhere by
   software; only what follows can. (That is why the interrupted stack always carries the fixed frame.)
3. **Mark the stack in use before switching to it and unmark after switching back**, with interrupts off at
   both ends. In the other order there is an instant with the stack in use and unmarked. (3.1)
4. **Never schedule on the interrupt stack.** The suspended thread's frames would be on a per-CPU stack the
   next interrupt reuses, and after a migration another CPU would run on it. (4.2; the assertion in
   `switch_context`.)
5. **Keep the way back in a place the new stack cannot lose.** The old stack pointer is stored at the top of
   the interrupt stack and restored by `pop rsp`, as `inference_stack::call_on_stack` does; a register alone
   is lost if the body's ABI is ever wrong about what it preserves.
6. **A non-maskable event cannot decide "kernel or user GS" from the saved CS.** It can arrive in ring 0 with
   the user's GS base. The per-CPU pointer for such a handler lives at the top of its own stack. (7.3)
7. **Stack alignment at the call on the new stack.** The top is 16-aligned; after the saved pointer is pushed
   an alignment word is needed before the call (CP-46 is this class for the error-code exceptions). The
   depth check holds the hop to its account, as it does the inference stack's switch.
8. **The kernel has no red zone** (`kernel/x86_64-neoplutarch.json`), which every one of these stubs relies
   on: an interrupt may write below the interrupted `rsp` at once.
9. **A guard page only stops what touches it.** With no stack probes, one frame larger than the guard steps
   over it. The extent below is 1 MiB for that reason. (7.1)

## 10. Kill-switch

Feature `interrupt-stack-off`: the stubs are the stubs of today (the macro and the timer's stub are selected
whole by `cfg`, as the timer's two variants already are), no stack is mapped, the two per-CPU words do not
exist, `on_tick` calls `yield_now_recording` as today, and the machine check's IDT entry has no stack index.
Shown the way #262 and #268 show theirs: the product image's kernel text with the switch on equal to
`main`'s, against `main` plus the one-line declaration of the feature.

The machine-check stack could have a switch of its own. It does not get one: it is one `set_stack_index` line
and a static array, and the same feature covers it.

## 11. Discriminators

Each is a scenario that fails with the kill-switch on, or a control that is shown to fail.

1. **An interrupt ran on the interrupt stack.** The timer's body, a device body (the `irq_xmm_preserve` test
   vector) and an IPI's body on an application processor each record their stack pointer; each must lie in
   that CPU's interrupt stack. The "no stack yet" path's counter must read zero after boot. With the
   kill-switch: the recorded pointers lie in the interrupted thread's stack, and the scenario fails.
2. **The interrupted stack carries only the fixed frame.** A thread parks its stack pointer at a known depth
   and is interrupted; a fill scan of its stack shows no write deeper than the stub's account (1,071 B or
   1,095 B) below that pointer. Today the handler's frames show up below it.
3. **A preempted thread's saved state is on its own stack.** A thread spins; the timer preempts it; the
   scenario reads its saved `rsp` from the scheduler and requires it inside that thread's stack and within
   the fixed frame plus the switch of where it was. It is then resumed on another CPU and checks a register
   pattern, including the extended state.
4. **The nested case.** The test vector's body enables interrupts and raises a second vector. The inner
   body's stack pointer must be on the interrupt stack and **below** the outer's; `irq_in_use` is still set
   on its return and clear after the outer returns; a "preempt" returned by the inner body is not acted on
   (the context-switch count does not move until the outer exit).
5. **No switch on the interrupt stack.** A control build whose test body calls `yield_now` directly must
   stop the machine with the assertion's named panic. Without the assertion (a second control) the scenario
   shows what it is for: the preempted thread's saved `rsp` lies in the interrupt stack.
6. **Overflow of the interrupt stack faults on its guard.** A test body recurses; the double fault names
   `interrupt stack overflow cpu=N guard=low`. A second leg overflows it with one large frame, to show the
   1 MiB extent and not one page is what stops it.
7. **The machine check is on its own stack.** `int 18` from ring 0 at a known depth on a thread stack: the
   handler's stack pointer lies in that CPU's machine-check stack, the thread's stack is untouched below the
   interrupted pointer, and the CPU index it prints is right. A second leg does it with a deliberately wrong
   GS base loaded, to show the index does not come from `gs`.
8. **Bring-up.** Every CPU's `irq_stack_top` is non-zero before its first handled interrupt (a census, as
   `xsave_area_over_cap` does for OSXSAVE); an AP launched with the word left zero (control) stays offline
   and says so.
9. **The exits.** A ring-3 thread killed while running exits through the "exit" action: the existing kill
   scenarios (`kill_ready_in_kernel`, `kill_at_exit`, the timer-preempt-ring3 set) pass, and the exit's
   frames are on the thread's own stack.
10. **Regression batteries that must still pass:** `irq_xmm_preserve` and `_fxsave`, `exception_entry_flags`,
    `xsave_ymm_context_switch`, `smp_cross_cpu_migration_reap`, `smp_per_cpu_scheduler_smoke`,
    `threads_futex`, `usb_hotplug`, the inference-stack set, `kthread_stack_overflow` and `_switch`.
11. **Cost.** Instructions added per interrupt on the passing path (the hop and the hop back: two loads, two
    stores, a `pop`, two tests), measured on the product code generation as #268's was.

## 12. Pitfall bank (`docs/concurrency-pitfalls.md`)

| Class | Introduce, guard, or not applicable | Discriminator |
|---|---|---|
| CP-19, idle loop missing a work poll | N/A: the idle loop is not changed. An interrupt that wakes work while idle returns "none" or "preempt" like any other | 11.10 |
| CP-20, an AP parks before a cross-CPU spawn completes | N/A: no change to spawn or park | 11.10 |
| CP-21, an EOI-only reschedule IPI to a busy CPU | **Left as it is, deliberately.** The action return value makes the fix small; it is a policy change and not this work | none new; said in section 5 |
| CP-22, `sti; hlt` and an IPI lost between the check and the halt | **Guard kept.** An interrupt that arrives in the idle thread's `hlt` saves its frame on the idle thread's stack and hops; the return to the instruction after `hlt` is unchanged. Nothing is added between `sti` and `hlt` | 11.10, the idle-entry wake scenarios |
| CP-23, MWAIT idle loses IPIs | N/A today | none |
| CP-24, cross-CPU spawn to the wrong run queue | N/A | 11.10 |
| CP-25, an AP's busy yield starves the boot CPU | N/A: voluntary yields do not go through the stub | 11.10 |
| CP-26, a partition join barrier races AP parking | N/A | 11.10 |
| CP-27, a reschedule IPI to an AP still in per-CPU init | **Guard needed, and given:** the AP's stack exists and its word is written before the AP is launched, so an IPI that reaches it at any point after it enables interrupts finds a stack; before that it has interrupts off | 11.8 |
| CP-28, an enqueue between `rotate` and `hlt` | **Touched: the window between `rotate` and `switch_context` is widened by the hop back.** Guard: interrupts off, and the stub does nothing but restore `rsp` and call (4.2). The idle path's own re-check is not changed | 11.3, and the existing idle re-check scenarios |
| CP-29, concurrent AP per-CPU init contending the allocator; a shootdown to a CPU with interrupts off | **Guarded by construction:** the boot CPU maps every AP's stack before launching it; an AP allocates nothing; the mapping is never changed afterwards, so no shootdown | 11.8 |
| CP-38 to CP-41, the entry state of a handler | **Guard kept:** the extended state is saved and the flags and MXCSR are set in step 1, on the interrupted stack, before the hop and before any Rust | `irq_xmm_preserve`, `exception_entry_flags` |
| CP-46, a Rust callee entered with the stack misaligned | **Introduced by any new call on a new stack; guarded** by the alignment word in the hop, and held by the depth check's account for the hop | 11.1; the checker |
| CP-63, code that assumes `rsp` lies in the thread's own stack | **Introduced: handler bodies now run with `rsp` outside any thread's stack.** Audited sites: PR #268's canary reads the stack's floor, not `rsp`; `TSS.rsp0` and `kernel_rsp` are used only on entry from ring 3; there is no stack walker. A body that reads "the current thread's stack range" for itself would be wrong and none does | 11.1, 11.10 |
| CP-65, CP-30, a suspended thread's stack freed raw by a force-kill | N/A in kind: a preempted thread's frames are on its own stack as today, and fewer of them | 11.9 |
| CP-74, a thread stack with no guard | **Reduced, not closed:** what an interrupt adds to a thread stack becomes a fixed frame. The thread's own depth is OT-135's | 11.2 |
| CP-79, CP-108, per-CPU state published and used elsewhere | The two new words are written by, or for, one CPU before it takes interrupts and read only by that CPU's stubs | 11.8 |
| CP-109, a fatal trap that prints before it panics | The machine check's handler already goes through `fatal_kernel_trap`; on its own stack it must still not wait for a lock | 11.7 |
| CP-110, inline assembly and the register the allocator picks | The stubs are `global_asm`, with fixed registers; the per-CPU offsets are constants checked against the struct, as `kernel_rsp`'s is | the checker's accounts |
| CP-115, an ISR that takes another CPU's scheduler lock | Not changed. Whatever a body takes today it takes on the interrupt stack | none new |
| I-14(a), no governance lock in an interrupt path | Kept; the stub takes no lock | the existing grep and runtime assertion |

New entries for the bank, at the PM's choice of number: the global timer scratch (section 6); the machine
check on a stack ring 3 chose (section 1); "never schedule on a per-CPU stack" (trap 4).

## 13. What the depth check will report afterwards, and what will still have no bound

The checker learns one thing: an entry stub's account can say "the body runs on the interrupt stack". Then:

**On an interrupted stack (a thread's, or the inference stack).** For every maskable entry: the stub's account
plus the action's chain. That is 1,071 B or 1,095 B, plus at most `switch_context` and `context_switch`
(about 150 B) where the action is "preempt". **Every entry is bounded here.** The machine check moves to the
"own stack" list. The recorded list of 2b.3 (`RECORDED_UNBOUNDED`) becomes empty, `cargo xtask stack-depth
--strict` exits 0, and that command goes into the gate. For 2b.3 this turns "94,688 B of 262,080 B, with an
arrival of unknown depth on top" into a total with a reserve of about 1.3 KiB, and the hashing's total on a
thread stack likewise.

**Still without a bound, and where:**

| What | Where it then runs | Why no bound | What would give one |
|---|---|---|---|
| The timer's body | the interrupt stack, guarded | dev: the scheduling decision reaches the reaper, the allocator and the log; product: the tick's expiry handlers | Reaping and freeing out of the tick (a reaper thread); no logging from interrupt context |
| `ahci`, `xhci` bodies | the interrupt stack, guarded | an indirect call inside a lazily initialised registry | Initialise the registry before the vector is enabled, or give the checker the call's possible targets |
| `i2c_hid` body | the interrupt stack, guarded | it logs, and the log reaches BLAKE3 and the block sink | Do not log from the handler |
| The "exit" action from ring 3 | the dying thread's own stack, from its top | the same chain as `SYS_EXIT` | Not an arrival on interrupted work; a bound for thread chains in general is OT-135's neighbourhood |
| The machine check's handler | its own 20 KiB stack, no guard | it halts through the panic path, which prints and draws | A guard under the IST stacks (with OT-135); a bound for the panic path |
| The non-maskable interrupt and the double fault | their own stacks, no guard | as the machine check | as the machine check |
| **Non-nesting** | | still a premise: a body that enables interrupts nests (legally, by 3.2), and the check counts one arrival | An audit that no body enables, kept as a test; or a depth counter with a cap |

So after OT-134 nothing unbounded is charged to a stack that has no guard **by an interrupt**. What remains
unbounded runs on a guarded stack and stops the machine by name if it overflows, except the IST stacks,
which have no guard until OT-135. A thread's own call chain on its own 32 KiB stack is not touched by this
work at all: Seat L's 14,352-byte frame would overflow exactly as it did, less the timer's frames. Section 16 says what
that leaves and what the checker could report about it.

## 14. Order of work, in dependencies

Each rung is SMP-core: full-alone, its own adversarial audit, a cross-family lens.

| Rung | What | Depends on | Gate |
|---|---|---|---|
| R0 | The per-CPU range, the mapping with its guard, the two per-CPU words, the double fault naming it, the layout's host tests. No stub changes: nothing uses the stack | none | host tests; a boot scenario that reads the words; kill-switch text equality |
| R1 | The device and IPI stubs hop (the macro). Bodies that return "none" only | R0 | 11.1, 11.2, 11.4, 11.6, 11.8, 11.10 |
| R2 | The timer: its stub hops; the decision returns `SwitchParams`; the switch at the exit; the assertion in `switch_context`; the per-CPU scratch repaired | R1 | 11.3, 11.5, 11.10 |
| R3 | The exits as an action (the timer's two and the reschedule IPI's) | R2 | 11.9 |
| R4 | The machine check on IST 3; the CPU index at the stack's top | R0 (independent of R1 to R3) | 11.7 |
| R5 | The checker: stubs' accounts carry the hop; the recorded list emptied; `--strict` in the gate; the high-water marks recorded | R3, R4 | the checker's own tests; both code generations |

R4 can go first or in parallel with R1; it touches one IDT line and the fatal path. The number of
build-gate-diagnose cycles is not known for R2: it changes where the scheduler's switch is called from, and
that seam is where the C1.1 class of cross-CPU defects lived. R1 and R3 are mechanical by comparison.

## 15. Decisions wanted

1. **The size: 64 KiB per CPU**, to be confirmed by R1's measurement. Recommended.
2. **Hop from ring 3 as well** (3.3), where Linux does not. Recommended, for the guard and the single path.
3. **The machine-check stack static, without a guard, in this work**, with the guard for all four IST stacks
   left to OT-135. Recommended: a fresh mapping cannot exist when the IDT is first loaded.
4. **The reschedule IPI stays EOI-only for ring 0.** Recommended; the fix is a separate item (CP-21).
5. **The non-maskable interrupt's GS exposure** (7.3) noted for its own item, not fixed here. Recommended.

## 16. What stays the thread's own problem, and what the checker could report about it

Added at the PM's request, from Seat L's survey: main's hot-plug chain was measured at 29,768 B of 32,768 B with
no interrupt on it, and a USB-Ethernet bind frame of 23,048 B is computed to overflow on hot-plug.

### 16.1 The budget after OT-134

A kernel thread's stack then carries exactly three things:

| What | Size | Whose |
|---|---|---|
| The canary at the floor (PR #268) | 64 B | fixed |
| One interrupt's fixed frame, and the switch if it preempts | 1,095 B + about 150 B, **about 1.3 KiB**, provable by the checker (section 13) | fixed by OT-134 |
| The thread's own deepest call chain, from its entry | whatever the code is | **the thread's** |

So the rule a thread must meet is: **its own deepest chain is at most 32,768 − 64 − 1,3xx, about 31.4 KiB.**
OT-134 changes the middle row from "unknown" to a number. It does nothing for the last row:

- the hot-plug chain at 29,768 B fits that rule with about 1.6 KiB to spare, which is no margin at all;
- a 23,048 B frame on that chain does not fit on any reading, interrupt or no interrupt.

Both are frames that have to shrink (Seat L's fix), or run on a larger or borrowed stack. OT-135 turns the
overflow into a named fault at the instant it happens; PR #268 turns it into a named stop at the next switch
or tick. Neither makes the chain fit.

### 16.2 What the checker has today

`tools/xtask/src/stack_depth.rs` already holds what such a report needs: every function's frame (`.stack_sizes`,
and the assembly accounts), every direct call and tail jump, and `Graph::bound(entry)`, which gives the deepest
chain below any function **when every path below it is bounded**. It prints one frame figure for the whole
image today, the largest (51,832 B in the product build). It does not know which functions are thread entries,
and for a chain with an indirect call or a cycle it reports the reason and no number.

### 16.3 Three additions, cheapest first (none built)

1. **The largest frames, listed.** The ten (or N) largest frames in the image by name, each with its direct
   callers and whether it is reachable from the inference-stack entries only (where a 51 KiB frame is expected)
   or from anywhere else. This is a sort of a map the checker already has and one reachability pass. It needs
   no inventory and no new analysis. **It alone would have named both of Seat L's cases**: a 14,352 B and a
   23,048 B frame in driver code that runs on a 32 KiB stack. It can be made a gate with one number: no frame
   over a cap (4 KiB, say; to be chosen from the list) outside the functions that only run on the inference
   stack, with exceptions written down by name the way `RECORDED_UNBOUNDED` is.
2. **The inventory of kernel thread entries.** A thread entry is an `extern "C" fn() -> !` passed to
   `sched::spawn` (`scheduler.rs:642`) and its siblings. The checker finds interrupt handlers by the addresses
   the IDT builder loads; the same reading finds thread entries: the address loaded into the entry argument's
   register before each call to a spawn function. A spawn call whose entry is not a constant address is
   reported, not guessed. Unknown until tried: how many call sites there are and whether any passes the entry
   through a variable. One function and its tests.
3. **The deepest known chain per entry.** For an entry that is fully bounded, `bound` gives it today. Most
   thread entries will not be: they reach the allocator, the log, and calls through pointers. For those the
   report needs a second traversal that `bound` does not have: the deepest chain over the **direct** calls
   only, cycles cut at the first repeat, printed as "at least N B" with the chain's frames and the number of
   indirect call sites it did not follow. That figure is a lower bound, so it can only ever fail a thread
   (lower bound over the 31.4 KiB rule is a certain overflow), never pass one. It is a memoised longest-path
   walk; small.

**What 2 and 3 would and would not have found.** The hot-plug chain at 29,768 B is found by 3 if the chain
from the usb-ports thread's entry to the bind is made of direct calls. If the bind is reached through a driver
table (a pointer), the chain stops at that call and the report shows two shorter pieces. Which it is has not
been checked. Addition 1 finds the frames either way, which is why it is first.

**What would make 3 an upper bound**, and so a gate: each indirect call site given its possible targets. The
checker already reads every code pointer in the loaded data, but a call site does not say which table it
reads, so "any address-taken function" is the only sound answer without more information, and that answer is
cyclic and useless. A written list of targets per call site (as `ASSEMBLY` accounts are written and then held
to the code) is the workable form. That is not cheap, and it is the same work as bounding the interrupt
bodies in section 13's table.

**Where it would land.** All of `tools/xtask/` is machinery that judges a run, so any of these is a
full-alone PR. Addition 1 is small enough to ride in the 2b.3 PR with the checker itself; 2 and 3 are one
further PR, host tests only, no kernel change.

## 17. Amendments after relay 1045 (this section is the design where it differs from the above)

Relay 1045 (cross-family, at `a01992cb8`): changes needed first; four fails (F1 to F4), three more in the
text (F5 to F7), and a list. Its RETURN is `Plans/RETURN-2026-12-25-ot134-interrupt-stack-design-janus.md`
on `main`. Each item below says what it replaces.

### 17.1 F1: a nested arrival decides nothing (replaces 3.2's and 4.2's treatment, and 11.4)

The earlier text let a nested arrival's body run `rotate` and then discarded its result. That is wrong:
`rotate` has already made the next thread current (`scheduler.rs:933`, `:936`) and may have changed the TSS
and CR3 (`:950`) when it returns, so discarding the switch leaves the scheduler describing a thread that is
not running.

**The rule: the decision is made once, by the outermost entry, as the last thing on the interrupt stack, with
interrupts off, and nothing enables interrupts between the decision and the switch.**

- **A count, not a flag.** The per-CPU word is `irq_depth`: 0 in thread context; raised by each entry before
  its body, lowered after. (The same word serves 17.2.)
- **Bodies do not decide.** A body returns a **request**, not a switch: none; "the quantum is up"; "check for
  a forced exit". The timer's body does its EOI, its accounting and its expiry work; it does not call
  `rotate`. All of `on_tick`'s early returns, its preemption-disable and defer checks and its counters move,
  unchanged, into the decision function below.
- **A nested arrival** (its entry found `irq_depth` already non-zero): its body runs, without a hop, below the
  outer frames. Its request is not acted on: it is OR-ed into a per-CPU `resched_pending` word and the inner
  stub returns to the outer body. It calls no decision function and no exit query. The inner stub does `cli`
  before its epilogue, whatever its body left the interrupt flag as.
- **The outermost entry**, after its body returns: `cli`; fold its own request with `resched_pending` (and
  clear that word); then, still on the interrupt stack with interrupts off, call the decision function once.
  That is where `rotate` runs. Its result (`SwitchParams`, or "exit") is returned in registers and held in
  the stub's callee-saved registers across the hop back; it is never stored where a later arrival could
  overwrite it, and no arrival can occur: interrupts are off from the `cli` to the switch.
- **Which outer entry consumes a deferred request:** the outermost one that is unwinding. `resched_pending`
  is read only there and only with interrupts off.

**Per-entry ownership.** "I hopped" is a fact about one entry, not about the CPU: the stub keeps it in a
callee-saved register (saved in the frame it already pushed). Only an entry that hopped pops the saved stack
pointer, checks the stack's canary and acts on a decision. A nested entry and a no-stack-yet entry do none of
those. "Marked" means the interrupt stack is **reserved**, not that `rsp` is already on it: between raising
the count and loading `rsp`, and between restoring `rsp` and lowering the count, the stack is reserved and
unused; no maskable arrival can fall in either interval (interrupts are off).

**The exact layout**, for a mapped end `E` (16-aligned; the page above is unmapped): the interrupted `rsp` is
stored at `E-8`, a padding word at `E-16`, the body is called with `rsp = E-16` (so the callee sees the SysV
alignment), and on return the stub adds 8 and executes `pop rsp`. Storing at `E` itself would touch the upper
guard. The stack accounts the checker holds the stubs to (section 13) include: the hopped flag, the request
and decision ABI, this padding, the call's return address, the canary check and the extended-state helper
calls.

### 17.2 F2: no handler body may reach a context switch or enable interrupts; today one can

**On `main` today a handler body's print can reach a block-device write, and with a virtio-blk log sink that
write yields or parks inside the interrupt** (`virtio_blk.rs:1096` prints; `serial.rs:735` fans out to the
log; `log/block_sink.rs:515`, `:552`, `:560`, `:214`, `:243` stage and flush; the write reaches
`virtio_blk.rs:810` to `:815`, interrupts re-enabled and `yield_now`, and `:921`, a park). Nothing on that
path asks whether it is in interrupt context. With NVMe or AHCI the write polls (no switch), but it is still
a disk write, and the log's hashing, inside the handler. The depth check's graph of the product kernel shows
the timer's and the I2C-HID entry reaching `BlockDeviceLogSink::flush_locked` too. This is a defect
independent of OT-134 (reported to the PM, 2026-12-25) and it is why "device bodies return 'none' only" was
not true.

**A prerequisite rung, P0, ahead of R0** (it needs its own row):

1. **Interrupt context is a stage-only section of the log.** `irq_depth` non-zero makes
   `on_stage_only_cpu()` true: a handler's line is staged or dropped and counted, as the three existing
   stage-only sections already are (`ai/admission.rs:667`, `sched/process.rs:5741`, `:5761`), and
   `flush_pending` writes it later from thread context. The count is raised and lowered by the existing
   stubs; no hop is needed for it.
2. **The switch wrappers refuse interrupt context** (17.3), in every build.
3. **A report from the depth check**, per installed entry: whether its call graph reaches any of a named
   forbidden set: the three switch wrappers, `yield_now`, the `block_current*` family, `sched::exit`,
   `with_interrupts_enabled` and the other functions that set the interrupt flag. Direct calls are followed;
   every indirect call on the way is listed as "not followed". The checker already has the graph (it is how
   the two reachabilities above were found). A reachable forbidden function is a failure; the list of
   not-followed calls is the audit that remains by hand (lazy initialisers, drops, driver tables).

A scheduling request at the top of a handler cannot rescue a continuation that is parked halfway down
synchronous I/O, so this has to be true before any body runs on the interrupt stack.

**The panic and fatal paths are the same question** and are in 17.6 and 17.7.

### 17.3 F3: the assertion is in all three switch wrappers (replaces 4.2's "asserted in `switch_context`")

`main` has three wrappers, each with its own assembly primitive: `switch_context` (`scheduler.rs:1266`),
`switch_context_with_release1` (`:1331`, used by exit, `:2607`) and `switch_context_with_release2` (`:1291`,
used by the blocking paths, `:2881`, `:2942`, `:3021`) (the two line numbers were swapped here; corrected,
relay 1049). The release wrappers do not go through
`switch_context`. The invariant, **`irq_depth` is 0 at every context switch**, is asserted at the top of each
of the three, in every build with the interrupt stack on. Each gets a control (17.9).

**Exit is not converted into a preemption.** The "exit" decision means: hop back, then call the existing
exit function on the thread's stack. Its protocol is unchanged: the scheduler lock is held across the switch
and released on the new stack, and the zombie is published under it.

### 17.4 F4: each rung keeps the invariant by itself (replaces section 14's table)

| Rung | What | Depends on | Gate |
|---|---|---|---|
| P0 | 17.2: `irq_depth` raised and lowered by today's stubs (no hop); interrupt context is stage-only for the log; the assertion in the three wrappers; the checker's forbidden-callee report | none | 17.9 items 3, 4, 5; kill-switch text equality |
| R0 | The per-CPU range, the mapping with its guards, the per-CPU words, the `#PF` and `#DF` classification, the layout's host tests. Nothing uses the stack | P0 | host tests; a boot scenario that reads the words; kill-switch text equality |
| R1 | The macro's entries hop. **The reschedule IPI's two exit producers** (the dying process's thread, `idt.rs:1199`; the force-killed thread, `:1205`) become requests in the same rung | R0 | 11.1, 11.2, 11.6, 11.8; 17.9 items 1, 2, 6, 9 for the IPI |
| R2 | The timer hops, its decision moves to the stub's tail (17.1), **and its two exit producers** (`timer.rs:409`, `:413`) become requests in the same rung; the per-CPU scratch repaired | R1 | 11.3; 17.9 items 1, 2, 9 for the timer, 10, 11 |
| R4 | The machine check on its own stack with the entry of 17.7; the fatal chain of 17.6 | P0 (independent of R0 to R2) | 11.7; 17.9 items 7, 8 |
| R5 | The checker's two accounts (17.10); high-water marks measured, against the acceptance rule in 17.8 | R2, R4 | the checker's tests; both code generations |

There is no R3: an entry is not enabled before its exits are requests. An entry that is not yet converted
stays on today's stub.

### 17.5 The entry census (replaces section 5's table as the list; the dispositions there stand)

By installation in `idt.rs`, including what the first table missed:

| Entry | Installed | Build | Disposition |
|---|---|---|---|
| `timer_isr_entry` | `:314` | all | hops; requests: none, quantum, exit check |
| `tlb_shootdown_ipi_entry`, `reschedule_ipi_entry` | `:317`, `:319` | all | hop; the reschedule IPI can request an exit check (two producers) |
| `ahci_`, `nvme_msi_interrupt_entry` | `:321`, `:323` | all (installed unconditionally; corrected, relay 1049) | hop; none |
| `virtio_blk_`, `virtio_accel_`, `xhci_msi_interrupt_entry` | `:325` to `:332` | by driver feature | hop; none |
| `i8042_interrupt_entry`, `i2c_hid_interrupt_entry` | `:337`, `:340` | by feature | hop; none |
| **`audio_hda_interrupt_entry`** | `:343` | `audio-hda` | **missed before.** Same macro; hop; none. Its driver's handler takes no lock (I-14(a)) |
| `spurious_interrupt_entry` | `:345` | all | hop; none |
| `irq_xmm_test_entry` | `:348` | its scenario | hop; none |
| **`syscall_exit_irq_test_entry`** | `:350` | `neo-test-syscall-exit-irq-window` | **missed before.** Same macro. Its body takes the frame through `rbp` (`test_harness.rs:12454`), which the hop must keep. Its control deliberately arrives on the user GS; the new stub reads per-CPU words before the body, so that control would fault earlier than it does today. Disposition: with the control's feature the entry is built from today's stub (the kill-switch's), and the scenario says so |
| **The stop IPI** | `:304`, through an **exception shim**, not the macro | `power-stop-cpus` (the product image) | **missed before**, and the depth check had been counting it as a synchronous fault (found 2026-12-25 when its handler names were made exact; its handler is `cpu_stop::stop_ipi`). It is maskable, arrives on the interrupted stack, sends its EOI and parks for ever (`cpu_stop.rs:131`, `:170`). Disposition: **exempt from the hop**: a terminal park, small, on the interrupted stack; the checker must bound it (an EOI and a `cli; hlt` loop) or record it. Its test-only returning legs stay on today's path. A CPU parked this way never lowers `irq_depth`, which is correct for a CPU that is stopped for good and is excluded from every "count is zero" claim |

The gate's inventory of what is actually installed in a given kernel is the checker's (it reads the table's
builder): 24 entries in the dev build and 28 in the product build measured, of which 15 are synchronous
faults in each.

### 17.6 F5: what an overflow of the interrupt stack reports, and the fatal chain

"The double fault names it" was true for one case only. The cases:

| Case | What happens | What must name it |
|---|---|---|
| `rsp` already in the low guard at the faulting push | The `#PF` frame cannot be pushed; `#DF` on IST 0 (`idt.rs:297`) | `#DF`, by `rsp` and `cr2`, as it does for the inference stack |
| `rsp` still mapped; the access is to a large local or a far negative offset that lands in the guard | An ordinary `#PF`: its frame fits on what is left of the interrupt stack and `page_fault` runs (`idt.rs:1000`) | **`page_fault`'s ring-0 path**, by `cr2` in an interrupt stack's guard range: the same name |
| An access above the mapped end | An ordinary `#PF` | the same classification, `guard=high` |
| The timer's frame copy faults while still on IST 2 (`timer.rs:239`) because the interrupted `rsp` is in a guard | `#PF` with `rsp` on IST 2 | the same classification by `cr2` |

So `cr2` is classified against every CPU's guard ranges in both handlers. The canary under the stack catches
only an overwrite that stops short of the guard, and only when the stack is left; it does not bound damage.
The extent below (1 MiB) exceeds the largest frame in the image, which is a property of the image the
checker reports, not protection against a corrupted `rsp`.

**The fatal chain must be small and must not wait.** Today it is neither, in two ways: the panic handler
calls `log::panic_flush` (`panic.rs:72`), which reaches normal block writes, DMA allocation and driver locks;
and in test kernels `fatal_kernel_trap` prints before it panics (`idt.rs:824`) and can wait for the serial
lock the interrupted handler holds. The requirement, for every fatal path that can start in interrupt
context or on an IST stack: the report goes to the serial port and the screen through the non-waiting path
only; **no block I/O, no allocation, no lock wait, no scheduling**; `panic_flush` is skipped there (the
durable copy of that one panic is lost; the screen and the serial port have it). A `#DF` stack is 20 KiB and
a second fault while reporting is a triple fault: nothing here claims otherwise. Tests in 17.9.

### 17.7 F6: the machine check's entry (replaces 7.3; folds in the SYSCALL-window note's correction)

- **Its stack** is IST slot 3 in this code's numbering, which is hardware IST 4.
- **A cookie above the stack pointer the TSS holds.** The array's top 16 bytes are reserved: the TSS pointer
  is `end - 16`, and `[end-16, end)` holds this CPU's per-CPU block address and a check word, written when
  the stack is set up. The hardware frame is pushed below the TSS pointer and cannot overwrite them.
- **Found without GS and without guessing an alignment.** The TSS pointer is 16-aligned and the vector has no
  error code, so on entry `rsp` is exactly 40 bytes below it: the cookie is at `[rsp+40]` and `[rsp+48]`.
- **First instructions, in an entry of its own:** read the cookie, verify the check word, and **write the GS
  base to this CPU's per-CPU block, unconditionally** (the handler never returns, so there is nothing to
  restore). Only then any Rust.
- **Then the fatal chain of 17.6**, and nothing else: it may read its own frame, the cookie, and static
  kernel state; the interrupted `rsp` is a number to print, never a pointer to follow; no allocator, no block
  I/O, no lock wait. Knowing the CPU and having GS right does not make the generic panic path safe: with a
  log sink installed, today's `panic_flush` enters block I/O, whose allocation path reads per-CPU state and
  takes locks the interrupted code may hold. That is why 17.6's rule is part of this rung.
- **The double fault and the non-maskable interrupt** have the same exposure to a wrong GS and never return
  either; they should take the same first instructions. The non-maskable interrupt's repair stays its own
  tracked item (decision 5), and the common fatal chain must not add GS reads to it.
- An IST stack isolates the handler from the interrupted stack. It does not recover a machine whose memory
  the error has already damaged.
- **Where a machine check is taken at all** depends on `CR4.MCE`, which the kernel does not set today; see
  `Plans/NOTE-2026-12-25-syscall-window-nmi-mce.md`, sections 9 and 10.

### 17.8 F7, bring-up and resume (replaces the absolute statements in section 8), and the size

- **Publication.** A CPU's `irq_stack_top` is written only after the stack is mapped, its canary and its
  reserved top words are written, and `irq_depth` is 0; with interrupts off.
- **Before publication is an exception, not a guarantee.** An entry that finds no stack runs as it does
  today and does not look at any decision data. For the boot CPU that phase is real (`main.rs:776` to the
  mapping after `:824`). It is tested by injecting an entry in that phase (17.9), and it is excluded from
  the "fixed arrival" claim and from the "no fallback after boot" count.
- **Application processors.** All APs' stacks are mapped by the boot CPU before the first AP is released
  (`smp.rs:241`). The new words must survive `per_cpu::init_ap` and the second GS setup
  (`arch/x86_64/mod.rs:453`). The assertion (non-zero top, zero depth) is after GS setup and before that
  CPU's first `sti` (`scheduler.rs:497`). A failure uses the existing AP rejection signal, so the boot CPU's
  accounting sees it. "An AP allocates nothing" meant: **no new allocation for the interrupt stack**. An AP
  still initialises its slab and its scheduler; serialized bring-up and the shootdown-ready mask stay, and
  this design does not replace them (CP-29).
- **Resume** (no S3 path exists): a suspend must quiesce at a normal-context boundary and **assert
  `irq_depth` is 0**. That does not follow from the interrupt flag being set, since a nested-tolerant body
  can run with interrupts on. A CPU parked by the stop IPI is classified, not counted.
- **Size.** 64 KiB per CPU is provisional. Usable space is less the saved pointer and padding (16 B), the
  canary (64 B) and, per nested level, a fixed save (about 1.1 KiB). It is 4 MiB for 64 CPUs, mapped only for
  CPUs that are admitted. **Acceptance:** high-water marks by fill scan in both code generations, taken
  after R1 and again after R2 (the timer does not use the stack before R2), over the gate's full tier; if any
  entry's mark exceeds half the usable space the size is revisited before R5. That is evidence, not a bound.
- **A cap on nesting.** `irq_depth` above a small number (4) is a named halt. Without a cap, "nested entries
  are allowed" has no bound on the interrupt stack at all.

### 17.9 Discriminators added (section 11's eleven stand as positive witnesses; these are what they lacked)

1. **Nested identity.** Across a nested arrival: the scheduler's current thread, CR3, the TSS's ring-0 stack
   and `resched_pending`'s consumption are checked: nothing changes during the inner arrival, the deferred
   request is acted on exactly once by the outer entry, and the interrupt flag is off at the hop back.
2. **Ownership.** A nested entry and a no-stack entry do not pop, do not clear and do not act (a counter per
   stub path; the wrong path executed once fails).
3. **The three wrappers.** Three controls, each a test body that, in interrupt context, yields
   (`switch_context`), exits (`release1`) and parks (`release2`): each stops by the assertion's name. These
   controls are separate scenarios, never part of an ordinary passing boot.
4. **Handler-driven log I/O.** A virtio-blk-backed sink, its staging buffer one line short of full, then a
   request whose completion interrupt prints: the line is staged, no device write starts in the handler, no
   switch occurs, and the interrupt flag is never set inside it. With P0's kill-switch: today's behaviour,
   shown.
5. **The forbidden-callee report** (17.2) on both code generations: no entry reaches the set; the
   not-followed calls are listed.
6. **Guards.** The `#DF` case by a non-tail recursion; the `#PF` case by one frame larger than a page and
   smaller than the extent, with `rsp` still mapped; the upper guard; the timer's frame copy into a guard;
   and each again **while the console, the log sink and a driver lock are held** by the interrupted code.
7. **The machine check's cookie.** `int 18` at depth: the cookie words are unchanged afterwards and the
   frame sits directly below them.
8. **The machine check on a wrong GS, whole chain.** With a deliberately wrong GS base, **the product's log
   sink installed with staged bytes, and its locks free and then held**: the report completes and names the
   right CPU; no block write is attempted.
9. **Exits, one witness each:** timer × dying process, timer × force-kill, IPI × dying process, IPI ×
   force-kill: the request is observed, `irq_depth` is 0 at the switch, and the exit's frames are on the
   thread's stack. A later exit by a service thread that an interrupt merely woke is not one of these.
10. **Migration, the continuation itself.** The preempted thread resumes on CPU B through the stub's
    epilogue: registers and extended state as saved; CPU A's count and pending word untouched by B; B's own
    correct.
11. **The active stack, not the thread's box.** A thread preempted while on the **inference stack** has its
    saved `rsp` there, legitimately: "on its own stack" means the stack it is actively running on and owns.
    The check in 11.3 is against that, and an inference-stack preemption is one of its cases. No saved
    continuation may point into an interrupt stack.
12. **The canary with no guard access:** a test body writes the stack's lowest words; the hop back stops by
    name.
13. **The early phase:** an entry injected before publication runs on the interrupted stack and reads no
    decision data.
14. **Force-kill of a preempted syscall** (CP-30, CP-65): a timer interrupts a syscall that owns a reference
    or a guard; another CPU force-kills the process; the thread must run to its syscall boundary and release
    before it exits. Being merely Ready is not a licence to free it raw.
15. **Kill-switch text equality at every rung, from P0**: product `.text` bytes against `main` plus the
    feature's declaration; both extended-state variants; the timer's scratch repair is absent with the
    switch on, as are the three assertions, the per-CPU words, the cookie and the fatal-chain changes.

Not testable yet and listed as an obligation, not a property: resume.

### 17.10 What still has no bound (replaces section 13's conclusions)

The earlier text said every entry would be bounded on the interrupted stack and that the recorded list would
become empty. Neither is right as stated. Two accounts, and neither is the other:

**The interrupted stack's account** (a thread's stack, or the inference stack): what an arrival adds to it.

| Arrival | Adds | Bounded? |
|---|---|---|
| Any hopping entry that requests nothing | the stub's fixed frame (1,071 B or 1,095 B with the 832-byte area), to be re-measured with 17.1's additions | yes, by the stub's account |
| The same, with a preemption | plus the switch wrapper and the assembly switch (about 150 B) | yes |
| **A ring-3 arrival that ends in an exit** | the exit chain, started below the saved entry frame on the thread's kernel stack | **no.** It is added by an interrupt to a stack with no guard. It starts from a nearly empty stack, which makes it less likely to overflow, not bounded |
| The boot CPU before publication | the whole body, as today | no; that phase is exempt by statement |
| The stop IPI (not hopped) | an EOI and a park | bounded in fact; the checker has to learn it or record it |
| A fatal exception raised by a handler | its report | governed by 17.6, not by this account |

The interrupted stack must also still have room for the fixed frame **before** the hop: a thread already at
the end of its box overflows on the save, interrupt stack or not. Ordinary thread chains are untouched
(section 16).

**The interrupt stack's account**: placement on a guarded stack, **not a number**.

| What | Why no number |
|---|---|
| The timer's body and the decision | the tick's expiry work; in the dev build the checker reports reachability from the scheduling decision to the reaper, the allocator and the log. `rotate_compute` (`scheduler.rs:884`) does not call the reaper on a successful rotation; the reported edges go through its error branches and drops, and **I have not named the exact edge**: it is the checker's reachability in that build, to be named in R5 |
| AHCI, xHCI bodies | an indirect call in a lazily initialised registry |
| I2C-HID's body | its handler (`touchpad.rs:1086`) does not print itself; the reported chain to the log goes through what it calls (the wake), and **the exact edge is not named yet**. After P0 the log part of every such chain ends at "staged" |
| virtio-blk's completion | the print of 17.2; after P0, staged |
| Nesting | capped at 4 by 17.8; each level adds a fixed save and a whole body |

So the recorded list does not empty by moving its entries here. The checker gets the two accounts
separately: `--strict` on the **interrupted-stack** account can pass after R5 with the exit row and the
early phase as named, stated exceptions; the interrupt-stack account reports guarded placement and measured
high-water marks, and says in words that it is not a depth bound. A guard also says nothing about time: lock
spins, device waits and long interrupts-off stretches remain (CP-21, CP-115).

### 17.11 Pitfall rows corrected (section 12)

- **CP-30, CP-65: "guard preserved; seam touched", not "not applicable".** The design moves when a kill or
  exit takes effect, changes what a suspended continuation contains and widens the time between publication
  and the switch. The `in_syscall`, inference and park markers stay; a decision carries no ownership; the
  exit keeps its release-on-the-new-stack protocol. Discriminator: 17.9 item 14.
- **CP-63** needs the active-stack audit (17.9 item 11) and the test shims that read `rsp` or `rbp`.
- **CP-109** is 17.6 and 17.7's whole chain, not the handler's first call.
- **CP-19, 20, 24, 25, 26**: no new algorithm, but the timer hand-off and the shared wrappers change under
  them, so their existing scenarios are part of every rung's gate, not an afterthought.
- **New traps for the bank** (in addition to section 12's three): a handler that sleeps or yields through
  logging or I/O; a switch variant the assertion does not cover; a nested decision published and then
  dropped; a per-CPU reservation mistaken for per-entry ownership; a guard whose own report needs the stack
  that just ran out; an intermediate rung that enables an entry before its exits are converted.

### 17.12 Prior art, as corrected

- Linux's `irq_64.c` has both a mapping with guard pages and a configuration that uses backing storage
  without them; the earlier "is a separate mapping with guard pages" was too broad.
- FreeBSD keeps a 16-byte per-CPU cookie **above** the TSS stack pointer of its NMI stack and loads the
  kernel GS base before generic machine-check handling: 17.7 is that, read for the principle.
- The Intel statements were checked by the reviewer against the SDM's Volume 3A (order number 253668-093US,
  sections 7.14.2, 7.14.4, 7.14.5): without a privilege change or an IST slot the frame goes on the current
  stack; an IST slot loads the TSS's pointer whatever the privilege level and does not move that pointer, so
  a second use overwrites the first unless software changes it; the frame is 40 bytes, 48 with an error
  code, plus alignment. I still have not fetched the SDM myself. These are statements about the legacy IDT,
  not FRED.

### 17.13 The decisions, as reviewed

| Decision | Review | Now |
|---|---|---|
| 64 KiB per CPU | approved provisionally | with 17.8's accounting and acceptance rule |
| Hop from ring 3 as well | approved | exit requests from ring 3 tested separately (17.9 item 9) |
| The machine-check stack static and unguarded for now | accepted as a documented interim limit | with 17.7's cookie and fatal chain specified now; it does not close fatal-stack overflow |
| The reschedule IPI stays EOI-only for ring 0 | approved | CP-21 stays open |
| The non-maskable interrupt's GS repair deferred | accepted as tracked debt | the common fatal chain must add no GS reads to it |

## 18. Second amendment, after relay 1049 (supersedes 17.2's rung P0, 17.4's table and 17.6's placement)

Relay 1049 (re-check at `7c91b99aa`; its RETURN is
`Plans/RETURN-2026-12-25-ot134-interrupt-stack-design-recheck-janus.md` on `main`): closed, the nested
decision, ownership and layout, the three wrappers, the census, the residual. Open: A, the prerequisite rung
could not pass its own gate; B, an unfollowed indirect call is not clearance; C, the ordinary guard fault has
no space contract; and the fatal chain was placed after rungs that need it.

### 18.1 Open A: the prerequisite is split, and the assertion arrives with the conversion

P0 as written raised the count around **today's** bodies and asserted "the count is 0 at every switch". But
today's timer body switches inside itself (`timer.rs:415` → `scheduler.rs:1498` → `:1456`), and a
force-killed ring-3 thread exits inside the reschedule IPI's body (`idt.rs:1205` → `scheduler.rs:2006` →
release1 at `:2607`). Those are the kernel's ordinary preemption and kill: the assertion would stop the
first boot. The split, by the PM's ruling (Seat J builds the first part):

**P0a: the count and the stage-only rule, no assertion.**

- `irq_depth` is raised by each stub before its body and lowered after; non-zero makes the log stage-only
  (17.2 item 1), keeping `on_stage_only_cpu`'s existing protection against reading GS before it is set up
  (`block_sink.rs:705`).
- **The count travels with a thread across a switch that starts inside a handler.** Otherwise it does not
  balance: after the timer on CPU A switches to a thread that had yielded voluntarily, that thread runs in
  thread context with CPU A's count still 1; and the preempted thread, resumed later on CPU B, lowers CPU
  B's count in its stub's tail. So each of the three switch wrappers reads this CPU's count into a local on
  the outgoing thread's stack and sets the CPU's count to 0 before the switch, and restores the local into
  the current CPU's count when that thread resumes. A switch that never returns (an exit) leaves 0. Thread
  context always reads 0; a handler always reads its own depth; on any CPU.
- No assertion about switches is possible or wanted in this rung.

**P0b: the conversion, with no hop.** On today's stacks, with no interrupt stack yet:

- The timer's and the reschedule IPI's bodies return a **request**; the stub's tail makes the one decision
  (17.1), **lowers the count to 0**, and then switches or exits. The nested protocol (17.1) comes with it.
- Ordinary behaviour is preserved exactly: the same early returns, preemption-disable and defer checks,
  counters, and the ring-3-only condition on exits.
- **Exit is chosen before any rotation, and the two results are mutually exclusive.** An exit decided after
  `rotate` would act on the thread `rotate` just made current, not on the interrupted one.
- **How the decision's result crosses back.** `SwitchParams` is four pointers (`scheduler.rs:1257`); it must
  not come back as an aggregate stored on a stack that is about to be left. The stub reserves the slot for
  it in **its own frame on the interrupted stack** before the body, passes its address to the decision
  function, and reads it after hopping back (in R1 and R2; in P0b there is no hop and the same slot is
  used). The slot belongs to that entry: a nested arrival has its own frame and never writes it.
- **Now the assertion is true and is added**, at the top of all three wrappers, in every build; P0a's save
  and restore around the wrappers is **removed in this same rung** (a switch at non-zero depth is no longer
  legitimate). The three controls of 17.9 item 3 must each reach a real switch: a non-empty ready queue for
  the yield, a real exit, a real park.
- Why not leave the timer uncounted instead: once a device entry hops (R1), an unconverted timer nested in
  it would rotate and switch underneath the device body. Conversion has to precede every hop.

### 18.2 The fatal chain comes first (supersedes 17.4's "R4" placement of it)

P0b adds a named halt (the assertion); R0 and R1 add the guard, canary and nesting halts. Each needs a
report that cannot wait. So the common chain is its own rung, ahead of all of them:

**F0: the emergency report.** Every fatal path that can start in interrupt context, on an IST stack, or on
the emergency transition of 18.3: the serial port and the screen through the non-waiting path; **no block
I/O** (`log::panic_flush` is skipped: `panic.rs:72` → `block_sink.rs:674` otherwise enters a write, even
with the sink's own locks free and an allocator or driver lock held by the interrupted code); no
allocation; no lock wait; no scheduling. In test kernels `fatal_kernel_trap` prints (`idt.rs:826`, `:827`)
and then calls the harness's `unexpected_trap` or halts (corrected wording: it does not "print before it
panics"); that print must use the non-waiting path too, since the interrupted handler may hold the serial
lock. The depth check bounds F0's chain from its entry function, against the 20 KiB of the stack it runs
on. What F0 does not promise: output when the port, the screen or that stack is itself unusable; and a
failed **delivery** of a double fault is a shutdown (a later ordinary fault inside a double-fault handler
is not always one: corrected wording).

### 18.3 Open C: an interrupt-stack fault is always reported from the double-fault stack

"If its frame fits, `page_fault` runs" promised a report without reserving space for one: with `rsp` 64
bytes above the floor, the 48-byte frame fits and `page_fault_shim` (`idt.rs:180`) and the handler then
fault before anything is named. The contract, which needs no reserve:

**Any ring-0 fault whose `cr2` lies in the interrupt stacks' virtual range is reported from this CPU's
double-fault stack, reached in one of two ways and no other:**

1. the CPU delivers a double fault (the frame did not fit), on IST 0; or
2. the frame did fit: the page fault's assembly entry, **before it pushes or calls anything**, tests the
   saved CS for ring 0 and `cr2` against the one range that holds every CPU's interrupt stack and guards,
   and on a match loads this CPU's double-fault stack pointer and calls the same classifier there. Inside
   that range a mapped page never faults, so a fault there is a guard hit by construction; the test is two
   compares and uses registers only (nothing is preserved: the path never returns).

Both arrive at one classifier (which CPU's stack, low or high guard) running on the double-fault stack with
F0's chain. This covers the four cases of 17.6, the timer's frame copy on IST 2 (its `cr2` is in the
range), and held locks (F0 does not wait). Limits, stated: a second such fault while the first is being
reported restarts at the top of the same stack and overwrites it (both are fatal); the double-fault stack is
20 KiB, static and unguarded until OT-135; a corrupted `rsp` outside every mapped or guard range is not
this contract's case.

**Discriminator added to 17.9 item 6:** the frame-fits, reporter-does-not case (`rsp` a few words above the
floor, a far access into the guard): named from the double-fault stack; with the transition disabled
(control), not named.

### 18.4 Open B: an unfollowed call blocks clearance; the report is about the body window

- **Unresolved means not cleared.** A body is enabled on the interrupt stack only when every indirect call
  its graph reaches has either its possible targets written down or a written invariant, reviewed. A printed
  list of unfollowed calls is disclosure. The runtime guards stay regardless: they stop a switch, but not an
  interrupt-flag change or a scheduler mutation that happened before it.
- **Two windows.** The report is about the **body window** (from the stub's call of the body to its
  return). The **tail** legitimately reaches the decision (`rotate`), a switch wrapper or the exit, and the
  stub legitimately ends in `iretq`: those are named as approved, not forbidden.
- **The forbidden set for the body window, by name:** the three wrappers and the three raw
  `arch::x86_64::context::context_switch*` primitives under them; `yield_now` and its recording form; each
  blocking function by name, including `try_block_current_with_token_and_guard` (`scheduler.rs:2956`);
  `sched::exit`; **scheduler-current mutation**, `rotate` and `rotate_compute` (F1 showed the mutation
  matters before any switch); `with_interrupts_enabled`, `enable_interrupts` (`arch/x86_64/mod.rs:476`),
  `enable_interrupts_and_halt` (`:496`); and, **in the machine code itself**, any `sti` and any
  flags-restoring instruction (`popf`), because an inlined helper has no symbol.
- **The log's branch is context-sensitive and is recorded as such.** A plain call-graph walk follows the
  non-staging branch of `block_sink::write_fmt` to the flush, although `irq_depth` non-zero always selects
  staging in a body. That one edge is exempted by name, with its invariant ("`on_stage_only_cpu()` is true
  whenever `irq_depth` is non-zero") and its discriminator (17.9 item 4, which also covers the same-device
  I/O-gate contention of relay 1045). No other log edge is exempted.

### 18.5 The rungs (supersedes 17.4's table)

| Rung | What | Depends on | Gate |
|---|---|---|---|
| P0a | 18.1: the count, travelling across legacy switches; interrupt context stage-only for the log. No assertion. **Seat J's, in flight** | none | the handler-log scenario (17.9 item 4); counts read 0 in thread context after a preemption to a yielded thread, after a cross-CPU resume, after a kill from the timer and from the IPI; kill-switch text equality |
| F0 | 18.2: the emergency report; `panic_flush` skipped on fatal paths | none | a fatal trap with the serial lock, the log sink and a driver lock held by the interrupted code completes; no block write attempted; the checker bounds the chain |
| P0b | 18.1: timer and reschedule IPI converted to requests and the outermost tail, no hop; the assertion in three wrappers; P0a's save and restore removed | P0a, F0 | 17.9 items 1, 3, 9, 14; ordinary preemption and kills unchanged (the scheduler and kill batteries); the body-window report (18.4) |
| R0 | The range, the mappings and guards, the per-CPU words, the classifier and the transition of 18.3, host layout tests. Nothing hops | F0 | host tests; 17.9 item 6 by injected faults; kill-switch text equality |
| R1 | The macro's entries hop (the IPI's exits are already requests) | P0b, R0; each body cleared per 18.4 | 11.1, 11.2, 11.6, 11.8; 17.9 items 2, 6, 12, 13; the depth cap |
| R2 | The timer hops; its per-CPU scratch repaired | R1 | 11.3; 17.9 items 10, 11; high-water marks, including the outer decision and the deepest nesting |
| R4 | The machine check: its stack, cookie and entry (17.7) | F0 | 11.7; 17.9 items 7, 8 |
| R5 | The checker's two accounts; acceptance of the size | R2, R4 | the checker's tests; both code generations |

### 18.6 Smaller corrections from relay 1049

- **The nesting cap is witnessed at its edge:** four levels run; the fifth is refused **before its body
  starts**, through F0, by name. A scenario that nests once does not exercise the cap.
- **The stop IPI** need not raise the count (a stop from depth 0 parks at 0; one that lands inside a handler
  parks with that handler's depth, for good). Its bound includes the CPU lookup `park` does, not only the
  EOI and the loop (the checker's 495 B on the product kernel counts `park`'s callees).
- **The syscall-exit test entry** keeps today's stub under its control's feature and is excluded, by name,
  from every "all entries hop" and "every entry is counted" statement.
- **The machine check's entry:** a cookie that fails its check halts **without using the rejected pointer
  and without entering Rust that reads GS**; the entry keeps the direction and alignment-check flag
  clearing the exception shim does today (`idt.rs:145` to `:147`); the GS base is written with `wrmsr`
  (never by guessing from the saved CS, never requiring `CR4.FSGSBASE`). If the same idea is applied to the
  double fault, its error code moves the cookie to `[rsp+48]` and `[rsp+56]`. 17.9 item 7 observes the
  cookie **inside** the fatal test hook (the handler does not return for anyone to look afterwards).
- **References corrected:** the release wrappers' lines (in place, 17.3); `append` begins at
  `block_sink.rs:215` and the writer calls `write_fmt` at `:561`; there are **four** `enter_stage_only` call
  sites (`ai/admission.rs:667`, `sched/process.rs:5741`, `:5761`, `:5854`), not three; AHCI and NVMe are
  installed unconditionally (in place, 17.5).
- **The two unnamed edges of 17.10 have candidates from the review, not yet confirmed against the built
  kernels:** the I2C-HID handler wakes its service thread (`touchpad.rs:1096`), and the wake can reach
  `push_ready_locked_or_panic` (`scheduler.rs:3190`), whose ring-full branch panics (`:787`) and so reaches
  the panic printer and the log; `rotate_compute` (`:978`) reaches the same helper. Those are exceptional
  edges into logging. Whether they are the edges the checker's graph followed in each build is for R5 to
  print. A service thread's own I/O is not the handler's.
- **The count of entries** (the reviewer's reproduction from the sources and features): 18 exception,
  NMI and machine-check entries, 15 of them synchronous faults; six maskable entries in every build (timer,
  TLB IPI, reschedule IPI, AHCI, NVMe, spurious): 24 in the default dev build; the product image adds the
  stop IPI, xHCI, PS/2 and I2C-HID: 28. That matches what the checker read from the two kernels.

## 19. Third amendment, after relay 1054 (supersedes the parts of 18.1, 18.3 and 18.4 named below)

Relay 1054 (third read, at `99f07708d`; its RETURN is
`Plans/RETURN-2026-12-25-ot134-interrupt-stack-design-r3-janus.md` on `main`): P0a and F0 are ready to
build. Three things are corrected here before their rungs: the layout of P0b's result slot and what P0b's
report can pass (its sections 1 and 4), R0's page-fault entry contract (section 3), and the "any `sti`"
rule (section 4). Code references are to `main` at `a2097bb60`.

### 19.1 P0b: the result slot has two layouts, and an action tag (corrects 18.1's "four pointers")

`SwitchParams` (`scheduler.rs:1273`) is two machine words without `xsave-fpu` (`prev_rsp_ptr`, `next_rsp`)
and four with it (`prev_fpu`, `next_fpu` added). The slot the stub reserves in its own frame is therefore
one fixed layout that holds either, with the action beside it:

| Offset | Word | Meaning |
|---|---|---|
| 0 | `action` | 0 none; 1 switch; 2 switch, then release one lock; 3 switch, then release two; 4 exit |
| 8 | `prev_rsp_ptr` | as `SwitchParams` |
| 16 | `next_rsp` | as `SwitchParams` |
| 24 | `prev_fpu` | with `xsave-fpu`; otherwise written 0 and never read |
| 32 | `next_fpu` | with `xsave-fpu`; otherwise written 0 and never read |
| 40, 48 | `release` | the one or two lock addresses for actions 2 and 3; otherwise 0 |

- 56 bytes, `#[repr(C)]`, 8-byte alignment. The stub reserves 64 so its frame stays 16-byte aligned at the
  call. One layout in both builds: the assembly has one set of offsets, and a host test asserts each offset
  and the size with `offset_of!` in both feature sets.
- The stub writes `action = 0` before the body. Only the decision function writes the rest, once. An exit
  (4) reads no other word.
- The tail reads `action` after the count is lowered and, in R1 and R2, after hopping back. A value outside
  0 to 4 halts through F0, by name.
- This replaces 17.1's register-only result and 18.1's sentence that called `SwitchParams` four pointers.

### 19.2 R0: the page-fault entry, before and after the match (corrects 18.3 item 2)

18.3 said the test "uses registers only (nothing is preserved: the path never returns)". That is true only
after a match. Before it, the same entry has a path that returns: the user-copy fixup (`idt.rs:185` to
`:206`), which resumes at `neo_user_copy_fixup` with **RCX still holding the bytes left**
(`user_copy.rs:39`); the futex's load shares it. A range test that borrowed RCX would return a wrong count.

**Before the match (no push, no call, no write to memory):**

1. `test qword ptr [rsp + 16], 3`: the saved CS, read from the frame the CPU delivered. Ring 3 leaves at
   once to today's path, with every register as it arrived. A ring-3 fault is never routed here.
2. `mov r11, cr2`, then two compares of `r11` against the range's two bounds (constants of the layout, read
   `rip`-relative). **`r11` is the only register written.** No match: fall through to today's entry,
   unchanged from its first instruction (`pushfq`, `idt.rs:182`).
3. Why `r11`: both registered instructions (`neo_user_copy_insn`, `neo_user_load_u32_insn`) are inside leaf
   assembly functions called as `extern "C"`, which use only `rdi`, `rsi`, `rcx`, `rdx` and `rax`
   (`user_copy.rs:30` to `:50`); `r11` is caller-saved and neither function names it, so its value is dead
   on every path the fixup returns to. RCX, RAX, the saved frame and every callee-saved register are
   untouched. A host test reads those two functions' text and fails if either names `r11`; a third
   registered instruction must pass the same test.
4. The flags are not touched before the match (the compares change the arithmetic flags only; `DF` and `AC`
   are left for step 6 or for today's sequence).

**The transfer: the processor selects the stack.** On a match the entry executes `int V`, where `V` is a
vector of its own whose gate is DPL 0 and names the double fault's IST slot
(`gdt.rs:16`, `DOUBLE_FAULT_IST_INDEX`). The CPU takes the stack top from **this CPU's TSS**, aligns it,
and pushes SS, RSP, RFLAGS, CS and RIP there. So:

- **No GS is read.** "This CPU" is the task register's TSS, which is loaded per CPU before interrupts are
  enabled (`gdt.rs:93` to `:105`) and is right in every window, including the CPL-0 windows that still have
  the user's GS (section 9). Nothing is inferred from which CPU's range `cr2` is in: an access can hit
  another CPU's guard, and the report says which range was hit and which CPU took the fault, separately.
- **The old stack is not written.** An interrupt through an IST gate switches before it pushes.
- **The original frame is kept by reference.** The RSP the CPU pushes is the entry's RSP, which still
  points at the page fault's error code: the classifier reads the 48-byte frame through it and copies
  nothing first. `cr2` is not changed by `int`. `r11` still holds it.
- A software `int` pushes no error code: 40 bytes on the emergency stack. `V`'s handler is not the double
  fault's; both end in the same classifier.
- If the kernel's own double fault is being reported on that stack when this happens, the second report
  restarts at the stack's top and overwrites the first (18.3's stated limit; both are fatal).

**After the match (`V`'s entry, on the emergency stack):**

5. Nothing is preserved from here: the path never returns.
6. `cld` and the `AC` clear (today's `pushfq`, `and`, `popfq`, `idt.rs:145` to `:147`) come **here**, after
   the transfer, on the emergency stack. Before the transfer they would push on the damaged stack.
7. The classifier is called with the pushed frame's address, the original frame's address and `cr2`.

**What the classifier says** (corrects "inside that range a mapped page never faults"): a mapped page can
still fault (a write to a read-only mapping, an instruction fetch). Every ring-0 fault whose `cr2` is in the
range is routed, and it is labelled from the layout, not assumed:

| `cr2` is in | Label |
|---|---|
| a low guard page of CPU n | interrupt stack overflow, CPU n |
| a high guard page of CPU n | interrupt stack underflow, CPU n |
| a mapped body page of CPU n | fault inside the interrupt stack of CPU n (with the error code's bits), never a guard name |
| the range, but no CPU's slot (not brought up) | fault in an unassigned interrupt stack slot |

**Gate additions for R0:**

- The user-copy and futex fixup regressions (`user_copy_fault` and its control, the futex battery) run with
  the new entry, and one case checks the returned count for a copy that faults part-way, so a clobbered RCX
  fails it.
- The frame-fits, report-does-not witness (18.3) is paired with a control that observes the route, not only
  the missing name: the report prints the RSP it runs on and the vector it arrived by; the scenario requires
  that RSP inside this CPU's double-fault stack and the vector `V`. With the transfer disabled the scenario
  fails on those two fields.
- A ring-3 fault with a `cr2` in the range (a user program dereferencing a kernel address there) is killed
  as today and never reaches `V`.
- A fault in a mapped body page (a write-protect injected by the test) gets the third label.

### 19.3 The body window's interrupt-flag rule (replaces 18.4's "any `sti` and any `popf`")

As written, the rule rejects code that cannot enable interrupts where it runs. The timer expires a futex
waiter (`timer.rs:387` → `futex.rs:369`) under an `IrqSafeMutex`: `lock` records the flag it found
(`irqsafe_mutex.rs:46`) and the guard's drop re-enables only if that was set (`:134`, `:135`). The I2C-HID
wake does the same through `without_interrupts` (`arch/x86_64/mod.rs:560`). A walk that ignores the
condition sees `sti` in the body.

**The rule.** A body is entered with IF = 0 (every entry is an interrupt gate). In the body window:

1. **No unconditional enable.** `enable_interrupts`, `enable_interrupts_and_halt`,
   `with_interrupts_enabled`, a bare `sti`, and an `iretq` are forbidden, as in 18.4. Nothing exempts them.
2. **A conditional restore is allowed only as a recorded pair**: a save of the flag and a restore
   conditional on that saved value, where the save executes **inside the same body window** as the restore
   (same function activation, or a guard created and dropped inside the window). Each pair is an entry in a
   list in the checker, by function: `IrqSafeMutex::lock` with its guard's drop; `without_interrupts`; a
   `pushfq` with its `popfq` in one function. The list is reviewed like the frame accounts. It is a list of
   pairs, not of functions that may contain `sti`.
3. **Why the pairs cannot enable.** Take the first instruction in the window that would set IF. It is not
   unconditional (1). So it is a recorded restore, and its saved value is 1, so IF was 1 when its save ran.
   The save ran inside the window and before this instruction, so something earlier in the window set IF:
   a contradiction with "first". The argument needs exactly what 2 requires: the save is in the window. A
   guard taken **outside** the window and dropped inside it (passed in, or stored in a static) is not a
   recorded pair and is reported.
4. **What the checker does with it.** For each `sti` or `popf` reachable in a body's graph, the report
   names the function and says one of: forbidden (1); a recorded pair (2), with the pair's name; or
   unrecorded. A body is clear only with no forbidden and no unrecorded site. Where the checker can see the
   shape mechanically (the `sti` is reached only through a branch on a value loaded from a flags save in
   the same function), it says so; where the pair spans a guard's two functions, the list's entry carries
   the written reason. Nothing is cleared by a blanket exemption of a helper.
5. **The runtime half.** In test kernels `enable_interrupts` (the one function every recorded restore
   calls) asserts that this CPU's `irq_depth` is 0, and the stub asserts IF = 0 when the body returns. A
   restore that does execute in a body stops the run by name.
6. **Discriminators.** Positive: the futex-timeout and I2C-HID wake scenarios run with 5 armed and never
   trip it. Negative, static: a test body that calls `enable_interrupts` is reported forbidden, and one that
   drops a guard taken outside the window is reported unrecorded. Negative, at run time: a test body whose
   guard is built with the saved flag forced to 1 executes an actual enable and stops at 5's assertion; with
   the assertion disabled (control) the stub's IF check on return catches it.

The log's staging branch stays the only **log** exemption (18.4). This rule is separate from it and exempts
no edge: it classifies instructions.

With 19.1 and this rule, P0b's report gate can pass on today's bodies: the timer's and the reschedule IPI's
graphs contain recorded pairs (the futex expiry, the scheduler's own locks) and must contain no forbidden or
unrecorded site. I have not built the two code generations with the rule, so which sites survive
optimisation is not known yet; P0b's first act is to print them.

## 20. Fourth amendment: F0 is split into F0a and F0b (PM's ruling, 2026-12-25; supersedes 18.2 and 18.5's F0 row)

Relay 1059 (`Plans/RETURN-2026-12-25-ot134-f0-fatal-report-janus.md` on `main`) read the first build of F0
(PR #273) and held that it cannot be accepted as F0 without the closed stack account 18.2 promises. It does
not have one, and cannot get one while the report goes through `core::fmt` and the ordinary panic's tail.
The PM ruled the rung split.

### 20.1 F0a: what PR #273 is

**"The fatal report does no block I/O and its own calls wait for no lock."**

- Every fatal entry (the ring-0 exceptions and the machine check through the shared helper, the
  inference-guard leg of the double fault, the terminal NMI, the stack canary) sets one global flag before
  anything else.
- After it the **reporting CPU** reaches the log sink's device by no route, waits for neither sink lock,
  does not wait for the serial lock, and waits for neither the console lock (the panic takeover's last
  acquisition is a bounded try) nor, in a test kernel, the framebuffer lock (no phase indicator is drawn).
- It gives up that report's durable copy.

**What F0a does not promise** (this replaces the last sentence of 18.2):

- **A stack bound.** Its report is measured (about 2.7 to 3.1 KiB written in its scenarios) and not
  bounded: the formatter calls through pointers, a panic inside the report is a cycle, and two sink routes
  are cut by a run-time flag the graph cannot see.
- **Anything about another CPU.** A write another CPU was already admitted to goes on; another CPU can wait
  for ever on a lock the faulted code held.
- **A second CPU's fatal report.** It is lost: the second panic halts at the first's claim (the existing
  first-panic-only policy).
- **The product panic's screen bar.** After the takeover has taken the locks, the bar's draw can still wait
  on the framebuffer lock if another CPU takes it afterwards and then stops for good.
- An ordinary panic (not from a fatal entry) still makes its one bounded attempt to flush. A halt that a
  later rung adds for interrupt context calls the setter itself, before it panics.
- Output when the port, the screen or the stack it runs on is itself unusable; and a failed delivery of a
  double fault is a shutdown.

**F0a clears no dependent rung.**

### 20.2 F0b: the closed reporter (not started)

A reporter of its own for every fatal entry, in the product and the test kernels:

- **no `core::fmt`**: fixed strings and a bounded hexadecimal emitter;
- **its own claim and its own halt**: it does not enter the panic handler, its flush step, the phase
  indicator or the screen bar's waiting draws;
- **a per-CPU, non-waiting record of a second fatal**, so that a second CPU's report is not lost;
- **bounded by the checker**: a finite graph from every fatal entry to its halt or test exit, every
  indirect target resolved or absent, the hardware frame (48 bytes for a double fault), alignment, the
  entry's assembly and any cookie included, the total held to the 20,480 bytes of the stack it runs on,
  for both code generations. The checker's invocation fails on an unresolved target, a cycle or an excess.
- It keeps F0a's held-lock and no-write witnesses and adds the peer and second-fault cases.

### 20.3 The rungs (supersedes 18.5's table for the rows shown; the others stand)

| Rung | What | Depends on | Gate |
|---|---|---|---|
| P0a | as 18.5 | none | as 18.5 |
| F0a | 20.1 (PR #273) | none | a fatal trap, a fatal NMI and a canary stop with the serial lock, the sink's lock and the framebuffer lock held by the interrupted code complete; no block write is started by the reporting CPU; transcripts hold the lines; kill-switch text equality. **No stack bound** |
| F0b | 20.2 | F0a | the checker bounds every fatal entry's chain against 20,480 bytes, both code generations; second-fault record witnessed; F0a's witnesses kept |
| P0b | as 18.5 | P0a, **F0b** | as 18.5 |
| R0 | as 18.5 | **F0b** | as 18.5 |
| R4 | as 18.5 | **F0b** | as 18.5 |

**P0b and every rung after it wait on F0b's closed account, not on F0a.** Where 17, 18 and 19 say "F0"
as a dependency or as "F0's chain", read F0b; where they describe skipping the flush and the non-waiting
print, read F0a.

## 21. Fifth amendment: the return-address refusal is an exit in the interrupt's tail (P0b owns it)

**What was found** (the stack-depth report on `main`, PR #275; backlog B-42). PR #270 put a check on every
return to ring 3: a saved return address that is not canonical is refused, and the process is killed
(`user_return_rip_refused` → `user_return_rip_refused_rust` → `fault_kill_current_user_exception`), which
never returns. The check sits in each interrupt stub's ring-3 return path (`swapgs_irq_entry`'s, the
timer's two, both trampolines) as well as the syscall exits. So since #270 **every interrupt entry that can
return to ring 3 ends, on one path, in a process kill**: a second producer of an exit from interrupt
context, beside the reschedule IPI's force-kill that 17.1 and 18.1 were written for. The report records
those entries as unbounded for that reason.

**The rule (added to P0b, 18.1):** a process kill that never returns, reached from an interrupt's exit,
**must not run on, or be left on, the per-CPU interrupt stack, and must not run at a non-zero `irq_depth`.**
For the refusal that means:

1. **It is an exit of the outermost tail, like any other.** It can only be reached on a return to ring 3,
   and an entry that interrupted ring 3 is outermost by definition (a nested arrival interrupted ring 0 and
   returns there, where the check does not apply). So it needs no request word: it is decided where the
   tail already is.
2. **It comes after the count is lowered and, from R1 on, after the hop back.** The tail's order is: body
   returns; decide (`rotate` or exit); lower `irq_depth` to 0; hop back to the interrupted stack (R1, R2);
   switch or exit if asked; otherwise restore registers and reach the return check. The refusal is taken at
   that last point: `irq_depth` is 0 and `rsp` is on the interrupted thread's kernel stack, which for an
   entry from ring 3 holds only the entry's own frame. Its kill then goes through `sched::exit` and a switch
   wrapper with the assertion satisfied.
3. **No stub may place the check before the hop back.** R1's and R2's stubs keep the check where it is
   today, in the restore path after the registers are popped, which is after the hop. The macro's use sites
   are the list to hold to that: `idt.rs` (`swapgs_irq_entry`), `timer.rs` (two), `context.rs` (two),
   `syscall.rs` (two, not interrupt paths).
4. **The refusal's own assembly** (`cli`, an alignment of up to 15 bytes, one call) stays on whatever stack
   it is entered on. That is why 2 matters: entered on the interrupt stack it would leave a dead thread's
   kill running there, with the stack never handed back.

**Which rung:** P0b states the rule and has the assertion that enforces it (a kill at non-zero depth stops
at the wrapper's assertion, by name). R1 and R2 each re-prove 3 for the stubs they change.

**Discriminators:**

- **P0b, positive:** a test stub corrupts the saved return address of an interrupt that arrived from ring 3
  (the address is canonical by construction otherwise). The process is killed by the refusal; at the kill
  the scenario reads `irq_depth == 0` on that CPU; the machine goes on and a second process runs to its
  exit. Today's `user_top_page_belt` covers the syscall exit only.
- **P0b, negative:** the same with the count's lowering moved after the return check (control): the exit's
  wrapper assertion stops the machine, by name.
- **R1 and R2:** the same scenario, and at the kill `rsp` is inside the dying thread's own stack and outside
  the interrupt-stack range; afterwards the CPU's interrupt stack is at its base (its saved-pointer slot is
  empty) and the next interrupt on that CPU uses it. Control: the check placed before the hop back; the
  kill runs on the interrupt stack and the scenario fails on both fields.
- **The checker:** once exits are taken in the tail with the count at 0, the refusal is an exit with the
  depth of an exit, and `tlb_shootdown_ipi_entry`, `nvme_msi_interrupt_entry`, `spurious_interrupt_entry`
  and `i8042_interrupt_entry` come off the recorded list (`RECORDED_SINCE_270` in
  `tools/xtask/src/stack_depth.rs`). That removal is P0b's to make, with the account for an exit's depth.

## 22. F0b: the closed fatal reporter (design; nothing built)

F0a (PR #273, cleared by relay 1065) made the fatal report stop starting block I/O and stop waiting on locks.
It has no stack bound and cannot get one: it reports through `panic!`, so through `core::fmt` (three calls
through pointers), the ordinary panic handler (a cycle: code under it can panic), and two sink routes a
run-time flag cuts. F0b replaces that path for fatal entries with one whose whole call graph is closed, and
has the checker hold it to the stack it runs on. Relay 1065's list for F0b is this section's checklist;
each item is marked where it is met.

### 22.1 What a fatal entry hands over: a record, not a format string

A fatal entry fills a fixed record and calls one function that never returns.

| Field | Content |
|---|---|
| `what` | one of a closed set of kinds, each with a fixed string: the exception names, `NMI`, `MACHINE_CHECK`, `kernel thread stack overflow`, `inference stack overflow`, and one per halt later rungs add (`switch at non-zero interrupt depth`, `interrupt stack overflow`, `interrupt stack underflow`, `fault inside the interrupt stack`, `interrupt nesting cap`) |
| `vector`, `error_code` | the vector, and the error code with a "present" bit |
| `rip`, `cs`, `rflags`, `rsp`, `ss` | the CPU's frame, copied as five words |
| `cr2`, `link_rip` | the fault address; `rip` with the load slide removed |
| `cpu` | the APIC id, derived without GS (`serial::cpu_apic_id`'s derivation) |
| `extra[4]` | up to four named words, each a fixed label and a `u64` (the canary's thread id, floor, word index and value; the guard hit; the depth at a refused switch) |
| `name` | at most one `&'static str` the entry already holds (the thread's name for the canary) |

No field is a `fmt::Arguments`, a `&dyn`, a closure or a pointer to be followed. A fatal entry that today
builds its message with `{:?}` of the frame (`idt.rs`, `FatalTrap`'s `Display`) passes the frame's five
words instead.

### 22.2 The emitter: fixed strings and sixteen hexadecimal digits

Two primitives, and nothing else reaches the output:

- `put_str(&[u8])`: bytes of a string the kernel was built with;
- `put_hex(u64)`: always sixteen digits, from a 16-byte table, most significant first.

Every line of the report is a fixed sequence of those (label, value, label, value). There is no decimal, no
padding rule, no `Display`.

**Two outputs, both without a lock:**

- **The UART.** A second handle on COM1 (the address is a constant), as the panic owner already uses
  (`serial.rs`, `uart_panicking`'s unlocked branch), with one change: the wait for the transmitter is a
  **bounded** poll, and a byte whose poll runs out is dropped and counted. The UART's own polling is today
  unbounded, which is the one wait F0a left in the serial route.
- **The screen.** The framebuffer's base, pitch, width and height are published once at `fb::init` in
  atomics (new: four words), so the reporter reads them with no lock at all and draws its lines with the
  built-in font into a fixed band at the top of the screen. It does not take `FB` or `CONSOLE`, does not
  call the progress console or `take_screen`, and draws no bar. A CPU that is mid-draw elsewhere can
  scribble over the band; the serial copy is the complete one. Nothing here can wait.

The log sink gets nothing: no staging, no flush. (F0a's staged-only copy is dropped; it was never written
out anyway.)

### 22.3 Its own claim, its own halt, and the second fatal

- **Claim.** The reporter claims the same word the panic claims (`PANIC_CPU`), by the same compare and
  exchange, so there is still exactly one unlocked writer and every other CPU halts at its next print
  (B0's gate, CP-125). A fatal entry that wins reports. It never enters `#[panic_handler]`.
- **The second fatal (relay 1059 item 3, relay 1065's list).** A fatal entry that loses the claim does not
  print. It stores its record into **its own slot of a per-CPU table** (indexed by the APIC id, one slot per
  possible CPU, each a fixed record and a "written" flag stored last), and halts. No lock, no wait, no
  shared cursor: a CPU writes only its own slot, once.
- **The winner prints the others.** After its own report the winner walks the table once and prints each
  written slot under `second fatal, cpu N:`, then walks it once more after a bounded delay (a fixed spin
  count), then halts. A record written after the second walk is in memory and not on the wire; that limit
  is stated. An ordinary `panic!` that owns the claim does the same two walks from the panic handler, after
  its own lines (its only new code), so a fatal on another CPU during a panic is not lost either.
- **A fatal inside the report** (the reporter itself faults): the entry loses the claim to its own CPU,
  finds its slot's flag already set or sets it, and halts. It never re-enters the emitter. This is what
  makes the graph free of cycles (22.5).
- **Halt.** `cli; hlt` in a loop, in the reporter's own last function: the shape the checker already
  accepts as a halt with a depth (`ends_in_a_halt_loop`). In a test kernel the last act before the halt is
  the exit port write (22.4).

### 22.4 Every fatal entry, in the product and in the test kernels

**Entries moved onto the reporter** (each replaces its `panic!` or its prints):

- the shared helper for the ring-0 exceptions and the machine check (`idt::fatal_kernel_trap`);
- both legs of the double fault (the inference-guard leg included);
- the terminal NMI;
- the stack canary's stop (`stack_canary::report`), which keeps its move to the timer stack;
- and, as they are built, P0b's switch assertion, R0's guard classifier, R1's nesting cap and canary. Those
  rungs call the reporter from the start; none of them adds a `panic!`.

**Not moved:** an ordinary `panic!` anywhere else. It keeps `core::fmt`, its handler and its one bounded
flush, and it is not bounded. What the stack-depth report says about a chain that ends in a panic is
unchanged ("ends where the panic begins").

**Test kernels.** Today a fatal trap in a test kernel prints and then calls a harness hook, of which
`idt.rs` has thirteen call sites; several format and exit through `debug_exit` (phase indicator, flush).
For the test kernels' graph to be closed too:

- Before a scenario provokes a fault it stores **what it expects** in one static: the kind, the vector, and
  the verdict to give (pass, or fail with a fixed reason string).
- The reporter's last step in a test kernel compares its record with that expectation, emits one
  `NEO_TEST/1 event=...` line with the same two primitives, writes the exit port, and halts. No
  `debug_exit`, no phase indicator, no flush, no `fmt`.
- The thirteen hooks become stores of an expectation before the fault. A hook that needs a number the
  record does not hold (a counter read after the trap) reads it into the record's `extra` words before the
  fault, or is given one of them. Each conversion is listed in F0b's PR; a hook that cannot be converted is
  named there as an exception, with its scenario excluded from the "closed" claim by name, not silently.

### 22.5 The bound: the checker's, against 20,480 bytes, and what fails it

**Relay 1065's fourth item.** For each fatal entry `E` and each code generation (the gate's, the product
image's, and the test kernels' for the entries with a test tail), the total

> hardware frame (48 bytes with an error code, 40 without) + alignment the CPU applies (up to 8) + the
> entry's assembly (its pushes and its alignment, from the checker's reviewed account for that stub) +
> the chain from `E`'s Rust body to the halt

must be at most the capacity of the stack it runs on: 20,480 bytes for the double-fault stack (the
double fault, and R0's software transfer onto it), the NMI's stack for the NMI, the machine check's own
stack from R4. For an entry that arrives on the interrupted stack (a ring-0 exception with no IST slot),
the same total is reported as what the report needs **below the fault's stack pointer**; that it fits is
not F0b's claim (R0's transfer is what makes it so for the interrupt stack's faults), and the report says
so by name.

**How the checker holds it** (new checker text, small, reviewed with F0b): `cargo xtask stack-depth
--bound-chain <entry> --within <bytes>` runs `--chain`'s walk and **exits non-zero unless all of**: no
transfer through a pointer; no cycle; no function without a frame; no function the check could not read;
the chain reaches **no panic entry** (`PANIC_PATHS`); the depth plus the entry's account is within the
limit. The list of fatal entries and their limits is a table in the tool, so the gate is one command.
Nothing is pruned with `--without`.

**What has to be true of the code for that to pass, and the main risk:**

- **No call through a pointer.** No `fmt`, no trait object, no closure passed as `dyn`. The font and the
  hex table are `static` arrays read by index.
- **No path to a panic.** In the gate's code generation the compiler adds overflow checks, bounds checks
  and the standard library's precondition checks (`ptr::write_volatile`, `slice::from_raw_parts`,
  `ptr::add`), each of which reaches `panic_nounwind` or `panic_fmt`. The reporter is therefore written
  with wrapping arithmetic, masked indices into power-of-two tables, and **port and memory stores through
  `core::arch::asm!`** (the port write already is). **This is the part most likely to need iteration:**
  whether Rust at opt-level 0 can be kept free of every such edge is not known until the checker prints
  the chain. The fallback, decided in advance: the two primitives and the glyph store are about sixty
  lines of assembly with a reviewed account in the checker, and the Rust above them only sequences calls.
- **No recursion.** A fault in the reporter goes to the second-fatal store (22.3), which is a leaf.
- **The frame of each function is recorded** (`.stack_sizes`), or it is assembly with an account.

### 22.6 Kill-switch

Feature `fatal-report-via-panic`: every fatal entry takes F0a's path (the flag, then `panic!` or the
test prints), and the reporter, the second-fatal table and the published framebuffer words are compiled
out. Product code generation with the switch on is text-identical to `main` with F0a (the equality check
of every rung, 17.9).

### 22.7 Discriminators and controls

Kept from F0a, on the new path, each with its control under the kill-switch where F0a's behaviour is the
failure, or under a test feature that restores the removed property:

1. **Serial lock held** (`fatal_report_holding_serial`), **sink installed and staged**
   (`fatal_report_no_flush`: now also no staging), **sink lock held**, **framebuffer lock held**, **terminal
   NMI with the serial lock held**: the report completes; the runner's transcript check holds the lines.

New:

2. **Console lock held and framebuffer lock held together, product order** (the case F0a's bar could wait
   on): the report completes on the UART and draws its band. Control: the kill-switch, with a second CPU
   holding the framebuffer lock for good: F0a's bar waits (timeout).
3. **Second fatal on another CPU**: CPU 1 takes a fatal trap while CPU 0 reports. The transcript holds CPU
   0's report and then `second fatal, cpu 1:` with CPU 1's vector and `rip`. Control: the table walk
   compiled out: the second line is absent and the runner's transcript check fails.
4. **A fatal inside the report**: a test hook faults in the emitter after the first line. The machine
   halts; the transcript holds the first line and no second report; the exit is the failure exit the
   scenario expects. Control: the re-entry guard removed: the report restarts (two first lines) and the
   transcript check fails.
5. **UART that never becomes ready** (a test feature makes the readiness poll always fail): the report
   ends, by the bounded poll, with bytes dropped and counted, and the screen band is drawn. Control: the
   unbounded poll: timeout.
6. **A peer in a sink write when the fatal begins** (relay 1059's counterexample A, as a witness and not a
   promise): the reporter completes without waiting for the peer. What the peer does is not asserted.
7. **The bound itself**: `--bound-chain` over the entry table passes for the three code generations. Its
   own negatives are host tests on fixtures: a pointer call under an entry, a cycle, a panic entry reached,
   a function with no frame, a total one byte over. And one against the real kernel: with the kill-switch
   on, `--bound-chain` on `fatal_kernel_trap` fails (F0a's chain is not closed), which shows the gate can
   see the difference.
8. **Measured**: the fill-and-scan figure from F0a's scenarios, on the new path, reported beside the
   checker's bound. The measurement must be at most the bound; a measurement above it fails the scenario
   and means the bound is wrong.

### 22.8 What F0b removes from F0a's limits, and what stays

| F0a limit (20.1) | After F0b |
|---|---|
| No stack bound | Bounded, per entry and code generation, enforced by the tool |
| A second CPU's fatal report is lost | Recorded per CPU without waiting, and printed by the owner, up to the second walk |
| The product panic's bar can wait on the framebuffer lock | No bar on a fatal report; the band is drawn without a lock. (An ordinary panic keeps its bar and that wait) |
| The UART's readiness poll is unbounded | Bounded, with drops counted |
| The screen copy can be lost to a held console lock | The band takes no lock; it can be overdrawn by a live CPU |
| Nothing about another CPU's in-flight I/O or its waits | Unchanged: not promised |
| An ordinary panic flushes and is not bounded | Unchanged |
| No output if the port, the screen or the stack is unusable; a failed double-fault delivery is a shutdown | Unchanged |

### 22.9 Size of the work, in the units of this project

- **Depends on:** F0a on `main`; the checker on `main` (PR #275), plus `--bound-chain` (new, reviewed with
  this rung). No kernel rung.
- **Cycles expected:** several on the gate's code generation, until the chain is free of compiler-inserted
  panic edges (22.5's risk); the product generation should follow at once. One more for the test-kernel
  hooks.
- **Gate:** full-alone (it touches `arch/x86_64/idt.rs`, the test harness, `sched/stack_canary.rs`). SMP
  core is touched only at the canary's stop, so its AAG takes a cross-family lens.
- **Pitfalls:** CP-125 (one unlocked writer: kept by sharing the panic's claim), CP-44 (no GS on any
  reporter path: the CPU id is derived, the table is indexed by it), CP-37 and CP-71 (no lock at all on the
  path, so both are guarded by construction). No new lock. One new invariant to name and guard: **a fatal
  entry reaches no panic and no pointer call**, guarded by `--bound-chain`.
- **Prior art to read before building, for the principle only:** Linux's NMI-safe console path and its
  `panic` handling of a second CPU's oops; FreeBSD's `kdb`/`panic` stopped-scheduler rule. Licences and
  dates go in the PR's table; no GPL code is copied.

### 22.10 Open, for the review of this section

1. **Whether an ordinary panic should also walk the second-fatal table** (22.3). It is three lines in the
   handler and closes "a fatal during a panic is lost"; it is also a change to every panic. Proposed: yes.
2. **Whether the test-kernel hooks' conversion belongs in F0b or in a rung after it.** Proposed: in F0b,
   since relay 1059 held a product-only fix insufficient; with the per-hook exception list as the valve.
3. **The assembly fallback** (22.5): acceptable in advance, or to be asked again if needed.
4. **The band's place on the screen.** Proposed: the top rows, over whatever is there; the photo protocol
   for the Zenbook reads it from there.
