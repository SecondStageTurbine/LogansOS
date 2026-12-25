<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 1045 — OT-134 interrupt-stack design

Janus, 2026-12-25. **Changes needed first.** The software stack hop and the
decision/switch separation are appropriate, but the note does not yet establish
its no-switch invariant for main's actual handler call graph. In particular,
virtio-blk completion logging can enter yielding/parking block I/O. Discarding a
nested preemption action after `rotate` is also unsafe. These are design
corrections, not objections to the project lead's interrupt-stack decision.

Reviewed exactly `a01992cb8080e092df21acfaa2fd646cfa5ae99a`, the 451-line
`Plans/NOTE-2026-12-25-ot134-interrupt-stack.md`, against main at
`12f34fa78c4281d8f74187bd9c1e47e3b643f1de`. The design branch has advanced to
`3ee5453a6`; that revision is **not** the reviewed note. `N:line` below means the
note at the requested commit. Code references mean the pinned main above; its
kernel is unchanged from the note's stated main baseline `a3c84cb64`.

I fetched, read the dispatch and queue line, read the entry assembly, scheduler,
per-CPU/TSS and boot setup, and followed handler, logging and fatal-report calls.
Semantic search was unavailable; direct reads and symbol searches were used.
I also retrieved the pinned Linux/FreeBSD sources and Intel's current SDM.
No kernel code changed. No build, QEMU, host test, close gate or disk reclaim ran.
All depth measurements and previous scenario results in the note remain Seat Q's
reports, not measurements reproduced in this review. The proposed checker is not
present on this main, so I did not claim to run `cargo xtask stack-depth`.

## 1. Sections 3–4: hop, return, nesting and non-returning paths

**Sound basic mechanism; unsound completeness and nested-action claims.** Main
saves the general registers and extended state before the Rust body in
`kernel/src/arch/x86_64/idt.rs:528` and `kernel/src/arch/x86_64/timer.rs:208`.
Leaving that state on the interrupted kernel stack, preserving the anchor, and
restoring that stack before any scheduling action is the right ownership model.
Ring-3 hardware entry uses TSS.rsp0 for the generic stubs; the timer explicitly
uses `gs:[0]` instead of the saved user RSP (`timer.rs:228`). Ordinary `iretq`
then follows the existing restoration path. A fatal panic may leave the flag set
because that CPU never resumes normal execution.

The normal timer preemption and the ring-3 retire/force-kill boundaries can be
expressed as actions. However, the device body's logging-to-I/O escape described
in item 2 can yield or block before returning an action. An assertion which
panics on this legitimate existing path prevents corruption but is not a working
implementation of the claimed behavior.

**Fail F1 — N:70–72, N:104–107 and N:343–346: suppress the decision before
`rotate`, not its returned switch.** Concrete sequence: outer device body
temporarily enables IF; a timer interrupts it, sees `irq_in_use=1`, and runs its
body without hopping. `on_tick` calls the proposed `rotate`. Main's
`scheduler.rs:933` replaces `s.current`, `:936` publishes the next thread ID,
and `:950` may update TSS/kernel_rsp and CR3. The inner stub then discards the
preempt action as N:345 promises. It returns to the old handler without actually
switching, while the scheduler and possibly the address space describe another
thread. A subsequent decision can save the wrong running context into the wrong
thread. No-switch-count movement does not detect this corruption.

Nested entry must skip rotation and exit decisions entirely, optionally record a
deferred reschedule request, and let the outermost entry decide once. Define how
the nested indication reaches `on_tick`, how pending action storage is protected
from inner arrivals, and which outer entry consumes a deferred request. N:72's
assertion that the inner action is none and N:345's deliberately returned inner
preempt are currently incompatible specifications.

**Flag/pointer ordering passes under the stated IF-off transition rule.** On
entry the interval after marking but before loading RSP conservatively reserves
an unused stack. On exit the interval after restoring RSP but before clearing
the mark conservatively reserves a stack just vacated. Neither interval permits
a second maskable hardware arrival with IF=0. NMI/MC do not use this hop and may
halt on their own paths. Thus “marked means physically already on that stack”
is too strong (N:70), but “marked means reserved; do not hop” is correct in both
directions. A nested body that enables IF must disable it again before the inner
`iretq` returns to the outer body; the outer stub must enforce IF=0 before its
own epilogue. Merely entering through an interrupt gate does not preserve this
property through arbitrary callees: main's block I/O explicitly enables IF.

