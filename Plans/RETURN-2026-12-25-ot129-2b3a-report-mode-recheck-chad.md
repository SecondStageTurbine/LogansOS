<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 1048 — OT-129 2b.3 report-mode recheck

Reviewed 2026-12-25. **NOT CLEAR for the 2b.3 PR.** Relay 1044's F1–F3 are
closed on their dispatched inputs. The new halt rule has a counterexample: it
accepts a conditional backward branch as a permanent halt, although execution
can fall through into the next symbol and return after an NMI wakes `hlt`.

Fetched and read the standing dispatch and queue line 1048. Reviewed exactly
`71106d68d..61dfd7b51` on `claude/ot129-pq-2b-3a`: `2c16c8e7c`, `1d770228a`,
and `61dfd7b51`, including Seat Q RETURN sections 12 and 12.1. Implementation
citations below are at `61dfd7b51`. The RETURN branch starts at `origin/main`
(`f9cab1982`) and changes only this report. Semantic search was unavailable;
used direct reads and exact-symbol searches.

1. **F1: PASS.** `tools/xtask/src/stack_depth.rs:1504` keeps the deepest
   bounded arrival separately; `:1644` updates it even after the reserve becomes
   unbounded. `:1645` holds each bounded arrival alone to 32,768 bytes;
   `:1816` and `:1934` add the bounded maximum to the borrowed-stack and hashing
   totals when the complete reserve is unavailable. When the reserve exists,
   those same expressions use it.

   Independently ran the preserved 300,008-byte regression (`:2993`) and an
   additional routing/capacity probe using the same indirect timer and
   `other_interrupt_entry` fixture. With `other_body` frame 300,000, the report
   has hard failures for the arrival alone, both borrowed entries (300,040 of
   262,080 bytes), and hashing (301,375 of 32,768 bytes); normal and strict
   routing both give **1**. With frame 32,000, the 32,008-byte arrival alone
   fits, but hashing plus that arrival is 33,375 bytes and still fails with
   **1** in both modes. With frame 200, it has no hard failures, one recorded
   timer gap, and routing is 0 normally / 2 strict. Also ran
   `an_interrupt_handler_too_deep_for_either_stack_fails` (`:2520`), covering
   capacity enforcement with a bounded reserve.

2. **F2: PASS.** `stack_depth.rs:1102` adds a missing direct callee to both
   the unbounded reasons and `broken`; `:1666` promotes the latter to report
   failures regardless of recorded identity. Independently ran the preserved
   regression (`:3038`) and a separate routing probe: replace the fixture's
   `16000: retq` by `callq 0xdead0 <missing>; retq`, retaining all sizes and
   providing no function at that address. The recorded timer has the hard
   failure `a call to 0xdead0, which is not a function`; both modes route to 1.

3. **F3: PASS for the requested whole-name boundary.** The 19 whole names in
   `EXCEPTION_HANDLERS` (`stack_depth.rs:271`) agree with the installs at
   `kernel/src/arch/x86_64/idt.rs:272`: fifteen synchronous faults, two own-stack
   handlers and machine check / stop IPI. The stop IPI install is conditional
   at `idt.rs:303` and uses an exception shim. `stack_depth.rs:1547` compares
   complete names on the entry and its direct callees; `:1569` accepts exactly
   one table match, and `:1585` makes zero or multiple matches a hard failure.
   `:1615` preserves the whole matched handler identity. `:1421` records exact
   interrupt-entry names and the complete machine-check name; `:1436` uses
   exact membership. Stop IPI was not added to the recorded list.

   Independently ran `reviewer_1044_f3_a_handler_under_another_name_is_not_one_this_check_knows`
   (`:3058`). Both original names, `kernel::arch::x86_64::idt::machine_check_v2`
   and `kernel::arch::x86_64::idt::new_vector::machine_check`, fail with zero
   table matches and neither inherits the recorded machine check.

   Further widening attempt: install the fixture's exception shim at 0x18000;
   have it call the exact machine check at 0x19000 and exact `idt::divide_error`
   at 0x1a000, then `iretq`; both callees contain `ud2`, with recorded frames
   of 8 bytes for all three. The report refuses **2** known exception handlers
   where exactly one is required. Both modes route to 1. It does not select the
   recorded machine check or the synchronous-fault exemption from that ambiguity.

4. **Hard-failure priority: PASS.** `tools/xtask/src/main.rs:10048` collects
   hard failures separately from gaps; `:10055` returns the error for exit 1
   before the gap path at `:10063` can select exit 2. This holds across the
   kernels in a command as well as within one report. The additional F1 and F2
   probes independently exercise report fields with a recorded gap and a hard
   failure, obtaining 1 in both normal and strict routing. The bounded small
   arrival control obtains 0 / 2 as expected. These routing values use the
   command's inspected decision order, not synthetic-ELF CLI invocations.

