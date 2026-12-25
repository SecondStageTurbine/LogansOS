<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 1035 — OT-129 2b.3 depth re-check 2 (Chad)

Reviewed 2026-12-24. **The two relay-1030 F3 inputs are closed; the broader frame-restore
requirement remains OPEN for implicit `leave`. Interrupt-table discovery is repaired, but h
remains OPEN because stopping at a panic entry does not bound the complete machine-check path.
F2 remains CLOSED with relative relocations read.** Nesting remains a printed condition, not a
proved invariant. NMI/double-fault exclusion is acceptable as an explicitly audited source premise.
No interrupt-capacity design decision or kernel change is made here.

Fetched and read the standing dispatch and queue line 1035. Reviewed exactly
`5beaa88e9..0b36ad7f0` on `claude/ot129-pq-2b-3a`, ending at the named commit: one commit,
two files, only `tools/xtask/src/stack_depth.rs` and section 10 of
`Plans/RETURN-2026-12-23-ot129-2b3a-stack-swap-seat-q.md`. Read my relay-1030 RETURN and Seat Q's
section 10. All implementation citations below are at `0b36ad7f0`; kernel citations are
read-only context at that revision, outside the change range. Semantic search was unavailable;
used direct reads and exact-symbol searches.

1. **F3 — CLOSED for the two old inputs and the explicitly spelled instruction forms;
   OPEN for the requirement that a frame-pointer restore without a frame must fail.**

   `tools/xtask/src/stack_depth.rs:498` accumulates constant downward moves and their instruction
   addresses. ADD of a negative (`:508`), downward RSP-relative LEA (`:520`), and negative
   power-of-two alignment masks (`:511`) now count; alignments accumulate separately. The account
   limits are enforced at `:828` and `:834`, and growth in an assembly loop fails at `:822`.
   The largest assembly step enters the guard-gap check at `:1535` and `:1560`.

   A non-alignment mask and indexed LEA fall through to `dynamic_rsp` (`:536`); XCHG with RSP
   is caught in either operand order (`:478`). POP RSP is counted at `:476` and refused outside
   the recognized stack-switch allowance at `:871`. Explicit MOV/LEA restores from RBP require
   the function to have set a frame pointer (`:474`, `:526`, `:535`). Unaccounted dynamic moves
   fail at `:863`. Frame-relative distances are checked at `:808` and `:840`.

   Independently ran the now-failing original inputs, tests at `:2259` (2 MiB alignment) and
   `:2284` (2 MiB downward LEA in `fpu_save_area_asm`), and the form matrix at `:2305` plus the
   compiled-frame test at `:2364`. Additional whole-fixture probes reject both bad masks
   (`$-0x30`, `$0xfff`), indexed LEA, both XCHG operand orders, POP RSP, MOV RBP-to-RSP, and
   negative RBP-relative LEA without a frame setup. These specified repairs hold.

   **Remaining concrete input:** in `whole()`, replace the timer Rust handler's only instruction
   at `0x16000`, `retq`, with `leave; retq` (RET at `0x16001`), leaving `whole_sizes()` unchanged.
   The handler contains no `movq %rsp, %rbp`. Independently confirmed that `check` returns zero
   failures for both `leave` and `leaveq`. Those instructions implicitly restore RSP from RBP
   and pop RBP; inherited RBP is not this function's established frame. The parser at `:471`
   through `:538` has no LEAVE case, and its generic write detection requires an explicit RSP
   operand (`:480`), so the move is invisible. This is a synthetic analyzer input, not an
   observed instruction or overflow in either kernel. It prevents universal frame-restore/F3
   closure; the old ADD/LEA/mask holes themselves are closed.

