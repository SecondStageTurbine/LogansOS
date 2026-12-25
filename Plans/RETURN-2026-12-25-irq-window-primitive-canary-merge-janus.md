<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1055 — PR #265 / #268 canary merge

Reviewed Seat L's `claude/irq-window-primitive` at **572cc0b86**, range
`32f31a199..572cc0b86`, including `git show --remerge-diff 203cc6bcd`.
The fetched source branch had advanced to `9c6a09179`; that later tip was
not reviewed. References below are at 572cc0b86 unless explicitly qualified.
RETURN branch starts from fetched `origin/main` at `f64dee248`.

1. **PASS — all five switch pairs present, in the correct relative order.**
   `kernel/src/sched/scheduler.rs:944` / `:945` (rotate), `:2812` / `:2813`
   (block_current_into), `:2880` / `:2881` (block_current_into_with_guard),
   `:2945` / `:2946` (block_current_with_token_and_guard), and `:3027` /
   `:3028` (try_block_current_with_token_and_guard) each call
   `stack_canary::at_switch(&prev, &s.current)` immediately before
   `held::publish(&s.current.held_spin)`. No switch site loses either call;
   the canary calls retain their unchecked-feature guard.

   The outgoing stack is still active. `stack_canary.rs:43` checks prev
   before publishing next's stack metadata (`:56`); damage goes to
   `overflowed` (`:110`), changes to the timer emergency stack (`:128`),
   and panics (`:162`). Panic output can acquire the serial lock and ends
   in a halt (`kernel/src/panic.rs:64`, `:100`). Keeping held publication
   after that potentially non-returning check leaves the outgoing counter
   selected for its diagnostic locks. Reversing the pair would charge
   next while handling prev's failure. On success, publication selects
   next for the coming switch (`kernel/src/sync/held_kernel.rs:188`);
   guards already acquired retain their original charged counter for
   release (`kernel/src/sync/held.rs:123`). This is a check of the merge's
   relative ordering, not a new audit of the existing post-publication
   scheduler bookkeeping.

   The sixth publish is first adoption (`scheduler.rs:611`), with no
   canary call. Main at merge parent `b0256d88c` likewise adopts without a
   canary (`scheduler.rs:573`); adopted stacks have no owned canary, and
   zero initial floor means no timer check (`stack_canary.rs:59`). There
   is no omitted sixth switch check.

2. **PASS — automatic timer/per-CPU merge preserves ordering and layout.**
   `kernel/src/arch/x86_64/timer.rs:349` is the handler's first executable
   statement when the canary is enabled, preceding even test instrumentation
   and the held-count entry read at `:360`.

   `kernel/src/arch/x86_64/per_cpu.rs:30` retains C layout. Its prefix is:
   kernel_rsp 0, user_rsp_save 8, slab_state 16, cpu_id 24, explicit pad 28,
   active_pmap_cr3 32, scheduler_ptr 40, tss_ptr 48, current_thread_id 56,
   held_spin 64, pending_shootdown 72, tlb_shootdown_ready 80. Alignment
   pads to the enabled canary fields: current_stack_floor 88,
   current_name_ptr 96, current_name_len 104 (`:44`, `:45`, `:46`, `:52`,
   `:54`, `:56`). Browser current_pid follows at 112 with the canary,
   or 88 without it. There are no overlapping fields; optional counters
   follow these fields and are accessed by typed Rust field operations.

   All literal GS assembly references across the kernel were enumerated:
   `per_cpu.rs:180` uses 24 for cpu_id; `timer.rs:92` and `:229` use 0 for
   kernel_rsp; `syscall.rs:923`, `:924`, `:928`, `:1022`, `:1023`, `:1027`
   use 8 for user_rsp_save and 0 for kernel_rsp. Both FPU variants agree.
   The canary's failure assembly reads its timer-stack top through the
   typed TSS accessor (`per_cpu.rs:272`), not a stale literal GS offset.

3. **PASS — d80fafad8 assembles both result lines before writing; host gate unchanged.**
   `userland/neo-shell/src/main.rs:437` and `:441` use write_line_i64 for
   exit and failure respectively. The helper at `:1294` appends the prefix,
   signed decimal (including zero and i64::MIN via unsigned_abs), and
   newline into one 96-byte buffer, then invokes write_all once (`:1322`).
   Both actual prefixes fit without truncation. Even the longer failure
   prefix plus i64::MIN and newline fits in 55 bytes.

   write_all (`:1280`) permits retries generally, but valid console writes
   of these lengths complete in one SYS_WRITE: the kernel's chunk is 256
   bytes (`kernel/src/arch/x86_64/syscall.rs:1776`), with one write_bytes
   call and full-length return (`:7451`, `:7460`, `:7466`). Serial holds
   its lock across that chunk with interrupts off
   (`kernel/src/drivers/console/serial.rs:847`, `:855`; timed variant
   `:867`, `:876`). Thus a concurrent reap line cannot split this console
   line. This guarantee concerns the console path used by the gate;
   selected stdout pipes retain their separate existing write behavior.
   The v1_console_liveness host-check block is byte-identical before
   d80fafad8, at that commit, and at the reviewed head; it still requires
   the contiguous exit marker in sequence (`tools/xtask/src/main.rs:28489`).

4. **PASS — budget ceiling and both explanations retained.**
   `tools/size-budget.toml:18` sets 1,727,029, exactly
   1,694,261 + 32,768. Its reason at `:19` identifies the merged-tree local
   measurement and preserves both the IRQ held-count growth/value argument
   from #265 and the stack-canary growth/value argument from #268, with
   earlier budget history. The 1,694,261 measurement is Seat L's recorded
   measurement; I checked the attribution and arithmetic, not a new build.

Standing pitfall check: the IRQ-window pitfall table is present at
`Plans/REPORT-2026-12-13-irq-window-primitive.md:325`; its scoped ownership,
interrupt-balance and publication claims agree with `sync/held.rs:13`,
`:27`, and the switch pairs above. PR #268's live body also retains its
pitfall table. Its scoped claims that the timer check takes no lock,
publication is local with interrupts off, and detection is after damage
agree with `stack_canary.rs:63`, `per_cpu.rs:217`, and
`stack_canary_logic.rs:12`. Existing report references to guest passes were
not treated as tests run by this relay.

Validation: fetched and read the standing dispatch and queue line; read
the named range and remerge diff; directly read the relevant sources and
both merge-parent adoption behavior. Ran in-memory Python assertions for
five ordered pairs/six publishes, timer ordering, source-derived x86-64 C
layout under all 16 combinations of the four relevant layout feature
switches, literal GS references, host-check equality, and budget arithmetic.
The layout calculation used ctypes as a source-layout cross-check, not a
compiled Rust layout test. All five scoped files are identical between
203cc6bcd and 572cc0b86. Semantic search was unavailable; used direct reads.
No build, QEMU, guest test, size-budget measurement, or close-gate run was
performed. Only this RETURN file changes.

**Clear to land** for this narrow merge check; no failures or remaining
changes identified in the four requested items.

Cleanup: removed nothing; created no throwaway checkouts, worktrees, or build output.