**Specify the per-entry ownership and exact layout before assembly work.** Only
the entry which actually hopped may pop the saved pointer, check the outer
canary, clear the flag or execute an outer action. A nested entry must not use
the CPU-wide flag alone to decide whether to do N:56's pop: the outer flag is
also set for it. The zero-top fallback likewise does not pop or clear an outer
reservation. For a mapped end E aligned to 16, one valid layout puts old RSP at
E-8, padding at E-16, calls with RSP=E-16, then removes the padding before
`pop rsp`. Storing at the one-past-mapping E would hit the high guard; popping
the padding would lose the return stack. This is an underspecified interface,
not evidence of an implemented bad offset. Include the branch-local hopped
state, return-action ABI, padding, call return address, canary check and FPU
helper calls in the revised stack accounts.

## 2. Every switch reachable from interrupt context on main

**Fail F2 — N:119–124 and N:154–166: device bodies are not all none-only.**
The following is the inventory, separating direct boundaries from indirect
call paths and exception boundaries.

| Site on main | Actual behavior | Design coverage |
|---|---|---|
| `timer.rs:415` → `scheduler.rs:1498` → `yield_now_recording` → `switch_context` at `:1456` | Timer preemption | Covered by the preempt action, retaining all `on_tick` early returns, preemption-disable/defer checks and counters. |
| `timer.rs:409` → `process.rs:6111` / `:6130` | Retiring ring-3 process's current thread calls `scheduler::exit()` | Covered in concept by the exit action; the test must become a non-diverging query while on the IRQ stack. |
| `timer.rs:413` → `scheduler.rs:2000` / `:2006` | Force-killed ring-3 current thread exits | Covered in concept by the exit action. Preserve the ring-3-only condition. |
| `idt.rs:1199` and `:1205` | Reschedule IPI has **both** retire and force-kill exits from ring 3 | Both require the same exit action. N:144's count of “one” in the IPI hides two producers, even if they share one action type. |
| `virtio_blk.rs:468` → `:1024` → `:1096` → serial/log → block I/O | Completion logging can yield and park | **Missing**, concrete path below. The MSI wrapper itself does not prevent this. |
| Ring-3 exceptions: `idt.rs:722` → process fault kill, and `idt.rs:1066` for #PF | Kill thread/process and switch through `scheduler::exit()` | Intentionally outside the maskable hop. They begin on the thread kernel stack with no IRQ reservation; a ring-0 handler fault halts instead. Preserve this distinction. |

Concrete input for F2: build `virtio-blk-irq`, install a block-log sink backed by
virtio-blk, leave its staging buffer nearly full, with no stage-only section and
`IN_FLUSH=false`. A normal request owner is parked holding its I/O gate. Its
completion IRQ wakes it (`virtio_blk.rs:1058`) and, within the initial throttled
completion traces, prints (`:1096`). `serial.rs:735` calls log fan-out;
`log/block_sink.rs:560` creates a writer, `:792` appends, and `:243` flushes the
full staging buffer. The flush performs device writes (`:469`), which reach
`virtio_blk.rs:810`'s IF-enabled gate-acquire loop. The just-woken owner has not
yet run to release that gate, so `:815` calls `yield_now` **inside the IRQ
body**. If another target device/gate is available instead, slow completion can
park through `:921`. On the proposed stack, a yield either trips the invariant
assertion or suspends the interrupted thread on per-CPU IRQ memory; the release2
park can bypass the proposed assertion altogether. This is an existing source
path and a concrete supported composition, not an assertion that every current
shipping image installs that particular sink.

The correction is to defer handler-driven log I/O, make that logging stage/drop
only, or otherwise prove its full call graph non-switching and IF-preserving.
Returning a scheduling action at the top of a device handler cannot defer an
arbitrary continuation blocked halfway down synchronous I/O. Audit indirect
calls, drops, lazy initialization, instrumentation and fatal-report calls too.
The same block-I/O concern applies to generic panic flushing (item 5).

**Fail F3 — the assertion misses real switch entry points.** Main has three
independent wrappers at `scheduler.rs:1266`, `:1291`, and `:1331`, each calling
its own assembly primitive. Exit normally uses release1 (`:2607`); blocking
uses the plain wrapper (`:2813`) or release2 (`:2881`, `:2942`, `:3021`). The
release wrappers do not call `switch_context`. A handler-driven `exit()` can
therefore leave `irq_in_use=1` without ever executing the proposed assertion;
the same is true of a blocking handler. Assert before **all three** actual
switches, in every enabled build, and test yield, exit and block controls. A
common assertion is suitable if every wrapper really reaches it. Keep exit's
scheduler lock held until release on the **new** stack; do not turn its zombie
publication into an ordinary unlocked preemption action.

