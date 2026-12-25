<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1060 — mnemonic tables and accepted control-flow shapes

Reviewed Seat Q's `claude/ot129-pq-2b-3a`, exactly
`cf53af7ac..6423ca4e0` (tip `6423ca4e041bc2ef83f920eae1d9075a3363980e`),
limited to `tools/xtask/src/stack_depth.rs` and Seat RETURN section 12.5.
The fetched seat tip matched. This RETURN starts from `origin/main` at
`a07040fe0`, on `codex/ot129-2b3a-mnemonic-table-chad`; only this file is delivered.
Below, `stack_depth.rs` means that source file at the reviewed tip; Seat
RETURN means `Plans/RETURN-2026-12-23-ot129-2b3a-stack-swap-seat-q.md`.

**Not clear for the 2b.3 PR.** Relay 1056's exact LOOP and direct-branch
canary inputs are closed. The default refusal is a substantive mechanism
fix. Two accepted-shape obligations remain open: the far-return setup is
still textual, and the canary's address-taken check omits ELF data pointers.
The transfer census and non-instruction-line claims also need correction.
These are synthetic checker-input findings, not observed real-kernel paths.

## Checklist

1. **CLOSED — an unclassified instruction does not become plain.**
   `stack_depth.rs:1115` looks in the three sorted tables; the last lookup
   returns `None`, not `Plain`. Prefix stripping at `:1228` repeats the
   same lookup on the underlying mnemonic. `:1272` makes an unknown
   mnemonic unread and wild. Unread functions cannot qualify as
   never-returning (`:509`), cannot obtain a bound (`:2142`), and cause a
   whole-check failure independently of reachability (`:2545`). I found
   no parsed-instruction path that turns an unknown mnemonic into plain.
   The existing unknown/refused and prefixed-unknown tests passed, as did
   additional missing-transfer controls below. Stack-effect and padding
   code still uses some name-prefix tests (`:1312`, `:1375`, `:1410`);
   these do not undo unread status or select an unknown instruction's
   control-flow class. Thus the RETURN's literal “no instruction is read
   by the shape of its name” should be understood as the control-flow
   classification claim.

