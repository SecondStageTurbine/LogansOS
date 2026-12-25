<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: OT-134, a per-CPU interrupt stack and a machine-check stack (design, no code)

Seat Q, 2026-12-25. Ordered by the PM after J.c.'s decision: "yes, go with the interrupt stack and guard pages
as follow-on." OT-135 (guard pages under kernel thread stacks) follows this and is not designed here.
Every line number is on `main` at `a3c84cb64`.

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
stack downward it is: the interrupt frame (40 B, or the CPU's 48), fifteen registers and the anchor, the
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

**What is not fixed in this rung:** the four IST stacks are static arrays next to each other with nothing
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

Nothing is copied. Linux is GPL-2.0 and FreeBSD BSD-2-Clause; both were read at raw source on 2026-12-25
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
   pushed on the current stack, whatever it is. The 48 bytes the CPU pushes cannot be moved elsewhere by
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
unbounded runs on a guarded stack and stops the machine by name if it overflows, except the four IST stacks,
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
