<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1049 — OT-134 interrupt-stack design recheck

Janus, 2026-12-25. **Changes needed first.** The final nested-decision protocol,
ownership/layout, wrapper coverage, census and residual qualifications are much
improved. The proposed prerequisite P0 cannot pass its own gate: it counts the
existing timer/IPI bodies as interrupt context and asserts at their switches,
but leaves their legitimate scheduling/exit conversions until R1/R2. The fatal
chain is also needed before the rungs that first exercise it, and the ordinary
guard-page fault still needs a reporting-space contract.

Reviewed the note at exactly `7c91b99aa05bde01c0b913342d9e8ab1e1e52b7e`, including
the file diff `a01992cb8..7c91b99aa`, with section 17 authoritative. The fetched
design branch tip was `5352598f4`; that later note is not the reviewed revision.
The RETURN starts from fetched main `f9cab198240475645b0b60babc5ca971923c6f4f`.
`N:line` means the requested note. Source paths/lines below mean that main;
the IDT, timer, scheduler, logging, panic and bring-up sources cited here are
unchanged from the note's stated `a3c84cb64` baseline. Short source filenames
refer to their unique files under `kernel/src`, unless otherwise qualified.

I fetched, read the dispatch and relay line, compared the amendment, read the
entry/exception assembly and the relevant scheduler, device, logging, panic,
TSS and boot paths, and expanded the Cargo feature graph for the IDT census.
Semantic search was unavailable; direct reads and exact-symbol searches were used.
I retrieved the pinned Linux/FreeBSD prior art and Intel's SDM as described below.
No code, build, QEMU, close gate, host test or disk reclaim ran. All generated
depth graphs, frame measurements and scenario outcomes in the note remain Seat
Q's reports. Listing a proposed discriminator below does not claim it passed.

## 1. F1 / section 17.1 — closed for the final protocol

Checked N:545–578 against `scheduler.rs:884`, `:933`, `:936`, `:950`, `:999`
and the current entry frames in `arch/x86_64/idt.rs:528` and `timer.rs:208`.
The original failure is closed: the inner body returns only request bits, ORs
them into the CPU's pending word, and performs no rotation or exit query. The
outermost body finishes, executes CLI, folds/clears pending, and makes exactly
one decision. Its result survives hop-back in stub-owned registers. IF stays
clear until the actual switch; scheduler identity cannot be changed by a nested
maskable arrival in that interval. NMI/MC can still arrive despite CLI; their
specified terminal paths do not consume or overwrite the decision.

The count and per-entry ownership are distinct and correct. Every counted
returning entry must decrement exactly once; only the hopping owner pops the
saved RSP, checks that stack's canary and consumes an action. A nested entry
does not clear the outer reservation. Raising the count before loading RSP,
and lowering it after restoring RSP, conservatively reserve the stack during
both IF-off transitions. Early fallback does not access action data.

For aligned mapped end E, saved RSP at E-8 and padding at E-16 leave RSP
16-aligned before CALL; the callee enters at 8 modulo 16. Adding 8 then
`pop rsp` restores the saved pointer without touching the upper guard. This
closes the requested layout ambiguity. Include the decision call as well as
the body call in the stack accounts. The register-return contract needs an
explicit assembly/ABI bridge when implemented: the four-pointer XSAVE
`SwitchParams` (`scheduler.rs:1257`) must not accidentally become an ordinary
SysV aggregate return through storage on the old IRQ stack. That is an
implementation obligation of N:560–562, not evidence of an existing bad ABI.

Preserve the original ring-3 eligibility of exit checks and select exit before
rotating to another current thread. The note's alternative results, exit or
SwitchParams, must remain mutually exclusive. An exit after rotating would
target the new scheduler current instead of the interrupted thread.

## 2. F2 / section 17.2 — open as a sufficient prerequisite

**The ordinary logging repair is closed as a design.** I retraced
`drivers/block/virtio_blk.rs:1096` → `drivers/console/serial.rs:735` →
`log/block_sink.rs:515`, `:561`, `:792`, `:215`, `:243` → block write →
`virtio_blk.rs:810`/`:815` or `:921`. Making nonzero depth select
`write_fmt_staged` (`block_sink.rs:710`) prevents that append from flushing;
the stage-only writer (`:637`) only copies available bytes and counts drops.
Later `flush_pending` (`:730`) is appropriate in normal context. Preserve the
existing early-boot protection against reading GS before it is initialized
(`on_stage_only_cpu`, `:705`) when adding the depth test.

