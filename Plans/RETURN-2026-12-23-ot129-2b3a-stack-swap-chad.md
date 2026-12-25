<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 1026 — OT-129 2b.3 stack swap (Chad)

MODEL: GPT-6.1-Sol (relay assignment). EFFORT: high. This is a core memory/SMP review, including interrupt
entry, scheduler ownership and the static stack-depth argument. Reviewed 2026-12-24.

**Verdict: FAIL the required depth proof and validation closure.** The reused stack-switch assembly, normal
return, cooperative kill ownership and guard mapping pass source review. The declared 32 KiB interrupt-body
account is not a bound. The checker can accept an interrupt frame larger than both the stack and its guard,
and does not bound the complete hashing caller chain. These are demonstrated checker failures, not a claim
that an overflow was observed in the submitted kernel.

Fetched and read the standing dispatch and queue line 1026. Read Seat Q's RETURN, including sections 4 and 6,
before inspecting implementation. Reviewed exactly `3bcee89b2..2ad7d23ca` on `claude/ot129-pq-2b-3a`:
kernel code at `226d3e9e8`; `633b1b381` and `2ad7d23ca` change only the RETURN and the two host inventory
files. The range also contains merges of main; `9e25c1640` is the seat's main comparison snapshot, not the
previous step's range base. Design citations below are
`docs/THINK-2026-12-13-ot129-2b3-install-admission.md` at **`b8575f2b5`**, since that note is on the design
branch. All implementation line numbers below are at `2ad7d23ca`, whose kernel bytes equal the code head.

Semantic search was unavailable; used direct file reads and exact-symbol searches.

1. **Swap and exits: PASS, with the design's fatal-panic contract.**

   `kernel/src/mm/inference_stack.rs:439` keeps the closure/result frame on the caller's original stack.
   At `:464`, `rax` captures the old RSP, `rsi` supplies the new top, the old RSP is pushed at `top-8`, an
   alignment word is reserved, and the call pushes its return address at `top-24`. The trampoline receives
   its frame pointer in RDI (`:445`). RSP is 16-aligned before CALL; `clobber_abi("C")` declares the
   caller-saved registers, and the trampoline preserves the ABI's callee-saved registers. The epilogue
   adds the alignment word back and uses `pop rsp` to recover the exact old RSP. The kernel target disables
   the red zone (`kernel/x86_64-neoplutarch.json:13`). The switch itself is unchanged from the range base.

   Normal and error results use the same return path. For example, the deliberately short bound in
   `kernel/src/test_harness.rs:51075` produces an anchor error, returns through the trampoline, restores
   IF and RSP, measures the canary, and releases `Held` before `check_under` propagates the error
   (`kernel/src/signed_install.rs:140`). Cancellation before acquisition returns on the original stack;
   cancellation immediately after winning explicitly drops `Held` (`inference_stack.rs:338`). A killed
   holder completes one check, returns, releases ownership, then observes teardown (`signed_install.rs:145`).

   IF restoration is `kernel/src/arch/x86_64/mod.rs:522`: its guard restores the saved Boolean on every
   returning path. LIST's check call site therefore returns to IF=0; RUN's returns to IF=1 inside its
   existing outer window. The ownership atomics are set/cleared with local interrupts masked
   (`inference_stack.rs:323`, `:358`); BUSY is the actual inter-CPU exclusion, not the diagnostic owner IDs.

   No alternate stack top is installed into TSS.rsp0 or PER_CPU.kernel_rsp. Those continue to describe
   the thread's ordinary kernel stack (`kernel/src/sched/thread.rs:492`,
   `kernel/src/sched/scheduler.rs:1152`). A switch updates current-thread identity (`scheduler.rs:913`)
   and saves the live, possibly borrowed-stack RSP separately (`:937`,
   `kernel/src/arch/x86_64/context.rs:107`). User RSP was copied from per-CPU scratch into the ordinary
   syscall frame before interrupts can be enabled (`kernel/src/arch/x86_64/syscall.rs:980`); subsequent
   uses of that scratch cannot erase the saved frame.

   A panic **does not restore RSP/IF or release BUSY**: this target aborts rather than unwinds
   (`kernel/x86_64-neoplutarch.json:12`), and `kernel/src/panic.rs:28` eventually takes the fatal path
   (`:82` for a non-test kernel). A panic inside the closure cannot resume a caller or hand the stack
   to another owner. A canary panic is different: `inference_stack.rs:291` has already released Held
   on the ordinary stack before `finish` panics at `:250`. This passes the design's explicit fail-stop
   rule (design `:98`); it is not support for panic recovery or unwinding across the assembly.