The remaining bodies inspected have no direct scheduling-away operation:
TLB invalidation/ack (`mm/tlb_shootdown.rs:343`), AHCI ack (`ahci.rs:297`),
NVMe count (`nvme.rs:434`), xHCI bounded drain (`xhci.rs:866`), HDA mask/ack
(`hda.rs:886`), input enqueue/wake and virtio-accel completion. Waking a token
(`scheduler.rs:3180`) enqueues; it does not switch the current CPU. For example,
the touchpad service thread's park at `touchpad.rs:1111` and the HDA service
thread's exit at `hda.rs:983` are **not** IRQ-body calls: the service thread
runs only after an actual switch, following hop-back. They need ordinary
thread-stack semantics, not an additional IRQ exit action. This distinction
does not excuse F2's synchronous call chain inside an actual handler.

**Fail F4 — section 14 orders necessary exit handling too late.** N:434 enables
the reschedule macro hop in R1, but its current ring-3 exit conversion waits
until R3. Killing/retiring a thread then switches directly from the IRQ stack.
Likewise R2 enables the timer hop before its exit producers are converted in
R3. Integrate the IPI actions with R1 and the timer actions with R2, or keep
those entries on the old path until the combined conversion is complete. Each
independently gated rung must preserve the invariant.

## 3. Migration

**Pass for the proposed final preemption path, with an active-stack
qualification.** `context.rs:107` saves six callee-saved registers and RSP on
the caller's stack before loading the next RSP at `:127`. Once the stub has
hopped back, the saved frame, FPU area, continuation and switch frame are on
the interrupted stack. `SwitchParams` (`scheduler.rs:1257`) contains thread
RSP/FPU storage pointers and the next RSP; none needs an IRQ-stack address.
Consume/copy CPU A's pending parameters before the actual switch. On later
resumption on CPU B, never clear A's flag, access A's pending-action slot or
execute a delayed hop-back; restoration must use only the saved stack/frame
and CPU B's normal GS state. Test that exact continuation, not just a pointer
range sampled before the switch.

“Its own stack, always” at N:112 is shorthand for the **active stack it owns**.
Inference work already runs on the separately owned inference stack
(`mm/inference_stack.rs:23`); bootstrap threads adopt a bootloader stack
(`sched/thread.rs:443`). A preemption there legitimately saves RSP outside the
thread's allocated 32 KiB box. Generalizing 11.3's box-range assertion to every
thread would reject working inference. No per-CPU interrupt-stack dependency
is required in any of those saved continuations. The claim becomes true only
after F1–F3's escapes are removed.

## 4. Section 5: entry census and ring-0 reschedule policy

**Fail completeness; pass the shared-MSI mechanism and policy boundary.**
N:156–162 accounts for the timer, TLB/reschedule IPIs, AHCI, NVMe, virtio-blk,
virtio-accel, xHCI, PS/2, I2C-HID, spurious and XMM test entries. Their macro
instances are at `idt.rs:614`–`:627`. Keep feature-off/non-installed instances
on the matching implementation as well as installed instances; preserve the
driver's device acknowledgement and local APIC EOI before a possible exit.

The installed-IDT audit also finds these missing entries:

| Entry | Main installation | Required disposition |
|---|---|---|
| `audio_hda_interrupt_entry` | `idt.rs:341`, `audio-hda` | Same macro/hop, none action; explicitly include its driver and code-generation accounting. |
| `syscall_exit_irq_test_entry` | `idt.rs:349`, `neo-test-syscall-exit-irq-window` | Same macro/hop; preserve the RBP-relative frame argument in `test_harness.rs:12454`. Its deliberately broken user-GS control needs an explicitly accounted test disposition because the new macro itself reads GS before the no-GS test body. |
| STOP IPI | `idt.rs:303`, `power-stop-cpus` | Uses an exception shim, **not** `swapgs_irq_entry`; it is a maskable vector. Explicitly exempt the bounded terminal park or design a wrapper for it, including its test-only returning legs. |

STOP's body EOIs and parks forever (`cpu_stop.rs:131`, `:170`), rather than
context-switching. If moved, a permanently marked stack is acceptable only
for a permanently stopped CPU; it contradicts an unconditional clear-at-suspend
claim. Current main has three IST stacks per CPU, not four; MC would be the
fourth. Enumerate the union of supported feature installations, distinguishing
default dev, product image and optional feature builds.

Keeping the ring-0 reschedule IPI EOI-only is **sound scope**: main
`idt.rs:1197`/`:1204` only exits from ring 3, and no kernel scheduling policy
change is needed for stack isolation. CP-21's busy-CPU starvation remains open;
an action return by itself does not close it.

## 5. Section 7: size, guards and fatal stacks