**Open A — P0's blanket no-switch gate includes intentional current switches.**
N:594–605 and the P0 row at N:628 leave today's stubs/bodies in place, while
request conversion is assigned to R1/R2. Concrete ordinary sequence: P0's
timer entry raises depth to 1; a runnable peer exists and preemption is not
disabled/deferred; `timer.rs:415` calls `on_tick`, `scheduler.rs:1498` calls
`yield_now_recording`, `:1447` rotates and publishes the next identity, then
`:1456` reaches the new depth-zero assertion. Boot panics instead of preempting.
Alternatively a ring-3 force-killed thread receives the reschedule IPI:
`idt.rs:1205` → `scheduler.rs:2006` → `exit` → release1 at `:2607`, again
at depth 1. Neither is the accidental handler-I/O escape P0 intends to forbid.
Not counting the timer is not a solution once a counted, hopping device entry
can be interrupted by an unconverted timer; it would then rotate/switch below
the device body without noticing its IRQ-stack ownership.

Move the timer/IPI request and outermost-tail protocol into the no-hop P0
conversion, preserving existing preemption/exit behavior there. R1/R2 can then
add their respective hops and the timer scratch repair. The tail decrements
depth at the specified boundary before a switch. Describe the no-stack early
phase separately. A different staged plan is acceptable only if it explicitly
proves both ordinary legacy scheduling and nested behavior at every rung.

**The forbidden set is directionally right but is not yet an exhaustive gate.**
The three guarded wrappers cover all direct assembly-switch calls I found in
the source. Also name the three raw `arch::x86_64::context::context_switch*`
primitives, so a new direct call cannot bypass the wrappers. Spell out
`try_block_current_with_token_and_guard` (`scheduler.rs:2956`), rather than
depending on an unspecified `block_current*` name pattern. Cover inline
`enable_interrupts` (`arch/x86_64/mod.rs:476`), `enable_interrupts_and_halt`
(`:496`), underlying STI/enable primitives, and IF-restoring inline assembly
or guards. A machine-code graph must recognize the instructions when inlining
removes the helper's symbol. Expected stub IRET and the approved scheduling
tail need explicit treatment, rather than being treated as a forbidden body.

In particular, the report must distinguish the non-scheduling body window from
the approved tail: even the final installed timer entry intentionally reaches
a switch, and its decision intentionally reaches `rotate`. A blanket
"no installed entry reaches the set" (N:747) would fail the correct final
design too. For the body-window audit, include scheduler-current mutation
(`rotate`/`rotate_compute` and their identity/address-space preparation), not
just the eventual stack switch; F1 demonstrated why that distinction matters.
The report also needs a stated context-sensitive rule for stage-only logging:
a plain direct-call traversal still follows the non-stage branch of
`block_sink::write_fmt` to flush/I/O, even when the runtime depth predicate
always selects staging for this entry. Record the enforcing branch and its
invariant; do not hide every log edge with a blanket exemption.

**Open B — listing an unfollowed indirect call is disclosure, not clearance.**
N:603–605 correctly calls it remaining manual work; N:747–748 must require
completion/sign-off of that work before enabling each affected body, with
targets or an explicit invariant for every site. Concrete bypass of an
otherwise clean direct graph: an IRQ-reachable driver-table/formatter/drop
callback calls the inline enable primitive, then yields. The graph stops at
the indirect call and prints no reachable forbidden symbol; the wrapper can
stop a later switch, but cannot undo the IF change or scheduler mutation.
Require the unresolved site to block clearance, and retain runtime guards.
This is a counterexample to the proposed proof rule, not a claim that I found
that callback in a shipping handler. The two unnamed graph chains in 17.10
remain notes, not invented failures.

With all actual assembly switches guarded and a terminal, safe assertion
failure path, the runtime assertion enforces no actual switch at nonzero
depth. Stage-only logging repairs the known legitimate escape. Those facts
alone do not prove normal completion, IF preservation, or absence of premature
scheduler identity changes. P0 needs the scope and sequencing above and the
fatal dependency in item 6 to serve as the claimed prerequisite.