2. **Interrupt routing/context: PASS. Unconditional capacity safety: FAIL through F1 below.**

   Timer vector 32 has per-CPU IST 2 (`kernel/src/arch/x86_64/idt.rs:313`,
   `kernel/src/arch/x86_64/gdt.rs:100`). For a ring-0 interruption on the wide stack, the timer stub
   reads the interrupted RSP, copies its five-word frame just below it, then changes RSP to that copy
   (`kernel/src/arch/x86_64/timer.rs:232`). Thus **the Rust timer handler and its scheduler call run on
   the wide stack**, not indefinitely on the timer IST. The entry saves GP registers and extended state,
   sets the kernel MXCSR, and restores them before IRET (`timer.rs:252`, `:282`, `:298`). The legacy
   non-XSAVE path has the same stack-routing rule. `inference-stack` requires `xsave-fpu`
   (`kernel/Cargo.toml:1707`); context switches preserve extended state separately (`context.rs:122`).

   Device IRQs, shootdown and reschedule IPIs have no IST selection (`idt.rs:316`). Their ring-0 frames,
   register saves, XSAVE area and Rust bodies run directly below the interrupted wide-stack RSP
   (`idt.rs:528`). They do not SWAPGS for a ring-0 source; the existing kernel GS stays valid. Interrupt
   gates clear IF, so a maskable interrupt does not recursively enter that same running handler. A
   scheduler switch suspends its frames with the owner; another thread waits on BUSY rather than reusing
   the stack. TSS.rsp0 remains the ordinary stack top for a later ring-3 entry.

   A reschedule IPI during verification is EOI-only for its ring-0 source; it does **not** immediately
   reschedule or kill the holder (`idt.rs:1182`). The timer or an explicit scheduler entry performs a
   switch. A shootdown handles its per-CPU published payload, invalidates and ACKs without acquiring the
   stack lock (`kernel/src/mm/tlb_shootdown.rs:343`). The verifier's interrupts-on window permits that ACK;
   the yielding waiter also opens a window (`inference_stack.rs:386`). NMI and DF use their own per-CPU
   ISTs (`idt.rs:297`); machine check uses the interrupted stack and is fatal (`idt.rs:291`).

   This establishes correct routing and preservation, but **not enough remaining stack for every body**.
   Concrete counter-input F1 is an interrupt arriving at an otherwise valid verification point whose
   handler has a recorded oversized frame plus an unresolved call: the checker accepts it. I did not
   demonstrate that oversized frame in this kernel. The seat's broad syscall counters also do not prove
   that each handler ran at the deepest verification instruction.

3. **Forced-kill ownership: PASS; “free both stacks” needs correction.**

   There are not two per-thread allocated stacks. The wide stack's 64 mapped frames are allocated once
   during boot for the kernel's lifetime (`inference_stack.rs:78`, `:93`), and are never freed on a
   thread kill. Freeing those frames on the first holder's death would break every future holder.
   The correct invariant is: release the wide-stack lease once, and reclaim the ordinary thread stack
   once after leaving it. That is what this implementation does.

   Both install arms take `inference_syscall` (`syscall.rs:1520`, `:1690`). It marks the whole arm
   before owned locals are created, drops the arm's locals before clearing the marker, and exits at
   the boundary on teardown (`syscall.rs:1637`). Ready/token kill scans leave protected threads alone
   (`scheduler.rs:324`, `:1391`, `:1652`, `:1875`); ready syscall threads also have CP-95 protection
   (`:1750`). A kill IPI interrupting verification has CPL=0 and cannot take the ring-3 exit path.

   Interleaving checked: holder preempted on wide stack; another CPU terminates its process; ready scan
   skips it; holder resumes, returns from its one check, restores old RSP, drops Held once, and exits
   after the arm. The reaper cannot pop its zombie until the release-on-new-stack context switch has
   left the ordinary stack (`scheduler.rs:2353`, `:2422`). Unique zombie removal reaches `Thread::free`
   (`:3521`, `:3565`), which sets `thread.stack = None` exactly once (`thread.rs:289`). The shared stack
   remains mapped and available. The waiting and after-CAS cancellation paths likewise release no
   unowned stack and cannot double-drop Held.

   The signed scenario checks boundary exit, no returned syscall, no remaining claim, and subsequent
   stack service (`test_harness.rs:50753`, `:50812`, `:50844`, `:51406`). It does not instrument a pair
   of per-thread stack frees; no such pair should exist. Device waits can defer kill indefinitely if
   completion never arrives, as the accepted design already states.

