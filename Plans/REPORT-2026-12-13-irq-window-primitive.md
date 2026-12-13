<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# IRQ-window primitive: what it adds, how it is proven, and its pitfall table

Seat L, branch `claude/irq-window-primitive` (rebased on main `7f40551b9`, which includes #115). The design is
`docs/THINK-2026-12-13-long-if0-syscalls.md` r3 (branch `claude/if0-syscall-think`), cleared by relay 952. This
build adds **the primitive only**. No syscall calls `irq_window` or `with_irqs_on` yet.

## Round 3: relay 999 (Janus), request changes; for the next reviewer

Relay 999 closed F1, F2, F4, F5 and the three F7 fixes. It left F6, F3 and the off-mode evidence open. This table
covers **every finding from both rounds**, with its state at this tip and where to check it. Line numbers are at this
branch's tip.

| Finding | State | Where it is enforced | What shows it |
|---|---|---|---|
| **F1** a saturated count drains to zero while a lock is held | Closed in 973; 999: PASS | `kernel/src/sync/held.rs:51` (`charge_to`), `:74` (`discharge_from`): CAS loops; overflow or underflow sets bit 31, after which nothing changes | KATs `draining_after_an_overflow_never_reaches_zero`, `overflow_poisons_the_counter`, `underflow_poisons_the_counter_for_good`, `the_limit_is_exact`; guest leg 8 |
| **F2** a forgotten guard's charge outlives its thread | Closed; 999: PASS, with a stated cost | `kernel/src/sched/thread.rs:326`, `kernel/src/sync/held_kernel.rs:204` (`reap_may_free`) | Guest leg 7 (exit holding a lock, quarantine, `force_unlock`, relock). **Cost, as 999 states it:** each quarantine keeps one `Thread` allocation for good (its stack, pmap, anchors, quota and FPU state are still freed). Nothing bounds the total in principle. In practice it takes a kernel bug, a forgotten guard or a poisoned counter: no ring-3 API can make a kernel thread exit holding a lock. Every quarantine is counted and printed in the `held-spin:` total at syscall return (`held_kernel.rs:53`), so a leak that repeats shows up in the log instead of silently using memory |
| **F3** the lint misses aliases | **Fixed in round 3** | `tools/irq-window-logic-tests/src/lib.rs:407` (`use_tree_refs`): inside a `use`, the tree is walked token by token; `spin` counts when it starts a path in a group with no prefix. `:568` (`sync_spin_names_only_once`): `sync/spin.rs` may name the crate only as `::spin::Once` | 999's counterexample `use {spin as raw};` is now a case in `the_lint_sees_every_spelling` (`:506`), with `use {spin};`, `use {core::cell::Cell, spin::Mutex};`, `use {{spin::{Mutex}}};` and the prefixed negatives. `a_private_alias_in_sync_spin_would_fail` is 999's `Hidden` alias. 17 host tests pass |
| **F4** skip logging can deadlock | Closed; 999: PASS | `kernel/src/arch/x86_64/irq_window.rs:78` (`note_skip`: count and flag only); `held_kernel.rs:53` (`report_if_due`, only at count 0); `kernel/src/sched/scheduler.rs:1757` | Guest skips while holding `SW`. An *unexpected* debug-build skip still asserts, by design |
| **F5** `with_irqs_on` IF restore | Closed; 999: PASS | `irq_window.rs:137` (IF=1), `:143` (`RestoreOff`, the skip), `:154` (IF=0 success) | Guest: a closure that changes IF either way leaves the caller's IF |
| **F6** per-CPU state read after GS can't be trusted | **Fixed in round 3** | See "The fatal-path GS audit" below: every reader and its gate | `irq_window_nmi_unknown_gs` and **new** `irq_window_pf_unknown_gs` (a ring-0 #PF on an AP with an unmapped GS base, `kernel-observability` on): the handler reaches the expected-fault hook with GS marked unknown. Its control, run by hand, skips the #PF's mark: the trace faults on GS, cascades into #DF and a panic, never reaches the hook, and fails all 4 attempts |
| **F7** acceptance gaps | Closed; 999: PASS for the legs and the three fixes | `kernel/src/test_harness.rs` (`run_irq_window_primitive`) | 1 and 4 CPUs |
| **Off-mode evidence** | **Replaced in round 3** | `tools/irq-window-logic-tests/reloc-compare.py` | See "Feature on vs off" below: a byte comparison with relocations accounted for, failing on two deliberate changes. The operand-erasing disassembly script is deleted |
| Report: old commit labels | Fixed | — | 999 noted that the round-2 table's commit labels were from before the rebase. Commits are now named only by title, since every rebase renames them |

### The fatal-path GS audit (F6)

The contract: a handler that may run with the user's GS base live, or in a swapgs transition, marks GS unknown
(`enter_unknown_gs`, `held_kernel.rs:196`) **before** anything reads per-CPU state through GS. From then on, every
GS reader below checks `per_cpu_is_ready()` (exactly READY) first. The handlers that mark never return.

**Where the mark is set** (`kernel/src/arch/x86_64/idt.rs`):
- `:1442` NMI;
- `:1126` #DF;
- `:1183` #MC;
- `:812` `fatal_kernel_trap`, which every fatal kernel-mode exception reaches;
- `:1028` a ring-0 #PF. **New:** it is marked at the top of `page_fault` for CPL 0, before the trace at `:1060`, the
  test hook, and the print.

A ring-3 fault swaps GS first (`contain_user_fault`, and `page_fault`'s CPL-3 `swapgs`), so it runs on the kernel GS.

**Every per-CPU reader reachable from those paths, and its gate:**

| Reader | Gate |
|---|---|
| A counted lock's count lookup (`held_kernel.rs:76`, `current_counter`): `SwitchMutex`, `IrqSafeMutex`, `TicketMutex`, `Once`/`Lazy` | `gs_usable()` (`:69`): otherwise the boot counter |
| `SwitchMutex`'s diagnostic owner record (`switch_mutex.rs:320`) | `per_cpu_is_ready()` (`:324`) |
| **New:** `SwitchMutex`'s ordered-lock lockdep (`acquire`, `held_mask`, `release_key`) | `identity_known()` (`switch_mutex.rs:66`). Acquire returns `NO_KEY` (`:84`); `held_mask` returns 0 (`:121`); release ignores `NO_KEY` (`:136`). Lockdep is a diagnostic, so it simply tracks nothing then |
| `thread_count()` (window eligibility) | `gs_usable()` and a zero boot counter (`held_kernel.rs:137`) |
| **New:** the `kernel-observability` trace's CPU id (`observability.rs:407`) | `per_cpu_is_ready()` (`:418`); records `u32::MAX` otherwise |
| **New:** the log sink's stage-only check (`log/block_sink.rs`, `on_stage_only_cpu`) | `per_cpu_is_ready()` (`:677`); the line is written, not staged |
| **New:** the framebuffer overlay tag (`drivers/fb/mod.rs`, `overlay_tag`) | `per_cpu_is_ready()` (`:306`); the tag matches no owner |
| **New:** the panic path's test witness `frame_alloc_held_here` (`mm/mod.rs`) | `per_cpu_is_ready()` (`:89`); answers false |
| **New:** the inference-shootdown control's CPU check in `panic_failed` (`test_harness.rs:7177`) | `per_cpu_is_ready()` |
| `park_from_nmi` (`cpu_stop.rs:151`) | Reads no GS: it uses the LAPIC id |

**Checked, and not reachable from a fatal path:**
- the panic handler (`panic.rs`), `panic_takeover`, `enter_panic` and `panic_flush`: they read no per-CPU state
  except through the counted locks above;
- the `kernel-observability` scheduler counters (context switch, dispatch, ready depth, tick, preemption, yield):
  only the scheduler calls them, and a fatal handler never switches;
- the heap counters, which read no per-CPU state.

**What the audit doesn't cover:** a future returning exception, a debugger breakpoint placed inside a transition, or
a new entry path. Each needs the same audit when it is added. On a non-fatal path the surviving CPUs' own GS stays
valid (999's call-path audit); the global "unknown" state only makes them fail closed.

**The invariant, narrowed to what holds:** once a CPU has marked GS unknown, no lock and no checked reader on any CPU
reads per-CPU state through GS. One exception is deliberate: the timer's balance check reads the interrupted
thread's counter through the timer CPU's own published pointer. The timer is entered on the kernel GS, so that read
is valid (`interrupted_thread_count`).

## Round 2: relay 973 (Janus), request changes

Kept as the record of round 2; the Round 3 table above supersedes it where they differ. The commits are "relay 973
fixes F1-F6" and "relay 973 F7 legs, the NMI discriminator, and two fixes they found".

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
| With no caller, the window feature adds no code | See "Feature on vs off" below: a per-symbol byte comparison with relocations accounted for, which fails on a one-instruction change |
| Counting matches main's lock behaviour | `irq_window_primitive`, step 1: each lock kind counts 1, a failed `try_lock` counts nothing, and a failed `IrqSafeMutex::try_lock` leaves IF as it was; the guard restores IF; `Once`/`Lazy` run their initializer once, charged, and are 0 after |
| Token order and per-thread attribution | KATs `a_release_after_the_switch_is_charged_to_the_acquirer_not_the_next_thread`, `the_token_discharges_exactly_once`, `a_reused_counter_starts_clean`; guest step 5: a thread on the same CPU holds a lock across 100 yields while the main thread's count stays 0, and the holder's count goes 1 → 0 |
| The window opens only where it may | Guest step 2: at count 0 with IRQ0 pending in the PIC IRR, the window takes the tick and leaves IF off. Step 3: under a lock, the window is a counted skip and the tick stays pending |
| The count is what makes the skip | `irq_window_count_off_control` (nothing counted): the window under the same lock opens and takes the tick |
| Nothing else regressed | Local QEMU sweep at `NEO_SMP=4` (CI's setting), debug builds so the balance asserts run: 57 scenarios (the smoke list, the SMP, thread, TLB, kill, futex and timer scenarios, and this build's two), 56 pass. `lapic_timer_tick_x2apic` fails with `mode=xAPIC` and fails the same way on main's base `cb95ee623` in this container (its QEMU gives no x2APIC), so it isn't this change. After the `held` split, 7 of them re-ran green (both of this build's, `kill_at_exit`, `threads_futex`, `smp_per_cpu_scheduler_smoke`, `smp_cross_cpu_migration_reap`, `inference_stack_shootdown`) |

## Feature on vs off (relay 973 §6, replaced in round 3 for relay 999)

**What is compared:** this branch's release `product` kernel with `syscall-irq-windows` off, against the same with
it on. It is **not** a comparison with main: the count, the migration and the lock changes are in both
configurations, so this branch is not binary-equal to main and doesn't claim to be.

**How** (`tools/irq-window-logic-tests/reloc-compare.py`): both kernels are linked with `--emit-relocs`
(`cargo rustc --release --features product[,syscall-irq-windows] -- -C link-arg=--emit-relocs`), so each keeps its
relocation records. For every sized function and data object, the script compares two things:
- **The symbol's bytes, exactly**, except the bytes a relocation record covers. Those are the only bytes the linker
  fills in, and the relocation records are the authority for which bytes they are.
- **The symbol's relocation list, exactly:** offset, type and target.
  - A named target is compared by its name, with only the crate hash normalized, plus the addend.
  - A section-relative target is resolved to the named symbol covering it, plus the offset into it.
  - Anonymous data is compared by the 32 bytes at the address referred to.

Immediates, displacements, opcodes and local branch offsets are compared as bytes, unchanged. The script exits 2 on
a parse failure, an unknown relocation type, an empty symbol set, or two symbols with the same normalized name.

**Result at this tip:** 1,206 functions and 463 data objects (5,384,942 bytes, 30,912 relocations), **identical**
(exit 0).

**It fails when it should.** Each control is a one-line temporary edit, built the same way, then reverted:
- `UNKNOWN_GS` 2 → 4, one immediate in an inlined `lock add`: exit 1, `differs:` `page_fault`, `double_fault`,
  `machine_check`, `fatal_kernel_trap` and `nmi`. Those are exactly the five handlers that inline the mark.
- one character of the `held-spin:` report string: exit 1, `differs:` the one anonymous string object.

**What it doesn't cover:**
- data with no symbol that no relocation refers to;
- the order of functions in the image, which follows the feature-dependent crate hash, so the raw images differ;
- other feature sets.

At the source level, both window functions are cfg'd to `false` / `f()` when the feature is off.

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
| CP-2, CP-37, CP-56 (a spin wait needing this CPU's interrupt; a lock taken at IF=1 and IF=0; IF discipline on one lock only) | **Introduced** by any window; **guarded** by the count on every counted primitive and the skip. Completeness rests on the lint (a source check with a use-tree walk, an export rule, a dependency list and foreign-lock names) and on review. The lint is not type resolution: a lock in a dependency's internals, or a new dependency's lock under a name the list doesn't have, isn't seen | KAT handler attribution; guest step 3 (a window under a held lock skips; the tick stays pending, checked in the IRR); `irq_window_count_off_control` opens it |
| CP-73, CP-22 (STI shadow) | **Relied on:** the `nop` after `sti` is where a pending interrupt lands | Guest step 2: a window at count 0 takes the pending IRQ0 |
| CP-44 (per-CPU access on an unknown GS) | **Was introduced by the migration (F6), now guarded:** NMI, #MC, #DF, fatal traps and a ring-0 #PF mark GS unknown before any lock or checked reader; every GS reader on those paths is gated (the audit in Round 3) | `irq_window_nmi_unknown_gs`, `irq_window_pf_unknown_gs`, and their controls |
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