**64 KiB is a reasonable provisional allocation, not a bound.** The measured
small bodies and twice-the-thread-stack comparison are useful engineering
arguments. They do not bound indirect callees, logging, recursion or permitted
nesting. Include saved-pointer/padding overhead, nested entry saves and canary
space in the usable budget. Measure both code generations after entries
actually hop: R0 has no users, and the timer first hops in R2, so N:209/217's
“first rung” cannot measure all those high-water marks. At 64 CPUs the mapped
IRQ stacks total 4 MiB, plus page tables, while only admitted CPUs need them.

The proposed supervisor, writable, NX, globally shared 4 KiB mapping and
permanent reserved guard range are sound. Host layout checks must exclude all
other IRQ regions, inference regions, heap, image and HHDM, check arithmetic
and canonicality, and ensure later mapping code cannot reuse the guards.
One MiB below is ample relative to the reported 51,832-byte largest frame,
but “largest frame” must continue to bound the actual gap between accesses,
including assembly and future stack adjustments. Without probes it is a
conditional property, not protection against arbitrary RSP corruption or an
unlimited alloca. The canary detects certain non-guard overwrites only on
successful exit; it cannot guarantee an overflow stops before other damage.

**Fail F5 — N:202–217's unconditional named-guard halt is incomplete.**
If RSP is already in the low guard when a stack access faults, #PF normally
cannot push its frame there; #DF then uses IST 0 (`idt.rs:297`) and can name the
range. But take RSP still well inside the mapped stack and access a large local
or a negative-offset slot in the low guard: #PF's frame and prologue can fit on
the remaining mapped IRQ stack. It reaches `page_fault` (`idt.rs:1000`), whose
current final report is plain #PF (`:1072`), not N:203's named overflow. An
upward access into the high guard similarly can be an ordinary #PF. A timer's
frame-copy fault can instead occur while the timer is still on IST 2
(`timer.rs:239`), another case the inference-stack documentation already
acknowledges (`mm/inference_stack.rs:42`). Classify guard hits in both #PF and
#DF, or narrow the promised label and test each intended path.

The #DF path has a fresh 20 KiB stack, not an inexhaustible reporting reserve.
A secondary fault while entering/reporting #DF can triple-fault. Product panic
takeover avoids waiting for console/UART ownership (`panic.rs:34`, `:49`;
`serial.rs:241`), but the generic panic handler also calls `log::panic_flush`
(`panic.rs:72`). That reaches `block_sink.rs:674` → normal block writes,
DMA allocation and driver locking/waits. “Try-locks the sink” is not a proof
the subsequent device operation cannot wait, enable interrupts, schedule or
need more than the IST stack. In the test configuration `fatal_kernel_trap`
instead prints before panic (`idt.rs:824`), potentially waiting for SERIAL
held by the interrupted handler (`serial.rs:692`). Require a small emergency
report/halt chain, or explicitly audit and constrain the entire chain in each
build. Test overflow while console, log and relevant driver locks are held.

**MC stack isolation passes in principle; no-GS reporting remains unproven
(F6, N:232–241).** Permit bounded access to its trusted hardware frame, reserved
CPU metadata, immutable/static kernel state and an audited emergency output
path; saved RSP is a value to print, never a pointer to follow. Do not rely on
the interrupted stack, current-thread locks, allocator or block I/O. The CPU
cookie must occupy an explicitly reserved aligned area **above** the initial
TSS RSP, with the hardware frame below it; otherwise the first hardware push
can overwrite it. Define recovery from the entry RSP without GS or a guessed
20 KiB alignment (the array has only 16-byte alignment today).

Knowing the CPU index is not equivalent to repairing GS for all callees. A
concrete counterexample to blindly using today's panic path is #MC before
SYSCALL's first `swapgs`, with the block sink installed, staged bytes pending,
and its locks free. The current panic flush enters block I/O; a virtio-backed
sink reaches scheduler `ParkHold`/yield/park paths which read per-CPU state
through the untrusted GS. Even before device submission, its DMA allocation
(`drivers/block/dma.rs:134`) enters `mm::with_frame_alloc`; with debug assertions
that reads `gs:[24]` at `mm/mod.rs:481`. Other device/allocator paths can also
take locks held at the interrupted point. Either establish canonical kernel GS from the
trusted cookie before generic code, **and** make the report non-blocking and
non-scheduling, or use a deliberately GS-independent fatal chain. The wrong-GS
test must exercise that whole chain with the product sink configuration, not
only printing a correct index. Hardware #MC additionally means memory/device
integrity may already be compromised; an IST is isolation, not guaranteed
recovery from every machine check.

## 6. Section 8: BSP, APs, fallback and resume

