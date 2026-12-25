<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1062 — re-check of accepted shapes

Reviewed Seat Q's `claude/ot129-pq-2b-3a`, exactly
`6423ca4e0..4ee8f88ea` (tip `4ee8f88ea562a17a051bdf9716bf61aed4dca2db`).
The fetched seat tip matched. Scope: `tools/xtask/src/stack_depth.rs` and
section 12.6 of `Plans/RETURN-2026-12-23-ot129-2b3a-stack-swap-seat-q.md`.
This RETURN starts from `origin/main` at `3a943b5c9`, on
`codex/ot129-2b3a-hold-shapes-chad`; only this file is delivered.
Below, `stack_depth.rs` denotes that source at the reviewed tip, and
Seat RETURN denotes the file above. All line references are to that tip.

**Not clear for the 2b.3 PR.** The original width and data-pointer defects
are fixed. The image table reader can stop before a selectable entry and
then hold a shape entered in its middle. Two smaller contract defects
remain: malformed hexadecimal comments are accepted, and later shape
revocation can leave an earlier shape marked held in an unread function.
These are synthetic checker-input findings, not observed kernel failures.

## Checklist

1. **CLOSED — 72 entries, explicitly not a census; default refusal holds.**
   `stack_depth.rs:689` withdraws the completeness claim; the table begins
   at `:694`. I independently asserted its length is 72. `kind` at `:1157`
   returns `None` when all three lookups miss; prefix peeling at `:1296`
   preserves this check on the underlying mnemonic. `:1345` records the
   unknown instruction as unread and wild. `:2778` fails the whole report
   for unread input, independently of bounded-root reachability.
   Seat RETURN `:1006` now gives default refusal the correct job.
   The existing unknown/refused/prefix tests passed, and an added
   disconnected `30000: future_transfer` in `whole()` failed the report
   with `a mnemonic in no table`. No complete ISA census is needed for
   this property. The comment about entries only improving refusal
   messages applies to refused entries, not the modelled call/branch cases.

2. **CLOSED for relay 1060's far-return inputs and width restriction.**
   `stack_depth.rs:735` refuses `lretl`; `:736` classifies `lretq` as the
   far-return exception. `:1323` additionally requires empty operands and
   records the LEA/PUSH/LRET instruction addresses. `:1904` requires the
   loaded destination to be the instruction immediately after the shape;
   `:1915` checks interior landings, and `:1938` revokes a failed shape
   into unread/Wild. The committed tests at `:5611` passed: landing on
   PUSH, landing on LRET, a data pointer to PUSH, the accepted straight
   sequence, and the high-address `lretl` input. This closes the original
   cases, but the universal one-way-in claim shares the table-reader
   defect in items 5–6; it is not an unconditional proof for all inputs.

3. **OPEN for the exact comment grammar; original malformed lines CLOSED.**
   `stack_depth.rs:1245` now validates standalone comment lines and requires
   a preceding instruction in the function. The committed malformed and
   well-formed controls at `:5673` passed. However, `:1252` strips one
   `0x` and passes the rest to `hex` at `:637`, which strips further `0x`
   prefixes and accepts a leading plus via `from_str_radix`. Concrete input:

   ```text
   0000000000001000 <f>:
       1000: nop
   # 0x0x2003 <g>
       1001: retq
   ```

   Independently observed with frame 0: unread is empty, `0x2003` enters
   `graph.constants`, and the bound succeeds. `# 0x+2003 <g>` does too.
   Neither is `# 0x<hex> <symbol>` as promised by Seat RETURN `:1012`.
   Require a nonempty run of hexadecimal digits after exactly one prefix.
   This is a parser-contract defect, not a claim that pinned objdump
   emits either malformed line.

4. **CLOSED — the image's data pointers now reach canary validation.**
   `stack_depth.rs:3335` obtains the image's pointer map;
   `:2755` puts every map value into `ways_in`, before `:2759` holds
   shapes and before any bounds are computed. `:1916` checks that set.
   The existing collection of loaded 8-byte words and relative
   relocations remains at `:1732` and `:1742`. The committed test at
   `:5710` passed: the move's data pointer revokes the account and the
   conditional caller fails, while a pointer to CLI preserves it.
   Independently re-ran the original unconditional-caller fixture with
   `{0x50000: 0x20002}`: the canary's exemption is now revoked and its
   stack-pointer-problem list is nonempty. Its clean whole report is
   explained separately in item 8.

