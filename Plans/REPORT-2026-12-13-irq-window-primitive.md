<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# IRQ-window primitive: what it adds, how it is proven, and its pitfall table

Seat L, branch `claude/irq-window-primitive` (rebased on main `7f40551b9`, which includes #115). The design is
`docs/THINK-2026-12-13-long-if0-syscalls.md` r3 (branch `claude/if0-syscall-think`), cleared by relay 952. This
build adds **the primitive only**. No syscall calls `irq_window` or `with_irqs_on` yet.

## Round 6: relay 1037 (Janus), two items; for the PR

Relay 1037 closed R4.1 and R4.2, found no runtime defect, and reproduced the tip's off/on result and the positive
control. Two items were open. Round 6 is the commits after "no file hashes for the off/on ELFs".

| Item | State | Where | What shows it |
|---|---|---|---|
| **R5.1** IDENTICAL ignored every non-`PT_LOAD` program header, PT_DYNAMIC included | **Fixed, and the claim reworded** | `image-compare.py`: every program header compared in full, an unknown type an error (`:120`); PT_DYNAMIC's entries and the tables they point to compared (`:148`, `:153`, `:134`); the docstring and "Feature on vs off" below state the claim and what stays outside it | Fixtures on a kernel-style PIE (headers in no `PT_LOAD`), `reloc-compare-tests.sh:213`-`:217`: PT_DYNAMIC flags differ (exit 1), PT_DYNAMIC size 0 (exit 2), an unknown program-header type (exit 2), an unknown dynamic tag (exit 2), a relocation's addend differs (exit 1). On the round-5 tool the first three exit 0. On the real kernel, relay 1037's `p_filesz` = 0 control now exits 2 |
| **R5.2** the caller inventory missed the test-only fault-exit entry | **Fixed** | The row below | `fault_exit_current_for_test` (`kernel/src/sched/process.rs`) is listed |

Fixtures: 29, all pass.

## Round 5: relay 1033 (Janus), request changes on the comparator only

Relay 1033 closed R3.1, passed the two counted USB locks, kept every runtime pass, and reproduced this tip's off and
on `.text` byte-identical without the script. It left R4.1 and R4.2 open in `reloc-compare.py`, plus two wording
points. Round 5 is the commits after "IRQ-window: the section-guard pitfall is CP-127". Line numbers are at this tip.

**The choice: the off-mode claim now rests on the loaded image, not on the per-symbol script.** The per-symbol
script has needed a new rule in each of three rounds, and each rule was a model of how the compiler refers to
data, so a fourth gap was plausible. The question the claim asks is simpler than the one the script answers: is
the kernel the loader puts in memory the same? `image-compare.py` answers that, with no model of the compiler. In
round 5 it compared the entry point, every `PT_LOAD` segment's address, sizes, flags, alignment and bytes, and every
allocated section; round 6 adds every program header and the dynamic tables (see Round 6).
That is what the reviewer reproduced by hand. `reloc-compare.py` stays, as a diagnostic for *which* symbols changed
when two images differ. Both R4 items are fixed in it anyway, and it no longer supports any equality claim.

| Item | State | Where | What shows it |
|---|---|---|---|
| Off-mode evidence | **Rests on `image-compare.py`** | `tools/irq-window-logic-tests/image-compare.py`: `take` (`:37`) bounds every read against the file; `parse` (`:43`); `load` (`:82`) turns any exception into exit 2 | This tip, release `product`, off vs on: **IDENTICAL**, 3 `PT_LOAD` segments, 1,413,648 loaded file bytes, 15 allocated sections (the two ELF files differ). Positive control on a real kernel: `UNKNOWN_GS` 2 → 4 gives DIFFERENT, `PT_LOAD 0` and `.text` |
| **R4.1** a trailing immediate resolves the target into the wrong object | **Fixed in the diagnostic** | `reloc-compare.py:214`: no guess at the instruction's length. The reached address is S + A + k with k from 0 to 8, fixed by the instruction's own compared bytes. If every byte of [S + A, S + A + 8] lies in sized symbols, each is named with its offset; otherwise the section, the offset and a hash of the whole section (`:164`) | Fixture `relay 1033 R4.1` (`reloc-compare-tests.sh:133`), the reviewer's pair: exit 1 (exit 0 on the round-4 script). `image-compare.py` also exits 1 on it |
| **R4.2** `e_shoff` = 0xffffffffffffffff exits 1 | **Fixed in both tools** | `reloc-compare.py:93` checks the section table against the file length; `load` (`:250`) sends every exception to exit 2. `image-compare.py:37` | Fixtures `relay 1033 R4.2` (`:139`, exit 2; exit 1 on the round-4 script), and for image-compare `e_shoff` and `e_phoff` out of range |
| Diagnostic noise | Reported apart | `reloc-compare.py:270` (`via_section`): a record that differs only through a whole-section reference is listed separately | On the real-kernel mutation: **5 records differ in their own bytes** (`page_fault`, `double_fault`, `machine_check`, `fatal_kernel_trap`, `nmi`, the five that inline the mark); 971 only through the changed `.text` |
| Durability wording | **Corrected** | CP-127 "The rule"; this report | The contract is stage-or-counted-drop, not lossless: a staged line waits for `flush_pending`, and a full buffer or busy lock drops it and counts it |
| `enter_stage_only`/`leave_stage_only` callers | **Corrected** | `kernel/src/log/block_sink.rs` doc comment on `enter_stage_only` (a comment; no code change) | Not "only fault-kill". The callers are the ring-3 fault kill (`process.rs`), the test-only `fault_exit_current_for_test` (`process.rs`; added in round 6, relay 1037 R5.2), exit-group, admission traces (`ai/admission.rs`), HID keyboard diagnostics (`usb/hid_keyboard.rs`) and the i8042 pump (`ps2/i8042.rs`). Each runs on a locally valid kernel GS, which is the justification; the precondition is now written on the function |

Fixtures: `reloc-compare-tests.sh`, 23 cases at round 5 (29 at round 6), all pass. Ten were image-compare's; the rest are the diagnostic's.

## Round 4: relay 1021 (Janus), request changes

Kept as the record of round 4; the Round 5 table above supersedes it where they differ (its two comparator
exit-2 claims were incomplete: relay 1033's R4.2). Relay 1021 closed F6.1, F6.2 and F3, and kept every earlier pass. It left two items open: R3.1 and the comparator's
false equalities. Round 4 is the commits after round 3's ("relay 999 round 3"): "relay 1021 R3.1", "relay 1021,
reloc-compare false equalities closed", the report and CP-127 commits, and "count main's two new boot-eth0 statics".
The branch is rebased on main `12cfdfadc`, without conflicts. Main had gained two raw `spin::Mutex` statics
(`EVIDENCE` in `usb/boot_eth0.rs`, `SEEN` in `usb/mod.rs`, both in `product` through `boot-eth0`); the lint refused
them, and they are now counted like every other kernel lock. `setup_menu_net` (the boot-eth0 bring-up) and
`usb_ethernet` pass locally on that commit. Line numbers are at this branch's tip.

**Checks at this tip:** host tests 20 pass (`irq-window-logic-tests`); comparator fixtures 10/10; local QEMU at
`NEO_SMP=4`, 60 scenarios, 59 pass. That covers the smoke list, the SMP, thread, kill, futex, TLB and timer
scenarios, the inference-stack set, `admission_park_kill_sink_held` (the CP-71 discriminator), and this build's
`irq_window_primitive`, `irq_window_count_off_control`, `irq_window_nmi_unknown_gs` and `irq_window_pf_unknown_gs`. The
one failure is `lapic_timer_tick_x2apic`, which this container's QEMU 8.2.2 can't run (CI's QEMU is 10.2.3). Controls,
each failing as it must: `admission_park_kill_sink_held` with its control feature times out (4/4), so the stage-only
section is still what keeps the kill from wedging; `irq_window_nmi_unknown_gs_control` times out; and
`irq_window_pf_unknown_gs_control` fails its guest status.

| Item | State | Where it is enforced | What shows it |
|---|---|---|---|
| **R3.1** a stage-only section loses its protection when readiness is false (live with the primitive off) | **Fixed** | `kernel/src/log/stage_route.rs:21` (`must_stage`): no section open → not staged, GS never read (`:22`); a section open and GS not readable → **staged**, GS never read (`:25`); otherwise staged only on a CPU in the section. Called from `kernel/src/log/block_sink.rs:709` | Host: `tools/irq-window-logic-tests/src/lib.rs:21` (`stage_route_tests`, three tests). `open_section_with_gs_unknown_stages_without_reading_gs` (`:33`) **fails** when `must_stage`'s body is put back to the `d5dcbe10e` expression (run: 19 passed, 1 failed) and passes on the fix. New pitfall **CP-127** |
| **Comparator:** an absolute symbol's value isn't compared | **Fixed** | `reloc-compare.py:214`: an SHN_ABS target is compared by name, value and addend | Fixture `relay 1021: absolute symbol value 1 -> 2` (`reloc-compare-tests.sh:89`): exit 1 now; exit 0 with the `d5dcbe10e` script |
| **Comparator:** referenced anonymous data compared by a 32-byte sample | **Fixed** | `reloc-compare.py:197` (`anon`): the whole gap, from the previous sized symbol (or the section start) to the next (or the section end): section, length, SHA-256 and offset. The gap is found through the target symbol's own section (`:170`) | Fixture `relay 1021: anonymous data, byte 40 1 -> 2` (`:105`): exit 1 now; exit 0 with the `d5dcbe10e` script |
| **Comparator:** an unmapped target compares equal (`unmapped`) | **Fixed** | `reloc-compare.py:182`: an address in no section is an error (exit 2) | — |
| **Comparator:** malformed input escapes the exit-2 contract | **Fixed** | `reloc-compare.py:263` (`load`): struct, index, value, key and OS errors exit 2. **Incomplete (relay 1033 R4.2):** an oversized `e_shoff` raised `OverflowError`, exit 1; fixed in round 5 | Fixtures `truncated ELF` (exit 1 with the `d5dcbe10e` script) and `not an ELF` |
| Report wording: "no checked reader reads GS" after a mark | **Corrected** | "The invariant" below | Now: a reader that observes the degraded state refuses GS; a read already started on a healthy CPU can finish on its own valid GS |
| Which kernels' text changes | **Stated** | "Feature on vs off" below | Measured on three release `product` kernels |

Two comparator changes beyond the reviewer's list, found by running it on real kernels:
- A named label past its section's end (`__kernel_image_end`, page-aligned after `.bss`) is compared by name, addend,
  section and its distance past the section's end (`reloc-compare.py:227`). Without it the new range check refused it.
- A 4-byte PC-relative target is resolved at the address it reaches, S + A + 4 (`PCREL4`, `:73`), instead of S + A
  first. S + A is 4 bytes short and can fall inside the *preceding* function, which made a call to
  `validate_name` read as "in `write_fmt`" whenever `write_fmt`'s length changed. That was a false difference, not a
  false equality, but it made the parent-to-tip comparison noisy.

## Round 3: relay 999 (Janus), request changes

Kept as the record of round 3; the Round 4 table above supersedes it where they differ. Relay 999 closed F1, F2, F4,
F5 and the three F7 fixes. It left F6, F3 and the off-mode evidence open. This table covers every finding from the
first two rounds. Its line numbers are at `d5dcbe10e`.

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
| **New:** the log sink's stage-only check (`log/block_sink.rs`, `on_stage_only_cpu`) | `per_cpu_is_ready()`, passed to `log/stage_route.rs::must_stage` (`block_sink.rs:709`). **Round 4 (R3.1):** with a stage-only section open anywhere and GS not readable, the line is **staged**, never written; round 3 wrote it, which took the blocking, flushing path inside the section (CP-127) |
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

**The invariant, narrowed to what holds:** once a CPU has marked GS unknown, every lock and checked reader that
*observes* the degraded state refuses GS. The gates are checks, not a barrier: a reader on a healthy CPU that read
READY before a remote mark can still finish its GS read, and that read is valid, because that CPU's own GS base is.
The CPU that marks does so before its own reads and never returns. One exception is deliberate: the timer's balance check reads the interrupted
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
| With no caller, the window feature adds no code | See "Feature on vs off" below: this tip's release `product` kernels with the feature off and on give the loader the same input: headers, segment bytes and dynamic relocation tables (`image-compare.py`), so the same image after load under the same loader, slide and boot inputs. That is the feature flag only; the rounds' fixes do change the off kernel (same section) |
| Counting matches main's lock behaviour | `irq_window_primitive`, step 1: each lock kind counts 1, a failed `try_lock` counts nothing, and a failed `IrqSafeMutex::try_lock` leaves IF as it was; the guard restores IF; `Once`/`Lazy` run their initializer once, charged, and are 0 after |
| Token order and per-thread attribution | KATs `a_release_after_the_switch_is_charged_to_the_acquirer_not_the_next_thread`, `the_token_discharges_exactly_once`, `a_reused_counter_starts_clean`; guest step 5: a thread on the same CPU holds a lock across 100 yields while the main thread's count stays 0, and the holder's count goes 1 → 0 |
| The window opens only where it may | Guest step 2: at count 0 with IRQ0 pending in the PIC IRR, the window takes the tick and leaves IF off. Step 3: under a lock, the window is a counted skip and the tick stays pending |
| The count is what makes the skip | `irq_window_count_off_control` (nothing counted): the window under the same lock opens and takes the tick |
| Nothing else regressed | Local QEMU sweep at `NEO_SMP=4` (CI's setting), debug builds so the balance asserts run: 57 scenarios (the smoke list, the SMP, thread, TLB, kill, futex and timer scenarios, and this build's two), 56 pass. `lapic_timer_tick_x2apic` fails with `mode=xAPIC` and fails the same way on main's base `cb95ee623` in this container (its QEMU gives no x2APIC), so it isn't this change. After the `held` split, 7 of them re-ran green (both of this build's, `kill_at_exit`, `threads_futex`, `smp_per_cpu_scheduler_smoke`, `smp_cross_cpu_migration_reap`, `inference_stack_shootdown`) |

## Feature on vs off, and which kernels' text changes (round 5, for relay 1033)

**The evidence: `tools/irq-window-logic-tests/image-compare.py`** (round 6 scope, relay 1037). Both kernels are
built the same way (`cargo rustc -Zjson-target-spec --release --features product[,syscall-irq-windows] -- -C
link-arg=--emit-relocs`; the relocation records are only for the diagnostic). It compares every input the ELF
loader reads:
- the ELF header's identification, type, machine, version, entry point, flags and program-header table location
  and shape;
- **every program header**, all fields, and each segment's file bytes. An unknown program-header type is an error
  (`:120`);
- **the PT_DYNAMIC entries**, and every table they point to with a size (RELA, REL, RELR, JMPREL, STRTAB), by
  address, size and bytes. Tables pointed to without a size (SYMTAB, HASH, GNU_HASH) must lie in loaded bytes,
  which are compared. An unknown dynamic tag (`:148`), a missing DT_NULL (`:153`), or a table outside the loaded
  bytes (`:134`) is an error;
- every allocated section, so a difference is reported by name. That includes the allocated `.dynsym`, `.dynstr`
  and `.rela.dyn`.

Any malformed, truncated, out-of-range or unknown input is an error, exit 2.

**What IDENTICAL proves:** the two files hand the loader the same headers, the same bytes for every segment, and the
same dynamic relocation tables. A deterministic loader given the same slide and the same boot inputs therefore
builds the same image after load, with relocations applied. That is what "the feature adds no code" means here.

**What it doesn't cover, assumed fixed between the two runs:** the loader (Limine, as pinned), the firmware, the
boot protocol's responses, the separately loaded modules, and the KASLR slide. **Not compared, because no loader
reads them:** the section table, and the non-allocated sections (`.symtab`, `.strtab`, debug info, the
`--emit-relocs` records).

**At this tip, off vs on: IDENTICAL.** 4 program headers (3 `PT_LOAD`, 1 `PT_DYNAMIC`), 1,413,648 loaded file bytes,
13 dynamic entries, 2 dynamic-referenced tables (RELA, STRTAB), 15 allocated sections.
The two ELF files themselves differ, in parts that aren't loaded. Positive
control: the same off build with `UNKNOWN_GS` changed from 2 to 4 gives DIFFERENT (`PT_LOAD 0` from `0xffffffff800c5fde`,
and `.text`). Relay 1037's control, the same off build with PT_DYNAMIC's `p_filesz` set to 0 (all `PT_LOAD` bytes and
sections unchanged), was IDENTICAL on the round-5 tool; it is now an error (exit 2), as Limine refuses it too.

**The diagnostic: `reloc-compare.py`.** When two images differ, it says which functions and objects changed. It
compares, per sized symbol, the size, the bytes outside relocated fields, and each relocation's offset, type and
target; its docstring gives the target rules. It reports records that differ in their own bytes first, then those
that differ only through a reference into a section that changed somewhere. On the mutation above it names exactly
the five handlers that inline the mark, then 971 records that refer into `.text`. It can over-report, and it isn't
used to claim equality.

**Fixtures** (`tools/irq-window-logic-tests/reloc-compare-tests.sh`, GNU `as`/`ld`): 29 cases, all pass.
- image-compare (10): the same ELF, and the same trailing-immediate image, exit 0. An immediate, an absolute value,
  an anonymous byte at offset 40, and the reviewer's trailing-immediate pair exit 1. A truncated file, a non-ELF, an
  out-of-range `e_shoff` and an out-of-range `e_phoff` exit 2.
- image-compare, round 6 (6), on a PIE linked as the kernel is: the same image exits 0; PT_DYNAMIC flags and a
  relocation's addend exit 1; PT_DYNAMIC size 0, an unknown program-header type and an unknown dynamic tag exit 2.
- reloc-compare (13): the ten from round 4, plus the reviewer's R4.1 pair (exit 1), its equal control (exit 0) and
  the R4.2 `e_shoff` case (exit 2). On the round-4 script, R4.1 exits 0 and R4.2 exits 1.

**Which kernels' text changes** (measured in round 4 with the diagnostic; the "off vs on" rows were also checked as
raw `.text`, byte for byte). The first row is at the round-4 tip, on main `12cfdfadc`.
The others were measured before that rebase, so that only one round's change is in each pair: the round-4 tip is
`0649d5459` there (on main `5e1e8f074`, the base relay 1021 reviewed).

| Pair | Feature | `.text` | Result |
|---|---|---|---|
| This tip (rebased): off vs on | `syscall-irq-windows` | 0x1252f0 = 1,200,880 bytes, both; raw `.text` byte-identical | **IDENTICAL** (1,208 functions, 468 objects, 5,388,151 bytes, 31,026 relocations) |
| Before the rebase: off vs on | `syscall-irq-windows` | 0x1248f0 = 1,198,320 bytes, both; raw `.text` byte-identical | **IDENTICAL** (1,206 functions, 463 objects, 5,384,931 bytes, 30,912 relocations) |
| `d5dcbe10e` off vs round-4 tip off | off in both | 1,198,320 both | **1 record differs: `log::block_sink::write_fmt`** (1,983 → 1,972 bytes), the R3.1 fix |
| `da9c786b8` off vs `d5dcbe10e` off (round 3) | off in both | **1,198,256 → 1,198,320** (0x1248b0 → 0x1248f0) | 515 records differ, explained below |

**Round 3's 515 differences, with the primitive off in both kernels:**
- `idt::page_fault`, 120 → 135 bytes: the CPL-0 unknown-GS mark (F6.2);
- `log::block_sink::write_fmt`, 1,956 → 1,983 bytes: the readiness gate, which R3.1 then repaired;
- **258** functions whose only byte change is one 32-bit constant (`0xa82fa34e` → `0x29dd5e87`). It is
  `lock_site!()`, a hash of `file!()` and `line!()` at `SwitchMutex::record_owner_acquire`, inlined into every
  `SwitchMutex` user. Round 3's edits to `switch_mutex.rs` moved that line;
- **255** records whose bytes are equal and differ only through references into anonymous `.data`/`.rodata` gaps
  whose bytes changed (panic locations and similar data). That is the conservative whole-gap rule at work.

So the primitive's feature flag changes no text. The rounds themselves change the off kernel, by the fixes above,
and the branch as a whole is not binary-equal to main: the count, the migration and the lock changes are in both
configurations. I didn't build other feature sets (debug, `kernel-observability`, `fb-progress-console`), where
the lockdep, trace and overlay gates add further changes, or main's base.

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
| CP-127, CP-71 (a section guard that fails open when it can't read its identity; logging at IF=0) | **Was exposed in round 3 (R3.1), now guarded:** `log/stage_route.rs::must_stage` stages a line whenever a stage-only section is open and GS isn't readable, so the fault-kill's no-wait, no-I/O contract holds with GS unknown or readiness never published | Host test `open_section_with_gs_unknown_stages_without_reading_gs` (fails on the round-3 expression). No guest leg: the scenarios that mark GS unknown have no block sink |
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
tools/irq-window-logic-tests/reloc-compare-tests.sh
python3 tools/irq-window-logic-tests/image-compare.py off.elf on.elf     # the off-mode evidence
python3 tools/irq-window-logic-tests/reloc-compare.py off.elf on.elf     # diagnostic: which symbols differ
cargo neo-test irq_window_primitive irq_window_count_off_control
cd kernel && cargo clippy -Zjson-target-spec --features syscall-irq-windows -- -D warnings
```
