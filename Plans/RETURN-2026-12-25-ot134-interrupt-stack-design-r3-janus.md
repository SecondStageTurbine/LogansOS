<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1054 — OT-134 interrupt-stack design, third read

Janus, 2026-12-25. **Ready to build P0a/F0.** The split prerequisite and the
early fatal rung close relay 1049's build-order blockers. This is permission
to start those two rungs, not clearance of P0b's report or R0's page-fault
entry: their remaining design corrections are identified below.

Reviewed exactly `99f07708d2aeafb879cd4aeddee96c76f620a750` on
`claude/ot134-interrupt-stack-design`, including the requested note diff
`7c91b99aa..99f07708d`. Section 18 overrides the older protocols wherever it
changes them, including the decision-result storage. The other note changed
in that range is outside this review. RETURN base:
`b0256d88c316bf3513758d79d82f1262295bfd41` (`origin/main` when fetched).

`N:line` means `Plans/NOTE-2026-12-25-ot134-interrupt-stack.md` at the reviewed
commit. Kernel and xtask source references below also mean that commit,
not today's main: I verified these sources are unchanged from the note's
`a3c84cb64` baseline. Paths are repository-relative. The separately identified
depth-checker reference is from its own branch; it is not in this source tree.

## 1. P0a and P0b — split closed; P0b report gate needs the item 4 clarification

**P0a: closed as a design that can pass its own gate.** N:873–885 and N:977
remove the impossible assertion while retaining stage-only logging. Checked
all three wrappers at `kernel/src/sched/scheduler.rs:1266`, `:1291`, `:1331`
and their independent assembly primitives at
`kernel/src/arch/x86_64/context.rs:39`, `:59`, `:81` (XSAVE variants at
`:107`, `:139`, `:171`). The assembly switches stacks and returns through the
incoming continuation; it does not restore a CPU identity or RFLAGS.

The proposed handoff therefore balances: A interrupts T at depth 1; T's
wrapper retains 1 in T's continuation and clears A's word before switching
to U. U restores its own saved depth, or starts with 0 if new. If T resumes
on B, T restores 1 into **B's** word before its handler continues, and its
stub eventually decrements B to 0. A is untouched by that return. Exiting T
never restores its saved depth. The same argument works for a nested count,
not just a Boolean. Restoration must resolve the current CPU again, not keep
a pointer to A across the switch (`kernel/src/arch/x86_64/per_cpu.rs:155`,
`:169`). Keep IF off across the save/clear/switch/restore interval; existing
yield does so at `kernel/src/sched/scheduler.rs:1445`.

The legacy switches remain legitimate at this rung: timer
`kernel/src/arch/x86_64/timer.rs:415` reaches `on_tick`/yield at
`kernel/src/sched/scheduler.rs:1466`, `:1498`, `:1456`; IPI exit producers
remain at `kernel/src/arch/x86_64/idt.rs:1199`, `:1205`. No new assertion
halts them. The stage-only branch is `kernel/src/log/block_sink.rs:523`;
its writer at `:710` tries each lock once, and `StageOnly::write_str` at
`:637` copies or counts drops without flushing. Preserve the early-GS
protection at `:701`. This is precisely the log repair P0a can deliver
without claiming the final no-switch invariant. Its migration, yielded-peer,
kill and handler-log gates are appropriate; also observe a positive depth
inside the resumed handler, so an always-zero implementation cannot pass.

**P0b: closed for scheduling order.** N:887–905 converts both timer and IPI
exit producers before any hop, moves the one decision into the outermost
tail, lowers depth before switching/exiting, adds all three assertions, and
removes P0a's handoff in the same rung. Checked the timer's expiry/EOI/exit
ordering at `kernel/src/arch/x86_64/timer.rs:374`–`:415`, IPI ring-3 checks
at `kernel/src/arch/x86_64/idt.rs:1193`–`:1205`, and preemption-disable/defer
checks at `kernel/src/sched/scheduler.rs:1483`, `:1486`. Those checks and
the tick counters must retain their behavior. Exit before rotation avoids
acting on the new scheduler current (`kernel/src/sched/scheduler.rs:933`,
`:936`, `:950`). Inner arrivals only accumulate requests; every applicable
outer tail must consume them, including a device outer entry with a nested
timer. CLI continues through the actual switch.

