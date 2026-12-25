<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1056 — never-returns property and the canary merge

Reviewed Seat Q's `claude/ot129-pq-2b-3a`, exactly
`61dfd7b51..cf53af7ac` (`cf53af7ac8152c67b6ebf83d6eeb9dafd3fd61b5`),
including RETURN sections 12.2–12.4. The fetched seat tip was that commit.
This document starts from `origin/main` at `a2097bb60`, on
`codex/ot129-2b3a-never-returns-property-chad`. Only this document is delivered.
References below are at the reviewed commit; `stack_depth.rs` means
`tools/xtask/src/stack_depth.rs`, and “Seat RETURN” means
`Plans/RETURN-2026-12-23-ot129-2b3a-stack-swap-seat-q.md`.

**Not clear for the 2b.3 PR. The exact relay-1053 F1 and F2 are CLOSED.
Two findings remain: conditional transfers outside the parser's `j*`
family invalidate the universal property, and the canary account checks
textual CLI adjacency without checking the paths into the move.** These
are synthetic checker-input findings, not observations of these bodies in
either real kernel. The greatest-fixed-point construction itself is sound
for the represented control-flow model.

1. **FAIL — the property is implemented consistently for the represented
   instructions, but not every conditional transfer is represented.**
   `Function::exits` (`stack_depth.rs:499`) walks instruction successors;
   returns and unknown jumps disqualify, conditional branches explore both
   edges, direct calls stop only for members of the candidate set, and
   other calls continue (`:536`). HLT continues; INT3 continues when reached;
   UD2 is treated as a fatal kernel trap (`:679`). `settle` checks every
   outward destination and the following symbol (`:1138`), installs
   fall-through callees (`:1173`), and `bound` makes running beyond the final
   symbol a hard failure (`:1490`). The committed fourteen-body test,
   fall-through test and cycle test all passed independently.

   However, the parser recognizes branches only with `op.starts_with('j')`
   (`:690`, also the transfer bookkeeping at `:701` and `:758`). LOOP,
   LOOPE and LOOPNE become `Step::Fall` at `:698`, dropping their taken
   edges. Finding F1 below demonstrates an incorrect whole-report bound,
   not merely an imprecise classification. The property needs a complete
   control-transfer classification for accepted input, with unmodelled
   transfers refused rather than silently treated as ordinary instructions.

2. **PASS — greatest consistent set and its mathematical argument, with
   the decoder premise in item 1 still OPEN.** `stack_depth.rs:1122` and
   Seat RETURN `:857` give the argument. `:1137` starts with all functions;
   `:1144` removes every disqualified member until no deletion remains.
   Enlarging the candidate set can only stop more call continuations and
   satisfy more outgoing obligations. Thus the rule is monotone; descending
   iteration on this finite set computes its greatest fixed point.

   The first-return argument holds under the represented ordinary
   call/return semantics: before the first return by a member, no call to
   a member could have completed. Calls to non-members are allowed to
   return by the analysis, so they cannot hide that first return. A tail
   jump or fall-through into another member also preserves the obligation;
   the eventual returning member would be removed, then its predecessors.
   No counterexample to that argument was found. Unconditional recursion
   can therefore qualify without assuming a base case. This is a
   non-return proof, not a finite stack-depth proof; `bound` still refuses
   an ordinary recursive non-panic function (`:1524`).

   In addition to the committed panic cycle, a temporary control checked
   `a: nop` falling into `b: jmp a`, with `c: call a; ret`: all three are
   members. Changing B's jump to either RET or an unknown indirect jump
   removes all three. F1 is a counterexample to applying the argument to
   the actual decoded instructions without its missing-edge premise; it
   does not call for replacing the greatest set with the least set.

3. **PASS — no remaining name-seeded never-returns claim.** The only
   assignment to `Function::never_returns` is membership in the computed
   set (`stack_depth.rs:1168`); neither initialization nor iteration reads
   a name. The old `diverges` predicate is removed; its expression remains
   only in the explanatory `--why` comparison (`:1241`). `PANIC_PATHS`
   still classifies names at `:1273`, but stopping on such a classification
   also requires `ends_here`. An independent control used
   `caller: call core::panicking::precondition_check; ret`, with the named
   callee itself returning: neither function qualified, `stops_at_a_panic`
   was empty, and frames 8 and 256 produced a 272-byte bound.