4. **Guard mapping and the three overflow scenarios: PASS for their stated cases; general gap proof FAIL (F1).**

   The guard is deliberately **unmapped**, not a writable mapping bearing a “guard” label.
   `inference_stack.rs:131` rejects an overlap with image, heap or direct map and checks every page of
   the proposed region for an existing translation. `:91` maps only `[stack_bottom, stack_top)` with
   PRESENT|WRITABLE|NX|GLOBAL, in 4 KiB pages. Low/high extents stay non-present. Layout is a 256 KiB
   stack, 64-byte canary, 1 MiB low extent and 4 KiB high extent with signed-install
   (`kernel/src/mm/inference_stack_logic.rs:19`, `:29`; `kernel/src/mm/mod.rs:52`). Boot maps it before
   user pmaps exist (`mm/mod.rs:225`), so switching address spaces does not acquire a private alias.

   - `inference_stack_overflow`: ordinary 4 KiB recursion reaches the low guard; its failing push on
     the same exhausted stack escalates to DF (`test_harness.rs:48685`, `:48855`). This scenario uses
     the original 64 KiB layout. Legal-depth and deliberate-canary-write controls precede the overflow.
   - `inference_stack_overflow_wide`: after at least 200 KiB of burn frames, a single uninitialised
     128 KiB frame writes its lowest byte (`:48715`, `:48807`). That skips more than 64 KiB below the
     stack but stays inside the 1 MiB low extent. The DF oracle requires a low-guard address further
     below bottom than the narrow guard (`:49360`), so the wide-layout discriminator is meaningful.
   - `inference_stack_overflow_irq`: recursion pauses for ticks with interrupts on (`:48730`, `:48843`).
     Either a stack push reaches DF, or the timer's destination-frame copy faults while RSP is still
     on its safe IST. The latter is a fatal PF; the armed low-guard PF oracle is at `:7069`.
     Accepting PF as well as DF is the design's correct distinction, not a weakening.

   DF classification is `kernel/src/arch/x86_64/idt.rs:1123`; an ordinary same-stack overflow therefore
   faults instead of silently continuing into a neighbour. These scenarios do not prove the maximum
   untouched gap of **all** reachable interrupt/assembly code. F1/F3 below leave that universal claim
   unproved. Also, the IRQ scenario may pass through DF without exercising the PF copy failure; its PF
   oracle checks the guard address but does not verify saved RIP before printing `met_by=interrupt_frame_copy`.

