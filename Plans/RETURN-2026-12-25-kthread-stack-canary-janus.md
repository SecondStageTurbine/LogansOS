<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 1043 — kernel thread stack canary

**FAIL: PR #268 is not clear to land against the requested checklist.**
Item 4's requirement that the panic path not read the abandoned stack is
violated. The emergency-stack selection itself passes. One finding, F1,
below; the other items pass with the evidence limitations stated here.

Reviewed `claude/kthread-stack-canary` at exactly
`88d94aaa3f96d351c0a3984f29e9694496e87fa7`, not a later tip. Its merge base
with fetched main is `3f191c9d7`; fetched main was `4e521b8c6`. Only
`Plans/PM-STATE.md` and `Plans/RELAY-QUEUE.md` changed between that base and
fetched main. All source references below are at the reviewed head.
Read the standing dispatch, relay 1043, the complete patch, the relevant
constructors, switch/lifetime paths, timer entry variants, TSS setup and
panic handler, and the [PR body](https://github.com/SecondStageTurbine/LogansOS/pull/268).

Semantic search was unavailable; direct file reads and exact-symbol searches
were used.

## F1 — panic formatting still depends on the abandoned stack

**Item 4 FAIL**, `kernel/src/sched/stack_canary.rs:101`, `:125`, `:131`.
`overflowed` constructs `Found` on the current, damaged stack. The asm passes
its address in `rdi`, changes `rsp`, then calls `report`. `report` reads the
old record and passes references into that record to the panic formatter
(`:134` through `:141`). It never copies the record onto the timer stack.
The comment at `:85` explicitly acknowledges this design.

Concrete input: the existing scenario's two pushes into canary word 1
(`kernel/src/test_harness.rs:49267`), followed by either the timer or a real
switch. A mismatch calls `overflowed`; it builds `found`, switches stacks,
then `report` reads `found.floor`, `found.index`, `found.site`, and the other
fields through the pointer into the old stack. Thus even the intended
successful diagnostic sequence violates the requested no-read condition;
no speculative SMP interleaving is needed.

Independently confirmed in the optimized product disassembly:
`overflowed` has `mov rdi,rsp; cli; mov rsp,rax; call report`; `report` then
starts reading `[rdi+0x20]`, and later retains pointers into that record for
formatting. This is not just a source-level temporary optimized away.

Moving execution prevents further panic frames from growing on the damaged
stack, but does not make this diagnostic independent of it. In a genuinely
exhausted stack, even constructing this additional record can extend into
the neighbouring allocation. The controlled scenario does not establish
otherwise. This finding demonstrates the checklist mismatch, not that the
record was corrupted in the reported successful scenarios. Transport the
diagnostic into independent storage and format from there to meet item 4;
do not describe the current path as making no further old-stack reads.

## Numbered checks

1. **PASS — construction and lifetime.** `Thread::new`, `new_user` and
   `new_user_with_arg` initialize the canary immediately after allocation,
   before creating the initial frame or publishing the thread
   (`kernel/src/sched/thread.rs:359`, `:559`, `:657`). `with_canary` calls
   the four-word writer (`thread.rs:72`, `stack_canary_logic.rs:37`).
   `spawn` publishes only after construction (`scheduler.rs:643`), and
   externally built user threads enter through `try_push_ready` (`:653`).
   The only owned stack initializations are these three; `adopt_current`
   has `stack: None` (`thread.rs:463`). Moving a `Box<Thread>` between rings
   does not move its stack allocation. There is no stack pool or rebase
   path to bypass initialization. `Thread::free` drops the stack before
   returning the slab object (`thread.rs:298`). Ready and token force-kill
   paths remove noncurrent threads under their scheduler lock
   (`scheduler.rs:319`, `:1427`, `:3644`). Exit holds that lock across the
   stack switch, releasing on the incoming stack (`:2567`, `:2612`);
   the reaper needs the same lock before popping and freeing (`:3717`,
   `:3763`). The outgoing check precedes transfer to the zombie/park holder,
   and introduces no check at free. I found no new comparison of a freed
   allocation. This relies on the existing scheduler lifetime invariants,
   not on a promise that arbitrary heap corruption is recoverable.

2. **PASS — local publication and timer observation, with a correction to
   the queue's idle premise.** New fields start at zero/null
   (`kernel/src/arch/x86_64/per_cpu.rs:115`); the only publication function
   resolves the executing CPU and stores zero, name pointer, name length,
   then the incoming floor (`:212`). The readers also resolve only the
   executing CPU (`:225`, `:233`). All five calls occur under the existing
   scheduler lock with interrupts masked (`scheduler.rs:938`, `:2793`,
   `:2860`, `:2924`, `:3005`; masking at `:1004`, `:1459`, `:2781`, `:2841`,
   `:2910`, `:2983`). The incoming floor is published before the machine
   switch: there is a masked transition interval where it already names
   the incoming thread, but no timer can observe that interval. After
   resumption, the interrupt state is restored on the new thread.
   A migration moves the thread allocation, not its contents: destination
   publication happens when that CPU actually selects it, while the source
   has already published its replacement (`scheduler.rs:3115`). No remote
   wake writes the source's canary metadata.

   **Idle threads do have canaries:** `init_cpu_scheduler` creates them
   with `Thread::new` (`scheduler.rs:581`). Adopted BSP/AP bootstrap threads
   own no stack and publish zero (`thread.rs:454`, `stack_canary.rs:47`).
   GS is established before interrupt handling; ring-3 timer entry swaps
   GS before reaching Rust (`timer.rs:224`, `:228`), and AP trap setup
   rewires GS before loading the IDT (`arch/x86_64/mod.rs:449`). The first
   Rust statement reads only the local floor and its live allocation, not
   scheduler state (`timer.rs:349`, `stack_canary.rs:55`).

3. **PASS — passing-path constraints.** The check precedes the tick counter,
   EOI and scheduler work (`kernel/src/arch/x86_64/timer.rs:349`).
   `stack_canary.rs:54` and `:75` perform no lock acquisition or printing;
   name/id lookup and reporting are conditional on damage. Independently
   built product code inlines the passing check completely: no `call`,
   lock operation or print occurs in it. This machine-code no-call claim
   is for optimized product generation, not a guarantee of inlining in
   every debug build. `at_switch` takes no added lock (`:41`); its callers
   already hold the scheduler lock.

4. **FAIL — F1 above; the timer-stack reuse and panic ownership portions
   PASS.** Each CPU has its own static, 16-aligned 20 KiB timer stack
   (`kernel/src/arch/x86_64/gdt.rs:20`, `:30`, `:93`, `:103`). The failure
   path reads the calling CPU's TSS without a lock (`per_cpu.rs:267`),
   executes `cli` before changing `rsp`, and makes an aligned call to a
   nonreturning reporter (`stack_canary.rs:119`). Timer delivery uses an
   interrupt gate (`idt.rs:311`). Both timer stub variants copy all five
   hardware-frame words onto the destination thread stack and leave IST
   before calling Rust (`timer.rs:104`, `:112`, `:238`, `:246`). Saved GP
   state, extended state, return address and the stub's RBP anchor are on
   the thread stack thereafter (`:252`, `:279`, `:284`, `:296`).

   On the CPU currently executing a timer handler/stub continuation, reuse
   overwrites the old IST hardware-frame bytes near its top, but **nothing
   live on IST**: the return frame's live copy is on the thread stack.
   This is also safe at a switch reached from that timer handler. Masking
   prevents another timer from entering; NMI and double fault have distinct
   IST slots (`gdt.rs:101`). No return/epilogue accesses the old stack, but
   the explicit record reads in F1 remain. The zero-top fallback reports on
   the original stack (`stack_canary.rs:110`); normal reachable scheduler
   and timer sites are after TSS initialization (`arch/x86_64/mod.rs:433`).
   Panic takeover, owner election and other-CPU routing are unchanged
   (`kernel/src/panic.rs:34`, `:49`); no serial print precedes `panic!`.

5. **PASS — false-positive boundary is disclosed.** The writer owns the
   lowest 64 bytes (`stack_canary_logic.rs:20`, `:37`); constructor frames
   are at the top (`thread.rs:368`, `:565`, `:663`). No legitimate metadata
   writer or stack-copy/rebase operation uses those low bytes. A frame
   that previously fitted the entire allocation can now hit the reserved
   64 bytes and be reported: usable capacity is 32,704 bytes for the usual
   32 KiB stack, as the PR body says. That capacity reduction is intentional,
   not proof of an out-of-allocation write. The special real-brain test
   stack remains larger (`thread.rs:64`). The body's `usb_hotplug` pass is
   Seat Q's regression evidence; I did not rerun it.

6. **PASS — limitations accurately scoped.** `stack_canary_logic.rs:12`
   expressly describes detection after damage and writes that jump over
   the entire canary. Switch detection examines only outgoing stacks
   (`stack_canary.rs:41`), so a CPU without ticks gets no intervening
   observation, and a thread that never switches or gets a tick may never
   be reported. Adopted boot stacks are excluded (`thread.rs:463`).
   The PR body states each limitation and leaves the inference-stack guard
   unchanged. A named diagnostic is contingent on reaching the check and
   retaining enough intact state to report; F1 is a further dependency of
   this implementation, not a preventive guard.

7. **PASS — kill-switch structure and stated comparison method.** The
   module declarations, new per-CPU fields/accessors, three initialization
   statements, five switch checks and timer check are all removed under
   `kthread-stack-unchecked` (`sched/mod.rs:32`, `per_cpu.rs:47`,
   `thread.rs:360`, `:560`, `:658`, and the sites in items 2–3).
   Constructor allocation expressions remain the original ones. Scenario
   support is separately test-gated. The declared feature is
   `kernel/Cargo.toml:815`.

   Using main plus the feature declaration and enabling it on both sides
   is a suitable baseline for separating removal of this code from Cargo
   feature-induced code-generation ordering. Seat Q reports identical
   `.text`, `.rodata`, `.got`, with 75 `.data` words differing in panic
   location line numbers, at `dca89b41a`. I verified that the head's only
   subsequent change is the one-line module comment; there is no source
   behavior change. Those exact section comparisons and the interpretation
   of the 75 words are the seat's measurements, not independently repeated
   binary comparisons in this review.

8. **PASS — advertised check cost, in the stated product configuration.**
   Independently built `cargo xtask image-kernel-build` at the reviewed
   head and inspected the ELF with `objdump`. From the GS CPU lookup to
   the first preexisting tick-counter instruction, a nonzero intact floor
   executes **29 instructions**: six for lookup/address formation, three
   for floor load/zero handling, and four five-instruction SSE comparisons.
   Zero floor skips the comparisons. Each comparison reads one aligned
   16-byte canary word (`stack_canary_logic.rs:46`). Inspected
   `rotate_compute` code also contains the four comparisons and the four
   metadata stores in `per_cpu.rs:214` through `:219`. This is the stated
   incremental operation count, not the total scheduler cost; adopted
   outgoing threads skip comparisons. SSE use in the timer is after the
   stub's extended-state save (`timer.rs:287`, `:296`).

9. **PASS for detector/stack-selection coverage and the reported results;
   insufficient as an exhausted-stack recovery test.** The scenario
   descends, briefly sets RSP to floor+32, pushes twice into word 1 at
   floor+16..floor+32, then restores RSP and unwinds the recursion
   (`kernel/src/test_harness.rs:49248`, `:49267`). The timer leg then enables
   interrupts; the switch leg keeps them off and yields (`:49227`, `:49231`).
   The panic hook checks the named thread, damaged word and selected site,
   and requires its own RSP inside this CPU's timer stack (`:49312`,
   `:49318`); xtask independently requires the corresponding serial
   witnesses (`tools/xtask/src/main.rs:27308`). Undetected controls fail by
   name (`test_harness.rs:49218`, `:49235`).

   Seat Q reports both intended panics with `on_timer_stack=true`, and both
   failures with `kthread-stack-unchecked`. I did not run those QEMU cases.
   Stopping 16 bytes short of neighbouring heap storage is a sufficient,
   deterministic test of canary comparison, site selection, and emergency
   panic-stack selection. It is **not** sufficient evidence that the
   failure handoff works while RSP is still exhausted, or after neighbouring
   scheduler/allocator state is damaged: the recursion has unwound before
   detection. In particular, these passes do not close F1.