4. **PASS — every listed consumer uses the property; item 1 limits its
   soundness.** `ends_here` is `never_returns` plus no outward jump and no
   reachable fall-through (`stack_depth.rs:490`). The section-12.4 table
   matches the code:

   | Consumer | Enforcing location and check |
   | --- | --- |
   | Inferred panic wrapper | `:1276`: `ends_here`, nonempty callees, all panic paths |
   | `stops_at_a_panic` | `:1295`: stopping requires `ends_here` |
   | Halt loop and last-call wrapper | `:1331`, `:1344`: both bodies require `ends_here` and direct calls only; loop restrictions remain at `:563` |
   | Named canary account | `:1318`: requires `ends_here` in addition to its shape |
   | `bound`, opening | `:1521`: accepted halt followed; other `ends_here` bodies either panic stops or refusals; otherwise follows callees |
   | `bound`, summing | `:1569`: same split; accepted halts retain their callees' depth |
   | Arrives-and-halts handler | `:1965`: a matching handler without `never_returns` adds a hard failure |

   Fall-through edges enter `callees` at `:1175`, so the reverse caller map
   in `above` (`:1625`) includes them too. Its established stack-base stop
   is unchanged (`:1643`); it adds no non-return exemption. The syntactic
   outward-jump flag can conservatively prevent `ends_here` even for an
   unreachable jump; it cannot create an unsound member.

5. **PASS / CLOSED — relay-1053 F1 and F2 exactly as supplied.** The
   committed F1 (`stack_depth.rs:2653`) retains the branch beyond the last
   halting call and the returning next symbol. It asserts that PARK is a
   halt, STOP is not, STOP is not `never_returns`, its fall-through edge
   exists, and the whole report has the installed-handler hard failure.
   The committed F2 (`:2703`) retains the bypassed panic and 256-byte
   successor, asserts the wrapper is not a panic path, and obtains
   **280 B** for the entry, also in the whole report. Its always-panic
   control still qualifies. Both tests passed. The extra eight bytes for
   a fall-through edge are conservative call-edge accounting (`:1573`).

6. **FAIL on shape tightness; PASS on the disclosed residual's limited
   acceptance.** `LEAVES_ITS_STACK` is a whole-name list containing only
   `kernel::sched::stack_canary::overflowed` (`stack_depth.rs:90`). The
   predicate (`:1316`) requires `ends_here`, direct calls only, one dynamic
   RSP instruction, the same instruction in `leaves_after_cli`, and a last
   non-padding direct call. The existing nine refusals (`:2613`, `:2640`)
   passed: two wrong names, missing CLI, intervening instruction, returning
   ending, second move, indirect final call, code after it, and a branch
   past it. Last instruction retains the declared NOP/INT3/UD2 padding
   convention (`:718`). This is explicitly a loosening of the dynamic-RSP
   refusal for one named function, not a name-based non-return proof.

   The CLI evidence, however, comes from the previous textual instruction
   (`:722`), not the predecessor on each execution path. Finding F2 below
   passes the account while jumping over CLI into MOV. The current kernel
   source has the intended straight-line CLI/MOV/CALL/UD2 sequence
   (`kernel/src/sched/stack_canary.rs:128`); this finding concerns what the
   checker would accept as a changed body. Require that every path reaching
   the accepted move executes its interrupt-disable instruction first.
   Do not require every path to move: the actual function explicitly has
   a no-timer-stack fallback to `report` (`:119`).

   The disclosed 16-byte product frame, roughly 120 bytes and a helper in
   dev (Seat RETURN `:814`), is acceptable only as part of the already
   unbounded, recorded timer arrival, not as a finite bound on its prefix.
   The timer remains listed at `stack_depth.rs:1811`; an unbounded arrival
   removes the total reserve, and strict mode still rejects it
   (`tools/xtask/src/main.rs:10337`). This does not establish that those
   bytes fit on a damaged stack. The canary remains detection after damage
   (`kernel/src/sched/stack_canary_logic.rs:12`). I did not independently
   measure those frame sizes. The merge's measurement fix correctly starts
   the marker fill above the canary, respecting its kill-switch
   (`kernel/src/signed_install.rs:251`).