5. **New halt rule: FAIL — a function classified as a halt can return.**

   `stack_depth.rs:564` handles conditional branches and unconditional jumps
   together; `:579` stores only source and destination, losing the distinction.
   `Function::ends_in_a_halt_loop` (`:406`) checks that the last instruction is
   such a backward edge containing `cli`, `hlt`, no calls and no stack growth.
   It never requires an unconditional edge. `:943` treats the absence of a
   return instruction or explicit outward jump as divergence, overlooking
   fallthrough to the next symbol. `:960` then admits this as a bounded halt.

   **Concrete input, independently executed against the exact checker:**

   ```text
   0000000000001000 <false_halt>:
       1000: cli
       1001: hlt
       1002: xorl %eax, %eax
       1004: jne 0x1000 <false_halt>

   0000000000001006 <fallthrough_return>:
       1006: retq
   ```

   Supply recorded frames `(0x1000, 0)` and `(0x1006, 0)`.
   `halts_for_good(0x1000)` is true and `bound(0x1000, sizes)` returns
   **depth 0, one frame, one reachable function, no refusal**. There are no
   calls, indirect transfers or stack adjustments to blame on another rule.
   The instruction addresses are contiguous x86 encodings. After an NMI wakes
   `hlt` and returns, XOR sets ZF, JNE is not taken, and execution falls through
   to `retq`, returning to the caller. An NMI using its own stack does not
   violate the check's stated non-nesting premise for the interrupted stack.
   This is not a permanent halt and must be refused by the new rule.

   **Full-report reproduction:** append the same body at 0x19000 under the
   exact name `kernel::arch::x86_64::cpu_stop::stop_ipi`, with the neighboring
   return at 0x19006. Use `installing(&[(0x18000, SHIM)])`; append `SHIM` at
   0x18000 containing `callq 0x19000 <...stop_ipi>` at 0x18000 and `iretq` at
   0x18005. Extend `whole_sizes()` with `(0x18000, 8)`, `(0x19000, 0)` and
   `(0x19006, 0)`; supply no data pointers. The report prints the installed
   shim as **16 bytes over two frames**, has zero failures and zero unbounded
   arrivals, and routes to **0 in normal and strict mode**. The rule should
   refuse the purported halt and report an unrecorded stop-IPI gap (2), rather
   than give it a bound. The standalone example also violates the requested
   guarantee independently of the installed-handler identity.

   **Requested controls PASS:** independently ran all seven refusals in
   `a_function_that_never_returns_any_other_way_is_still_refused` (`:2179`):
   no HLT, no CLI, call inside loop, push inside loop, code after loop, halting
   call not last, and two wrapper levels. Both indirect-call refusals (`:2225`)
   pass. The positive halt-depth test (`:2167`) produces 320 bytes, including
   the direct callees. `:1132` opens those callees and `:1180` sums their frames
   and return addresses. The known-panic branch at `:1135` still does not follow
   the panic path; the existing diverging-function and machine-check-prefix
   regressions pass. Those controls do not cover the conditional terminal edge.

   **Product figure:** Seat Q section 12.1 at
   `Plans/RETURN-2026-12-23-ot129-2b3a-stack-swap-seat-q.md:748` reports 495 bytes
   over five frames, correcting its earlier 415-byte omission. The summing code
   and positive test support inclusion of the callees; the actual 495-byte
   image result is Seat Q's, not independently reproduced here. Product source
   `kernel/src/arch/x86_64/cpu_stop.rs:131` calls EOI and `park`; `:170` loops on CLI/HLT. This finding
   concerns the rule's admitted inputs, not a claim that this product loop
   returns.

6. **Product/dev status and decision disclosure: PASS for the report and source
   contract; actual-image runs not repeated.** Seat Q section 12 at `:709`
   corrects the product census to 15 synchronous faults and reports the
   newly exposed stop IPI as an unrecorded seventh gap. Section 12.1 (`:748`)
   reports the final product exit 0, six unbounded arrivals all recorded,
   strict exit 2; dev remains 0 / 2 with four recorded gaps. The exact recorded
   list and the command's routing agree with those stated outcomes.
   Section 11 (`:678`) expressly discloses the authorized exit-code loosening;
   section 12.1 (`:765`) expressly discloses the authorized halt-rule loosening.
   This review does not dispute either decision; item 5 finds the implementation
   accepts a returning path as that decided permanent-halt shape.

Prior-art/pitfall requirement: the existing account is present in Seat Q section
9.9 (`:419`), including CP-74 and the parser-unknown-to-pass pitfall. This narrow
revision adds host-checker behavior, not driver or SMP implementation. The new
conditional-edge failure is another instance of the cited parser pitfall.

Validation: compiled the unmodified reviewed checker directly with
`rustc --edition=2024 --test tools/xtask/src/stack_depth.rs`: **44 tests passed**.
Added five temporary host probes for capacity/priority, missing-call priority,
multiple exception identities, standalone false halt, and full-report false halt.
After correcting a diagnostic-string expectation in the capacity probe, the
combined **49 tests passed**. The two false-halt tests assert the erroneous
acceptance to demonstrate it. No reviewed-branch changes are committed.
No Cargo/kernel build, actual product/dev ELF run, QEMU/NMI execution, clippy,
workspace-format suite, close-gate, CI or hardware run was performed. Exit codes
for synthetic inputs are derived from independently obtained reports and the
inspected CLI routing. Product counts and the 495-byte figure remain attributed
to Seat Q. Only this RETURN is committed and pushed.

Cleanup: removed the throwaway `.relay-1048-review` worktree after restoring its temporary probes, pruned worktree metadata, and removed the extracted source and two standalone test binaries; no Cargo output or build output outside the worker folder was created.