## 3. F3 / section 17.3 — closed, with reversed references corrected

N:617–622 puts an assertion at the top of all three wrappers, in every enabled
build, and preserves exit as exit after hop-back. The source really has three
independent primitives. Correct N:614–616 as follows:

| Wrapper | Correct source line | Representative caller |
|---|---|---|
| `switch_context` | `sched/scheduler.rs:1266` | timer/yield at `:1456` |
| `switch_context_with_release1` | `sched/scheduler.rs:1331` | exit at `:2607` |
| `switch_context_with_release2` | `sched/scheduler.rs:1291` | blocking at `:2881`, `:2942`, `:3021` |

The amendment swaps release1 and release2's definition lines. My relay 1045
already listed the three lines without naming that mapping clearly enough.
Controls must force a nonempty ready queue/real park and reach each wrapper,
not pass because yield is a no-op. Exit's scheduler lock/zombie publication
stays as `scheduler.rs:2547`–`:2607` specifies: release only on the new stack.
The P0 ordering problem is item 2, not a remaining missing-wrapper problem.

## 4. F4 / section 17.4 — partly closed; independent-rung claim open

R1 now converts both IPI exits at `idt.rs:1199` and `:1205` when it enables
their hop. R2 similarly converts both timer exits at `timer.rs:409` and `:413`.
That closes the original enable-before-exit-conversion mistake. Removing R3
is correct. R5's two-account/high-water gate and R4's independent MC stack
are reasonable divisions of work.

The P0 → R0 → R1 → R2 order is still blocked by Open A's ordinary tick/IPI
sequence. There is a second dependency error: N:632 places the common fatal
chain in R4, but P0 already introduces assertion panics and R1 introduces
guard/canary/nesting halts. Concrete R1-before-R4 sequence: an IRQ body
overflows into the low guard while its interrupted context owns the serial
lock; the guard classifier reaches today's test fatal printer (`idt.rs:826`)
and waits for that same lock forever. Product panic handling can instead
enter `panic_flush` and block I/O. An independent later R4 cannot make that
earlier rung safe. Move the common emergency-report/skip-flush work ahead of
its first P0 use, and the guard-report space contract ahead of R1. Keep the
MC-specific stack/cookie/entry as R4 if desired. No hop is needed in R0.

## 5. Section 17.5 — census closed; installation wording corrected

Checked every installation in `arch/x86_64/idt.rs:270`–`:353`, not just macro
instances. There are 18 installed exception/NMI/MC entries, of which 15 are
the synchronous faults counted separately by Seat Q. Six unconditional
maskable entries add timer, TLB IPI, reschedule IPI, AHCI, NVMe and spurious:
24 total in the default dev feature closure. Expanding the image roots in
`tools/xtask/src/main.rs:9893` through `kernel/Cargo.toml` adds STOP, xHCI,
PS/2 and I2C-HID: 28 total. These are source/feature counts I reproduced,
not a new generated-kernel census measurement.

The optional union also includes virtio-blk, virtio-accel, HDA and the two test
entries. The previously missing rows are now accounted for. HDA is installed
at `idt.rs:343`; its body (`drivers/audio/hda.rs:886`–`:918`) masks/acks and
uses atomics, with no lock or scheduling call. The syscall-exit test is at
`idt.rs:350`; its shim really computes the frame from RBP at
`test_harness.rs:12454`–`:12459`. Explicitly retaining its old stub in this
special feature avoids introducing a new GS read ahead of its deliberate
wrong-GS control. Exclude it explicitly from universal hop/depth guarantees.

STOP at `idt.rs:304` uses the exception shim and is correctly exempt as a
terminal park, not a scheduler context switch. `cpu_stop.rs:131` EOIs, then
`:170` resolves CPU identity and parks in CLI/HLT; preserve the test-only return
branches at `:135`–`:146`. A terminal stop may retain a pre-existing outer
depth; an ordinary STOP from depth zero need not make it nonzero. Thus
"never lowers depth" is terminal disposition, not proof it increments depth.
Its bound must include CPU-ID lookup, not just the EOI and HLT instructions.

N:646's grouped "by driver feature" is inaccurate for AHCI/NVMe: both are
unconditionally installed at `idt.rs:321`/`:323`. The other drivers' gates
are precisely the cfgs beside their installations. The test and STOP
exceptions are acceptable stated exceptions, not missing census entries.