5. **Depth checker and every point of Seat Q section 4: FAIL overall.**

   **F1 — FAIL: unresolved asynchronous chains are accepted, and their frames disappear from the gap bound.**
   `tools/xtask/src/stack_depth.rs:530` replaces every failed handler bound with THREAD_STACK=32,768;
   it only prints the reasons. `:546` uses that number for capacity. `:563`, `:568` and `:598` derive
   the guard-gap figure from the two synchronous entries and XSAVE, excluding handler frame maxima.
   The premise at `:51` reverses an implication: a handler must fit normal stacks for those stacks to
   be safe; the existence of 32 KiB normal stacks does not prove that it fits. Indirect calls, recursive
   destruction and exceptional paths do not acquire a maximum by running on main today.

   Independently exercised `check()` with a common valid synthetic graph: two named
   `kernel::mm::inference_stack::call_on_stack::trampoline::<kernel::signed_install::check_under::{closure#N}>`
   entries (N=0,1), each RET and frame size 8; one RET `signed_manifest_core::fresh::check_inventory`;
   one `timer_rust_handler`; and the exact five-instruction switch shape the checker requires. With
   timer instructions `callq *%rax; retq` and a **recorded 2,097,152-byte timer frame**, failures is empty.
   It prints reserve 49,391, total 49,423 of 262,080, and largest gap 16,455 against 1,048,576. A second
   input, a timer self-CALL followed by RET with a 4,096-byte frame, also passes with a recursion warning.
   The first counter-input even supplies a known oversized frame; no unknown callee size is needed to
   refute the report. Such an interrupt would overflow the stack and could skip the low extent. This
   demonstrates a false successful analysis, not that those functions exist in the submitted binary.

   Restore failure on unresolved handlers, or supply independently justified, enforced accounts for
   each reachable case. Carry interrupt frame/gap maxima into the guard check too. Diagnostic labelling
   is honest disclosure but does not satisfy design `:99` and `:368`, which explicitly require failure.

   **F2 — FAIL: hashing is not a bound for the whole 32 KiB caller stack.** `stack_depth.rs:609` starts
   at `check_inventory` only; `:625` requires that subchain to use less than half a thread stack.
   Neither its callers nor their entry saves nor the asynchronous reserve are added to that check.
   Independently supplied a 16,000-byte hashing frame, called by a 20,000-byte caller. The whole check
   succeeds; the same graph's `bound(caller)` is 36,008 bytes, already above 32,768 before any interrupt.
   A passing hashing subchain cannot prove the design's complete caller-depth requirement.

   The actual scenario's fill scan (`kernel/src/signed_install.rs:258`) and 24 KiB ceiling
   (`test_harness.rs:51367`) are useful measurements, but observe writes rather than reserved frames
   and only the interrupts/inputs that happened. The seat's 23,132-byte figure leaves about 9.6 KiB;
   there is no derived maximum showing every interrupt fits that remainder. This is a proof gap,
   not an assertion that the measured run overflowed.

   **F3 — FAIL: unannotated assembly is guessed from static instruction counts.**
   `stack_depth.rs:178` sums static PUSH/SUB instructions; `:398` silently substitutes that sum for
   absent frame metadata. It does not distinguish reviewed assembly from missing Rust metadata or
   analyse stack growth around an intrafunction loop. Independently tested this input with no size
   record: `movq $0x10000,%rcx; L: pushq %rax; decq %rcx; jne L; addq $0x80000,%rsp; retq`.
   `Graph::bound` returns **8 bytes**, although the loop reserves 524,288 before restoring RSP.
   Assembly needs a reviewed account or analysis that proves the adjustment; missing accounts must
   fail. This counter-input concerns the new analyzer, not a finding that this loop exists in the kernel.

   | Seat section 4 point | Ruling and evidence |
   |---|---|
   | 4.1 recursive library sort replaced | **PASS.** Stable insertion sort has bounded loops and no recursive sort call (`userland/signed-manifest-core/src/fresh.rs:148`, `:179`). Exact-length tie and reversed-length refusal ordering are tested (`tools/signed-manifest-tests/src/fresh.rs:438`, `:452`, `:460`). Those tests passed here. `inline(never)` preserves the entry the analyzer requires. |
   | 4.2 interrupt body account | **FAIL F1.** The warning is truthful; the successful result is not a proven stack or guard bound. F3 also prevents treating arbitrary assembly as accounted. |
   | 4.2 dev/product totals and largest gap | **FAIL as certified upper bounds.** They are conditional on the unproved account and incomplete gap coverage. I did not rebuild those ELFs. Building both code generations is wired (`tools/xtask/src/main.rs:9822`, `:9864`), and missing synchronous entries fail (`stack_depth.rs:557`); these are useful safeguards, not repairs for F1. |
   | 4.2 command not in the gate | **OPEN integration, disclosed.** The command returns success based on `report.failures` (`main.rs:9839`). Even running it in CI would currently accept F1. PM-owned workflow integration remains to be landed after the check is sound; I did not edit CI. |
   | 4.3 measurements only in dev test kernel | **FAIL validation closure, not an observed runtime failure.** Design `:99`, `:368` requires each relevant profile's bound and measurements. The concrete missing configuration is the optimized product-plus-signed-install runtime. The scenario uses 256 KiB ordinary stacks (`kernel/src/sched/thread.rs:64`), while its intended product constraint is 32 KiB; its 24 KiB fill ceiling helps, but F2 remains. No product runtime high-water/canary evidence is supplied. |
   | 4.4 zero residency heartbeat | **FAIL the requested discriminator.** `test_harness.rs:51117` records `beats`, but `:51128` checks verdict/waiting/BUSY only; generation contention logs heartbeat at `:51313` without asserting progress. Concrete run: two verifiers finish with a waiter round and correct results while heartbeat stays zero; the test passes, as the seat reports. BSP ticks and waiting prove scheduling activity, not residency-daemon progress. Either run/assert the daemon leg or obtain an explicit design amendment. |
   | 4.5 IRQ and ready-kill tests without feature | **FAIL feature-on validation.** The supplied configurations omit signed-install. Correct verification results do not check every XMM/YMM/MXCSR value, and baseline ready-kill coverage is not the requested combined-feature run. Design `:388` also names the existing extended-state switch tests; no combined-feature execution is reported. This does not identify a new register-save bug. |
   | 4.6 intermediate undeclared cfg | **PASS current-source correction.** Dual extents now come from includer constants, not an undeclared host cfg (`tools/module-reclaim-logic-tests/src/narrow_stack.rs:5`, `wide_stack.rs:5`). The targeted host build passed. Earlier clippy omission remains historical; I did not independently rerun workspace/kernel clippy. |
   | 4.7 guard expectation updates | **PASS; details in item 6.** Both guards remain exact assertions and both suites passed independently. |