N:895–899 closes the aggregate ABI concern: an entry-owned output slot on
the interrupted stack survives hop-back and migration. `SwitchParams` at
`kernel/src/sched/scheduler.rs:1257` has four machine words with XSAVE and
two without; it is not literally four pointers in every build. The bridge
must define both layouts, alignment and action tag. This supersedes 17.1's
register-only result wording. The three real-switch controls at N:902 are
correct. Ordinary scheduling can now pass independently; the static gate
still needs the precise reachability rule discussed in item 4.

## 2. F0 — ordering closed; 20 KiB is checkable with a complete account

N:907–922 and N:978 put F0 before P0b, R0, R1 and R4. This closes relay
1049's fatal-dependency failure. The four prohibitions are explicit: no
block I/O, allocation, lock wait or scheduling. I retraced
`kernel/src/panic.rs:72` to `kernel/src/log/block_sink.rs:658`, `:674`:
try-locking the sink does not prevent the subsequent device write. Skipping
that flush is necessary even when sink locks are free. Test fatal printing
at `kernel/src/arch/x86_64/idt.rs:826`, `:827` needs the same non-waiting
routing as product panic printing. A product-only fix does not pass F0.
Loss of this panic's durable copy remains explicit at N:682–683.

The capacity is concrete: `kernel/src/arch/x86_64/gdt.rs:20`, `:30`, `:93`,
`:101` allocate a 20,480-byte per-CPU DF stack and install its top. A finite,
closed fatal graph can be checked against it. **No bound has been measured
by this review, and a bound on the Rust entry alone is insufficient.** F0's
acceptance account must include the hardware frame, alignment, assembly
entry work, any cookie reservation, the classifier and all reporting/test
callees. For hardware DF that includes its 48-byte frame; for software PF
transfer it includes whatever frame/arguments the bridge copies onto DF.
The 16-byte cookie, if used there, also consumes capacity. Resolve every
indirect formatter/drop target or retain an unbounded result; a largest-frame
number or fill-scan high-water mark is not this upper bound.

There is usable checker machinery, but it is a tooling prerequisite rather
than a file on the reviewed tree: at `b6ed30ed2` on
`claude/ot129-pq-2b-3a`, `tools/xtask/src/stack_depth.rs:1096` implements
`Graph::bound`, and `:1124` refuses unresolved indirect transfers. Arrange
that checker/account gate with F0; do not defer its first proof until R5.

The 20 KiB comparison proves a report on a fresh DF/MC stack. It does not
give an arbitrary panic on a partly consumed thread, IRQ or timer stack
20 KiB of remaining space. Charge the live prefix on such routes, or use a
specified emergency transition. N:920's unusable-stack limit must remain;
F0 is not a universal stack-overflow recovery proof. Held serial/sink/driver
lock witnesses, including free sink locks with a held driver lock, directly
test the old failure. These are implementation acceptance obligations, not
a reason to postpone building F0.

## 3. Guard faults — accept the emergency-stack approach; entry contract partly open

**The reporting-space remedy is accepted over a numerical reserve.** N:930–945
provides a separate stack before software consumes any more of the damaged
stack. The existing hardware route is installed at
`kernel/src/arch/x86_64/idt.rs:297`; the ordinary PF entry currently pushes
flags at `:182`, so its new dispatch must precede that instruction, not just
precede the Rust call at `:212`. The error-code frame at `:115`–`:125` puts
saved CS at entry RSP+16. A CS test reads the already delivered frame; CR2
can be read into a register without growing the stack. This is a feasible
entry design, covering the timer-copy fault at
`kernel/src/arch/x86_64/timer.rs:239` as well as low/high guards.

**Open C, narrowed: specify the pre-match and post-match contracts.** N:938's
“nothing is preserved” is valid after the fatal match, not a justification
for arbitrary scratch clobbers during the test. The same PF entry has a
returning user-copy fixup at `kernel/src/arch/x86_64/idt.rs:185`–`:206`.
Concrete counterexample to an unrestricted clobber rule: a normal registered
user-copy fault enters with RCX holding the remaining byte count; a new
range test borrows RCX, finds no IRQ-range match, then falls through to the
existing fixup. `kernel/src/arch/x86_64/user_copy.rs:39` returns the damaged
count. The futex load shares that fixup (`:45`–`:48`). This is a design
counterexample, not a claim that such new assembly exists. Specify scratch
registers whose values are dead on every returning fixup, or preserve them
without a pre-transition stack push; preserve the saved return frame and
RCX. Include the existing user-copy/futex fixup regressions in R0's gate.