7. **PASS — 32,704 B usable thread capacity.** `stack_depth.rs:71` includes
   the kernel's canary logic, and `:82` subtracts its `BYTES` from 32 KiB.
   `kernel/src/sched/stack_canary_logic.rs:20`, `:24` give four 16-byte words;
   `kernel/src/sched/thread.rs:58` supplies the matching ordinary 32-KiB
   allocation. The allocation size is still copied/taken on trust, as the
   checker documents; only the canary deduction is directly imported.
   Bounded arrivals (`stack_depth.rs:2049`) and hashing totals (`:2343`)
   both use the reduced capacity. The larger test-only stack and disabled
   canary configuration are disclosed exceptions, not product capacities.

8. **PASS — the changed behavioral tests retain their protections.** The
   three cases described in section 12.4 have justified new outcomes:
   unconditional recursion is refused as never-returning, with a branched
   recursive case retaining the recursion refusal (`stack_depth.rs:2494`,
   `:3315`); the isolated 1048 body is correctly followed into its returning
   successor and bounded (`:2956`); that same body installed as STOP now
   causes a hard failure (`:2998`), stronger than an unrecorded gap.
   The source also removes an obsolete non-return diagnostic assertion
   from the indirect-halt-call test (`:3037`), while retaining its indirect
   transfer refusal and its separate indirect-inside-loop control. SMALL's
   branch (`:2429`) makes the fixture's intended returning path real.
   Capacity expectation changes from 32,768 to 32,704 tighten the checks.
   None of these changes weakens the protected refusal. There are more
   edited test functions than a literal count of three; the RETURN's
   three behavioral explanations cover the substantive outcome changes.

9. **PASS as source corroboration and accurately attributed seat evidence;
   real-image execution not independently repeated.** Seat RETURN `:898`
   reports identical before/after reports on the same merged builds:
   dev 13,987 functions / 110 never-returning; product 2,217 / 103; four
   reclassifications each, none newly refused; exit 0 and strict 2 for both;
   product STOP 495 B. Section 12.3 reports four recorded gaps in dev and
   six in product (`:819`). The four reclassified symbols are
   `syscall_entry`, `syscall_exit_swapgs`, `neo_user_copy`, and
   `neo_user_load_u32`. Their fall-through into subsequent global labels
   is visible in `kernel/src/arch/x86_64/syscall.rs:1002`, `:1105`, and
   `kernel/src/arch/x86_64/user_copy.rs:30`, `:44`. The command still checks
   hard failures before gap exit 2 (`tools/xtask/src/main.rs:10341`).
   Line-for-line report equality and the numerical census remain Seat Q's
   measurements, not mine. Equality concerns the property commit applied
   to the merged builds, not the entire review range before the canary
   capacity change. `--why` is explicitly diagnostic and exits before the
   check (`:10297`); it is not validation.

## F1 — OPEN: conditional LOOP-family edges disappear

Responsible code: `stack_depth.rs:690`, `:698`, `:701`, `:758`.
Concrete addition to `whole()`, with closure 0's RET replaced by
`13000: callq 0x18000 <wrapper>` and `13005: retq`:

```text
0000000000018000 <wrapper>:
   18000: loop 0x18007 <wrapper+0x7>
   18002: callq 0x19000 <core::panicking::panic_fmt>
   18007: nop

0000000000018008 <fallthrough_return>:
   18008: subq $0x100, %rsp
   1800f: addq $0x100, %rsp
   18016: retq

0000000000019000 <core::panicking::panic_fmt>:
   19000: ud2
```

Extend `whole_sizes()` with `(0x18000,0)`, `(0x18008,256)`, `(0x19000,0)`;
keep closure 0's frame 8 and use no data pointers. With RCX=2, LOOP takes
the edge to NOP, then the next symbol's 256-byte frame and RET. Independently
observed: the wrapper is classified `never_returns` and a panic path;
the entry is also inferred as a panic wrapper and its bound is **8 B**;
the whole report has **zero failures and zero unbounded arrivals**. Normal
and strict CLI routing would both return 0. Neither CLI was run for this
synthetic report.