6. **The two changed guard expectations: PASS as corrections.**

   `tools/pq-logic-tests/src/inventory.rs:319` adds the single host tool xtask to an exact dependent list.
   `2cfdc0596` already added its dependency and signing/staging role before `3bcee89b2`; this edit brings
   the stale guard into agreement. Excluding xtask from the comparison's “without PQ consumers” side
   (`:336`) is necessary: otherwise that side still includes the host signer and its optional backends.
   All other shared packages are still compared; `:422` still pins the exact allowed differences, and
   `:432` still tests that an added shared feature is reported. This does not exempt a shipped image or
   introduce a wildcard allowance. Both named inventory tests passed in the 49-test suite here.

   `tools/signed-manifest-tests/src/inventory.rs:190` still requires exactly an optional dependency and
   exactly one feature activation line. The line now accurately requires installer, inference-stack,
   inference-stack-wide-guard and the verifier. The default-feature traversal still forbids enabling
   signed-install/verifier (`:198`, `:215`), and the dependency remains verify-only. The guard is not
   deleted or replaced by a substring acceptance. `nothing_else_depends_on_the_contract` passed here.

7. **Feature-off isolation: PASS with stated scope; absolute byte identity is not established by a host test.**

   Without signed-install and without explicitly opting into the new wide-guard test/layout feature,
   install dispatch uses the previous direct arms (`syscall.rs:1513`), the cancellation/refusal additions
   are cfg-gated, the wide layout is not selected (`mm/mod.rs:52`), and the verifier module/dependency
   stays absent. The ordinary inference runner's assembly did not change. The two inventory guards
   just named prove dependency/feature isolation; they do **not** prove generated-byte equality.

   The actual binary comparison is Seat Q's section 3 experiment: same-build-ID kernels at `9e25c1640`
   and `226d3e9e8`, four feature sets, loaded text/rodata/GOT equal, data differing by reported panic
   location line numbers. That is the seat's result, not a rebuild performed here; no persistent test
   in this patch reproduces those section hashes. For literal “bit for bit”, the reported data differences
   already preclude that wording. Dev SHA-2 consumers also differ from that main snapshot, as disclosed
   and approved in relay 984. The SHA-2 profile override already exists at the previous-step range base;
   it is not a new change in this range. Merged unrelated main changes likewise should not be attributed
   to enabling the stack swap. The feature-off claim is isolation with those explicit qualifications.

8. **What the 18 local scenarios do not cover: OPEN coverage as listed, not 18 independent proofs of capacity.**

   They are Seat Q's once-each dev QEMU results, not runs repeated in this review. In particular they do
   not cover F1/F2/F3; optimized runtime high-water/canary; a complete 32 KiB caller-chain bound; the
   feature-on IRQ register-pattern/ready-kill/extended-state-switch batteries; a live residency daemon;
   or a sustained real-model-plus-install workload. Generation contention uses the small fixture and
   two new output tokens (`test_harness.rs:51155`, `:51237`), not the product model at its maximum load.

   The stand-in syscall callers invoke the dispatcher from kernel threads with IF cleared
   (`:50463`), which tests the real arms but not an actual ring-3 SYSCALL/IRET transition carrying user
   register patterns. Installing on the BSP and contention on selected CPUs do not force migration
   of a holder with live wide-stack frames or test unlike admitted CPUs. Interrupts are not injected
   at each instruction of the swap/return or precisely at maximum depth. The overflow IRQ oracle can
   pass via either fault class; the suite need not exercise both. There is no recoverable panic test,
   no all-CPU panic shutdown proof, no per-allocation stack-free counter, and no bounded kill latency
   when a device never completes. A finite set of callers does not prove starvation freedom of BUSY's
   yielding CAS lock. None of those omissions alone is evidence of a new corresponding runtime bug.

   This first half also intentionally cannot install a valid signed medium. Trust-record persistence,
   power-cut recovery and the full signed installation path belong to the next half, not these results.

