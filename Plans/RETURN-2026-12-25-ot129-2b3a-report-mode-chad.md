<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 1044 — OT-129 2b.3 report mode (Chad)

Reviewed 2026-12-25. **NOT CLEAR for the 2b.3 PR at the stated scope.** The relay-1035
LEAVE and panic-prefix repairs pass, and the cap is now read from the kernel. The agreed
OT-134 residual is acceptable as the dispatched scope. However, report mode also accepts
malformed direct-call input, loses a successfully bounded arrival's capacity check when another
arrival is unbounded, and lets handler-name changes evade the recorded-list boundary. These
are checker-contract failures, not requests to undo the project lead's OT-134 decision.

Fetched and read the standing dispatch and queue line 1044. Reviewed exactly
`0b36ad7f0..71106d68d` on `claude/ot129-pq-2b-3a`, including merge `46a61e03d`, cap-reader
`fc7845246`, and report-mode `71106d68d`. Read the design note at exactly `ee65aa88e` on
`claude/ot129-pq-2b-think`. Implementation and Seat Q RETURN citations below are at
`71106d68d`; design-note citations are at `ee65aa88e`. Semantic search was unavailable;
used direct reads and exact-symbol searches. Only this RETURN is committed, on the named
branch starting from `origin/main`.

1. **Earlier relay-1035 items: PASS at the dispatched, conditional scope.**

   - **F3 / implicit restore CLOSED:** `tools/xtask/src/stack_depth.rs:488` recognizes both
     `leave` and `leaveq`; without a frame-pointer setup it adds a dynamic stack move.
     `:930`, `:980` and `:1497` carry that into a hard failure even for the recorded timer.
     Independently ran `reviewer_f3_a_leave_without_a_frame_pointer_fails` (`:2620`), both
     spellings. ENTER also has explicit parsing at `:495`. The earlier ADD/LEA/alignment,
     assembly-account and compiled-frame regressions still pass.
   - **h / machine-check panic prefix CLOSED as a false numeric bound:** `:817` finds the
     panic stop; `:1455` and `:1461` classify a halting arrival's otherwise bounded prefix
     as unbounded, clear the reserve and label the prefix. Independently ran the original
     392-byte handler / 65,536-byte panic-frame regression (`:2425`). It now records the
     479-byte prefix as unbounded. Report-mode acceptance of this recorded missing bound is
     the authorized scope change, not proof of the complete machine-check path.
   - **F2 stays CLOSED:** relative relocations remain in `code_pointers_in_data`; the loaded
     data/relocation, pointer-reachable hashing caller, caller-depth and cycle tests all pass.
     No F2 implementation change occurs in this range.
   - **Nesting and own-stack premises remain explicit, not newly proved:** `:1797` retains
     thread-stack size, NMI/double-fault stacks and one interrupt at a time as trust conditions.
     The STI regression still passes while asserting the warning. This does not establish
     non-nesting or IST capacity; it preserves the earlier ruling and the agreed residual.
   - **Counts/documentation:** section 10.7 of the Seat Q RETURN (`:592`) now distinguishes
     maskable arrivals from machine check: 4 unbounded arrivals dev, 6 product, with machine
     check unbounded on both. Section 11 (`:648`) records each named arrival and its reason.
     These actual-image counts are Seat Q's results, not rerun here.
   - **832-byte premise CLOSED for capped kernels:** `stack_depth.rs:57` includes the kernel's
     logic file and `:67` uses `fpu_logic::XSAVE_AREA_CAP`; `kernel/src/arch/x86_64/fpu.rs:322`
     refuses an over-cap area before publication. The report explicitly excepts the
     `xsave-area-uncapped` kill-switch (`stack_depth.rs:1792`).

