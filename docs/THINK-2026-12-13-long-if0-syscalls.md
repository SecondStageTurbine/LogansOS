<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: syscalls that run long with interrupts off — the fix (2026-12-13)

Seat L. Design only; no code. SMP-core: it changes when the kernel can be preempted inside a syscall, so it needs a
cross-family review before any build (CLAUDE.md, the SMP-core AAG rule). The inventory it starts from is
`docs/SURVEY-2026-12-07-if-off-syscalls.md` (on `claude/tick-gap-witness`, `2540e3359`); its file:line references
are re-checked here against main `4469d209c` where this note relies on them.

## 1. The problem, and why it matters even if the stall was the host's

A syscall enters at `IF=0`: SYSCALL's SFMASK clears IF, and `syscall_dispatch` (`arch/x86_64/syscall.rs`) never
turns interrupts back on. A body runs at `IF=0` from start to end unless it opts in, through
`with_interrupts_enabled` (`arch/x86_64/mod.rs:518`) or `vfs_body_if_on` (`syscall.rs:7543`), or a few direct flips
(the survey lists them). The survey found long bodies that never opt in: page zeroing in `SYS_MAP_REGION`, the
console write, spawn's ELF copy, the model build, tensor copies, buffer creation, the blur, channel copies, mount,
and the installer.

Whatever caused the login-test stalls of 2026-12-07 (still not settled between guest and host; see the note of record
on `claude/tick-gap-witness`), a long `IF=0` body is a defect on its own, in three ways:

1. **It can panic the kernel** (CP-64). A CPU in `shootdown_ready_cpus_mask` promises to ACK a TLB-shootdown IPI.
   The sender re-pokes after 1 ms and panics at 50 ms (`mm/tlb_shootdown.rs:21`, `wait_for_acks_or_panic`). A body
   that runs `IF=0` longer than that on a ready CPU panics the machine the first time another CPU unmaps, reaps
   or protects. Today that needs SMP plus a long body plus a shootdown at the wrong moment: rare, and fatal.
2. **On the BSP it stops time.** PIC IRQ0 goes to the BSP only (`arch/x86_64/timer.rs`), so a long body there
   stops ticks, preemption, futex and sleep expiry, and the input pump for its whole length. That is the
   lost-key and missed-deadline class.
3. **It is latency the owner sees.** A 16 MiB zero-fill or a long console write freezes every other thread on
   that CPU.

## 2. What holds today (verified on main `4469d209c`)

- **The timer preempts kernel code when it is allowed to.** `timer_rust_handler` ends in `sched::on_tick()`, which
  may switch away whatever ring it interrupted (`timer.rs:345`; only the ring-3 kill checks are ring-gated). So an
  `IF=1` stretch inside a syscall is a full preemption point.
- **A thread preempted inside a syscall is kill-safe** (OT-93, CP-95). `enter_syscall` marks `in_syscall`
  (`sched/scheduler.rs:1704`), and `kill_thread_by_pid` takes only Ready threads that are not in a syscall
  (`ready_kill_safe`, `scheduler.rs:1664`). Others exit at `leave_syscall`. So a window doesn't open the CP-65
  raw-free hole.
- **The FPU survives a preemption in kernel code.** The timer stub saves and restores an FPU area around its body
  (`timer.rs`, step 7). A body using SIMD across a window is safe on that path.
- **Two lock kinds.** `IrqSafeMutex` (131 uses) disables interrupts while held and restores them after, so a
  holder can never be inside a window. `SwitchMutex` (340 uses) and `spin::Mutex` (43) do not. A waiter spins,
  usually at the syscall's `IF=0`. **This is the hazard:** if a thread is preempted in a window while holding a
  `SwitchMutex`, and the next thread on that CPU spins for it at `IF=0`, that CPU deadlocks. The holder can't run
  until the spinner yields, and a spinner at `IF=0` never takes the tick that would make it.
- **APs have no timer** (CP-15, CP-21). A window on an AP takes shootdown and reschedule IPIs, which fixes point 1,
  but it isn't a preemption point there. Point 2 is a BSP property.

## 3. The rule for an interrupt window

A window is a point inside a syscall body where interrupts are on, briefly or for a stretch. It may open only when
all of these hold:

| # | Precondition | Why | How it's checked |
|---|---|---|---|
| W1 | the thread holds **no** `SwitchMutex` or `spin::Mutex` | §2's deadlock | a per-thread held-lock count; the window primitive asserts zero in debug builds, and in release builds it **skips the window** (no window, never a deadlock) |
| W2 | no `IrqSafeMutex` is held | it would be re-enabled under it | the same count (an `IrqSafeGuard` counts) |
| W3 | no per-CPU reference is held across it | the thread may resume on another CPU after a steal-back | code reading per site, stated in each site's comment |
| W4 | no borrowed user-memory mapping or pmap state is assumed stable across it, beyond what a context switch restores | a switch reloads CR3 for the next thread | each site does its user copy before or after a window, never across one |
| W5 | the thread is killable at the syscall boundary, not inside it | OT-93 holds | `in_syscall` is set for the whole body |