5. **OPEN — common rule implemented, but it can hold an invalid shape.**
   `stack_depth.rs:1896` checks consecutive instruction records; `:1576`
   collects direct jump/call destinations across functions; `:1384` and
   `:1258` collect named code addresses; `:1915` combines these with image
   data/table landings. `:1909` rejects unread/Wild functions and rejects
   Table without an image reader. `:1927` removes a CLI exemption,
   restores a dynamic stack move for a switch, or makes a far return
   unread/Wild. Existing direct-edge, named-address, data-pointer,
   unknown-jump and switch controls passed. Two inputs defeat the stated
   final invariant:

   **A. Missing table landing, with a clean whole report:** item 6's input
   retains `cli; movq %rdx, %rsp` even though the actual table selection
   lands on MOV. Its three instructions really compute an in-function
   table target, so this does not depend on violating the printed
   jump-table-recognition assumption.

   **B. Later revocation does not revisit earlier held shapes:**

   ```text
   0000000000001000 <f>:
       1000: cli
       1001: movq %rax, %rsp
       1004: leaq 0x4(%rip), %rax # 0x100f <f+0xf>
       100b: pushq %rax
       100c: lretq
       100e: nop
       100f: retq
   ```

   `:1890` visits shapes once, in discovery order. The first shape passes
   before `:1904` rejects the far return, whose target is not the next
   instruction. `:1940` then adds Wild and `:1942` adds unread, but the
   first shape remains held. Independently observed: one accepted shape,
   one CLI exemption, and a nonempty unread list. With frame 16 its bound
   fails, so this second case is a reporting/invariant defect, not a clean
   acceptance. Finish invalidating the function before finalizing its
   accepted shapes, or revisit earlier decisions after revocation.

6. **OPEN — the table reader is not a superset under the printed premises.**
   `stack_depth.rs:1798` starts at each named address, scans forward in
   4-byte steps and stops at the first nonlocal/non-instruction target
   (`:1807`). Neither the recognizer at `:1444` nor the reader establishes
   a contiguous, zero-origin range of selectable indices. An unselected
   slot can precede a selected slot. Concrete input, also independently
   assembled, linked and disassembled with pinned objdump:

   ```text
   0000000000401000 <kernel::sched::stack_canary::overflowed>:
       401000: movl $0x2, %eax
       401005: leaq 0xff4(%rip), %rcx # 0x402000 <table>
       40100c: movslq (%rcx,%rax,4), %rax
       401010: addq %rcx, %rax
       401013: jmpq *%rax
       401015: nop
       401016: cli
       401017: movq %rdx, %rsp
       40101a: callq 0x403000 <core::panicking::panic_fmt>
       40101f: ud2
   0000000000403000 <core::panicking::panic_fmt>:
       403000: ud2
   ```

   Loaded data at `0x402000`, as three little-endian signed 32-bit words:
   `[-0xfeb, 0x7000, -0xfe9]`. The sole selected index is 2;
   `0x402000 - 0xfe9 = 0x401017`, the move after CLI. Index 1 is never
   selected. The reader records `0x401015`, stops at the unused second
   word, and misses `0x401017`. The assembled image's absolute-code-pointer
   map is empty, so that other input does not rescue validation.

   For the whole-check control, append this text to `whole()` and replace
   closure 0's `13000: retq` with:

   ```text
       13000: je 0x13007 <c+0x7>
       13002: callq 0x401000 <kernel::sched::stack_canary::overflowed>
       13007: retq
   ```

   Keep `whole_sizes()` and add frames 0 for `0x401000` and `0x403000`.
   Use `tiny_elf(0x402000, &[-0xfeb, 0x7000, -0xfe9])` and the production
   `jump_table_landings` closure in `check_image`. Independently observed:
   the CLI shape is held, **zero failures and zero unbounded arrivals**.
   Changing only the unused middle word to `-0xfeb` makes the scanner reach
   the same selected target, revokes the shape, and fails with a run-time
   stack-pointer move. Thus an irrelevant data word changes acceptance.

   Seat RETURN `:1036` and source `:1765` overstate the argument: real
   *selected* targets being local does not prove that every preceding word
   tried as a table entry is local. Establish coverage of selectable slots
   or conservatively refuse to hold shapes when coverage is unknown. The
   existing test at `:5837` explicitly verifies stopping before a later
   local entry, but does not establish that the later entry is unselectable.

