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

- Every **machine-fatal entry** (the ring-0 exceptions and the machine check through the shared helper,
  the inference-guard leg of the double fault, the stack canary) sets one global flag before it prints.
- **The terminal NMI does not set the flag** (changed after #271 landed; relays 1065 and 1069). It halts
  one CPU and the machine goes on, so the sink stays open for the others. What keeps the NMI's own CPU from
  block I/O is #271's per-CPU terminal mark: its prints only stage, and **no flush starts on a CPU in a
  terminal trap** (`block_sink::terminal_cpu_never_flushes`: `flush`, `flush_pending`, the panic's flush,
  `flush_locked` and the degradation marker all return there, before any lock; the test kernels' phase
  indicator is not drawn there either). The NMI marks before any print, **after** the unknown-GS mark and
  the shutdown park: marking each CPU a shutdown parks could fill the terminal table, past which every CPU,
  the one shutting down included, only stages.
- After the flag the **reporting CPU** reaches the log sink's device by no route, waits for neither sink
  lock, does not wait for the serial lock, and waits for neither the console lock (the panic takeover's
  last acquisition is a bounded try) nor, in a test kernel, the framebuffer lock (no phase indicator is
  drawn).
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
- **That a trap's line and a panic owner's output never overlap** (relay 1069 item 3; both limits are older
  than F0a and are CP-125's). A framebuffer build has no panic gate, so a non-owner CPU's NMI line still
  writes the UART while the owner prints. In a serial-B0 build a claim that lands after a CPU's gate load is
  not seen by that CPU's one section. F0b's shared claim owns both (22.8).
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

## 22. F0b: the closed fatal reporter (design; nothing built; second version, after relay 1068)

F0a (PR #273) made the fatal report stop starting block I/O and stop waiting on locks. It has no stack bound
and cannot get one: it reports through `panic!`, so through `core::fmt` (three calls through pointers), the
ordinary panic handler (a cycle: code under it can panic), and two sink routes a run-time flag cuts. F0b
replaces that path for fatal entries with one whose whole call graph is closed, and has the checker hold it
to the stack it runs on.

Relay 1068 (`Plans/RETURN-2026-12-25-ot134-f0b-design-janus.md` on `main`) read the first version of this
section and held it **not ready**. This version answers its "must change first" list; 22.11 maps each item
to where it is answered. The four open questions are ruled yes (22.10). **No F0b code is written until this
section is re-reviewed.** Relay 1070 re-read it and left two items, answered in place (22.11, second table).

Source references below: "F0a" is PR #273's branch at `78ff94666`; "main" is `origin/main` at `6aced8180`
(it holds #271, #265 and the checker, #275).

### 22.1 What a fatal entry hands over: a record, not a format string

A fatal entry fills a fixed record and calls one function that never returns. The record is plain words:

| Field | Content |
|---|---|
| `kind` | one of a closed set, each with a fixed string: the exception names, `NMI`, `MACHINE_CHECK`, `kernel thread stack overflow`, `inference stack overflow`, and one per halt later rungs add (`switch at non-zero interrupt depth`, `interrupt stack overflow`, `interrupt stack underflow`, `fault inside the interrupt stack`, `interrupt nesting cap`) |
| `flags` | which of the fields below hold a value: `FRAME`, `ERROR_CODE`, `CR2`, `NAME`, and how many `extra` words |
| `vector`, `error_code` | the vector; the error code when `ERROR_CODE` is set |
| `rip`, `cs`, `rflags`, `rsp`, `ss` | the CPU's frame, copied as five words, when `FRAME` is set |
| `cr2`, `link_rip` | the fault address when `CR2` is set; `rip` with the load slide removed |
| `cpu` | the APIC id, derived without GS (`block_sink::apic_id_by_cpuid`'s derivation) |
| `detail` | one word of small scalars whose packing is fixed per kind (below) |
| `extra[4]` | up to four `u64`, each with a fixed label chosen by the kind |
| `name` | at most one `&'static str` the entry already holds, as a pointer and a length |

**No field is a call target.** There is no `fmt::Arguments`, no `&dyn`, no closure, no function pointer.
`name` is a pointer to bytes the kernel was built with: the emitter reads at most 32 of them and calls
nothing through it.

**The canary's record (relay 1068, 22.1).** The canary's word is 128 bits and its report says where the
damage was seen; the first version lost the high half and the site. Its packing is fixed:

| Canary field | Where |
|---|---|
| value, low and high halves | `extra[0]`, `extra[1]` |
| stack floor | `extra[2]` |
| thread id | `extra[3]` |
| site (switch or timer) | `detail` bits 0 to 7, the same values `stack_canary::pack` uses today |
| index of the damaged word | `detail` bits 8 to 15 |
| thread name | `name` |

The stack's top (`floor + STACK_SIZE`) and the damaged word's address (`floor + index * 16`) are derived by
the emitter with wrapping arithmetic from those captured scalars; nothing is read from the overflowed stack.
That is every value F0a's message prints (`stack_canary::report`).

**A software stop has no CPU frame.** The canary's stop moves to the timer stack by registers and has no
new five-word frame; neither has P0b's switch assertion. Such a record leaves `FRAME` clear, its frame words
are zero and are not printed, and nothing is fetched from the stack that was left. `link_rip` may still be
set from a return address the stop's own code holds in a register. No general register dump is added: F0a's
reports have none.

### 22.2 The emitter: fixed strings and sixteen hexadecimal digits

Two primitives, and nothing else reaches the output:

- `put_str(&[u8])`: bytes of a string the kernel was built with;
- `put_hex(u64)`: always sixteen digits, from a 16-byte table, most significant first.

Every line of the report is a fixed sequence of those (label, value, label, value). There is no decimal, no
padding rule, no `Display`.

**The UART, without a lock.** A second handle on COM1 (the address is a constant), as the panic owner
already uses (`serial.rs`, the unlocked branch of the panic's UART write), with one change: the wait for the
transmitter is a **bounded** poll, and a byte whose poll runs out is dropped and counted (the count is
printed at the end by the same bounded route, and kept in a static).

**The screen, without a lock: one published descriptor (relay 1068, 22.2).** Four separately stored words
are not one descriptor: a fatal between two of the stores would see a base with a zero pitch. The protocol:

1. `fb::init` validates the mode first: 32 bits per pixel, a non-zero base, `pitch >= width * 4`, and room
   for at least one glyph row and one glyph column. A mode that fails any of these is **not published**.
2. It stores width, height and pitch, then stores the base **last, with release ordering**. The base is the
   ready flag: zero means "no screen".
3. The reporter loads the base **with acquire ordering first**. Zero: it skips the screen at once, no wait.
   Non-zero: it then reads the three geometry words, which were stored before the base.
4. Every glyph store is clipped twice: to the band, and to the published allocation (`y < height`,
   `x + 4 <= pitch`, `x < width * 4`). The band is `min(height, lines * glyph height)` rows at the top and
   `width / glyph width` columns; a longer line is cut at the last whole glyph.

**Precondition, stated as F0b's:** the published mapping and geometry never change. `fb::init`'s contract
already requires a framebuffer that lives for the kernel's lifetime (`kernel/src/drivers/fb/mod.rs`, the
safety comment on `init`), it installs the state once, and the driver has no run-time mode change. A change
of console ownership (the progress console, Atrium) is only a competing drawer. A future real mode change
that unmaps the old base cannot be made safe by this descriptor: it needs its own publication protocol
before it is enabled, and F0b's PR says so in the driver.

**What the two outputs do not promise** (this replaces "the serial copy is the complete one"):

- **The UART copy can lose bytes** to the bounded poll (counted), and **can interleave** with one section of
  a writer that was admitted before the claim: CP-125's accepted limit, which the shared claim does not
  revoke.
- **The band can be overdrawn** by a CPU that is mid-draw, or by one that draws before it halts at its gate.
- Neither output needs an interrupted lock holder to resume, and neither waits.

The log sink gets nothing **from the reporting CPU**: no staging, no flush, and no call from a fatal
entry into the ordinary log.

**The one durable copy (PM's ruling on the NMI, 2026-12-26).** A terminal NMI halts one CPU and the machine
goes on, so its record can still reach the log, written by a CPU that is alive. Where an ordinary CPU
already drains pending log work (`flush_pending`), it looks for slots that are `READY` and not yet logged.
It reads `state` with acquire ordering and never reads a slot that is `WRITING`.

**Reserve, offer, commit (relay 1072 item 7).** The slot's `logged` word has three values: not logged,
reserved by one reader, logged. The reader reserves by compare-exchange, so two drains never deliver the
same record. It then offers the record's **whole** line to the sink's staging buffer through a route of its
own that says whether the line was accepted (`accept_fatal_record_line`; the ordinary `write_fmt` drops a
line it cannot take and says nothing, and is unchanged for every other caller). Accepted: the reader
commits the slot as logged, and the flush that follows writes the line out. Refused (either sink lock held,
a flush in progress, no sink installed yet, a degraded sink, no room for the whole line): nothing is
staged, the reservation is given back, and a later drain offers it again. So a record is delivered at most
once, and a drain that could not deliver it does not consume it. The route never waits and never starts
block I/O. **Stated limits:** after acceptance the line is an ordinary staged line, so a device failure at
its flush is the sink's ordinary limit; and a reader whose CPU halts between the reservation and the commit
leaves that one record unlogged for good. A machine-fatal report (an
exception, the canary) stops the machine, so nothing drains after it: its record is on the UART and the
band only, as above.

### 22.3 The claim, the slot, the halt, and who may end a test run

**Entry actions kept (#271, #265).** Every fatal entry keeps, in today's order, the unknown-GS mark
(`held::enter_unknown_gs`) and the terminal mark (`log::enter_terminal_trap`), and the NMI keeps its
shutdown park ahead of the terminal mark (relay 1069 item 4). The reporter does not undo them, reads no GS,
and does not reuse the terminal table: that table decides log staging and has its own overflow rule; it is
not a diagnostic record.

**Where the marks' write side lives ("M1"; PM's ruling, 2026-12-26, after the build found 22.5's gap).** As
they were written, the marks cannot be on a closed path in the gate's code generation: measured on `main`,
`block_sink::enter_terminal_trap` reaches `panic_bounds_check` (10,712 bytes over 30 frames, not a bound).
So the two marks' words (the held-spin state word; the terminal table and its count) and the two functions
that write them on entry move into the reporter's crate (22.5). `held::enter_unknown_gs` and
`log::enter_terminal_trap` become thin wrappers over those. **Nothing else changes:** every reader, the
order of the marks, the table's overflow rule and every scenario and control of #271 and #265 are as they
were. Leaving the marks where they were and starting the bound at the reporter call was considered and
refused: the invariant "a fatal entry reaches no panic" would then be stated with a hole in it. With the
kill-switch the marks are compiled exactly as before, in their own files.

**Interrupts.** The reporter's first instruction is `cli` (a trap gate already has IF clear; the canary's
software stop does not). That excludes maskable interrupts only. An NMI, a machine check or a fault in the
reporter can still re-enter; the state machine below is for those.

**Which CPU this is (relay 1070, item 3).** The first version of this paragraph named
`apic::cpu_from_own_lapic_id()`. That helper reads the local APIC before it searches, and the APIC's base is
unset from trap install (`main.rs`, `arch::init_traps`) until the boot CPU's APIC init: a fatal in that
window would hit the helper's assertion, or read an address derived from physical zero. It is not used.
The lookup is:

1. **Identity from CPUID only.** The x2APIC id from leaf `0xB` when that leaf exists and is populated,
   otherwise the initial APIC id from leaf 1: the derivation the panic's claim already uses
   (`serial::cpu_apic_id`, `progress_logic::panic_cpu_id`), so "the claim is held by this CPU" compares like
   with like. CPUID is always executable in long mode; it touches no LAPIC register, no MSR and no GS. The
   reporter executes the instruction through `asm!` and derives the id with shifts and masks of its own; a
   host test holds that derivation equal to `panic_cpu_id`'s.
2. **A bounded search of the registration table.** `apic::LAPIC_IDS` is 64 atomic words (one per possible
   CPU, "invalid" until that CPU is registered). The reporter loads each once, in order, with a masked
   index: at most 64 loads, no lock, no call. The first word equal to the identity gives the slot index.
3. **No match: the early or unregistered outcome.** That is the boot CPU before its registration (the
   window above, and everything earlier once traps are installed), an AP before its own registration, or a
   CPU the table does not hold. Such a CPU uses **one shared early set** of the per-CPU words below. It takes
   the set by a compare-exchange of `early_owner` from zero to its identity plus one:
   - it wins, or the word already holds its own identity (the same CPU, re-entered): the early set is its
     slot, with the same `depth`, `state`, `record` and `nested` rules as any other slot. Before the boot
     CPU registers, only the boot CPU runs, so in that window the early set is the boot CPU's;
   - another unregistered CPU holds it: this CPU adds one to a global `UNRECORDED` count and halts, with no
     store and no output (the minimal tail's depth).

   The owner's walks include the early set, printed as `second fatal, cpu unregistered id=<identity>:`, and
   print the `UNRECORDED` count after the second walk.

**What an early CPU's report is.** Nothing else changes for it: it runs the same four outcomes on the early
set's `depth`, claims the same word, and as owner it reports. The UART half needs `serial::init` to have
run, which is before trap install, so a fatal anywhere a trap can be taken has the UART (the reporter still
checks the port's ready and present words first and skips the UART, counted, when they are clear). The
screen half follows 22.2: no published base, no screen store. So group 9's "a fatal before the framebuffer
is published reports on the UART" holds in the early window too, and its scenario for that case is placed
there (22.7, group 9a). **Exit authority is unchanged:** an early CPU that owns writes the verdict exit
after its walks; a reporter fault on it writes `EXIT_REPORTER_FAULT` with the early set's state; an early
CPU that loses, or that finds the early set taken, writes nothing.

**The lookup is inside the gate.** It is part of every reporter chain 22.5 bounds: the CPUID instruction,
the derivation, the 64-load search and the `early_owner` exchange are in `P`, `T1` and `T2`, with no call
through a pointer and no path to a panic (no assertion, no bounds check: the index is masked).

**Per-CPU reporter words** (statics in `.bss`, mapped from boot and never unmapped; indexed as above):

| Word | Values |
|---|---|
| `depth` | how many times a fatal entry has run on this CPU (`fetch_add`) |
| `state` | `EMPTY`, `WRITING`, `READY` |
| `record` | the fixed record of 22.1; written only between `WRITING` and `READY`, immutable after |
| `nested` | one word: the first nested entry's kind, vector and the low 40 bits of its `link_rip`, written by one compare-exchange from zero |
| `nested_more` | a count of nested entries after the first |

**The claim.** One word shared with the panic (`PANIC_CPU` in serial-B0 builds, the progress console's
claim in framebuffer builds; each feature family keeps its own gates). The reporter claims it by the same
compare-exchange and does not call the screen takeover to get it. Four outcomes, decided in this order:

| On entry | The CPU does |
|---|---|
| `depth` was already 2 or more | **halts at once**: no store, no output (the minimal tail) |
| `depth` was 1 (this CPU is already in the reporter) | **nested path**: publishes what it can (below), never calls the emitter, and applies the exit rule below |
| `depth` was 0 and it wins the claim, or the claim is already held by **this** CPU (an ordinary panic owned it and was interrupted) | **owner path**: reports, walks the table twice, halts. The panic it interrupted never resumes |
| `depth` was 0 and another CPU holds the claim | **loser path**: publishes its record into its slot, halts. No output, no exit write |

**The terminal NMI does not claim (PM's ruling C, 2026-12-26; this changes what relays 1065, 1069 and 1071
reviewed for the NMI).** "A terminal NMI halts one CPU and the machine goes on" is settled, and a claim
would stop every other CPU at its next print. So the NMI enters the reporter in a **non-claiming mode**:

| On entry (terminal NMI, `depth` was 0) | The CPU does |
|---|---|
| no claim is held | prints its record with the lock-free emitter, publishes the record to its own slot, halts. It takes no claim and leaves the claim word untouched |
| the claim is held by **this** CPU (the NMI interrupted the panic or the report that owns the output) | the owner path of the table above |
| the claim is held by another CPU | the loser path: publishes, halts, no output |

The `depth` rows of the table above apply to it unchanged. **Accepted limits, by name:** (1) the unclaimed
NMI print can interleave on the UART with a live writer, because nothing stops that writer; (2) there is no
call from the NMI handler into the ordinary log: the durable copy is made by another CPU (22.2).

**Publishing a slot (loser path, nested path, and the non-claiming NMI after its print).** No lock, no wait, no spin on `WRITING`:

1. `state.compare_exchange(EMPTY, WRITING)`.
2. On success: copy the record into the slot with plain stores, then `state.store(READY)` with release
   ordering, then halt.
3. On failure (the slot is `WRITING` or `READY`: only this CPU ever writes it, so this is a nested entry):
   **do not touch the record.** Write `nested` by compare-exchange from zero; if that fails too, add one to
   `nested_more`. Halt.

A reader (the owner's walk) loads `state` with acquire ordering and reads the record **only** when it sees
`READY`. It never reads a slot that is `WRITING`.

**Interrupted at each stage** (an NMI, a machine check or a fault on CPU B while B publishes; in every case
the nested entry halts B, so B's outer code never resumes):

| B is interrupted | What the slot holds, and what the owner prints |
|---|---|
| before step 1 | the nested entry wins step 1 and publishes **its own** record: `READY`, the nested trap's record. The first trap's record is lost; `depth` is 2 and the line says so (`depth=2`) |
| between step 1 and the `READY` store | the slot stays `WRITING` for good; `nested` names the nested trap. The owner prints `second fatal, cpu N: record incomplete` and the `nested` word. The half-copied record is never read |
| after the `READY` store | the first record, intact, and `nested` |
| in step 3 itself | `depth` is 2 on that entry: the minimal tail. Nothing more is recorded |

**The owner's two walks.** After its own report the owner walks the slots once and prints each `READY` one
under `second fatal, cpu N:`, each line with that CPU's `depth` word; waits a fixed spin count; walks once more and prints each `READY` slot it has
not printed, and each slot still `WRITING` as `record incomplete`. A slot is printed **at most once** (a
bit per slot on the owner's stack), so a transcript count has one meaning. A record published after the
second walk's look at its slot is in memory and **not on the wire**.

**An ordinary panic that owns the claim walks the same way** (22.10, question 1): after its primary lines
(banner, message, location) and before its flush, its bar and any test exit. That is its only new code and
it is behind the kill-switch. Its limits, stated with it:

- a fatal on **another** CPU during a panic is published, and printed only if the panic reaches its walks;
- a fatal on the **panic owner's own** CPU takes the owner path above: the reporter reports and walks, and
  the panic's remaining tail (its flush, its bar) never runs;
- an ordinary panic can still stop in its existing unbounded tail after the walks.

**Halt.** `cli; hlt; jmp` back to the **`cli`**, in the reporter's own last function (the checker's accepted
shape needs the `cli` inside the span of the backward jump; the checker is not relaxed to accept less), with no call and no stack
movement inside: the shape the checker accepts as a halt with a depth (`ends_in_a_halt_loop`). The checker
is run on the **emitted** body in each code generation; a Rust `loop` is not taken as proof of the shape.

**Who may end a test run (relay 1068, F3b).** In a test kernel:

- **Only the owner writes the exit port for a verdict**, and only after its second walk. A loser publishes
  and halts with no exit write, so a remote CPU's expected trap cannot end the run before the owner's
  report and the second-fatal evidence are out.
- **A nested entry on the owner's CPU** (the reporter itself faulted) writes a **third exit code**,
  `EXIT_REPORTER_FAULT`, never the success code, whatever expectation was armed. Its low bits carry the
  slot's final `state` and whether `nested` was written, so the runner can check the slot without the
  emitter being called again. The runner fails every scenario that exits with it except the one written to
  provoke it (22.7, group 4), and that one checks the bits.
- A nested entry on a loser's CPU, and the minimal tail, write nothing: the owner ends the run.

**Assumptions, named.** The per-CPU words are resident (`.bss`, mapped at boot, never paged or unmapped). A
fault in the minimal tail itself (one atomic add, a compare, the halt) means the hardware or the kernel's
own text is unusable, and is not survived. Repeated hardware entry beyond what 22.5 composes ends in a
double fault and, if that cannot be delivered, a shutdown; that limit is F0a's and stays.

### 22.4 Every fatal entry, in the product and in the test kernels

**Entries moved onto the reporter** (each replaces its `panic!` or its prints):

- the shared helper for the ring-0 exceptions and the machine check (`idt::fatal_kernel_trap`);
- both legs of the double fault (the inference-guard leg included);
- the terminal NMI (its line today takes `serial::print_terminal`), in the non-claiming mode of 22.3: it
  is a row of the gate's table on its own stack, and it is the one entry whose record an ordinary CPU later
  copies to the log (22.2);
- the stack canary's stop (`stack_canary::report`), which keeps its move to the timer stack;
- and, as they are built, P0b's switch assertion, R0's guard classifier, R1's nesting cap and canary. Those
  rungs call the reporter from the start; none of them adds a `panic!`.

**Not moved, and kept distinct:** an ordinary `panic!` anywhere else keeps `core::fmt`, its handler and its
one flush **attempt** (the attempt's lock tries are bounded; the device write it starts is not, and nothing
here says it is). User-copy fixups that return, ring-3 containment (the process is killed, the kernel goes
on) and the quiet shutdown park of an NMI are not fatal reports and do not reach the reporter.

**Test kernels: arm before, observe after (relay 1068, 22.4).** The first version let a scenario read a
needed counter into the record *before* the fault. That cannot detect an event during the report (a device
flush, the stack the report wrote, the route an NMI took). The rule now:

- **Before** the fault a scenario stores one **expectation** in a static: the kind and vector it expects,
  and which **observer** runs after the report.
- **After** the report the reporter's test tail runs that observer: one arm of a closed `match`, each a
  fixed, direct, bounded read (table below), with its frames in the closed account. Then it emits one
  `NEO_TEST/1 event=...` line with the two primitives and, if it is the owner, writes the exit port.
- **Unarmed, or a different kind or vector: FAIL**, by name (`unexpected_trap`). A matching kind and vector
  alone passes only the observer `None`; a scenario that asserts more names its observer.

| Observer | What it reads after the report | Bound |
|---|---|---|
| `None` | nothing | |
| `DeviceFlushesUnchanged` | the count of flushes that reached the device, against the count stored at arming | one load |
| `StackWritten` | the fill-and-scan of the stack the report ran on, against the checker's bound for that entry (22.7, group 8) | a scan of at most the stack's size |
| `OwnerRoute` | serial B0's "the write was forced" word (the NMI took the owner's route after the claim) | one load |
| `InferenceGuard` | the guard that was hit, and the inference stack's high-water mark (printed) | two loads |
| `BandPixels` | a fixed set of framebuffer pixels in the band, against the glyphs the line must have drawn | a fixed count of reads |
| `ScreenAbsent` | three words the reporter's screen step leaves: the count of glyph stores (must be 0), the count of "no base, skipped" decisions (must be 1), and the test witness `geometry_read_while_publishing` (must be clear; 22.7, group 9) | three loads |

**The hooks in `idt.rs`, one by one** (F0a, `kernel/src/arch/x86_64/idt.rs` at `78ff94666`; relay 1068 counted
thirteen at `3b81f3f8e`, and the list is the same, with the `FATAL_GP_SEEN` store counted as the
thirteenth):

| # | Call site (function) | Returns or diverges today | What it asserts | Under F0b | Control kept |
|---|---|---|---|---|---|
| 1 | `fatal_kernel_trap` → `ring0_fault_reached_halt` | diverges, before any print | armed, and the vector is `#UD` | expectation `#UD`, observer `None` | OT-83's own (the kill path instead of the halt) |
| 2 | `fatal_kernel_trap` → `FATAL_GP_SEEN` store | returns | marks the `#GP` for the panic's verdict (`fb_gp_holding_serial`: the panic screen appeared with the serial lock held) | **re-specified**: a fatal `#GP` no longer reaches the panic screen. The scenario becomes "the report's band is drawn and its lines are out with the serial lock held", observer `BandPixels`. The panic screen's own assertions stay in `fb_panic_holding_serial` (an ordinary panic), unchanged | the kill-switch runs the old scenario text unchanged |
| 3 | `fatal_kernel_trap` → `fatal_report_printed` | diverges, after the trap lines | the lines came out with the lock held; stack written is non-zero and under the limit | expectation `#UD`, observer `StackWritten`; the runner's transcript check stays | each F0a scenario's own |
| 4 | `fatal_kernel_trap` → `unexpected_trap` | diverges: FAIL | any other ring-0 trap fails the scenario by name | the test tail's default | none needed (it is the failure) |
| 5 | `general_protection` → `syscall_msr_trap` | returns or diverges | reads the **actual** GS base at trap time; decides the scenario before any print | **named exception: not converted.** It runs before the reporter, in two probe scenarios whose trap must not be read as an expected fatal | its own (CP-47, CP-48) |
| 6 | `page_fault` → `syscall_msr_trap` | as 5 | as 5 | named exception, as 5 | as 5 |
| 7 | `page_fault` → `handle_page_fault` | **returns** when nothing is armed; diverges for an expected SMEP, SMAP or shootdown fault; also does returning trace work | expected page faults, by `cr2` and error code | **named exception: not converted.** These are expected, non-fatal page faults decided before the fatal classification; they keep `pass`/`fail` | their own |
| 8 | `double_fault` → `syscall_msr_trap` | as 5 | as 5 | named exception, as 5 | as 5 |
| 9 | `double_fault` (inference guard) → `inference_stack_overflow_trap` | diverges | armed, and the low guard was hit; prints the high-water mark | expectation `inference stack overflow`, observer `InferenceGuard` | its own |
| 10, 11 | `virtio_blk_msi_interrupt_body` → `irq_sink_flush::enter`, `leave` | return | #271's depth witness | **not a fatal hook**; untouched | #271's |
| 12 | `nmi` → `fatal_report_printed` | diverges | the NMI's line came out; with a sink, no flush reached the device (`fatal_report_nmi_sink`) | expectation `NMI`, observer `DeviceFlushesUnchanged` or `None` | F0a's two (`fatal-report-flushes`, `fatal-report-terminal-flushes`) |
| 13 | `nmi` → `serial_b0_nmi_verdict` | diverges | the NMI on the panic owner's CPU printed by the owner's forced route | expectation `NMI`, observer `OwnerRoute` (the claim is held by this CPU: the owner path, 22.3) | **the B0 NMI-window control is kept under its own feature**, with the old waiting print, as relay 1065 required |

Also converted, outside `idt.rs`: the panic handler's `fatal_report_no_flush_verdict` (its scenarios no
longer panic; expectation `#UD`, observer `DeviceFlushesUnchanged` and `StackWritten`), and
`unexpected_trap`'s callers.

**Scenarios outside the "closed" claim, by name:** the two CP-47/CP-48 probe scenarios
(`syscall_nt_masked`, `compat_mode_unreachable`) and every scenario whose verdict is an expected page fault
through `handle_page_fault`. Their trap paths end in the harness's `pass`/`fail`, which format and flush.
The bound of 22.5 is claimed for the reporter and the entries that reach it, in the product and in every
other test kernel; it is **not** claimed for those paths, and their assertions and controls are unchanged.

**The runner's transcript check** (`check_fatal_report_transcript`) is rewritten for the fixed record lines
and keeps its rule: the evidence must be on the transcript **before** the verdict line. Values that were
decimal (`stack_written`) become sixteen hex digits.

### 22.5 The bound: the checker's, against the stack it runs on, with re-entry composed in

**What is bounded.** For a fatal entry `E` the bounded chain is:

> hardware frame (48 bytes with an error code, 40 without) + alignment the CPU applies (up to 8) + the
> entry's assembly (its pushes and alignment, from the checker's reviewed account for that stub, counted
> once: the existing shim accounts already hold some of these) + the frames from `E`'s Rust body down to
> its call of the reporter, **record capture and classification included** + everything the reporter calls,
> to the halt.

`E`'s body also has paths that are not fatal (a ring-3 kill, a fixup, an expected test fault). Those have
returned, or diverged elsewhere, by the time the reporter is called; they are the body's bound (R0 and
later), not this one.

**Three figures per code generation**, each a closed chain:

- `P(E)`: the owner path from entry `E`, the deepest of the four outcomes;
- `T1`: the worst nested or loser path, from the worst entry that arrives **on the current stack** (a
  ring-0 exception with no IST slot), with its own hardware frame, alignment and stub;
- `T2`: the minimal tail, from the same worst entry.

Each figure includes the CPU lookup of 22.3 (the CPUID derivation, the table search, the early set's
exchange), which every outcome runs first.

**The composed requirement (relay 1068, 22.5).** A fault in the reporter is in scope, and a ring-0
exception without an IST slot arrives on the stack the reporter is using. Two independent bounds that each
fit can overflow together. So, for every stack `S` and every entry `E` that reports on `S`:

> `P(E) + T1 + T2 <= capacity(S)`

with `capacity` 20,480 bytes for the double-fault stack (the double fault, and R0's transfer onto it), the
NMI's stack for the NMI, the machine check's own stack from R4. `depth` (22.3) is what makes two tails the
most that can stack: the second re-entry takes the minimal tail, and a third takes it again from at most
the same depth only if the minimal tail itself faulted, which is the unsurvived case named in 22.3.

- A re-entry through an **IST vector onto the stack already in use** (a double fault while reporting a
  double fault) restarts at that stack's top: it overwrites the outer frames, which never resume, and adds
  no depth. It needs `T1 <= capacity(S)`, which the requirement implies.
- A re-entry onto a **different** stack is that stack's own row.
- For an entry that arrives on the **interrupted stack** (a ring-0 exception with no IST slot), the tool
  reports `P(E) + T1 + T2` as the bytes needed **below the fault's stack pointer**. That they are there is
  not F0b's claim (R0's transfer is what makes it so for the interrupt stack's faults); the report says so
  by name.
- A fatal that interrupts an **ordinary panic** adds its `P(E)` to whatever the panic was using, which is
  not bounded. Not promised.

**How the checker holds it** (new checker text, reviewed with F0b): `cargo xtask stack-depth --bound-fatal`
reads a table in the tool (entry, stack, capacity, generation) and **exits non-zero unless, for every
chain**: no transfer through a pointer; no cycle; no function without a frame; **no function with unread
code** (collected for every function in the chain: today's `whole_chain` does not collect
`function.unread`, the ordinary bound does, so this is written and tested, not assumed); no path to a panic
entry (`PANIC_PATHS`); the halt has the accepted shape; and the composed sum is within the capacity. The
instruction and stack-movement validation the checker already applies stays on. Nothing is pruned with
`--without`. If the tool cannot compute `T1` and `T2` as separate chains, it uses `P` for each (`3 P`),
which is only stricter.

**What has to be true of the code, and the main risk:**

- **No call through a pointer.** The font and the hex table are `static` arrays read by index.
- **No path to a panic**, in the record-building, slot-indexing and test-tail code as much as in the
  emitters.
- **This cannot be had in the kernel crate's own code generation; the reporter is a crate of its own
  (corrected while building; PM's ruling, 2026-12-26).** This paragraph first said the reporter would be
  kernel Rust kept clean by wrapping arithmetic and masked indices, with assembly as the fallback, and
  called it the main risk. Measured with the checker on `main`'s gate kernel (opt-level 0, debug
  assertions), it is not a risk but a certainty:
  - one atomic store (`block_sink::fatal_report_begins`) reaches `panic_fmt` through
    `core::sync::atomic::atomic_store`'s invalid-ordering arm: 10,792 bytes over 32 frames, not a bound;
  - one atomic load (`fatal_report_begun`) does the same through `atomic_load`;
  - one index (`enter_terminal_trap`) reaches `panic_bounds_check`.

  The reporter needs all three. So it, its per-CPU words, the published framebuffer words and the marks'
  write side (22.3) are a small `no_std` crate, `neo-fatal`, with a **profile override of its own** in the
  workspace `Cargo.toml` (as `core`, `alloc` and about twenty other crates already have): opt-level 3,
  debug assertions off, overflow checks off, one codegen unit.
  - **It is one code generation, linked into every kernel, and the gate checks it in each.** Where this
    section says "per code generation", read: the same reporter code, checked in the gate's kernel and in
    the product kernel, each with that kernel's own entry prefix. Measured on the spike (the marks, the
    claim's compare-exchange, the CPUID lookup with its 64-load search, the halt): every chain is closed in
    both kernels (the whole spike: 32 bytes over 2 frames), and the seven functions disassemble to the same
    instructions in both, addresses aside. Without `codegen-units = 1` in the override one compare differed
    between the two; with it, none.
  - **The kernel hands its own words in as plain references** (the claim word, the registration table).
    Nothing handed in is called: no function pointer, no trait object, no `fmt`.
  - **The override must not be dropped silently.** The crate refuses to compile with debug assertions on,
    and a host test holds the override's lines in the workspace `Cargo.toml`. A gate that passed on a
    differently built crate would prove nothing.
  - Still Rust a reviewer can read, which assembly would not be. Assembly stays the fallback for any piece
    that does not come out clean, with a reviewed account in the checker and the same gate.
- **Which paths the sum takes (path-based, as the first paragraph of this section already excludes the
  non-fatal paths).** From an entry `E`: the hardware frame and alignment, `E`'s stub, `E`'s own frame and
  those of the functions on the call path from `E` to the reporter's entry, then everything the reporter
  reaches. **In:** the marks (now closed), record capture, the reporter. **Out:** every other callee of
  `E`'s body: the ring-3 kill, the fixups, the expected test faults, the observability counters. Those have
  returned or diverged elsewhere before the reporter is called; their depth and their panic edges are the
  body's bound (R0 and later). F0b's PR lists, per entry, which calls are in and which are out.
- **No recursion.** A fault in the reporter takes the nested path, which never calls the emitter.

### 22.6 Kill-switch

Feature `fatal-report-via-panic`: every fatal entry takes F0a's path, and the reporter, the per-CPU words,
the published framebuffer words and the ordinary panic's walks are compiled out. #271's and #265's entry
marks stay either way, and with the switch they are compiled in their own files exactly as before M1
(22.3), so the comparison below is not disturbed by where their words live. Equality is checked, per code generation, against **the exact baseline that holds
F0a** (`main` once #273 has landed), not against a `main` without it.

### 22.7 Discriminators and controls

Each row names the control that fails when the property is removed.

1. **F0a's seven scenarios, on the new path** (serial lock held; sink installed and staged; sink lock held;
   framebuffer lock held; terminal NMI with the serial lock held; terminal NMI with a sink; terminal NMI
   with the framebuffer lock held). Their **post-report** observers are kept (22.4). The three NMI
   scenarios, and `fatal_report_nmi_timing`, run the non-claiming mode: the record is printed, the slot is
   `READY`, the claim word is still free, and no flush reached the device from the NMI's CPU. The durable
   copy has its own scenario, `sink_gate_nmi_stage` re-specified (and again after relay 1072 item 11):
   the NMI's CPU publishes and halts with the sink's buffer nearly full and no device write. Then a drain
   with the sink's lock held must be refused and must leave the record unlogged; then three threads drain
   two thousand times each, and the log must have accepted the record's whole line exactly once. The
   runner reads the sink's disk: exactly one line for that slot, with the kind, CPU, vector, `rip`, `rsp`
   and `link_rip` of the record the NMI's CPU printed. Controls: `fatal-slot-log-off` removes the reader
   (`nmi_record_not_logged`); `fatal-slot-log-drops` marks the slot logged and delivers nothing
   (`nmi_record_not_accepted`). Controls: under the
   kill-switch each fails as F0a's own control does, and a test feature that puts the wait or the flush
   back into the reporter fails each by its observer.
2. **Console lock and framebuffer lock held together, product order.** The report completes on the UART and
   draws its band (`BandPixels`). Control: the kill-switch with a second CPU holding the framebuffer lock
   for good: F0a's bar waits (timeout).
3. **Second fatal on another CPU, published before the owner's walk.** The transcript holds the owner's
   report and `second fatal, cpu 1:` with CPU 1's vector and `rip`. Control: the walk compiled out: the
   line is absent and the runner fails. (Partial publication and nesting are group 4; the late store is a
   stated limit.)
4. **The reporter faults, and a slot is interrupted at each stage** (relay 1068, group 4 and F3a):
   - **4a, the owner faults in the emitter after its first line.** The run ends with
     `EXIT_REPORTER_FAULT` whose bits say `READY`; the transcript holds one first line and no second
     report. Controls: the slot store compiled out (the bits say `EMPTY`: the runner fails); the `depth`
     check removed (the report restarts: two first lines: the runner fails).
   - **4b, 4c, 4d: a loser is interrupted before step 1, between step 1 and `READY`, and after `READY`**
     (a test hook raises `#UD` at that point on CPU 1 while CPU 0 owns). The owner's transcript must hold,
     in turn: the nested trap's record with `depth=2`; `record incomplete` and the `nested` word; the first
     record and the `nested` word. Control: the first version's protocol (a flag stored last, no `WRITING`
     state) under a test feature: 4c prints a torn or replaced record and the runner fails.
   - **4e, a loser must not end the run.** CPU 1 takes an **expected** trap after CPU 0 has printed its
     first line and before its walks. The run must end with the owner's full report and CPU 1's line.
     Control: a test feature that lets a loser write the exit port: the transcript is cut short and the
     runner fails.
5. **UART that never becomes ready** (a test feature makes the readiness poll always fail). The report
   ends by the bounded poll, the drop count is non-zero, and the band is drawn: checked by `BandPixels`,
   not by text that was supposedly sent through the disabled UART. Control: the unbounded poll: timeout.
6. **A peer in a sink write when the fatal begins** (relay 1059's counterexample A). The peer is held at a
   barrier inside its write, holding the sink's lock; the reporter completes. What the peer does afterwards
   is not asserted. **Control (new):** a test feature makes the reporter wait for the sink's lock: timeout.
7. **The bound itself.** `--bound-fatal` passes for the gate's, the product's and the test kernels'
   generations. Host tests on fixtures, each of which must **fail** the gate: a pointer call under an entry;
   a cycle; a panic entry reached; a function with no frame; **a known-frame leaf that contains an
   unclassified instruction, with no indirect call, cycle or missing frame in the chain** (the unread-code
   case); **a malformed halt** (a `hlt` loop with a call inside, and one with no `cli`); **a chain whose
   `P` fits and whose `P + T1 + T2` does not** (the composed budget); a total one byte over. And one against
   the real kernel: with the kill-switch on, the gate fails on `fatal_kernel_trap` (F0a's chain is not
   closed).
8. **Measured against the bound** (relay 1068, group 8). The fill-and-scan figure, for the **same entry on
   the same stack** as the bound it is compared with: the NMI scenario fills and scans the NMI's own stack
   (F0a's scan covers only the thread's). A measurement above the bound fails the scenario
   (`measured_above_bound`). **Control (new):** a test feature gives the scenario a bound below its own
   measurement; it must fail with that reason. Without that control a missing comparison would pass every
   ordinary run.
9. **Framebuffer publication (new, for 22.2; control corrected after relay 1070, item 6).** The first
   version's control did not discriminate: with the base stored and the pitch still zero, the clipping rule
   (`x + 4 <= pitch`) refuses every store, so the broken order also makes zero glyph stores. The control now
   observes **that the descriptor was consumed before it was ready**, which the correct order cannot do.
   - **The witness (test kernels only).** `fb::init`'s publication sets a test word `publishing` before its
     first geometry store and clears it after the base store. The reporter's screen step, **only on the
     branch where it has loaded a non-zero base and goes on to read the geometry**, copies `publishing`
     into `geometry_read_while_publishing`. One load and one store; bounded; in the closed account.
   - **9a, a fatal before `fb::init` publishes** (placed in the early window of 22.3, before the boot CPU's
     APIC init, so it also witnesses the early lookup). Assertions: the report's lines are on the UART; the
     slot printed is the early set's; observer `ScreenAbsent` (0 glyph stores, 1 skip, witness clear).
   - **9b, a fatal between the geometry stores and the base store** (a test hook raises it there, with
     `publishing` set). **Baseline assertions:** the reporter loads a zero base and skips: `ScreenAbsent`
     passes (0 stores, 1 skip, witness **clear**, because the geometry was never read).
     **Control `fatal-fb-publish-base-first`** (the first version's order: base first, pitch last, the same
     hook before the pitch store): the reporter loads a non-zero base and reads the geometry while
     `publishing` is set. **Control assertions:** the guest must FAIL with
     `reason=geometry_read_before_ready` (witness **set**, skips 0); the runner rejects any other outcome
     of the control, a PASS included. The glyph-store count is 0 in both runs and is not what tells them
     apart.
   - **9c, a mode too small for one glyph is not published.** As 9a's screen assertions, after `fb::init`
     has returned: `ScreenAbsent` passes. Control: a test feature that publishes the small mode anyway: the
     skip count is 0 and the observer fails.
10. **A fatal on another CPU while an ordinary panic owns the claim (new, for 22.10 question 1).** CPU 0
    panics; CPU 1 takes a fatal trap and publishes. The transcript holds the panic's banner and message and
    then `second fatal, cpu 1:`. Control: the panic's walks compiled out: the line is absent.

### 22.8 What F0b removes from F0a's limits, and what stays

| F0a limit (20.1) | After F0b |
|---|---|
| No stack bound | Bounded per entry, stack and code generation, with one nested re-entry and the minimal tail composed in, enforced by the tool. **Except:** an entry that arrives on the interrupted stack is reported as bytes needed below the fault's stack pointer, and that they are there is not claimed; a fatal that interrupts an ordinary panic is not bounded |
| A second CPU's fatal report is lost | Published per CPU without waiting, by the state machine of 22.3. **Printed only** if it is `READY` when the owner's walk looks at it; published later, it is in memory and off the wire. If the owner itself faults, nothing more is printed. If the fatal is on the panic owner's own CPU, the reporter takes over and the panic's tail does not run. A CPU with no entry in the registration table uses the shared early set; a second such CPU has no slot and is only counted |
| The product panic's bar can wait on the framebuffer lock | No bar on a fatal report; the band is drawn without a lock. An ordinary panic keeps its bar and that wait |
| The UART's readiness poll is unbounded | Bounded, with drops counted. A writer admitted before the claim can still interleave one section (CP-125) |
| The screen copy can be lost to a held console lock | The band takes no lock; a live CPU can overdraw it |
| Nothing about another CPU's in-flight I/O or its waits | Unchanged: not promised |
| An ordinary panic flushes and is not bounded | Unchanged, plus its two walks |
| No durable copy | Unchanged: the sink gets nothing |
| No output if the port, the screen or the stack is unusable; a failed double-fault delivery is a shutdown | Unchanged |
| The two panic-gate limits of CP-125 (relay 1069 item 3: no gate in a framebuffer build; a claim after the gate's load) | The reporter claims in **both** feature families, and a fatal entry that does not own the claim never writes: both cases are closed **for fatal entries**. An ordinary print already inside its one admitted section is still CP-125's accepted interleave |

### 22.9 Size of the work, in the units of this project

- **Depends on:** F0a on `main` (PR #273, not landed); the checker on `main` (#275, landed), plus
  `--bound-fatal` (new, reviewed with this rung). No kernel rung. Dependent rungs do not start until both
  are landed and this rung's gate is met.
- **Cycles expected:** several on the gate's code generation, until the chain is free of compiler-inserted
  panic edges (22.5's risk); one for the slot state machine's four interruption stages; one for the
  test-tail observers and the runner's transcript grammar.
- **Gate:** full-alone (it touches `arch/x86_64/idt.rs`, the test harness, `sched/stack_canary.rs`). The SMP
  core is touched at the canary's stop, so its AAG takes a cross-family lens.
- **Pitfalls:** CP-125 (one unlocked owner, by sharing the panic's claim; **the already admitted writer's
  one section still interleaves**, the claim does not serialize every UART byte); CP-44 (no GS on any
  reporter path: the CPU is found from its own APIC id); CP-37 and CP-71 (no lock on the path). No new lock.
- **Invariant named and guarded:** *a fatal entry reaches no panic and no pointer call*, guarded by
  `--bound-fatal`. That guard does **not** prove the absence of GS reads, the publication protocol or the
  absence of lock waits: those are source review (22.2, 22.3) and the scenarios of 22.7.
- **Governance (I-14a):** the reporter takes no lock at all, so no governance lock.

**Prior art, read for the principle only. No code is copied; nothing is vendored.**

Read 2026-12-25 (UTC). Each revision is the project's `HEAD` from `git ls-remote`; every file was fetched
with `curl` from `raw.githubusercontent.com` at that full SHA and read locally; commit dates are the
committer date of that commit from a shallow clone. No summarizing fetch was used.

| Project | Revision, commit date | Licence, as read | Alive | Files read | What it does | What is taken |
|---|---|---|---|---|---|---|
| Linux, `github.com/torvalds/linux` | `a79543c10b2022bbe6bc557a4c2f945f3b959e9e`, 2026-12-24 | `GPL-2.0 WITH Linux-syscall-note` (`COPYING`); the files read are `GPL-2.0-only`, `GPL-2.0-or-later` or `GPL-2.0+` | yes (a day old) | `kernel/panic.c`; `kernel/printk/{printk.c, printk_safe.c, nbcon.c, internal.h, printk_ringbuffer.c}`; `drivers/tty/serial/8250/8250_port.c`; `arch/x86/kernel/{dumpstack.c, nmi.c}` | One atomic word names the panic CPU, claimed by one compare-exchange (`panic_try_start`). **A CPU that loses stops, before its message is formatted; its reason is never printed.** A second panic on the owner's own CPU runs the panic body again; there is no nesting count there. Each console has an atomic ownership word with a priority and an "unsafe" bit; only the panic CPU, on its last flush, may take a console whose owner was interrupted inside a write, and the console is never "safe" again. The 8250's transmitter wait is bounded (a countdown, 10,000 polls when the frame time is unknown), and on timeout the byte is written anyway. An oops nested on the same CPU goes on without the lock (`oops_begin`) | **Design only; GPL, nothing copied.** Adopted: one owner word by compare-exchange; the bounded transmitter poll; "a takeover of a device interrupted mid-write is the last resort and the output may garble" (our CP-125 limit). **Not** adopted: the loser's reason being lost (our slot is the difference); running the body again on a same-CPU re-entry (ours never re-enters the emitter); writing the byte anyway after the poll times out (ours drops and counts) |
| FreeBSD, `github.com/freebsd/freebsd-src` | `cf678cafceedbc4029c506edec5c6f793ea26655`, 2026-12-25 | per file `BSD-3-Clause` or `BSD-2-Clause` | yes (the read date) | `sys/kern/{kern_shutdown.c, kern_mutex.c, subr_prf.c, kern_cons.c, subr_smp.c}`; `sys/sys/{systm.h, kassert.h}`; `sys/dev/uart/uart_dev_ns8250.c` | `vpanic` hard-stops every other CPU first; the stopper word is claimed by compare-and-set and a second stopper spins on it; the wait for the others to stop is bounded. A global `scheduler_stopped` then makes **every mutex operation succeed without waiting**, so the ordinary console path keeps working, on data that may be mid-update. A later panic is told from the first by the saved panic string and skips the first panic's bookkeeping. The UART wait is bounded (250,000 polls), then it writes anyway | **Design only** (the licence would allow code; nothing is worth vendoring: C, welded to its mutex and console layers). Adopted: the bounded UART wait; "a later fatal does less than the first". **Not** adopted: turning locks into no-ops and keeping the ordinary path, which is the opposite of a closed reporter |
| seL4, `github.com/seL4/seL4` | `8ba0f98b6fd20a74b8eae9cf8ce9eee3d91c291d`, 2026-12-24 | `GPL-2.0-only` (kernel files) | yes | `src/assert.c`; `src/arch/x86/idle.c`; `src/machine/io.c`; `src/plat/pc99/machine/io.c` | `fail` prints with the ordinary `printf` and halts with interrupts off. The UART wait is **unbounded**. No owner word in the files read | **Nothing; GPL, nothing copied.** It shows the minimal shape and the wait to avoid |
| Hermit, `github.com/hermit-os/kernel` | `700392168741ba982fa159f88c31c9916b71acb8`, 2026-12-25 | `MIT OR Apache-2.0` (`Cargo.toml`) | yes | `src/rt.rs`; `src/macros.rs`; `src/console/mod.rs`; `src/arch/x86_64/kernel/serial.rs`; `src/logging.rs` | The panic handler prints through a separate macro that makes a guard for the console lock **without acquiring it** and then forgets it. It still formats with `core::fmt`, and the serial device underneath takes a second lock | **Design only** (permissive, but the useful part is one idea and depends on its own crates). It is the nearest Rust shape, and it is not closed: `fmt`, an inner lock, no owner word, no per-CPU record |
| Redox kernel, `github.com/redox-os/kernel` (the GitLab origin was not reachable from here; that this is its mirror is an inference) | `6b7804d78110303cb58d7c983f32744abd1be1a6`, 2026-12-23 | `MIT` (`LICENSE`) | yes | `src/panic.rs`; `src/macros.rs`; `src/log.rs`; `src/arch/x86_shared/debug.rs`; `src/devices/uart_16550.rs` | Panic and exception handlers use the ordinary `println!`, which takes several spin locks and formats with `core::fmt`; the source notes the deadlock risk. The UART wait is unbounded | **Nothing.** A counter-example: the failure the reporter exists to prevent |
| Theseus, `github.com/theseus-os/Theseus` | `1fbfe567075a65ed749b6680db1aeb538819c70c`, 2024-09-22 | `MIT` (`LICENSE-MIT`) | **no: about 27 months without a commit** | `kernel/panic_entry`, `panic_wrapper`, `exceptions_early`, `exceptions_full`, `early_printer`, `logger`, `serial_port_basic` | Panic and exception paths print through a logger and an early framebuffer printer, both behind locks, with `core::fmt` | **Nothing**; treated as abandoned |

**The survey's result.** No project read has the whole design: a closed record with no formatter, one owner
word, and a non-waiting per-CPU record for the loser that the owner prints later. Linux has the owner word
and the takeover rule; Linux and FreeBSD have the bounded UART wait; Hermit has the Rust-side lock bypass.
Nothing permissively licensed is worth vendoring, so F0b is written here, borrowing design only.

**Not obtained, stated:** the "archived" flag of each repository (the GitHub API was refused from the
session that read them; liveness is judged from the commit date); Linux's x86 overrides of the loser's
self-stop and its NMI assembly entry; FreeBSD's NMI stop handler; seL4's SMP printing lock; Hermit's
`hermit_sync` and `uart_16550` crates. **One correction this reading makes to an older note:** CP-125's
"Source" line says Linux's 8250 console "only tries the port lock and writes either way" under
`oops_in_progress`. At the revision above that path is gone from `8250_port.c`: the console write is under
the console's ownership word, not the port lock. The principle CP-125 took from it stands; the citation
describes an older Linux.

**Upstream policy:** nothing is offered upstream by this rung, so no AI-contribution policy is engaged.
Linux's `Documentation/process/coding-assistants.rst` and Hermit's `CONTRIBUTING.md` have such sections;
they were read only far enough to see that.

### 22.10 The four questions, as ruled (PM, 2026-12-25, after relay 1068)

1. **An ordinary panic also walks the table: yes.** The walks go after its primary lines and before its
   flush, bar and any test exit; the same-owner and late-store limits of 22.3 apply; kill-switched.
2. **The test-kernel hooks' conversion is in F0b: yes.** Post-event predicates are kept as observers; the
   exceptions are named in 22.4.
3. **The assembly fallback is accepted in advance: yes.** Its code, accounts and callers pass the same
   review and the same gate.
4. **The band is the top rows: yes.** Its clipped geometry for a small screen is in 22.2; with no
   framebuffer published it is skipped without a wait.

### 22.11 Relay 1068's "must change first" list, and where each is answered

| Item | Where |
|---|---|
| The full 128-bit canary diagnostic and detection site in the record | 22.1 (the canary's packing; the frame-validity rule for software stops) |
| A coherent framebuffer ready/absent publication protocol | 22.2 (validate, geometry first, base last with release; acquire load of the base; zero skips; clipping; the immutability precondition); witness 22.7 group 9 |
| The nested slot state machine and test exit authority | 22.3 (the four outcomes, the publish steps, the table of interruption stages, the walks' print-once rule, who writes the exit port); witnesses 22.7 group 4 |
| Post-event test predicates kept, with a per-hook inventory of the thirteen call sites and named exceptions | 22.4 (arm before, observe after; the observer table; the hook table; the scenarios outside the closed claim) |
| Same-stack reporter re-entry composed into the bound | 22.5 (`P + T1 + T2`, the IST cases, the nesting limit from `depth`); fixture in 22.7 group 7 |
| The missing discriminators for groups 4, 6, 7, 8 and the two added witnesses | 22.7 groups 4, 6, 7, 8, 9 and 10 |
| The reporter prior-art table with sources, revisions, licences and read dates | 22.9 |

**After relay 1070** (`Plans/RETURN-2026-12-26-ot134-f0b-design-recheck-janus.md`; items 1, 2, 4, 5 and 7
closed; two open):

| Item | Where |
|---|---|
| 3. The slot lookup read the local APIC, whose base is unset between trap install and the boot CPU's APIC init | 22.3, "Which CPU this is": identity from CPUID only, a 64-load search of the registration table, and the shared early set for a CPU with no match, with its depth, its exit authority and its place inside the gate; reconciled with group 9 in "What an early CPU's report is" |
| 6. Group 9's control made the same observation as the correct run | 22.7 group 9: the `geometry_read_while_publishing` witness, the `ScreenAbsent` observer (22.4), baseline and control assertions for 9b, and the three positive cases kept |
| Implementation note: the halt loop | 22.3, "Halt": the jump goes back to the `cli` |

### 22.12 As built: where the code differs from the paper above (2026-12-26)

Each line is a difference a reader of 22.1 to 22.9 would otherwise trip on. None changes what F0b promises.

- **22.1, the trap's name.** The record carries a second string, `what`: the trap's fixed name, which the
  entry already holds as a `&'static str` (`"INVALID_OPCODE (#UD)"`). The kinds are still a closed set with
  names of their own in the crate; `what` is read, at most 48 bytes, never called. Without it the crate
  would need a second copy of the kernel's exception names.
- **22.2, the mode check and the keep-out rectangle.** Publication is two calls, `publish_geometry` and
  `publish_base`, so that a test can stop between them. The descriptor also carries the rectangle of the
  microphone indicator's strip, which the kernel owns against every framebuffer writer (OT-126 R3): the
  band never stores there, whether the indicator is on or off. The font is published as 96 glyphs of two
  words each, because the kernel's font is a searched list and the reporter indexes.
- **22.3, the marks.** The machine-fatal flag (F0a's word) lives in the crate too, with its setter, for the
  same reason as the two marks of M1: one atomic store in the kernel crate reaches a panic path in the
  gate's generation. Its readers are unchanged. The entry's one call into the crate (`entry::trap` or
  `entry::stop`) makes the marks in today's order and then reports, so everything a fatal entry does from
  that call on is in the crate.
- **22.3, the claim in a build with no panic claim.** A kernel with neither serial B0 nor the progress
  console (`serial-panic-blocking`, a kill-switch build) has no panic claim word; the reporter then claims a
  word of its own.
- **22.4, controls.** Two kernel-side controls put back, ahead of the reporter, what it replaced:
  `fatal-report-print-first` (an ordinary print, which waits for the serial lock) and
  `fatal-report-flush-first` (an explicit flush, which waits for the sink's locks and writes the disk). They
  are group 1's "a test feature that puts the wait or the flush back", and group 6's control.
- **22.4, two scenarios of earlier rungs are re-specified, not weakened.**
  - `fb_gp_holding_serial` (hook 2 of the table): as the table says.
  - `sink_gate_canary_panic` (#271): the canary's stop no longer panics, so there is no panic drain to
    skip. It now holds: the holder is named at a context switch, and no flush of the log sink reaches the
    device during the report, with the gate still held. Its old assertion and its old control
    (`sink-gate-panic-by-id`) are what the kill-switch build runs.
- **22.5, the gate as built** (`cargo xtask stack-depth --bound-fatal`):
  - **Roots.** `neo_fatal::entry::trap` and `neo_fatal::entry::stop`. From a root everything must be closed:
    no pointer, cycle, missing frame, unread code or panic path, and it must reach the halt, whose shape is
    checked.
  - **The way to a root** is the deepest call path from the handler through functions that can reach a
    root, and it **does not run through another fatal entry or through a function that leaves its stack**.
    Found on the first run of the gate: the canary's stop is reached from every context switch by a
    transfer to the timer stack, so without that rule every handler that can reach the scheduler (the
    ring-3 kill) appeared to reach the reporter through it. The canary's stop is a row of its own.
  - **Re-entry** is taken in the stricter form the paper allows: one re-entry is the worst **whole** chain
    of an entry on the interrupted stack, and two are added to every row.
  - **Measured, both generations** (18 entries with the NMI's row, 0 failures): the reporter's chain is
    1,472 bytes from `entry::trap` and 1,136 from `entry::stop`, the same in the gate's kernel and the
    product kernel. The worst row with two re-entries on its own stack is 7,488 of 20,480 bytes (the
    canary's stop, gate's kernel: three times its own 2,496). The gate fails on the kill-switch kernel ("no reporter root"), and runs in CI's build checks.
- **22.5, the gate after relay 1073.** Two rules were missing and are now held:
  - **Every function between a handler and a root is part of the fatal path**, whichever of its calls the
    deepest path takes. A transfer through a pointer in any of them fails, with no exception. A callee of
    one of them that reaches a panic path fails **unless the table names that callee for that entry**, with
    a one-line reason: these are the handler's non-fatal paths. The gate prints each entry's exclusions.
    One that matches in neither the dev nor the product kernel fails as stale (the two inline differently
    and hold different features, so it need only match in one). A test kernel's hooks
    (`kernel::test_harness::...`) are excluded by that prefix and listed, because no per-entry name for
    them could match in a shipped kernel.
  - **The table's exclusions:** `idt::contain_user_fault` for the thirteen exceptions that have a ring-3
    leg; `sched::process::fault_kill_current_user` for the page fault; `cpu_stop::park_from_nmi` for the
    NMI (the shutdown park; product kernel only).
  - **What the rule found:** in the product kernel the double fault's handler held overflow-checked
    additions, from the inference guard classification inlined into it: a panic edge ahead of the report.
    The classification now compares offsets with wrapping subtractions. It agrees with the old form for
    every address with a region the kernel can publish (`region + REGION_LEN` does not overflow; relay 1074
    item 5 has the argument), **not** for every pair of `u64`: for `region = MAX-10`, `addr = MAX` the new
    form answers and the old one's checked addition overflows. The host test samples the boundaries; it is
    not a proof. The kill switch keeps the old form.
  - **After the re-checks (relays 1074, 1075):** an exclusion with an empty reason fails; and the test-hook
    prefix must match nothing in the gate's own dev and product kernels, or the gate fails.
  - **Re-entry is per entry and per stack.** Each own-stack entry has a stack to itself (the double
    fault's, the NMI's, the timer stack the canary's stop moves to). What can arrive there while its report
    is live is that entry again, taken as if it stacked below the live frames, or an entry that takes the
    interrupted stack; the row's re-entry is the larger of the two, and two are added. On the interrupted
    stack a re-entry is the worst entry that itself arrives there. Each chain counts what the CPU pushes
    for it, alignment included, once.
- **22.6, the kill switch as measured** (restated after relay 1073 item 9). The product kernel under
  `fatal-report-via-panic` against the F0a baseline (main `88f0c0b39`) has the same size in every loaded
  section (`.text` 1,690,933 bytes) and is **not byte-identical**: 427 bytes of `.text`, 80 of `.rodata` and
  118 of `.data` differ. `scripts/compare-kernel-functions.py` compares the code function by function and
  the loaded data by content, after applying the image's relative relocations. Its result for this pair:
  the same 1,979 functions with identical bodies (two adjacent functions in exchanged order); the same data
  contents but for two named differences, **109 source positions of panic locations** in twelve files this
  rung changes, and **one type-identity constant** (`TypeId` of `atrium::buffer::SharedPixelBuffer`, a hash
  that includes the crate's identity and so changes with its feature set), whose new value also moves four
  neighbours in the value-ordered constant pool. These two are **named exceptions, not a proof of full
  equivalence**: the type-identity constant is observable only as another value of the same identity
  within one image, and the source positions are diagnostic output. The old bodies are `#[inline(always)]` under the switch,
  and the switch also keeps F0a's guard arithmetic and inlines `flush_pending`'s flush.
- **22.7 group 8, as built.** Two scenarios measure, each on the stack its bound is stated for:
  `fatal_report_holding_serial` fills the thread's stack below the fault and `fatal_report_nmi` fills the
  NMI's own stack; the reporter scans after its report and prints the figure on its verdict line; the runner
  builds the same test kernel with frame sizes, runs the gate on it and fails if the figure exceeds that
  entry's row. Measured: 1,906 of 2,311 bytes (`#UD`), 1,714 of 2,119 (NMI). Control
  `fatal-measure-excess` fails both with `measured_above_bound`.
- **22.7 group 1, one observer more.** `UNCLAIMED`: after a non-claiming report the claim word is free and
  the entry's slot is `READY`. Control `fatal-nmi-claims` (the NMI claims like any other entry):
  `fatal_report_nmi` fails `claimed_the_output`, and `sink_gate_nmi_stage` fails because the surviving CPU
  is stopped.
- **22.3, the NMI.** As ruled (the table in 22.3). In the code the mode is one field of the entry's
  arguments (`claims: false`) and one function (`report_local`); the durable copy is
  `slots::take_unlogged` read by `block_sink::log_published_fatal_records`, called from `flush_pending`.
- **22.4, three more scenarios of earlier rungs are re-specified, not weakened** (each keeps its old
  assertion under the kill-switch):
  - `sink_gate_nmi_stage` (#271): as group 1 now says.
  - `panic_serial_nmi_window` (serial B0): the NMI lands on the panic's CPU right after the claim. The
    reporter prints the record with its own emitter, which takes no lock and so forces none: the transcript
    holds the scenario's line, then exactly one NMI record, and neither a forced-write marker nor a banner.
    Before, the NMI's print took the owner's forced route and the marker was the witness.
  - `panic_serial_wedged_other` (serial B0): the silent holder's NMI finds the claim held by the panicking
    CPU. It publishes its record and halts; the witness is the slot (`READY`), with no halt at the serial
    gate and none of the record on the wire. Before, the witness was its dump halting at the gate.
  - `irq_window_nmi_unknown_gs` only changes the line the runner looks for (the record's first line).
- **22.7 group 5.** With the transmitter never ready the verdict line itself could not reach the runner, so
  the reporter's test tail gives the transmitter back before it prints the verdict. The report above it
  ran with every byte dropped, and the runner checks that none of the report is on the wire.
- **22.7 group 9b.** In a build without the progress console the framebuffer is initialised after the boot
  CPU is registered, so 9b does not use the early set; 9a does (it faults right after trap install).

## 23. Sixth amendment: P0b as built, and what R1 inherits (Seat J, 2026-12-26)

P0b is on `claude/ot134-p0b`. This section records the PM's two rulings on P0b's first act (2026-12-26),
the lists R1 inherits from them, and where the build differs from sections 18.1, 19.1, 19.3 and 21.

### 23.1 The first act's figures, and the two rulings

Before the conversion, the walk from `timer_rust_handler` and `reschedule_ipi_body` on `main` reached:
- in the dev kernel, about 2,060 functions, 70 indirect sites, and one interrupt-flag site,
  `x86_64::instructions::interrupts::enable` (out of line);
- in the product kernel, about 140 functions, 20 indirect sites, and `sti` sites in the timer's body (inlined
  guard drops), a guard's `drop_in_place`, `serial::_print`, `print_stopped`, `virtio_blk::gate_state`, and,
  through the panic path's drain, `DmaBuffer::alloc_zeroed` and `Arc<DmaBuffer>::drop_slow`;
- and, in both, the forbidden set itself: `rotate`, the wrappers and the primitives, `yield_now`, `exit`.

The PM ruled:
1. **(a): a panic inside a body does not drain the block log.** `panic_flush` returns when `in_interrupt()`.
   It removes a write and adds none; `GuardedDevice` and the write guard are untouched. Named loss (CP-133):
   the staged lines stay in RAM, and on one CPU, or when the others halt at their next print first, they are
   never written; on the Zenbook the screen band is then the only record.
2. **The recorded-pair list includes the console's and the gate's pairs**, and DmaBuffer's only if it is
   still reachable after 1. It is not: with the drain's edge exempt (23.2) no body reaches it in either
   kernel. For P0b the indirect sites are disclosure; "unresolved means not cleared" stays R1's gate.

### 23.2 What R1 inherits

**The recorded pairs** (`RECORDED_PAIRS` in `tools/xtask/src/stack_depth.rs`, by whole-name prefix, each with
its reason):
- an `IrqSafeGuard`'s drop, both as `drop_in_place::<IrqSafeGuard<..>>` and as the `Drop` impl;
- `x86_64::instructions::interrupts::without_interrupts::<..>`;
- `serial::_print` and `serial::print_stopped` (`without_interrupts` inlined around the port write);
- `virtio_blk::gate_state` (likewise, around the gate read);
- `timer_rust_handler` and `reschedule_ipi_body` themselves, in the product kernel, where the tick's expiry
  scans' guards are inlined. That entry is a record by function with its written reason. It is not a proof
  by shape, and R1 should replace it with one.

**The dev kernel's rule:** its one flag site is the out-of-line `x86_64::instructions::interrupts::enable`,
and that pair is judged **at each call**: every caller of `enable` in the window must itself be a recorded
pair. The report names the caller that is not.

**The exempt edges** (`BODY_EXEMPT_EDGES`, by name, each with its invariant and witness):
- 18.4's log edge, `block_sink::write_fmt` to the `SinkWriter`'s `write_fmt` (and the inlined
  `spec_write_fmt`): `on_stage_only_cpu()` whenever `irq_depth` is non-zero; witness `irq_sink_flush`;
- the panic drain, `panic_flush` to `flush_locked` (and `rust_begin_unwind` to `flush_locked` where it is
  inlined): ruling 1; witness `irq_tail_panic`.

**The indirect sites after P0b:** 3 in each of the four windows (two bodies, two kernels), all in
`core::fmt::write`. R1 clears them or records their targets.

### 23.3 The rungs (supersedes 18.5's R5 row; the others stand)

| Rung | What | Depends on | Gate |
|---|---|---|---|
| R5 | The checker's two accounts (17.10); high-water marks measured, against the acceptance rule in 17.8; **and the bound of an exit's own chain** (`sched::exit`, B-42's static half, PM 2026-12-26): its recursion ruled on, its indirect sites resolved, the log's hashing accounted, so the four entries recorded since #270 come off the recorded list | R2, R4 | the checker's tests; both code generations; the four bounded |

### 23.4 Where the build differs from the paper

- **19.3 item 5.** `enable_interrupts` does not stop the run itself. In test kernels it records a call at
  non-zero depth, and the stub's check on the body's return stops it, naming the enable. A stop from every
  enable site put each of their callers on the fatal path, and the test kernels' `--bound-fatal` then failed
  on cycles through the scheduler. The control `irq-tail-enable-unchecked` turns the record off; the same
  check then stops the run without the name. The record is built only in the `irq_tail` scenarios'
  kernels. It reads the GS base on every enable, and in every test kernel that moved
  `syscall_exit_irq_window`'s instruction-counted window. Every test kernel keeps the stub's check.
- **18.1, the decision function.** `on_tick`'s gates are one macro used by both `on_tick` (under the kill
  switch) and the tail's `tail_tick`, so the two cannot drift. The exit question is `tail_exit_wanted`. It
  asks the same two things as the old producers, in the same order: the process is retiring, then it was
  force-killed.
- **19.1.** The slot's layout is asserted at compile time in every kernel build (it has no configured field),
  and by host tests in `tools/irq-tail-logic-tests`. Actions 2 and 3 have no P0b producer.
- **Nested arrivals under device entries.** The macro's device entries are not converted. A request deferred
  under one waits for the next timer or reschedule tail. No P0b body enables interrupts, so nothing produces
  that case.
- **21 and B-42.** The kill runs at depth 0, and the checker now follows an exit as an exit with a depth.
  `sched::exit`'s own chain has no bound (recursion, indirect calls, the log's hashing), so the four entries
  stay recorded with a corrected reason, and a host test pins that list to exactly those four. The static
  bound is R5's (23.3; PM, 2026-12-26). P0b proves where the kill runs, not how deep `sched::exit` goes.