Also name the stack-selection mechanism before calling this a complete
entry sequence. “This CPU” cannot be inferred from the CPU whose guard CR2
hit; accesses can target another CPU's range. A GS-based lookup needs an
explicit valid-GS precondition or repair. Today's lookup reads GS at
`kernel/src/arch/x86_64/per_cpu.rs:159`, and the note itself identifies
CPL0/user-GS windows at N:314–315. The current TSS/IST storage is available
at `kernel/src/arch/x86_64/gdt.rs:93`–`:105`, but its Rust helpers are not
a no-call entry bridge. Record the actual trusted lookup, preserve CR2 and
the original frame reference/values, load an aligned emergency top, then
clear DF/AC and enter the classifier. The current flag-clearing sequence
(`kernel/src/arch/x86_64/idt.rs:145`) belongs **after** the transfer on this
leg. The unspecified lookup is an implementation note, not an allegation
that the four ordinary guard cases necessarily arrive with wrong GS.

N:937's “mapped page never faults” is too broad: mapping alone does not
exclude a protection or instruction-fetch fault. Route all range matches
to the emergency stack as promised, but classify actual low/high guards
from the mapping layout; a hit in the mapped body needs a distinct fatal
label, not a fabricated guard identity. Keep ring-3 faults on their existing
containment path. The frame-fits/report-does-not witness at N:947 is right;
pair its negative control with observation of the transition and DF-stack
RSP, since absence of a name alone does not prove which route ran.

Thus the old lack of reporting space is solved in principle. Amend the
entry contract before R0; a numerical reserve is not required instead.
No recovery is promised for same-stack fatal recursion or a broken DF
stack. The corrected distinction between failed DF delivery and a later
ordinary handler fault is sound.

## 4. Body clearance — Open B closed; blanket instruction gate needs qualification

N:953–959 closes relay 1049's unresolved-indirect-call hole: targets or a
reviewed invariant are required before a body is enabled; mere disclosure
cannot clear it. The body/tail split is also correct. Runtime assertions
remain necessary but cannot undo a prior IF change or scheduler mutation.

N:960–966 covers the requested forbidden families. For the implementer's
literal manifest, the baseline names are:

- `switch_context`, `switch_context_with_release1`,
  `switch_context_with_release2` (`kernel/src/sched/scheduler.rs:1266`,
  `:1331`, `:1291`) and the corresponding `context_switch*` primitives
  (`kernel/src/arch/x86_64/context.rs:39`, `:81`, `:59`).
- `yield_now`, `yield_now_recording`, `exit`, `block_current_into`,
  `block_current_into_with_guard`, `block_current_with_token_and_guard`,
  `try_block_current_with_token_and_guard`
  (`kernel/src/sched/scheduler.rs:1435`, `:1445`, `:2539`, `:2764`,
  `:2821`, `:2888`, `:2956`).
- `rotate`, `rotate_compute` and scheduler-current publication, not merely
  the later switch (`kernel/src/sched/scheduler.rs:999`, `:884`, `:933`).
- `with_interrupts_enabled`, `enable_interrupts`,
  `enable_interrupts_and_halt` (`kernel/src/arch/x86_64/mod.rs:522`,
  `:476`, `:496`), plus machine instructions that can restore/set IF after
  inlining, including STI and POPF/POPFQ. Approved stub IRET belongs outside
  this body window, not in a global opcode exemption.

The one **log** exemption is well scoped at N:967–971:
`kernel/src/log/block_sink.rs:523` selects `write_fmt_staged` and returns
at `:525` for nonzero IRQ depth. Only the non-staging successor is pruned;
formatting targets in the staging writer (`:723`) still need audit. Neither
`panic_flush` (`:658`) nor direct `flush` (`:761`) is exempted.