2. **Exit-code contract: FAIL. Routing is correct; report classification is not.**

   `tools/xtask/src/main.rs:10025` propagates inability to check as an error; `:10031` prints
   each unbounded arrival; `:10042` prints both counts. `:10055` gives hard failures precedence,
   `:10063` through `:10075` choose 2 for unrecorded/strict gaps, and `:10077` returns success
   otherwise. Main maps success/error to 0/1 at `:9497`. Argument errors and missing ELF input
   propagate to 1. A recorded indirect timer alone gives the report for 0, or 2 with strict;
   the seat's oversized-stub test gives 1. These branches implement the stated priority.

   **F1 — a bounded arrival disappears from capacity enforcement. Concrete input:** start
   with the unit-test `installing(&[(0x18000, "other_interrupt_entry")])` fixture. Replace the
   timer handler's `16000: retq` with `16000: callq *%rax; 16002: retq`. Append:

   ```text
   0000000000018000 <other_interrupt_entry>:
      18000: callq 0x19000 <other_body>
      18005: iretq
   0000000000019000 <other_body>:
      19000: retq
   ```

   Keep `whole_sizes()` and add `(0x18000, 0)` and `(0x19000, 300000)`. Independently executed:
   the report prints `other_interrupt_entry: 300008 bytes below the interrupted stack pointer`,
   yet has **zero failures**, one recorded unbounded timer and no unrecorded arrivals. Normal
   routing therefore yields **0, where 1 is required**: that bounded arrival alone exceeds
   both the 262,080-byte borrowed capacity and the 32,768-byte thread stack.

   Cause: `stack_depth.rs:1493` sets the shared reserve to `None`; `:1482` subsequently uses
   `reserve.map`, retaining None and discarding the other bound. The only capacity additions
   at `:1648` and `:1766` use `reserve.unwrap_or(0)`. The 300,008-byte gap remains below 1 MiB,
   so the independent gap test does not reject it. A recorded missing bound must not erase
   capacity failures for chains the checker actually did bound. Strict gives 2 here, also
   losing the required hard-failure priority.

   **F2 — malformed direct-call target becomes an excused missing bound. Concrete input:**
   in `whole()`, replace `16000: retq` with
   `16000: callq 0xdead0 <missing>; 16005: retq`; keep all sizes and supply no function at
   `0xdead0`. Independently executed: no failures; one recorded timer with reason
   `a call to 0xdead0, which is not a function`; no unrecorded arrivals. Routing yields
   **0, where invalid input requires 1**. `stack_depth.rs:974` adds the missing function only
   to `problems`, not `broken`; `:1497` promotes only `broken` to hard failures. This is a
   missing direct callee in the supplied image, not an indirect call whose target is unknown.

   **F3 — renamed installed halting handler vanishes:** the concrete renamed-machine-check
   input in item 3 yields 0 even with strict, where the unknown installed handler requires 1.

3. **Recorded list excuses only absence of a bound: FAIL overall; the seat's exact stub test PASS.**

   Independently ran `a_recorded_arrival_does_not_excuse_assembly_that_breaks_its_account`
   (`stack_depth.rs:2673`). An indirect timer plus stub `subq $0x1000, %rsp` produces the
   hard failure `timer_isr_entry pushes 4096 bytes; its account allows 136`. `:991` and
   `:1497` preserve that failure. The recorded list does not excuse that account violation.

   **Additional hiding attempt, renamed handler — accepts.** Start with
   `installing(&[(0x18000, "kernel::arch::x86_64::idt::machine_check_v2")])`; append a function
   at `0x18000` with that name and only `ud2`, and add frame `(0x18000, 8)` to `whole_sizes()`.
   This models the installed halting handler renamed while keeping its halting instructions.
   The timer and everything else remain the passing fixture. Independently executed: zero
   failures, zero unbounded arrivals, and thus **0 in normal and strict routing**.

   At `stack_depth.rs:1422` the name passes the namespace-prefix test. At `:1429` it misses the
   known asynchronous suffix; `:1438` then counts it as a synchronous fault without checking
   its chain. The recorded-list check is never reached. An unknown installed handler must
   fail rather than becoming an exempt synchronous fault merely by location/name.

   **Removed-table-entry control — rejects as requested:** removing the timer builder's
   load while retaining a data pointer `(0x90100 -> 0x15000)` triggers `:1387` and the
   referenced-IRET inventory failure at `:1524`, hence 1. Also tried a timer rename to
   `new_timer_interrupt_entry`, with its old special stack-switch/save instructions removed
   and a recorded stub frame supplied: an indirect handler produces an unrecorded arrival,
   hence 2. The ordinary maskable-entry spelling does not inherit the timer exemption.