**Standing prior-art and weakening checks.** The required SMP pitfall consultation is present: the design's
section 3.1 table at `b8575f2b5:160` names CP-63/64/65/95/30/114/66/74/2/37/73/91/111/38/41/79 with
mechanisms and discriminators; Seat Q's RETURN section 7 points to it. Source review agrees on the yielding
lock, no installer/cache lock held over verification, cooperative ownership, short allocator sections,
and IRQ/FPU routing. **PASS presence and mechanism mapping; FAIL claiming all discriminators discharged**:
CP-74's bound, CP-63's daemon heartbeat and CP-38/41's combined-feature evidence remain as above. Reusing
the in-tree MPL-2.0 stack avoids a new foreign stack implementation. The design's “last changed at
`c2223ebce`” wording is inaccurate metadata: that commit changes the relay queue; the cited stack source
exists at that snapshot, but its last path-changing commit there is `4a3f3ea10` (2026-10-31). This is a
documentation note, not a runtime fail.

| Seat section 6 / other change | Ruling |
|---|---|
| Two `allow(clippy::duplicate_mod)` attributes | **PASS**, scoped to deliberately mounting the identical pure layout source twice (`narrow_stack.rs:8`, `wide_stack.rs:8`). |
| Dev optimization of sha2 and signed-manifest-core | **PASS as the already-approved, disclosed profile choice**, present at the range base. It changes code generation, so does not excuse missing profile-specific measurements or permit an unconditional feature-off byte claim. |
| phase9-data-driven-config in stack scenario | **PASS**, a named fixture-enabling test configuration also used by the product; no production refusal is disabled by a control. It limits representativeness as item 8 states. |
| Both inventory expectations | **PASS corrections**, item 6. |
| Shared neo-test-inference-kill-hooks feature | **PASS**, the original kill scenario still enables its hooks; the new scenario shares instrumentation without disabling lifecycle protection in the positive kernel (`kernel/Cargo.toml:1855`). |
| Retired verify-stack module, tests and masked-time budget | **PASS intentional replacement**, explicitly ordered by the interrupts-on design. The removed module's tests cannot exercise a module that no longer exists. The old inference-stack tests are retained and mounted for both guard widths (`tools/module-reclaim-logic-tests/src/lib.rs:550`). No claim that the old verification-stack tests themselves remain. |
| Unbounded handlers converted to informational output | **FAIL F1**, disclosed weakening of the design's blocking bound, not cured by printing the account. |
| Heartbeat printed without progress assertion; missing profile/feature-on runs | **FAIL validation closure**, explicitly disclosed departures, not equivalent replacements for the requested checks. |

**Independent execution:**

- `cargo test -p module-reclaim-logic-tests -p pq-logic-tests -p signed-manifest-tests --offline --no-fail-fast`
  at the reviewed tip: **39 + 49 + 97 = 185 passed**, zero failed/ignored; doc tests empty. This includes
  both changed guards, the two layout instantiations and the inventory ordering tests.
- Compiled `tools/xtask/src/stack_depth.rs` directly with `rustc --edition=2024 --test`: **12 passed**.
- A temporary Rust harness imported that unchanged module and exercised the four synthetic inputs in
  F1/F2/F3. **All four confirmed the unsound acceptance described above** (plus the imported 12 unit
  tests passed again). The fixtures supplied disassembly and frame maps; no kernel corruption was run.
- No kernel builds, independent ELF section comparison, full workspace test/clippy, QEMU, product run,
  hardware run or close-gate was performed. QEMU was unavailable for independent execution. The 18
  QEMU passes, binary hashes and workspace/kernel-clippy results above are attributed to Seat Q only.

Required next evidence: make unbounded async paths fail or supply enforced accounts, include their guard
gaps and the whole ordinary-stack call chain, reject unaccounted assembly, and complete/amend the missing
profile, daemon and combined-feature validation before treating the stack-depth requirement as closed.
This RETURN changes no implementation and makes no merge decision for the PM.

Cleanup: removed this relay's detached review worktree, its Cargo output and analyzer scratch files; pruned worktrees; created no build output outside the worker folder.