10. **PASS — required pitfall section present and its scoped claims hold.**
    The PR body's table was read against the named bank entries. The table
    does not establish item 4's stronger no-old-stack-read condition.

    | Row | Checked disposition |
    | --- | --- |
    | CP-74 | Correctly detection, not a guard or a stack-depth proof (`docs/concurrency-pitfalls.md:3519`; `stack_canary_logic.rs:12`). |
    | CP-115 / I-14(a) | No interrupt-side scheduler lock added (`stack_canary.rs:54`); CP-115's actual slow-work-under-remote-lock class (`docs/concurrency-pitfalls.md:160`) is avoided too. |
    | CP-108 / CP-79 | Local floor/name publication with IF off; no global policy or other-CPU consumer added (`per_cpu.rs:212`, `:225`). These are analogies to the bank's global-policy/capability traps, not a new capability census. |
    | CP-109 / CP-125 | No pre-panic print (`stack_canary.rs:131`); existing panic owner/routing preserved (`panic.rs:34`, `:49`). CP-125's accepted residual UART interleaving remains; intact output is not newly guaranteed (`docs/concurrency-pitfalls.md:5090`). |
    | CP-63 | Uses the owned stack allocation, not live RSP (`thread.rs:504`); running on the inference stack does not rebase the original allocation. |
    | CP-30 / CP-65 | Canary adds plain bytes, no destructor or new ownership to raw-freed frames (`stack_canary_logic.rs:37`; `thread.rs:302`). |
    | CP-38–41 | Timer Rust runs after state save and DF/AC/MXCSR setup in both variants (`timer.rs:134`, `:153`, `:268`, `:287`). The reported `irq_xmm_preserve` pass belongs to Seat Q. |
    | CP-29 / CP-27, marked N/A | No new bring-up allocation, lock or IPI. The new check starts disabled by floor zero (`per_cpu.rs:115`); existing scheduler initialization is unchanged. |

## Verification and delivery

Ran `cargo test -p kthread-stack-logic-tests --offline`: **7 passed**, none
failed or ignored. Ran `cargo xtask image-kernel-build`: **passed**, with
50 warnings; inspected the product timer, rotation and failure handoff
disassembly. Checked the exact head's comment-only delta and main's
docs-only drift. No full close-gate run was performed. QEMU scenarios,
kill-switch binary equality, broader workspace tests/clippy and the
regression scenario results quoted above are **Seat Q's evidence**; they
were not independently rerun. The QEMU executable was unavailable.

Delivery branch: `codex/kthread-stack-canary-janus`, from `origin/main`;
only this RETURN file is changed. No implementation change is proposed in
this branch. Resolve F1 or explicitly revise the no-read acceptance
condition before treating the review as clear to land.

Cleanup: removed `.review-1043` and its host-test/product-build output after `cargo clean`; pruned worktrees; no build output was created outside the worker folder.
