<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1046 — kernel thread stack canary F1 re-check

**PASS. F1 is closed. PR #268 is clear to land.**

Reviewed exactly `88d94aaa3..920f67128525dc71270f7f5fa951fc6d0a04176b`
on `claude/kthread-stack-canary`; the fetched branch tip equals that head.
Read the standing dispatch, relay 1046, the relay-1043 RETURN, the complete
two-commit delta, the relevant source, and the current
[PR body](https://github.com/SecondStageTurbine/LogansOS/pull/268).
This is the requested narrow re-check, not a replacement for relay 1043's
other checks. Source line references are at `920f67128`.
Semantic search was unavailable; used direct reads and exact-symbol searches.

1. **PASS — F1 closed.** `kernel/src/sched/stack_canary.rs:47`, `:72`,
   `:98`, `:110`, `:128`, `:148`: the `Found` record is gone. The callers
   pack site/index/static-name length into one word, then pass floor, id,
   static-name pointer, and the two halves of the damaged word. `overflowed`
   accepts six scalar arguments; its asm explicitly places them in
   RDI/RSI/RDX/RCX/R8/R9, executes `cli`, loads the timer-stack top into RSP,
   and calls `report`. `report` reconstructs its locals from those values
   on the new stack, not through an old-stack pointer. Its only transported
   pointer names static string data. There is no returning epilogue or
   subsequent read of the abandoned stack. Timer-stack selection remains
   the local TSS read (`kernel/src/arch/x86_64/per_cpu.rs:267`); the zero-top
   pre-trap fallback at `stack_canary.rs:119` is unchanged in scope.

   Independently built product disassembly confirms this: `overflowed`
   at ELF address `ffffffff800dcca0` has one `push rax`, then obtains the
   TSS timer top without spilling the six arguments; its live handoff at
   `ffffffff800dccea` is `cli; mov rsp,rax; call report; ud2`.
   The timer mismatch caller at `ffffffff80173c70` loads all six argument
   registers before calling it. The inspected switch caller in
   `rotate_compute` does likewise. `report` at `ffffffff800dcd00` allocates
   0xe8 bytes on the **new** stack and stores the register values there;
   formatter references point to those new-stack locals/static data. It
   contains no old-stack-record loads. The one push plus incoming call's
   return address confirms the disclosed 16-byte final product use.

   **The PR's disclosed unoptimised 120-byte frame is acceptable as
   stated.** It is written and read back **before** leaving the stack;
   neither a diagnostic record nor a pointer to that frame survives the
   handoff. This does not promise zero writes below an exhausted stack:
   the interrupt/check already run there, and the PR explicitly describes
   detection after damage rather than prevention. The remaining last-frame
   write can add damage; recovery from arbitrary heap corruption is still
   not guaranteed. This limitation does not reopen the no-read-after-switch
   finding. The 120-byte count is Seat Q's measurement, not an independently
   rebuilt unoptimised kernel here.

2. **PASS — exhausted handoff scenario and discriminating control.**
   `kernel/src/test_harness.rs:49231`, `:49266`, `:49271`, `:49277`,
   `:49280`, `:49298`: interrupts are masked before setup; the scenario
   owns a 64 KiB block, uses its upper 32 KiB as the stack and its lower
   half as the heap stand-in, writes/publishes the floor, and pushes eight
   8-byte words from floor+64. Thus RSP is exactly the floor at `sti; hlt`,
   with all four canary words damaged. It never unwinds onto the original
   stack before the timer. Timer entry/check/failure frames can land below
   this floor without damaging unrelated allocations.

   `test_harness.rs:49385`, `:49390`, `:49398`, `:49400`, `:49407` require
   the named stack-eater panic, highest damaged word 3, timer site, and an
   actual panic-handler RSP within this CPU's 20 KiB timer stack. The host
   runner additionally requires those serial witnesses
   (`tools/xtask/src/main.rs:27318`). The scenario is registered and not
   ignored (`tools/xtask/src/main.rs:4722`), with the feature dependency
   at `kernel/Cargo.toml:827`.

   The switch removes the canary setup/publication in this scenario
   (`test_harness.rs:49280`) but leaves the identical exhausted-RSP loop.
   With the detector absent, the supervising thread's 300-tick wait ends
   with `reason=kthread_stack_overflow_not_detected`
   (`test_harness.rs:49209`, `:49221`). That is the intended missing-detector
   failure, not an allocation failure, unrelated panic or timeout. Seat Q
   reports the checked pass with word 3/on_timer_stack=true and this exact
   control failure at `920f67128`; those QEMU outcomes were read from the PR,
   not independently rerun here. The scenario establishes handoff with an
   exhausted stack and owned memory below it, not resilience after arbitrary
   neighbouring allocator/scheduler corruption.

3. **PASS — no other checks, passing-path cost or kill-switch changes.**
   The complete range is only `696f6b47f` (budget file alone) and
   `920f67128` (failure transport plus scenario wiring). The comparison
   algorithm (`kernel/src/sched/stack_canary_logic.rs:46`), five scheduler
   sites, constructors, per-CPU publication and timer call site
   (`kernel/src/arch/x86_64/timer.rs:349`) are unchanged. In
   `stack_canary.rs:43` and `:63`, the repacking/name work is solely inside
   the mismatch branch; the passing check/publication is unchanged. Existing
   scenarios still require word 1 and their original site; only the new
   scenario selects word 3 (`tools/xtask/src/main.rs:27322`).

   Both detector modules remain excluded by `kthread-stack-unchecked`
   (`kernel/src/sched/mod.rs:32`); the new scenario feature is not a product
   feature (`kernel/Cargo.toml:827`). Seat Q re-measured product generation
   at this head against main `3f191c9d7` plus the feature declaration, with
   the feature enabled on both sides and the same build id: `.text`
   **1,633,093 B, identical**, `.rodata` and `.got` identical. The reported
   `.data` difference is 83 bytes; the body explicitly says only the count
   was taken at this head. I did not repeat that binary equality comparison
   or infer full-file equality from it.

4. **PASS — budget arithmetic and disclosure.**
   `tools/size-budget.toml:19`, `:20`: **1,638,005 + 32,768 = 1,670,773 B**.
   The reason names the measured CI run, baseline, added checks/diagnostic
   and motivation. Commit `696f6b47f` changes this file only. The PR's
   “Weakened or allowed” section explicitly lists the raise from 1,633,221
   to 1,670,773 B, the measurement and the same 32 KiB allowance. Its Cost
   section separately discloses the fixed head's later local measurement
   (1,639,733 B); the ceiling is based on the cited CI measurement, not a
   claim that the two measurements are identical.

The required pitfall section remains present in the PR body. Relay 1043's
checks of CP-74 (unguarded heap stack), interrupt locking, local publication,
panic-first reporting and timer state-save coverage still apply: this range
adds no lock, remote publication or pre-panic print. The new scenario is a
more specific discriminator for the F1 handoff. No new borrowed prior art.

## Verification and delivery

Ran `cargo xtask image-kernel-build`: passed (50 warnings), using the
repository's product settings (opt-level 3, one codegen unit, UB checks off).
Inspected its ELF with `objdump -d -C -Mintel`, including timer check,
register setup, `overflowed`, `report`, and `rotate_compute`. Counted the
same 29 passing timer-check instructions from GS lookup to the preexisting
tick increment: six lookup/address instructions, three floor/zero handling,
and four five-instruction comparisons; no added call, lock or store in
that passing region. Local `.text` measured 1,639,605 B, within the raised
ceiling; this is my build's result, distinct from Seat Q's measurements.
Ran `cargo test -p kthread-stack-logic-tests`: seven passed, none failed or
ignored. `git diff --check 88d94aaa3..920f67128` passed. Did not run QEMU
(the executable was unavailable), rebuild the unoptimised scenario kernel,
repeat the kill-switch section comparison, or run the full gate/regression
suite. QEMU/control outcomes and the equality/120-byte measurements above
are explicitly Seat Q's evidence.

Delivery branch `codex/kthread-stack-canary-recheck-janus` starts at fetched
`origin/main` (`f9cab1982`). Only this RETURN is committed; the reviewed
implementation branch is unchanged. No close-gate run or disk reclaim.

Cleanup: removed `.relay-1046-review` and its product/host-test build output after `cargo clean`; pruned worktrees; no build output was created outside the worker folder.