## 6. Section 17.6 — four-way classification closed; reporting guarantee open

The four distinctions are correct: low-guard RSP preventing #PF delivery
escalates to #DF/IST0; a far access into the low guard with a usable RSP is
ordinary #PF; so is a high-guard access; and a timer copy can fault with RSP
still on IST2 (`timer.rs:239`–`:243`, XSAVE variant). Classifying CR2 against
all CPUs' guard extents in both handlers covers these cases; the canary only
detects a subset of writes later. Existing inference classification is at
`idt.rs:1128`–`:1131`. A 1 MiB extent contains the stated largest frame gap,
but does not protect against arbitrary stack-pointer corruption.

The no-block-I/O/allocation/lock-wait/scheduling rules at N:674–681 are the
right fatal-chain contract, including no normal `panic_flush`. Explicit loss
of the durable copy of this panic is honest. Screen/serial reporting remains
best effort if hardware or that reporting stack is itself unusable. Correct
N:676: test `fatal_kernel_trap` prints at `idt.rs:826`/`:827`, then invokes
`unexpected_trap`/debug-exit (`test_harness.rs:7483`) or halts; it does not
generally "print before it panics". The lock-wait defect remains real.

**Open C — fitting the hardware frame does not reserve space for reporting.**
N:665 says page_fault runs if its frame fits, but neither N:674 nor 17.8
reserves a numerical emergency margin or supplies a separate emergency-stack
hop for ordinary #PF. Concrete sequence: an IRQ is deeply nested and its RSP
is 64 bytes above the mapped floor; a far local access hits the low guard.
The 48-byte hardware frame fits. `page_fault_shim` (`idt.rs:180`) and its
CALL/body then need further stack; that can fault before the CR2 classifier
or named report runs. A #DF report may salvage it, but this is not the promised
ordinary-#PF path. Even with more room for the shim, an unbounded "small"
formatting/console chain can consume the remainder and fault again.

Specify a verified reporting reserve/check or a bounded assembly transition
to an emergency stack, including timer-copy faults and held-lock cases.
Alternatively state the limited #PF→#DF fallback guarantee precisely and
prove/test that fallback with the safe #DF chain. Tie this to R0's classifier
design and R1's first use. The existing static 20 KiB #DF stack remains an
accepted unguarded limitation. N:681 is too absolute about a second fault:
failed #DF delivery causes shutdown/triple fault; not every later ordinary
fault during a #DF handler does so immediately.

The R4-only fatal dependency is open separately in item 4. For example, P0's
wrapper control can panic with sink locks free and an allocator/driver lock
held by the interrupted context: `panic.rs:72` → `block_sink.rs:674` still
enters a write. The stage-only normal-log test does not cover that flush.

## 7. Section 17.7 — MC design closed, with entry obligations

N:685–698 specifies the right metadata position and ordering. With TSS RSP
T=end-16, the 16-byte cookie occupies [T,T+16); the five-word MC frame is
below T, leaving cookie addresses entry-RSP+40 and +48. No GS-dependent CPU
lookup or alignment guess is needed. An unconditional write of IA32_GS_BASE
from the verified cookie before Rust handles kernel entry, user entry and
the CPL0/user-GS SYSCALL windows alike. Use a real GS-base write such as WRMSR,
not a saved-CS guess or a requirement for optional FSGSBASE enablement.

The remainder is only the fatal chain; never dereference interrupted RSP or
assume correct GS authorizes block I/O. Invalid-cookie handling must halt
without using the rejected pointer or entering GS-dependent Rust. Preserve
the current exception entry's DF/AC clearing (`idt.rs:145`–`:147`) before
Rust; replacing the shim must not lose that rule. The known cookie offsets
are entry offsets before software pushes. If the idea is later applied to
#DF, its hardware error code shifts the analogous offsets to +48/+56.
NMI GS repair remains explicitly separate; common fatal routing must not
introduce a new depth/CPU GS read on its uncorrected entry.