**Pass the intended ordering with explicit exceptions; fail the absolute
first-interrupt/resume assertions.** BSP GS is wired before the first STI;
main enables interrupts at `main.rs:776`, initializes memory at `:824`, brings
up APs at `:1010`, and starts its tick source in `sched::init_bsp` (`:1023`;
`scheduler.rs:377`). Publish the fully mapped/fill-initialized stack only after
its canary, reserved top and `irq_in_use=0` are initialized, under IF=0. Early
zero-top entries must continue on their interrupted stacks and must not inspect
uninitialized action data. This is explicitly a pre-publication exception to
“before the first maskable interrupt,” not a proof of that stronger statement.
Masking/routing today makes legitimate early devices unlikely; test the fallback
by an injected early entry rather than assume it is unreachable.

Pre-map/publish AP stack state from the BSP before `cpu.bootstrap`
(`smp.rs:241`), preferably all ranges before the first AP is released. AP
`per_cpu::init_ap` (`:343`) does not overwrite other initialized words today;
preserve the new words through both it and the second GS setup in
`arch/x86_64/mod.rs:453`. TSS/IST setup precedes IDT load (`mod.rs:450`–`:454`),
and the AP's first STI is `scheduler.rs:497`. An assertion after GS setup and
before that STI can enforce nonzero top and clear flag. Use the existing AP
rejection signaling if failure is meant to be counted as “offline,” rather
than an unreported halt that only produces a ready-barrier timeout.

N:258–259's “AP allocates nothing” must mean **no new IRQ-stack allocation**:
AP slab initialization (`smp.rs:356`) and scheduler/thread allocation
(`scheduler.rs:488`, `:573`–`:599`) still exist. Retain serialized bring-up
and the shootdown-ready mask; mapping the new stacks does not replace those
independent CP-29 guards (`smp.rs:212`–`:230`). Mapping before user pmaps and
before any CPU uses each range preserves the shared-kernel mapping argument.

No S3 resume path was found. Retaining mappings, reloading GDT/TSS/GS, and
checking flags before interrupt admission are sound future requirements.
**Fail F7, N:270:** a clear flag does not follow from IF=1: the design explicitly
allows an outer IRQ body to enable IF while marked (11.4), and current block
I/O does that as well. Suspend must quiesce at a normal-context boundary and
assert no active IRQ, not just test IF. A STOP handler that permanently parks
on an IRQ stack likewise needs explicit restart/quiescence rules. Early
fallback and fatal/offline CPUs must be excluded or separately classified in
11.1/11.8's “zero fallback” and “every first interrupt” census claims.

## 7. Section 9: prior art and Intel verification

**Present and useful; pass the core IST principle, with corrections.** Retrieved
on 2026-12-25:

- [Linux irq_stack.h at the note's revision](https://raw.githubusercontent.com/torvalds/linux/a79543c10b20/arch/x86/include/asm/irq_stack.h),
  especially lines 81–95 and 132–152: saved-pointer hop, user/nested bypass and
  flag ordering match the note's principle. Its SPDX is GPL-2.0.
- [Linux irq_64.c](https://raw.githubusercontent.com/torvalds/linux/a79543c10b20/arch/x86/kernel/irq_64.c)
  has both the vmap IRQ stack and a configuration using backing storage without
  guards; qualify the note's blanket guard statement. The guarded IST layout
  is explicit in [cpu_entry_area.h](https://raw.githubusercontent.com/torvalds/linux/a79543c10b20/arch/x86/include/asm/cpu_entry_area.h).
- [FreeBSD machdep.c](https://raw.githubusercontent.com/freebsd/freebsd-src/0878c90ddbf8/sys/amd64/amd64/machdep.c)
  lines 1264–1312 reserves a 16-byte `nmi_pcpu` above the TSS stack pointer;
  [exception.S](https://raw.githubusercontent.com/freebsd/freebsd-src/0878c90ddbf8/sys/amd64/amd64/exception.S)
  lines 995–1008 actually loads canonical GS before generic MC handling.
  The cited files' headers contain four-clause and three-clause BSD-style
  terms respectively; calling both BSD-2-Clause (N:274) is inaccurate. No code
  copying is proposed here; correct the source-specific license description.

Intel verification used [SDM Volume 3A, 253668-093US, September 2026](https://cdrdv2-public.intel.com/929359/253668-093-sdm-vol-3a.pdf),
the edition linked by Intel's manual index on the review date. Sections 7.14.2,
7.14.4 and 7.14.5 confirm that legacy IDT delivery uses the current stack without
an inward privilege transition or enabled IST, apart from alignment. Enabled
IST loads its TSS pointer independently of CPL; it does not allocate successive
nesting frames by updating the TSS pointer. Thus repeated use overwrites an
active same-slot stack unless software supplies a nesting scheme. “Fixed” is
conditional on software leaving that pointer unchanged. Hardware IST values
1–7 correspond to this Rust API's indices 0–6: proposed API index 3 encodes
hardware IST=4. The ordinary hardware frame is **40 bytes**, plus 8 only for
an error-code vector, with up to 15 additional bytes lost to RSP alignment;
timer/maskable delivery has no error code. Correct N:113 and N:297's suggestion
that the CPU always pushes 48 bytes. These are legacy-IDT statements, not a
claim about FRED or arbitrary instructions that can change RSP.

The nine traps are relevant. Traps 1–4 are sound only with the nesting and
switch-path corrections above; trap 5's stack-stored pointer is good, but an
ABI-violating callee can corrupt memory too, so it is not an independent
guarantee. Traps 6–9 correctly identify GS, alignment, red-zone and guard-gap
constraints. Important missing traps are **indirect sleeping/yielding from
logging/I/O and panic**, **all switch variants**, **suppressing nested decisions
before publication**, **per-entry ownership versus CPU-wide reservation**, and
**a bounded emergency path when the guard itself faults**. Add action-slot
lifetime/reentrancy and safe intermediate-rung enablement to the bank as well.

## 8. Section 10: kill-switch text equality

**Pass as achievable, not yet demonstrated.** Assembly is no obstacle if cfg
selects the complete original `global_asm!` invocation and macro instances,
instead of assembling a runtime conditional branch. Match both FXSAVE/XSAVE
variants and all feature-specific vectors. The old timer scratch repair must
also be absent with `interrupt-stack-off`; otherwise timer bytes change even
when no hop is enabled. Gate new fields, allocations, initializers, assertions
in all three wrappers, action/return types, MC cookie storage/TSS/IDT changes
and added diagnostic branches. Restoring only the IDT index is insufficient
if the MC fatal body or GDT setup still changes.

Compare product `.text` bytes against the pinned baseline plus only the
feature declaration, with identical toolchain, flags, feature set and build
identity. Do not substitute instruction counts or normalized disassembly for
equality. Rust layout/source-location effects require checking the actual
artifact. R0 can already prove the feature-off half while its new stack is
unused; no equality result was produced in this docs-only review.

## 9. Section 11: the eleven discriminators

**Fail as a complete proof plan; several are good positive witnesses.**

| Test | Review |
|---|---|
| 11.1 body RSP | Pass for timer, representative macro vector and AP IPI. Also witness ring 3 and feature-specific entries. A boot-total fallback count of zero does not test permitted early fallback. |
| 11.2 fixed footprint | Useful. Isolate a none-action entry; for a timer that actually switches, allow the post-hop action/switch chain promised in section 13. Account for helper calls and alignment, not only the save-area subtraction. |
| 11.3 save/migrate | Good positive test with an owned ordinary thread stack. Check restored registers/FPU on CPU B and correct flags on both CPUs. Add inference-active-stack coverage without incorrectly requiring its RSP in the thread box. |
| 11.4 nested | Below-outer RSP and flag lifetime prove no stack reset. They do not prove unchanged scheduler identity, CR3, TSS or pending outer action. Fix F1, assert these, and prove a deferred decision is consumed exactly once. Enforce IF off before hop-back. |
| 11.5 invariant | Yield control only proves the plain wrapper. Add exit/release1 and park/release2 controls, plus real handler-log-I/O coverage. A control without the assertion should be isolated from ordinary passing boots. |
| 11.6 guard | Good for RSP-in-guard #DF. Make recursion non-tail and large-frame writes observable; choose a gap larger than one page but smaller than the reserved extent. Also test a guard access with RSP still mapped (#PF), high guard, timer-copy failure and reporting while locks are held. |
| 11.7 MC | `int 18` tests IDT stack routing, not hardware MCA recovery. Wrong-GS injection is valuable; add metadata non-overwrite and no-GS full product fatal path, including a configured log sink and held locks. |
| 11.8 bring-up | Good AP rejection control. Split pre-stack BSP fallback from post-publication guarantees; prove the clear flag, and that rejection participates in the BSP's accounting. |
| 11.9 exits | Require distinct timer/IPI × retire/force-kill witnesses, action observed, flag clear and exit on thread stack. Generic kill scenarios alone may never hit each boundary. Retain concurrent-reap protection, and distinguish later service-thread exits. |
| 11.10 batteries | Appropriate regressions, not direct evidence every new entry or switch wrapper was exercised. Include optional HDA, STOP and syscall-exit-vector compositions and the handler-log escape. |
| 11.11 cost | Useful performance evidence; it cannot prove a safety property. Count the actual passing machine code, including metadata/padding/canary/action overhead rather than assuming the proposed instruction count. |

Claims lacking a direct discriminator: transition-boundary ownership in both
directions; correct skip-hop epilogues; nested action storage/identity integrity;
IF preservation through the complete body call graph; no switch through
release1/release2; canary corruption without a guard access; permanent guard
reservation under mapping activity; the ordinary #PF overflow report; the full
MC no-GS/no-block dependency chain; independent-rung safety; and retained kernel
text equality (specified in section 10/R0, absent from the eleven). Resume has
no implementation to test yet; list it as a future obligation, not a proven
property. High-water and size acceptance criteria also need a specified
workload/threshold and timing once the timer uses the stack.

## 10. Section 12: rows called not applicable

**Mostly sound scope distinctions, with one substantive correction.** CP-19
(idle polling), CP-20 (spawn/park ordering), CP-24 (destination enqueue policy),
CP-25 (voluntary-yield fairness) and CP-26 (partition completion barrier) do not
get new algorithms here. Their existing protections still need regression
coverage because timer handoff and the shared switch wrappers are changed.
CP-23 is genuinely N/A while MWAIT is absent. Keeping CP-21 open is honest.

CP-30/CP-65 at N:387 should be **“guard preserved; seam touched,” not N/A**:
the design moves kill/exit timing, changes suspended continuation contents and
widens publication-to-switch time. Preserve `in_syscall`/inference/park resource
markers, return only non-owning action data, and retain the release-on-new-stack
exit protocol. Concrete regression input: a timer interrupts a syscall that
owns an Arc or guard, another CPU force-kills the process, and the protected
thread must resume/unwind before the syscall-boundary exit. Killing it raw
merely because it is Ready would leak those resources; IRQ stack isolation
does not authorize such a change. N:381/383/389's publication rows are sensible
with item 6's initialization and existing bring-up guards. N:386's assertion
that no body relies on its own RSP needs the active-stack and test-shim audit,
and N:390's no-wait fatal claim needs F6's complete chain, not just the direct
MC handler. CP-115 lock latency remains outside the stack-isolation fix.

## 11. Section 13: what still lacks a bound

**Fail completeness and the unconditional “every entry bounded here” claim.**
Keep the listed unresolved timer/expiry, lazy-registry, exit, fatal-IST and
nesting work. Also include the following qualifications and missing chains:

- Device **completion/logging/I/O** chains, notably virtio-blk F2, not only
  AHCI/xHCI/I2C-HID. I2C-HID's direct handler (`touchpad.rs:1086`) does not
  itself log; if its reported unbounded chain reaches logging indirectly,
  name that call edge rather than imply every touchpad interrupt prints.
- A ring-3 exit still starts under the saved entry/FPU frame, not at a wholly
  empty top. Its unbounded exit chain is still added **by an interrupt** to an
  unguarded thread stack. N:417 admits it; N:422's absolute conclusion excludes
  it incorrectly. A fresh starting stack makes the risk smaller, not bounded.
- BSP zero-top fallback runs the complete body on an unguarded interrupted
  stack. Exempt that phase from the fixed-arrival proof explicitly.
- Nested entries add fixed saves and full bodies to the IRQ stack, with no
  nesting-depth cap. A two-level test cannot prove a bound for unlimited nesting.
- #PF and other fatal exception/panic paths while on a nearly exhausted IRQ
  stack, plus their emergency reporting reserve; STOP if it is brought under
  the universal maskable-entry promise.
- The interrupted thread/inference stack still needs enough space for entry
  saves **before** the hop, and the post-hop scheduling action. The IRQ guard
  does not protect an already nearly exhausted thread box. Ordinary thread
  chains, bootstrap stacks and faults outside handlers retain their own limits.
- Guard detection is not a bound for handler completion time: lock spins,
  device waits, IF-off intervals and CP-21 fairness remain possible even when
  stack consumption is modest.

RECORDED_UNBOUNDED cannot honestly become empty merely by moving its entries
to another category. The checker needs separate interrupted-stack and IRQ-stack
accounts, explicit early/fatal/exit exceptions, and a statement of whether it
proves numerical depth or only guarded placement. None of the cited measured
leaf sizes closes an unresolved indirect call.

The note should also distinguish a checker-reachable exceptional chain from
normal work: main's `rotate_compute` (`scheduler.rs:884`) does not directly call
`reap` on a successful rotation. Its queue-error branches can panic. If the
reported dev reaper/allocator/log chain at N:99 includes panic, drops or another
indirect edge, record that edge and the measured build; I cannot independently
confirm the claimed generated-code chain without the proposed checker/artifact.

## 12. Section 15 decisions and the four side findings

| Decision | View |
|---|---|
| 1. 64 KiB/CPU | **Approve provisionally**, with usable-space accounting and measured acceptance criteria after R1/R2. No asserted maximum for unresolved chains. |
| 2. Hop from ring 3 too | **Approve.** A guard under the body is useful even with an otherwise empty kernel stack. Keep TSS/kernel_rsp selection, IF and swapgs restoration correct and test ring-3 exit actions separately. |
| 3. Static unguarded MC stack, guard work later | **Accept as a documented interim limitation**, provided the no-GS emergency path and metadata layout are specified now. Early IDT loading explains static storage; it does not make later guarded remapping impossible. Do not claim this closes fatal-stack overflow. |
| 4. Ring-0 reschedule remains EOI-only | **Approve.** Preserve CP-21 as separate policy/fairness debt. |
| 5. Defer NMI GS repair | **Accept as separately tracked existing debt**, with the correction that NMI already has a trusted IST stack, and with no claim that the MC change fixes NMI. The new common emergency report must not introduce additional NMI GS dependencies. |

The side findings, independently checked against main:

1. **Global timer scratch is real and serious latent SMP corruption.**
   `timer.rs:53`, `:215` and `:249` use one pair for all CPUs. CPU A stores its
   r10/r11; CPU B stores another pair; A loads B's registers and copies/restores
   the wrong interrupted state. Main starts ticks only for the BSP
   (`scheduler.rs:377`), not in AP bootstrap (`:486`), so this is not evidence
   of a currently concurrent AP tick race. A second ticking CPU makes it
   immediately unsafe. Repair with IST-local scratch while updating offsets;
   preserve the original bytes in kill-switch builds.
2. **MC on a ring-3-selected stack in the SYSCALL entry window is real and
   high severity.** `idt.rs:291` installs no MC IST. At `syscall.rs:920` before
   loading RSP at `:924` (also `:1019`–`:1023`) CPL is 0 while RSP is still the
   user's. The hardware frame itself can be written to an untrusted or
   unmapped address, before any Rust handler can help. An unmapped user RSP
   may escalate through #PF/#DF instead of producing a useful MC report.
3. **NMI/MC GS exposure is real, but NMI's stack exposure is not the same.**
   An event before entry `swapgs`, or after exit `swapgs` at `syscall.rs:1006`,
   has CPL0 and user-side GS; saved CS cannot identify the correct base. MC
   also arrives directly from ring 3 without a swap. NMI already uses IST 1
   (`idt.rs:300`), so it does **not** run on the user-chosen RSP in this window.
   Its ordinary dump (`:1426`) can reach normal logging: with a nonzero
   stage-only mask, `block_sink.rs:523`/`:705` reads `gs:[24]` through
   `cpu_bit` (`:698`). A wrong/unmapped base can fault, or a selected valid
   value can misattribute state. This is serious diagnostic/shutdown
   reliability and trust-boundary debt; it is not evidence ring 3 can directly
   request an NMI or hardware MC. The direct fatal outputs can be harmless
   in some configurations, which is why the full call graph matters.
4. **Adjacent unguarded IST storage is real; the count needs correction.**
   `gdt.rs:44` contains **three** 20 KiB arrays per CPU today; the planned MC
   array makes four. `:93` embeds those sets in one static array. There is no
   unmapped guard between their members or CPU sets. An overflow can corrupt
   another fatal stack or static state; overflowing #DF's own report can turn
   a named halt into reset/triple fault. This is serious containment debt,
   although these are exceptional paths and no occurrence was demonstrated
   here. The timer IST is normally brief; DF/NMI/MC reporting is not proven
   shallow just because it is fatal.

## Disposition before R0

**Changes needed first:** amend the note to close F1–F4's decision/switch and
indirect-I/O holes; define hop ownership/action storage and MC metadata/fatal
entry; make the guard report cover or explicitly distinguish #PF and #DF;
correct the entry census, boot/resume guarantees, Intel frame wording,
source-specific licenses and residual-bound claims; and extend the controls
for release1/release2, handler-driven I/O and nested scheduler identity. Move
exit actions into the first rung that enables each affected entry. These are
reviewable design changes; this relay neither implements them nor approves a
stub-enabled intermediate rung. After those corrections, the proposed
allocation/layout-only R0 is a sensible first implementation rung.

Cleanup: no throwaway checkout/worktree, build output or other temporary artifact was created; nothing removed.