7. **YES — the two printed assumptions are acceptable first-PR limits.**
   `stack_depth.rs:3295` explicitly prints heuristic table recognition,
   in-function destinations, and the lack of a one-way-in proof for that
   recognition sequence. `:3297` prints mnemonic/operand-based stack
   effects. Seat RETURN `:1064` and `:1067` distinguish them from proof.
   I accept those as stated limits; this is not approval of an unconditional
   stack-safety theorem. Item 6 stays open even granting both: the input
   actually performs the recognized table computation, its selected target
   is local, and its stack operation is recognized correctly. Contiguous
   valid slots before every selected entry is an additional, unprinted
   premise, not one of the two approved assumptions.

8. **CLOSED — agree with the seat's panic-caller explanation.**
   `stack_depth.rs:2129` recognizes the unconditional caller as a panic
   path; `:2391` stops traversal at such a nonreturning caller. The canary's
   revoked move is therefore not visited by that bound. The added test
   independently confirms the original fixture still has zero failures
   and zero unbounded arrivals, despite the now-revoked exemption and
   nonempty canary stack-pointer-problem list. Seat RETURN `:1053` is
   accurate. The committed conditional-caller test makes the caller
   returning on one path and exposes the failure, as intended. Relay 1060's
   original evidence for the missing pointer check remains valid at its
   old tip, but the clean whole report alone was not evidence that this
   bound traversed the canary.

9. **CLOSED as attribution; independent real-kernel measurements unverified.**
   `stack_depth.rs:2792` prints accepted shape counts and names. Seat
   RETURN `:1041` reports dev 4 and product 9; `:1058` reports unread 0,
   normal exits 0 and strict exits 2 for both. I did not have those two
   reviewed kernel ELFs/report pairs and did not rebuild them. These
   remain Seat Q's measurements; I do not claim to have independently
   reproduced their counts, exits or report equality. The synthetic
   acceptance defect above is not disproved by those real-image passes.

## Validation and delivery

Ran the exact tip's standalone suite with
`rustc --edition=2024 --test tools/xtask/src/stack_depth.rs`: **67 passed**.
Six temporary reviewer tests independently covered the 72-entry count and
unknown-mnemonic global refusal, malformed hex comments, the early-stop
case and changed-unused-slot control, original panic-caller behavior,
revocation order, and the assembled ELF's missed landing. These tests
assert the observed behavior, including defects: **73 passed** combined.
The assembled fixture was never executed. No production source changes
are delivered.

RAG was unavailable; direct reads used. No kernel build, real-kernel
report, QEMU, hardware run, Cargo test suite, clippy, workspace fmt,
close-gate or disk reclaim was run. This is a correction to the existing
host checker, not a new driver/concurrency/SMP feature or third-party
import; no new prior-art survey is required for this delta. Section 12.6
states the two accepted assumptions, but its stronger coverage claims
need the corrections above. Existing unrelated untracked content was
preserved.

**What remains:** sound coverage of jump-table destinations before any
shape is held; strict hexadecimal comment parsing; and final shape
invalidation independent of discovery order. Preserve the closed
far-return-width and data-pointer regressions and the printed limits.
**Not clear for the 2b.3 PR.**

Cleanup: removed the relay's temporary reviewer tests, standalone binaries, assembly source/object/ELF, linker script, disassembly and scratch outputs; removed the detached `.relay-1062/review` worktree and pruned its metadata. Cargo clean used the relay's isolated output directory; no build output outside the worker folder was created.