Independently checked the legacy-IDT rules in
[Intel SDM Vol. 3A, 253668-093US, September 2026](https://cdrdv2-public.intel.com/929359/253668-093-sdm-vol-3a.pdf),
sections 7.14.2, 7.14.4 and 7.14.5, retrieved 2026-12-25. Five 8-byte frame
words are pushed, plus an error code only on applicable hardware exceptions;
RSP is aligned before pushes. IST loads its selected TSS pointer regardless
of CPL and does not advance that pointer for software nesting. Those facts
support the cookie arithmetic and the same-slot overwrite warning. API
index 3 means hardware IST=4. These are IDT rules, not FRED. The MC test is
software INT routing, not an MCA recovery test; CR4.MCE and damaged memory
remain the note's stated limitations.

## 8. Section 17.8 — bring-up/resume/size closed as design requirements

Checked publication initialization under IF=0; BSP's real early interval at
`main.rs:776` before `:824`; AP launch at `smp.rs:241`, both per-CPU setup
calls (`smp.rs:343`, `arch/x86_64/mod.rs:453`) and first AP STI at
`scheduler.rs:497`. Map all new AP ranges before launching the first AP,
preserve the words through GS reinitialization, and assert after GS is valid
but before publishing readiness/interrupt admission. Rejection must feed
the existing rejection counter, not merely halt silently. Existing AP slab
and scheduler allocations and CP-29 serialization remain.

Pre-publication fallback is now explicitly exempt from the fixed-arrival
claim. Resume requires normal-context quiescence and zero depth, not IF=1;
terminal STOP CPUs are separately classified. No existing S3 path was found.
These close the prior absolute boot/resume claims without pretending resume
has been tested.

64 KiB is properly provisional, with pointer/padding, canary and nested saves
deducted; fill scans after R1 and R2 in both generations over the full gate
tier, revisiting the size above half usable space, are evidence rather than
a bound. Include the outer decision and worst nesting in those workloads.
The cap permits four levels; reject the fifth before another body starts,
through the same safe emergency chain. Add a depth-4/depth-5 control to
17.9; otherwise a test that only nests once does not exercise the new cap.
This is a missing acceptance witness, not evidence that five levels are
currently implemented. Open C still applies to available reporting space.

## 9. Section 17.9 — disposition of all fifteen added discriminators

| Item | Review of the proposed discriminator |
|---|---|
| 1 nested identity | Closed for the specified final protocol: identity, CR3, TSS, exactly-once pending consumption and IF-off tail address F1. Exercise inner request and no-request paths. |
| 2 ownership | Closed as a branch witness. Every returning counted entry still decrements its own level; "does not clear" means does not clear the outer reservation. |
| 3 wrappers | Closed coverage; force three actual wrapper calls in isolated controls. Depends on the safe fatal path, not ordinary passing boots. |
| 4 handler log I/O | Closed for the known escape: stage buffer pressure, device-write and IF/switch instrumentation, plus kill-switch control. Include same-device I/O-gate contention from relay 1045. |
| 5 forbidden report | Open B: body/tail scope and manually discharged indirect calls are required. A printed unresolved list is not a passing proof. Open A prevents its current P0 gate. |
| 6 guards/held locks | Correct expanded matrix, but Open C leaves the low-space #PF outcome unspecified. Add the frame-fits/reporter-does-not case. |
| 7 MC cookie | Closed as routing/layout witness. Since MC never returns, observe cookie equality inside the fatal test hook or debugger; do not return to inspect it "afterwards". |
| 8 wrong-GS full chain | Closed as planned whole-chain witness with installed sink, staged bytes and free/held locks. Keep no-block-write instrumentation. |
| 9 four exits | Closed; distinct timer/IPI × retire/force-kill witnesses, action, zero depth and thread-stack exit, preserving release1. |
| 10 migration | Closed; sample the resumed epilogue on CPU B and ensure it never clears CPU A's state. |
| 11 inference active stack | Closed; the owned active stack is the right address range, and no continuation points into an IRQ stack. |
| 12 canary | Closed; observable write without guard access must stop through the safe fatal route. |
| 13 early phase | Closed; inject an actual pre-publication entry and check no action-data access, separately from post-publication fallback counts. |
| 14 syscall force-kill | Closed; verify owned references/guards are released at the syscall boundary, not raw-reaped while merely Ready. |
| 15 text equality | Closed requirement at every rung, including P0, both extended-state variants and timer scratch/cookie/fatal changes absent under `interrupt-stack-off`. Pin the baseline, compiler, feature set and build identity. |

Retain section 11's regressions. Add four-level success/fifth-level named-halt
coverage and transition-boundary checks to the relevant rung gate. Resume is
correctly listed as an unimplemented obligation. The above are test-plan
judgments; none is a newly executed scenario result.

## 10. Section 17.10 — residual correction closed; two edges remain notes

N:782–814 withdraws both false conclusions: numerical boundedness for every
interrupted-stack path and an empty recorded list. The split accounts are
correct. Ordinary no-action arrivals can have a fixed, remeasured interrupted
save account; preemption adds its post-hop switch path. Ring-3 exit still adds
an unbounded exit chain below the saved frame; early BSP fallback runs the
whole body; terminal STOP and fatal paths require their own classifications.
The interrupted stack still needs pre-hop room. IRQ-stack guarded placement
and high-water evidence do not supply numerical bounds or bound time spent
waiting/spinning. Keep those exceptions visible to strict checking.

The two expressly unnamed generated-graph edges at N:804 and N:806 are
**unverified notes, not failures**. Source confirms no successful-rotation
call to `reap`, and touchpad's ISR does not directly print. It does call
`wake_thread_token` (`touchpad.rs:1096`); that can reach
`push_ready_locked_or_panic` (`scheduler.rs:3190`), whose ring-full branch
panics at `:787`, leading to the generic panic printer/log. Likewise
`rotate_compute:978` reaches that helper. These are concrete exceptional
log edges, not proof of Seat Q's specific reaper/allocator graph chain.
Keep the claims qualified and emit the exact artifact-specific edges when
the checker work supplies them. Do not rename service-thread I/O as ISR work.

Further reference corrections from section 17: `block_sink.rs:214` is blank;
`append` begins at `:215`, and the writer calls `write_fmt` at `:561`.
There are four source `enter_stage_only` call sites, not exactly three:
`ai/admission.rs:667`, `sched/process.rs:5741`, `:5761`, and `:5854`.
The quoted timer/IPI exit, bring-up, frame-shim and guard-classifier references
otherwise match the pinned sources used above.

## Prior art and pitfall bank

Sections 9 and 17.11–17.12 contain the required survey/traps, with retrieval
date and source-specific licences. I retrieved the pinned raw files again on
2026-12-25. [Linux irq_stack.h](https://raw.githubusercontent.com/torvalds/linux/a79543c10b20/arch/x86/include/asm/irq_stack.h)
supports the saved-pointer hop and before/after reservation ordering;
[irq_64.c](https://raw.githubusercontent.com/torvalds/linux/a79543c10b20/arch/x86/kernel/irq_64.c)
has guarded VMAP and unguarded backing-store variants. Both headers state
GPL-2.0. [FreeBSD machdep.c](https://raw.githubusercontent.com/freebsd/freebsd-src/0878c90ddbf8/sys/amd64/amd64/machdep.c)
reserves metadata above the TSS top and states BSD-4-Clause;
[exception.S](https://raw.githubusercontent.com/freebsd/freebsd-src/0878c90ddbf8/sys/amd64/amd64/exception.S)
loads canonical GS on the kernel MC path and carries three-clause BSD terms.
The note correctly takes the principle and proposes no code copying.

The new traps and CP-30/CP-65 "guard preserved; seam touched" correction
are sound. CP-21 and CP-115 remain open policy/latency debt. The unresolved
P0 and fatal-rung sequencing above are examples of the intermediate-rung
trap, not reasons to reopen the corrected licensing or IST facts.

## Disposition before P0 and R0

**Changes needed first:** move the intentional timer/IPI scheduling and exit
tail conversion into the prerequisite no-hop plan so P0 can boot with its
depth assertions; scope the forbidden report to the protected body window,
name primitive/inlined IF and switch escape routes, and require manual
clearance of unresolved indirect sites; bring the safe fatal chain forward
before P0's first assertion/early hop faults; specify and test the ordinary
#PF reporting-space/fallback contract before R1. Correct the release-wrapper
line mapping and the smaller reference errors above, and add the depth-cap
boundary witness. With those amendments, allocation/layout-only R0 remains
a sensible next rung. **Not yet clear to start P0 and R0 as written.**

Cleanup: no throwaway checkout/worktree, build output or temporary file was created for this relay; nothing removed; pre-existing worktrees left untouched.