The same result occurs for LOOPE with RCX=2/ZF=1 and LOOPNE with
RCX=2/ZF=0. Assembler plus the checker's pinned LLVM disassembler confirmed
these exact mnemonic spellings. Replacing only the mnemonic with a
recognized conditional branch (`jne`) makes the analysis retain the edge,
reject the non-return claim, and return **280 B**. The actual returning
path needs 272 B; 280 includes the conservative eight-byte fall-through
charge. Restore control-flow coverage, including edge bookkeeping, rather
than adding an exception to the panic or halt consumers.

## F2 — OPEN: the canary move can be entered without executing CLI

Responsible code: `stack_depth.rs:722`, `:1316`, `:1433`.
Concrete input (frames 8, 0, 8 respectively):

```text
0000000000001000 <caller>:
    1000: callq 0x2000 <kernel::sched::stack_canary::overflowed>
    1005: retq

0000000000002000 <kernel::sched::stack_canary::overflowed>:
    2000: je 0x2003 <kernel::sched::stack_canary::overflowed+0x3>
    2002: cli
    2003: movq %rax, %rsp
    2006: callq 0x3000 <core::panicking::panic_fmt>
    200b: ud2

0000000000003000 <core::panicking::panic_fmt>:
    3000: ud2
```

With IF=1/ZF=1 and RAX naming the replacement stack top, JE enters MOV
without executing CLI. Nevertheless, independently observed:
`leaves_its_stack_for_good` is true, `stack_pointer_problems(0x2000)` is
empty, and `bound(0x2000)` succeeds. The non-return proof is correct here;
it does not prove the independent interrupt-disable obligation. Textual
adjacency must be supplemented by control-flow validation of paths into
the move. The ninth existing refusal only skips the final call, so it
does not cover this case.

## Prior art, validation and delivery

The host checker's required pitfall discussion exists in Seat RETURN
sections 7 and 9.9 (`:195`, `:419`), including CP-74 and the explicit
warning that dropping unparsed instructions converts unknown into pass
(`:425`). F1 is precisely that unresolved pitfall. The merged canary's
pitfall table is retained in
`Plans/RETURN-2026-12-25-kthread-stack-canary-janus.md:211`, with its follow-up
at `Plans/RETURN-2026-12-25-kthread-stack-canary-recheck-janus.md:112`.
Its relevant detection-only and no-interrupt-side-lock claims agree with
the current canary source. No new third-party implementation is introduced
by this checker correction. This is not a fresh review of the unrelated
driver/SMP changes that main brought into the range.

Ran the exact checker's standalone suite with
`rustc --edition=2024 --test tools/xtask/src/stack_depth.rs`: **52 passed**.
Added four temporary reviewer tests in the detached review worktree:
LOOP-family whole-report cases, CLI-entry bypass, returning panic-name
control, and mixed fall-through/jump/call cycles with returning and unknown
exits. Combined suite: **56 passed**; the two negative probes deliberately
assert the erroneous acceptance. After adding the recognized-branch
positive control, all four reviewer tests passed again. Also assembled
and disassembled three small LOOP-family bodies; did not execute them.
No production source modification is delivered.

RAG was unavailable; direct file reads used. No Cargo build/test, kernel
build, dev/product ELF report run, QEMU, hardware test, clippy, workspace
format suite, close-gate or disk reclaim was performed. The documented
kernel/scenario measurements are Seat Q's evidence. Existing unrelated
untracked content was left alone.

**What remains for the 2b.3 PR:** close F1's missing conditional-transfer
edges and F2's unchecked paths into the stack move. Keep the greatest
fixed point and the now-passing original relay-1053 regressions. **Not
clear for the 2b.3 PR.**

Cleanup: removed the relay's temporary tests, two standalone test binaries, assembly source/object and `.relay1056` detached worktree; pruned worktree metadata. No Cargo output or build output outside the worker folder was created.