2. **h — CLOSED for discovery from builder-loaded handler addresses and inclusion of halting
   arrivals; OPEN for complete machine-check depth. Stopping at panic entry is not acceptable
   as closure of the stated depth requirement.**

   `tools/xtask/src/stack_depth.rs:237` identifies the builder; `:1264` finds its emitted pieces;
   `:1273` collects loaded code addresses and resolves words of data through the pointer map.
   Installed shims and their directly reached bodies are counted once (`:1288`). Unknown
   installed entries fail (`:1314`), a referenced but undiscovered IRET entry fails (`:1370`),
   and a named machine-check/stop handler with no installed entry fails (`:1392`).
   `ARRIVES_AND_HALTS` (`:243`) places machine check and stop IPI in the interrupted-stack
   reserve (`:1321`), with a failed bound clearing the reserve and recording a failure (`:1345`).

   Independently ran the inventory test (`:2098`), the GOT-word test (`:2166`), and my prior
   machine-check fixture (`:2188`): the uninstalled 512 KiB handler fails; installed oversized
   depth fails capacity; an installed non-panic halting path has no bound. An additional stop-IPI
   fixture, installed through a shim and ending in `hlt; jmp` to its HLT, also fails with
   `stop_ipi never returns and is not a known panic path` and reports reserve NOT BOUNDED.

   However, `is_panic_path` accepts a divergent wrapper whose only callees are panic paths
   (`:754`), and `bound` stops following that wrapper's callees (`:928`, `:972`). Thus it can
   omit the panic entry itself as well as the panic handler and its callees. The design note
   `docs/THINK-2026-12-13-ot129-2b3-install-admission.md` at `b8575f2b5:101` expressly includes
   machine-check handler depth in the asynchronous reserve. Panic still executes on this stack;
   fatality does not establish a byte bound. Actual panic handling prints and can draw/flush
   before halting (`kernel/src/panic.rs:28`, `:45`, `:63`).

   **Concrete independently executed input:** add an installed exception shim at `0x18100`
   that does `pushfq; jmp 0x18000`; at `0x18000` name the function
   `kernel::arch::x86_64::idt::machine_check`, record 392 bytes, and use
   `callq 0x1b000 <core::panicking::panic_fmt>; ud2`. At `0x1b000`, record 65,536 bytes and use
   `subq $0x10000, %rsp; ud2`. Keep the passing whole fixture otherwise unchanged.
   `check` returns zero failures and prints **479 bytes** for the machine-check entry:
   shim 79 + transfer 8 + handler 392. Its panic callee alone exceeds the 32 KiB thread stack,
   while remaining below the 1 MiB guard-gap limit, so that independent gap check does not
   reject it. The figure is a prefix depth, not the complete fatal path. An owner-approved
   terminal-failure exclusion would be a changed contract; this review does not adopt one.

   Seat Q reports machine check NOT BOUNDED in dev and 479 bytes in product
   (seat RETURN `:521`, `:525`). Those real-image figures were not rerun here.

3. **Nesting — CLOSED as an accurate regression documenting the limitation; OPEN as a
   mechanically established non-nesting bound.**

   Independently ran `reviewer_g_nesting_is_a_premise_the_check_prints_and_does_not_prove`
   (`tools/xtask/src/stack_depth.rs:2406`). Concrete input: replace the fixture timer handler's
   RET with `sti; nop; retq`, retaining its recorded frame. It passes with zero failures and
   the same 1,279-byte one-entry reserve. A further interrupt after STI's interrupt shadow
   can add another live handler on that stack. The test asserts the warning (`:2424`), not
   rejection. The printed premise at `:1642` describes the remaining proof condition correctly.

4. **Relocations / F2 — CLOSED for the requested pointer discovery and complete direct-caller
   calculation, correcting my prior overstatement about scanning file bytes alone.**

   `code_pointers_in_data` still scans loaded non-code data at every byte offset (`:686`),
   and now reads ELF64 RELA records, selecting `R_X86_64_RELATIVE` and code-valued addends
   (`:703`). It returns relocation destination to function-address mappings (`:710`).
   The amended ELF fixture (`:2679`) checks a relative pointer absent from the file's data,
   excludes a different relocation type, and retains the odd-offset raw-pointer case.
   The map values feed F2 at `:1568`; `Graph::above` rejects pointer-reachable callers at `:1054`.

   Independently assembled and linked a small shared ELF with `syscall_dispatch` at `0x11000`
   and `.data` containing `.quad syscall_dispatch`. `readelf -r` confirmed an
   `R_X86_64_RELATIVE` at `0x13000`, addend `0x11000`. In the in-memory ELF test input I zeroed
   the eight bytes of that data slot to model the kernel's zero file representation.
   The unmodified scanner still returned `0x13000 -> 0x11000`. Feeding that map into `whole()`
   failed with `syscall_dispatch can be reached through a pointer`, joining actual ELF parsing
   to the F2 refusal. The caller-depth, unknown-root, cycles and multiple-caller tests also pass.
   F2 closure concerns this calculation; it does not close the interrupt or nesting conditions.