4. **Recorded identity cannot silently widen: FAIL for halting arrivals; PASS for the final lookup.**

   `stack_depth.rs:1303` uses exact slice membership, and maskable entries retain their full
   symbol at `:1453`. However, the identity supplied to that lookup is widened first:
   `:1415` accepts any symbol beginning `kernel::arch::x86_64::idt::` and ending
   `::machine_check`; `:1450` through `:1453` collapse it to the recorded string `machine_check`.

   **Concrete input:** the same installed 8-byte `ud2` handler from item 3, named instead
   `kernel::arch::x86_64::idt::new_vector::machine_check`. Independently executed: zero
   failures, one unbounded arrival keyed `machine_check`, no unrecorded arrivals. Normal
   routing yields **0** although this new full handler identity is not the recorded handler;
   it should be an unrecorded arrival (2) or an unknown installed handler (1). A suffix
   canonicalization before an exact lookup still silently broadens the exemption. Record and
   validate the complete reviewed identity before deriving any display label.

5. **Main merge changed no checker account beyond the cap: PASS for source/account scope.**

   Compared merge `46a61e03d` against its first parent `9fda06e06`: no change to
   `tools/xtask/src/stack_depth.rs`, IDT source, thread-stack source or inference-stack logic.
   The kernel changes are the XSAVE-cap enforcement, fallback policy and its tests/hooks;
   xtask changes add the cap scenario/oracle and a timing expectation. The separate
   `fc7845246` changes only the checker and its report: include the kernel cap rather than
   duplicate 832, and adjust the cap/premise wording. The assembly accounts and stack
   capacities are unchanged. Seat Q's section 10.8 (`:628`) reports unchanged real-image
   figures after rebuild; I verified the source delta, not those binary figures independently.

6. **Residual disclosure: PASS as the intended conditional scope; implementation exceptions above remain.**

   Seat Q RETURN section 11 (`:641`) identifies synchronous signature-chain, whole hashing
   caller-chain, gap and capped-state-area claims. Its table (`:648`) lists timer (scheduler,
   recursion, indirect calls, nonreturning exit, unaccounted assembly), reschedule (exit),
   AHCI (indirect lazy initialization), xHCI (indirect Once), I2C-HID (timer's set), and machine
   check (unfollowed halt), with configuration presence. `:657` states exactly **167,392 bytes**
   on the borrowed stack and **9,961 dev / 24,025 product** on a thread stack under hashing,
   without an asynchronous reserve. Arithmetic agrees with its stated synchronous totals.
   `:678` explicitly discloses the authorized loosening of the command's exit code.

   Design section 15 (`docs/THINK-2026-12-13-ot129-2b3-install-admission.md:574`) says the
   requirement is only partly met, cross-references the complete list/reasons in section 11
   (`:581`), states no total includes a reserve (`:589`), gives the borrowed margin and the
   decision/OT-134 remedy (`:591`), and replaces the former fail-on-unbounded rule with the
   report's three codes and strict close condition (`:597`). The thread margins are supplied
   by its explicit section-11 reference rather than repeated in section 15. The remaining
   trust conditions remain in the checker report (`stack_depth.rs:1797`). These documents
   describe the intended residual accurately; their exit-code promises do not cure F1–F3.

Prior-art/pitfall item: **PASS for this narrow host-checker revision.** Seat Q RETURN section
9.9 (`:419`) retains the CP-74 depth and parser-unknown-to-pass pitfall account; sections 10.7,
10.8 and 11 disclose changed expectations and the report relaxation. No new driver or SMP
implementation is introduced by the reviewed checker changes. The concrete report-mode holes
above are instances that still need enforcing in the implementation.

Validation: directly compiled the exact reviewed checker with
`rustc --edition=2024 --test tools/xtask/src/stack_depth.rs` and ran its **38 tests: all passed**.
Added five temporary host probes covering the concrete inputs and controls above; after correcting
one probe's renamed-stub setup, all five passed their assertions, and the combined **43 tests
passed, zero failed/ignored**. Acceptance assertions demonstrate bugs, not input safety. Exit
values above are derived from the independently obtained Report fields using the command's
inspected 1/2/0 routing; I did not run the full xtask CLI on synthetic ELF files. Restored the
reviewed source after probing. No Cargo/kernel build, actual-image stack-depth run, QEMU,
clippy, format/workspace suite, close-gate, CI or hardware test was run. Actual-image depths,
counts and runtime results remain attributed to Seat Q.

Cleanup: removed the throwaway `.relay-1044-review` worktree, its two standalone Rust test binaries and temporary probe script; pruned worktree metadata. No build output was created outside the worker folder and no Cargo output was created.