W1 and W2 make the window a **lock-free point**, like Linux's `cond_resched()`, which is legal only with
`preempt_count` zero. The count is the one new mechanism this design needs.

## 4. Options

**A. Flip the default: turn interrupts on at syscall entry** (Linux, and the BSDs, do this). Every body becomes
preemptible, and every lock a syscall shares with an interrupt handler must be IRQ-safe. It is the end state that
lasts longest, but it is a whole-kernel audit: 383 lock sites of the non-IRQ-safe kinds, plus every
`without_interrupts` section that assumes it is already at `IF=0`. One missed lock is a deadlock seen only under
load. Not as the first step.

**B. Windows in the long bodies** (chosen now). Each long body gets an IF-on stretch or periodic windows, at points
that satisfy §3. Lock-free points come first: the loops in page zeroing, the copy loops, the hashing loops and the
console's chunk loop already release their locks between chunks, or can.

**C. Leave the shootdown-ready mask** (`LocalShootdownQuiesce`) for a body that must hold a lock throughout and
can't be chunked. It fixes point 1 only: it doesn't bring back ticks on the BSP. It is the last resort, as CP-64
ruled, and spawn already uses it.

**Recommendation:** B now, per syscall, in the survey's ranked order. Each fix is small, has its own falsifier, and
can be switched off. A, the default flip, is the follow-up, and B is what makes it reachable: the held-lock count
(W1) is A's checking tool too. In a debug build with interrupts on by default, it turns any IRQ-shared lock taken
with interrupts on into an assertion. Taking A later is the option that holds up longest (the vision rule), and B
is its first stage rather than a detour.

## 5. The primitive

```text
irq_window()            // a brief window: enable, a pause for pending interrupts, disable
irq_window_every(n, i)  // irq_window() on every n-th iteration i of a loop
with_irqs_on(f)         // existing with_interrupts_enabled, now checking W1/W2 on entry
```

- All three check the held-lock count. Debug builds assert, and release builds skip the window. A skipped window
  is counted (`irq_window_skipped`), so a test can require zero skips.
- `irq_window` is a deliberate preemption point on the BSP: a pending tick is taken there, and `on_tick` may
  switch. That is the point of it.
- The held-lock count is per thread, not per CPU, for the reason the debug lockdep gives (`sync/switch_mutex.rs`): a
  preempted holder's count must stay with its thread. It is maintained by `SwitchMutex` acquire and release
  (including the token-release path a context switch uses) and by `IrqSafeGuard`. **This is the SMP-core part** that
  needs the cross-family lens: the scheduler's own lock is released on the context-switch path, so the count must be
  decremented against the acquiring thread, the same rule lockdep follows.

## 6. Per syscall: the fix and its falsifier

In the survey's ranked order, restricted to bodies the shipped images reach. Each row is its own build, behind the
shared kill-switch (§8).