5. **Counts — CLOSED for the section 10.4 correction and its meaning.**

   Seat RETURN `:543` now says **3 of 6 installed maskable entries in dev, 4 of 9 in product**.
   The table at `:518` separates those from synchronous faults, two own-stack entries and machine
   check. Uninstalled stubs are reported separately (`stack_depth.rs:1384`), rather than credited
   as bounded arrivals. These are installed maskable-entry fractions, not fractions of all
   24/28 installed entries. The four-dev/five-product unbounded-arrival totals remain the seat's
   reported actual-check results (`seat RETURN:565`), consistent with the corrected categories.
   I verified the document and accounting code, not those kernel artifacts afresh. The general
   interrupt-capacity question remains with the project lead as dispatched.

6. **Fourth premise — CLOSED as an acceptable, explicitly audited source premise for this
   revision; it is not a fact established by the binary checker.**

   `OWN_STACK` (`tools/xtask/src/stack_depth.rs:247`) excludes NMI/double fault at `:1326` and
   prints the trust condition at `:1447` and `:1641`. Source context supports it:
   `kernel/src/arch/x86_64/idt.rs:297` sets double fault's IST index, `:299` sets NMI's;
   `kernel/src/arch/x86_64/gdt.rs:93` allocates distinct per-CPU stack sets and `:101`/`:102`
   populate the corresponding TSS slots, through BSP/AP initialization (`:112`, `:116`).
   Excluding them from the interrupted-stack reserve is appropriate under this invariant.
   The check cannot detect removal/misprogramming of the runtime index writes merely from the
   same loaded handler addresses. Preserve the explicit premise and audit obligation; do not
   describe the tool as proving the IST configuration or either IST stack's capacity.

   The 832-byte premise/cap is unchanged by this range and intentionally not re-adjudicated:
   PR #262 / relay 1038 owns its closure. This RETURN claims no closure from that separate work.

Prior-art/pitfall item: **CLOSED for this narrow host-checker change's documentation.** Seat RETURN
section 9.9 (`:419`) retains the pitfall account and explicitly warns about disassembly silently
ignoring unknown instructions (`:425`); section 10.5 (`:550`) discloses the changed inventory rule,
replaced test and panic allowance. The CP-74 stack-depth concern remains applicable
(`docs/concurrency-pitfalls.md:120`). The LEAVE and panic inputs above prevent treating those
claims as a complete proof. No driver, SMP implementation or new external dependency is added here.

Validation performed: compiled the exact reviewed checker directly with
`rustc --edition=2024 --test tools/xtask/src/stack_depth.rs` and ran all **34 tests: passed,
0 failed, 0 ignored**. Five temporary review probes also passed their assertions: eight explicit
bad-RSP forms reject; implicit LEAVE accepts; stop IPI fails; omitted panic depth accepts; and the
linked-ELF relocation reaches F2 rejection. Successful assertions on accepting probes demonstrate
an analyzer limitation, not input safety. Restored the temporary test additions before cleanup.
No Cargo/kernel build, actual kernel `stack-depth` run, QEMU, clippy, format/workspace suite,
close-gate, CI or hardware test was run; all real-image counts above are attributed to Seat Q.
Only this RETURN is committed, on the named branch based on `origin/main`.

Cleanup: removed the throwaway `.relay-1035-review` worktree, its standalone Rust test binaries, assembly/object/ELF fixture and temporary probes; pruned worktree metadata. No output was created outside the worker folder; no Cargo build output was created.
