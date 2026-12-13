<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# IRQ-window primitive: what it adds, how it is proven, and its pitfall table

Seat L, branch `claude/irq-window-primitive` (rebased on main `9b2528ac6`). The design is
`docs/THINK-2026-12-13-long-if0-syscalls.md` r3 (branch `claude/if0-syscall-think`), cleared by relay 952. This
build adds **the primitive only**. No syscall calls `irq_window` or `with_irqs_on` yet.

## Round 2: relay 973 (Janus), request changes

Every finding, what changed, and what now shows it. Commits: `459bc3d9f` (F1–F6), `80f9392e0` (F7 legs, the NMI
scenario, and two bugs those legs found).

| Finding | Change | Evidence |
|---|---|---|
| **F1** saturation drains to zero while a lock is held | A counter that overflows or underflows is **poisoned** for good (bit 31): it never changes again and is never zero, so its thread never gets a window. Every update is a CAS loop. Only the charge that poisons is counted and debug-asserted; an already-poisoned thread's later locks aren't (they recursed through the panic's serial lock, which the guest leg found) | KATs `draining_after_an_overflow_never_reaches_zero` (the review's sequence), `overflow_poisons_the_counter`, `underflow_poisons_the_counter_for_good`, `the_limit_is_exact`; guest leg 8: a thread charges past the limit, drains, is refused a window, and is quarantined |
| **F2** a forgotten guard's charge outlives its thread | `Thread::free` keeps (quarantines) a thread's storage whose counter isn't zero, counted, instead of returning it to the slab. A charge can therefore never point into reused memory | Guest leg 7: a thread exits holding a lock, is quarantined at reap, then the lock's `force_unlock` discharges safely and the lock is taken again |
| **F3** the lint is a per-line spelling check | It now reads whole files with comments and strings removed. It catches aliases (`use spin as raw;`), split imports, brace groups and absolute paths, and leaves locals named `spin` alone. It also checks that `sync/` re-exports no raw `spin` item, that the kernel's dependencies match an audited list (no renames), and that no foreign lock type is used (`LockedHeap`, `spinning_top`, `lazy_static`, ...). **It is still not type resolution**, and the report no longer calls the count "lint-enforced complete" | `the_lint_sees_every_spelling` (the review's alias and split-import cases), `sync_exports_no_raw_spin_item`, `kernel_dependencies_are_audited`, `kernel_uses_no_lock_type_another_crate_exports` |
| **F4** skip logging can deadlock | The skip path only counts (lock-free). Skips, poisonings and quarantines set a report flag at power-of-two totals. `leave_syscall` prints the totals when the thread holds nothing | Guest legs take skips while holding `SW` and then print normally; no print on any skip path (source) |
| **F5** `with_irqs_on`'s IF=1 shortcut doesn't restore | Every feature-on path restores the caller's IF: IF=1 through `with_interrupts_enabled`, and the skip path through a guard that turns interrupts off again. (`x86_64`'s `without_interrupts` only re-enables, which the new leg caught) | Guest: at IF=1 a closure that disables interrupts returns with IF on; under a lock (skip) a closure that enables them returns with IF off |
| **F6** NMI printing reads GS | One state word: bit 0 = per-CPU ready; NMI, #MC, #DF and every fatal kernel trap add 2 first thing. While it isn't exactly READY, no lock reads GS (counts go to the boot counter, no owner record), and every window refuses. Windows also refuse while the boot counter is nonzero. Those handlers halt, so this never reverts: after an NMI the machine is fail-closed | **`irq_window_nmi_unknown_gs`** (4 CPUs): CPU 1 sets an unmapped GS base and `swapgs`, as in a transition; the BSP sends it an NMI; the NMI prints its trap line and every window refuses afterwards. **Control** (`..._control`, ignored in the gate, run by hand): the NMI doesn't mark GS unknown, and the run hangs right after it begins, with no trap line (the GS read faulted with the serial lock held) |
| **F7** acceptance incomplete | New legs, at **1 and 4 CPUs**: a successful `try_lock` (both kinds); a failed IRQ-safe try at IF=1; `Once`/`Lazy` called again run nothing; a concurrent `Once` on two CPUs runs its initializer once; the skipped tick is still pending in the PIC IRR; a timer switch inside the window's instruction sequence keeps xmm8–15 (a co-runner on the same CPU clobbers them); quarantine; poison; another CPU's held lock is not this thread's | `irq_window_primitive` passes at `NEO_SMP=1` (the cross-CPU leg reports `skipped=single_cpu`) and `NEO_SMP=4` |
| Report: switch token | Corrected below: the token's discharge is **before** the assembly stack switch; only the lock byte's unlock is on the new stack | — |