**Open gate-definition issue:** “any STI” in the body machine-code graph
also rejects existing conditional IF restorers even when they cannot enable
IF in that context. Concrete ordinary path: a timer expires a futex waiter
(`kernel/src/arch/x86_64/timer.rs:387` →
`kernel/src/sched/futex.rs:369`, `:381`, `:401`); the IRQ-safe guard records
IF=0 at `kernel/src/sync/irqsafe_mutex.rs:46` and its drop has a conditional
`enable_interrupts` at `:134`–`:135`. A context-insensitive traversal sees
that forbidden successor although this invocation does not execute it.
I2C-HID's wake also enters `without_interrupts`
(`kernel/src/drivers/i2c_hid/touchpad.rs:1096` →
`kernel/src/sched/scheduler.rs:3181` → `kernel/src/arch/x86_64/mod.rs:560`).

Specify whether clearance proves executable IF-restoring paths under an
IF=0 entry invariant, recording each justified branch exclusion, or requires
IRQ-specific bodies with no such instructions at all. Do not silently
whitelist every guard/drop/helper. The staging branch can remain the sole
**log** exemption; a separate IF-restoration proof must be explicit. A
negative witness must exercise an actual IF-enabling path. This is an
over-rejection problem in the written gate, not a demonstrated runtime IF
violation. I have not built either generation to claim which sites survive
optimization. Until the policy is specified, P0b's literal report gate is
not established as independently passable.

## 5. Rung order — dependencies closed; later gates retain the above obligations

N:975–984 is a valid dependency graph in the requested displayed order:

| Rung | Dependencies and assessment |
|---|---|
| P0a | None; count handoff and stage-only logging, with no assertion. Its tests exercise the legacy switches it still permits. |
| F0 | No kernel-rung dependency; supply its checker/account tooling with its gate. Held-lock/no-write witnesses precede use by later rungs. |
| P0b | P0a + F0; request/tail conversion and assertion arrive together. Resolve item 4's gate definition. |
| R0 | F0; allocation/classification and no hop. It need not depend on P0b or P0a. Resolve item 3's entry contract and fixup regressions. |
| R1 | P0b + R0 + individual body clearance. Ownership, guards, canary, early fallback and depth-cap witnesses belong here. |
| R2 | R1; timer hop and per-CPU scratch repair. Measure outer decision and deepest nesting; run migration/active-inference-stack checks. |
| R4 | F0; MC-specific stack/cookie/GS entry can proceed independently of R0–R2. It no longer owns the common fatal repair. |
| R5 | R2 + R4; both accounts and both code generations; measured size acceptance is not an upper bound on every body. |

This closes relay 1049's enable-before-conversion and fatal-after-first-use
problems. Source reasons are the legacy switching/exit producers in item 1,
the fatal printers in item 2 and the pre-push PF path in item 3. The exact
switch/exit continuation still belongs to the interrupted stack. The
kill-switch equality requirement remains **every rung**, including F0
(N:777–779), even when the shortened table does not repeat it. Existing
concurrency regressions remain required by N:827–828.

## 6. Section 18.6 — smaller relay-1049 corrections closed

- **Nesting boundary, N:988–989:** four bodies admitted, fifth refused before
  its body, through F0. This closes the missing edge witness. Account the
  fifth entry's fixed saves too; refusing its body does not erase hardware
  or stub pushes (`kernel/src/arch/x86_64/idt.rs:528`,
  `kernel/src/arch/x86_64/timer.rs:252`).
- **STOP, N:990–992:** depth need not be raised for a terminal park; preserve
  a pre-existing outer depth. `kernel/src/arch/x86_64/cpu_stop.rs:131`,
  `:170` include CPU lookup at `:171`; test-only returning legs at `:135`,
  `:142` remain exceptions. The quoted 495 B is Seat Q's measurement.
- **Syscall-exit test, N:993–994:** explicit exclusion from both universal
  claims is correct. Its frame calculation and wrong-GS limitation are at
  `kernel/src/test_harness.rs:12454`, `:12463`; installation is
  `kernel/src/arch/x86_64/idt.rs:350`.
