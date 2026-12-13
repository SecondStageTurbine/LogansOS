<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# IRQ-window primitive: what it adds, how it is proven, and its pitfall table

Seat L, branch `claude/irq-window-primitive` (from main `cb95ee623`). The design is
`docs/THINK-2026-12-13-long-if0-syscalls.md` r3 (branch `claude/if0-syscall-think`), cleared by relay 952. This
build adds **the primitive only**. No syscall calls `irq_window` or `with_irqs_on` yet.

## What it adds

- **A held-spin-lock count per thread** (`kernel/src/sync/held.rs`, the pure rules the host KAT mounts, and
  `held_kernel.rs`, the per-CPU side; `sync::held` re-exports both). Every spin primitive charges the count when
  it acquires and discharges it when it releases: `SwitchMutex` (and the `IrqSafeMutex` built on it), `TicketMutex`,
  and the counted `Once`/`Lazy` in `kernel/src/sync/spin.rs`, which charge while their initializer runs.
  - Each lock stores the counter it charged (`held::Charge`), and that counter is swapped out at release. A switch
    token released after the scheduler has changed identity therefore discharges the thread that acquired it, and
    exactly once.
  - Until every CPU has its per-CPU block (`per_cpu_ready()`, set when the SMP ready-barrier clears or on a
    single-CPU boot), locks charge a static boot counter. `thread_count()` is `None` there, so a window skips.
  - The count refuses to overflow (`LIMIT` = 2^16) or underflow. Debug builds assert the count is 0 at syscall
    return, and that the timer handler leaves it as it found it.
- **The migration and its lint.** 46 kernel files use `crate::sync::spin::` instead of `spin::`. The lint
  (`tools/irq-window-logic-tests`, `kernel_uses_only_counted_spin_primitives`) fails on any other spelling of a raw
  `spin` lock in the kernel. Its one exception is the allocator, `mm/heap.rs`, as THINK §5 says.
- **The window** (`kernel/src/arch/x86_64/irq_window.rs`), behind the feature `syscall-irq-windows`:
  - `irq_window()` does nothing at IF=1. At count 0 it runs `sti; nop; cli`. Otherwise it skips: the skip is
    counted, logged at power-of-two counts, and asserted in a debug build unless a test said to expect it.
  - `with_irqs_on(f)` runs `f` with interrupts on at count 0, or at the caller's IF under a skip.
  - With the feature off, both do nothing beyond calling `f`.

## How main's behaviour is shown unchanged

Binary and timing equality with main are not claimed (THINK §8): the count and the migration are in every build.
The claims are these.

| Claim | Evidence |
|---|---|
| With no caller, the window feature adds no code | `product` release kernel with and without `syscall-irq-windows`: same `size` (text 1301881, data 44888, bss 4210361); the same 1,381 symbols at the same sizes once the crate hash in mangled names is normalized; no `irq_window` symbol in either. The raw images are **not** byte-identical: the function order follows the crate hash, which the feature set changes (one earlier build happened to match; the final tree's does not) |
| Counting matches main's lock behaviour | `irq_window_primitive`, step 1: each lock kind counts 1, a failed `try_lock` counts nothing, and a failed `IrqSafeMutex::try_lock` leaves IF as it was; the guard restores IF; `Once`/`Lazy` run their initializer once, charged, and are 0 after |
| Token order and per-thread attribution | KATs `a_release_after_the_switch_is_charged_to_the_acquirer_not_the_next_thread`, `the_token_discharges_exactly_once`, `a_reused_counter_starts_clean`; guest step 5: a thread on the same CPU holds a lock across 100 yields while the main thread's count stays 0, and the holder's count goes 1 → 0 |
| The window opens only where it may | Guest step 2: at count 0 with IRQ0 pending in the PIC IRR, the window takes the tick and leaves IF off. Step 3: under a lock, the window is a counted skip and the tick stays pending |
| The count is what makes the skip | `irq_window_count_off_control` (nothing counted): the window under the same lock opens and takes the tick |
| Nothing else regressed | Local QEMU sweep at `NEO_SMP=4` (CI's setting), debug builds so the balance asserts run: 57 scenarios (the smoke list, the SMP, thread, TLB, kill, futex and timer scenarios, and this build's two), 56 pass. `lapic_timer_tick_x2apic` fails with `mode=xAPIC` and fails the same way on main's base `cb95ee623` in this container (its QEMU gives no x2APIC), so it isn't this change. After the `held` split, 7 of them re-ran green (both of this build's, `kill_at_exit`, `threads_futex`, `smp_per_cpu_scheduler_smoke`, `smp_cross_cpu_migration_reap`, `inference_stack_shootdown`) |

## Forgotten-guard and explicit-unlock audit (THINK §8)

Every `mem::forget` of a guard, and every explicit unlock, in `kernel/src` outside `sync/`:

| Site | What happens to the count |
|---|---|
| `sched/scheduler.rs:2002`, `:2275-2278`, `:2339-2342`, `:2419-2422` (the switch tokens) | `release_token_for_context_switch` hands over the token; the release after the switch discharges the acquirer's counter, read from the lock, exactly once (KATs above) |
| `fb/progress.rs:155`, `fb/mod.rs:277` (`force_unlock` on the panic path) | `force_unlock` discharges the counter the holder charged, then releases, so a stolen lock leaves no count behind |
| `mm/tlb_shootdown.rs:93` (`close_for_stop`, `power-stop-cpus`) | The shootdown lock is kept for good on a CPU that stops with IF=0 and never returns to a syscall or a window; its count stays 1, which is correct (it holds the lock) |
| `console/serial.rs:130`, `:140` (`neo-test-fb-panic-holding-serial`, `neo-test-ot90-stop-wedged`) | Test-only; the holder panics or is stopped and never returns, as on the panic path |
| `mm/heap.rs:160` | The allocator's lock is the lint's one exception (THINK §5) and is not counted |
| `usb/ehci.rs:553-555`, `usb/hid_*.rs:173-175` | Not lock guards (DMA buffers and a replaced slot) |

## Pitfall table (`docs/concurrency-pitfalls.md`)

| CP | Introduced / guarded / N/A | Discriminator |
|---|---|---|
| CP-2, CP-37, CP-56 (a spin wait needing this CPU's interrupt; a lock taken at IF=1 and IF=0; IF discipline on one lock only) | **Introduced** by any window; **guarded** by the complete count (every spin primitive, lint-enforced) and the skip | KAT `handler_lock_is_attributed_to_the_interrupted_thread_and_balanced`; guest step 3 (window under a held lock skips, tick stays pending); control opens it |
| CP-82 (a `Once` whose initializer can be preempted) | **Guarded:** the counted `Once` charges while its initializer runs, so no window opens inside one | Guest step 1 (`once=1 lazy=1` inside the initializer) |
| CP-12 (ABA on a reused slot) | **Guarded, narrowly:** a lock swaps its charged counter out at release, so one acquisition discharges exactly once; a thread's storage is reused only after it holds nothing, and its constructor zeroes the count | KATs `the_token_discharges_exactly_once`, `a_reused_counter_starts_clean`; the debug assert at syscall return |
| CP-95 (force-kill of a thread Ready inside a syscall) | **Relied on, unchanged:** a thread killed holding locks never returns to count 0, and the debug assert at syscall return would catch an unbalanced path | `kill_*` scenarios in the sweep; debug assert in `leave_syscall` |
| CP-93 (flag check then return to user with IF on) | **N/A:** no window is placed on the return path; `irq_window` leaves IF as it found it (off) | Guest step 2 (`if_after=off`) |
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
