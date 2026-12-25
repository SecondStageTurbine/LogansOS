<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1053 — halt-rule re-check

Reviewed `claude/ot129-pq-2b-3a` at exact tip `b6ed30ed2`, the single commit
`61dfd7b51..b6ed30ed2`, and Seat Q's RETURN section 12.2. This RETURN starts
from `origin/main` at `b0256d88c`. References below are at the reviewed tip;
`stack_depth.rs` means `tools/xtask/src/stack_depth.rs`.

**The relay-1048 conditional-closing-jump finding is CLOSED. Two related
fall-through cases remain OPEN, including one affecting a signature entry the
whole report bounds. Not clear for the 2b.3 PR.** These are checker-input
counterexamples, not claims that either body occurs in a real kernel.

1. **CLOSED for the loop body.** `stack_depth.rs:416` requires the closing
   backward jump to be `last_instruction`; `:418` requires membership in the
   unconditional-jump set; `:421` refuses another internal branch landing
   beyond it. The parser sets that membership only for `jmp`/`jmpq` (`:595`,
   `:711`). An outward direct jump still sets `leaves_by_jump` (`:717`), and
   `halts_for_good` requires divergence and direct calls only (`:969`).
   “Last instruction” retains the existing padding convention: NOP, INT3 and
   UD2 do not update it (`:544`). This range does not change that convention.
   The wrapper accepted for a final halting call has a separate hole, F1 below.

2. **CLOSED.** The exact `cli; hlt; xorl %eax,%eax; jne`-back body followed
   by a separate returning symbol is retained in
   `reviewer_1048_a_halt_loop_closed_by_a_conditional_branch_is_refused`
   (`stack_depth.rs:2244`). Its graph is no longer a halt; `bound` refuses it
   with `false_halt never returns and is not a known panic path` (`:2260`).
   The whole-report stop-IPI reproduction is retained at `:2291`; its asserted
   result is one unbounded arrival and `unrecorded() == [stop]` (`:2310`). Both
   tests passed independently. The CLI sends an unrecorded arrival to exit 2
   (`tools/xtask/src/main.rs:10051`, `:10063`), rather than recording this stop
   IPI or silently bounding it.

3. **CLOSED for the specified controls.** Replacing that `jne` with `jmp`
   remains accepted (`stack_depth.rs:2265`). The branch-past-closing-jump
   fixture (`:2269`) is refused. That committed fixture also has NOPs after
   the closing jump; NOPs count as padding, so the terminal-jump check still
   passes and the new destination guard is material. An additional temporary
   probe confirmed this explicitly: `je 0x1006; cli; hlt; jmp 0x1002; nop`, at
   addresses 0x1000, 0x1002, 0x1003, 0x1004 and 0x1006 respectively, has
   `last_instruction == 0x1004` but is refused. Redirecting only that `je` to
   0x1002 is accepted. Thus the new destination check works independently.

4. **CLOSED as unchanged source and Seat Q's stated results; real-image
   execution not independently repeated.** The range changes only this host
   checker and 26 added lines of Seat Q's RETURN. No kernel, feature list,
   assembly account or recorded-arrival list changes. The actual stop handler
   calls EOI then `park` (`kernel/src/arch/x86_64/cpu_stop.rs:133`, `:145`),
   and `park` loops on CLI/HLT (`:174`). Seat Q reports the existing product
   ELF remains **495 B over five frames, six unbounded arrivals all recorded,
   exit 0**, and dev remains exit 0
   (`Plans/RETURN-2026-12-23-ot129-2b3a-stack-swap-seat-q.md:791`). The
   unconditional-loop positive test and all prior controls pass here, but I
   did not rebuild or run the dev/product ELFs; those image numbers remain
   Seat Q's evidence, not a new measurement by this reviewer.

5. **CLOSED: no other rule is loosened by this one-commit range. OPEN: the
   acknowledged fall-through omission does matter to bounds.** All executable
   changes add jump-kind bookkeeping or conjoin restrictions with the old
   loop predicate. The existing frame, capacity, recursion, indirect-transfer,
   exception-identity, missing-call and recorded-gap controls remain intact
   and pass. Nevertheless, the statement in section 12.2 that fall-through
   does not matter to a bound is too broad. `diverges` (`stack_depth.rs:959`)
   still equates no return/no outward jump with never returning; both the
   final-halting-call alternative and inferred panic wrappers rely on that.
   The following independent probes establish the remaining cases.

**F1 — OPEN: an edge past the final halting call bypasses the halt.**

`stack_depth.rs:979` accepts a wrapper whose last non-padding instruction is a
call to a genuine halt loop, without checking whether another edge skips that
call. The new `:421` destination restriction is applied only to the callee's
loop, not to this wrapper. Input:

```text
0000000000019000 <kernel::arch::x86_64::cpu_stop::stop_ipi>:
   19000: testl %eax, %eax
   19002: je 0x19009 <kernel::arch::x86_64::cpu_stop::stop_ipi+0x9>
   19004: callq 0x1a000 <park>
   19009: nop

000000000001900a <fallthrough_return>:
   1900a: retq

000000000001a000 <park>:
   1a000: cli
   1a001: hlt
   1a002: jmp 0x1a000 <park>
```

With EAX zero, JE skips `park` and falls through the NOP into RET. Frames for
all three functions are zero. Yet `halts_for_good(0x19000)` is true. In the
whole-report fixture, use `installing(&[(0x18000, SHIM)])`, append a `SHIM`
at 0x18000 calling 0x19000 then IRETQ at 0x18005, and extend `whole_sizes()`
with `(0x18000,8)`, `(0x19000,0)`, `(0x1900a,0)`, `(0x1a000,0)`; supply no
pointers. Independently observed: **24 B over three frames**, zero failures,
zero unbounded arrivals. Normal and strict CLI routing would both return 0.
This is another returning stop body admitted as a permanent halt. The shape
predates this commit, but the requested fall-through assessment exposes it.
The wrapper needs an enforced terminal-call property covering paths that
bypass the call, with a regression preserving this input.

**F2 — OPEN: an inferred panic wrapper can hide fall-through depth in a
signature entry that the report bounds.**

`stack_depth.rs:924`/`:930` infers a panic path from `diverges` and the names of
all direct callees. It does not establish that every path calls one of them.
`bound` consequently stops at the wrapper (`:1151`, `:1196`), retaining its
own frame while omitting the fall-through successor. The report's signature
entry path accepts that result (`:1813`); the special panic-arrival handling
at `:1632` applies to halting asynchronous arrivals and does not protect it.
Concrete addition to the existing `whole()` fixture:

```text
0000000000018000 <wrapper>:
   18000: testl %eax, %eax
   18002: je 0x18009 <wrapper+0x9>
   18004: callq 0x19000 <core::panicking::panic_fmt>
   18009: nop

000000000001800a <fallthrough_return>:
   1800a: subq $0x100, %rsp
   18011: addq $0x100, %rsp
   18018: retq

0000000000019000 <core::panicking::panic_fmt>:
   19000: ud2
```

Replace closure 0's `13000: retq` with `13000: callq 0x18000 <wrapper>` and
`13005: retq`. Extend `whole_sizes()` with `(0x18000,0)`, `(0x1800a,256)`,
`(0x19000,0)`; leave the closure's existing frame 8 and supply no pointers.
With EAX zero, execution skips the panic call, falls into the 256-byte frame,
and returns. Independently observed: `is_panic_path(0x18000)` is true;
`bound(0x13000)` gives **16 B and two reachable functions**, omitting the
256-byte fall-through body. The whole report prints **call chain 16 B over
two frames; with the switch 40 B; with reserve 1,319 B**, with zero failures
and zero unbounded arrivals. Both CLI modes would return 0. The missed 256 B
are on a returning path, so excluding genuine panic execution does not justify
this bound. This is an existing rule's limitation, not a loosening introduced
by this range. Inferred panic wrappers need terminal-path validation or refusal
when fall-through is possible, with this case retained as a regression.

Pitfall/prior-art check: Seat Q's section 9.9 is present at
`Plans/RETURN-2026-12-23-ot129-2b3a-stack-swap-seat-q.md:419`, including CP-74
and the parser-unknown-to-pass pitfall (`:425`). This range changes host
checker code, not a driver or SMP mechanism. The two remaining cases fit the
existing requirement to refuse an unproved chain.

Validation: extracted the exact reviewed checker and its two included kernel
logic modules into `.relay1053`, preserving their relative paths. Compiled
with `rustc --edition=2024 --test`: **46 existing tests passed**. Added three
temporary probes in the extracted copy: isolated branch-past-loop guard, F1,
and F2. **49 tests passed** in the combined run; F1/F2 assert the erroneous
acceptance to demonstrate it. No reviewed source changes are committed.
RAG was unavailable; direct reads used. No Cargo build/test, kernel build,
real dev/product ELF execution, QEMU, NMI injection, clippy, workspace-format
suite, close-gate or hardware run was performed. Synthetic CLI exit outcomes
above follow the obtained reports and inspected routing, not CLI subprocess
runs. Only this RETURN is committed and pushed.

**What remains for the 2b.3 PR:** the original relay-1048 input is fixed, but
F1's final-halting-call bypass and F2's falsely inferred panic wrapper still
need closure. Not clear for the 2b.3 PR.

Cleanup: removed `.relay1053` with its extracted sources and two standalone test binaries; no throwaway checkout/worktree, Cargo output or build output outside the worker folder was created; pruned worktree metadata.