- **MC, N:995–1000:** reject a bad cookie without dereferencing it or entering
  GS-dependent Rust; keep DF/AC clearing; use WRMSR. With a 16-byte reserved
  cookie above an aligned TSS top, MC's five-word frame gives +40/+48 and
  DF's extra error code gives +48/+56. Observe the cookie inside the terminal
  hook. Checked current frame/flag setup at
  `kernel/src/arch/x86_64/idt.rs:115`, `:145`, and aligned static stacks at
  `kernel/src/arch/x86_64/gdt.rs:30`, `:39`. Applying this to DF must be an
  explicit entry change, not an assumption that today's DF already has it.
- **References, N:1001–1004:** verified release1/release2 at
  `kernel/src/sched/scheduler.rs:1331`/`:1291`, append/writer at
  `kernel/src/log/block_sink.rs:215`/`:561`, and all four stage-only call
  sites at `kernel/src/ai/admission.rs:667` and
  `kernel/src/sched/process.rs:5741`, `:5761`, `:5854`. AHCI/NVMe installation
  is unconditional at `kernel/src/arch/x86_64/idt.rs:321`, `:323`.
- **Candidate log edges, N:1005–1010:** confirmed the source chain from
  `kernel/src/drivers/i2c_hid/touchpad.rs:1096` to
  `kernel/src/sched/scheduler.rs:3190`, and rotation's call at `:978`, both
  reaching the ring-full panic at `:787`. This does not identify the exact
  generated paths from Seat Q's earlier two builds. Keeping that attribution
  open for R5 is honest; service-thread I/O is not handler I/O.
- **Census, N:1011–1014:** reproduced the feature closure from
  `kernel/Cargo.toml:81`, `:287` and product roots at
  `tools/xtask/src/main.rs:9893`, against installations at
  `kernel/src/arch/x86_64/idt.rs:272`–`:350`: 24 default entries; product adds
  STOP, xHCI, PS/2 and I2C-HID for 28. These are source counts, not a new
  measured-kernel census. Optional HDA, virtio and test entries remain listed.

## Prior art and verification

The required survey, licence/read dates and traps are present at N:279–322,
with corrections at N:834–843; the concurrency pitfall table and amendments
are at N:376–403 and N:819–832. Re-read the pinned sources on 2026-12-25:
[Linux irq_stack.h](https://raw.githubusercontent.com/torvalds/linux/a79543c10b20/arch/x86/include/asm/irq_stack.h)
supports save-pointer and reservation ordering;
[irq_64.c](https://raw.githubusercontent.com/torvalds/linux/a79543c10b20/arch/x86/kernel/irq_64.c)
has guarded VMAP and unguarded alternatives. Both state GPL-2.0.
[FreeBSD machdep.c](https://raw.githubusercontent.com/freebsd/freebsd-src/0878c90ddbf8/sys/amd64/amd64/machdep.c)
reserves metadata above the IST pointer and states BSD-4-Clause;
[exception.S](https://raw.githubusercontent.com/freebsd/freebsd-src/0878c90ddbf8/sys/amd64/amd64/exception.S)
contains the kernel MC GS-base write and three-clause BSD terms. No code is
copied. The corrected claims hold.

Checked [Intel SDM Volume 3A, 253668-093US, September 2026](https://cdrdv2-public.intel.com/929359/253668-093-sdm-vol-3a.pdf),
sections 7.14.2–7.14.5 and the double-fault discussion, retrieved 2026-12-25:
eight-byte frame words, unconditional saved SS:RSP, pre-push alignment and
IST stack selection support the layout above. Failed DF delivery enters
shutdown; not every subsequent exception taken during handler execution is
such a delivery failure. These are legacy IDT rules, not FRED.

Ran fetch, dispatch/queue reads, exact-commit diffs and direct source reads,
symbol searches, feature-closure reproduction, prior-art retrieval and
RETURN whitespace/scope checks. Semantic search was unavailable; direct
reads were used. No kernel code changed. No build, QEMU, host tests,
close gate, depth-checker execution or disk reclaim ran. Numerical codegen
and scenario results quoted from the design remain Seat Q's, not mine.

**Disposition: ready to build P0a/F0.** Do not advance P0b on an unexplained
blanket opcode report, or R0 on an unspecified pre-match register/stack
selection contract. Resolve those before their respective gates; include
F0's complete entry-to-report bound before any dependent named halt lands.

Cleanup: no throwaway checkout/worktree, build output or temporary file was created for this relay; nothing removed; pre-existing worktrees left untouched.