| Syscall | Fix | Window at | Falsifier (fails on today's code) |
|---|---|---|---|
| `SYS_MAP_REGION` / `SYS_VM_MAP` (≤ 16 MiB zero-fill, `mm/pmap.rs:806/874`) | windows in the per-page allocate-and-zero loop, with the pmap lock dropped between batches; or zero before taking the lock | every 64 pages (256 KiB) | a 16 MiB map on the BSP while CPU 1 sends shootdowns at it: all ACKed and the BSP ticked during the call. Today, under TCG, a shootdown during the zero-fill waits for the whole fill |
| `SYS_WRITE` to the console (unbounded, 256-B chunks, `drivers/console/serial.rs:264`) | a window between chunks (the SERIAL and fb CONSOLE locks are released per chunk already); a per-call byte cap stays a separate question | every chunk | a 1 MiB console write on the BSP with a timed futex waiter: the waiter wakes on time |
| `SYS_SPAWN` (ELF copy, `sched/process.rs:4652`) | the segment copy and zero in chunks with windows, outside the cap-graph and process locks; the quiesce stays only around the page-table install | every 64 KiB | a spawn of a large ELF on the BSP while CPU 1 shoots down |
| `SYS_TENSOR_CREATE` / `TENSOR_WRITE` (64 MiB copies) | windows in the copy loop; the arena lock is not held across the copy | every 256 KiB | a 64 MiB tensor write with a co-runner on the BSP: the co-runner runs during it |
| `SYS_BUFFER_CREATE` (zeroes ≤ 64 MiB), `SYS_GPU_COMPUTE_SUBMIT_BLUR` | the zeroing loop and the blur's row loop | every 256 KiB, every row | as for TENSOR_WRITE |
| `SYS_SEND` / `RECV` / `PIPE_WRITE` (`cross_pmap_copy`, unbounded) | a per-call cap first (a design point for the channel owner: an unbounded copy is a defect whether or not interrupts are on), then windows between pages if the cap stays large | every page | a send of the cap's size with a co-runner |
| `SYS_MODEL_LOAD`'s build (`ai/model.rs:95`, hashing every weight) | the BLAKE3 and copy loop in `with_irqs_on`, the arena and registry locks taken only around the publish | per tensor | a model load on the BSP with a timed waiter |
| `SYS_FB_PRESENT` (per frame, `atrium/buffer.rs:408`) | the existing branch `claude/fb-present-irq-window` (`ab8004061`), redone on the primitive | per row band | already designed there |
| `SYS_MOUNT`, `SYS_INSTALL_RUN` | `with_irqs_on` around the volume reads and the bundle hash, which hold no spin lock; INSTALL_RUN's comments, which say interrupts are on, become true | whole body after the claim | an install of a bundle with a co-runner (the installer test) |

`SYS_INFER_RUN`'s glue and `SYS_GENERATE` are already IF-on where it matters (the survey). They are left as they are.

## 7. Discriminators shared by every row

- **The shootdown leg** (`inference_stack_shootdown`'s shape, CP-64): the body runs on the BSP while CPU 1 sends
  shootdowns. Pass: every one ACKed, `timeouts=0`, BSP ticks advanced during the call. The kill-switch-off build
  is the control and must time out (where the body runs longer than 50 ms under TCG; a body shorter than that gets
  the tick-count check only, and says so).
- **The skip counter:** every leg requires `irq_window_skipped = 0`. A skip means a window was placed under a lock,
  which is a placement bug, not a pass.
- **Lock discipline:** a host KAT for the held-lock count's acquire, release and token-release sequence, including
  a release on a context switch where the current thread has already advanced (the lockdep trap).

## 8. Kill-switch

One feature, `syscall-irq-windows`, default on in the test images first, then in the product images when each
row's leg is green. Off, `irq_window()` compiles to nothing and `with_irqs_on` keeps today's behaviour. The held-lock
count is kept in both builds, since it costs a per-thread increment per lock; the control builds the same kernel
with the feature off. Disabled ≡ today: every window site is a no-op, and `with_irqs_on` is
`with_interrupts_enabled`. Unit-test equality on the primitive covers it, and each row's control leg shows the old
behaviour.

## 9. Prior art (principle only; nothing vendored)

| Source | What it shows | License | Use |
|---|---|---|---|
| Linux `entry/common.c` (`syscall_enter_from_user_mode` enables interrupts) and `cond_resched()` with `preempt_count` | syscalls run interrupts-on; a long loop yields at lock-free points, and the lock count decides when that's legal | GPL-2.0 | principle only, never code |
| FreeBSD `critical_enter` / `critical_exit`, `maybe_yield()` | the same split: a critical-section depth gates preemption, and long kernel loops call a yield point | BSD-2-Clause | principle only |
| our own `inference_stack` (`mm/inference_stack.rs:360`) and the FB present branch | the opt-in works here; CP-63/64 record its obligations | ours | the model for §5 |

Nothing is borrowed, so the license and freshness check that gates vendoring doesn't arise. The upstream sources
were not re-fetched for this note; it relies on their documented, long-standing behaviour only.

## 10. Pitfall classes (`docs/concurrency-pitfalls.md`)

| CP | This change | Discriminator |
|---|---|---|
| CP-64 (long `IF=0` while shootdown-ready) | **guards** it, per syscall | the shootdown leg (§7) |
| CP-63 (a lock held across a long syscall) | **guards** it: W1 forbids a window under a spin lock, and each row moves the long part outside its lock | the skip counter; per-row code reading |
| CP-16 (wake path with a foreign lock held) | **N/A**: a window takes no lock | — |
| CP-95 / CP-65 (killing a thread Ready inside a syscall) | **relies on** OT-93's `ready_kill_safe`, unchanged | the existing `kill_ready_in_kernel` control |
| CP-15 / CP-21 (APs have no timer) | **stated**: a window on an AP is not a preemption point, only an IPI point | — |
| CP-56 (IF discipline fixed at one lock, missed at the one before) | **guards** it: the primitive checks the count, not a single lock | the lock-discipline KAT |
| CP-93 (the syscall return decided with interrupts off) | **unchanged**: windows close before `leave_syscall` | code reading |

## 11. For the PM

1. **Order.** First the primitive with the held-lock count and its KAT (one build, SMP-core, cross-family review).
   Then the rows of §6, one build each, MAP_REGION first: it is in every sign-in and unlock, and it is the cleanest
   lock-free loop.
2. **The default flip (option A)** is recorded as the follow-up. I'd open it as its own OT row once the count has run
   in debug builds through the gate, since that run is the audit A needs.
3. **The channel copy cap** (§6, SEND/RECV/PIPE_WRITE) is a design question for the IPC owner. It's listed, but it
   isn't decided here.
4. **The exact IF=0 measurement** stays parked (relays 726, 737). The falsifiers here are per syscall and don't
   depend on it.
5. **Review:** the primitive build needs a cross-family lens (SMP core); each row is a contained change (Luna-class
   per the routing table), except SPAWN, whose quiesce interplay makes it SMP-core too.