**What is still not covered, said plainly.**
- **A release-build skip.** Neo-test kernels are debug builds. The skip legs use the expected-skip hook, so the
  debug assertion lets them through; the path they run is the release path apart from that assertion.
- **A thread migrating between CPUs while it holds a lock.** The counter lives in the thread's slab allocation and
  the release uses the saved pointer, so it doesn't depend on the CPU. No leg moves a lock-holding thread across
  CPUs: the scheduler has no stealing, and a thread moves only after it parks.
- **An NMI from ring 3** proper. The leg reproduces its GS state (a non-kernel GS base at CPL 0, as in a transition),
  not a ring-3 entry.
- **Dependency-internal locks.** These are held only inside a dependency's own calls, and no window is opened from a
  dependency, so they need no count. The lint can't see them.
- **`ParkMutex` (OT-101, on main since #115) is not counted, by design.** A waiter parks instead of spinning, and an
  interrupt handler may never take one. So a window opened while holding one can't cause the IF=0 spin deadlock the
  count exists to prevent (CP-2/37). Its internal waiter queue is an `IrqSafeMutex`, which is counted.
- **A future ready-queue stealer** would break `current_counter`'s unpinned CPU lookup (review note). It isn't
  pinned, because no involuntary migration exists today.

## What it adds

- **A held-spin-lock count per thread** (`kernel/src/sync/held.rs`, the pure rules the host KAT mounts, and
  `held_kernel.rs`, the per-CPU side; `sync::held` re-exports both). Every spin primitive charges the count when
  it acquires and discharges it when it releases: `SwitchMutex` (and the `IrqSafeMutex` built on it), `TicketMutex`,
  and the counted `Once`/`Lazy` in `kernel/src/sync/spin.rs`, which charge while their initializer runs.
  - Each lock stores the counter it charged (`held::Charge`), and that counter is swapped out at release. The
    scheduler changes identity before the switch token is released, and the token discharges the counter the lock
    saved: the acquirer's, exactly once. That discharge happens **before** the assembly stack switch; only the
    lock byte's unlock is on the new stack. IF stays off throughout.
  - Locks charge a static boot counter until every CPU has its per-CPU block, and again whenever a CPU is in an
    NMI, #MC, #DF or fatal trap (F6). `thread_count()` is `None` then, and also while the boot counter is nonzero,
    so a window refuses.
  - A counter that overflows (`LIMIT` = 2^16) or underflows is poisoned for good (F1). A thread that exits charged
    is quarantined (F2). Debug builds assert the count is 0 at syscall return, and that the timer handler leaves the
    interrupted thread's own count as it found it.
- **The migration and its lint.** 46 kernel files use `crate::sync::spin::` instead of `spin::`. The lint (F3, above)
  refuses the `spin` crate outside `sync/spin.rs` and the allocator (`mm/heap.rs`, as THINK §5 says). It is a source
  check plus a dependency and export audit, not type resolution.
- **The window** (`kernel/src/arch/x86_64/irq_window.rs`), behind the feature `syscall-irq-windows`:
  - `irq_window()` does nothing at IF=1. At count 0 it runs `sti; nop; cli`. Otherwise it skips: the skip is
    counted (lock-free; printed later at syscall return) and asserted in a debug build unless a test said to expect
    it.
  - `with_irqs_on(f)` runs `f` with interrupts on at count 0, or at the caller's IF under a skip. The caller's IF is
    restored on every feature-on path.
  - With the feature off, `irq_window()` is `false` and `with_irqs_on(f)` is `f()`.

## How main's behaviour is shown unchanged

Binary and timing equality with main are not claimed (THINK §8): the count and the migration are in every build.
The claims are these.

**The migration is not "the same apart from the count"** (relay 973 §2). Mutual exclusion, ordering, fairness
class and masking match spin 0.9.8's. But:
- the migrated guard is `SwitchMutexGuard`, which is `!Send`/`!Sync` (spin's guard isn't);
- migrated locks gain the diagnostic owner record under `kernel-diagnostic`;
- the counted `Lazy` takes an `Fn` and has different automatic `Send`/`Sync` bounds (every current use is a static
  function-pointer initializer);
- `SERIAL` became a lock whose acquisition read GS. That was F6, now gated.

| Claim | Evidence |
|---|---|
| With no caller, the window feature adds no code | See "Feature on vs off" below: the claim rests on the source cfg and a normalized whole-disassembly comparison, not on section or symbol sizes (relay 973 §6: those can't show code identity) |
| Counting matches main's lock behaviour | `irq_window_primitive`, step 1: each lock kind counts 1, a failed `try_lock` counts nothing, and a failed `IrqSafeMutex::try_lock` leaves IF as it was; the guard restores IF; `Once`/`Lazy` run their initializer once, charged, and are 0 after |
| Token order and per-thread attribution | KATs `a_release_after_the_switch_is_charged_to_the_acquirer_not_the_next_thread`, `the_token_discharges_exactly_once`, `a_reused_counter_starts_clean`; guest step 5: a thread on the same CPU holds a lock across 100 yields while the main thread's count stays 0, and the holder's count goes 1 → 0 |
| The window opens only where it may | Guest step 2: at count 0 with IRQ0 pending in the PIC IRR, the window takes the tick and leaves IF off. Step 3: under a lock, the window is a counted skip and the tick stays pending |
| The count is what makes the skip | `irq_window_count_off_control` (nothing counted): the window under the same lock opens and takes the tick |
| Nothing else regressed | Local QEMU sweep at `NEO_SMP=4` (CI's setting), debug builds so the balance asserts run: 57 scenarios (the smoke list, the SMP, thread, TLB, kill, futex and timer scenarios, and this build's two), 56 pass. `lapic_timer_tick_x2apic` fails with `mode=xAPIC` and fails the same way on main's base `cb95ee623` in this container (its QEMU gives no x2APIC), so it isn't this change. After the `held` split, 7 of them re-ran green (both of this build's, `kill_at_exit`, `threads_futex`, `smp_per_cpu_scheduler_smoke`, `smp_cross_cpu_migration_reap`, `inference_stack_shootdown`) |

## Feature on vs off (relay 973 §6)

The release `product` kernel, built with and without `syscall-irq-windows` at `80f9392e0` (toolchain in
`rust-toolchain.toml`), compared function by function with `tools/irq-window-logic-tests/disasm-compare.py`:
- the full `objdump -d` of each;
- normalized only for addresses, branch and call targets, and the crate hash in mangled names;
- every function body compared whole.

Result: the same **1,203 functions**, **every body identical** (278,747 instructions), and the same number of `sti`
instructions (1,459) in each. No function exists in one and not the other. Unlike the earlier size and symbol
inventory, this compares the instructions themselves, so an inlined `sti; nop; cli` or a changed branch would show.

What this does not cover:
- data sections. Their contents hold addresses that move with layout, so they weren't compared, only their sizes
  (equal).
- other feature sets. It holds for the product configuration.

At the source level, both window functions are cfg'd to `false` / `f()` when the feature is off. The module's
counters (`TAKEN`, `SKIPPED`) are unconditional, but with no caller they are eliminated as dead code.

The raw images are still not byte-identical: function order follows the feature-dependent crate hash.

## Forgotten-guard and explicit-unlock audit (THINK §8)

Every `mem::forget` of a guard, and every explicit unlock, in `kernel/src` outside `sync/`:

| Site | What happens to the count |
|---|---|
| `sched/scheduler.rs:2002`, `:2275-2278`, `:2339-2342`, `:2419-2422` (the switch tokens) | `release_token_for_context_switch` discharges the acquirer's counter, read from the lock, exactly once, before the stack switch; the guard is then forgotten |
| `fb/progress.rs:155`, `fb/mod.rs:277` (`force_unlock` on the panic path) | `force_unlock` discharges the counter the holder charged, then releases, so a stolen lock leaves no count behind |
| `mm/tlb_shootdown.rs:93` (`close_for_stop`, `power-stop-cpus`) | The shootdown lock is kept for good on a CPU that stops with IF=0 and never returns to a syscall or a window; its count stays 1, which is correct (it holds the lock). Its thread is never reaped (CP-105) |
| A forgotten guard followed by the thread's exit | The thread's storage is quarantined at reap (F2), so a later `force_unlock` discharges into memory that was never reused |
| `console/serial.rs:130`, `:140` (`neo-test-fb-panic-holding-serial`, `neo-test-ot90-stop-wedged`) | Test-only; the holder panics or is stopped and never returns, as on the panic path |
| `mm/heap.rs:160` | The allocator's lock is the lint's one exception (THINK §5) and is not counted |
| `usb/ehci.rs:553-555`, `usb/hid_*.rs:173-175` | Not lock guards (DMA buffers and a replaced slot) |

## Pitfall table (`docs/concurrency-pitfalls.md`)

| CP | Introduced / guarded / relied on / N/A | Discriminator |
|---|---|---|
| CP-2, CP-37, CP-56 (a spin wait needing this CPU's interrupt; a lock taken at IF=1 and IF=0; IF discipline on one lock only) | **Introduced** by any window; **guarded** by the count on every counted primitive and the skip. Completeness rests on the lint and audits (F3), not type resolution | KAT handler attribution; guest step 3 (a window under a held lock skips; the tick stays pending, checked in the IRR); `irq_window_count_off_control` opens it |
| CP-73, CP-22 (STI shadow) | **Relied on:** the `nop` after `sti` is where a pending interrupt lands | Guest step 2: a window at count 0 takes the pending IRQ0 |
| CP-44 (per-CPU access on an unknown GS) | **Was introduced by the migration (F6), now guarded:** NMI, #MC, #DF and fatal traps mark GS unknown before any lock | `irq_window_nmi_unknown_gs` and its control |
| CP-1, CP-71 (lock-order recursion; logging under a lock) | **Guarded (F4):** the skip, poison and quarantine paths take no lock and print nothing; totals print at syscall return | Guest skips taken while holding `SW`; source (no print on those paths) |
| CP-10, CP-11 (compiler barriers; atomic ordering) | **Relied on:** the window's asm has no `nomem`, so it is a compiler barrier; the counter is Relaxed and synchronizes nothing; the lock's own Acquire/Release orders the protected data and the `Charge` handover | Source; the KATs for handover |
| CP-17, CP-27 (publication, readiness) | **Relied on:** the per-CPU pointer is published under the scheduler lock with IF off at each identity change; readiness is one Acquire/Release state word | Guest step 5 (per-thread attribution); degraded readiness refuses windows (`thread_count` is `None`) |
| CP-30, CP-36, CP-35 (raw-stack teardown and lifetime; relocation state) | **Guarded (F2):** a charged thread's storage is quarantined; counters live in the slab `Thread`, which a migration doesn't move | Guest leg 7; migration of a lock holder isn't exercised (stated above) |
| CP-38, CP-41 (SIMD/FP across an interrupt and a switch) | **Relied on:** entry save/restore and the switch's FPU save | Guest leg 6: a timer switch inside the window's sequence keeps xmm8–15 while a co-runner clobbers them |
| CP-105 (parked CPU, abandoned locks) | **Relied on:** a stopped holder's thread is never reaped, so its counter stays valid for a takeover `force_unlock` | Source; guest leg 7 covers the reaped case |
| CP-82 (a `Once` whose initializer can be preempted) | **Guarded:** the counted `Once` charges while its initializer runs, so no window opens inside one | Guest step 1 (`once=1 lazy=1`), a second call runs nothing, and the two-CPU race runs the initializer once |
| CP-12 (ABA on a reused slot) | **Guarded:** one acquisition discharges exactly once (the swapped-out charge); a counter is reused only at zero (F2) | KATs `the_token_discharges_exactly_once`, `a_counter_at_zero_carries_nothing`; guest leg 7 |
| CP-95 (force-kill of a thread Ready inside a syscall) | **Relied on, unchanged:** OT-93's raw-kill exclusion (`scheduler.rs`, the Ready-in-syscall rule) and park-site lifetime rules. The syscall-return assert can't see a killed holder that never returns, and isn't claimed to | `kill_*` scenarios in the sweep |
| CP-93 (flag check then return to user with IF on) | **N/A:** no window on the return path; `irq_window` leaves IF off | Guest step 2 (`if_after=off`) |
| CP-64 (long IF=0 while shootdown-ready) | **N/A here:** this build adds no window to any syscall; each later row guards it with THINK §7's shootdown leg | — |
| CP-49, CP-99 (SMAP across a switch; user-copy fault recovery) | **N/A here:** no copy loop opens a window yet; the rows that add them carry B4 | — |

**Host builds.** `TicketMutex` counts only under `cfg(target_os = "none")`, because a host crate mounts it
(`cap-graph-logic-tests`). The kernel is always built for that target, so the real kernel always counts it.
`tools/slab-magazine-tests` mounts `slab.rs` and gets a `sync::spin` shim with the `spin` crate's own types.

## Commands

```
cargo test -p irq-window-logic-tests
cargo neo-test irq_window_primitive irq_window_count_off_control
cd kernel && cargo clippy -Zjson-target-spec --features syscall-irq-windows -- -D warnings
```
