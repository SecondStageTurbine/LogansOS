<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# PR body draft: the interrupt-window primitive (held-spin count, counted locks, `irq_window`)

*(Branch `claude/irq-window-primitive`, at `e9d99bd25`, rebased on main `ecedee29b`. Not opened. SMP core:
`full-alone`, a batch of one. Relay 973 (Janus) requested changes; its fixes are on top, out for the re-check.)*

## Round 2 (relay 973)

- **Fail-closed count (F1):** an overflow or underflow poisons the counter for good, so that thread gets no window
  again.
- **Quarantine (F2):** a thread that exits with locks still charged is quarantined; its storage is never reused.
- **Lint (F3):** whole-file, plus audits of `sync/`'s exports, the dependency list and foreign lock types.
- **Lock-free skip (F4):** skips are counted; the totals print at syscall return.
- **IF restore (F5):** the caller's IF is restored on every feature-on path.
- **NMI-safe locks (F6):** NMI, #MC, #DF and fatal traps mark GS unknown before any lock.
- **New guest legs (F7)**, at 1 and 4 CPUs, and a new scenario `irq_window_nmi_unknown_gs`. Its control is ignored in
  the gate; run by hand, it times out.
- **Feature off vs on:** compared by normalized whole disassembly, 1,203 identical function bodies.

The per-finding table and what is still not covered are at the top of the report.

## What this does

It adds the primitive that long syscall bodies will use to let interrupts in, and **nothing calls it yet**. Design:
`docs/THINK-2026-12-13-long-if0-syscalls.md` r3, cleared by relay 952. The full evidence, the forgotten-guard audit
and the pitfall table are in `Plans/REPORT-2026-12-13-irq-window-primitive.md` on the branch.

- **A held-spin-lock count per thread.** It covers every spin primitive: `SwitchMutex` and the `IrqSafeMutex` built on
  it, `TicketMutex`, and counted `Once`/`Lazy` while their initializer runs.
  - Each lock remembers the counter it charged. So a switch token released after the scheduler changed identity
    discharges the acquirer, exactly once.
  - Before every CPU has its per-CPU block, locks charge a boot counter, and a window skips.
  - Debug builds assert the count is 0 at syscall return and is left unchanged by the timer handler.
- **The migration:** 46 kernel files move from `spin::` to `crate::sync::spin::`. A lint fails on any raw `spin`
  lock outside `sync/`, except the allocator's.
- **`irq_window()` and `with_irqs_on()`**, behind `syscall-irq-windows`.
  - At count 0, `irq_window()` runs `sti; nop; cli`. Under a held lock it skips, and a skip is counted (and asserted
    in debug unless a test expects it).
  - Off, both do nothing but call the closure.

## Evidence

- **Host KATs:** `tools/irq-window-logic-tests`, 15 tests (round 2 adds the poison, drain and limit KATs and the lint's
  export, dependency and foreign-lock audits). Round 1's were:
  - nesting, a failed `try_lock`, and handler attribution;
  - a release after a switch, charged to the acquirer;
  - exactly-once discharge, underflow, overflow, and a reused counter;
  - the lint, and the lint's own spelling test.
- **Guest `irq_window_primitive`** (1 and 4 CPUs):
  - every lock kind counts once, a failed try counts nothing and leaves IF alone, and `Once`/`Lazy` are charged
    during init;
  - a window at count 0 takes a pending IRQ0 (read from the PIC IRR), and one under a lock is a counted skip with
    the tick still pending;
  - the IF-on stretch;
  - per-thread attribution across 100 yields.
- **Control `irq_window_count_off_control`:** nothing is counted, and the window under a lock opens.
- **Sweep (round 2):** `NEO_SMP=4`, debug builds, 58 scenarios, 57 pass. `lapic_timer_tick_x2apic` fails with `mode=xAPIC`,
  the same way on main's base in the same container (its QEMU gives no x2APIC).
- **Feature on vs off, release `product` kernel:** the same 1,203 functions with identical bodies after normalizing
  addresses, branch targets and the crate hash (278,747 instructions; `tools/irq-window-logic-tests/disasm-compare.py`),
  and the same `sti` count. **Not byte-identical:** the function order follows the feature-dependent crate hash. An
  earlier claim of byte identity was wrong and is withdrawn.
- **Close-gate:** satisfied. Its steps ran natively, without Docker. It caught two host-build breaks, both fixed: a
  `sync::spin` shim for `slab-magazine-tests`, and `held.rs` split so the kernel crate still builds for the host.

## What off does not equal

The count and the migration are in every build: they are this PR's own change, and its tests cover them. Binary and
timing equality with main are not claimed (THINK §8).

## Weakened anything?

No test, budget, timeout or guard. `TicketMutex` counts only on the kernel target (`cfg(target_os = "none")`),
because a host crate mounts it; the kernel is always built for that target.

## Review

SMP core, so it needs the cross-family lens: relay 973 (Janus). Pitfall table: CP-2, CP-37, CP-56, CP-82, CP-12, CP-95
(relied on), CP-93, CP-64, CP-49 and CP-99 (N/A here), in the report.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