2. **OPEN for the complete-transfer-list claim; CLOSED for the original
   LOOP failure and conservative refusal policy.** The table starts at
   `stack_depth.rs:667`. Its 57 entries omit at least **`vmrun`, `retw`,
   `lretw`, `lcallw`, `ljmpw`, and `enclu`**. I assembled/disassembled the
   following with the pinned tool; these are its actual spellings:

   | Concrete assembler input | Pinned disassembler output |
   | --- | --- |
   | `vmrun %rax` | `vmrun` |
   | `vmrun %eax` | `addr32 vmrun` |
   | `.byte 0x66,0xc3` | `retw` |
   | `.byte 0x66,0xcb` | `lretw` |
   | `.byte 0x66,0xff,0x18` | `lcallw *(%rax)` |
   | `.byte 0x66,0xff,0x28` | `ljmpw *(%rax)` |
   | `.byte 0x0f,0x01,0xd7` | `enclu` |

   VMRUN enters a guest; ENCLU has control-transferring leaves, including
   EEXIT. See the [AMD instruction manual, VMRUN](https://www.amd.com/content/dam/amd/en/documents/processor-tech-docs/programmer-references/24594.pdf)
   and [Intel SGX reference, EEXIT](https://www.intel.com/content/dam/develop/external/us/en/documents/329298-002-629101.pdf).
   This is a failure of the stated complete census, **not silent
   acceptance**: all six currently have `kind == None`, and each failed
   the whole check in an otherwise valid `whole()` fixture even when
   disconnected from the bounded roots. `:5125` only checks a hand-written
   list against the table; it cannot establish completeness of the
   original assembled inventory. Correct the census and its claims, or
   explicitly claim an accepted subset with mandatory default refusal.

   LOOP/LOOPE/LOOPNE/JRCXZ/JECXZ correctly become `Step::Branch` at `:1245`;
   both successors and jump bookkeeping are retained. The six variants
   at `:4952` passed with the required 280-byte report result. Refusing INT,
   far calls/jumps, SYSCALL/SYSENTER/SYSEXIT, XBEGIN/XABORT, VM transitions,
   RSM, UIRET, ERETS/ERETU and UD1 is conservative and appropriate until
   their destinations, continuations and stack effects are accounted for.
   It need not assert that each always leaves or never returns; refusal
   covers both possibilities. UD1 refusal is safe even though the kernel
   may handle its invalid-opcode fault like UD2. Near/interrupt/system
   returns disqualify non-return inference; INT3 continues when reached,
   HLT continues, and UD2 retains the existing fatal-kernel-trap premise.
   The modelled far-return exception is wrong in the cases in item 3.

3. **OPEN — the far-return exception does not prove its execution shape,
   and also accepts `lretl`.** `stack_depth.rs:1281` records the immediately
   preceding textual LEA/PUSH pair; `:1255` accepts the far return; `:1491`
   only compares its claimed target with the following instruction.
   Unlike the canary check immediately below, it never checks incoming
   edges to PUSH or LRET. Concrete input:

   ```text
   0000000000001000 <f>:
       1000: pushq $0x8
       1002: jne 0x100b <f+0xb>
       1004: leaq 0x3(%rip), %rax # 0x100e <f+0xe>
       100b: pushq %rax
       100c: lretq
       100e: callq 0x2000 <core::panicking::panic_fmt>
       1013: ud2
   0000000000002000 <core::panicking::panic_fmt>:
       2000: ud2
   ```

   With the conditional edge taken, PUSH uses the incoming RAX, not the
   LEA result. Given a valid current-code selector 8, the far return can
   go to that different address. Independently observed with frames 16
   and 0: unread is empty, F is `never_returns`, F is inferred as a panic
   path, and its bound succeeds. I also assembled the body and confirmed
   the instruction addresses and branch/LEA targets with pinned objdump
   (the assembled panic symbol was placed immediately after the body).
   No machine-code body was executed.

   Separately, both `lretl` and `lretq` map to the same exception (`:703`).
   This accepted input is not the requested 64-bit CS-reload shape:

   ```text
   0000000800001000 <f>:
       800001000: leaq 0x2(%rip), %rax # 0x800001009 <f+0x9>
       800001007: pushq %rax
       800001008: lretl
       800001009: callq 0x800002000 <core::panicking::panic_fmt>
       80000100e: ud2
   0000000800002000 <core::panicking::panic_fmt>:
       800002000: ud2
   ```

   The checker again reports no unread instruction and infers a panic
   path. A 32-bit far return consumes a 32-bit offset and selector slots,
   not the pushed 64-bit RIP as a whole: here those words are offset
   `0x1009` and selector `8`, not the claimed next RIP `0x800001009`.
   [Intel's RET specification](https://cdrdv2-public.intel.com/671110/325383-sdm-vol-2abcd.pdf)
   distinguishes the default 32-bit far-return size from the 64-bit form.
   The repair needs an operand-width restriction and a proof that every
   incoming execution establishes the accepted target/CS state, or a
   refusal. Adding only another textual-neighbour test does not establish
   that property. The five committed negative shape cases all passed;
   none covers entry into the middle of the setup or this width mismatch.

4. **CLOSED for same-line prefixes and partial-RSP writes; OPEN for the
   literal non-instruction refusal contract.** Prefix peeling at
   `stack_depth.rs:1228` exposes the actual instruction; the committed
   return, jump, LOOP, string-op and unknown-op controls passed. `:1412`
   treats a named ESP/SP/SPL operand as dynamic RSP, conservatively even
   on reads; the four write controls at `:5324` passed.

   Non-instruction lines generally enter `unread` at `:1205`, and the
   known second comment records its referenced address at `:1193`.
   However, **every** line beginning `# ` is discarded at `:1198`, even
   when its payload does not parse. Concrete input:

   ```text
   0000000000001000 <f>:
       1000: nop
   # garbage
       1001: retq
   ```

   With frame 0, unread is empty and the bound succeeds. The variant
   `# 0x2003 this is not the documented symbol comment` is also accepted.
   These are parser-contract controls, not claims that the pinned tool
   currently emits either string. They contradict Seat RETURN `:965`'s
   promise that only the known shape is read and anything else refuses.
   Validate that comment grammar, or explicitly document arbitrary
   comment lines as accepted non-code. The original non-instruction tests
   pass but contain no malformed `# ` case.

5. **CLOSED for the exact relay-1056 input and its committed variants;
   OPEN for the complete address-taken obligation.** `stack_depth.rs:1485`
   collects direct jump and call destinations across functions; `:1509`
   rejects local unread/wild/table paths; `:1517` verifies the preceding
   instruction is CLI; `:1525` excludes direct landings and `:1526` excludes
   constants found in instruction operands/comments. The original JE case,
   LOOP/JRCXZ/JMP, foreign direct jump/call, address literal, jump table,
   and straight-line acceptance control all passed (`:5005`).

   **ELF data pointers never enter this validation.** `check` obtains its
   graph by `parse_disassembly(disassembly)` (`:2527`) while keeping
   `pointers_in_data` separate. Those pointers are used elsewhere in the
   report (`:2592`, `:2778`, `:2975`), but never revoke this exemption.
   Concrete additional input to `whole()`:

   ```text
   0000000000020000 <kernel::sched::stack_canary::overflowed>:
       20000: nop
       20001: cli
       20002: movq %rax, %rsp
       20005: callq 0x21000 <core::panicking::panic_fmt>
       2000a: ud2
   0000000000021000 <core::panicking::panic_fmt>:
       21000: ud2
   0000000000022000 <elsewhere>:
       22000: jmpq *0x2dffa(%rip) # 0x50000 <slot>
   ```

   Replace closure 0's `13000: retq` with a direct call to `0x20000` and
   `13005: retq`. Add frame sizes 0 for the three new functions. Supply
   `pointers_in_data = {0x50000: 0x20002}`, representing a loaded data word
   `.quad 0x20002` (or a relative relocation with that addend). Such words
   and relocations are explicitly collected by `code_pointers_in_data`
   (`:1688`, `:1698`). With interrupts enabled, entry through `elsewhere`
   lands at MOV without CLI. There is no direct landing at MOV, local
   unknown/table jump, unread instruction or code literal naming MOV.

   Independently observed: the canary exemption remains true, its
   stack-pointer-problem list is empty, its bound succeeds, and the whole
   report has **zero failures and zero unbounded arrivals** even with the
   supplied data-pointer map. This is not an assertion that ELSEWHERE is
   among the bounded roots; it demonstrates that the claimed global
   “nothing takes the move's address” condition is not enforced, even
   when the checker is handed that address. Feed the image's data-pointer
   information into the exemption validation before any bound uses it.

6. **CLOSED — the stated PLAIN subset is an acceptable fail-closed limit.**
   `stack_depth.rs:729`, `:1115`, `:1272`, `:2545` implement an allowlist;
   unseen plain instructions fail pending review. A complete ISA proof
   is not required for that default-refusal property. No control transfer
   was found in the 378-entry PLAIN list. Correct Seat RETURN `:994`:
   default refusal, not completeness of TRANSFERS, keeps an unseen
   mnemonic from being treated as plain. Accepted exceptions still need
   their own soundness obligations, as items 3 and 5 demonstrate.

7. **CLOSED as an accurately attributed seat claim; independent real-image
   validation remains unverified, not a new failure.** Seat RETURN `:987`
   reports unchanged dev/product reports plus the classification line,
   unread 0, normal exit 0, strict exit 2, with four/six recorded unbounded
   arrivals. `stack_depth.rs:2559` adds that line. The diff changes only
   this checker and its RETURN, consistent with reuse of the same images.
   I did not have the two reviewed kernel ELFs or their report pairs and
   did not rebuild them. I therefore did not independently establish
   line-for-line equality, census counts, or those exit codes. They remain
   Seat Q's measurements; passing current images does not establish the
   accepted-input obligations above.

## Validation and delivery

Ran the exact checker's standalone suite with
`rustc --edition=2024 --test tools/xtask/src/stack_depth.rs`: **61 passed**.
Five temporary reviewer tests covered the six missing spellings' global
refusal, far-return setup entry, wrong-width far return, malformed comment
lines, and the canary data-pointer case. Their assertions deliberately
record the current behavior: all five passed; combined suite **66 passed**.
Assembled/disassembled transfer encodings and the far-return setup example
with the pinned tool; no assembled code was executed. The new classification
and shape tests were read, including their positive and negative controls.

RAG was unavailable; direct reads used. No kernel build, real-kernel report,
QEMU, hardware run, Cargo test suite, clippy, workspace fmt, close-gate or disk
reclaim was run. No production source change is delivered. This is a host
checker correction, not a new driver/SMP feature or third-party import;
no new prior-art survey is required for this scoped delta. Section 12.5
states its premises and limitations, with the corrections identified above.
Existing unrelated untracked content was left untouched.

**What remains:** make the far-return exception a proved incoming-path and
operand-width property; include ELF data pointers in the canary's entry
validation; correct the transfer completeness and non-instruction comment
contracts. Preserve the table-driven default refusal and the closed
relay-1056 regressions. **Not clear for the 2b.3 PR.**

Cleanup: removed the relay's temporary tests, standalone test binaries, assembly sources/objects/ELF, scratch outputs and detached `.relay-1060/review` worktree; pruned worktree metadata. Cargo clean used the relay's isolated output directory; no build output outside the worker folder was created.
